//! End-to-end coverage of the remote WebSocket server: a real TCP
//! connection, through the token gate, onto the wire format.

use std::sync::Arc;
use std::time::Duration;

use decktector_core::sim::SimEngine;
use decktector_core::Engine;
use decktector_remote::server::{RemoteConfig, RemoteService};
use decktector_remote::wire::{RemoteMessage, LINEUP_CHANNEL, LOGO_CHANNEL, SNAPSHOT_CHANNEL};
use decktector_remote::{AssetSource, RemoteScreen};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

/// Number of simulated decks the test engine reports — arbitrary, just
/// needs to be a valid `SimEngine` configuration.
const TEST_DECK_COUNT: u8 = 2;

async fn start_test_service() -> (Arc<RemoteService>, u16) {
    start_test_service_with_token_gate(true).await
}

async fn start_test_service_with_token_gate(require_token: bool) -> (Arc<RemoteService>, u16) {
    let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(TEST_DECK_COUNT));
    let service = RemoteService::new(engine, AssetSource::DevServer(1420));

    service
        .clone()
        .set_config(RemoteConfig {
            enabled: true,
            port: 0,
            interface: String::new(),
            use_tls: false,
            max_clients: 4,
            require_token,
        })
        .await
        .expect("set_config does not fail on a successful bind");

    let status = service.status();
    assert!(
        status.listening,
        "service should report itself listening after a successful bind"
    );
    (service, status.port)
}

#[tokio::test]
async fn connecting_with_the_current_token_yields_a_snapshot_first() {
    let (service, port) = start_test_service().await;
    let token = service
        .status()
        .token
        .expect("a listening service has a token");

    let url = format!("ws://127.0.0.1:{port}/ws?token={token}");
    let (mut socket, _response) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .expect("connection attempt did not hang")
    .expect("the server accepted the connection");

    let first_frame = tokio::time::timeout(
        Duration::from_secs(5),
        futures_util::StreamExt::next(&mut socket),
    )
    .await
    .expect("a first frame arrived before the timeout")
    .expect("the socket did not close before sending anything")
    .expect("the frame was not a protocol error");

    let text = match first_frame {
        Message::Text(text) => text,
        other => panic!("expected a text frame, got {other:?}"),
    };
    let message: RemoteMessage =
        serde_json::from_str(&text).expect("the frame is a valid RemoteMessage");
    assert_eq!(message.channel, SNAPSHOT_CHANNEL);
}

#[tokio::test]
async fn connecting_without_a_token_is_rejected() {
    let (_service, port) = start_test_service().await;

    let url = format!("ws://127.0.0.1:{port}/ws");
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .expect("connection attempt did not hang");

    assert!(
        result.is_err(),
        "a missing token must not be allowed to upgrade to a WebSocket"
    );
}

#[tokio::test]
async fn connecting_with_the_wrong_token_is_rejected() {
    let (_service, port) = start_test_service().await;

    let url = format!("ws://127.0.0.1:{port}/ws?token=not-the-real-token");
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .expect("connection attempt did not hang");

    assert!(
        result.is_err(),
        "a wrong token must not be allowed to upgrade to a WebSocket"
    );
}

#[tokio::test]
async fn with_the_token_gate_off_no_token_is_handed_out_and_a_bare_socket_connects() {
    let (service, port) = start_test_service_with_token_gate(false).await;

    let status = service.status();
    assert!(!status.require_token);
    assert!(
        status.token.is_none(),
        "no token should be handed out while the gate is off"
    );

    let url = format!("ws://127.0.0.1:{port}/ws");
    let (mut socket, _response) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .expect("connection attempt did not hang")
    .expect("the server accepts a socket without a token while the gate is off");
    let _ = socket.close(None).await;
}

#[tokio::test]
async fn with_the_token_gate_off_track_endpoints_skip_the_gate() {
    let (_service, port) = start_test_service_with_token_gate(false).await;

    let status = get_status_line(port, "/track/999999/artwork").await;

    assert!(
        status.contains("404"),
        "expected the handler's 404 rather than the gate's 401, got: {status}"
    );
}

/// A minimal HTTP/1.1 GET over a raw TCP connection, just enough to read a
/// status line back — no need to pull in a full HTTP client crate for two
/// assertions.
async fn get_status_line(port: u16, path_and_query: &str) -> String {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(5),
        TcpStream::connect(("127.0.0.1", port)),
    )
    .await
    .expect("connect attempt did not hang")
    .expect("connects to the listening server");

    let request = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("request writes");

    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response))
        .await
        .expect("response arrives before the timeout")
        .expect("reading the response does not error");

    let text = String::from_utf8_lossy(&response);
    text.lines()
        .next()
        .expect("response has a status line")
        .to_string()
}

