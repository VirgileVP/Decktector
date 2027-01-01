//! One connection to the desk: log in, then keep its Speed Masters on the
//! decks' tempo until something ends it.
//!
//! Every wait goes through [`Inputs`], so none outlives a settings change or
//! the engine, and the decks are followed even while the desk is away.

use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::net::SocketAddrV4;
use std::time::Duration;

use decktector_core::EngineHandle;
use socket2::{SockRef, TcpKeepalive};
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep_until, timeout, timeout_at, Instant};

use super::command::{login_line, round_bpm, speed_line};
use super::config::{Password, ValidMa2Config};
use super::link_timeout;
use super::reply::{is_disabled, to_chars, LoginOutcome, ReplyBuffer};
use super::resend::{Ma2Resend, ResendRequest};
use super::service::{Ma2RouteStatus, Settings};
use crate::config::TempoSource;
use crate::feed::TempoFeed;
use crate::reading::TempoReading;

const READ_BUFFER: usize = 1024;
const MAX_GREETING: usize = 16 * 1024;
const CLOSED: &str = "the console closed the connection";
const TELNET_DISABLED: &str = "Telnet is disabled on the console: \
    set Setup → Console → Global Settings → Telnet to Login Enabled";

/// How long each step may take. Only tests use anything but the default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Timings {
    pub connect: Duration,
    /// How long the desk has to say something before the login is sent.
    pub greeting: Duration,
    /// How long the desk has to answer the login before the BPM is sent
    /// without knowing.
    pub login_reply: Duration,
    /// How long after the login a late answer still counts. Beyond it, "login
    /// failed" is about someone else's login, not ours.
    pub late_reply: Duration,
    /// How long a desk that stopped reading may hold a command back.
    pub write: Duration,
    /// Between a lost or failed connection and the next attempt.
    pub retry: Duration,
    /// The same after a refused login, which rarely mends itself.
    pub refused_retry: Duration,
    /// How long the connection may be silent before the OS checks that the
    /// desk is still there, and how often it asks again.
    pub keepalive_idle: Duration,
    pub keepalive_interval: Duration,
    /// How long commands may go unacknowledged before the desk is taken for
    /// gone. Keepalive says nothing while some are, which in a set is most
    /// of the time.
    pub unacknowledged: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(5),
            greeting: Duration::from_millis(500),
            login_reply: Duration::from_secs(2),
            late_reply: Duration::from_secs(10),
            write: Duration::from_secs(5),
            retry: Duration::from_secs(3),
            refused_retry: Duration::from_secs(30),
            keepalive_idle: Duration::from_secs(5),
            keepalive_interval: Duration::from_secs(2),
            unacknowledged: Duration::from_secs(10),
        }
    }
}

/// What cuts any wait short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Interrupt {
    /// The config or the password changed.
    Reconfigured,
    EngineGone,
}

/// What the output follows while it waits: its settings, the decks and the
/// user's requests.
pub(super) struct Inputs<'a> {
    handle: &'a EngineHandle,
    feed: TempoFeed,
    settings_rx: watch::Receiver<Settings>,
    resend_rx: mpsc::Receiver<ResendRequest>,
    /// The BPM of the last master that played, kept once it stops or leaves.
    last_master_bpm: Option<u16>,
}

impl<'a> Inputs<'a> {
    pub fn new(
        handle: &'a EngineHandle,
        settings_rx: watch::Receiver<Settings>,
        resend_rx: mpsc::Receiver<ResendRequest>,
    ) -> Self {
        let mut inputs = Self {
            handle,
            feed: TempoFeed::new(handle),
            settings_rx,
            resend_rx,
            last_master_bpm: None,
        };
        inputs.remember_master_bpm();
        inputs
    }

    /// The current settings; only later changes will interrupt a wait.
    pub fn settings(&mut self) -> Settings {
        self.settings_rx.borrow_and_update().clone()
    }

    fn reading(&self) -> TempoReading {
        self.feed.reading()
    }

    fn resend(&self, config: &ValidMa2Config) -> Ma2Resend {
        Ma2Resend::evaluate(config, self.feed.is_idle(), self.last_master_bpm)
    }

