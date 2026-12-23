//! The page of a film, a show or an episode. They answer different questions, so they are laid out differently.

use eframe::egui::{self, Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use super::home::ends;
use super::library::*;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::jellyfin::{ImageRef, Item, Person};
use crate::session::{Picks, choose_tracks};

pub struct Details {
    /// What the list knew; shown until the full story arrives.
    item: Item,
    full: Loader<Item>,
    similar: Loader<Vec<Item>>,
    seasons: Loader<Vec<Item>>,
    season: Option<String>,
    episodes: Loader<Vec<Item>>,
    next: Loader<Option<Item>>,
    more: bool,
    whole_cast: bool,
    /// Episodes before the one to watch next are folded away until asked for.
    earlier: bool,
    /// The episode whose whole text is open.
    open: Option<String>,
}

impl Details {
    pub fn new(cx: &mut Cx, item: Item) -> Self {
        // A season is a show, opened at that season.
        let (item, season) = match (&item.series_id, item.kind.as_str()) {
            (Some(series), "Season") => (
                Item { id: series.clone(), name: item.headline().to_owned(), kind: "Series".into(), is_folder: true, ..Default::default() },
                Some(item.id.clone()),
            ),
            _ => (item, None),
        };
        let mut page = Self {
            item,
            full: Loader::default(),
            similar: Loader::default(),
            seasons: Loader::default(),
            season,
            episodes: Loader::default(),
            next: Loader::default(),
            more: false,
            whole_cast: false,
            earlier: false,
            open: None,
        };
        let id = page.item.id.clone();
        if !page.item.is("Episode") {
            page.similar = cx.load(move |c| c.similar(&id));
        }
        page.refresh(cx);
        page
    }

    fn load_episodes(&mut self, cx: &mut Cx, fresh: bool) {
        let series = if self.item.is("Series") { Some(self.item.id.clone()) } else { self.item.series_id.clone() };
        let (Some(series), Some(season)) = (series, self.season.clone()) else { return };
        if fresh {
            self.episodes = Loader::default();
        }
        cx.reload(&mut self.episodes, move |c| c.episodes(&series, &season));
    }

    /// Open the season the viewer is in.
    fn choose_season(&mut self, cx: &mut Cx) {
        if self.season.is_some() {
            return;
        }
        let Some(seasons) = self.seasons.get() else { return };
        self.next.poll();
        if self.next.loading() {
            return;
        }
        let current = self.next.get().and_then(|n| n.as_ref()).and_then(|n| n.season_id.clone());
        let known = current.filter(|c| seasons.iter().any(|s| s.id == *c));
        self.season = known.or_else(|| seasons.iter().find(|s| s.index_number != Some(0)).or(seasons.first()).map(|s| s.id.clone()));
        self.load_episodes(cx, true);
    }

    /// The picture on one side, the words and what to press on the other.
    fn top(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let item = self.item.clone();
        let page = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 10.0));
        // An episode has a picture of its own.
        let image = if item.is("Episode") { item.wide() } else { item.backdrop().or_else(|| item.wide()) }.or_else(|| item.poster());
        let place = opening_with(ui, page, image.is_some() || self.full.loading());
        let next_to = place.words.right() <= place.picture.left();
        ui.painter().rect_filled(place.picture, 0.0, SURFACE);
        backdrop(ui, cx, place.picture, image.as_ref(), 1.0);
        let id = item.id.clone();
        let text = item.overview.clone().filter(|t| item.is("Series") && !t.is_empty());
        let bottom = beside(ui, &place, &id, |ui| {
            if item.is("Episode")
                && let Some(series) = &item.series_id
            {
                if named_link(ui, item.headline(), 24.0).on_hover_text("Go to show").clicked() {
                    cx.actions.push(Action::Open(Item { id: series.clone(), name: item.headline().into(), kind: "Series".into(), is_folder: true, ..Default::default() }));
                }
                ui.add_space(6.0);
            }
            let name = headline(ui, &item.name, TEXT, place.words.width(), if next_to { place.picture.height() * 0.42 } else { 150.0 });
            let (rect, response) = ui.allocate_exact_size(name.size(), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &item.name));
            ui.painter().galley(rect.min, name, TEXT);
            ui.add_space(12.0);
            if let Some(code) = item.episode_code() {
                let aired = item.premiere_date.as_deref().and_then(date).unwrap_or_default();
                label(ui, &facts([code, aired]), Weight::Medium, 15.5, TEXT, 1);
                ui.add_space(2.0);
            }
            if item.is("Episode") {
                label(ui, &facts([runtime(&item), rating(&item)]), Weight::Medium, 15.5, TEXT, 1);
            } else {
                meta_line(ui, &item, TEXT);
            }
            if item.is("Series") {
                let seasons = self.seasons.get().map_or(0, |s| s.iter().filter(|s| s.index_number != Some(0)).count());
                let line = facts([
                    match seasons {
                        0 => String::new(),
                        1 => "1 season".into(),
                        n => format!("{n} seasons"),
                    },
                    to_watch(&item).unwrap_or_default(),
                ]);
                if !line.is_empty() {
                    label(ui, &line, Weight::Medium, 15.5, DIM, 1);
                }
                if next_to && let Some(text) = &text {
                    ui.add_space(10.0);
                    reading(ui, text, 4, &mut self.more);
                }
            }
            let directors: Vec<&Person> = item.directors().take(2).collect();
            if !directors.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (i, person) in directors.iter().enumerate() {
                        label(ui, if i == 0 { "Directed by " } else { " and " }, Weight::Medium, 15.5, DIM, 1);
                        if link(ui, &person.name, 15.5, TEXT).clicked() {
                            cx.actions.push(Action::Person { id: person.id.clone(), name: person.name.clone() });
                        }
                    }
                });
            }
            ui.add_space(20.0);
            self.buttons(ui, cx, &item);
            if let Some(target) = self.target().filter(|t| t.runtime_ms() > 0) {
                ui.add_space(14.0);
                if target.progress().is_some() {
                    let (rect, _) = ui.allocate_exact_size(vec2(place.words.width(), 20.0), Sense::hover());
                    progress_line(ui, &target, rect.min);
                }
                let end = ends(target.runtime_ms() - target.resume_ms());
                let what = if item.is("Series") { facts([target.name.clone(), end]) } else { end };
                label(ui, &what, Weight::Regular, 15.0, DIM, 1);
            }
            if !item.media_sources.is_empty() {
                ui.add_space(12.0);
                tracks(ui, cx, &item);
            }
            // In a small window the button comes first, or it would be out of sight.
            if !next_to && let Some(text) = &text {
                ui.add_space(16.0);
                ui.set_max_width(ui.available_width().min(620.0));
                reading(ui, text, 4, &mut self.more);
            }
        });
        ui.add_space(bottom - page.top());
    }

    /// What it is about, next to who is in it.
    fn about(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let page = ui.available_width();
        let side = margin(page);
        let left = ui.cursor().left() + side;
        let room = page - side * 2.0;
        let series = self.item.is("Series");
        let item = self.item.clone();
        let of = |kinds: &'static [&str]| item.people.iter().filter(move |p| p.kind.as_deref().is_some_and(|k| kinds.contains(&k)));
        let cast: Vec<&Person> = of(&["Actor", "GuestStar"]).collect();
        let overview = item.overview.as_deref().filter(|t| !t.is_empty() && !series);
        let next_to = page >= 1000.0 && !cast.is_empty();
        let text_width = if next_to { (room * 0.4).min(560.0) } else { room.min(620.0) };

        let (height, ()) = column(ui, left, text_width, |ui| {
            if let Some(line) = item.taglines.first().filter(|t| !t.is_empty()) {
                label(ui, line, Weight::Semibold, 22.0, TEXT, 3);
                ui.add_space(8.0);
            }
            if let Some(text) = overview {
                reading(ui, text, 9, &mut self.more);
                ui.add_space(18.0);
            }
            for (name, kind) in [("Written by", "Writer"), ("Music by", "Composer")] {
                let people: Vec<&Person> = item.people.iter().filter(|p| p.kind.as_deref() == Some(kind)).take(4).collect();
                credit(ui, name, people.iter().map(|p| p.name.as_str()), |i| {
                    cx.actions.push(Action::Person { id: people[i].id.clone(), name: people[i].name.clone() });
                });
            }
            credit(ui, "Genre", item.genres.iter().map(|g| g.as_str()), |i| {
                cx.actions.push(Action::Open(Item { name: item.genres[i].clone(), kind: "Genre".into(), is_folder: true, ..Default::default() }));
            });
            let from: Vec<&str> = item.studios.iter().take(3).map(|s| s.name.as_str()).collect();
            if !from.is_empty() {
                fact(ui, if series { "Shown on" } else { "Studio" }, &from.join(", "));
            }
        });
        if !next_to {
            ui.add_space(height + 28.0);
        }
        let mut cast_height = 0.0;
        if !cast.is_empty() {
            let gap = if next_to { 44.0 } else { 0.0 };
            let (from, width) = if next_to { (left + text_width + gap, room - text_width - gap) } else { (left, room) };
            let columns = (width / 250.0).floor().clamp(1.0, 4.0) as usize;
            let few = columns * if next_to { 4 } else { 3 };
            let shown = if self.whole_cast { cast.len() } else { cast.len().min(few) };
            cast_height = column(ui, from, width, |ui| {
                let each = (width - 16.0 * (columns - 1) as f32) / columns as f32;
                let start = ui.cursor().min;
                for (i, person) in cast[..shown].iter().enumerate() {
                    let place = Rect::from_min_size(start + vec2((i % columns) as f32 * (each + 16.0), (i / columns) as f32 * 80.0), vec2(each, 70.0));
                    let entry = Entry {
                        image: person.primary_image_tag.as_ref().map(|tag| ImageRef::new(&person.id, "Primary", tag)),
                        picture: vec2(56.0, 70.0),
                        name: person.name.clone(),
                        second: person.role.clone().unwrap_or_default(),
                        person: true,
                        ..Default::default()
                    };
                    let clicked = ui.push_id(("cast", i), |ui| entry.show(ui, cx, place).clicked()).inner;
                    if clicked {
                        cx.actions.push(Action::Person { id: person.id.clone(), name: person.name.clone() });
                    }
                }
                ui.allocate_exact_size(vec2(width, shown.div_ceil(columns) as f32 * 80.0), Sense::hover());
                if cast.len() > few && link(ui, &if self.whole_cast { "Fewer".to_owned() } else { format!("All {} in the cast", cast.len()) }, 15.5, DIM).clicked() {
                    self.whole_cast = !self.whole_cast;
                }
            })
            .0;
        }
        ui.add_space(if next_to { height.max(cast_height) } else { cast_height } + 36.0);
    }

    /// What the big button plays.
    fn target(&mut self) -> Option<Item> {
        if self.item.is("Series") { self.next.get().and_then(|n| n.clone()) } else { Some(self.item.clone()) }
    }

    fn buttons(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let target = self.target().unwrap_or_else(|| item.clone());
            let verb = if target.progress().is_some() { "Resume" } else { "Play" };
            let text = if item.is("Series") { format!("{verb} {}", target.episode_code().unwrap_or_default()) } else { verb.to_owned() };
            if primary_button(ui, icon::PLAY, text.trim()).clicked() {
                cx.actions.push(Action::Play(target.clone(), None));
            }
            if target.progress().is_some() && icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, BUTTON_HEIGHT, "Play from the beginning", true, false).clicked() {
                cx.actions.push(Action::Play(target.clone(), Some(0)));
            }
            let listed = item.user_data.is_favorite;
            let (glyph, name) = if listed { (icon::BOOKMARK_SIMPLE, "Remove from My List") } else { (icon::PLUS, "Add to My List") };
            if icon_button(ui, glyph, BUTTON_HEIGHT, name, true, listed).clicked() {
                self.item.user_data.is_favorite = !listed;
                cx.set_favorite(&item.id, !listed);
            }
            let seen = item.user_data.played;
            let name = if seen { "Mark as not watched" } else { "Mark as watched" };
            if icon_button(ui, icon::CHECK, BUTTON_HEIGHT, name, true, seen).clicked() {
                self.item.user_data.played = !seen;
                cx.set_played(&item.id, !seen);
            }
        });
    }

    /// The seasons on the left with how much of each is left, the episodes of one of them on the right.
    fn episodes(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let page = ui.available_width();
        let side = margin(page);
        let left = ui.cursor().left() + side;
        let room = page - side * 2.0;
        let seasons = self.seasons.get().map(|s| s.clone()).unwrap_or_default();
        let current = self.season.clone();
        let mut chosen = None;
        let rail = page >= 1000.0 && seasons.len() > 1;
        let (mut from, mut width, mut rail_height) = (left, room, 0.0);
        if rail {
            const RAIL: f32 = 230.0;
            rail_height = column(ui, left, RAIL, |ui| {
                for season in &seasons {
                    let (rect, response) = ui.push_id(&season.id, |ui| ui.allocate_exact_size(vec2(RAIL, 38.0), Sense::click())).inner;
                    let on = Some(&season.id) == current.as_ref();
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &season.name));
                    // The names stay on the line of the page.
                    let (color, dim) = ground(ui, Rect::from_min_max(rect.min - vec2(10.0, 0.0), rect.max), on, &response);
                    let mut room = rect.width() - 12.0;
                    if season.user_data.played {
                        ui.painter().text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, icon::CHECK, Weight::Line.font(16.0), dim);
                        room -= 24.0;
                    } else if let Some(count) = season.user_data.unplayed_item_count.filter(|c| *c > 0) {
                        let count = layout(ui, &count.to_string(), Weight::Regular, 14.5, dim, 60.0, 1);
                        room -= count.size().x + 12.0;
                        ui.painter().galley(pos2(rect.right() - 12.0 - count.size().x, rect.center().y - count.size().y / 2.0), count, dim);
                    }
                    let name = layout(ui, &season.name, Weight::Semibold, 19.0, color, room, 1);
                    ui.painter().galley(pos2(rect.left(), rect.center().y - name.size().y / 2.0), name, color);
                    focus_ring(ui, &response, rect, 0.0);
                    let response = match to_watch(season) {
                        Some(count) => response.on_hover_text(count),
                        None => response,
                    };
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        chosen = Some(season.id.clone());
                    }
                }
            })
            .0;
            from = left + RAIL + 36.0;
            width = room - RAIL - 36.0;
        } else if !seasons.is_empty() {
            inside(ui, |ui| {
                let name = seasons.iter().find(|s| Some(&s.id) == current.as_ref()).map_or("Season", |s| s.name.as_str());
                if seasons.len() == 1 {
                    label(ui, name, Weight::Semibold, 26.0, TEXT, 1);
                } else {
                    title_dropdown(ui, name, |ui| {
                        for season in &seasons {
                            if choice(ui, &season.name, Some(&season.id) == current.as_ref()) {
                                chosen = Some(season.id.clone());
                            }
                        }
                    });
                }
            });
            ui.add_space(12.0);
        }
        if let Some(season) = chosen {
            self.season = Some(season);
            self.earlier = false;
            self.open = None;
            self.load_episodes(cx, true);
        }
        let current = self.target().map(|t| t.id);
        let Some(episodes) = self.episodes.get().map(|e| e.clone()) else {
            if self.episodes.loading() {
                waiting(ui, Rect::from_min_size(pos2(from, ui.cursor().top() + 8.0), vec2(120.0, 4.0)), SURFACE_HIGH, TEXT);
            }
            ui.add_space(rail_height.max(400.0));
            return;
        };
        // Start at what is next, with the one before it for the memory.
        let at_index = current.as_ref().and_then(|c| episodes.iter().position(|e| e.id == *c)).unwrap_or(0);
        let hidden = if self.earlier || at_index < 3 { 0 } else { at_index - 1 };
        let (height, ()) = column(ui, from, width, |ui| {
            if hidden > 0 {
                if link(ui, &format!("Show {hidden} earlier episode{}", if hidden == 1 { "" } else { "s" }), 15.5, DIM).clicked() {
                    self.earlier = true;
                }
                ui.add_space(14.0);
            }
            for episode in episodes.iter().skip(hidden) {
                let open = self.open.as_ref() == Some(&episode.id);
                let on = current.as_ref() == Some(&episode.id);
                if ui.push_id(&episode.id, |ui| episode_line(ui, cx, episode, on, open)).inner {
                    self.open = (!open).then(|| episode.id.clone());
                }
                ui.add_space(16.0);
            }
        });
        ui.add_space(height.max(rail_height) + 28.0);
    }

    /// What the file is, for those who care.
    fn file(&self, ui: &mut Ui) {
        let Some(source) = self.item.media_sources.first() else { return };
        let mut lines: Vec<(&str, String)> = Vec::new();
        if let Some(video) = source.video() {
            lines.push(("Video", video.label()));
        }
        let list = |kind: &str| source.streams(kind).map(|s| s.label()).collect::<Vec<_>>().join(", ");
        let (sound, subtitles) = (list("Audio"), list("Subtitle"));
        if !sound.is_empty() {
            lines.push(("Sound", sound));
        }
        if !subtitles.is_empty() {
            lines.push(("Subtitles", subtitles));
        }
        if let Some(size) = source.size.filter(|s| *s > 0) {
            let size = size as f64 / 1e9;
            let bitrate = source.bitrate.filter(|b| *b > 0).map(|b| format!(", {:.0} Mbit/s", b as f64 / 1e6)).unwrap_or_default();
            lines.push(("File", format!("{size:.1} GB{bitrate}")));
        }
        if lines.is_empty() {
            return;
        }
        inside(ui, |ui| {
            label(ui, "The file", Weight::Semibold, 26.0, TEXT, 1);
            ui.add_space(8.0);
            ui.set_max_width(ui.available_width().min(900.0));
            for (name, value) in lines {
                fact(ui, name, &value);
            }
        });
        ui.add_space(28.0);
    }
}

