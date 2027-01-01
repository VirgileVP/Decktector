//! End to end: deck states pushed into a fake engine come out as commands on
//! a fake console. Inside the crate rather than in `tests/`, to shorten the
//! delays ([`Timings`]) without making them public. The one about leaks is in
//! `tests/ma2_output.rs`.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use decktector_core::model::{DeckId, DeckState, PlayState};
use decktector_core::{Engine, EngineHandle};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::timeout;

use super::session::Timings;
use super::*;
use crate::config::TempoSource;

/// Bounds what must happen; never waited for in full by a passing test.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long nothing must happen.
const QUIET_PERIOD: Duration = Duration::from_millis(100);
/// A delay no test waits for.
const NEVER: Duration = Duration::from_secs(3600);
const PASSWORD: &str = "hunter2-pass";
const LOGIN: &str = "Login \"vj\" \"hunter2-pass\"";

struct FakeEngine {
    handle: EngineHandle,
}

#[async_trait]
impl Engine for FakeEngine {
    async fn start(&self) -> anyhow::Result<()> {
        Ok(())
    }

    async fn stop(&self) -> anyhow::Result<()> {
        Ok(())
    }

    fn handle(&self) -> &EngineHandle {
        &self.handle
    }
}

/// Retries at once, but waits for the login's answer as long as it takes.
fn quick_retry() -> Timings {
    Timings {
        greeting: Duration::from_millis(10),
        login_reply: NEVER,
        retry: Duration::from_millis(20),
        refused_retry: NEVER,
        ..Timings::default()
    }
}

/// Soon gives up on the login's answer; never retries.
fn impatient() -> Timings {
    Timings {
        greeting: Duration::from_millis(10),
        login_reply: Duration::from_millis(50),
        retry: NEVER,
        refused_retry: NEVER,
        ..Timings::default()
    }
}

/// A localhost TCP server standing in for the desk.
struct Console {
    listener: TcpListener,
}

impl Console {
    async fn start() -> Self {
        Self {
            listener: TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap(),
        }
    }

    fn address(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    async fn accept(&self) -> Connection {
        let (stream, _) = timeout(PATIENCE, self.listener.accept())
            .await
            .expect("a connection")
            .unwrap();
        Connection {
            stream: BufReader::new(stream),
        }
    }

    /// Accepts a connection and its login.
    async fn accept_login(&self) -> Connection {
        let mut connection = self.accept().await;
        assert_eq!(connection.next_line().await, LOGIN);
        connection.reply("Logged in as User 'vj'\r\n").await;
        connection
    }
}

struct Connection {
    stream: BufReader<TcpStream>,
}

impl Connection {
    /// The next command, which must end with CR LF, without it.
    async fn next_line(&mut self) -> String {
        let mut line = String::new();
        timeout(PATIENCE, self.stream.read_line(&mut line))
            .await
            .expect("a command")
            .unwrap();
        line.strip_suffix("\r\n")
            .unwrap_or_else(|| panic!("not a whole command: {line:?}"))
            .to_string()
    }

    async fn reply(&mut self, text: &str) {
        self.stream.write_all(text.as_bytes()).await.unwrap();
    }

    async fn assert_quiet(&mut self) {
        let mut line = String::new();
        let read = timeout(QUIET_PERIOD, self.stream.read_line(&mut line)).await;
        assert!(read.is_err(), "unexpected {line:?}");
    }

