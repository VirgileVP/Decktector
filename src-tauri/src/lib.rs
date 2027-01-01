//! Decktector's application shell: opens the window, starts an engine and
//! bridges it to the renderer.
//!
//! Everything domain-related lives in `decktector-core`; this crate only
//! wires it to Tauri.

mod devices;
mod download;
mod download_folder;
mod events;
mod lineup_file;
mod link;
mod ma2;
mod project_links;
mod remote;
mod sim;
mod tempo;
mod timecode;
mod track_log;
mod window_prefs;

use std::sync::Arc;

use decktector_core::model::EngineSnapshot;
use decktector_core::Engine;
use decktector_remote::RemoteService;
use decktector_tempo::{LinkOutputService, Ma2OutputService, TempoOutputService};
use decktector_timecode::TimecodeService;
use prolink::discovery::DeviceWatcher;
use prolink_engine::{supervise, InterfacePreference, ProlinkEngine, TASK_RESTART_DELAY};
use tauri::{Manager, State, Window};

use download_folder::DownloadFolder;
use window_prefs::{SleepBlocker, WindowPrefs};

/// Label of the window declared in `tauri.conf.json`. Every other window is
/// a detachable panel the renderer opens on its own.
const MAIN_WINDOW_LABEL: &str = "main";

/// Whether the window labelled `label` going away ends the app's session,
/// and with it the engine. Only the main window's does: a panel closed or
/// docked back must leave the engine running for the windows still open —
/// stopping it there silenced presence, so players stopped sending status
/// and every deck froze until the app was restarted.
fn ends_session(label: &str) -> bool {
    label == MAIN_WINDOW_LABEL
}

/// Current state of everything, for hydrating a fresh renderer.
#[tauri::command]
fn engine_snapshot(engine: State<'_, Arc<dyn Engine>>) -> EngineSnapshot {
    engine.handle().snapshot()
}

/// Applies the window preferences the settings panel owns.
#[tauri::command]
fn set_window_prefs(
    window: Window,
    blocker: State<'_, SleepBlocker>,
    prefs: WindowPrefs,
) -> Result<(), String> {
    window
        .set_always_on_top(prefs.always_on_top)
        .map_err(|error| error.to_string())?;
    blocker
        .set(prefs.prevent_sleep)
        .map_err(|error| error.to_string())
}

