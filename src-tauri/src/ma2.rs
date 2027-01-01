//! Bridges [`decktector_tempo::Ma2OutputService`] to the renderer: one event
//! channel for status ticks, and the commands the settings panel calls.
//!
//! Mirrors `tempo.rs`. The password is one of the app's settings, kept by the
//! renderer: it arrives with each config and is never sent back.

use std::sync::Arc;

use decktector_tempo::{Ma2OutputConfig, Ma2OutputService, Ma2OutputStatus, Password};
use tauri::{AppHandle, Emitter, State};
use tokio::sync::broadcast::error::RecvError;

/// Renderer's subscription key for [`Ma2OutputStatus`] ticks.
const STATUS_CHANNEL: &str = "tempo:ma2-status";

/// Subscribes to the service and forwards its status ticks for the lifetime
/// of the app.
pub fn forward_to_renderer(app: AppHandle, service: Arc<Ma2OutputService>) {
    let mut statuses = service.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            match statuses.recv().await {
                Ok(status) => {
                    if let Err(error) = app.emit(STATUS_CHANNEL, status) {
                        tracing::error!(%error, "failed to emit a grandMA2 output status tick");
                    }
                }
                // The renderer re-hydrates from `ma2_output_status` on the
                // next tick, so a dropped burst costs freshness, not coherence.
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(
                        missed,
                        "renderer bridge fell behind the grandMA2 output service"
                    )
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// Current status, for hydrating a fresh renderer.
#[tauri::command]
pub fn ma2_output_status(service: State<'_, Arc<Ma2OutputService>>) -> Ma2OutputStatus {
    service.status()
}

/// Applies the settings chosen in the settings panel; the renderer sends all
/// of them on every change. Fails only on a password that cannot be sent,
/// which also stops the output. What is unusable in the config is reported
/// through the status.
///
/// Not `async`, on purpose: calls run one at a time, so one call's password
/// cannot end up with another's config.
#[tauri::command]
pub fn set_ma2_output_config(
    service: State<'_, Arc<Ma2OutputService>>,
    config: Ma2OutputConfig,
    password: String,
) -> Result<(), String> {
    apply(&service, config, password)
}

/// Sends the master's last BPM to the desk again. Returns the BPM sent, or
/// `None` if none was: the status says whether it is possible.
#[tauri::command]
pub async fn resend_ma2_master_bpm(
    service: State<'_, Arc<Ma2OutputService>>,
) -> Result<Option<u16>, ()> {
    Ok(service.resend_master_bpm().await)
}

/// The password goes first: the other way round, the first login would go
/// without it.
fn apply(
    service: &Ma2OutputService,
    mut config: Ma2OutputConfig,
    password: String,
) -> Result<(), String> {
    let outcome = match Password::new(password) {
        Ok(password) => {
            service.set_password(Some(password));
            Ok(())
        }
        // Stopped, rather than left running on the previous password.
        Err(problem) => {
            config.enabled = false;
            Err(problem.to_string())
        }
    };
    service.set_config(config);
    outcome
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::sync::Arc;
    use std::time::Duration;

    use decktector_core::sim::SimEngine;
    use decktector_tempo::{Ma2OutputStatus, Ma2State, SpeedMasterRoute, TempoSource};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::time::timeout;

    use super::*;

    /// Bounds what must happen; never waited for in full by a passing test.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn config(port: u16) -> Ma2OutputConfig {
        Ma2OutputConfig {
            enabled: true,
            host: Ipv4Addr::LOCALHOST.to_string(),
            port,
            user: "vj".to_string(),
            routes: vec![SpeedMasterRoute {
                id: "r1".to_string(),
                source: TempoSource::Master,
                speed_master: 1,
            }],
        }
    }

    /// Accepts a connection, checks its login line and lets it in.
    async fn accept_login(console: &TcpListener, password: &str) -> BufReader<TcpStream> {
        let (stream, _) = timeout(PATIENCE, console.accept())
            .await
            .expect("a connection")
            .unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        timeout(PATIENCE, stream.read_line(&mut line))
            .await
            .expect("a login")
            .unwrap();
        assert_eq!(line, format!("Login \"vj\" \"{password}\"\r\n"));
        stream
            .write_all(b"Logged in as User 'vj'\r\n")
            .await
            .unwrap();
        stream
    }

    async fn wait_for_state(service: &Ma2OutputService, state: Ma2State) -> Ma2OutputStatus {
        timeout(PATIENCE, async {
            while service.status().state != state {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            service.status()
        })
        .await
        .unwrap_or_else(|_| panic!("still {:?}", service.status()))
    }

    #[tokio::test]
    async fn an_unusable_password_is_reported_and_stops_the_output() {
        let console = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let config = config(console.local_addr().unwrap().port());
        let service = Ma2OutputService::new(Arc::new(SimEngine::new(2)));
        tokio::spawn(service.clone().run());

        apply(&service, config.clone(), "first-secret".to_string()).unwrap();
        let mut connection = accept_login(&console, "first-secret").await;
        wait_for_state(&service, Ma2State::Connected).await;

        for (value, message) in [
            ("bad\"secret", "double quotes are not allowed"),
            (
                "bad\nsecret",
                "line breaks and other control characters are not allowed",
            ),
        ] {
            let error = apply(&service, config.clone(), value.to_string()).unwrap_err();
            assert_eq!(error, message);
        }

        let mut rest = Vec::new();
        timeout(PATIENCE, connection.read_to_end(&mut rest))
            .await
            .expect("the connection to be closed")
            .ok();
        assert_eq!(
            wait_for_state(&service, Ma2State::Off).await,
            Ma2OutputStatus::default()
        );

        // Putting the previous password back is enough to start again.
        apply(&service, config.clone(), "first-secret".to_string()).unwrap();
        let _connection = accept_login(&console, "first-secret").await;
        wait_for_state(&service, Ma2State::Connected).await;

        apply(&service, config.clone(), "bad\"secret".to_string()).unwrap_err();
        wait_for_state(&service, Ma2State::Off).await;
        // So is another one.
        apply(&service, config, "second-secret".to_string()).unwrap();
        accept_login(&console, "second-secret").await;
    }
}
