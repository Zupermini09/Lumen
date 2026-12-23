//! The parts of Jellyfin's answers that Lumen uses. Everything is optional: servers differ in what they send.

use std::collections::HashMap;

use serde::Deserialize;

pub const TICKS_PER_MS: i64 = 10_000;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PublicInfo {
    pub id: Option<String>,
    pub server_name: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct User {
    pub id: String,
    pub name: String,
    pub primary_image_tag: Option<String>,
    pub has_password: Option<bool>,
    pub policy: Policy,
}

/// What the account is allowed to do.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Policy {
    /// Recording, that is.
    pub enable_live_tv_management: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AuthResult {
    pub user: User,
    pub access_token: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct QuickConnect {
    pub code: String,
    pub secret: String,
    pub authenticated: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ItemList {
    pub items: Vec<Item>,
    pub total_record_count: usize,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserData {
    pub played: bool,
    pub is_favorite: bool,
    pub playback_position_ticks: i64,
    pub played_percentage: Option<f64>,
    pub unplayed_item_count: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    pub primary_image_tag: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Named {
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Chapter {
    pub name: Option<String>,
    pub start_position_ticks: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub media_type: Option<String>,
    pub collection_type: Option<String>,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub studios: Vec<Named>,
    pub people: Vec<Person>,
    pub production_year: Option<i32>,
    pub end_date: Option<String>,
    pub status: Option<String>,
    pub premiere_date: Option<String>,
    pub production_locations: Vec<String>,
    pub official_rating: Option<String>,
    pub community_rating: Option<f64>,
    pub critic_rating: Option<f64>,
    pub run_time_ticks: Option<i64>,
    pub index_number: Option<i32>,
    pub index_number_end: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub series_id: Option<String>,
    pub series_name: Option<String>,
    pub season_id: Option<String>,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub album_primary_image_tag: Option<String>,
    pub album_artist: Option<String>,
    pub image_tags: HashMap<String, String>,
    pub backdrop_image_tags: Vec<String>,
    pub parent_backdrop_item_id: Option<String>,
    pub parent_backdrop_image_tags: Vec<String>,
    pub parent_logo_item_id: Option<String>,
    pub parent_logo_image_tag: Option<String>,
    pub parent_thumb_item_id: Option<String>,
    pub parent_thumb_image_tag: Option<String>,
    pub series_primary_image_tag: Option<String>,
    pub user_data: UserData,
    pub media_sources: Vec<MediaSource>,
    pub chapters: Vec<Chapter>,
    pub is_folder: bool,
    /// Live TV: channels have a number, programs a channel and a time.
    pub number: Option<String>,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub channel_number: Option<String>,
    pub current_program: Option<Box<Item>>,
    pub start_date: Option<String>,
    pub episode_title: Option<String>,
    pub is_movie: Option<bool>,
    pub is_series: Option<bool>,
    pub is_sports: Option<bool>,
    pub is_news: Option<bool>,
    pub is_kids: Option<bool>,
    pub is_live: Option<bool>,
    pub is_premiere: Option<bool>,
    pub is_repeat: Option<bool>,
    /// Set when it is going to be recorded.
    pub timer_id: Option<String>,
    pub series_timer_id: Option<String>,
    pub program_id: Option<String>,
    /// Something worth saying under the card, set by the page that shows it.
    #[serde(skip)]
    pub note: Option<String>,
    /// By media source and width.
    pub trickplay: HashMap<String, HashMap<String, Trickplay>>,
}

/// Small pictures at regular intervals, many to a sheet.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Trickplay {
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub thumbnail_count: usize,
    /// Milliseconds.
    pub interval: i64,
}

impl Item {
    pub fn is(&self, kind: &str) -> bool {
        self.kind == kind
    }

    pub fn is_audio(&self) -> bool {
        self.media_type.as_deref() == Some("Audio")
    }

    /// Can be handed to the player as it is.
    pub fn playable(&self) -> bool {
        !self.is_folder && matches!(self.media_type.as_deref(), Some("Video" | "Audio"))
    }

    pub fn runtime_ms(&self) -> i64 {
        self.run_time_ticks.unwrap_or(0) / TICKS_PER_MS
    }

    pub fn resume_ms(&self) -> i64 {
        self.user_data.playback_position_ticks / TICKS_PER_MS
    }

    /// How much has been watched, 0 to 1, when started but not finished.
    pub fn progress(&self) -> Option<f32> {
        if self.user_data.playback_position_ticks <= 0 {
            return None;
        }
        let percent = self.user_data.played_percentage.unwrap_or_else(|| {
            100.0 * self.user_data.playback_position_ticks as f64 / self.run_time_ticks.unwrap_or(i64::MAX).max(1) as f64
        });
        Some((percent / 100.0).clamp(0.01, 1.0) as f32)
    }

    /// "S2 E5", or "S2 E5-6" for a double episode.
    pub fn episode_code(&self) -> Option<String> {
        if !self.is("Episode") {
            return None;
        }
        let episode = self.index_number?;
        let last = self.index_number_end.filter(|e| *e > episode).map(|e| format!("-{e}")).unwrap_or_default();
        Some(match self.parent_index_number {
            Some(0) => format!("Special {episode}{last}"),
            Some(season) => format!("S{season} E{episode}{last}"),
            None => format!("Episode {episode}{last}"),
        })
    }

    /// The show's name for an episode, the item's own name otherwise.
    pub fn headline(&self) -> &str {
        match (&self.series_name, self.kind.as_str()) {
            (Some(series), "Episode" | "Season") => series,
            _ => &self.name,
        }
    }

    /// The second line under a card.
    pub fn subtitle(&self) -> String {
        match self.kind.as_str() {
            "Episode" => match self.episode_code() {
                Some(code) => format!("{code}, {}", self.name),
                None => self.name.clone(),
            },
            "Audio" | "MusicAlbum" => self.album_artist.clone().unwrap_or_default(),
            "Series" => self.years(),
            "BoxSet" | "Playlist" => String::new(),
            _ => self.production_year.map(|y| y.to_string()).unwrap_or_default(),
        }
    }

    /// "2019", or "2019 - 2023" / "2019 - Now" for shows.
    pub fn years(&self) -> String {
        let Some(start) = self.production_year else { return String::new() };
        if !self.is("Series") {
            return start.to_string();
        }
        let end = self.end_date.as_deref().and_then(|d| d.get(..4)).and_then(|y| y.parse::<i32>().ok());
        match (self.status.as_deref(), end) {
            (Some("Continuing"), _) => format!("{start} – Now"),
            (_, Some(end)) if end != start => format!("{start} – {end}"),
            _ => start.to_string(),
        }
    }

    pub fn poster(&self) -> Option<ImageRef> {
        if self.is("Episode")
            && let (Some(id), Some(tag)) = (&self.series_id, &self.series_primary_image_tag)
        {
            return Some(ImageRef::new(id, "Primary", tag));
        }
        self.own("Primary").or_else(|| Some(ImageRef::new(self.album_id.as_ref()?, "Primary", self.album_primary_image_tag.as_ref()?)))
    }

    /// A wide picture: the still for an episode, artwork for the rest.
    pub fn wide(&self) -> Option<ImageRef> {
        if (self.is("Episode") || self.is_program())
            && let Some(still) = self.own("Primary")
        {
            return Some(still);
        }
        self.own("Thumb").or_else(|| self.backdrop()).or_else(|| Some(ImageRef::new(self.parent_thumb_item_id.as_ref()?, "Thumb", self.parent_thumb_image_tag.as_ref()?)))
    }

    pub fn backdrop(&self) -> Option<ImageRef> {
        if let Some(tag) = self.backdrop_image_tags.first() {
            return Some(ImageRef::new(&self.id, "Backdrop", tag));
        }
        Some(ImageRef::new(self.parent_backdrop_item_id.as_ref()?, "Backdrop", self.parent_backdrop_image_tags.first()?))
    }

    pub fn logo(&self) -> Option<ImageRef> {
        self.own("Logo").or_else(|| Some(ImageRef::new(self.parent_logo_item_id.as_ref()?, "Logo", self.parent_logo_image_tag.as_ref()?)))
    }

    fn own(&self, kind: &'static str) -> Option<ImageRef> {
        self.image_tags.get(kind).map(|tag| ImageRef::new(&self.id, kind, tag))
    }
}

/// Names one picture on the server. The tag changes when the picture does, so pictures can be cached for good.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRef {
    pub item: String,
    pub kind: &'static str,
    pub tag: String,
}

impl ImageRef {
    pub fn new(item: &str, kind: &'static str, tag: &str) -> Self {
        Self { item: item.into(), kind, tag: tag.into() }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaSource {
    pub id: Option<String>,
    pub name: Option<String>,
    pub container: Option<String>,
    pub size: Option<i64>,
    pub bitrate: Option<i64>,
    pub supports_direct_play: Option<bool>,
    pub supports_direct_stream: Option<bool>,
    pub supports_transcoding: Option<bool>,
    pub transcoding_url: Option<String>,
    pub media_streams: Vec<Stream>,
    pub default_audio_stream_index: Option<i32>,
    pub default_subtitle_stream_index: Option<i32>,
    pub live_stream_id: Option<String>,
}

/// A sound or subtitle track to pick from.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub index: i32,
    pub name: String,
    pub detail: String,
    pub language: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Stream {
    pub index: i32,
    #[serde(rename = "Type")]
    pub kind: String,
    pub codec: Option<String>,
    pub profile: Option<String>,
    pub audio_spatial_format: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub display_title: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bit_depth: Option<u32>,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    pub aspect_ratio: Option<String>,
    pub color_transfer: Option<String>,
    pub color_space: Option<String>,
    pub video_range_type: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_external: bool,
    pub is_text_subtitle_stream: bool,
}

impl Stream {
    pub fn label(&self) -> String {
        self.display_title.clone().or(self.title.clone()).or(self.language.clone()).unwrap_or_else(|| "Unknown".into())
    }

    /// "Norwegian" or "Commentary, English" rather than "Dolby Digital - English - 5.1 - Default".
    fn plain_name(&self) -> String {
        const NOISE: &[&str] = &[
            "dolby digital", "dolby digital+", "dolby digital plus", "dolby truehd", "truehd", "dts", "dts-hd ma", "dts-hd hra", "aac", "ac3", "eac3", "flac",
            "opus", "mp3", "pcm", "vorbis", "subrip", "srt", "ass", "ssa", "pgssub", "dvdsub", "vobsub", "webvtt", "vtt", "mov_text", "dvbsub", "default", "2.0",
            "external", "mono", "stereo", "2.1", "4.0", "5.0", "5.1", "6.1", "7.1", "dolby atmos", "dolby digital plus + dolby atmos", "dolby truehd + dolby atmos",
        ];
        let full = self.label();
        let same = |part: &str, field: &Option<String>| field.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(part));
        // Some programs write a whole data sheet into the title.
        let sheet = |part: &str| ["kbps", "kHz", "kb/s"].iter().any(|unit| part.contains(unit));
        let noise = |part: &str| {
            let part = part.to_lowercase();
            // "DTS-HD MA 2.0" is as much noise as its two halves.
            let front = part.rsplit_once(' ').filter(|(_, end)| NOISE.contains(end)).map(|(front, _)| front);
            NOISE.contains(&part.as_str()) || front.is_some_and(|f| NOISE.contains(&f))
        };
        let parts = full.split(" - ").map(str::trim).filter(|p| !sheet(p) && !noise(p) && !same(p, &self.codec) && !same(p, &self.profile));
        let name = parts.collect::<Vec<_>>().join(", ");
        if name.is_empty() { full } else { name }
    }

    /// The format by the name on the box: "DTS-HD MA 5.1", "Dolby Digital", "SRT".
    pub fn format(&self) -> String {
        let codec = self.codec.as_deref().unwrap_or_default().to_lowercase();
        let profile = self.profile.as_deref().unwrap_or_default();
        let name = match codec.as_str() {
            "dts" | "dca" if profile.starts_with("DTS") => profile.split(" + ").next().unwrap_or("DTS"),
            "dts" | "dca" => "DTS",
            "truehd" => "Dolby TrueHD",
            "eac3" => "Dolby Digital+",
            "ac3" => "Dolby Digital",
            "subrip" | "srt" => "SRT",
            "ass" | "ssa" => "ASS",
            "pgssub" | "pgs" => "PGS",
            "dvdsub" | "vobsub" => "VobSub",
            "dvbsub" => "DVB",
            "mov_text" => "Text",
            "webvtt" | "vtt" => "WebVTT",
            other if other.starts_with("pcm") => "PCM",
            other => &other.to_uppercase(),
        };
        let mut text = name.to_owned();
        if self.kind == "Audio" {
            let speakers = match self.channels {
                Some(1) => Some("mono"),
                Some(2) => Some("stereo"),
                Some(6) => Some("5.1"),
                Some(7) => Some("6.1"),
                Some(8) => Some("7.1"),
                _ => None,
            };
            if let Some(speakers) = speakers {
                text = format!("{text} {speakers}");
            }
            if self.audio_spatial_format.as_deref() == Some("DolbyAtmos") || profile.contains("Atmos") {
                text += " Atmos";
            }
        }
        text.trim().to_owned()
    }

    /// The format and what else sets this track apart.
    fn detail(&self) -> String {
        let mut parts = vec![self.format()];
        if self.is_default {
            parts.push("Default".into());
        }
        if self.is_external {
            parts.push("Separate file".into());
        }
        parts.retain(|p| !p.is_empty());
        parts.join("   ")
    }

    /// "4K", "1080p" ... by width, so that wide films without black bars still count as what they are.
    pub fn resolution(&self) -> Option<&'static str> {
        let (w, h) = (self.width?, self.height?);
        Some(match () {
            _ if w >= 3800 || h >= 2100 => "4K",
            _ if w >= 2500 || h >= 1400 => "1440p",
            _ if w >= 1800 || h >= 1000 => "1080p",
            _ if w >= 1200 || h >= 700 => "720p",
            _ => "SD",
        })
    }

    pub fn dynamic_range(&self) -> Option<&'static str> {
        let range = self.video_range_type.as_deref()?;
        Some(match range {
            r if r.starts_with("DOVI") => "Dolby Vision",
            "HDR10Plus" => "HDR10+",
            "HDR10" => "HDR10",
            "HLG" => "HLG",
            _ => return None,
        })
    }
}

impl MediaSource {
    pub fn streams(&self, kind: &str) -> impl Iterator<Item = &Stream> {
        self.media_streams.iter().filter(move |s| s.kind == kind)
    }

    /// Every track of a kind as people know it. Two that would look the same get numbers.
    pub fn tracks(&self, kind: &str) -> Vec<Track> {
        let tracks: Vec<Track> = self.streams(kind).map(|s| Track { index: s.index, name: s.plain_name(), detail: s.detail(), language: s.language.clone() }).collect();
        let same = |a: &Track, b: &Track| a.name == b.name && a.detail == b.detail;
        let number = |i: usize| tracks[..=i].iter().filter(|t| same(t, &tracks[i])).count();
        let several = |i: usize| tracks.iter().filter(|t| same(t, &tracks[i])).count() > 1;
        let name = |i: usize, t: &Track| if several(i) { format!("{} {}", t.name, number(i)) } else { t.name.clone() };
        tracks.iter().enumerate().map(|(i, t)| Track { name: name(i, t), ..t.clone() }).collect()
    }

    /// "4K   Dolby Vision   62 GB"
    pub fn summary(&self) -> String {
        let video = self.video();
        let mut parts: Vec<String> = [video.and_then(Stream::resolution), video.and_then(Stream::dynamic_range)].into_iter().flatten().map(str::to_owned).collect();
        if let Some(size) = self.size.filter(|s| *s > 0) {
            let size = size as f64 / 1e9;
            parts.push(if size < 10.0 { format!("{size:.1} GB") } else { format!("{size:.0} GB") });
        }
        parts.join("   ")
    }

    pub fn video(&self) -> Option<&Stream> {
        self.streams("Video").next()
    }

    /// The server calls every stream of a channel number -1. Here each has its own.
    pub fn number_streams(&mut self) {
        if self.media_streams.iter().any(|s| s.index < 0) {
            for (i, stream) in self.media_streams.iter_mut().enumerate() {
                stream.index = i as i32;
            }
            self.default_audio_stream_index = None;
            self.default_subtitle_stream_index = None;
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlaybackInfo {
    pub media_sources: Vec<MediaSource>,
    pub play_session_id: Option<String>,
    pub error_code: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Segments {
    pub items: Vec<Segment>,
}

/// An intro, the credits and so on; times in ticks.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Segment {
    #[serde(rename = "Type")]
    pub kind: String,
    pub start_ticks: i64,
    pub end_ticks: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_have_plain_names() {
        let stream = |index, title: &str, codec: &str| Stream {
            index,
            kind: "Audio".into(),
            display_title: Some(title.into()),
            codec: Some(codec.into()),
            channels: Some(6),
            ..Default::default()
        };
        let source = MediaSource {
            media_streams: vec![
                Stream { is_default: true, ..stream(1, "Dolby Digital - Danish - 5.1 - Default", "ac3") },
                stream(2, "Commentary - English - DTS-HD MA 2.0", "aac"),
                Stream { profile: Some("DTS-HD MA".into()), ..stream(3, "English - DTS-HD MA - 5.1", "dts") },
                stream(4, "English - AAC - 5.1", "aac"),
                stream(5, "SUBRIP", "aac"),
                stream(6, "DTS-HD MA 5.1  48 kHz  3707 kbps  24-bit - Swedish - Default", "aac"),
            ],
            ..Default::default()
        };
        let texts: Vec<String> = source.tracks("Audio").into_iter().map(|t| format!("{}: {}", t.name, t.detail)).collect();
        assert_eq!(
            texts,
            ["Danish: Dolby Digital 5.1   Default", "Commentary, English: AAC 5.1", "English: DTS-HD MA 5.1", "English: AAC 5.1", "SUBRIP: AAC 5.1", "Swedish: AAC 5.1"]
        );
        let subtitle = |index, title: &str| Stream { index, kind: "Subtitle".into(), display_title: Some(title.into()), codec: Some("subrip".into()), ..Default::default() };
        let twice = MediaSource { media_streams: vec![subtitle(1, "Spanish - SUBRIP"), subtitle(2, "Danish - SUBRIP"), subtitle(3, "Spanish - SUBRIP")], ..Default::default() };
        let names: Vec<String> = twice.tracks("Subtitle").into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["Spanish 1", "Danish", "Spanish 2"]);
    }

    #[test]
    fn episode_texts() {
        let item: Item = serde_json::from_str(
            r#"{"Id":"e","Name":"Pilot","Type":"Episode","SeriesName":"Show","IndexNumber":1,"IndexNumberEnd":2,"ParentIndexNumber":3,
                "RunTimeTicks":600000000,"UserData":{"PlaybackPositionTicks":300000000}}"#,
        )
        .unwrap();
        assert_eq!(item.subtitle(), "S3 E1-2, Pilot");
        assert_eq!(item.headline(), "Show");
        assert_eq!(item.progress(), Some(0.5));
        assert_eq!(item.resume_ms(), 30_000);
    }

    #[test]
    fn show_years() {
        let mut item = Item { kind: "Series".into(), production_year: Some(2019), ..Default::default() };
        assert_eq!(item.years(), "2019");
        item.end_date = Some("2023-05-01T00:00:00Z".into());
        assert_eq!(item.years(), "2019 – 2023");
        item.status = Some("Continuing".into());
        assert_eq!(item.years(), "2019 – Now");
    }

    #[test]
    fn wide_films_keep_their_resolution_class() {
        let stream = |w, h| Stream { width: Some(w), height: Some(h), ..Default::default() };
        assert_eq!(stream(3840, 1606).resolution(), Some("4K"));
        assert_eq!(stream(1920, 800).resolution(), Some("1080p"));
        assert_eq!(stream(720, 576).resolution(), Some("SD"));
    }
}
