//! The grandMA2 password shows up nowhere but on the wire, even when the
//! console echoes it back.
//!
//! Alone in this file on purpose: `tracing` remembers, for the whole
//! process, which traces nobody listens to, so tests running beside this one
//! could hide some from it. The other tests are in `src/ma2/tests.rs`.

use std::io::Write;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use decktector_core::model::{DeckState, PlayState};
use decktector_core::{Engine, EngineHandle};
use decktector_tempo::{
    Ma2OutputConfig, Ma2OutputService, Ma2OutputStatus, Ma2State, Password, SpeedMasterRoute,
    TempoSource,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio::time::timeout;

/// Bounds what must happen; never waited for in full by a passing test.
const PATIENCE: Duration = Duration::from_secs(10);
const PASSWORD: &str = "hunter2-pass";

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

/// Collects formatted traces.
#[derive(Clone, Default)]
struct Traces(Arc<Mutex<Vec<u8>>>);

impl Write for Traces {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn playing_master(bpm: f64) -> DeckState {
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

fn password() -> Option<Password> {
    Some(Password::new(PASSWORD.to_string()).unwrap())
}

async fn next_line(connection: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    timeout(PATIENCE, connection.read_line(&mut line))
        .await
        .expect("a command")
        .unwrap();
    line
}

/// Accepts a connection and echoes its login, followed by `answer`.
async fn echo_login(listener: &TcpListener, answer: &str) -> BufReader<TcpStream> {
    let (stream, _) = timeout(PATIENCE, listener.accept())
        .await
        .expect("a connection")
        .unwrap();
    let mut connection = BufReader::new(stream);
    let login = next_line(&mut connection).await;
    assert_eq!(login, format!("Login \"vj\" \"{PASSWORD}\"\r\n"));
    connection
        .write_all(format!("{login}{answer}").as_bytes())
        .await
        .unwrap();
    connection
}

/// Moves every status up to the first in `state` to `seen`.
async fn wait_for_state(
    status_rx: &mut broadcast::Receiver<Ma2OutputStatus>,
    seen: &mut Vec<Ma2OutputStatus>,
    state: Ma2State,
) {
    loop {
        let status = timeout(PATIENCE, status_rx.recv())
            .await
            .unwrap_or_else(|_| panic!("no {state:?} after {seen:?}"))
            .unwrap();
        seen.push(status.clone());
        if status.state == state {
            return;
        }
    }
}

#[tokio::test]
async fn an_echoed_login_never_leaks_the_password() {
    let traces = Traces::default();
    let writer = traces.clone();
    // This thread's only, which is where the test's runtime runs it all.
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .finish(),
    );
    let console = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let engine = Arc::new(FakeEngine {
        handle: EngineHandle::new(),
    });
    engine.handle.update_deck_state(playing_master(128.0));
    let service = Ma2OutputService::new(engine.clone());
    let mut status_rx = service.subscribe();
    let mut statuses = Vec::new();
    service.set_password(password());
    service.set_config(Ma2OutputConfig {
        enabled: true,
        host: Ipv4Addr::LOCALHOST.to_string(),
        port: console.local_addr().unwrap().port(),
        user: "vj".to_string(),
        routes: vec![SpeedMasterRoute {
            id: "r1".to_string(),
            source: TempoSource::Master,
            speed_master: 1,
        }],
    });
    tokio::spawn(service.clone().run());

    // Echoed and accepted, then cut off.
    let mut connection = echo_login(&console, "Logged in as User 'vj'\r\n").await;
    assert_eq!(
        next_line(&mut connection).await,
        "SpecialMaster 3.1 At 128\r\n"
    );
    wait_for_state(&mut status_rx, &mut statuses, Ma2State::Connected).await;
    drop(connection);
    wait_for_state(&mut status_rx, &mut statuses, Ma2State::Disconnected).await;

    // Echoed and refused. Setting the password again skips the retry delay.
    service.set_password(password());
    let _connection = echo_login(&console, "Error #43: LOGIN NEEDED\r\n").await;
    wait_for_state(&mut status_rx, &mut statuses, Ma2State::LoginRefused).await;

    let traces = String::from_utf8(traces.0.lock().unwrap().clone()).unwrap();
    assert!(traces.contains("LoginRefused"), "nothing captured");
    let json = serde_json::to_string(&statuses).unwrap();
    for (place, text) in [
        ("statuses", format!("{statuses:?}")),
        ("serialized statuses", json),
        ("traces", traces),
    ] {
        assert!(!text.contains(PASSWORD), "password in the {place}");
        assert!(!text.contains("Login \""), "login line in the {place}");
    }
}
