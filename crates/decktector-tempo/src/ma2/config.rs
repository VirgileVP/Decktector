//! grandMA2 settings, as the user typed them, and their validation.
//!
//! Unlike the OSC routing table, one mistake makes the whole config
//! unusable: there is a single desk, and half a setup on it would be
//! harder to understand than none.

use std::collections::HashSet;
use std::fmt;
use std::net::{Ipv4Addr, SocketAddrV4};

use decktector_core::model::DeckId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::{TempoSource, MAX_DECK_ID};

/// The port grandMA2's telnet remote listens on.
pub const DEFAULT_PORT: u16 = 30000;

/// Speed Masters 3.1 to 3.16.
const MAX_SPEED_MASTER: u8 = 16;

/// One Speed Master and the deck whose BPM it follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SpeedMasterRoute.ts")]
pub struct SpeedMasterRoute {
    /// Opaque id the status refers to.
    pub id: String,
    pub source: TempoSource,
    /// The N of Speed Master 3.N, 1-16.
    pub speed_master: u8,
}

/// Settings of the grandMA2 output. The password is not one of them: it is
/// handed over separately, as a [`Password`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "Ma2OutputConfig.ts")]
pub struct Ma2OutputConfig {
    pub enabled: bool,
    /// An IPv4 literal.
    pub host: String,
    pub port: u16,
    /// The grandMA2 user to log in as.
    pub user: String,
    pub routes: Vec<SpeedMasterRoute>,
}

impl Default for Ma2OutputConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: DEFAULT_PORT,
            user: String::new(),
            routes: Vec::new(),
        }
    }
}

/// Why a user name or password cannot be sent. Inside a quoted argument,
/// either character could end the argument and start another command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CredentialProblem {
    #[error("double quotes are not allowed")]
    Quote,
    #[error("line breaks and other control characters are not allowed")]
    ControlCharacter,
}

fn check_credential(value: &str) -> Result<(), CredentialProblem> {
    if value.contains('"') {
        return Err(CredentialProblem::Quote);
    }
    if value.chars().any(char::is_control) {
        return Err(CredentialProblem::ControlCharacter);
    }
    Ok(())
}

/// The grandMA2 user's password. Only the login line ever reads it back; it
/// deliberately has no `Display`, `Serialize` or `Clone`.
pub struct Password(String);

impl Password {
    /// An empty password is fine: grandMA2 users may have none.
    pub fn new(value: String) -> Result<Self, CredentialProblem> {
        check_credential(&value)?;
        Ok(Self(value))
    }

    /// For [`super::command::login_line`], and for the service to tell a new
    /// password from the one in use.
    pub(super) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(***)")
    }
}

/// Why a config cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(super) enum ConfigProblem {
    #[error("the console address must be an IPv4 address, such as 192.168.1.20")]
    InvalidHost,
    #[error("port 0 is not a valid console port")]
    InvalidPort,
    #[error("the user name is missing")]
    MissingUser,
    #[error("the user name cannot be used: {0}")]
    InvalidUser(CredentialProblem),
    #[error("no Speed Master is set up")]
    NoRoutes,
    #[error("Speed Master 3.{0} does not exist (they are 3.1 to 3.{max})", max = MAX_SPEED_MASTER)]
    SpeedMasterOutOfRange(u8),
    #[error("deck {0} does not exist (decks are 1 to {max})", max = MAX_DECK_ID)]
    DeckOutOfRange(DeckId),
    #[error("Speed Master 3.{0} is used more than once")]
    DuplicateSpeedMaster(u8),
}

/// A config that passed validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ValidMa2Config {
    pub address: SocketAddrV4,
    pub user: String,
    /// Never empty, and no two for the same Speed Master.
    pub routes: Vec<SpeedMasterRoute>,
}

impl Ma2OutputConfig {
    /// Reports the first problem found, whether or not the output is
    /// enabled.
    pub(super) fn validate(&self) -> Result<ValidMa2Config, ConfigProblem> {
        let host: Ipv4Addr = self
            .host
            .trim()
            .parse()
            .map_err(|_| ConfigProblem::InvalidHost)?;
        if self.port == 0 {
            return Err(ConfigProblem::InvalidPort);
        }
        if self.user.trim().is_empty() {
            return Err(ConfigProblem::MissingUser);
        }
        check_credential(&self.user).map_err(ConfigProblem::InvalidUser)?;
        check_routes(&self.routes)?;
        Ok(ValidMa2Config {
            address: SocketAddrV4::new(host, self.port),
            user: self.user.clone(),
            routes: self.routes.clone(),
        })
    }
}