    /// Waits for the other side to hang up, sending nothing more.
    async fn assert_closed(&mut self) {
        let mut rest = Vec::new();
        let read = timeout(PATIENCE, self.stream.read_to_end(&mut rest))
            .await
            .expect("the connection to be closed");
        // Closing with unread data resets the connection: closed as well.
        assert!(read.is_err() || rest.is_empty(), "unexpected data");
    }
}

fn playing(deck_id: DeckId, bpm: f64) -> DeckState {
    DeckState {
        deck_id,
        play_state: PlayState::Playing,
        is_master: deck_id == 1,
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

fn paused(deck_id: DeckId, bpm: f64) -> DeckState {
    DeckState {
        play_state: PlayState::Paused,
        ..playing(deck_id, bpm)
    }
}

fn route(id: &str, source: TempoSource, speed_master: u8) -> SpeedMasterRoute {
    SpeedMasterRoute {
        id: id.to_string(),
        source,
        speed_master,
    }
}

/// The master's tempo on Speed Master 3.1.
fn config(address: SocketAddr) -> Ma2OutputConfig {
    Ma2OutputConfig {
        enabled: true,
        host: address.ip().to_string(),
        port: address.port(),
        user: "vj".to_string(),
        routes: vec![route("r1", TempoSource::Master, 1)],
    }
}

fn password(value: &str) -> Option<Password> {
    Some(Password::new(value.to_string()).unwrap())
}

struct Rig {
    engine: Arc<FakeEngine>,
    service: Arc<Ma2OutputService>,
}

impl Rig {
    /// A running service with `config` and [`PASSWORD`] applied.
    fn start(config: Ma2OutputConfig, timings: Timings) -> Self {
        let engine = Arc::new(FakeEngine {
            handle: EngineHandle::new(),
        });
        let service = Ma2OutputService::with_timings(engine.clone(), timings);
        service.set_password(password(PASSWORD));
        service.set_config(config);
        tokio::spawn(service.clone().run());
        Self { engine, service }
    }

    fn update_deck(&self, deck: DeckState) {
        self.engine.handle.update_deck_state(deck);
    }

    async fn wait_for(&self, predicate: impl Fn(&Ma2OutputStatus) -> bool) -> Ma2OutputStatus {
        let mut status_rx = self.service.subscribe();
        let current = self.service.status();
        if predicate(&current) {
            return current;
        }
        timeout(PATIENCE, async {
            loop {
                let status = status_rx.recv().await.unwrap();
                if predicate(&status) {
                    return status;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("still {:?}", self.service.status()))
    }

    async fn wait_for_state(&self, state: Ma2State) -> Ma2OutputStatus {
        self.wait_for(|status| status.state == state).await
    }
}

fn sent(route_id: &str, bpm: u16) -> Ma2RouteStatus {
    Ma2RouteStatus {
        route_id: route_id.to_string(),
        bpm: Some(bpm),
    }
}

#[tokio::test]
async fn logs_in_then_sends_the_bpm() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    rig.update_deck(playing(1, 127.6));

    let mut connection = console.accept().await;
    assert_eq!(connection.next_line().await, LOGIN);
    // Not before the desk has answered.
    connection.assert_quiet().await;
    assert_eq!(rig.service.status().state, Ma2State::Connecting);

    connection.reply("Logged in as User 'vj'\r\n").await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
    let status = rig.wait_for(|status| !status.routes.is_empty()).await;
    assert_eq!(status.state, Ma2State::Connected);
    assert_eq!(status.message, None);
    rig.wait_for(|status| status.routes == [sent("r1", 128)])
        .await;
}

#[tokio::test]
async fn an_answer_cut_by_telnet_and_ansi_sequences_is_understood() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());

    let mut connection = console.accept().await;
    connection.next_line().await;
    for part in [
        &b"\xff\xfb"[..],
        b"\x01\x1b[3",
        b"2mLogged",
        b" in\x1b[0m a",
        b"s User 'vj'",
    ] {
        connection.stream.write_all(part).await.unwrap();
        connection.stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
    }

    rig.wait_for_state(Ma2State::Connected).await;
    // The telnet option was not answered.
    connection.assert_quiet().await;
}

#[tokio::test]
async fn without_a_password_logs_in_with_an_empty_one() {
    let console = Console::start().await;
    let rig = Rig::start(Ma2OutputConfig::default(), quick_retry());
    rig.service.set_password(None);
    rig.service.set_config(config(console.address()));

    let mut connection = console.accept().await;
    assert_eq!(connection.next_line().await, "Login \"vj\" \"\"");
}

#[tokio::test]
async fn sends_nothing_while_the_rounded_bpm_is_unchanged() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;

    rig.update_deck(playing(1, 127.6));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
    rig.update_deck(playing(1, 128.2));
    connection.assert_quiet().await;

    rig.update_deck(playing(1, 128.7));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 129");
}

#[tokio::test]
async fn routes_two_decks_to_two_speed_masters() {
    let console = Console::start().await;
    let rig = Rig::start(
        Ma2OutputConfig {
            routes: vec![
                route("a", TempoSource::Deck { deck_id: 1 }, 1),
                route("b", TempoSource::Deck { deck_id: 2 }, 16),
            ],
            ..config(console.address())
        },
        quick_retry(),
    );
    let mut connection = console.accept_login().await;

    rig.update_deck(playing(1, 120.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 120");
    rig.update_deck(playing(2, 140.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.16 At 140");
    rig.wait_for(|status| status.routes == [sent("a", 120), sent("b", 140)])
        .await;
}

#[tokio::test]
async fn decks_that_change_during_a_send_are_not_forgotten() {
    // In either order: the change missed may be for the route being sent, a
    // later one or an earlier one.
    for burst in [[(1, 120.0), (2, 140.0)], [(2, 140.0), (1, 120.0)]] {
        let console = Console::start().await;
        let rig = Rig::start(
            Ma2OutputConfig {
                routes: vec![
                    route("a", TempoSource::Deck { deck_id: 1 }, 1),
                    route("b", TempoSource::Deck { deck_id: 2 }, 2),
                ],
                ..config(console.address())
            },
            quick_retry(),
        );
        let mut connection = console.accept_login().await;
        rig.wait_for_state(Ma2State::Connected).await;

        for (deck_id, bpm) in burst {
            rig.update_deck(playing(deck_id, bpm));
        }

        let mut lines = [connection.next_line().await, connection.next_line().await];
        lines.sort();
        assert_eq!(
            lines,
            ["SpecialMaster 3.1 At 120", "SpecialMaster 3.2 At 140"]
        );
        rig.wait_for(|status| status.routes == [sent("a", 120), sent("b", 140)])
            .await;
    }
}

#[tokio::test]
async fn a_paused_deck_sends_nothing() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;

    rig.update_deck(paused(1, 128.0));
    connection.assert_quiet().await;
    rig.update_deck(playing(1, 128.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");

    rig.update_deck(paused(1, 90.0));
    connection.assert_quiet().await;
    // The desk still has it: no need to say it again.
    rig.update_deck(playing(1, 128.0));
    connection.assert_quiet().await;
}

#[tokio::test]
async fn a_bpm_that_is_no_tempo_is_not_sent() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;

    for bpm in [0.0, f64::NAN, 1000.0] {
        rig.update_deck(playing(1, bpm));
    }
    connection.assert_quiet().await;
    rig.update_deck(playing(1, 999.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 999");
}

#[tokio::test]
async fn reconnects_and_resends_after_the_console_restarts() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    rig.update_deck(playing(1, 128.0));
    let mut connection = console.accept_login().await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");

    drop(connection);

    // Seen as lost until the desk has let us in again.
    let mut connection = console.accept().await;
    let status = rig.wait_for_state(Ma2State::Disconnected).await;
    assert!(status.message.is_some());
    assert!(status.routes.is_empty());
    assert_eq!(connection.next_line().await, LOGIN);
    connection.reply("Logged in as User 'vj'\r\n").await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
    rig.wait_for_state(Ma2State::Connected).await;
}

#[tokio::test]
async fn connects_when_the_console_starts_late() {
    // Bound but not listening: nobody can connect, yet the port is kept. Some
    // systems refuse the connection, others (macOS) leave it unanswered.
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let timings = Timings {
        connect: Duration::from_millis(100),
        ..quick_retry()
    };
    let rig = Rig::start(config(socket.local_addr().unwrap()), timings);
    rig.update_deck(playing(1, 100.0));
    let status = rig.wait_for_state(Ma2State::Disconnected).await;
    assert!(status.message.is_some());
    // Followed while the desk is away.
    rig.update_deck(playing(1, 128.0));

    let console = Console {
        listener: socket.listen(8).unwrap(),
    };
    let mut connection = console.accept_login().await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
}

#[tokio::test]
async fn an_absent_console_is_reported() {
    // A reserved port nothing listens on.
    let address = (Ipv4Addr::LOCALHOST, 1).into();
    let rig = Rig::start(config(address), impatient());

    let status = rig.wait_for_state(Ma2State::Disconnected).await;

    let message = status.message.unwrap();
    assert!(
        message.starts_with("could not connect to 127.0.0.1:1: "),
        "{message}"
    );
}

#[tokio::test]
async fn a_refused_login_is_reported_and_sends_no_bpm() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    rig.update_deck(playing(1, 128.0));

    let mut connection = console.accept().await;
    connection.next_line().await;
    connection.reply("Error #43: LOGIN NEEDED\r\n").await;

    connection.assert_closed().await;
    let status = rig.wait_for_state(Ma2State::LoginRefused).await;
    assert!(status.message.is_some());
    assert!(status.routes.is_empty());
}

#[tokio::test]
async fn a_refused_login_is_tried_again_later() {
    let console = Console::start().await;
    let timings = Timings {
        refused_retry: Duration::from_millis(20),
        retry: NEVER,
        ..quick_retry()
    };
    let rig = Rig::start(config(console.address()), timings);
    let mut connection = console.accept().await;
    connection.next_line().await;
    connection.reply("Error #43: LOGIN NEEDED\r\n").await;

    console.accept_login().await;
    rig.wait_for_state(Ma2State::Connected).await;
}

#[tokio::test]
async fn a_new_password_is_tried_at_once() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept().await;
    connection.next_line().await;
    connection.reply("Error #43: LOGIN NEEDED\r\n").await;
    rig.wait_for_state(Ma2State::LoginRefused).await;

    rig.service.set_password(password("other"));

    let mut connection = console.accept().await;
    assert_eq!(connection.next_line().await, "Login \"vj\" \"other\"");
}

#[tokio::test]
async fn an_unchanged_password_keeps_the_connection() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;
    rig.wait_for_state(Ma2State::Connected).await;

    rig.service.set_password(password(PASSWORD));

    connection.assert_quiet().await;
    rig.update_deck(playing(1, 128.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
}

#[tokio::test]
async fn a_new_password_reconnects() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;
    rig.wait_for_state(Ma2State::Connected).await;

    rig.service.set_password(password("other"));

    connection.assert_closed().await;
    let mut connection = console.accept().await;
    assert_eq!(connection.next_line().await, "Login \"vj\" \"other\"");
}

/// What a grandMA2 onPC says before anyone logged in.
const GREETING: &str = "Logged in as User 'guest'\n\r\r [Channel]>Please login !\r\n";

#[tokio::test]
async fn being_let_in_as_guest_is_not_being_logged_in() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    rig.update_deck(playing(1, 128.0));
    let mut connection = console.accept().await;
    connection.reply(GREETING).await;
    assert_eq!(connection.next_line().await, LOGIN);
    connection.assert_quiet().await;
    assert_eq!(rig.service.status().state, Ma2State::Connecting);

    connection
        .reply("Error : Login \"vj\" \"x\"\n\rError #72: COMMAND NOT EXECUTED\n\r")
        .await;

    rig.wait_for_state(Ma2State::LoginRefused).await;
}

#[tokio::test]
async fn telnet_disabled_on_the_console_is_explained() {
    let console = Console::start().await;
    let timings = Timings {
        greeting: PATIENCE,
        ..impatient()
    };
    let rig = Rig::start(config(console.address()), timings);

    let mut connection = console.accept().await;
    connection.reply("\nRemote commandline disabled\n\r").await;
    drop(connection);

    let status = rig.wait_for_state(Ma2State::Disconnected).await;
    assert!(status.message.unwrap().contains("Telnet is disabled"));
}

#[tokio::test]
async fn an_unknown_reply_still_sends_and_reports_unconfirmed() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), impatient());
    rig.update_deck(playing(1, 128.0));

    let mut connection = console.accept().await;
    connection.next_line().await;
    connection.reply("Welcome\r\n[Channel]>").await;

    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
    let status = rig.wait_for_state(Ma2State::LoginUnconfirmed).await;
    assert!(status.message.is_some());
}

#[tokio::test]
async fn a_late_answer_still_counts() {
    for (reply, state) in [
        ("Error #43: LOGIN NEEDED\r\n", Ma2State::LoginRefused),
        ("Logged in as User 'vj'\r\n", Ma2State::Connected),
    ] {
        let console = Console::start().await;
        let rig = Rig::start(config(console.address()), impatient());
        let mut connection = console.accept().await;
        connection.next_line().await;
        rig.wait_for_state(Ma2State::LoginUnconfirmed).await;

        connection.reply(reply).await;

        rig.wait_for_state(state).await;
    }
}

#[tokio::test]
async fn an_answer_that_comes_too_late_is_ignored() {
    let console = Console::start().await;
    let window = Duration::from_millis(100);
    let timings = Timings {
        late_reply: window,
        ..impatient()
    };
    let rig = Rig::start(config(console.address()), timings);
    let mut connection = console.accept().await;
    connection.next_line().await;
    rig.wait_for_state(Ma2State::LoginUnconfirmed).await;
    tokio::time::sleep(window).await;

    connection.reply("Error #43: LOGIN NEEDED\r\n").await;

    // Still open, and still in use.
    connection.assert_quiet().await;
    rig.update_deck(playing(1, 128.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
    assert_eq!(rig.service.status().state, Ma2State::LoginUnconfirmed);
}

#[tokio::test]
async fn a_chatty_console_does_not_end_the_session() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;

    // Far more than the socket buffers hold: it must be read to get through.
    let chatter = vec![b'.'; 16 * 1024 * 1024];
    timeout(PATIENCE, connection.stream.write_all(&chatter))
        .await
        .expect("the console's output to be read")
        .unwrap();

    rig.update_deck(playing(1, 128.0));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");
}

#[tokio::test]
async fn a_config_change_reopens_the_session_and_the_same_config_does_not() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    rig.update_deck(playing(1, 128.0));
    let mut connection = console.accept_login().await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 128");

    rig.service.set_config(config(console.address()));
    connection.assert_quiet().await;

    let mut changed = config(console.address());
    changed.routes[0].speed_master = 4;
    rig.service.set_config(changed);
    connection.assert_closed().await;
    let mut connection = console.accept_login().await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.4 At 128");
}

#[tokio::test]
async fn disabling_closes_the_session() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = console.accept_login().await;
    rig.wait_for_state(Ma2State::Connected).await;