    fn remember_master_bpm(&mut self) {
        let bpm = self.reading().master.and_then(|master| master.bpm);
        self.last_master_bpm = bpm.and_then(round_bpm).or(self.last_master_bpm);
    }

    /// Waits for the decks to change. Cancel-safe, like
    /// [`TempoFeed::next`].
    async fn decks_changed(&mut self) -> Result<(), Interrupt> {
        self.next(false).await.map(|_| ())
    }

    /// Waits for the decks to change or, with `take_requests`, for the user
    /// to ask for the last BPM again. Cancel-safe.
    async fn next(&mut self, take_requests: bool) -> Result<Option<ResendRequest>, Interrupt> {
        tokio::select! {
            biased;
            changed = self.settings_rx.changed() => Err(match changed {
                Ok(()) => Interrupt::Reconfigured,
                // The service was dropped.
                Err(_) => Interrupt::EngineGone,
            }),
            update = self.feed.next(self.handle) => match update {
                Some(_) => {
                    self.remember_master_bpm();
                    Ok(None)
                }
                None => Err(Interrupt::EngineGone),
            },
            // Last, so that the decks are up to date when it is judged.
            Some(request) = self.resend_rx.recv(), if take_requests => Ok(Some(request)),
        }
    }

    /// Waits until something interrupts.
    pub async fn interrupted(&mut self) -> Interrupt {
        loop {
            if let Err(interrupt) = self.decks_changed().await {
                return interrupt;
            }
        }
    }

    /// Waits for `future`, taking in the decks' changes meanwhile.
    pub async fn wait<T>(&mut self, future: impl Future<Output = T>) -> Result<T, Interrupt> {
        tokio::pin!(future);
        loop {
            tokio::select! {
                biased;
                changed = self.decks_changed() => changed?,
                output = &mut future => return Ok(output),
            }
        }
    }
}

/// Why a session is over.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SessionEnd {
    Interrupted(Interrupt),
    /// Never connected, or no longer. Says why, for the user.
    Lost(String),
    LoginRefused,
}

impl From<Interrupt> for SessionEnd {
    fn from(interrupt: Interrupt) -> Self {
        Self::Interrupted(interrupt)
    }
}

/// What is known of the login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Login {
    /// The desk may still answer; no BPM goes out.
    Pending,
    /// It did not in time; a late answer still counts for a while
    /// ([`Timings::late_reply`]).
    Unconfirmed,
    Accepted,
}

/// Connects, logs in and sends each route's BPM as it changes, or again when
/// the user asks. Calls `report` with whether the login was confirmed, what
/// the routes were last sent and whether the last BPM can be sent again, once
/// BPMs may go out and after each change.
pub(super) async fn run_session(
    config: &ValidMa2Config,
    password: Option<&Password>,
    timings: &Timings,
    inputs: &mut Inputs<'_>,
    report: impl Fn(bool, Vec<Ma2RouteStatus>, Ma2Resend),
) -> SessionEnd {
    match try_session(config, password, timings, inputs, report).await {
        Ok(never) => match never {},
        Err(end) => end,
    }
}

