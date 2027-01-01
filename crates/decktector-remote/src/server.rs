//! HTTP/WebSocket server that hands the engine's state to remote browsers.
//!
//! [`RemoteService`] owns the listener's lifecycle — starting, stopping and
//! restarting it to match whatever [`RemoteConfig`] the settings panel last
//! applied — the same shape `TimecodeService` uses for its own generator.
//! The token gate is a guard against casual access on a shared venue
//! network, not hardened auth: anyone who can sniff the LAN or read the QR
//! code gets in, same as anyone standing at the booth. It can be turned off
//! ([`RemoteConfig::require_token`]) on a private booth network, where a
//! plain bookmarkable URL is worth more than the gate.
//!
//! Two kinds of token pass the gate: the guests' one, random and renewed on
//! every start, and the fixed code of each named screen ([`crate::screens`]).

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::ws::{self, Message, WebSocket};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State, WebSocketUpgrade};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
type ServerHandle = axum_server::Handle<SocketAddr>;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use decktector_core::Engine;
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use ts_rs::TS;

use crate::assets::{asset_router, AssetSource};
use crate::hub::{MessageText, RemoteHub};
use crate::screens::{RemoteScreen, ScreenStore};

/// Default port for the remote view. Picked well clear of the Pro DJ Link
/// range and of Vite's dev port.
pub const DEFAULT_REMOTE_PORT: u16 = 7420;

/// Default maximum number of concurrent client connections allowed.
pub const DEFAULT_MAX_CLIENTS: u32 = 4;

fn default_max_clients() -> u32 {
    DEFAULT_MAX_CLIENTS
}

/// The token gate is on unless the user explicitly turns it off — a config
/// saved by a build that predates the option keeps its gate.
fn default_require_token() -> bool {
    true
}

/// How many status updates a lagging subscriber may miss before it has to
/// re-hydrate from [`RemoteService::status`].
const STATUS_BUFFER: usize = 16;

/// Length, in bytes, of the access token before hex-encoding — 8 bytes
/// becomes the 16 hex characters handed out in the URL and QR code.
const TOKEN_BYTES: usize = 8;

/// Largest set of display settings a screen may save. The header logo is the
/// only big one: up to 512 KB, a third more once in base64.
const MAX_DISPLAY_BYTES: usize = 1024 * 1024;

/// Settings-panel-owned configuration for the remote server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "RemoteConfig.ts")]
pub struct RemoteConfig {
    /// Off by default: the server never opens a port the user did not ask for.
    pub enabled: bool,
    pub port: u16,
    /// Name of the network adapter to bind to, e.g. `"eth0"` — picked from
    /// `list_network_interfaces`, not typed in. Empty binds every interface
    /// this machine has, which is also the fallback when the named adapter
    /// cannot be resolved (unplugged, renamed) — the server stays reachable
    /// rather than failing over an adapter picked in a previous session.
    pub interface: String,
    /// Whether to serve over HTTPS (and WSS) with in-memory TLS encryption.
    #[serde(default)]
    pub use_tls: bool,
    /// Maximum number of concurrent client devices allowed to connect.
    #[serde(default = "default_max_clients")]
    pub max_clients: u32,
    /// Whether every route but `/health` demands the access token. Off, the
    /// server hands no token out and anyone who reaches the port gets in.
    #[serde(default = "default_require_token")]
    pub require_token: bool,
}

/// What the settings panel renders, and what remote browsers are told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "RemoteStatus.ts")]
pub struct RemoteStatus {
    pub listening: bool,
    pub port: u16,
    /// The guests' access token, regenerated every time the server starts.
    /// Named screens have their own code instead. `None` while the server is off, or when the token
    /// gate is turned off.
    pub token: Option<String>,
    /// Number of browsers currently connected, for the settings panel.
    pub client_count: u32,
    /// Set when the last start attempt failed, e.g. the port is taken.
    pub error: Option<String>,
    /// Whether the active listener is serving over HTTPS/TLS.
    pub use_tls: bool,
    /// Maximum number of concurrent client devices allowed.
    pub max_clients: u32,
    /// Whether the active listener demands the access token.
    pub require_token: bool,
}