#[tokio::test]
async fn track_endpoints_require_the_token_like_every_other_remote_route() {
    let (_service, port) = start_test_service().await;

    let status = get_status_line(port, "/track/1/artwork").await;

    assert!(
        status.contains("401"),
        "expected a 401 without a token, got: {status}"
    );
}

#[tokio::test]
async fn an_unknown_tracks_artwork_and_waveform_are_not_found() {
    let (service, port) = start_test_service().await;
    let token = service
        .status()
        .token
        .expect("a listening service has a token");

    let artwork_status =
        get_status_line(port, &format!("/track/999999/artwork?token={token}")).await;
    let waveform_status =
        get_status_line(port, &format!("/track/999999/waveform?token={token}")).await;

    assert!(
        artwork_status.contains("404"),
        "expected a 404, got: {artwork_status}"
    );
    assert!(
        waveform_status.contains("404"),
        "expected a 404, got: {waveform_status}"
    );
}

#[tokio::test]
async fn max_clients_limit_is_enforced() {
    let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(TEST_DECK_COUNT));
    let service = RemoteService::new(engine, AssetSource::DevServer(1420));
    service
        .clone()
        .set_config(RemoteConfig {
            enabled: true,
            port: 0,
            interface: String::new(),
            use_tls: false,
            max_clients: 1,
            require_token: true,
        })
        .await
        .expect("service binds");

    let port = service.status().port;
    let token = service.status().token.expect("service has a token");

    // Client 1 connects successfully
    let url = format!("ws://127.0.0.1:{port}/ws?token={token}");
    let (mut socket1, _) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(&url),
    )
    .await
    .expect("client 1 did not hang")
    .expect("client 1 connects");

    // Client 2 should be rejected because max_clients == 1
    let client2_res = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(&url),
    )
    .await
    .expect("client 2 did not hang");

    assert!(
        client2_res.is_err(),
        "second connection must be rejected when max_clients is reached"
    );

    // Close client 1 so we cleanly finish
    let _ = socket1.close(None).await;
}

#[tokio::test]
async fn rotating_token_disconnects_connected_clients() {
    let (service, port) = start_test_service().await;
    let initial_token = service.status().token.expect("service has a token");

    let url = format!("ws://127.0.0.1:{port}/ws?token={initial_token}");
    let (mut socket, _) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .expect("client did not hang")
    .expect("client connects");

    // Read initial snapshot frame
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        futures_util::StreamExt::next(&mut socket),
    )
    .await
    .expect("frame arrived");

    // Rotate token on server
    service.regenerate_token();

    // The client socket should now receive a Close message or close immediately
    let next_frame = tokio::time::timeout(
        Duration::from_secs(5),
        futures_util::StreamExt::next(&mut socket),
    )
    .await
    .expect("frame or close arrived before timeout");

    match next_frame {
        Some(Ok(Message::Close(_))) | None => {
            // Expected: client disconnected on token rotation
        }
        other => panic!("expected close frame after token rotation, got: {other:?}"),
    }
}

#[tokio::test]
async fn tls_server_starts_and_reports_listening() {
    let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(TEST_DECK_COUNT));
    let service = RemoteService::new(engine, AssetSource::DevServer(1420));
    service
        .clone()
        .set_config(RemoteConfig {
            enabled: true,
            port: 0,
            interface: String::new(),
            use_tls: true,
            max_clients: 4,
            require_token: true,
        })
        .await
        .expect("TLS service binds successfully");

    let status = service.status();
    assert!(status.listening);
    assert!(status.use_tls);
    assert!(status.token.is_some());
    assert_ne!(status.port, 0);
}

async fn connect(service: &RemoteService, port: u16) -> TestSocket {
    let token = service
        .status()
        .token
        .expect("a listening service has a token");
    connect_as(&token, port).await
}

async fn connect_as(token: &str, port: u16) -> TestSocket {
    let url = format!("ws://127.0.0.1:{port}/ws?token={token}");
    let (socket, _response) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(url),
    )
    .await
    .expect("connection attempt did not hang")
    .expect("the server accepted the connection");
    socket
}

type TestSocket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

async fn next_message(socket: &mut TestSocket) -> RemoteMessage {
    let frame = tokio::time::timeout(
        Duration::from_secs(5),
        futures_util::StreamExt::next(socket),
    )
    .await
    .expect("a frame arrived before the timeout")
    .expect("the socket did not close")
    .expect("the frame was not a protocol error");
    match frame {
        Message::Text(text) => serde_json::from_str(&text).expect("a valid RemoteMessage"),
        other => panic!("expected a text frame, got {other:?}"),
    }
}