async fn try_session(
    config: &ValidMa2Config,
    password: Option<&Password>,
    timings: &Timings,
    inputs: &mut Inputs<'_>,
    report: impl Fn(bool, Vec<Ma2RouteStatus>, Ma2Resend),
) -> Result<Infallible, SessionEnd> {
    let mut stream = connect(config.address, timings, inputs).await?;
    check_greeting(&mut stream, timings, inputs).await?;
    let line = login_line(&config.user, password);
    send(&mut stream, line.as_bytes(), timings, inputs).await?;

    let login_sent = Instant::now();
    let reply_deadline = login_sent + timings.login_reply;
    let mut login = Login::Pending;
    let mut reply = ReplyBuffer::new(&config.user);
    let mut buffer = [0u8; READ_BUFFER];
    // What each route last sent, in the order of `config.routes`.
    let mut sent = vec![None; config.routes.len()];

    loop {
        let mut check_again = false;
        if login != Login::Pending {
            check_again = send_changes(&mut stream, config, &mut sent, timings, inputs).await?;
            report(
                login == Login::Accepted,
                route_statuses(config, &sent),
                inputs.resend(config),
            );
        }

        tokio::select! {
            // In this order because a desk that never stops talking must not hold
            // the rest up, and because the last branch is always ready.
            biased;
            request = inputs.next(login != Login::Pending) => {
                if let Some(request) = request? {
                    resend_bpm(&mut stream, config, &mut sent, request, timings, inputs).await?;
                }
            }
            () = sleep_until(reply_deadline), if login == Login::Pending => {
                login = Login::Unconfirmed;
            }
            read = stream.read(&mut buffer) => {
                let length = read.map_err(|error| lost(&error))?;
                if length == 0 {
                    return Err(SessionEnd::Lost(CLOSED.to_string()));
                }
                // Once in, what the desk says is read only so that it does
                // not pile up on its side.
                let awaiting_answer = match login {
                    Login::Pending => true,
                    Login::Unconfirmed => login_sent.elapsed() < timings.late_reply,
                    Login::Accepted => false,
                };
                if awaiting_answer {
                    match reply.push(&buffer[..length]) {
                        Some(LoginOutcome::Accepted) => login = Login::Accepted,
                        Some(LoginOutcome::Refused) => return Err(SessionEnd::LoginRefused),
                        None => {}
                    }
                }
            }
            // Decks that changed during a send were taken in then, and will
            // not wake this up: only a pass that sent nothing may wait.
            () = std::future::ready(()), if check_again => {}
        }
    }
}

async fn connect(
    address: SocketAddrV4,
    timings: &Timings,
    inputs: &mut Inputs<'_>,
) -> Result<TcpStream, SessionEnd> {
    let stream = inputs
        .wait(timeout(timings.connect, TcpStream::connect(address)))
        .await?
        .map_err(|_| SessionEnd::Lost(format!("no answer from {address}")))?
        .map_err(|error| SessionEnd::Lost(format!("could not connect to {address}: {error}")))?;
    configure(&stream, timings).map_err(|error| lost(&error))?;
    Ok(stream)
}

/// Lets the desk speak first. One with Telnet off says so and hangs up; a
/// login sent meanwhile would make the OS drop that message.
async fn check_greeting(
    stream: &mut TcpStream,
    timings: &Timings,
    inputs: &mut Inputs<'_>,
) -> Result<(), SessionEnd> {
    let mut greeting = Vec::new();
    let mut buffer = [0u8; READ_BUFFER];
    let deadline = Instant::now() + timings.greeting;
    while let Ok(read) = inputs
        .wait(timeout_at(deadline, stream.read(&mut buffer)))
        .await?
    {
        let length = read.map_err(|error| lost(&error))?;
        greeting.extend_from_slice(&buffer[..length]);
        if is_disabled(&to_chars(&greeting)) {
            return Err(SessionEnd::Lost(TELNET_DISABLED.to_string()));
        }
        if length == 0 {
            return Err(SessionEnd::Lost(CLOSED.to_string()));
        }
        if greeting.len() >= MAX_GREETING {
            break;
        }
    }
    Ok(())
}

/// Sends the routes whose rounded BPM is not the one last sent. A route
/// whose deck has no tempo sends nothing: the desk keeps what it has.
///
/// Tells whether anything was sent. If so, the decks may have changed
/// meanwhile, for any route: call it again.
async fn send_changes(
    stream: &mut TcpStream,
    config: &ValidMa2Config,
    sent: &mut [Option<u16>],
    timings: &Timings,
    inputs: &mut Inputs<'_>,
) -> Result<bool, SessionEnd> {
    let reading = inputs.reading();
    let mut any_sent = false;
    for (route, sent) in config.routes.iter().zip(sent) {
        let bpm = reading
            .source(route.source)
            .and_then(|deck| deck.bpm)
            .and_then(round_bpm);
        let Some(bpm) = bpm.filter(|&bpm| *sent != Some(bpm)) else {
            continue;
        };
        let line = speed_line(route.speed_master, f64::from(bpm));
        send(stream, line.as_bytes(), timings, inputs).await?;
        *sent = Some(bpm);
        any_sent = true;
    }
    Ok(any_sent)
}

