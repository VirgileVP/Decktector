//! Named screens: remote browsers with a code of their own, which stays the
//! same across restarts, and display settings the server keeps for them.
//!
//! The settings are whatever JSON object the page saved. Nothing here reads
//! them: both ends are the same renderer code, and it is the page that
//! checks them before use.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Shortest code accepted: anything less is found by trying a few.
const MIN_CODE_LENGTH: usize = 4;
const MAX_CODE_LENGTH: usize = 64;

/// A named screen, as the settings panel edits it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "RemoteScreen.ts")]
pub struct RemoteScreen {
    /// Never changes, so renaming a screen or changing its code keeps its
    /// display settings.
    pub id: String,
    pub name: String,
    /// What the screen's link carries as its token.
    pub code: String,
}

/// A screen with what it last saved; `None` until it first does.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredScreen {
    #[serde(flatten)]
    screen: RemoteScreen,
    #[serde(default)]
    display: Option<Value>,
}

/// The named screens, mirrored to a file on every change.
#[derive(Debug, Default)]
pub struct ScreenStore {
    /// `None` keeps everything in memory only.
    path: Option<PathBuf>,
    screens: Mutex<Vec<StoredScreen>>,
}

impl ScreenStore {
    /// Opens the store kept at `path`, empty if there is none yet. A file
    /// that cannot be read is set aside rather than overwritten.
    pub fn open(path: PathBuf) -> Self {
        let screens = match read(&path) {
            Ok(screens) => screens,
            Err(error) => {
                tracing::error!(%error, path = %path.display(), "failed to read the named screens");
                if let Err(error) = std::fs::rename(&path, path.with_extension("json.invalid")) {
                    tracing::error!(%error, "failed to set the unreadable screens file aside");
                }
                Vec::new()
            }
        };
        Self {
            path: Some(path),
            screens: Mutex::new(screens),
        }
    }

    pub fn list(&self) -> Vec<RemoteScreen> {
        self.lock()
            .iter()
            .map(|stored| stored.screen.clone())
            .collect()
    }

    /// Replaces the list. Screens already known keep their display settings;
    /// those left out lose them.
    pub fn replace(&self, screens: Vec<RemoteScreen>) -> anyhow::Result<()> {
        check(&screens)?;
        let mut current = self.lock();
        let next = screens
            .into_iter()
            .map(|screen| StoredScreen {
                display: current
                    .iter()
                    .find(|stored| stored.screen.id == screen.id)
                    .and_then(|stored| stored.display.clone()),
                screen,
            })
            .collect();
        self.save(&mut current, next)
    }

    /// The name and display settings of the screen `code` belongs to.
    pub fn find(&self, code: &str) -> Option<(String, Option<Value>)> {
        self.lock()
            .iter()
            .find(|stored| stored.screen.code == code)
            .map(|stored| (stored.screen.name.clone(), stored.display.clone()))
    }

    pub fn has_code(&self, code: &str) -> bool {
        self.lock().iter().any(|stored| stored.screen.code == code)
    }

    /// Keeps `display` for the screen `code` belongs to. Returns whether
    /// there is such a screen.
    pub fn set_display(&self, code: &str, display: Value) -> anyhow::Result<bool> {
        let mut current = self.lock();
        let mut next = current.clone();
        let Some(stored) = next.iter_mut().find(|stored| stored.screen.code == code) else {
            return Ok(false);
        };
        stored.display = Some(display);
        self.save(&mut current, next)?;
        Ok(true)
    }

