//! Tempo and phase output for lighting/VJ software.
//!
//! Reads every deck's BPM and beat position from the [`Engine`] and sends
//! them as OSC over UDP (grandMA3, MadMapper, Resolume and the like). What
//! goes where is the user's routing table ([`TempoOutputConfig`]): a list of
//! [`OscTarget`]s and a list of [`OscMessageConfig`]s, each one a source
//! (the master or a deck), a kind (BPM, bar start, each beat, or a custom
//! trigger and value), an OSC address and the targets that receive it.
//!
//! A message whose source has no value — no master, unknown BPM, deck
//! absent or not playing — sends nothing: receivers keep their last value.
//!
//! Beats go out as the decks report them, one packet per beat, not at the
//! ~5 Hz rate of the deck status.
//!
//! Two more outputs follow the same decks: [`Ma2OutputService`] sets the
//! Speed Masters of a grandMA2 desk over telnet, and [`LinkOutputService`]
//! leads an Ableton Link session. Each is independent: trouble with one
//! never touches the others.
//!
//! The renderer never talks to this crate directly — the Tauri app shell
//! wraps the services in commands and forwards their status events, the same
//! bridge shape as the timecode layer.
//!
//! [`Engine`]: decktector_core::Engine

pub mod config;
mod feed;
mod link;
mod ma2;
pub mod osc;
mod output;
pub mod plan;
pub mod reading;
mod service;
pub mod status;
pub mod template;
pub mod validation;
pub mod value;

pub use config::{
    BpmRefresh, CustomValue, MessageKind, OscMessageConfig, OscTarget, TempoOutputConfig,
    TempoSource, Trigger, MAX_BPM_DECIMALS, MAX_DECK_ID,
};
pub use link::{LinkOutputConfig, LinkOutputService, LinkOutputStatus};
pub use ma2::{
    CredentialProblem, Ma2OutputConfig, Ma2OutputService, Ma2OutputStatus, Ma2Resend,
    Ma2RouteStatus, Ma2State, Password, SpeedMasterRoute, DEFAULT_PORT as MA2_DEFAULT_PORT,
};
pub use service::{TempoOutputService, FULL_REFRESH_PERIOD};
pub use status::{MessageIssue, TargetIssue, TempoOutputStatus};
pub use validation::ValidTempoConfig;