fn rating(item: &Item) -> String {
    item.community_rating.filter(|r| *r > 0.0).map(|r| format!("{r:.1} of 10")).unwrap_or_default()
}

/// How far the second column of a small table is in.
const TABLE: f32 = 92.0;

fn fact(ui: &mut Ui, name: &str, value: &str) {
    let name = layout(ui, name, Weight::Regular, 15.0, DIM, TABLE - 8.0, 1);
    let value = layout(ui, value, Weight::Regular, 15.0, TEXT, ui.available_width() - TABLE, 4);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), value.size().y + 5.0), Sense::hover());
    ui.painter().galley(rect.min, name, DIM);
    ui.painter().galley(rect.min + vec2(TABLE, 0.0), value, TEXT);
}

/// The same with names that lead somewhere.
fn credit<'a>(ui: &mut Ui, name: &str, values: impl Iterator<Item = &'a str>, mut clicked: impl FnMut(usize)) {
    let values: Vec<&str> = values.collect();
    if values.is_empty() {
        return;
    }
    let left = ui.cursor().left() + TABLE;
    let width = ui.available_width() - TABLE;
    let label = layout(ui, name, Weight::Regular, 15.0, DIM, TABLE - 8.0, 1);
    ui.painter().galley(ui.cursor().min, label, DIM);
    let (height, ()) = column(ui, left, width, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 2.0);
            for (i, value) in values.iter().enumerate() {
                if link(ui, value, 15.0, TEXT).clicked() {
                    clicked(i);
                }
            }
        });
    });
    ui.add_space(height + 5.0);
}