    rig.service.set_config(Ma2OutputConfig {
        enabled: false,
        ..config(console.address())
    });

    connection.assert_closed().await;
    assert_eq!(
        rig.wait_for_state(Ma2State::Off).await,
        Ma2OutputStatus::default()
    );
}

#[tokio::test]
async fn an_unusable_config_is_reported_until_it_is_fixed() {
    let console = Console::start().await;
    let rig = Rig::start(
        Ma2OutputConfig {
            routes: vec![
                route("r1", TempoSource::Master, 1),
                route("r2", TempoSource::Deck { deck_id: 2 }, 1),
            ],
            ..config(console.address())
        },
        quick_retry(),
    );
    let status = rig.wait_for_state(Ma2State::Invalid).await;
    assert_eq!(
        status.message.as_deref(),
        Some("Speed Master 3.1 is used more than once")
    );

    rig.service.set_config(config(console.address()));
    console.accept_login().await;
}

/// Plays the master at 124 BPM on a desk just logged in to, then stops it.
async fn stopped_after_124(console: &Console, rig: &Rig) -> Connection {
    rig.update_deck(playing(1, 124.0));
    let mut connection = console.accept_login().await;
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 124");
    rig.update_deck(paused(1, 124.0));
    rig.wait_for(|status| status.resend == Ma2Resend::Ready { bpm: 124 })
        .await;
    connection
}

