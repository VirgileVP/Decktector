//! The lines sent to the desk.

use std::fmt;

use super::config::Password;

/// The BPMs a Speed Master is given; anything else is not a tempo.
const BPM_RANGE: std::ops::RangeInclusive<f64> = 1.0..=999.0;

/// A login command. A type of its own so that printing it by mistake does
/// not reveal the password.
pub(super) struct LoginLine(String);

impl LoginLine {
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for LoginLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LoginLine(***)")
    }
}

/// `user` must have passed validation. Without a stored password, the login
/// is attempted with an empty one.
pub(super) fn login_line(user: &str, password: Option<&Password>) -> LoginLine {
    let password = password.map_or("", Password::expose);
    LoginLine(format!("Login \"{user}\" \"{password}\"\r\n"))
}

/// Sets Speed Master `3.speed_master` to `bpm`, rounded.
pub(super) fn speed_line(speed_master: u8, bpm: f64) -> String {
    format!("SpecialMaster 3.{speed_master} At {}\r\n", bpm.round())
}

/// `bpm` as the desk gets it, `None` when it is not a sendable tempo.
pub(super) fn round_bpm(bpm: f64) -> Option<u16> {
    let rounded = bpm.round();
    // NaN and the infinities are in no range.
    BPM_RANGE.contains(&rounded).then_some(rounded as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password() -> Password {
        Password::new("secret".to_string()).unwrap()
    }

    #[test]
    fn login_quotes_the_user_and_the_password() {
        assert_eq!(
            login_line("vj", Some(&password())).as_bytes(),
            b"Login \"vj\" \"secret\"\r\n"
        );
    }

    #[test]
    fn login_without_a_password_sends_an_empty_one() {
        assert_eq!(login_line("vj", None).as_bytes(), b"Login \"vj\" \"\"\r\n");
    }

    #[test]
    fn debug_hides_the_login_line() {
        let line = format!("{:?}", login_line("vj", Some(&password())));
        assert!(!line.contains("secret"), "{line}");
    }

    #[test]
    fn speed_is_a_whole_bpm() {
        assert_eq!(speed_line(1, 127.6), "SpecialMaster 3.1 At 128\r\n");
        assert_eq!(speed_line(16, 90.0), "SpecialMaster 3.16 At 90\r\n");
    }

    #[test]
    fn only_tempos_from_1_to_999_are_sendable() {
        assert_eq!(round_bpm(127.6), Some(128));
        assert_eq!(round_bpm(0.5), Some(1));
        assert_eq!(round_bpm(999.4), Some(999));
        for bpm in [
            0.4,
            0.0,
            -120.0,
            999.5,
            1e12,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(round_bpm(bpm), None, "{bpm}");
        }
    }
}