impl RemoteStatus {
    /// The status of a listener that is not running — turned off, or failed
    /// to start with `error`.
    fn stopped(config: &RemoteConfig, port: u16, error: Option<String>) -> Self {
        Self {
            listening: false,
            port,
            token: None,
            client_count: 0,
            error,
            use_tls: config.use_tls,
            max_clients: config.max_clients,
            require_token: config.require_token,
        }
    }
}

/// State a request needs to validate its token and reach the running hub.
struct Inner {
    config: RemoteConfig,
    token: Option<String>,
    client_count: u32,
    listener: Option<(ServerHandle, JoinHandle<()>)>,
    last_status: RemoteStatus,
}

impl Inner {
    fn initial() -> Self {
        let config = RemoteConfig {
            enabled: false,
            port: DEFAULT_REMOTE_PORT,
            interface: String::new(),
            use_tls: false,
            max_clients: DEFAULT_MAX_CLIENTS,
            require_token: default_require_token(),
        };
        let status = RemoteStatus::stopped(&config, DEFAULT_REMOTE_PORT, None);
        Self {
            config,
            token: None,
            client_count: 0,
            listener: None,
            last_status: status,
        }
    }
}

/// Starts, stops and restarts the remote listener to match the applied
/// [`RemoteConfig`], and answers `/ws`, `/health` and the asset routes for
/// whoever connects.
pub struct RemoteService {
    hub: Arc<RemoteHub>,
    assets: AssetSource,
    inner: Mutex<Inner>,
    status_tx: broadcast::Sender<RemoteStatus>,
    /// Tells every open socket to check that its token still passes the gate.
    recheck_tx: broadcast::Sender<()>,
    screens: ScreenStore,
}

impl RemoteService {
    /// A service whose named screens are forgotten when it stops.
    pub fn new(engine: Arc<dyn Engine>, assets: AssetSource) -> Arc<Self> {
        Self::with_screens(engine, assets, ScreenStore::default())
    }

    pub fn with_screens(
        engine: Arc<dyn Engine>,
        assets: AssetSource,
        screens: ScreenStore,
    ) -> Arc<Self> {
        Arc::new(Self {
            hub: RemoteHub::new(engine),
            assets,
            inner: Mutex::new(Inner::initial()),
            status_tx: broadcast::channel(STATUS_BUFFER).0,
            recheck_tx: broadcast::channel(STATUS_BUFFER).0,
            screens,
        })
    }

    /// The hub feeding this service — the Tauri shell spawns [`RemoteHub::run`]
    /// on it once, at startup, alongside the other engine-driven services.
    pub fn hub(&self) -> Arc<RemoteHub> {
        self.hub.clone()
    }

    /// Applies a new config: stops whatever listener is running, then starts
    /// a fresh one if `config.enabled`. A bind failure (e.g. the port is
    /// already in use) is reported through [`RemoteStatus::error`] rather
    /// than returned — the app must keep running either way.
    pub async fn set_config(self: Arc<Self>, config: RemoteConfig) -> anyhow::Result<()> {
        self.stop_listener();

        if !config.enabled {
            self.publish_status(RemoteStatus::stopped(&config, config.port, None), config);
            return Ok(());
        }

        let token = config.require_token.then(generate_token);
        {
            // The gate reads `config.require_token` on every request, so it
            // must be in place before the listener can accept one.
            let mut inner = self.lock();
            inner.config = config.clone();
            inner.token = token.clone();
            inner.client_count = 0;
        }

        let router = build_router(self.clone());
        let address = SocketAddr::from((bind_ipv4(&config.interface), config.port));

        let std_listener = match std::net::TcpListener::bind(address) {
            Ok(listener) => {
                if let Err(error) = listener.set_nonblocking(true) {
                    tracing::warn!(%error, "failed to set tcp listener nonblocking");
                }
                listener
            }
            Err(error) => {
                tracing::warn!(%error, port = config.port, "failed to bind the remote server's port");
                self.lock().token = None;
                self.publish_status(
                    RemoteStatus::stopped(&config, config.port, Some(error.to_string())),
                    config,
                );
                return Ok(());
            }
        };

        let bound_port = match std_listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(error) => {
                tracing::warn!(%error, "failed to get local addr of tcp listener");
                config.port
            }
        };

        let server_handle = ServerHandle::new();
        let handle_for_task = server_handle.clone();