#[tokio::test]
async fn resends_the_last_master_bpm_each_time_it_is_asked() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = stopped_after_124(&console, &rig).await;
    connection.assert_quiet().await;

    for _ in 0..2 {
        assert_eq!(rig.service.resend_master_bpm().await, Some(124));
        assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 124");
    }
    connection.assert_quiet().await;
}

#[tokio::test]
async fn a_resend_leaves_the_speed_masters_of_single_decks_alone() {
    let console = Console::start().await;
    let rig = Rig::start(
        Ma2OutputConfig {
            routes: vec![
                route("m", TempoSource::Master, 1),
                route("d", TempoSource::Deck { deck_id: 1 }, 2),
                route("n", TempoSource::Master, 3),
            ],
            ..config(console.address())
        },
        quick_retry(),
    );
    rig.update_deck(playing(1, 124.0));
    let mut connection = console.accept_login().await;
    for _ in 0..3 {
        connection.next_line().await;
    }
    rig.update_deck(paused(1, 124.0));
    rig.wait_for(|status| status.resend == Ma2Resend::Ready { bpm: 124 })
        .await;

    assert_eq!(rig.service.resend_master_bpm().await, Some(124));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 124");
    assert_eq!(connection.next_line().await, "SpecialMaster 3.3 At 124");
    connection.assert_quiet().await;
}