/// The name of a show above its episode.
fn named_link(ui: &mut Ui, text: &str, size: f32) -> egui::Response {
    let galley = layout(ui, text, Weight::Semibold, size, TEXT, ui.available_width(), 1);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, text));
    if response.hovered() || response.has_focus() {
        ui.painter().hline(rect.x_range(), rect.bottom(), egui::Stroke::new(2.0, TEXT));
    }
    ui.painter().galley(rect.min, galley, TEXT);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Which version, sound and subtitles the button above will play.
fn tracks(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    let before = cx.picks_for(item);
    let mut picks = before.clone();
    let Some(source) = item.media_sources.iter().find(|s| picks.source.is_some() && s.id == picks.source).or(item.media_sources.first()) else { return };
    let (audio, subtitle) = choose_tracks(source, &cx.settings);
    let (audio, subtitle) = (picks.audio.or(audio), picks.subtitle.unwrap_or(subtitle));
    // One under the other with what they are in front: they are three different questions.
    let line = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let name = layout(ui, name, Weight::Regular, 15.0, DIM, TABLE - 8.0, 1);
        ui.painter().galley(pos2(rect.left(), rect.center().y - name.size().y / 2.0), name, DIM);
        at(ui, Rect::from_min_max(rect.min + vec2(TABLE, 0.0), rect.max), |ui| add(ui));
    };
    let plain = |ui: &mut Ui, text: &str| {
        let galley = layout(ui, text, Weight::Semibold, 17.0, TEXT, ui.available_width(), 1);
        let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x, 34.0), Sense::hover());
        ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, TEXT);
    };
    let summary = source.summary().replace(" · ", "   ");
    if item.media_sources.len() > 1 {
        line(ui, "Version", &mut |ui| {
            text_dropdown(ui, &summary, |ui| {
                for version in &item.media_sources {
                    let name = version.name.clone().unwrap_or_else(|| version.summary());
                    if track_choice(ui, &name, &version.summary(), version.id == source.id) && version.id != source.id {
                        // The other file has tracks of its own.
                        picks = Picks { source: version.id.clone(), ..Default::default() };
                    }
                }
            });
        });
    } else if !summary.is_empty() {
        line(ui, "Picture", &mut |ui| plain(ui, &summary));
    }
    let sounds = source.tracks("Audio");
    if let Some(sound) = sounds.iter().find(|t| Some(t.index) == audio).or(sounds.first()) {
        let format = source.streams("Audio").find(|s| s.index == sound.index).map(|s| s.format()).unwrap_or_default();
        // Some names already say what it is coded in.
        let known = format.split(' ').any(|word| word.len() > 2 && sound.name.contains(word));
        let text = if known { sound.name.clone() } else { format!("{} {format}", sound.name) };
        line(ui, "Sound", &mut |ui| {
            if sounds.len() == 1 {
                plain(ui, &text);
                return;
            }
            text_dropdown(ui, &text, |ui| {
                for track in &sounds {
                    if track_choice(ui, &track.name, &track.detail, Some(track.index) == audio) {
                        picks.audio = Some(track.index);
                    }
                }
            });
        });
    }
    let subtitles = source.tracks("Subtitle");
    if !subtitles.is_empty() {
        let current = subtitles.iter().find(|t| Some(t.index) == subtitle).map_or("Off", |t| t.name.as_str());
        line(ui, "Subtitles", &mut |ui| {
            text_dropdown(ui, current, |ui| {
                if choice(ui, "Off", subtitle.is_none()) {
                    picks.subtitle = Some(None);
                }
                for track in &subtitles {
                    if track_choice(ui, &track.name, &track.detail, Some(track.index) == subtitle) {
                        picks.subtitle = Some(Some(track.index));
                    }
                }
            });
        });
    }
    if picks != before {
        cx.picks.insert(item.id.clone(), picks);
    }
}