        let task_handle = if config.use_tls {
            let bind_ip = bind_ipv4(&config.interface);
            let (cert_pem, key_pem) =
                match crate::tls::generate_self_signed_pem(Some(std::net::IpAddr::V4(bind_ip))) {
                    Ok(pair) => pair,
                    Err(error) => {
                        tracing::error!(%error, "failed to generate self-signed TLS certificate");
                        self.lock().token = None;
                        self.publish_status(
                            RemoteStatus::stopped(
                                &config,
                                bound_port,
                                Some(format!("TLS setup failed: {error}")),
                            ),
                            config,
                        );
                        return Ok(());
                    }
                };
            let rustls_config = match crate::tls::rustls_config_from_pem(cert_pem, key_pem).await {
                Ok(cfg) => cfg,
                Err(error) => {
                    tracing::error!(%error, "failed to build rustls config");
                    self.lock().token = None;
                    self.publish_status(
                        RemoteStatus::stopped(
                            &config,
                            bound_port,
                            Some(format!("TLS setup failed: {error}")),
                        ),
                        config,
                    );
                    return Ok(());
                }
            };
            let server = match axum_server::from_tcp_rustls(std_listener, rustls_config) {
                Ok(server) => server.handle(handle_for_task),
                Err(error) => {
                    tracing::error!(%error, "failed to create TLS server from tcp listener");
                    self.lock().token = None;
                    self.publish_status(
                        RemoteStatus::stopped(
                            &config,
                            bound_port,
                            Some(format!("TLS server initialization failed: {error}")),
                        ),
                        config,
                    );
                    return Ok(());
                }
            };
            tokio::spawn(async move {
                if let Err(error) = server.serve(router.into_make_service()).await {
                    tracing::error!(%error, "remote TLS server stopped unexpectedly");
                }
            })
        } else {
            let server = match axum_server::from_tcp(std_listener) {
                Ok(server) => server.handle(handle_for_task),
                Err(error) => {
                    tracing::error!(%error, "failed to create server from tcp listener");
                    self.lock().token = None;
                    self.publish_status(
                        RemoteStatus::stopped(
                            &config,
                            bound_port,
                            Some(format!("Server initialization failed: {error}")),
                        ),
                        config,
                    );
                    return Ok(());
                }
            };
            tokio::spawn(async move {
                if let Err(error) = server.serve(router.into_make_service()).await {
                    tracing::error!(%error, "remote server stopped unexpectedly");
                }
            })
        };