#[tokio::test]
async fn no_resend_while_any_deck_plays_or_is_on_air() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let mut connection = stopped_after_124(&console, &rig).await;

    let on_air = DeckState {
        is_on_air: true,
        ..paused(2, 90.0)
    };
    for in_use in [playing(2, 90.0), on_air] {
        rig.update_deck(in_use);
        rig.wait_for(|status| status.resend == Ma2Resend::DecksInUse)
            .await;
        assert_eq!(rig.service.resend_master_bpm().await, None);

        rig.update_deck(paused(2, 90.0));
        rig.wait_for(|status| status.resend == Ma2Resend::Ready { bpm: 124 })
            .await;
    }
    connection.assert_quiet().await;
}

#[tokio::test]
async fn the_last_bpm_outlives_the_deck_and_the_connection() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    let connection = stopped_after_124(&console, &rig).await;

    rig.engine
        .handle
        .device_disconnected(decktector_core::model::DeviceInfo {
            deck_id: 1,
            name: "CDJ".to_string(),
            ip: "10.0.0.1".to_string(),
        });
    drop(connection);

    let mut connection = console.accept_login().await;
    rig.wait_for(|status| {
        status.routes.iter().all(|route| route.bpm.is_none())
            && status.resend == Ma2Resend::Ready { bpm: 124 }
    })
    .await;
    // Not by itself.
    connection.assert_quiet().await;
    assert_eq!(rig.service.resend_master_bpm().await, Some(124));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 124");
}

