//! Settings and the signed-in session, kept in the user's own folders.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::jellyfin::Sort;
use crate::player::EngineChoice;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipMode {
    #[default]
    Ask,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubtitleMode {
    /// What the server suggests.
    #[default]
    Automatic,
    Always,
    OnlyForced,
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub device_id: String,
    pub server: Option<Server>,
    pub engine: EngineChoice,
    pub hardware_decoding: bool,
    /// Bits per second; None sends the original file.
    pub max_bitrate: Option<i64>,
    pub audio_language: Option<String>,
    pub subtitle_language: Option<String>,
    pub subtitle_mode: SubtitleMode,
    pub subtitle_scale: f32,
    pub skip_intros: SkipMode,
    pub skip_credits: SkipMode,
    pub autoplay_next: bool,
    pub skip_seconds: u32,
    pub volume: u32,
    pub library_sort: Sort,
    /// Libraries as lines of text instead of posters.
    pub library_lines: bool,
    /// The latest first.
    pub recent_channels: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Server {
    pub address: String,
    pub name: String,
    pub user_id: String,
    pub user_name: String,
    #[serde(default)]
    pub avatar_tag: Option<String>,
    /// The picture behind the sign-in page: something from this server.
    #[serde(default)]
    pub picture: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            server: None,
            engine: EngineChoice::Automatic,
            hardware_decoding: true,
            max_bitrate: None,
            audio_language: None,
            subtitle_language: None,
            subtitle_mode: SubtitleMode::Automatic,
            subtitle_scale: 1.0,
            skip_intros: SkipMode::Ask,
            skip_credits: SkipMode::Ask,
            autoplay_next: true,
            skip_seconds: 10,
            volume: 100,
            library_sort: Sort::Name,
            library_lines: false,
            recent_channels: Vec::new(),
        }
    }
}

/// LUMEN_HOME puts everything in one folder (for tests and portable use).
fn folder(standard: Option<PathBuf>) -> PathBuf {
    match std::env::var_os("LUMEN_HOME") {
        Some(home) => home.into(),
        None => standard.unwrap_or_else(std::env::temp_dir).join("Lumen"),
    }
}

pub fn config_dir() -> PathBuf {
    folder(dirs::config_dir())
}

pub fn cache_dir() -> PathBuf {
    folder(dirs::cache_dir()).join("images")
}

pub fn log_file() -> PathBuf {
    folder(dirs::data_local_dir()).join("lumen.log")
}

impl Settings {
    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        let mut settings: Self = fs::read(&path).map(|bytes| Self::parse(&bytes)).unwrap_or_default();
        if settings.device_id.is_empty() {
            settings.device_id = new_id();
            settings.save();
        }
        settings
    }

    /// A value this version does not know costs only that setting, not the sign-in and all the others.
    fn parse(bytes: &[u8]) -> Self {
        if let Ok(settings) = serde_json::from_slice(bytes) {
            return settings;
        }
        let Ok(serde_json::Value::Object(stored)) = serde_json::from_slice(bytes) else { return Self::default() };
        let mut good = serde_json::Map::new();
        for (name, value) in stored {
            good.insert(name.clone(), value);
            if serde_json::from_value::<Self>(good.clone().into()).is_err() {
                log::warn!("the setting {name} is not understood and starts over");
                good.remove(&name);
            }
        }
        serde_json::from_value(good.into()).unwrap_or_default()
    }

    pub fn save(&self) {
        let text = serde_json::to_vec_pretty(self).expect("settings are plain data");
        if let Err(e) = write_private(&config_dir().join("settings.json"), &text) {
            log::error!("settings not saved: {e}");
        }
    }
}

/// Readable by this user only, and never left half-written.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    fs::create_dir_all(path.parent().expect("a file in a folder"))?;
    let temporary = path.with_extension("tmp");
    let _ = fs::remove_file(&temporary);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&temporary)?.write_all(bytes)?;
    fs::rename(temporary, path)
}

fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    // Only has to be unique; the standard library's random hasher seeds are plenty.
    let part = || RandomState::new().build_hasher().finish();
    format!("lumen-{:016x}{:016x}", part(), part())
}

/// The access token: in the system's key store on macOS and Windows, in a private file elsewhere.
pub mod token {
    use super::*;

    fn file() -> PathBuf {
        config_dir().join("session")
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn entry(user: &str) -> Option<keyring::Entry> {
        // Tests and portable copies stay out of the user's key store.
        if std::env::var_os("LUMEN_HOME").is_some() {
            return None;
        }
        keyring::Entry::new("Lumen", user).ok()
    }

    pub fn save(user: &str, token: &str) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(entry) = entry(user) {
            match entry.set_password(token) {
                Ok(()) => {
                    let _ = fs::remove_file(file());
                    return;
                }
                Err(e) => log::warn!("key store unavailable, using a private file: {e}"),
            }
        }
        let _ = user;
        if let Err(e) = write_private(&file(), token.as_bytes()) {
            log::error!("sign-in not saved: {e}");
        }
    }

    pub fn load(user: &str) -> Option<String> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(token) = entry(user).and_then(|e| e.get_password().ok()) {
            return Some(token);
        }
        let _ = user;
        fs::read_to_string(file()).ok().filter(|t| !t.is_empty())
    }

    pub fn forget(user: &str) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(entry) = entry(user) {
            let _ = entry.delete_credential();
        }
        let _ = user;
        let _ = fs::remove_file(file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_or_damaged_settings_still_load() {
        let s: Settings = serde_json::from_str(r#"{"volume":40,"something_new":true}"#).unwrap();
        assert_eq!(s.volume, 40);
        assert!(s.hardware_decoding);
        let s = Settings::parse(br#"{"engine":"Unheard of","volume":40,"device_id":"kept"}"#);
        assert_eq!((s.volume, s.device_id.as_str(), s.engine), (40, "kept", EngineChoice::Automatic));
        assert_eq!(Settings::parse(b"{ not json").volume, Settings::default().volume);
        assert_ne!(new_id(), new_id());
    }
}
