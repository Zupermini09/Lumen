//! Playback engines. VLC (libvlc) is the main one, mpv (libmpv) the backup. Both are loaded at run time, so Lumen
//! starts (and can explain what is wrong) even when neither is installed.

pub mod engines;
pub mod frames;
pub mod mpv;
pub mod problem;
pub mod render;
pub mod vlc;

use std::sync::Arc;

pub use engines::{EngineChoice, EngineKind, Engines};
pub use frames::FrameSink;
pub use problem::EngineProblem;

/// How the colours in a video are encoded; decides how the renderer maps them to the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transfer {
    #[default]
    Sdr,
    /// HDR10, HDR10+ and the Dolby Vision profiles with an HDR10 base layer.
    Pq,
    Hlg,
}

/// What is known about the picture before opening it (from the server's stream list).
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoHint {
    pub width: u32,
    pub height: u32,
    pub ten_bit: bool,
    pub transfer: Transfer,
    pub bt2020: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OpenRequest {
    pub url: String,
    pub start_ms: i64,
    /// None for music.
    pub video: Option<VideoHint>,
    pub hardware_decoding: bool,
    pub volume: u32,
    pub muted: bool,
    pub rate: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Opening,
    Playing,
    Paused,
    Ended,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub name: String,
}

/// One playing file. Dropping it stops playback and frees the engine's resources without blocking the caller.
pub trait Playback: Send {
    fn phase(&self) -> Phase;
    fn time_ms(&self) -> i64;
    fn length_ms(&self) -> i64;
    fn buffering(&self) -> bool;
    /// The computer cannot keep up, and the picture suffers.
    fn too_slow(&self) -> bool {
        false
    }
    fn set_paused(&self, paused: bool);
    fn seek(&self, ms: i64);
    fn set_volume(&self, percent: u32, muted: bool);
    fn set_rate(&self, rate: f32);
    /// Tracks in file order; tracks added with `add_subtitle` come last.
    fn tracks(&self, kind: TrackKind) -> Vec<Track>;
    /// None turns the kind off.
    fn set_track(&self, kind: TrackKind, id: Option<i64>);
    fn add_subtitle(&self, url: &str);
    fn set_subtitle_delay(&self, ms: i64);
    fn set_audio_delay(&self, ms: i64);
}

/// A loaded engine that can open files.
pub trait Engine: Send + Sync {
    fn kind(&self) -> EngineKind;
    fn version(&self) -> String;
    fn open(&self, request: &OpenRequest, sink: Arc<FrameSink>) -> Result<Box<dyn Playback>, String>;
}

/// Stream addresses carry the access token; keep it out of logs and error messages.
pub fn redact(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some((at, len)) = ["apikey=", "api_key=", "token="]
            .iter()
            .filter_map(|k| lower.find(k).map(|i| (i, k.len())))
            .min()
        else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at + len]);
        out.push_str("***");
        rest = &rest[at + len..];
        // Token="abc", as in our sign-in header.
        rest = rest.strip_prefix('"').unwrap_or(rest);
        let end = rest
            .find(|c: char| c == '&' || c == '"' || c == '\'' || c == ')' || c == '`' || c.is_whitespace())
            .unwrap_or(rest.len());
        rest = &rest[end..];
    }
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn redacts_every_token() {
        assert_eq!(
            redact("open 'https://a/b?ApiKey=abc&x=1' and api_key=zzz end"),
            "open 'https://a/b?ApiKey=***&x=1' and api_key=*** end"
        );
        assert_eq!(redact("nothing here"), "nothing here");
        assert_eq!(redact("Token=\"abc\""), "Token=***\"");
    }
}