fn lineup(artist: &str) -> serde_json::Value {
    serde_json::json!({
        "slots": [{ "id": "a", "artist": artist, "note": "", "startOffset": 1200 }],
        "endOffset": null,
        "doorsOffset": null
    })
}

#[tokio::test]
async fn a_browser_gets_the_lineup_right_after_the_snapshot() {
    let (service, port) = start_test_service().await;
    service.hub().set_lineup(lineup("Opening act"));

    let mut socket = connect(&service, port).await;

    assert_eq!(next_message(&mut socket).await.channel, SNAPSHOT_CHANNEL);
    let message = next_message(&mut socket).await;
    assert_eq!(message.channel, LINEUP_CHANNEL);
    assert_eq!(message.payload, lineup("Opening act"));
}

#[tokio::test]
async fn a_lineup_edit_reaches_a_browser_already_connected() {
    let (service, port) = start_test_service().await;
    let mut socket = connect(&service, port).await;
    assert_eq!(next_message(&mut socket).await.channel, SNAPSHOT_CHANNEL);

    service.hub().set_lineup(lineup("Before"));
    service.hub().set_lineup(lineup("After"));

    assert_eq!(next_message(&mut socket).await.payload, lineup("Before"));
    assert_eq!(next_message(&mut socket).await.payload, lineup("After"));
}

#[tokio::test]
async fn the_logo_reaches_browsers_on_connect_and_on_every_change() {
    let (service, port) = start_test_service().await;
    service
        .hub()
        .set_logo(Some("data:image/png;base64,AA==".to_string()));

    let mut socket = connect(&service, port).await;
    assert_eq!(next_message(&mut socket).await.channel, SNAPSHOT_CHANNEL);
    let message = next_message(&mut socket).await;
    assert_eq!(message.channel, LOGO_CHANNEL);
    assert_eq!(message.payload, "data:image/png;base64,AA==");

    service.hub().set_logo(None);
    let message = next_message(&mut socket).await;
    assert_eq!(message.channel, LOGO_CHANNEL);
    assert!(message.payload.is_null());
}

fn screen(id: &str, code: &str) -> RemoteScreen {
    RemoteScreen {
        id: id.to_string(),
        name: format!("Screen {id}"),
        code: code.to_string(),
    }
}

/// Reads on until the server closes the connection.
async fn expect_closed(socket: &mut TestSocket) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(frame)) = futures_util::StreamExt::next(socket).await {
            if matches!(frame, Message::Close(_)) {
                break;
            }
        }
    })
    .await
    .expect("the server closed the connection");
}

#[tokio::test]
async fn a_named_screen_stays_connected_when_the_guest_link_is_rotated() {
    let (service, port) = start_test_service().await;
    service
        .set_screens(vec![screen("a", "lights")])
        .expect("valid screens");
    let mut guest = connect(&service, port).await;
    let mut lights = connect_as("lights", port).await;
    assert_eq!(next_message(&mut lights).await.channel, SNAPSHOT_CHANNEL);

    service.regenerate_token();

    expect_closed(&mut guest).await;
    service.hub().set_lineup(lineup("Still here"));
    assert_eq!(
        next_message(&mut lights).await.payload,
        lineup("Still here")
    );
}

#[tokio::test]
async fn a_named_screens_code_outlives_a_restart_of_the_server() {
    let (service, _) = start_test_service().await;
    service
        .set_screens(vec![screen("a", "lights")])
        .expect("valid screens");

    service
        .clone()
        .set_config(RemoteConfig {
            enabled: true,
            port: 0,
            interface: String::new(),
            use_tls: false,
            max_clients: 4,
            require_token: true,
        })
        .await
        .expect("restarts");

    let mut lights = connect_as("lights", service.status().port).await;
    assert_eq!(next_message(&mut lights).await.channel, SNAPSHOT_CHANNEL);
}

#[tokio::test]
async fn removing_a_named_screen_disconnects_it_and_no_other() {
    let (service, port) = start_test_service().await;
    service
        .set_screens(vec![screen("a", "lights"), screen("b", "stage")])
        .expect("valid screens");
    let mut lights = connect_as("lights", port).await;
    let mut stage = connect_as("stage", port).await;
    assert_eq!(next_message(&mut stage).await.channel, SNAPSHOT_CHANNEL);

    service
        .set_screens(vec![screen("b", "stage")])
        .expect("valid screens");

    expect_closed(&mut lights).await;
    service.hub().set_lineup(lineup("On stage"));
    assert_eq!(next_message(&mut stage).await.payload, lineup("On stage"));
    let status = get_status_line(port, "/screen?token=lights").await;
    assert!(status.contains("401"), "got: {status}");
}
