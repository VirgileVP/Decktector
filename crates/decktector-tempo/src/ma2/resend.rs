//! Sending the master's last BPM again, at the user's request.

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use ts_rs::TS;

use super::config::ValidMa2Config;
use crate::config::TempoSource;

/// Whether the master's last BPM can be sent again by hand, and what is in
/// the way if not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "type")]
#[ts(export, export_to = "Ma2Resend.ts")]
pub enum Ma2Resend {
    /// Nothing can be sent to the desk for now.
    #[default]
    NotConnected,
    /// No route follows the master.
    NoMasterRoute,
    /// A deck is playing or on air.
    DecksInUse,
    /// The master has not played since the app was started.
    NoBpmYet,
    Ready {
        bpm: u16,
    },
}

impl Ma2Resend {
    /// For a desk BPMs can be sent to.
    pub(super) fn evaluate(config: &ValidMa2Config, idle: bool, last_bpm: Option<u16>) -> Self {
        let follows_master = config
            .routes
            .iter()
            .any(|route| route.source == TempoSource::Master);
        match last_bpm {
            _ if !follows_master => Self::NoMasterRoute,
            _ if !idle => Self::DecksInUse,
            None => Self::NoBpmYet,
            Some(bpm) => Self::Ready { bpm },
        }
    }
}

/// One press of the button. Answered with the BPM once it is sent; dropped
/// unanswered if it is not.
pub(super) type ResendRequest = oneshot::Sender<u16>;
