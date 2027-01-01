//! What the desk answers to a login.
//!
//! The texts looked for were seen on a grandMA2 onPC 3.9.61. Nothing read here may reach a log, an error or
//! the status: a desk may echo the login line, password included.

/// How much of the reply is kept while the login is undecided. Far more than
/// a greeting and an answer; older text is dropped.
const MAX_REPLY_LENGTH: usize = 4096;

/// The failed command read back, and the answer to any other command until
/// someone logs in.
const REFUSED: &[&str] = &["error : login", "login needed"];
/// The answer to a connection while Telnet is off in the desk's settings.
const DISABLED: &str = "remote commandline disabled";

/// Telnet's "interpret as command" byte and the commands that matter here.
const IAC: char = '\u{ff}';
const SUBNEGOTIATION_START: char = '\u{fa}';
const SUBNEGOTIATION_END: char = '\u{f0}';
/// WILL, WONT, DO and DONT, each followed by an option.
const WILL: char = '\u{fb}';
const DONT: char = '\u{fe}';

const ESCAPE: char = '\u{1b}';
const BELL: char = '\u{7}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LoginOutcome {
    Accepted,
    Refused,
}

/// The reply so far, however it was cut into reads.
pub(super) struct ReplyBuffer {
    user: String,
    bytes: Vec<u8>,
}

impl ReplyBuffer {
    /// For the login of `user`.
    pub fn new(user: &str) -> Self {
        Self {
            user: user.to_string(),
            bytes: Vec::new(),
        }
    }

    /// Takes in what was just read and tells what the whole reply means.
    pub fn push(&mut self, bytes: &[u8]) -> Option<LoginOutcome> {
        self.bytes.extend_from_slice(bytes);
        // One char per byte, so that telnet commands, which are not valid
        // UTF-8, survive; the texts looked for are plain ASCII.
        let text = to_chars(&self.bytes);
        let excess = self.bytes.len().saturating_sub(MAX_REPLY_LENGTH);
        self.bytes.drain(..excess);
        classify_reply(&text, &self.user)
    }
}

/// One char per byte.
pub(super) fn to_chars(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// Whether the desk said that it takes no Telnet commands at all.
pub(super) fn is_disabled(text: &str) -> bool {
    normalize(text).contains(DISABLED)
}

fn normalize(text: &str) -> String {
    strip_ansi(&strip_telnet(text)).to_ascii_lowercase()
}

/// Finds the login's outcome in `text`, one char per byte received. Ignores
/// case, telnet commands and ANSI escapes. Should `text` hold both outcomes,
/// the last one counts.
///
/// Only `user` being in is a success: the desk greets every connection as
/// logged in as guest, who may not do anything.
fn classify_reply(text: &str, user: &str) -> Option<LoginOutcome> {
    let text = normalize(text);
    let accepted =
        format!("logged in as user '{}'", to_chars(user.as_bytes())).to_ascii_lowercase();
    let refused = REFUSED.iter().filter_map(|phrase| text.rfind(phrase)).max();
    match (text.rfind(&accepted), refused) {
        (None, None) => None,
        (accepted, refused) if accepted > refused => Some(LoginOutcome::Accepted),
        _ => Some(LoginOutcome::Refused),
    }
}

/// Removes telnet commands; one cut short by the end of `text` goes too.
fn strip_telnet(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char != IAC {
            kept.push(char);
            continue;
        }
        match chars.next() {
            Some(WILL..=DONT) => {
                chars.next();
            }
            Some(SUBNEGOTIATION_START) => {
                while let Some(char) = chars.next() {
                    if char == IAC && chars.next() == Some(SUBNEGOTIATION_END) {
                        break;
                    }
                }
            }
            // Doubled, it stands for itself.
            Some(IAC) => kept.push(IAC),
            _ => {}
        }
    }
    kept
}

