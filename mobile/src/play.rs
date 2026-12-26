//! What a player needs to know to play something, and telling the server how far it got.

use std::sync::Arc;

use lumen_core::jellyfin::playback::{self, PlanError, PlanRequest, Report, ReportKind, Reporter};
use lumen_core::jellyfin::{MediaSource, Stream as Media, TICKS_PER_MS};

use crate::{Catalog, Result, Track, Trouble};

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct VideoAbility {
    /// "h264", "hevc", "vp9", "av1" and so on.
    pub codec: String,
    pub ten_bit: bool,
    pub max_width: u32,
    pub max_height: u32,
}

/// What this device can decode.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct Abilities {
    pub containers: Vec<String>,
    pub video: Vec<VideoAbility>,
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
    pub dolby_vision: bool,
}

impl From<Abilities> for playback::Abilities {
    fn from(a: Abilities) -> Self {
        let video = |v: VideoAbility| playback::VideoAbility { codec: v.codec, ten_bit: v.ten_bit, max_width: v.max_width, max_height: v.max_height };
        Self { containers: a.containers, video: a.video.into_iter().map(video).collect(), audio: a.audio, subtitles: a.subtitles, dolby_vision: a.dolby_vision }
    }
}

/// Which subtitles to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Subtitles {
    /// What the server suggests for this user.
    #[default]
    Suggested,
    Off,
    Number { index: i32 },
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Wish {
    pub id: String,
    /// One of `Details.versions`.
    pub version: Option<String>,
    pub audio_only: bool,
    /// None: what the server suggests.
    pub audio: Option<i32>,
    pub subtitles: Subtitles,
    /// Have the server convert the video, because playing the file did not work.
    pub convert: bool,
    /// Bits per second; None for the original.
    pub max_bitrate: Option<i64>,
    /// None for a player that knows every format.
    pub abilities: Option<Abilities>,
}

/// A subtitle that the player has to load next to the video.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SubtitleFile {
    pub url: String,
    /// "text/vtt" and the like.
    pub mime: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Stream {
    pub url: String,
    /// Converted by the server, and sent as HLS.
    pub converted: bool,
    pub version: String,
    pub session: Option<String>,
    pub audio_tracks: Vec<Track>,
    pub subtitle_tracks: Vec<Track>,
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
    /// Which sound track inside the file, counted from 0. None when the stream has only the chosen one.
    pub audio_position: Option<u32>,
    /// Which subtitle inside the file, counted from 0.
    pub subtitle_position: Option<u32>,
    /// The same two as FFmpeg numbers them: all streams in the file together.
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub subtitle_file: Option<SubtitleFile>,
    pub has_video: bool,
    /// "1080p H264", "Dolby Digital 5.1": for the curious.
    pub summary: String,
}

/// An intro, the credits and so on.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Segment {
    /// "Intro", "Outro", "Recap", "Preview", "Commercial"
    pub kind: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

fn is_text(stream: &Media) -> bool {
    stream.is_text_subtitle_stream || matches!(stream.codec.as_deref(), Some("srt" | "subrip" | "ass" | "ssa" | "vtt" | "webvtt" | "mov_text"))
}

/// Where a stream stands among those of its kind inside the file.
fn position(source: &MediaSource, kind: &str, index: i32) -> Option<u32> {
    source.streams(kind).filter(|s| !s.is_external).position(|s| s.index == index).map(|p| p as u32)
}

/// The number of a stream inside the file. The server also counts the files next to it.
fn inside_file(source: &MediaSource, index: i32) -> i32 {
    index - source.media_streams.iter().filter(|s| s.is_external && s.index < index).count() as i32
}

fn summary(source: &MediaSource, audio: Option<i32>) -> String {
    let video = source.video().map(|v| format!("{} {}", v.resolution().unwrap_or_default(), v.codec.as_deref().unwrap_or_default().to_uppercase()).trim().to_owned());
    let range = source.video().and_then(Media::dynamic_range).map(str::to_owned);
    let sound = source.streams("Audio").find(|s| Some(s.index) == audio).map(Media::format);
    [video, range, sound].into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("   ")
}

