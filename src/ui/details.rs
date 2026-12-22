//! The page of a film, a show or an episode.

use eframe::egui::{self, Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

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

    fn hero(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let item = self.item.clone();
        let height = (ui.ctx().content_rect().height() * 0.74).clamp(460.0, 860.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        backdrop(ui, cx, rect, item.backdrop().or_else(|| item.wide()).as_ref(), 1.0);
        backdrop_shade(ui, rect);

        let side = margin(rect.width());
        let left = rect.left() + side;
        let width = (rect.width() * 0.46).clamp(360.0, 680.0);
        let text = item.overview.clone().unwrap_or_default();
        let rows = if self.more { 14 } else { 3 };
        let overview = layout(ui, &text, Weight::Regular, 15.5, white(0.88), width, rows);
        let long = overview.elided || self.more;

        let mut y = rect.bottom() - 30.0;
        let directors: Vec<&Person> = item.people.iter().filter(|p| p.kind.as_deref() == Some("Director")).take(2).collect();
        if !item.genres.is_empty() || !directors.is_empty() {
            y -= 20.0;
            at(ui, Rect::from_min_size(pos2(left, y), vec2(width + 200.0, 20.0)), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (i, person) in directors.iter().enumerate() {
                        label(ui, if i == 0 { "Directed by " } else { " and " }, Weight::Regular, 13.5, DIM, 1);
                        if link(ui, &person.name, 13.5, white(0.86)).clicked() {
                            cx.actions.push(Action::Person { id: person.id.clone(), name: person.name.clone() });
                        }
                    }
                    if !directors.is_empty() {
                        ui.add_space(18.0);
                    }
                    label(ui, &item.genres.join(", "), Weight::Regular, 13.5, DIM, 1);
                });
            });
            y -= 14.0;
        }
        y -= overview.size().y;
        let overview_rect = Rect::from_min_size(pos2(left, y), overview.size());
        ui.painter().galley(overview_rect.min, overview, TEXT);
        if long {
            let click = ui.interact(overview_rect, ui.scope_id().with("overview"), Sense::click());
            if click.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.more = !self.more;
            }
        }
        if let Some(line) = item.taglines.first().filter(|t| !t.is_empty()) {
            let line = layout(ui, line, Weight::Semibold, 15.5, TEXT, width, 1);
            y -= line.size().y + 5.0;
            ui.painter().galley(pos2(left, y), line, TEXT);
        }
        y -= 16.0;
        if !item.media_sources.is_empty() {
            y -= 28.0;
            at(ui, Rect::from_min_size(pos2(left, y), vec2(rect.width() - side * 2.0, 28.0)), |ui| tracks(ui, cx, &item));
            y -= 8.0;
        }
        if let Some(target) = self.target().filter(|t| t.progress().is_some()) {
            y -= 24.0;
            progress_line(ui, &target, pos2(left, y));
            y -= 2.0;
        }
        y -= 6.0 + 44.0;
        let buttons = Rect::from_min_size(pos2(left, y), vec2(rect.width() - side * 2.0, 44.0));
        at(ui, buttons, |ui| self.buttons(ui, cx, &item));

        y -= 40.0;
        at(ui, Rect::from_min_size(pos2(left, y), vec2(rect.width() - side * 2.0, 22.0)), |ui| meta_line(ui, &item, white(0.88)));
        y -= 16.0;
        if item.is("Episode") {
            let code = item.episode_code().unwrap_or_default();
            let name = layout(ui, &format!("{code}   {}", item.name), Weight::Semibold, 21.0, TEXT, width, 1);
            y -= name.size().y;
            ui.painter().galley(pos2(left, y), name, TEXT);
            y -= 10.0;
        }
        let art = vec2(width * 0.8, (height * 0.24).min(170.0).min(y - rect.top() - NAV_HEIGHT - 6.0).max(20.0));
        let taken = title_art(ui, cx, &item, item.headline(), pos2(left, y), art, 52.0);
        if item.is("Episode")
            && let Some(series) = &item.series_id
        {
            let area = Rect::from_min_size(pos2(left, y - taken), vec2(art.x, taken));
            let click = ui.interact(area, ui.scope_id().with("show"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Go to show");
            if click.clicked() {
                cx.actions.push(Action::Open(Item { id: series.clone(), name: item.headline().into(), kind: "Series".into(), is_folder: true, ..Default::default() }));
            }
        }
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
            if target.progress().is_some() && icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, 44.0, "Play from the beginning", true, false).clicked() {
                cx.actions.push(Action::Play(target.clone(), Some(0)));
            }
            let listed = item.user_data.is_favorite;
            let (glyph, name) = if listed { (icon::MINUS, "Remove from My List") } else { (icon::PLUS, "Add to My List") };
            if icon_button(ui, glyph, 44.0, name, true, listed).clicked() {
                self.item.user_data.is_favorite = !listed;
                cx.set_favorite(&item.id, !listed);
            }
            let seen = item.user_data.played;
            let name = if seen { "Mark as not watched" } else { "Mark as watched" };
            if icon_button(ui, icon::CHECK, 44.0, name, true, seen).clicked() {
                self.item.user_data.played = !seen;
                cx.set_played(&item.id, !seen);
            }
        });
    }

    fn episode_list(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let side = margin(ui.available_width());
        let mut chosen = None;
        if let Some(seasons) = self.seasons.get().filter(|s| !s.is_empty()) {
            ui.horizontal(|ui| {
                ui.add_space(side);
                let current = seasons.iter().find(|s| Some(&s.id) == self.season.as_ref());
                let name = current.map_or("Season", |s| s.name.as_str());
                if seasons.len() == 1 {
                    label(ui, name, Weight::Semibold, 20.0, TEXT, 1);
                } else {
                    title_dropdown(ui, name, |ui| {
                        for season in seasons.iter() {
                            if choice(ui, &season.name, Some(&season.id) == self.season.as_ref()) {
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
            self.load_episodes(cx, true);
        }
        let current = self.target().map(|t| t.id);
        let Some(episodes) = self.episodes.get() else {
            if self.episodes.loading() {
                ui.add_space(40.0);
                spinner(ui, pos2(ui.max_rect().center().x, ui.cursor().top()), 16.0);
                ui.add_space(60.0);
            }
            return;
        };
        // Start at what is next, with the one before it for the memory.
        let at_index = current.as_ref().and_then(|c| episodes.iter().position(|e| e.id == *c)).unwrap_or(0);
        let hidden = if self.earlier || at_index < 3 { 0 } else { at_index - 1 };
        if hidden > 0 {
            ui.horizontal(|ui| {
                ui.add_space(side);
                if link(ui, &format!("Show {hidden} earlier episode{}", if hidden == 1 { "" } else { "s" }), 14.0, DIM).clicked() {
                    self.earlier = true;
                }
            });
            ui.add_space(10.0);
        }
        for episode in episodes.iter().skip(hidden) {
            let open = self.open.as_ref() == Some(&episode.id);
            if episode_line(ui, cx, episode, side, current.as_ref() == Some(&episode.id), open) {
                self.open = (!open).then(|| episode.id.clone());
            }
        }
        ui.add_space(26.0);
    }

    fn cast(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let of = |kinds: &'static [&str]| self.item.people.iter().filter(move |p| p.kind.as_deref().is_some_and(|k| kinds.contains(&k)));
        let people: Vec<&Person> = of(&["Actor", "GuestStar"]).take(24).chain(of(&["Director"])).collect();
        if people.is_empty() {
            return;
        }
        section_title(ui, "Cast and crew");
        ui.add_space(4.0);
        strip(ui, "cast", people.len(), vec2(108.0, 176.0), |ui, i| {
            let person = people[i];
            let (rect, response) = ui.allocate_exact_size(vec2(108.0, 176.0), Sense::click());
            if !ui.is_rect_visible(rect) {
                return;
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &person.name));
            let lift = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.15);
            let face = Rect::from_min_size(rect.min, Vec2::splat(108.0)).expand(2.0 * lift);
            ui.painter().circle_filled(face.center(), face.width() / 2.0, SURFACE_HIGH);
            let image = person.primary_image_tag.as_ref().map(|tag| ImageRef::new(&person.id, "Primary", tag));
            if !picture(ui, cx, image.as_ref(), face, face.width() / 2.0, 0.15, 1.0) && image.is_none() {
                ui.painter().text(face.center(), Align2::CENTER_CENTER, icon::USER, Weight::Line.font(36.0), FAINT);
            }
            let name = layout(ui, &person.name, Weight::Medium, 13.5, TEXT, 114.0, 1);
            ui.painter().galley(pos2(rect.center().x - name.size().x / 2.0, rect.top() + 118.0), name, TEXT);
            let role = person.role.clone().filter(|r| !r.is_empty()).unwrap_or_else(|| person.kind.clone().unwrap_or_default());
            let role = layout(ui, &role, Weight::Regular, 12.5, DIM, 114.0, 1);
            ui.painter().galley(pos2(rect.center().x - role.size().x / 2.0, rect.top() + 138.0), role, DIM);
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                cx.actions.push(Action::Person { id: person.id.clone(), name: person.name.clone() });
            }
        });
        ui.add_space(20.0);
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
        section_title(ui, "About this file");
        ui.add_space(8.0);
        let side = margin(ui.available_width());
        for (name, value) in lines {
            let page = ui.available_width();
            let text = layout(ui, &value, Weight::Regular, 14.0, DIM, (page - side * 2.0 - 100.0).min(900.0), 3);
            let (rect, _) = ui.allocate_exact_size(vec2(page, text.size().y + 2.0), Sense::hover());
            let left = rect.left_top() + vec2(side, 0.0);
            let name = layout(ui, name, Weight::Regular, 14.0, FAINT, 100.0, 1);
            ui.painter().galley(left, name, FAINT);
            ui.painter().galley(left + vec2(100.0, 0.0), text, DIM);
        }
        ui.add_space(24.0);
    }
}

/// Which version, sound and subtitles the button above will play.
fn tracks(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    let before = cx.picks_for(item);
    let mut picks = before.clone();
    let Some(source) = item.media_sources.iter().find(|s| picks.source.is_some() && s.id == picks.source).or(item.media_sources.first()) else { return };
    let (audio, subtitle) = choose_tracks(source, &cx.settings);
    let (audio, subtitle) = (picks.audio.or(audio), picks.subtitle.unwrap_or(subtitle));
    let plain = |ui: &mut Ui, text: &str| {
        let galley = layout(ui, text, Weight::Medium, 14.0, DIM, 320.0, 1);
        let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x, 28.0), Sense::hover());
        ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, DIM);
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 26.0;
        let summary = source.summary();
        if item.media_sources.len() > 1 {
            text_dropdown(ui, &summary, |ui| {
                for version in &item.media_sources {
                    let name = version.name.clone().unwrap_or_else(|| version.summary());
                    if track_choice(ui, &name, &version.summary(), version.id == source.id) && version.id != source.id {
                        // The other file has tracks of its own.
                        picks = Picks { source: version.id.clone(), ..Default::default() };
                    }
                }
            });
        } else if !summary.is_empty() {
            plain(ui, &summary);
        }
        let sounds = source.tracks("Audio");
        if let Some(sound) = sounds.iter().find(|t| Some(t.index) == audio).or(sounds.first()) {
            let format = source.streams("Audio").find(|s| s.index == sound.index).map(|s| s.format()).unwrap_or_default();
            let text = format!("{} {format}", sound.name);
            if sounds.len() == 1 {
                plain(ui, &text);
            } else {
                text_dropdown(ui, &text, |ui| {
                    for track in &sounds {
                        if track_choice(ui, &track.name, &track.detail, Some(track.index) == audio) {
                            picks.audio = Some(track.index);
                        }
                    }
                });
            }
        }
        let subtitles = source.tracks("Subtitle");
        if !subtitles.is_empty() {
            let current = subtitles.iter().find(|t| Some(t.index) == subtitle).map_or("Off", |t| t.name.as_str());
            text_dropdown(ui, &format!("Subtitles: {current}"), |ui| {
                if choice(ui, "Off", subtitle.is_none()) {
                    picks.subtitle = Some(None);
                }
                for track in &subtitles {
                    if track_choice(ui, &track.name, &track.detail, Some(track.index) == subtitle) {
                        picks.subtitle = Some(Some(track.index));
                    }
                }
            });
        }
    });
    if picks != before {
        cx.picks.insert(item.id.clone(), picks);
    }
}