        self.lock().listener = Some((server_handle, task_handle));
        self.publish_status(
            RemoteStatus {
                listening: true,
                port: bound_port,
                token,
                client_count: 0,
                error: None,
                use_tls: config.use_tls,
                max_clients: config.max_clients,
                require_token: config.require_token,
            },
            config,
        );
        Ok(())
    }

    pub fn status(&self) -> RemoteStatus {
        self.lock().last_status.clone()
    }

    /// Subscribes to status changes. Pair with [`Self::status`] to hydrate a
    /// fresh listener — changes published before this call are not replayed.
    pub fn subscribe(&self) -> broadcast::Receiver<RemoteStatus> {
        self.status_tx.subscribe()
    }

    fn stop_listener(&self) {
        let mut inner = self.lock();
        if let Some((server_handle, task_handle)) = inner.listener.take() {
            server_handle.shutdown();
            task_handle.abort();
        }
        inner.token = None;
        inner.client_count = 0;
    }

    pub fn screens(&self) -> Vec<RemoteScreen> {
        self.screens.list()
    }

    /// Replaces the named screens, and disconnects the browsers whose code is
    /// no longer in the list.
    pub fn set_screens(&self, screens: Vec<RemoteScreen>) -> anyhow::Result<()> {
        self.screens.replace(screens)?;
        let _ = self.recheck_tx.send(());
        Ok(())
    }

    /// Rotates the guests' access token immediately and disconnects those
    /// connected with the old one. Named screens keep their code and stay.
    /// Does nothing while the token gate is off: there is no link to rotate.
    pub fn regenerate_token(&self) {
        let mut inner = self.lock();
        if !inner.last_status.listening || !inner.config.require_token {
            return;
        }
        let token = generate_token();
        inner.token = Some(token.clone());
        inner.last_status.token = Some(token);
        let status = inner.last_status.clone();
        drop(inner);
        let _ = self.recheck_tx.send(());
        let _ = self.status_tx.send(status);
    }

    /// Whether the connected client count has reached or exceeded max_clients.
    pub fn is_client_limit_reached(&self) -> bool {
        let inner = self.lock();
        let limit = if inner.config.max_clients > 0 {
            inner.config.max_clients
        } else {
            DEFAULT_MAX_CLIENTS
        };
        inner.client_count >= limit
    }

    /// Whether a request presenting `provided` may pass the gate —
    /// always, when the token gate is turned off.
    fn is_authorized(&self, provided: Option<&str>) -> bool {
        let inner = self.lock();
        if !inner.config.require_token {
            return true;
        }
        let Some(given) = provided else {
            return false;
        };
        inner.token.as_deref() == Some(given) || self.screens.has_code(given)
    }

    fn client_connected(&self) {
        self.adjust_client_count(|count| count.saturating_add(1));
    }

    fn client_disconnected(&self) {
        self.adjust_client_count(|count| count.saturating_sub(1));
    }

    fn adjust_client_count(&self, adjust: impl FnOnce(u32) -> u32) {
        let mut inner = self.lock();
        inner.client_count = adjust(inner.client_count);
        inner.last_status.client_count = inner.client_count;
        let status = inner.last_status.clone();
        drop(inner);
        let _ = self.status_tx.send(status);
    }

    fn publish_status(&self, status: RemoteStatus, config: RemoteConfig) {
        let mut inner = self.lock();
        inner.config = config;
        inner.last_status = status.clone();
        drop(inner);
        let _ = self.status_tx.send(status);
    }

    /// The bookkeeping mutex is only ever held for a field update, so a
    /// panic while holding it is not recoverable state we want to preserve.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The address to bind the listener to: the named adapter's IPv4 address, or
/// every interface (`0.0.0.0`) when none is picked or the named one cannot
/// be resolved (unplugged, renamed) — a stale interface choice must not take
/// the whole remote view down.
fn bind_ipv4(interface: &str) -> Ipv4Addr {
    if interface.is_empty() {
        return Ipv4Addr::UNSPECIFIED;
    }
    decktector_net::resolve_ipv4(interface).unwrap_or_else(|error| {
        tracing::warn!(
            %error,
            interface,
            "failed to resolve the chosen network interface; binding every interface instead"
        );
        Ipv4Addr::UNSPECIFIED
    })
}

fn generate_token() -> String {
    let mut rng = rand::rng();
    (0..TOKEN_BYTES)
        .map(|_| format!("{:02x}", rng.random::<u8>()))
        .collect()
}

/// `/ws`, `/health` and the track routes need `State<Arc<RemoteService>>`,
/// so each group is closed out with `.with_state` first; the asset routes
/// need no state of their own, only the token-gate layer. Once every group
/// is a plain `Router<()>` they merge into one, ready to hand to
/// `axum::serve`. `/health` sits outside the gate (the settings panel
/// probes it to prove the server is up, with no token yet to offer) and
/// `/ws` gates itself inline; the track, screen and asset routes share the one
/// middleware layer below.
fn build_router(service: Arc<RemoteService>) -> Router {
    let engine_routes = Router::new()
        .route("/ws", get(ws_handler))
        .route("/health", get(health_handler))
        .with_state(service.clone());

    let track_routes = Router::new()
        .route("/track/{track_id}/artwork", get(track_artwork_handler))
        .route("/track/{track_id}/waveform", get(track_waveform_handler))
        .with_state(service.clone());

    let screen_routes = Router::new()
        .route("/screen", get(screen_handler).put(save_screen_handler))
        .layer(DefaultBodyLimit::max(MAX_DISPLAY_BYTES))
        .with_state(service.clone());

    let gated = track_routes
        .merge(screen_routes)
        .merge(asset_router(service.assets.clone()))
        .layer(middleware::from_fn_with_state(service, require_token));

    engine_routes.merge(gated)
}

async fn health_handler() -> &'static str {
    "ok"
}

/// How long a browser may cache a track's artwork or waveform: both are
/// immutable for a given `track_id`, so there is no reason to ever ask
/// again once fetched.
const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";