/// A click plays it; the text opens up when there is more of it, which is what true stands for.
fn episode_line(ui: &mut Ui, cx: &mut Cx, episode: &Item, current: bool, open: bool) -> bool {
    const NUMBER: f32 = 46.0;
    let room = ui.available_width();
    // The number stands in front where there is space for it, otherwise it joins the name.
    let number = if room >= 620.0 { NUMBER } else { 0.0 };
    let still = (room * 0.22).clamp(150.0, 208.0);
    let still = vec2(still, still * 9.0 / 16.0);
    let width = (room - number - still.x - 20.0).min(620.0);
    let overview = layout(ui, episode.overview.as_deref().unwrap_or(""), Weight::Regular, 15.0, DIM, width, if open { 40 } else { 2 });
    let height = (50.0 + overview.size().y).max(still.y);
    let (space, response) = ui.allocate_exact_size(vec2(room, height), Sense::click());
    if !ui.is_rect_visible(space) {
        return false;
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, episode.subtitle()));
    let left = space.left() + number + still.x + 20.0;
    let long = overview.elided || open;
    let text_area = Rect::from_min_size(pos2(left, space.top() + 48.0), overview.size());
    let text = long.then(|| ui.interact(text_area, response.id.with("text"), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand));
    let on_text = text.as_ref().is_some_and(|t| t.hovered());
    let active = (response.hovered() && !on_text) || response.has_focus() || response.context_menu_opened();

    let index = episode.index_number.map(|n| n.to_string()).unwrap_or_default();
    if number > 0.0 && !index.is_empty() {
        let galley = layout(ui, &index, Weight::Semibold, 22.0, TEXT, NUMBER, 1);
        // The one to watch next is on paper.
        let color = if current {
            let block = Rect::from_min_size(space.min, vec2((galley.size().x + 16.0).max(34.0), 34.0));
            ui.painter().rect_filled(block, 0.0, TEXT);
            ui.painter().galley_with_override_text_color(block.center() - galley.size() / 2.0, galley.clone(), INK);
            None
        } else {
            Some(if episode.user_data.played { DIM } else { TEXT })
        };
        if let Some(color) = color {
            ui.painter().galley_with_override_text_color(space.min + vec2(0.0, 1.0), galley, color);
        }
    }
    let picture_place = Rect::from_min_size(space.min + vec2(number, 0.0), still);
    ui.painter().rect_filled(picture_place, 0.0, SURFACE);
    picture(ui, cx, episode.wide().as_ref(), picture_place, 0.0, 0.4, 1.0);
    if let Some(progress) = episode.progress() {
        progress_bar(ui.painter(), Rect::from_min_max(picture_place.left_bottom() - vec2(0.0, 5.0), picture_place.max), progress);
    }
    if episode.user_data.played {
        corner_mark(ui, picture_place, icon::CHECK);
    }
    if active {
        chosen(ui, picture_place, true);
    }

    let name = if number > 0.0 || index.is_empty() { episode.name.clone() } else { format!("{index}  {}", episode.name) };
    let title = layout(ui, &name, Weight::Semibold, 19.0, TEXT, width, 1);
    ui.painter().galley(pos2(left, space.top() - 2.0), title, TEXT);
    let left_over = match episode.progress() {
        Some(_) => format!("{} left", duration(episode.runtime_ms() - episode.resume_ms())),
        None => runtime(episode),
    };
    let line = facts([left_over, episode.premiere_date.as_deref().and_then(date).unwrap_or_default()]);
    let line = layout(ui, &line, Weight::Regular, 14.5, DIM, width, 1);
    ui.painter().galley(pos2(left, space.top() + 22.0), line, DIM);
    ui.painter().galley_with_override_text_color(text_area.min, overview, if on_text { TEXT } else { DIM });

    response.context_menu(|ui| item_menu(ui, cx, episode));
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        cx.actions.push(Action::Play(episode.clone(), None));
    }
    text.is_some_and(|t| t.clicked())
}