#[tokio::test]
async fn a_bpm_played_before_the_output_was_on_can_be_resent() {
    let console = Console::start().await;
    let rig = Rig::start(Ma2OutputConfig::default(), quick_retry());
    assert_eq!(rig.service.resend_master_bpm().await, None);
    // Lets the service start: it only remembers what it saw playing.
    tokio::time::sleep(QUIET_PERIOD).await;
    rig.update_deck(playing(1, 124.0));
    rig.update_deck(paused(1, 124.0));
    tokio::time::sleep(QUIET_PERIOD).await;

    rig.service.set_config(config(console.address()));
    let mut connection = console.accept_login().await;
    rig.wait_for(|status| status.resend == Ma2Resend::Ready { bpm: 124 })
        .await;
    assert_eq!(rig.service.resend_master_bpm().await, Some(124));
    assert_eq!(connection.next_line().await, "SpecialMaster 3.1 At 124");
}

#[tokio::test]
async fn says_why_nothing_can_be_resent() {
    let console = Console::start().await;
    let rig = Rig::start(config(console.address()), quick_retry());
    // A track loaded on the master is not a tempo it played.
    rig.update_deck(paused(1, 124.0));
    let _connection = console.accept_login().await;
    rig.wait_for(|status| status.resend == Ma2Resend::NoBpmYet)
        .await;
    assert_eq!(rig.service.resend_master_bpm().await, None);

    rig.service.set_config(Ma2OutputConfig {
        routes: vec![route("d", TempoSource::Deck { deck_id: 1 }, 1)],
        ..config(console.address())
    });
    let _connection = console.accept_login().await;
    rig.wait_for(|status| status.resend == Ma2Resend::NoMasterRoute)
        .await;
}
