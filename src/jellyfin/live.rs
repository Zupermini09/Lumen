//! Live TV: channels, what is on, and recordings.

use chrono::{DateTime, Local, Utc};
use serde_json::{Value, json};

use super::{Client, Item, ItemList, Result, encode};

const PROGRAM_FIELDS: &str = "fields=Overview,Genres,ChannelInfo&imageTypeLimit=1&enableTotalRecordCount=false";

/// What a program is about, for finding something to watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    Movies,
    Series,
    Sports,
    News,
    Kids,
    Documentaries,
}

impl Topic {
    pub const ALL: [Topic; 6] = [Topic::Movies, Topic::Series, Topic::Sports, Topic::News, Topic::Kids, Topic::Documentaries];

    pub fn name(self) -> &'static str {
        match self {
            Topic::Movies => "Movies",
            Topic::Series => "Series",
            Topic::Sports => "Sports",
            Topic::News => "News",
            Topic::Kids => "Kids",
            Topic::Documentaries => "Documentaries",
        }
    }

    /// Guides rarely fill in the flags, but nearly all have genres, in whatever language they come in.
    fn words(self) -> &'static [&'static str] {
        match self {
            Topic::Movies => &["movie", "film", "película", "pelicula", "family", "familie"],
            Topic::Series => STORIES,
            Topic::Sports => &["sport", "football", "fotball", "fotboll", "soccer", "racing", "tennis", "hockey", "golf", "håndball", "handball", "basketball", "athletics", "ishockey", "winter sports", "vintersport", "olympic", "skiskyting", "langrenn", "motor"],
            Topic::News => &["news", "nyhet", "nyhed", "nachricht", "noticias", "weather", "vær"],
            Topic::Kids => &["kids", "children", "barn", "børn", "kinder", "infantil", "cartoon"],
            Topic::Documentaries => &["document", "dokument", "nature", "natur", "science", "history", "historie"],
        }
    }
}

/// What films and series are made of.
const STORIES: &[&str] = &[
    "drama", "comedy", "komedi", "crime", "krim", "action", "adventure", "eventyr", "thriller", "horror", "skrekk", "sci-fi", "science fiction", "fantasy", "romanti", "romance", "mystery", "western", "sitcom", "soap", "såpe",
];

/// Seconds since 1970.
pub fn moment(text: Option<&str>) -> Option<i64> {
    DateTime::parse_from_rfc3339(text?).ok().map(|t| t.timestamp())
}

/// "21:05" where the viewer is.
pub fn time_of_day(seconds: i64) -> String {
    local(seconds).format("%H:%M").to_string()
}

pub fn local(seconds: i64) -> DateTime<Local> {
    DateTime::<Utc>::from_timestamp(seconds, 0).unwrap_or_default().with_timezone(&Local)
}

/// "Today", "Tomorrow" or "Friday 25 Dec".
pub fn day_name(seconds: i64, now: i64) -> String {
    let (day, today) = (local(seconds).date_naive(), local(now).date_naive());
    match (day - today).num_days() {
        -1 => "Yesterday".into(),
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        _ => day.format("%A %-d %b").to_string(),
    }
}

/// "21:00 – 22:30", with the day in front when that is not today.
pub fn time_span(item: &Item, now: i64) -> String {
    let Some((start, end)) = item.airs() else { return String::new() };
    let times = format!("{} – {}", time_of_day(start), time_of_day(end));
    if start <= now || local(start).date_naive() == local(now).date_naive() { times } else { format!("{} {times}", day_name(start, now)) }
}

impl Item {
    pub fn is_channel(&self) -> bool {
        matches!(self.kind.as_str(), "TvChannel" | "LiveTvChannel")
    }

    pub fn is_program(&self) -> bool {
        matches!(self.kind.as_str(), "Program" | "LiveTvProgram" | "TvProgram")
    }

    /// When it begins and ends.
    pub fn airs(&self) -> Option<(i64, i64)> {
        let start = moment(self.start_date.as_deref())?;
        let end = moment(self.end_date.as_deref()).unwrap_or(start + self.runtime_ms() / 1000);
        (end > start).then_some((start, end))
    }

    pub fn on_air(&self, now: i64) -> bool {
        self.airs().is_some_and(|(start, end)| start <= now && now < end)
    }

    /// How much of it has gone by, 0 to 1, while it is on.
    pub fn aired(&self, now: i64) -> Option<f32> {
        let (start, end) = self.airs().filter(|(start, end)| *start <= now && now < *end)?;
        Some((now - start) as f32 / (end - start) as f32)
    }