#[uniffi::export]
impl Catalog {
    /// Asks the server how to play something.
    pub fn stream(&self, wish: Wish) -> Result<Stream> {
        let trouble = |error: PlanError| match error {
            PlanError::Api(e) => e.into(),
            PlanError::NoStream { .. } => Trouble::Other { reason: error.to_string() },
        };
        let mut request = PlanRequest {
            item_id: wish.id.clone(),
            audio_only: wish.audio_only,
            source_id: wish.version,
            max_bitrate: wish.max_bitrate,
            convert: wish.convert,
            audio: wish.audio,
            burn_subtitle: None,
            abilities: wish.abilities.map(Into::into),
        };
        let mut plan = self.client.plan(&request).map_err(trouble)?;
        let audio = wish.audio.or(plan.source.default_audio_stream_index).or_else(|| plan.source.streams("Audio").next().map(|s| s.index));
        let subtitle = match wish.subtitles {
            Subtitles::Suggested => plan.source.default_subtitle_stream_index.filter(|i| *i >= 0),
            Subtitles::Off => None,
            Subtitles::Number { index } => Some(index),
        };
        let chosen = subtitle.and_then(|i| plan.source.streams("Subtitle").find(|s| s.index == i).cloned());
        // Pictures of text cannot be sent next to a conversion, so the server draws them into it.
        if plan.converted && chosen.as_ref().is_some_and(|s| !is_text(s)) {
            request = PlanRequest { convert: true, audio, burn_subtitle: subtitle, source_id: Some(plan.source_id.clone()), ..request };
            let old = std::mem::replace(&mut plan, self.client.plan(&request).map_err(trouble)?);
            if let Some(session) = old.session_id.filter(|s| Some(s) != plan.session_id.as_ref()) {
                let _ = self.client.stop_conversion(&session);
            }
        }
        let inside = chosen.as_ref().filter(|s| !plan.converted && !s.is_external);
        let subtitle_file = chosen.as_ref().filter(|s| inside.is_none() && is_text(s)).map(|s| {
            let url = self.client.subtitle_url(&wish.id, &plan.source_id, s);
            let mime = match () {
                _ if url.contains("/Stream.ass?") => "text/x-ssa",
                _ if url.contains("/Stream.vtt?") => "text/vtt",
                _ => "application/x-subrip",
            };
            SubtitleFile { url, mime: mime.into() }
        });
        let tracks = |kind| plan.source.tracks(kind).into_iter().map(|t| Track { index: t.index, name: t.name, detail: t.detail }).collect();
        Ok(Stream {
            audio_position: audio.filter(|_| !plan.converted).and_then(|i| position(&plan.source, "Audio", i)),
            subtitle_position: inside.and_then(|s| position(&plan.source, "Subtitle", s.index)),
            audio_stream: audio.filter(|a| !plan.converted && position(&plan.source, "Audio", *a).is_some()).map(|a| inside_file(&plan.source, a)),
            subtitle_stream: inside.map(|s| inside_file(&plan.source, s.index)),
            subtitle_file,
            audio_tracks: tracks("Audio"),
            subtitle_tracks: tracks("Subtitle"),
            has_video: plan.source.video().is_some() && !wish.audio_only,
            summary: summary(&plan.source, audio),
            subtitle: chosen.map(|s| s.index),
            audio,
            url: plan.url,
            converted: plan.converted,
            version: plan.source_id,
            session: plan.session_id,
        })
    }

    /// Intros and credits, for the button that skips them. Empty when the server does not know.
    pub fn segments(&self, id: String) -> Vec<Segment> {
        let list = self.client.segments(&id).into_iter().filter(|s| s.kind != "Unknown");
        list.map(|s| Segment { kind: s.kind, start_ms: s.start_ticks / TICKS_PER_MS, end_ms: s.end_ticks / TICKS_PER_MS }).collect()
    }

    /// Ends a conversion that nobody watches any more.
    pub fn stop_conversion(&self, session: String) -> Result<()> {
        Ok(self.client.stop_conversion(&session)?)
    }
}

/// Is told when the server has taken note of the end of a playback: time to refresh "continue watching".
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    fn saved(&self);
}

/// Tells the server how far playback is, in the background and in order.
#[derive(uniffi::Object)]
pub struct Progress {
    reporter: Reporter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Moment {
    Start,
    Progress,
    Stop,
}

#[uniffi::export]
impl Progress {
    #[uniffi::constructor]
    pub fn new(library: Arc<Catalog>, listener: Arc<dyn Listener>) -> Arc<Self> {
        Arc::new(Self { reporter: Reporter::new(library.client.clone(), move || listener.saved()) })
    }

    pub fn tell(&self, moment: Moment, id: String, stream: Stream, position_ms: i64, paused: bool) {
        let kind = match moment {
            Moment::Start => ReportKind::Start,
            Moment::Progress => ReportKind::Progress,
            Moment::Stop => ReportKind::Stop,
        };
        self.reporter.send(Report {
            kind,
            item_id: id,
            source_id: stream.version,
            session_id: stream.session,
            position_ms: position_ms.max(0),
            paused,
            converted: stream.converted,
            audio: stream.audio,
            subtitle: stream.subtitle,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_only_what_is_inside_the_file() {
        let stream = |index, kind: &str, is_external| Media { index, kind: kind.into(), is_external, ..Default::default() };
        let source = MediaSource {
            media_streams: vec![stream(0, "Subtitle", true), stream(1, "Video", false), stream(2, "Audio", false), stream(3, "Audio", false), stream(4, "Subtitle", false)],
            ..Default::default()
        };
        assert_eq!(position(&source, "Audio", 3), Some(1));
        assert_eq!(position(&source, "Subtitle", 4), Some(0));
        assert_eq!(position(&source, "Subtitle", 0), None);
        assert_eq!((inside_file(&source, 3), inside_file(&source, 4)), (2, 3));
    }
}