/// Sends the last master's BPM to every route that follows the master, even
/// if it is the one last sent: the desk may have been changed by hand since.
/// Does nothing if the decks no longer allow it or nobody waits for it.
async fn resend_bpm(
    stream: &mut TcpStream,
    config: &ValidMa2Config,
    sent: &mut [Option<u16>],
    request: ResendRequest,
    timings: &Timings,
    inputs: &mut Inputs<'_>,
) -> Result<(), SessionEnd> {
    let Ma2Resend::Ready { bpm } = inputs.resend(config) else {
        return Ok(());
    };
    if request.is_closed() {
        return Ok(());
    }
    for (route, sent) in config.routes.iter().zip(sent) {
        if route.source == TempoSource::Master {
            let line = speed_line(route.speed_master, f64::from(bpm));
            send(stream, line.as_bytes(), timings, inputs).await?;
            *sent = Some(bpm);
        }
    }
    // The window may have been closed meanwhile.
    let _ = request.send(bpm);
    Ok(())
}

fn route_statuses(config: &ValidMa2Config, sent: &[Option<u16>]) -> Vec<Ma2RouteStatus> {
    config
        .routes
        .iter()
        .zip(sent)
        .map(|(route, &bpm)| Ma2RouteStatus {
            route_id: route.id.clone(),
            bpm,
        })
        .collect()
}

fn lost(error: &io::Error) -> SessionEnd {
    SessionEnd::Lost(format!("the connection to the console was lost: {error}"))
}

/// Has the OS look for a desk that vanished without closing (cable pulled),
/// and send each command at once.
fn configure(stream: &TcpStream, timings: &Timings) -> io::Result<()> {
    let keepalive = TcpKeepalive::new()
        .with_time(timings.keepalive_idle)
        .with_interval(timings.keepalive_interval);
    SockRef::from(stream).set_tcp_keepalive(&keepalive)?;
    if let Err(error) = link_timeout::set(stream, timings.unacknowledged) {
        // The output works without it; a dead link just takes longer to see.
        tracing::warn!(%error, "could not set the unacknowledged data timeout");
    }
    stream.set_nodelay(true)
}