    /// Writes first, so a failed write leaves memory and file in agreement.
    fn save(&self, current: &mut Vec<StoredScreen>, next: Vec<StoredScreen>) -> anyhow::Result<()> {
        if let Some(path) = &self.path {
            write(path, &next)?;
        }
        *current = next;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Vec<StoredScreen>> {
        self.screens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn read(path: &Path) -> anyhow::Result<Vec<StoredScreen>> {
    let screens: Vec<StoredScreen> = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    check(screens.iter().map(|stored| &stored.screen))?;
    Ok(screens)
}

/// Goes through a second file, so a crash midway cannot leave half a list.
fn write(path: &Path, screens: &[StoredScreen]) -> anyhow::Result<()> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory).context("could not create the settings folder")?;
    }
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, serde_json::to_vec_pretty(screens)?)
        .and_then(|()| std::fs::rename(&partial, path))
        .context("could not save the named screens")
}

/// A code travels in a URL and a cookie, hence the plain characters.
fn check<'a>(screens: impl IntoIterator<Item = &'a RemoteScreen>) -> anyhow::Result<()> {
    let mut ids = HashSet::new();
    let mut codes = HashSet::new();
    for screen in screens {
        let code = screen.code.as_str();
        if !(MIN_CODE_LENGTH..=MAX_CODE_LENGTH).contains(&code.len())
            || !code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            bail!(
                "A code is {MIN_CODE_LENGTH} to {MAX_CODE_LENGTH} letters, digits, dashes or underscores, without spaces or accents."
            );
        }
        if !codes.insert(code) {
            bail!("Another screen already uses this code.");
        }
        if !ids.insert(screen.id.as_str()) {
            bail!("Two screens share the same id.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn screen(id: &str, code: &str) -> RemoteScreen {
        RemoteScreen {
            id: id.to_string(),
            name: format!("Screen {id}"),
            code: code.to_string(),
        }
    }

    #[test]
    fn screens_and_their_display_survive_a_restart() {
        let directory = tempfile::tempdir().expect("temp dir creates");
        let path = directory.path().join("nested").join("screens.json");
        let store = ScreenStore::open(path.clone());
        store.replace(vec![screen("a", "lights")]).expect("saves");
        assert!(store
            .set_display("lights", json!({ "deckView": "grid" }))
            .expect("saves"));

        let reopened = ScreenStore::open(path);

        assert_eq!(reopened.list(), vec![screen("a", "lights")]);
        assert_eq!(
            reopened.find("lights"),
            Some(("Screen a".to_string(), Some(json!({ "deckView": "grid" }))))
        );
    }

    #[test]
    fn a_new_code_keeps_the_display_and_retires_the_old_one() {
        let store = ScreenStore::default();
        store.replace(vec![screen("a", "lights")]).expect("valid");
        store.set_display("lights", json!({})).expect("saves");

        store.replace(vec![screen("a", "lights-2")]).expect("valid");

        assert!(!store.has_code("lights"));
        assert_eq!(
            store.find("lights-2").and_then(|(_, display)| display),
            Some(json!({}))
        );
    }

    #[test]
    fn unusable_or_duplicate_codes_are_refused_and_change_nothing() {
        let store = ScreenStore::default();
        store.replace(vec![screen("a", "lights")]).expect("valid");

        for code in ["", "abc", "two words", "régie", "a;b=c", &"x".repeat(65)] {
            assert!(store.replace(vec![screen("a", code)]).is_err(), "{code:?}");
        }
        assert!(store
            .replace(vec![screen("a", "same"), screen("b", "same")])
            .is_err());
        assert_eq!(store.list(), vec![screen("a", "lights")]);
    }

    #[test]
    fn nothing_is_kept_for_an_unknown_code() {
        let store = ScreenStore::default();
        assert!(!store.set_display("nobody", json!({})).expect("no write"));
    }

    #[test]
    fn an_unreadable_file_is_set_aside_not_overwritten() {
        let directory = tempfile::tempdir().expect("temp dir creates");
        let path = directory.path().join("screens.json");
        std::fs::write(&path, "not json").expect("writes");

        let store = ScreenStore::open(path);
        store.replace(vec![screen("a", "lights")]).expect("saves");

        let kept = std::fs::read_to_string(directory.path().join("screens.json.invalid"));
        assert_eq!(kept.expect("set aside"), "not json");
    }
}