async fn track_artwork_handler(
    State(service): State<Arc<RemoteService>>,
    Path(track_id): Path<u32>,
) -> Response {
    let Some(artwork) = service.hub.track(track_id).and_then(|track| track.artwork) else {
        return (
            axum::http::StatusCode::NOT_FOUND,
            "no artwork for this track",
        )
            .into_response();
    };
    match decode_data_url(&artwork) {
        Some((content_type, bytes)) => immutable_response(content_type, bytes),
        None => {
            tracing::error!(
                track_id,
                "a track's artwork was not a well-formed data: URL"
            );
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "malformed artwork",
            )
                .into_response()
        }
    }
}

async fn track_waveform_handler(
    State(service): State<Arc<RemoteService>>,
    Path(track_id): Path<u32>,
) -> Response {
    let Some(waveform) = service.hub.track(track_id).and_then(|track| track.waveform) else {
        return (
            axum::http::StatusCode::NOT_FOUND,
            "no waveform for this track",
        )
            .into_response();
    };
    match serde_json::to_vec(&waveform) {
        Ok(body) => immutable_response("application/json".to_string(), body),
        Err(error) => {
            tracing::error!(%error, track_id, "failed to serialize a track's waveform");
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "failed to serialize waveform",
            )
                .into_response()
        }
    }
}

/// What a page learns about the named screen its code belongs to.
#[derive(Serialize)]
struct ScreenReply {
    name: String,
    /// `null` until the screen first saves its settings.
    display: Option<serde_json::Value>,
}

/// The named screen behind the request's token; nothing for a guest.
async fn screen_handler(
    State(service): State<Arc<RemoteService>>,
    Query(query): Query<TokenQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    let screen =
        resolve_token(&query, &headers).and_then(|code| service.screens.find(code.as_str()));
    match screen {
        Some((name, display)) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(ScreenReply { name, display }),
        )
            .into_response(),
        None => axum::http::StatusCode::NO_CONTENT.into_response(),
    }
}

/// Keeps a named screen's display settings — the only thing a browser can
/// change, and only for the screen its own code belongs to.
async fn save_screen_handler(
    State(service): State<Arc<RemoteService>>,
    Query(query): Query<TokenQuery>,
    headers: axum::http::HeaderMap,
    Json(display): Json<serde_json::Map<String, serde_json::Value>>,
) -> Response {
    let Some(code) = resolve_token(&query, &headers) else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    match service.screens.set_display(&code, display.into()) {
        Ok(true) => axum::http::StatusCode::NO_CONTENT.into_response(),
        Ok(false) => axum::http::StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::error!(%error, "failed to save a named screen's display settings");
            axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn immutable_response(content_type: String, body: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, IMMUTABLE_CACHE_CONTROL.to_string()),
        ],
        body,
    )
        .into_response()
}

/// Splits a `data:<mime>;base64,<payload>` URL into its MIME type and
/// decoded bytes — the shape [`TrackInfo::artwork`] is documented to carry
/// (see `model.rs`), turned back into a real HTTP response instead of a
/// JSON string riding along on the WebSocket.
///
/// [`TrackInfo::artwork`]: decktector_core::model::TrackInfo::artwork
fn decode_data_url(data_url: &str) -> Option<(String, Vec<u8>)> {
    let rest = data_url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    let bytes = BASE64.decode(payload).ok()?;
    Some((mime.to_string(), bytes))
}

#[derive(Debug, Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

/// Cookie the token is mirrored into after the first request that carries
/// it in the query string — the query string is how the shared link and
/// the QR code carry it, but a browser has no way to repeat a page's own
/// query string onto the `<script src>`/`<link href>` requests that page
/// goes on to make. Without this, the very first asset request for the
/// bundle's JS would 401, and the page would stay blank.
const TOKEN_COOKIE: &str = "decktector_remote_token";

/// The token from the query string if present, otherwise from
/// [`TOKEN_COOKIE`] — the fallback that lets a browser's own follow-up
/// requests (assets, the WebSocket handshake) authenticate without the
/// query string.
fn resolve_token(query: &TokenQuery, headers: &axum::http::HeaderMap) -> Option<String> {
    query.token.clone().or_else(|| cookie_token(headers))
}

