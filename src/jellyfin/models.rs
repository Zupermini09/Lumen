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
    pub taglines: Vec<String>,
    pub genres: Vec<String>,
    pub studios: Vec<Named>,
    pub people: Vec<Person>,
    pub production_year: Option<i32>,
    pub end_date: Option<String>,
    pub status: Option<String>,
    pub premiere_date: Option<String>,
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
                Some(code) => format!("{code} · {}", self.name),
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
        if self.is("Episode")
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
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Stream {
    pub index: i32,
    #[serde(rename = "Type")]
    pub kind: String,
    pub codec: Option<String>,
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

    /// "Norwegian" or "English, 5.1" rather than "Dolby Digital - English - 5.1 - Default".
    fn short_label(&self) -> String {
        const NOISE: &[&str] = &[
            "dolby digital", "dolby digital+", "dolby truehd", "truehd", "dts", "dts-hd ma", "dts-hd hra", "aac", "ac3", "eac3", "flac", "opus", "mp3", "pcm",
            "vorbis", "subrip", "srt", "ass", "ssa", "pgssub", "dvdsub", "vobsub", "webvtt", "vtt", "mov_text", "dvbsub", "default", "external",
        ];
        const SOUND: &[&str] = &["mono", "stereo", "2.1", "4.0", "5.0", "5.1", "6.1", "7.1", "dolby atmos"];
        let full = self.label();
        let codec = self.codec.as_deref().unwrap_or_default();
        let parts = full.split(" - ").map(str::trim).filter(|p| !NOISE.contains(&p.to_lowercase().as_str()) && !p.eq_ignore_ascii_case(codec));
        let (sound, name): (Vec<&str>, Vec<&str>) = parts.partition(|p| SOUND.contains(&p.to_lowercase().as_str()));
        if name.is_empty() { full } else { [name, sound].concat().join(", ") }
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

    /// Every track of a kind by the name people know it by. Two that would sound the same get their full names, or
    /// numbers when those are the same too.
    pub fn track_names(&self, kind: &str) -> Vec<(i32, String)> {
        let short: Vec<String> = self.streams(kind).map(Stream::short_label).collect();
        let full: Vec<String> = self.streams(kind).map(Stream::label).collect();
        let once = |names: &[String], name: &String| names.iter().filter(|n| *n == name).count() == 1;
        let name = |i: usize| {
            if once(&short, &short[i]) {
                short[i].clone()
            } else if once(&full, &full[i]) {
                full[i].clone()
            } else {
                format!("{} {}", short[i], short[..=i].iter().filter(|n| **n == short[i]).count())
            }
        };
        self.streams(kind).enumerate().map(|(i, s)| (s.index, name(i))).collect()
    }

    pub fn video(&self) -> Option<&Stream> {
        self.streams("Video").next()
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
        let stream = |index, title: &str| Stream { index, kind: "Audio".into(), display_title: Some(title.into()), ..Default::default() };
        let source = MediaSource {
            media_streams: vec![
                stream(1, "Dolby Digital - Danish - 5.1 - Default"),
                stream(2, "Commentary - English - AAC - Stereo"),
                stream(3, "English - DTS - 5.1"),
                stream(4, "English - AAC - 5.1"),
                stream(5, "SUBRIP"),
            ],
            ..Default::default()
        };
        let names: Vec<String> = source.track_names("Audio").into_iter().map(|(_, n)| n).collect();
        assert_eq!(names, ["Danish, 5.1", "Commentary, English, Stereo", "English - DTS - 5.1", "English - AAC - 5.1", "SUBRIP"]);
        let twice = MediaSource { media_streams: vec![stream(1, "Spanish - SUBRIP"), stream(2, "Danish - SUBRIP"), stream(3, "Spanish - SUBRIP")], ..Default::default() };
        let names: Vec<String> = twice.track_names("Audio").into_iter().map(|(_, n)| n).collect();
        assert_eq!(names, ["Spanish 1", "Danish", "Spanish 2"]);
    }

    #[test]
    fn episode_texts() {
        let item: Item = serde_json::from_str(
            r#"{"Id":"e","Name":"Pilot","Type":"Episode","SeriesName":"Show","IndexNumber":1,"IndexNumberEnd":2,"ParentIndexNumber":3,
                "RunTimeTicks":600000000,"UserData":{"PlaybackPositionTicks":300000000}}"#,
        )
        .unwrap();
        assert_eq!(item.subtitle(), "S3 E1-2 · Pilot");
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
