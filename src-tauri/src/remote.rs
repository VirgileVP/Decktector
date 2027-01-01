//! Bridges [`decktector_remote::RemoteService`] to the renderer: one event
//! channel for status changes, and the command the settings panel calls to
//! turn the remote view on or off.
//!
//! Mirrors `timecode.rs` — the service is the single source of truth, this
//! module only forwards it.

use std::sync::Arc;

use decktector_remote::{
    AssetSource, RemoteConfig, RemoteScreen, RemoteService, RemoteStatus, ScreenStore,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::broadcast::error::RecvError;

/// Renderer's subscription key for [`RemoteStatus`] changes.
const STATUS_CHANNEL: &str = "remote:status";

/// Vite's fixed dev-server port — matches `vite.config.ts`'s `DEV_PORT` and
/// `tauri.conf.json`'s `devUrl`, which both hardcode the same value for the
/// same reason: Tauri's `devUrl` has to point at a fixed port.
const VITE_DEV_PORT: u16 = 1420;

/// Where the remote server should get the UI it hands to browsers: the
/// packaged app's bundled `web` resource (see `tauri.conf.json`'s
/// `bundle.resources`), or a redirect to the Vite dev server that owns the
/// assets during `tauri dev`.
///
/// Dev mode always takes the dev server, without even looking for a bundled
/// copy. In dev the resource directory *is* `target/debug`, so any earlier
/// `tauri build --debug` leaves a `web` directory sitting right where this
/// lookup would find it — and serving that frozen copy would mean the
/// remote view silently shows a stale build, with no HMR, until someone
/// deletes it by hand. The webview itself already loads `devUrl` in dev;
/// this keeps the remote view on the same source of truth.
pub fn resolve_asset_source(app: &AppHandle) -> AssetSource {
    if tauri::is_dev() {
        tracing::info!(
            port = VITE_DEV_PORT,
            "development build; redirecting the remote view to the Vite dev server"
        );
        return AssetSource::DevServer(VITE_DEV_PORT);
    }

    match app.path().resource_dir() {
        Ok(resource_dir) => {
            let web_dir = resource_dir.join("web");
            if web_dir.is_dir() {
                tracing::info!(
                    path = %web_dir.display(),
                    "serving the remote view from the bundled web resource"
                );
                return AssetSource::Directory(web_dir);
            }
            tracing::warn!(
                path = %web_dir.display(),
                "no bundled web resource found in a release build; the remote view will not load"
            );
        }
        Err(error) => {
            tracing::warn!(%error, "failed to resolve the app's resource directory");
        }
    }
    AssetSource::DevServer(VITE_DEV_PORT)
}

/// File the named screens are kept in, under the app's data directory.
const SCREENS_FILE: &str = "remote-screens.json";

/// The named screens of earlier runs. Without a data directory they still
/// work, for as long as the app runs.
pub fn open_screen_store(app: &AppHandle) -> ScreenStore {
    match app.path().app_data_dir() {
        Ok(directory) => ScreenStore::open(directory.join(SCREENS_FILE)),
        Err(error) => {
            tracing::error!(%error, "no app data directory; named screens will not be kept");
            ScreenStore::default()
        }
    }
}

/// Subscribes to the service and forwards its status changes for the
/// lifetime of the app.
pub fn forward_to_renderer(app: AppHandle, service: Arc<RemoteService>) {
    let mut statuses = service.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            match statuses.recv().await {
                Ok(status) => {
                    if let Err(error) = app.emit(STATUS_CHANNEL, status) {
                        tracing::error!(%error, "failed to emit a remote status change");
                    }
                }
                // The renderer re-hydrates from `remote_status` on the next
                // change, so a dropped burst costs freshness, not coherence.
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "renderer bridge fell behind the remote service")
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// Current status, for hydrating a fresh renderer.
#[tauri::command]
pub fn remote_status(service: State<'_, Arc<RemoteService>>) -> RemoteStatus {
    service.status()
}

/// Applies the remote view settings chosen in the settings panel: turns the
/// server on or off, or moves it to a different port.
#[tauri::command]
pub async fn set_remote_config(
    service: State<'_, Arc<RemoteService>>,
    config: RemoteConfig,
) -> Result<(), String> {
    service
        .inner()
        .clone()
        .set_config(config)
        .await
        .map_err(|error| error.to_string())
}

/// Hands over the lineup to show on the remote browsers — called by the main
/// window at startup and on every edit. Passed through as is: both ends are
/// the same renderer code.
#[tauri::command]
pub fn set_remote_lineup(service: State<'_, Arc<RemoteService>>, lineup: serde_json::Value) {
    service.hub().set_lineup(lineup);
}

/// Hands over the header logo the same way: a `data:` URL, or nothing for the
/// built-in one.
#[tauri::command]
pub fn set_remote_logo(service: State<'_, Arc<RemoteService>>, logo: Option<String>) {
    service.hub().set_logo(logo);
}

#[tauri::command]
pub fn remote_screens(service: State<'_, Arc<RemoteService>>) -> Vec<RemoteScreen> {
    service.screens()
}

/// Replaces the named screens. Refused as a whole if a code is unusable or
/// taken, with the reason to show.
#[tauri::command]
pub fn set_remote_screens(
    service: State<'_, Arc<RemoteService>>,
    screens: Vec<RemoteScreen>,
) -> Result<(), String> {
    service
        .set_screens(screens)
        .map_err(|error| error.to_string())
}

/// Renders the remote view URL the settings panel already built as a QR
/// code, so it drops straight into an `<img>` as a `data:` URL.
#[tauri::command]
pub fn remote_qr_svg(url: String) -> Result<String, String> {
    decktector_remote::qr::qr_svg(&url).map_err(|error| error.to_string())
}

/// Immediately rotates the remote access token and disconnects any connected
/// browsers, forcing re-authentication with the new token/QR code.
#[tauri::command]
pub fn regenerate_remote_token(service: State<'_, Arc<RemoteService>>) {
    service.regenerate_token();
}