/// Removes ANSI escape sequences; one cut short by the end of `text` goes
/// too.
fn strip_ansi(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char != ESCAPE {
            kept.push(char);
            continue;
        }
        match chars.next() {
            // Control sequence (colours, cursor): up to its final letter.
            Some('[') => {
                chars.find(|char| matches!(char, '@'..='~'));
            }
            // System command (window title): up to BEL or ESC \.
            Some(']') => {
                while let Some(char) = chars.next() {
                    if char == BELL {
                        break;
                    }
                    if char == ESCAPE {
                        chars.next();
                        break;
                    }
                }
            }
            // Character set and the like: one more char.
            Some(' '..='/') => {
                chars.next();
            }
            _ => {}
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a grandMA2 onPC 3.9.61 sends them.
    const GREETING: &str = "\u{1b}[37m\r\nLogged in as User 'guest'\n\r\r [Channel]>\u{1b}[K\
        Please login !\r\n\r [Channel]>\u{1b}[K";
    const REFUSAL: &str = "Executing : \u{1b}[32mLogin\u{1b}[37m \"vj\" \"x\"\n\r\
        \u{1b}[31mError : Login \"vj\" \"x\"\u{1b}[37m\n\rError #72: COMMAND NOT EXECUTED\n\r\
        \r [Channel]>\u{1b}[K";

    fn classify_reply(text: &str) -> Option<LoginOutcome> {
        super::classify_reply(text, "vj")
    }

    #[test]
    fn the_greeting_as_guest_is_no_login() {
        assert_eq!(classify_reply(GREETING), None);
    }

    #[test]
    fn a_refusal_after_the_greeting_is_recognised() {
        assert_eq!(
            classify_reply(&format!("{GREETING}{REFUSAL}")),
            Some(LoginOutcome::Refused)
        );
    }

    #[test]
    fn being_in_as_someone_else_is_no_login() {
        assert_eq!(classify_reply("Logged in as User 'vj2'"), None);
        assert_eq!(
            classify_reply("Logged in as User 'VJ'"),
            Some(LoginOutcome::Accepted)
        );
    }

    #[test]
    fn a_disabled_command_line_is_recognised() {
        assert!(is_disabled("\nRemote commandline disabled\n\r"));
        assert!(!is_disabled(GREETING));
    }

    #[test]
    fn a_logged_in_reply_is_accepted() {
        assert_eq!(
            classify_reply("Logged in as User 'vj'\r\n"),
            Some(LoginOutcome::Accepted)
        );
    }

    #[test]
    fn refusals_are_recognised_whatever_their_case() {
        for text in [REFUSAL, "ERROR : LOGIN \"vj\"", "Error #43: LOGIN NEEDED"] {
            assert_eq!(classify_reply(text), Some(LoginOutcome::Refused), "{text}");
        }
    }

    #[test]
    fn anything_else_is_undecided() {
        for text in ["", "grandMA2 onPC\r\n[Channel]>", "Login \"vj\" \"x\"\r\n"] {
            assert_eq!(classify_reply(text), None, "{text}");
        }
    }

    #[test]
    fn the_last_outcome_counts() {
        assert_eq!(
            classify_reply("login needed\r\nLogged in as User 'vj'"),
            Some(LoginOutcome::Accepted)
        );
        assert_eq!(
            classify_reply("Logged in as User 'vj'\r\nlogin needed"),
            Some(LoginOutcome::Refused)
        );
    }

    #[test]
    fn ansi_escapes_are_ignored() {
        for text in [
            "\u{1b}[32mLogged\u{1b}[0m in \u{1b}[1;4mas User 'vj'",
            "Logged \u{1b}]0;title\u{7}in as User 'vj'",
            "Logged \u{1b}]0;title\u{1b}\\in as User 'vj'",
            "Logged \u{1b}(Bin as User 'vj'",
        ] {
            assert_eq!(
                classify_reply(text),
                Some(LoginOutcome::Accepted),
                "{text:?}"
            );
        }
    }

    #[test]
    fn telnet_commands_are_ignored() {
        for text in [
            "\u{ff}\u{fb}\u{1}Logged in as User 'vj'",
            "Logged \u{ff}\u{fd}\u{3}in as User 'vj'",
            "Logged \u{ff}\u{f9}in as User 'vj'",
            "Logged \u{ff}\u{fa}\u{18}login needed\u{ff}\u{f0}in as User 'vj'",
        ] {
            assert_eq!(
                classify_reply(text),
                Some(LoginOutcome::Accepted),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_reply_can_be_cut_anywhere() {
        let reply =
            b"\xff\xfb\x01\xc3\xa9 \x1b[31mLogged\xff\xfa\x18\x01\xff\xf0 in\x1b[0m as User 'vj'";
        for cut in 0..=reply.len() {
            let mut buffer = ReplyBuffer::new("vj");
            let first = buffer.push(&reply[..cut]);
            assert_eq!(
                first.or(buffer.push(&reply[cut..])),
                Some(LoginOutcome::Accepted),
                "cut at {cut}"
            );
        }

        let mut buffer = ReplyBuffer::new("vj");
        let outcomes: Vec<_> = reply
            .iter()
            .filter_map(|&byte| buffer.push(&[byte]))
            .collect();
        assert_eq!(outcomes.first(), Some(&LoginOutcome::Accepted));
    }

    #[test]
    fn the_kept_reply_is_bounded_and_still_decides() {
        let mut buffer = ReplyBuffer::new("vj");
        for _ in 0..100 {
            assert_eq!(buffer.push(&[b'x'; 1000]), None);
            assert!(buffer.bytes.len() <= MAX_REPLY_LENGTH);
        }
        assert_eq!(buffer.push(b"login nee"), None);
        assert_eq!(buffer.push(b"ded"), Some(LoginOutcome::Refused));
    }
}
