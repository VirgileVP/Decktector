//! The grandMA2 output service: keeps a session open and says how it goes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use decktector_core::Engine;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::time::{sleep, timeout};
use ts_rs::TS;

use super::config::{Ma2OutputConfig, Password};
use super::resend::{Ma2Resend, ResendRequest};
use super::session::{run_session, Inputs, Interrupt, SessionEnd, Timings};
use crate::service::{lock, STATUS_BUFFER};

/// How long [`Ma2OutputService::resend_master_bpm`] waits. A bit more than a
/// desk that stopped reading may hold a command back.
const RESEND_PATIENCE: Duration = Duration::from_secs(6);

const REFUSED_MESSAGE: &str = "the console refused the login: check the user and the password";
const UNCONFIRMED_MESSAGE: &str =
    "the console did not confirm the login: check that the Speed Masters follow";

/// Where the output stands with the desk. While it retries, it stays on the
/// last failure rather than flicker between two states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "Ma2State.ts")]
pub enum Ma2State {
    #[default]
    Off,
    /// The config cannot be used; the message says why.
    Invalid,
    /// First attempt since the settings last changed.
    Connecting,
    /// Logged in: BPMs go out.
    Connected,
    /// The desk's answer to the login was not understood. BPMs go out, but
    /// the desk may be ignoring them.
    LoginUnconfirmed,
    /// Tried again from time to time.
    LoginRefused,
    /// The desk is unreachable or gone; retried until it is back.
    Disconnected,
}

/// What one route last sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "Ma2RouteStatus.ts")]
pub struct Ma2RouteStatus {
    pub route_id: String,
    /// The last BPM sent over the current connection, which the desk keeps
    /// when the deck stops. `None` until one is.
    pub bpm: Option<u16>,
}

/// What the settings panel renders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "Ma2OutputStatus.ts")]
pub struct Ma2OutputStatus {
    pub state: Ma2State,
    /// What is wrong, if anything is.
    pub message: Option<String>,
    /// One entry per route while BPMs can go out, empty otherwise.
    pub routes: Vec<Ma2RouteStatus>,
    /// Whether the master's last BPM can be sent again by hand.
    pub resend: Ma2Resend,
}

/// Everything the user sets. `Debug` is safe: [`Password`] masks itself.
#[derive(Debug, Clone, Default)]
pub(super) struct Settings {
    pub config: Ma2OutputConfig,
    pub password: Option<Arc<Password>>,
}

/// Sets grandMA2 Speed Masters to the decks' tempo.
///
/// Same shape as [`crate::TempoOutputService`]: construction does no I/O,
/// [`Self::run`] is the async worker.
pub struct Ma2OutputService {
    engine: Arc<dyn Engine>,
    timings: Timings,
    settings_tx: watch::Sender<Settings>,
    resend_tx: mpsc::Sender<ResendRequest>,
    /// Taken by [`Self::run`].
    resend_rx: Mutex<Option<mpsc::Receiver<ResendRequest>>>,
    status_tx: broadcast::Sender<Ma2OutputStatus>,
    last_status: Mutex<Ma2OutputStatus>,
}

impl Ma2OutputService {
    pub fn new(engine: Arc<dyn Engine>) -> Arc<Self> {
        Self::with_timings(engine, Timings::default())
    }

    pub(super) fn with_timings(engine: Arc<dyn Engine>, timings: Timings) -> Arc<Self> {
        let (resend_tx, resend_rx) = mpsc::channel(1);
        Arc::new(Self {
            engine,
            timings,
            settings_tx: watch::channel(Settings::default()).0,
            resend_tx,
            resend_rx: Mutex::new(Some(resend_rx)),
            status_tx: broadcast::channel(STATUS_BUFFER).0,
            last_status: Mutex::new(Ma2OutputStatus::default()),
        })
    }

    /// Applies `config`: the current session, if any, is closed and a new
    /// one opened. The config already in use changes nothing.
    pub fn set_config(&self, config: Ma2OutputConfig) {
        self.settings_tx.send_if_modified(|settings| {
            let changed = settings.config != config;
            settings.config = config;
            changed
        });
    }

    /// Sets the password to log in with: a new one closes the current
    /// session and logs in again, the one already in use changes nothing.
    /// `None` logs in with an empty one. Call it before the first
    /// [`Self::set_config`], or the first login goes without it.
    pub fn set_password(&self, password: Option<Password>) {
        self.settings_tx.send_if_modified(|settings| {
            let changed = settings.password.as_deref().map(Password::expose)
                != password.as_ref().map(Password::expose);
            settings.password = password.map(Arc::new);
            changed
        });
    }

