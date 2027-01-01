//! Tempo output for grandMA2: sets Speed Masters over the desk's telnet
//! remote (grandMA2 onPC included).
//!
//! One TCP session, lines ended by CR LF: `Login "user" "password"`, then
//! `SpecialMaster 3.N At <whole BPM>` each time a route's rounded BPM
//! changes. Telnet carries all of it, password included, in clear text.
//!
//! A route sends nothing while its deck is stopped. The user can still have
//! the master's last BPM sent again by hand: see [`Ma2Resend`].
//!
//! The login replies [`reply`] looks for are those of a grandMA2 onPC
//! 3.9.61, not a documented protocol. That is why an unknown reply does not
//! stop the output: the BPM is sent all the same and the status says
//! [`Ma2State::LoginUnconfirmed`].

mod command;
mod config;
mod link_timeout;
mod reply;
mod resend;
mod service;
mod session;
#[cfg(test)]
mod tests;

pub use config::{CredentialProblem, Ma2OutputConfig, Password, SpeedMasterRoute, DEFAULT_PORT};
pub use resend::Ma2Resend;
pub use service::{Ma2OutputService, Ma2OutputStatus, Ma2RouteStatus, Ma2State};