fn cookie_token(headers: &axum::http::HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    cookie_header.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == TOKEN_COOKIE).then(|| value.to_string())
    })
}

/// `Set-Cookie` header mirroring a query-string token, so the browser's own
/// follow-up requests carry it automatically. `SameSite=Lax` rather than
/// `Strict`: the QR code and shared link both land here as a top-level
/// navigation from outside the site, which `Strict` would refuse to attach
/// the cookie to.
fn token_cookie_header(token: &str, use_tls: bool) -> Option<axum::http::HeaderValue> {
    let secure = if use_tls { "; Secure" } else { "" };
    axum::http::HeaderValue::from_str(&format!(
        "{TOKEN_COOKIE}={token}; Path=/; SameSite=Lax{secure}"
    ))
    .ok()
}

/// Gates the asset routes behind the same token every other remote route
/// requires, so there is one gate for the whole surface rather than assets
/// being an unauthenticated side door into the app. With the gate turned
/// off every request passes, and no cookie is set since no token is handed
/// out.
async fn require_token(
    State(service): State<Arc<RemoteService>>,
    Query(query): Query<TokenQuery>,
    request: Request,
    next: Next,
) -> Response {
    let token = resolve_token(&query, request.headers());
    if !service.is_authorized(token.as_deref()) {
        return (
            axum::http::StatusCode::UNAUTHORIZED,
            "invalid or missing token",
        )
            .into_response();
    }
    let (use_tls, require_token) = {
        let inner = service.lock();
        (inner.config.use_tls, inner.config.require_token)
    };
    let mut response = next.run(request).await;
    if let Some(token) = query.token.as_deref().filter(|_| require_token) {
        if let Some(value) = token_cookie_header(token, use_tls) {
            response.headers_mut().insert(header::SET_COOKIE, value);
        }
    }
    response
}

async fn ws_handler(
    State(service): State<Arc<RemoteService>>,
    Query(query): Query<TokenQuery>,
    headers: axum::http::HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let token = resolve_token(&query, &headers);
    if !service.is_authorized(token.as_deref()) {
        return (
            axum::http::StatusCode::UNAUTHORIZED,
            "invalid or missing token",
        )
            .into_response();
    }
    if service.is_client_limit_reached() {
        tracing::warn!("rejecting incoming WebSocket connection: client limit reached");
        return (
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "maximum number of connected devices reached",
        )
            .into_response();
    }
    upgrade.on_upgrade(move |socket| handle_socket(socket, service, token))
}