/// Picks the engine backing this run: the real Pro DJ Link backend by
/// default, or the simulation when `DECKTECTOR_SIM=1` — set by
/// `npm run dev:sim`/`dev:sim:recorded`, or by hand when developing the UI
/// without hardware nearby (see `sim` for its two modes). `device_watcher`
/// is shared with the real engine rather than each owning its own — both
/// just want the same "who's on the network" read (see
/// `prolink_engine::ProlinkEngine`'s doc comment). `interface_preference` is
/// likewise shared with the settings command that sets it; the simulation
/// has no network and ignores it.
fn create_engine(
    device_watcher: Arc<DeviceWatcher>,
    interface_preference: Arc<InterfacePreference>,
) -> (Arc<dyn Engine>, Option<sim::ManualControl>) {
    if sim::is_requested() {
        let sim::SimSetup { engine, manual } = sim::create();
        return (engine, manual);
    }
    (
        Arc::new(ProlinkEngine::new(device_watcher, interface_preference)),
        None,
    )
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "decktector=info,decktector_core=info".into()),
        )
        .init();

    let device_watcher = DeviceWatcher::new();
    let interface_preference = InterfacePreference::new();
    let (engine, sim_control) = create_engine(
        Arc::clone(&device_watcher),
        Arc::clone(&interface_preference),
    );
    let timecode = TimecodeService::new(Arc::clone(&engine));
    let tempo_output = TempoOutputService::new(Arc::clone(&engine));
    let ma2_output = Ma2OutputService::new(Arc::clone(&engine));
    let link_output = LinkOutputService::new(Arc::clone(&engine));

    tauri::Builder::default()
        .manage(Arc::clone(&engine))
        .manage(Arc::clone(&timecode))
        .manage(Arc::clone(&tempo_output))
        .manage(Arc::clone(&ma2_output))
        .manage(Arc::clone(&link_output))
        .manage(Arc::clone(&device_watcher))
        .manage(interface_preference)
        .manage(SleepBlocker::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            engine_snapshot,
            set_window_prefs,
            timecode::timecode_status,
            timecode::set_timecode_source,
            timecode::set_timecode_config,
            timecode::list_network_interfaces,
            timecode::list_midi_output_ports,
            timecode::list_ltc_output_devices,
            tempo::tempo_output_status,
            tempo::tempo_output_config,
            tempo::set_tempo_output_config,
            ma2::ma2_output_status,
            ma2::set_ma2_output_config,
            ma2::resend_ma2_master_bpm,
            link::link_output_status,
            link::set_link_output_config,
            remote::remote_status,
            remote::set_remote_config,
            remote::set_remote_lineup,
            remote::set_remote_logo,
            remote::remote_screens,
            remote::set_remote_screens,
            remote::remote_qr_svg,
            remote::regenerate_remote_token,
            devices::list_devices,
            devices::set_prolink_interface,
            download::download_deck_track,
            download_folder::download_folder,
            download_folder::choose_download_folder,
            download_folder::reset_download_folder,
            lineup_file::export_lineup_file,
            lineup_file::import_lineup_file,
            project_links::open_project_link
        ])
        .setup(move |app| {
            // Resolving the asset source needs the resource-dir lookup,
            // which only exists once the app handle is available — this is
            // the earliest point that is true, so the service is built here
            // rather than alongside `timecode` and `device_watcher` above.
            let remote = RemoteService::with_screens(
                Arc::clone(&engine),
                remote::resolve_asset_source(app.handle()),
                remote::open_screen_store(app.handle()),
            );
            app.manage(Arc::clone(&remote));
            app.manage(DownloadFolder::for_app(app.handle()));

            events::forward_to_renderer(app.handle().clone(), Arc::clone(&engine));
            timecode::forward_to_renderer(app.handle().clone(), Arc::clone(&timecode));
            tempo::forward_to_renderer(app.handle().clone(), Arc::clone(&tempo_output));
            ma2::forward_to_renderer(app.handle().clone(), Arc::clone(&ma2_output));
            link::forward_to_renderer(app.handle().clone(), Arc::clone(&link_output));
            remote::forward_to_renderer(app.handle().clone(), Arc::clone(&remote));
            devices::forward_to_renderer(app.handle().clone(), Arc::clone(&device_watcher));
            track_log::attach(app.handle().clone(), Arc::clone(&engine));
            if let Some(manual) = sim_control {
                sim::serve_control_page(app.handle().clone(), manual);
            }

            let engine = Arc::clone(&engine);
            tauri::async_runtime::spawn(async move {
                if let Err(error) = engine.start().await {
                    tracing::error!(%error, "failed to start engine");
                }
            });
            tauri::async_runtime::spawn(Arc::clone(&timecode).run());
            tauri::async_runtime::spawn(Arc::clone(&tempo_output).run());
            tauri::async_runtime::spawn(Arc::clone(&ma2_output).run());
            tauri::async_runtime::spawn(Arc::clone(&link_output).run());
            tauri::async_runtime::spawn(remote.hub().run());
            tauri::async_runtime::spawn(supervise("device discovery", TASK_RESTART_DELAY, {
                let device_watcher = Arc::clone(&device_watcher);
                move || Arc::clone(&device_watcher).run()
            }));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Releasing the network sockets on the way out is the engine's
            // job; the main window closing is the only signal we get for it.
            if matches!(event, tauri::WindowEvent::Destroyed) && ends_session(window.label()) {
                let engine = window.state::<Arc<dyn Engine>>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = engine.stop().await {
                        tracing::error!(%error, "failed to stop engine");
                    }
                });
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to start Decktector");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_main_window_closing_ends_the_session() {
        assert!(ends_session(MAIN_WINDOW_LABEL));
        // Panel labels as the renderer builds them: `panel-<id>-<deck|x>-<n>`.
        assert!(!ends_session("panel-deck-2-0"));
        assert!(!ends_session("panel-clock-x-1"));
    }
}