    /// Sends the BPM of the last master that played to the Speed Masters that
    /// follow the master, for a desk that no longer has it. Only possible
    /// while the status says [`Ma2Resend::Ready`]. Returns the BPM sent, or
    /// `None` if none was.
    pub async fn resend_master_bpm(&self) -> Option<u16> {
        if !matches!(self.status().resend, Ma2Resend::Ready { .. }) {
            return None;
        }
        let (request, sent) = oneshot::channel();
        // Fails when another request is waiting: one is enough.
        self.resend_tx.try_send(request).ok()?;
        timeout(RESEND_PATIENCE, sent).await.ok()?.ok()
    }

    /// Subscribes to status changes. Pair with [`Self::status`] to hydrate a
    /// fresh listener — changes emitted before this call are not replayed.
    pub fn subscribe(&self) -> broadcast::Receiver<Ma2OutputStatus> {
        self.status_tx.subscribe()
    }

    pub fn status(&self) -> Ma2OutputStatus {
        lock(&self.last_status).clone()
    }

    /// Runs until the engine's event stream closes. Trouble with the desk is
    /// reported in the status and retried, never fatal. To be called once.
    pub async fn run(self: Arc<Self>) {
        let Some(resend_rx) = lock(&self.resend_rx).take() else {
            tracing::error!("the grandMA2 output is already running");
            return;
        };
        let mut inputs = Inputs::new(
            self.engine.handle(),
            self.settings_tx.subscribe(),
            resend_rx,
        );
        loop {
            let settings = inputs.settings();
            match self.serve(&settings, &mut inputs).await {
                Interrupt::Reconfigured => {}
                Interrupt::EngineGone => break,
            }
        }
        self.publish(Ma2State::Off, None);
    }

    /// Does what `settings` ask until they change or the engine is gone.
    async fn serve(&self, settings: &Settings, inputs: &mut Inputs<'_>) -> Interrupt {
        if !settings.config.enabled {
            self.publish(Ma2State::Off, None);
            return inputs.interrupted().await;
        }
        let config = match settings.config.validate() {
            Ok(config) => config,
            Err(problem) => {
                self.publish(Ma2State::Invalid, Some(problem.to_string()));
                return inputs.interrupted().await;
            }
        };

        self.publish(Ma2State::Connecting, None);
        loop {
            let end = run_session(
                &config,
                settings.password.as_deref(),
                &self.timings,
                inputs,
                |confirmed, routes, resend| self.publish_session(confirmed, routes, resend),
            )
            .await;
            let delay = match end {
                SessionEnd::Interrupted(interrupt) => return interrupt,
                SessionEnd::Lost(message) => {
                    self.publish(Ma2State::Disconnected, Some(message));
                    self.timings.retry
                }
                SessionEnd::LoginRefused => {
                    self.publish(Ma2State::LoginRefused, Some(REFUSED_MESSAGE.to_string()));
                    self.timings.refused_retry
                }
            };
            if let Err(interrupt) = inputs.wait(sleep(delay)).await {
                return interrupt;
            }
        }
    }

    fn publish(&self, state: Ma2State, message: Option<String>) {
        self.publish_status(Ma2OutputStatus {
            state,
            message,
            routes: Vec::new(),
            resend: Ma2Resend::NotConnected,
        });
    }

    fn publish_session(&self, confirmed: bool, routes: Vec<Ma2RouteStatus>, resend: Ma2Resend) {
        let (state, message) = if confirmed {
            (Ma2State::Connected, None)
        } else {
            (
                Ma2State::LoginUnconfirmed,
                Some(UNCONFIRMED_MESSAGE.to_string()),
            )
        };
        self.publish_status(Ma2OutputStatus {
            state,
            message,
            routes,
            resend,
        });
    }

    /// Stores `status` and broadcasts it, only if it differs from the last.
    fn publish_status(&self, status: Ma2OutputStatus) {
        {
            let mut last = lock(&self.last_status);
            if *last == status {
                return;
            }
            if last.state != status.state {
                tracing::info!(state = ?status.state, message = ?status.message, "grandMA2 output");
            }
            *last = status.clone();
        }
        // No subscribers yet (window still opening) is not an error.
        let _ = self.status_tx.send(status);
    }
}
