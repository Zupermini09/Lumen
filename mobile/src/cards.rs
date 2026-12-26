//! Titles, ready to be shown.

use std::sync::Arc;

use lumen_core::jellyfin::{Client, Filter, ImageRef, Item, Sort};

use crate::{Account, Device, Result, Trouble};

/// Widths of the pictures asked for. Few of them, so that they are found in the cache again.
const POSTER: u32 = 480;
const WIDE: u32 = 720;
const FACE: u32 = 320;
const LOGO: u32 = 800;
const FULL: u32 = 1920;

/// One title on a shelf: a film, show, season, episode, collection, library, song or person.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct Card {
    pub id: String,
    /// "Movie", "Series", "Season", "Episode", "BoxSet", "CollectionFolder" and so on.
    pub kind: String,
    /// What a library holds: "movies", "tvshows".
    pub collection: Option<String>,
    pub name: String,
    /// The show's name for an episode.
    pub headline: String,
    pub subtitle: String,
    /// "S2 E5"
    pub code: Option<String>,
    pub overview: String,
    /// Year, length, age rating and the like, in the order to show them.
    pub facts: Vec<String>,
    /// Out of ten.
    pub rating: Option<f64>,
    pub poster: Option<String>,
    pub wide: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    /// 0 to 1 when started but not finished.
    pub progress: Option<f32>,
    pub resume_ms: i64,
    pub length_ms: i64,
    pub played: bool,
    pub favorite: bool,
    pub unwatched: i64,
    pub playable: bool,
    pub audio: bool,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub number: Option<i32>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Shelf {
    pub title: String,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Page {
    pub cards: Vec<Card>,
    pub total: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Credit {
    pub id: String,
    pub name: String,
    pub role: String,
    pub picture: Option<String>,
}

/// A sound or subtitle track.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Track {
    pub index: i32,
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Version {
    pub id: String,
    pub name: String,
    /// "4K   Dolby Vision   62 GB"
    pub summary: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Details {
    pub card: Card,
    pub genres: Vec<String>,
    pub credits: Vec<Credit>,
    pub versions: Vec<Version>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Front {
    pub libraries: Vec<Card>,
    pub next: Vec<Card>,
    pub latest: Vec<Shelf>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct TitlePage {
    pub details: Details,
    pub similar: Vec<Card>,
    pub seasons: Vec<Card>,
    /// The episode to go on with, for a show.
    pub next: Option<Card>,
    /// The show an episode is from.
    pub show: Option<Card>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Order {
    #[default]
    Name,
    Added,
    Released,
    Rating,
    Length,
}

impl From<Order> for Sort {
    fn from(order: Order) -> Self {
        match order {
            Order::Name => Sort::Name,
            Order::Added => Sort::Added,
            Order::Released => Sort::Released,
            Order::Rating => Sort::Rating,
            Order::Length => Sort::Length,
        }
    }
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct Choice {
    pub order: Order,
    pub reverse: bool,
    pub unwatched: bool,
    pub genre: Option<String>,
}

/// "2 h 5 min"
fn length(ms: i64) -> Option<String> {
    let minutes = (ms + 30_000) / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, 0) => None,
        (0, m) => Some(format!("{m} min")),
        (h, 0) => Some(format!("{h} h")),
        (h, m) => Some(format!("{h} h {m} min")),
    }
}

pub(crate) fn card(client: &Client, item: &Item) -> Card {
    let url = |image: Option<ImageRef>, width| image.map(|i| client.image_url(&i, width));
    let year = if item.is("Episode") { String::new() } else { item.years() };
    let facts = [Some(year), item.age().map(str::to_owned), (!item.is_folder).then(|| length(item.runtime_ms())).flatten()];
    Card {
        id: item.id.clone(),
        kind: item.kind.clone(),
        collection: item.collection_type.clone(),
        name: item.name.clone(),
        headline: item.headline().into(),
        subtitle: item.subtitle(),
        code: item.episode_code(),
        overview: item.overview.clone().unwrap_or_default(),
        facts: facts.into_iter().flatten().filter(|f| !f.is_empty()).collect(),
        rating: item.community_rating.filter(|r| *r > 0.0),
        poster: url(item.poster(), POSTER),
        wide: url(item.wide(), WIDE),
        backdrop: url(item.backdrop(), FULL),
        logo: url(item.logo(), LOGO),
        progress: item.progress(),
        resume_ms: item.resume_ms(),
        length_ms: item.runtime_ms(),
        played: item.user_data.played,
        favorite: item.user_data.is_favorite,
        unwatched: item.user_data.unplayed_item_count.unwrap_or(0),
        playable: item.playable(),
        audio: item.is_audio(),
        series_id: item.series_id.clone(),
        season_id: item.season_id.clone(),
        number: item.index_number,
    }
}

/// What was started, then the next episodes: each show once.
fn up_next(sources: [Vec<Item>; 2]) -> Vec<Item> {
    let show = |i: &Item| i.series_id.clone().unwrap_or_else(|| i.id.clone());
    let mut items: Vec<Item> = Vec::new();
    for item in sources.into_iter().flatten() {
        if !items.iter().any(|i| show(i) == show(&item)) {
            items.push(item);
        }
    }
    items
}

/// The server as one signed-in user sees it.
#[derive(uniffi::Object)]
pub struct Catalog {
    pub(crate) client: Client,
}

impl Catalog {
    fn cards(&self, items: &[Item]) -> Vec<Card> {
        items.iter().map(|i| card(&self.client, i)).collect()
    }
}

#[uniffi::export]
impl Catalog {
    #[uniffi::constructor]
    pub fn new(account: Account, device: Device) -> Arc<Self> {
        let client = Client::new(&account.address, &device.id).on_device(&device.name).signed_in(&account.user_id, &account.token);
        Arc::new(Self { client })
    }

    pub fn libraries(&self) -> Result<Vec<Card>> {
        let hidden = |i: &Item| matches!(i.collection_type.as_deref(), Some("livetv" | "books" | "photos"));
        Ok(self.client.libraries()?.iter().filter(|i| !hidden(i)).map(|i| card(&self.client, i)).collect())
    }

    /// For the front page: what to go on with.
    pub fn up_next(&self) -> Result<Vec<Card>> {
        let (resume, next) = std::thread::scope(|s| {
            let next = s.spawn(|| self.client.next_up());
            (self.client.continue_watching(), next.join())
        });
        // Only the first has to work.
        let items = up_next([resume?, next.ok().and_then(|l| l.ok()).unwrap_or_default()]);
        // Every show with its own picture, not with a still from the episode.
        Ok(items.iter().map(|i| Card { wide: i.show_wide().map(|p| self.client.image_url(&p, WIDE)), ..card(&self.client, i) }).collect())
    }

    /// The whole front page. Asks for everything at the same time, so it takes as long as the slowest answer.
    pub fn front(&self) -> Result<Front> {
        std::thread::scope(|s| {
            let next = s.spawn(|| self.up_next());
            let libraries = self.libraries()?;
            let asked = libraries.iter().map(|library| (library.name.clone(), library.id.clone())).map(|(name, id)| (name, s.spawn(move || self.latest(id))));
            let asked: Vec<_> = asked.collect();
            let latest = asked.into_iter().filter_map(|(name, cards)| {
                let cards = cards.join().ok()?.ok()?;
                (!cards.is_empty()).then(|| Shelf { title: format!("New in {name}"), cards })
            });
            let latest = latest.collect();
            let next = next.join().unwrap_or_else(|_| Err(Trouble::Other { reason: "Something went wrong inside Lumen.".into() }))?;
            Ok(Front { libraries, next, latest })
        })
    }

    /// Everything on the page of a film, a show or an episode, asked for at the same time.
    pub fn title(&self, title: Card) -> Result<TitlePage> {
        let id = || title.id.clone();
        let show = title.kind == "Series";
        std::thread::scope(|s| {
            let similar = s.spawn(|| self.similar(id()).unwrap_or_default());
            let seasons = s.spawn(|| if show { self.seasons(id()) } else { Ok(Vec::new()) });
            let next = s.spawn(|| if show { self.next_episode(id()).ok().flatten() } else { None });
            let of = title.series_id.as_ref().filter(|_| title.kind == "Episode");
            let series = s.spawn(move || of.and_then(|series| self.client.item(series).ok()).map(|i| card(&self.client, &i)));
            Ok(TitlePage {
                details: self.details(id())?,
                similar: similar.join().unwrap_or_default(),
                seasons: seasons.join().unwrap_or_else(|_| Ok(Vec::new()))?,
                next: next.join().ok().flatten(),
                show: series.join().ok().flatten(),
            })
        })
    }

    pub fn latest(&self, library: String) -> Result<Vec<Card>> {
        Ok(self.cards(&self.client.latest(&library)?))
    }

    /// What a library, collection or folder holds, a page at a time.
    pub fn children(&self, parent: Card, choice: Choice, start: u32, limit: u32) -> Result<Page> {
        let parent = Item { id: parent.id, name: parent.name, kind: parent.kind, collection_type: parent.collection, ..Default::default() };
        let filter = Filter { sort: choice.order.into(), reverse: choice.reverse, unwatched: choice.unwatched, genre: choice.genre, ..Default::default() };
        let list = self.client.children(&parent, &filter, start as usize, limit as usize)?;
        Ok(Page { cards: self.cards(&list.items), total: list.total_record_count as u32 })
    }

    pub fn genres(&self, parent: Card) -> Result<Vec<String>> {
        Ok(self.client.genres(&Item { id: parent.id, kind: parent.kind, collection_type: parent.collection, ..Default::default() })?)
    }

    pub fn details(&self, id: String) -> Result<Details> {
        let item = self.client.item(&id)?;
        let credits = item.people.iter().take(24).map(|p| Credit {
            id: p.id.clone(),
            name: p.name.clone(),
            role: p.role.clone().filter(|r| !r.is_empty()).or(p.kind.clone()).unwrap_or_default(),
            picture: p.primary_image_tag.as_ref().map(|tag| self.client.image_url(&ImageRef::new(&p.id, "Primary", tag), FACE)),
        });
        let versions = item.media_sources.iter().map(|s| Version { id: s.id.clone().unwrap_or_else(|| item.id.clone()), name: s.name.clone().unwrap_or_default(), summary: s.summary() });
        Ok(Details { genres: item.genres.clone(), credits: credits.collect(), versions: versions.collect(), card: card(&self.client, &item) })
    }

    pub fn similar(&self, id: String) -> Result<Vec<Card>> {
        Ok(self.cards(&self.client.similar(&id)?))
    }

    pub fn seasons(&self, series: String) -> Result<Vec<Card>> {
        Ok(self.cards(&self.client.seasons(&series)?))
    }

    pub fn episodes(&self, series: String, season: String) -> Result<Vec<Card>> {
        Ok(self.cards(&self.client.episodes(&series, &season)?))
    }

    /// The episode to go on with, or the first one.
    pub fn next_episode(&self, series: String) -> Result<Option<Card>> {
        let next = match self.client.series_next(&series)? {
            Some(next) => Some(next),
            None => self.client.first_episode(&series, None)?,
        };
        Ok(next.map(|i| card(&self.client, &i)))
    }

    /// None after the last one, and for anything that is not an episode.
    pub fn episode_after(&self, episode: Card) -> Result<Option<Card>> {
        let episode = Item { id: episode.id, series_id: episode.series_id, ..Default::default() };
        Ok(self.client.episode_after(&episode)?.map(|i| card(&self.client, &i)))
    }

    /// Films, shows, episodes and people, without empty shelves.
    pub fn search(&self, term: String) -> Result<Vec<Shelf>> {
        let client = &self.client;
        let (titles, episodes, people) = std::thread::scope(|s| {
            let episodes = s.spawn(|| client.search(&term, "Episode", 24));
            let people = s.spawn(|| client.search_people(&term));
            (client.search(&term, "Movie,Series,BoxSet", 40), episodes.join(), people.join())
        });
        let titles = titles?;
        let (shows, films): (Vec<Item>, Vec<Item>) = titles.into_iter().partition(|i| i.is("Series"));
        let extra = |list: std::thread::Result<lumen_core::jellyfin::Result<Vec<Item>>>| list.ok().and_then(|l| l.ok()).unwrap_or_default();
        let shelves = [("Films", films), ("Shows", shows), ("Episodes", extra(episodes)), ("People", extra(people))];
        Ok(shelves.into_iter().filter(|(_, i)| !i.is_empty()).map(|(title, items)| Shelf { title: title.into(), cards: self.cards(&items) }).collect())
    }

    pub fn person_titles(&self, person: String) -> Result<Vec<Card>> {
        Ok(self.cards(&self.client.person_items(&person)?))
    }

    pub fn favorites(&self) -> Result<Vec<Card>> {
        Ok(self.cards(&self.client.favorites("Movie,Series,BoxSet,Episode")?))
    }

    pub fn set_played(&self, id: String, played: bool) -> Result<()> {
        Ok(self.client.set_played(&id, played)?)
    }

    pub fn set_favorite(&self, id: String, favorite: bool) -> Result<()> {
        Ok(self.client.set_favorite(&id, favorite)?)
    }

    pub fn sign_out(&self) -> Result<()> {
        Ok(self.client.sign_out()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_in_words() {
        assert_eq!(length(0), None);
        assert_eq!(length(2_700_000).as_deref(), Some("45 min"));
        assert_eq!(length(7_200_000).as_deref(), Some("2 h"));
        assert_eq!(length(7_499_000).as_deref(), Some("2 h 5 min"));
    }

    #[test]
    fn every_show_stands_there_once() {
        let episode = |id: &str| Item { id: id.into(), series_id: Some("show".into()), ..Default::default() };
        let film = |id: &str| Item { id: id.into(), ..Default::default() };
        let ids: Vec<String> = up_next([vec![episode("e1"), film("a")], vec![episode("e2"), film("b")]]).into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["e1", "a", "b"]);
    }
}