/// Sends the current state first, then forwards broadcast messages until the
/// browser disconnects. A lag re-hydrates from the current state instead of
/// trying to replay what was missed.
async fn handle_socket(mut socket: WebSocket, service: Arc<RemoteService>, token: Option<String>) {
    service.client_connected();
    let mut recheck_rx = service.recheck_tx.subscribe();

    let (hydration, mut receiver) = match service.hub.subscribe() {
        Ok(pair) => pair,
        Err(error) => {
            tracing::error!(%error, "failed to build the initial remote snapshot");
            service.client_disconnected();
            return;
        }
    };

    if send_all(&mut socket, &hydration).await.is_err() {
        service.client_disconnected();
        return;
    }

    loop {
        tokio::select! {
            _ = recheck_rx.recv() => {
                if service.is_authorized(token.as_deref()) {
                    continue;
                }
                tracing::info!("remote client disconnected: its token is no longer valid");
                let _ = socket.send(Message::Close(Some(ws::CloseFrame {
                    code: ws::close_code::POLICY,
                    reason: "session invalidated".into(),
                }))).await;
                break;
            }
            incoming = socket.recv() => {
                match incoming {
                    None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                    // Nothing else the browser sends changes anything — this
                    // view is read-only.
                    Some(Ok(_)) => {}
                }
            }
            outgoing = receiver.recv() => {
                match outgoing {
                    Ok(text) => {
                        if socket.send(Message::Text(text.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(missed)) => {
                        tracing::warn!(missed, "a remote client lagged, re-hydrating it from the current state");
                        match service.hub.hydration_texts() {
                            Ok(hydration) => {
                                if send_all(&mut socket, &hydration).await.is_err() {
                                    break;
                                }
                            }
                            Err(error) => {
                                tracing::error!(%error, "failed to rebuild the snapshot after a lag");
                                break;
                            }
                        }
                    }
                    Err(RecvError::Closed) => break,
                }
            }
        }
    }

    service.client_disconnected();
}

async fn send_all(socket: &mut WebSocket, texts: &[MessageText]) -> Result<(), axum::Error> {
    for text in texts {
        socket.send(Message::Text(text.to_string().into())).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use decktector_core::sim::SimEngine;

    use super::*;

    #[test]
    fn a_freshly_constructed_service_is_off_until_the_settings_turn_it_on() {
        let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(2));
        let service = RemoteService::new(engine, AssetSource::DevServer(1420));

        let status = service.status();

        assert!(!status.listening);
        assert_eq!(status.port, DEFAULT_REMOTE_PORT);
        assert!(status.token.is_none());
        assert!(!status.use_tls);
        assert_eq!(status.max_clients, DEFAULT_MAX_CLIENTS);
    }

    #[tokio::test]
    async fn token_rotation_invalidates_active_token() {
        let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(2));
        let service = RemoteService::new(engine, AssetSource::DevServer(1420));
        service
            .clone()
            .set_config(RemoteConfig {
                enabled: true,
                port: 0,
                interface: String::new(),
                use_tls: false,
                max_clients: DEFAULT_MAX_CLIENTS,
                require_token: true,
            })
            .await
            .expect("bind succeeds");

        let initial_token = service.status().token.expect("service has a token");
        service.regenerate_token();
        let rotated_token = service.status().token.expect("service still has a token");

        assert_ne!(initial_token, rotated_token);
        assert!(service.is_authorized(Some(&rotated_token)));
        assert!(!service.is_authorized(Some(&initial_token)));
    }

    #[tokio::test]
    async fn with_the_token_gate_off_rotation_hands_out_no_token() {
        let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(2));
        let service = RemoteService::new(engine, AssetSource::DevServer(1420));
        service
            .clone()
            .set_config(RemoteConfig {
                enabled: true,
                port: 0,
                interface: String::new(),
                use_tls: false,
                max_clients: DEFAULT_MAX_CLIENTS,
                require_token: false,
            })
            .await
            .expect("bind succeeds");

        service.regenerate_token();

        assert!(service.status().token.is_none());
        assert!(service.is_authorized(None));
    }

    /// A settings blob saved before the option existed has no
    /// `requireToken` key; it must come back with the gate on, not open.
    #[test]
    fn a_config_saved_before_the_option_existed_keeps_the_token_gate() {
        let config: RemoteConfig = serde_json::from_str(
            r#"{"enabled":true,"port":7420,"interface":"","useTls":false,"maxClients":4}"#,
        )
        .expect("legacy config deserializes");

        assert!(config.require_token);
    }

    /// A browser has no way to repeat a page's own query string onto the
    /// `<script src>`/`<link href>` requests that page goes on to make, so
    /// a token carried only in the query string leaves every asset request
    /// unauthenticated — the bundle 401s and the page stays blank. The
    /// cookie `require_token` sets on a successful query-string request is
    /// what makes those follow-up requests authenticate at all.
    #[tokio::test]
    async fn an_asset_request_authenticates_via_the_token_cookie_set_by_the_page_load() {
        use axum::body::Body;
        use axum::http::{header, Request as HttpRequest, StatusCode};
        use tower::ServiceExt;

        let directory = tempfile::tempdir().expect("temp dir creates");
        std::fs::write(directory.path().join("index.html"), "<html>hi</html>")
            .expect("index.html writes");

        let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(2));
        let service = RemoteService::new(
            engine,
            AssetSource::Directory(directory.path().to_path_buf()),
        );
        service
            .clone()
            .set_config(RemoteConfig {
                enabled: true,
                port: 0,
                interface: String::new(),
                use_tls: false,
                max_clients: DEFAULT_MAX_CLIENTS,
                require_token: true,
            })
            .await
            .expect("bind succeeds");
        let token = service
            .status()
            .token
            .expect("a listening service has a token");

        let page_load = build_router(service.clone())
            .oneshot(
                HttpRequest::builder()
                    .uri(format!("/?token={token}"))
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("router does not error");
        assert_eq!(page_load.status(), StatusCode::OK);
        let set_cookie = page_load
            .headers()
            .get(header::SET_COOKIE)
            .expect("the page load sets the token cookie")
            .to_str()
            .expect("header is valid utf-8")
            .to_string();
        let cookie_value = set_cookie.split(';').next().expect("cookie has a value");

        let asset_request = build_router(service)
            .oneshot(
                HttpRequest::builder()
                    .uri("/")
                    .header(header::COOKIE, cookie_value)
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("router does not error");
        assert_eq!(asset_request.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn an_asset_request_under_tls_sets_secure_cookie() {
        use axum::body::Body;
        use axum::http::{header, Request as HttpRequest, StatusCode};
        use tower::ServiceExt;

        let directory = tempfile::tempdir().expect("temp dir creates");
        std::fs::write(directory.path().join("index.html"), "<html>hi</html>")
            .expect("index.html writes");

        let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(2));
        let service = RemoteService::new(
            engine,
            AssetSource::Directory(directory.path().to_path_buf()),
        );
        service
            .clone()
            .set_config(RemoteConfig {
                enabled: true,
                port: 0,
                interface: String::new(),
                use_tls: true,
                max_clients: DEFAULT_MAX_CLIENTS,
                require_token: true,
            })
            .await
            .expect("bind succeeds");
        let token = service
            .status()
            .token
            .expect("a listening service has a token");

        let page_load = build_router(service.clone())
            .oneshot(
                HttpRequest::builder()
                    .uri(format!("/?token={token}"))
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("router does not error");
        assert_eq!(page_load.status(), StatusCode::OK);
        let set_cookie = page_load
            .headers()
            .get(header::SET_COOKIE)
            .expect("the page load sets the token cookie")
            .to_str()
            .expect("header is valid utf-8");
        assert!(set_cookie.contains("; Secure"));
    }

    async fn screen_request(
        service: &Arc<RemoteService>,
        method: &str,
        token: &str,
        body: &str,
    ) -> (axum::http::StatusCode, String) {
        use axum::body::Body;
        use http_body_util::BodyExt;
        use tower::ServiceExt;

        let response = build_router(service.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method(method)
                    .uri(format!("/screen?token={token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .expect("request builds"),
            )
            .await
            .expect("router does not error");
        let status = response.status();
        let bytes = response.into_body().collect().await.expect("body reads");
        (
            status,
            String::from_utf8(bytes.to_bytes().to_vec()).expect("utf-8"),
        )
    }

    fn service_with_screen() -> Arc<RemoteService> {
        let engine: Arc<dyn Engine> = Arc::new(SimEngine::new(2));
        let service = RemoteService::new(engine, AssetSource::DevServer(1420));
        service.lock().token = Some("guest-token".to_string());
        service
            .set_screens(vec![RemoteScreen {
                id: "a".to_string(),
                name: "Lights".to_string(),
                code: "lights".to_string(),
            }])
            .expect("valid screens");
        service
    }

    #[tokio::test]
    async fn a_named_screen_gets_back_the_display_it_saved() {
        use axum::http::StatusCode;
        let service = service_with_screen();

        let (status, body) = screen_request(&service, "GET", "lights", "").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"name":"Lights","display":null}"#);

        let (status, _) = screen_request(&service, "PUT", "lights", r#"{"deckView":"grid"}"#).await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let (_, body) = screen_request(&service, "GET", "lights", "").await;
        assert_eq!(body, r#"{"name":"Lights","display":{"deckView":"grid"}}"#);
    }

    #[tokio::test]
    async fn a_guest_has_no_screen_and_can_save_nothing() {
        use axum::http::StatusCode;
        let service = service_with_screen();

        let (status, _) = screen_request(&service, "GET", "guest-token", "").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = screen_request(&service, "PUT", "guest-token", "{}").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = screen_request(&service, "PUT", "wrong", "{}").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_display_that_is_too_big_or_not_an_object_is_refused() {
        let service = service_with_screen();
        let huge = format!(r#"{{"logo":"{}"}}"#, "x".repeat(MAX_DISPLAY_BYTES));

        for body in [huge.as_str(), "[]", "nonsense"] {
            let (status, _) = screen_request(&service, "PUT", "lights", body).await;
            assert!(status.is_client_error(), "got {status}");
        }
    }
}