/// The picture plays; the text opens up when there is more of it, which is what true stands for.
fn episode_line(ui: &mut Ui, cx: &mut Cx, episode: &Item, side: f32, current: bool, open: bool) -> bool {
    let page = ui.available_width();
    let still_width = (page * 0.17).clamp(180.0, 250.0);
    let still_height = still_width * 9.0 / 16.0;
    let width = (page - side * 2.0 - still_width - 24.0).min(640.0);
    let overview = layout(ui, episode.overview.as_deref().unwrap_or(""), Weight::Regular, 14.0, DIM, width, if open { 30 } else { 2 });
    let height = (68.0 + overview.size().y).max(still_height) + 24.0;
    let (space, response) = ui.allocate_exact_size(vec2(page, height), Sense::click());
    if !ui.is_rect_visible(space) {
        return false;
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, episode.subtitle()));
    let line = space.shrink2(vec2(side - 12.0, 0.0));
    let long = overview.elided || open;
    let text_area = Rect::from_min_size(pos2(line.left() + still_width + 36.0, line.top() + 64.0), overview.size());
    let text = long.then(|| ui.interact(text_area, response.id.with("text"), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand));
    let on_text = text.as_ref().is_some_and(|t| t.hovered());
    let active = (response.hovered() && !on_text) || response.has_focus() || response.context_menu_opened();
    let hover = ui.ctx().animate_bool_with_time(response.id, active, 0.12);
    ui.painter().rect_filled(line, 10.0, white(hover * 0.06));

    let still = Rect::from_min_size(line.min + vec2(12.0, 12.0), vec2(still_width, still_height));
    if current {
        let bar = Rect::from_min_size(pos2(line.left() - 2.0, still.top()), vec2(3.0, still_height));
        ui.painter().rect_filled(bar, 1.5, GLOW);
    }
    ui.painter().rect_filled(still, 8.0, SURFACE);
    picture(ui, cx, episode.wide().as_ref(), still, 8.0, 0.4, if episode.user_data.played { 0.55 } else { 1.0 });
    if let Some(progress) = episode.progress() {
        progress_bar(ui.painter(), Rect::from_min_size(pos2(still.left() + 10.0, still.bottom() - 12.0), vec2(still_width - 20.0, 4.0)), progress);
    }
    if hover > 0.0 {
        ui.painter().circle_filled(still.center(), 22.0, black(0.6 * hover));
        ui.painter().text(still.center() + vec2(1.0, 0.0), Align2::CENTER_CENTER, icon::PLAY, Weight::Icon.font(20.0), white(hover));
    }

    let left = text_area.left();
    let number = episode.index_number.map(|n| format!("{n}.  ")).unwrap_or_default();
    let title = layout(ui, &format!("{number}{}", episode.name), Weight::Semibold, 16.0, TEXT, width, 1);
    ui.painter().galley(pos2(left, still.top()), title, TEXT);
    let mut facts = Vec::new();
    if current {
        facts.push(match episode.progress() {
            Some(_) => format!("{} left", duration(episode.runtime_ms() - episode.resume_ms())),
            None => "Up next".to_owned(),
        });
    }
    if episode.runtime_ms() > 0 && episode.progress().is_none() {
        facts.push(duration(episode.runtime_ms()));
    }
    facts.extend(episode.premiere_date.as_deref().and_then(date));
    let mut x = left;
    if episode.user_data.played {
        ui.painter().text(pos2(x, still.top() + 37.0), Align2::LEFT_CENTER, icon::CHECK, Weight::Line.font(14.0), DIM);
        x += 20.0;
    }
    let facts = layout(ui, &facts.join("  ·  "), Weight::Regular, 13.0, DIM, width, 1);
    ui.painter().galley(pos2(x, still.top() + 37.0 - facts.size().y / 2.0), facts, DIM);
    ui.painter().galley(text_area.min, overview, if on_text { TEXT } else { DIM });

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
            self.hero(ui, cx);
            ui.add_space(14.0);
            if self.item.is("Series") || self.item.is("Episode") {
                self.episode_list(ui, cx);
            }
            self.cast(ui, cx);
            row(ui, cx, "More Like This", Some(self.similar.get().map_or(&[], |v| v.as_slice())), CardShape::Poster, false);
            self.file(ui);
            ui.add_space(24.0);
        });
        output.state.clamped_offset().y
    }
}