/// Sends `bytes`, which the error never mentions.
async fn send(
    stream: &mut (impl AsyncWrite + Unpin),
    bytes: &[u8],
    timings: &Timings,
    inputs: &mut Inputs<'_>,
) -> Result<(), SessionEnd> {
    inputs
        .wait(timeout(timings.write, stream.write_all(bytes)))
        .await?
        .map_err(|_| SessionEnd::Lost("the console stopped responding".to_string()))?
        .map_err(|error| lost(&error))
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::net::Ipv4Addr;

    use decktector_core::model::{DeckState, PlayState};
    use tokio::net::TcpListener;

    use super::*;
    /// Bounds what must happen; never waited for in full by a passing test.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn deck(bpm: f64) -> DeckState {
        DeckState {
            deck_id: 1,
            play_state: PlayState::Playing,
            is_master: true,
            is_synced: false,
            is_on_air: false,
            pitch: 0.0,
            track_bpm: Some(bpm),
            effective_bpm: Some(bpm),
            beat_in_measure: None,
            track_id: None,
            playhead_ms: None,
            reported_at: 0.0,
            active_loop: None,
        }
    }

    /// Nobody asks for the last BPM again.
    fn inputs(handle: &EngineHandle, settings_rx: watch::Receiver<Settings>) -> Inputs<'_> {
        Inputs::new(handle, settings_rx, mpsc::channel(1).1)
    }

    #[test]
    fn default_timings() {
        assert_eq!(
            Timings::default(),
            Timings {
                connect: Duration::from_secs(5),
                greeting: Duration::from_millis(500),
                login_reply: Duration::from_secs(2),
                late_reply: Duration::from_secs(10),
                write: Duration::from_secs(5),
                retry: Duration::from_secs(3),
                refused_retry: Duration::from_secs(30),
                keepalive_idle: Duration::from_secs(5),
                keepalive_interval: Duration::from_secs(2),
                unacknowledged: Duration::from_secs(10),
            }
        );
    }

    #[tokio::test]
    async fn a_settings_change_ends_a_wait() {
        let handle = EngineHandle::new();
        let (settings_tx, settings_rx) = watch::channel(Settings::default());
        let mut inputs = inputs(&handle, settings_rx);

        let (outcome, ()) = tokio::join!(timeout(PATIENCE, inputs.wait(pending::<()>())), async {
            settings_tx.send_replace(Settings::default());
        });

        assert_eq!(outcome.unwrap(), Err(Interrupt::Reconfigured));
    }

    #[tokio::test]
    async fn the_end_of_the_engine_ends_a_wait() {
        let gone = EngineHandle::new();
        let handle = EngineHandle::new();
        let (_settings_tx, settings_rx) = watch::channel(Settings::default());
        let mut inputs = Inputs {
            feed: TempoFeed::new(&gone),
            ..inputs(&handle, settings_rx)
        };

        drop(gone);

        let outcome = timeout(PATIENCE, inputs.wait(pending::<()>())).await;
        assert_eq!(outcome.unwrap(), Err(Interrupt::EngineGone));
    }

    #[tokio::test]
    async fn the_decks_are_followed_during_a_wait() {
        let handle = EngineHandle::new();
        let (_settings_tx, settings_rx) = watch::channel(Settings::default());
        let mut inputs = inputs(&handle, settings_rx);
        handle.update_deck_state(deck(128.0));

        inputs.wait(std::future::ready(())).await.unwrap();

        let reading = inputs.reading();
        let master = reading.source(TempoSource::Master).unwrap();
        assert_eq!(master.bpm, Some(128.0));
    }

    #[tokio::test]
    async fn a_dead_connection_is_looked_for() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();

        configure(&stream, &Timings::default()).unwrap();

        let socket = SockRef::from(&stream);
        assert!(socket.keepalive().unwrap());
        assert!(stream.nodelay().unwrap());
        // Where they can be read back.
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let seconds = Duration::from_secs;
            assert_eq!(socket.tcp_keepalive_time().unwrap(), seconds(5));
            assert_eq!(socket.tcp_keepalive_interval().unwrap(), seconds(2));
            assert_eq!(link_timeout::get(&stream).unwrap(), seconds(10));
        }
    }

    #[tokio::test]
    async fn a_console_that_stopped_reading_does_not_block_a_write() {
        let handle = EngineHandle::new();
        let (_settings_tx, settings_rx) = watch::channel(Settings::default());
        let mut inputs = inputs(&handle, settings_rx);
        let timings = Timings {
            write: Duration::from_millis(20),
            ..Timings::default()
        };
        // Holds less than what is sent, and nobody reads the other end.
        let (mut stream, _unread) = tokio::io::duplex(4);

        let outcome = timeout(
            PATIENCE,
            send(&mut stream, b"secret", &timings, &mut inputs),
        )
        .await
        .unwrap();

        let Err(SessionEnd::Lost(message)) = outcome else {
            panic!("{outcome:?}");
        };
        assert!(!message.contains("secret"));
    }

    #[tokio::test]
    async fn a_settings_change_ends_a_stalled_write() {
        let handle = EngineHandle::new();
        let (settings_tx, settings_rx) = watch::channel(Settings::default());
        let mut inputs = inputs(&handle, settings_rx);
        let (mut stream, _unread) = tokio::io::duplex(4);
        let timings = Timings {
            write: Duration::from_secs(3600),
            ..Timings::default()
        };

        let (outcome, ()) = tokio::join!(
            timeout(
                PATIENCE,
                send(&mut stream, b"secret", &timings, &mut inputs)
            ),
            async {
                settings_tx.send_replace(Settings::default());
            }
        );

        assert_eq!(
            outcome.unwrap(),
            Err(SessionEnd::Interrupted(Interrupt::Reconfigured))
        );
    }
}
