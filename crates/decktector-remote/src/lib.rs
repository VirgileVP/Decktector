//! LAN web server that streams the engine's state to remote browsers.
//!
//! A read-only second screen: any browser on the local network can watch
//! the same decks the desktop app shows, fed by the same [`Engine`] handle
//! the Tauri shell uses. The one thing a browser can store is the display
//! settings of its own named screen (see [`screens`]). This crate knows nothing about Tauri — it depends
//! only on `decktector-core`, the same shape as `decktector-timecode`.
//!
//! [`Engine`]: decktector_core::Engine

pub mod assets;
pub mod hub;
pub mod qr;
pub mod screens;
pub mod server;
pub mod tls;
pub mod wire;

pub use assets::AssetSource;
pub use screens::{RemoteScreen, ScreenStore};
pub use server::{
    RemoteConfig, RemoteService, RemoteStatus, DEFAULT_MAX_CLIENTS, DEFAULT_REMOTE_PORT,
};