    pub fn channel_number(&self) -> &str {
        self.channel_number.as_deref().or(self.number.as_deref()).unwrap_or("")
    }

    /// The name of the episode, or what else sets this broadcast apart.
    pub fn part(&self) -> String {
        let code = match (self.parent_index_number, self.index_number) {
            (Some(season), Some(episode)) => format!("S{season} E{episode}"),
            (None, Some(episode)) => format!("Episode {episode}"),
            _ => String::new(),
        };
        let title = self.episode_title.as_deref().unwrap_or("");
        if code.is_empty() || title.is_empty() { format!("{code}{title}") } else { format!("{code}, {title}") }
    }

    pub fn about(&self, topic: Topic) -> bool {
        // Some guides call every documentary news.
        if topic == Topic::News && self.about(Topic::Documentaries) {
            return false;
        }
        let flag = match topic {
            Topic::Movies => self.is_movie,
            Topic::Sports => self.is_sports,
            Topic::News => self.is_news,
            Topic::Kids => self.is_kids,
            // Guides call the news and every match a series too.
            Topic::Series | Topic::Documentaries => None,
        };
        if flag == Some(true) {
            return true;
        }
        let has = |words: &[&str]| {
            self.genres.iter().any(|genre| {
                let genre = genre.to_lowercase();
                words.iter().any(|word| genre.contains(word))
            })
        };
        let genre = has(topic.words());
        match topic {
            // Hardly any guide says that something is a film. It is long, tells a story, and has no episodes.
            Topic::Movies => (genre || has(STORIES)) && self.is_series != Some(true) && (70..=240).contains(&(self.runtime_ms() / 60_000)) && !self.about(Topic::Sports),
            Topic::Series => genre && self.is_series == Some(true) && ![Topic::Sports, Topic::News, Topic::Kids].iter().any(|t| self.about(*t)),
            _ => genre,
        }
    }
}

impl Client {
    /// Every channel, in the order of their numbers.
    pub fn channels(&self) -> Result<Vec<Item>> {
        let mut list = self.list(&format!("LiveTv/Channels?userId={}&enableUserData=true&addCurrentProgram=true&imageTypeLimit=1", self.user_id))?;
        let number = |c: &Item| c.channel_number().replace('-', ".").parse::<f64>().unwrap_or(f64::MAX);
        list.sort_by(|a, b| number(a).total_cmp(&number(b)));
        Ok(list)
    }

    /// What is on between two moments, on all channels or one.
    pub fn programs(&self, from: i64, to: i64, channel: Option<&str>) -> Result<Vec<Item>> {
        let stamp = |t: i64| DateTime::<Utc>::from_timestamp(t, 0).unwrap_or_default().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let channel = channel.map(|c| format!("&channelIds={c}")).unwrap_or_default();
        // A program that ends as the span begins is not part of it.
        let path = format!("LiveTv/Programs?userId={}&minEndDate={}&maxStartDate={}&sortBy=StartDate{channel}&{PROGRAM_FIELDS}", self.user_id, stamp(from + 1), stamp(to - 1));
        self.list(&path)
    }

    pub fn program(&self, id: &str) -> Result<Item> {
        self.get(&format!("LiveTv/Programs/{id}?userId={}", self.user_id))
    }

    /// Until when the server knows what is on.
    pub fn guide_end(&self) -> Result<i64> {
        let info: Value = self.get("LiveTv/GuideInfo")?;
        Ok(moment(info["EndDate"].as_str()).unwrap_or(0))
    }

    /// Broadcasts that are on or still to come, by name.
    pub fn search_programs(&self, term: &str) -> Result<Vec<Item>> {
        let mut found = self.list(&format!("Items?userId={}&searchTerm={}&recursive=true&includeItemTypes=LiveTvProgram&hasAired=false&sortBy=StartDate&limit=80&{PROGRAM_FIELDS}", self.user_id, encode(term)))?;
        // Servers are not strict about what has been aired.
        let now = chrono::Utc::now().timestamp();
        found.retain(|p| p.airs().is_some_and(|(_, end)| end > now));
        found.truncate(24);
        Ok(found)
    }

    pub fn recordings(&self) -> Result<Vec<Item>> {
        self.list(&format!("LiveTv/Recordings?userId={}&limit=100&fields=Overview,ChannelInfo&imageTypeLimit=1", self.user_id))
    }

