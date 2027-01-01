//! Bridges [`decktector_tempo::LinkOutputService`] to the renderer: one event
//! channel for status ticks, and the commands the settings panel calls.
//!
//! Mirrors `tempo.rs`.

use std::sync::Arc;

use decktector_tempo::{LinkOutputConfig, LinkOutputService, LinkOutputStatus};
use tauri::{AppHandle, Emitter, State};
use tokio::sync::broadcast::error::RecvError;

/// Renderer's subscription key for [`LinkOutputStatus`] ticks.
const STATUS_CHANNEL: &str = "tempo:link-status";

/// Subscribes to the service and forwards its status ticks for the lifetime
/// of the app.
pub fn forward_to_renderer(app: AppHandle, service: Arc<LinkOutputService>) {
    let mut statuses = service.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            match statuses.recv().await {
                Ok(status) => {
                    if let Err(error) = app.emit(STATUS_CHANNEL, status) {
                        tracing::error!(%error, "failed to emit an Ableton Link output status tick");
                    }
                }
                // The renderer re-hydrates from `link_output_status` on the
                // next tick, so a dropped burst costs freshness, not coherence.
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(
                        missed,
                        "renderer bridge fell behind the Ableton Link output service"
                    )
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// Current status, for hydrating a fresh renderer.
#[tauri::command]
pub fn link_output_status(service: State<'_, Arc<LinkOutputService>>) -> LinkOutputStatus {
    service.status()
}

/// Applies the settings chosen in the settings panel.
#[tauri::command]
pub fn set_link_output_config(
    service: State<'_, Arc<LinkOutputService>>,
    config: LinkOutputConfig,
) {
    service.set_config(config);
}
