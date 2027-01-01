//! Ableton Link output: leads a Link session with a deck's tempo and bar.
//!
//! Decktector relays an external clock, the decks. It imposes their tempo and
//! bar on the session, takes them back when another app changes them, and
//! never follows the session itself.

mod align;
mod service;
mod session;

pub use service::{LinkOutputConfig, LinkOutputService, LinkOutputStatus};