impl Page for Details {
    fn refresh(&mut self, cx: &mut Cx) {
        let id = self.item.id.clone();
        cx.reload(&mut self.full, move |c| c.item(&id));
        if self.item.is("Series") {
            let id = self.item.id.clone();
            cx.reload(&mut self.seasons, move |c| c.seasons(&id));
            let id = self.item.id.clone();
            cx.reload(&mut self.next, move |c| match c.series_next(&id)? {
                Some(next) => Ok(Some(next)),
                None => c.first_episode(&id, None),
            });
        } else if self.item.is("Episode") && self.season.is_none() {
            self.season = self.item.season_id.clone();
        }
        if self.season.is_some() {
            self.load_episodes(cx, false);
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        if let Some(item) = self.full.take_ready() {
            self.item = item;
            if self.item.is("Episode") && self.season.is_none() {
                self.season = self.item.season_id.clone();
                self.load_episodes(cx, true);
            }
        }
        if let Some(error) = self.full.error().cloned() {
            if trouble(ui, cx, &error) {
                self.full = Loader::default();
                self.refresh(cx);
            }
            return 0.0;
        }
        self.choose_season(cx);
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.top(ui, cx);
            ui.add_space(36.0);
            // For a show the question is which episode. For everything else it is what this is and who made it.
            if self.item.is("Series") {
                self.episodes(ui, cx);
                self.about(ui, cx);
            } else {
                self.about(ui, cx);
                if self.item.is("Episode") {
                    self.episodes(ui, cx);
                }
            }
            shelf(ui, cx, "More like this", Some(self.similar.get().map_or(&[], |v| v.as_slice())), CardShape::Poster, false);
            self.file(ui);
            follow_focus(ui);
        });
        output.state.clamped_offset().y
    }
}