fn check_routes(routes: &[SpeedMasterRoute]) -> Result<(), ConfigProblem> {
    if routes.is_empty() {
        return Err(ConfigProblem::NoRoutes);
    }
    let mut taken = HashSet::new();
    for route in routes {
        if !(1..=MAX_SPEED_MASTER).contains(&route.speed_master) {
            return Err(ConfigProblem::SpeedMasterOutOfRange(route.speed_master));
        }
        if let TempoSource::Deck { deck_id } = route.source {
            if !(1..=MAX_DECK_ID).contains(&deck_id) {
                return Err(ConfigProblem::DeckOutOfRange(deck_id));
            }
        }
        // Two decks on one Speed Master would keep overwriting each other.
        if !taken.insert(route.speed_master) {
            return Err(ConfigProblem::DuplicateSpeedMaster(route.speed_master));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(id: &str, speed_master: u8) -> SpeedMasterRoute {
        SpeedMasterRoute {
            id: id.to_string(),
            source: TempoSource::Master,
            speed_master,
        }
    }

    fn config() -> Ma2OutputConfig {
        Ma2OutputConfig {
            enabled: true,
            host: "10.0.0.5".to_string(),
            port: DEFAULT_PORT,
            user: "vj".to_string(),
            routes: vec![route("r1", 1)],
        }
    }

    #[test]
    fn default_is_disabled_on_the_telnet_port() {
        let config = Ma2OutputConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.port, 30000);
        assert!(config.routes.is_empty());
    }

    #[test]
    fn a_usable_config_keeps_its_routes() {
        let mut config = config();
        config.host = " 10.0.0.5 ".to_string();
        config.routes = vec![route("first", 1), route("last", 16)];
        assert_eq!(
            config.validate(),
            Ok(ValidMa2Config {
                address: SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 5), 30000),
                user: "vj".to_string(),
                routes: config.routes.clone(),
            })
        );
    }

    #[test]
    fn hosts_other_than_ipv4_are_invalid() {
        for host in ["", "localhost", "::1", "256.0.0.1", "10.0.0"] {
            let config = Ma2OutputConfig {
                host: host.to_string(),
                ..config()
            };
            assert_eq!(config.validate(), Err(ConfigProblem::InvalidHost), "{host}");
        }
    }

    #[test]
    fn port_zero_is_invalid() {
        let config = Ma2OutputConfig {
            port: 0,
            ..config()
        };
        assert_eq!(config.validate(), Err(ConfigProblem::InvalidPort));
    }

    #[test]
    fn a_blank_user_is_invalid() {
        for user in ["", "  "] {
            let config = Ma2OutputConfig {
                user: user.to_string(),
                ..config()
            };
            assert_eq!(config.validate(), Err(ConfigProblem::MissingUser));
        }
    }

    #[test]
    fn quotes_and_control_characters_are_refused_in_credentials() {
        for (value, problem) in [
            ("a\"b", CredentialProblem::Quote),
            ("a\rb", CredentialProblem::ControlCharacter),
            ("a\nb", CredentialProblem::ControlCharacter),
            ("a\0b", CredentialProblem::ControlCharacter),
            ("a\tb", CredentialProblem::ControlCharacter),
            ("a\u{1b}b", CredentialProblem::ControlCharacter),
            ("a\u{7f}b", CredentialProblem::ControlCharacter),
            ("a\u{85}b", CredentialProblem::ControlCharacter),
        ] {
            assert_eq!(
                Password::new(value.to_string()).err(),
                Some(problem),
                "{value:?}"
            );
            let config = Ma2OutputConfig {
                user: value.to_string(),
                ..config()
            };
            assert_eq!(
                config.validate(),
                Err(ConfigProblem::InvalidUser(problem)),
                "{value:?}"
            );
        }
    }

    #[test]
    fn an_empty_password_is_accepted() {
        assert_eq!(Password::new(String::new()).unwrap().expose(), "");
    }

    #[test]
    fn speed_masters_outside_1_to_16_are_invalid() {
        for speed_master in [0, 17] {
            let config = Ma2OutputConfig {
                routes: vec![route("r1", speed_master)],
                ..config()
            };
            assert_eq!(
                config.validate(),
                Err(ConfigProblem::SpeedMasterOutOfRange(speed_master))
            );
        }
    }

    #[test]
    fn decks_outside_1_to_6_are_invalid() {
        for deck_id in [0, 7] {
            let mut config = config();
            config.routes[0].source = TempoSource::Deck { deck_id };
            assert_eq!(
                config.validate(),
                Err(ConfigProblem::DeckOutOfRange(deck_id))
            );
        }
    }

    #[test]
    fn two_routes_to_one_speed_master_are_invalid() {
        let config = Ma2OutputConfig {
            routes: vec![route("r1", 2), route("r2", 2)],
            ..config()
        };
        assert_eq!(
            config.validate(),
            Err(ConfigProblem::DuplicateSpeedMaster(2))
        );
    }

    #[test]
    fn no_route_at_all_is_invalid() {
        let config = Ma2OutputConfig {
            routes: vec![],
            ..config()
        };
        assert_eq!(config.validate(), Err(ConfigProblem::NoRoutes));
    }

    #[test]
    fn debug_hides_the_password() {
        let password = Password::new("secret".to_string()).unwrap();
        assert_eq!(format!("{password:?}"), "Password(***)");
    }

    #[test]
    fn config_uses_camel_case_field_names() {
        let json = serde_json::to_value(config()).unwrap();
        assert_eq!(json["routes"][0]["speedMaster"], 1);
        assert_eq!(
            serde_json::from_value::<Ma2OutputConfig>(json).unwrap(),
            config()
        );
    }
}