    /// Recordings to come.
    pub fn timers(&self) -> Result<Vec<Item>> {
        let mut list = self.get::<ItemList>("LiveTv/Timers")?.items;
        list.retain(|t| !matches!(t.status.as_deref(), Some("Cancelled" | "Completed")));
        list.sort_by_key(|t| t.airs().map(|a| a.0));
        Ok(list)
    }

    pub fn series_timers(&self) -> Result<Vec<Item>> {
        Ok(self.get::<ItemList>("LiveTv/SeriesTimers?sortBy=SortName")?.items)
    }

    /// Records one broadcast, or all episodes.
    pub fn record(&self, program: &str, series: bool) -> Result<()> {
        let plan: Value = self.get(&format!("LiveTv/Timers/Defaults?programId={program}"))?;
        self.send("POST", if series { "LiveTv/SeriesTimers" } else { "LiveTv/Timers" }, &plan)
    }

    pub fn cancel_recording(&self, timer: &str, series: bool) -> Result<()> {
        self.send("DELETE", &format!("LiveTv/{}/{timer}", if series { "SeriesTimers" } else { "Timers" }), &json!({}))
    }

    /// No larger than this.
    pub fn channel_logo_url(&self, id: &str, tag: &str, (width, height): (u32, u32)) -> String {
        format!("{}/Items/{id}/Images/Primary?maxWidth={width}&maxHeight={height}&format=Png&tag={}", self.address, encode(tag))
    }

    pub fn close_live_stream(&self, id: &str) -> Result<()> {
        self.send("POST", &format!("LiveStreams/Close?liveStreamId={}", encode(id)), &json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jellyfin::TICKS_PER_MS;

    fn program(start: &str, end: &str) -> Item {
        Item { kind: "Program".into(), start_date: Some(start.into()), end_date: Some(end.into()), ..Default::default() }
    }

    #[test]
    fn knows_what_is_on() {
        let item = program("2026-12-23T19:00:00.0000000Z", "2026-12-23T20:00:00.0000000Z");
        let start = moment(Some("2026-12-23T19:00:00Z")).unwrap();
        assert!(item.on_air(start) && !item.on_air(start - 1) && !item.on_air(start + 3600));
        assert_eq!(item.aired(start + 900), Some(0.25));
        assert_eq!(item.aired(start + 3600), None);
        // An end before the beginning is a mistake in the guide.
        assert_eq!(program("2026-12-23T19:00:00Z", "2026-12-23T18:00:00Z").airs(), None);
    }

    #[test]
    fn sorts_programs_by_what_they_are_about() {
        let of = |genres: &[&str], series: bool, minutes: i64| Item {
            genres: genres.iter().map(|g| g.to_string()).collect(),
            is_series: Some(series),
            run_time_ticks: Some(minutes * 60_000 * TICKS_PER_MS),
            ..Default::default()
        };
        assert!(of(&["Film"], false, 110).about(Topic::Movies));
        assert!(!of(&["Film"], true, 110).about(Topic::Movies));
        assert!(!of(&["Filmmagasin"], false, 20).about(Topic::Movies));
        assert!(of(&["Drama"], false, 110).about(Topic::Movies) && of(&["Kids & Family"], false, 95).about(Topic::Movies));
        assert!(!of(&["Fotball"], false, 120).about(Topic::Movies) && !of(&["Drama"], true, 110).about(Topic::Movies));
        let documentary = Item { is_news: Some(true), ..of(&["Documentary"], true, 45) };
        assert!(documentary.about(Topic::Documentaries) && !documentary.about(Topic::News));
        assert!(of(&["Nyheter"], true, 30).about(Topic::News));
        assert!(!of(&["News", "Drama"], true, 30).about(Topic::Series));
        assert!(of(&["Drama"], true, 45).about(Topic::Series));
        assert!(of(&["Håndball"], true, 90).about(Topic::Sports));
        assert!(Item { is_movie: Some(true), ..Default::default() }.about(Topic::Movies));
    }

    #[test]
    fn names_the_part() {
        let mut item = Item { episode_title: Some("Del to".into()), ..Default::default() };
        assert_eq!(item.part(), "Del to");
        item.index_number = Some(2);
        assert_eq!(item.part(), "Episode 2, Del to");
        item.parent_index_number = Some(1);
        assert_eq!(item.part(), "S1 E2, Del to");
        assert_eq!(Item::default().part(), "");
    }
}
