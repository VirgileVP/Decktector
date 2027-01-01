//! Where downloaded tracks are saved: Downloads/Decktector, or the folder the
//! user picked instead.
//!
//! The choice is kept on this side and only ever comes from the native
//! dialog, so the renderer cannot point downloads at a folder the user did
//! not choose.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use anyhow::{bail, Context};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

const CHOICE_FILE: &str = "download-folder.json";
const DEFAULT_SUBFOLDER: &str = "Decktector";

/// What the settings panel shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFolderInfo {
    pub path: String,
    pub is_default: bool,
}

/// The folder downloads go to, its choice mirrored to a file.
#[derive(Debug)]
pub struct DownloadFolder {
    /// `None` when the system has no Downloads folder to offer.
    default: Option<PathBuf>,
    /// Where the choice is kept; `None` keeps it in memory only.
    file: Option<PathBuf>,
    chosen: Mutex<Option<PathBuf>>,
}

impl DownloadFolder {
    pub fn for_app(app: &AppHandle) -> Self {
        let default = app
            .path()
            .download_dir()
            .map(|directory| directory.join(DEFAULT_SUBFOLDER));
        let file = app
            .path()
            .app_data_dir()
            .map(|directory| directory.join(CHOICE_FILE));
        for error in [default.as_ref().err(), file.as_ref().err()]
            .into_iter()
            .flatten()
        {
            tracing::error!(%error, "failed to resolve a folder for downloads");
        }
        Self::open(default.ok(), file.ok())
    }

    /// An unreadable choice falls back to the default folder.
    fn open(default: Option<PathBuf>, file: Option<PathBuf>) -> Self {
        let chosen = file.as_ref().and_then(|file| match read(file) {
            Ok(chosen) => chosen,
            Err(error) => {
                tracing::error!(%error, "failed to read the chosen download folder");
                None
            }
        });
        Self {
            default,
            file,
            chosen: Mutex::new(chosen),
        }
    }

    pub fn info(&self) -> anyhow::Result<DownloadFolderInfo> {
        let chosen = self.lock().clone();
        let is_default = chosen.is_none();
        let path = chosen
            .or_else(|| self.default.clone())
            .context("No Downloads folder was found on this computer. Choose a folder.")?;
        Ok(DownloadFolderInfo {
            path: path.to_string_lossy().into_owned(),
            is_default,
        })
    }

    /// The folder to save into now. A chosen folder that is gone (unplugged
    /// drive, deleted folder) is an error rather than a silent save
    /// elsewhere; the default one is created on first use.
    pub fn destination(&self) -> anyhow::Result<PathBuf> {
        match self.lock().clone() {
            Some(chosen) if chosen.is_dir() => Ok(chosen),
            Some(chosen) => bail!(
                "The download folder {} was not found. Reconnect its drive, or choose another folder in the Interface settings.",
                chosen.display()
            ),
            None => self
                .default
                .clone()
                .context("No Downloads folder was found on this computer. Choose a folder in the Interface settings."),
        }
    }

    /// `None` goes back to the default. Writes first, so a failed write
    /// leaves memory and file in agreement.
    fn set(&self, folder: Option<PathBuf>) -> anyhow::Result<()> {
        let mut chosen = self.lock();
        if let Some(file) = &self.file {
            if let Some(directory) = file.parent() {
                std::fs::create_dir_all(directory)
                    .context("could not create the settings folder")?;
            }
            std::fs::write(file, serde_json::to_vec(&folder)?)
                .context("could not save the download folder")?;
        }
        *chosen = folder;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.chosen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn read(file: &PathBuf) -> anyhow::Result<Option<PathBuf>> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[tauri::command]
pub fn download_folder(folder: State<'_, DownloadFolder>) -> Result<DownloadFolderInfo, String> {
    folder.info().map_err(|error| error.to_string())
}

/// Asks for a folder and saves into it from now on. Returns the folder in
/// use, unchanged if the user cancelled the dialog.
#[tauri::command]
pub async fn choose_download_folder(
    app: AppHandle,
    folder: State<'_, DownloadFolder>,
) -> Result<DownloadFolderInfo, String> {
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Choose where downloaded tracks are saved");
    if let Some(current) = folder.destination().ok().filter(|path| path.is_dir()) {
        dialog = dialog.set_directory(current);
    }
    if let Some(picked) = dialog.blocking_pick_folder() {
        let path = picked
            .into_path()
            .map_err(|error| format!("Unsupported folder location: {error}"))?;
        folder
            .set(Some(path))
            .map_err(|error| format!("{error:#}"))?;
    }
    folder.info().map_err(|error| error.to_string())
}

/// Goes back to Downloads/Decktector.
#[tauri::command]
pub fn reset_download_folder(
    folder: State<'_, DownloadFolder>,
) -> Result<DownloadFolderInfo, String> {
    folder.set(None).map_err(|error| format!("{error:#}"))?;
    folder.info().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own per test, removed at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "decktector-download-folder-{name}-{}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn open(&self) -> DownloadFolder {
            DownloadFolder::open(
                Some(self.0.join("Downloads").join(DEFAULT_SUBFOLDER)),
                Some(self.0.join("data").join(CHOICE_FILE)),
            )
        }

        fn folder(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(&path).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn nothing_chosen_saves_to_the_default_folder() {
        let scratch = Scratch::new("default");
        let folder = scratch.open();

        assert!(folder.info().unwrap().is_default);
        assert_eq!(
            folder.destination().unwrap(),
            scratch.0.join("Downloads").join("Decktector")
        );
    }

    #[test]
    fn the_chosen_folder_is_used_and_kept_across_restarts() {
        let scratch = Scratch::new("chosen");
        let music = scratch.folder("Ma musique d'été");
        scratch.open().set(Some(music.clone())).unwrap();

        let reopened = scratch.open();
        assert_eq!(reopened.destination().unwrap(), music);
        assert_eq!(
            reopened.info().unwrap(),
            DownloadFolderInfo {
                path: music.to_string_lossy().into_owned(),
                is_default: false
            }
        );
    }

    #[test]
    fn going_back_to_the_default_is_kept_across_restarts() {
        let scratch = Scratch::new("reset");
        let folder = scratch.open();
        folder.set(Some(scratch.folder("music"))).unwrap();
        folder.set(None).unwrap();

        assert!(folder.info().unwrap().is_default);
        assert!(scratch.open().info().unwrap().is_default);
    }

    #[test]
    fn a_chosen_folder_that_is_gone_is_an_error_until_it_returns() {
        let scratch = Scratch::new("gone");
        let usb = scratch.folder("usb");
        let folder = scratch.open();
        folder.set(Some(usb.clone())).unwrap();

        std::fs::remove_dir(&usb).unwrap();
        let error = folder.destination().unwrap_err().to_string();
        assert!(error.contains("was not found"), "{error}");
        assert!(!usb.exists());

        std::fs::create_dir(&usb).unwrap();
        assert_eq!(folder.destination().unwrap(), usb);
    }

    #[test]
    fn an_unreadable_choice_falls_back_to_the_default() {
        let scratch = Scratch::new("unreadable");
        std::fs::write(scratch.folder("data").join(CHOICE_FILE), "not json").unwrap();

        assert!(scratch.open().info().unwrap().is_default);
    }
}
