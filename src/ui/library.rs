//! Everything in a library, a collection, My List, or with one actor.

use std::collections::HashMap;

use eframe::egui::{self, Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::jellyfin::{Filter, Item, ItemList, Sort};

const PAGE: usize = 100;

pub struct Library {
    library: Item,
    filter: Filter,
    pages: HashMap<usize, Loader<ItemList>>,
    total: Option<usize>,
    genres: Loader<Vec<String>>,
    /// Looking up where a letter starts.
    jump: Loader<usize>,
    /// Any one of them, for those who cannot decide.
    chance: Loader<Option<Item>>,
    /// Scroll to this item.
    goal: Option<usize>,
}

impl Library {
    pub fn new(cx: &mut Cx, library: Item) -> Self {
        let folder = library.clone();
        let sort = if library.is("BoxSet") { Sort::Released } else { cx.settings.library_sort };
        Self { genres: cx.load(move |c| c.genres(&folder)), library, filter: Filter { sort, ..Default::default() }, pages: HashMap::new(), total: None, jump: Loader::default(), chance: Loader::default(), goal: None }
    }

    fn page<'a>(&'a mut self, cx: &Cx, number: usize) -> &'a mut Loader<ItemList> {
        self.pages.entry(number).or_insert_with(|| {
            let (library, filter) = (self.library.clone(), self.filter.clone());
            cx.load(move |c| c.children(&library, &filter, number * PAGE, PAGE))
        })
    }

    fn is_library(&self) -> bool {
        matches!(self.library.kind.as_str(), "CollectionFolder" | "UserView")
    }

    fn header(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let before = self.filter.clone();
        let page = ui.available_width();
        let side = margin(page);
        ui.add_space(NAV_HEIGHT + 20.0);
        let name = layout(ui, &self.library.name, Weight::Bold, 34.0, TEXT, page - side * 2.0, 1);
        let (title, _) = ui.allocate_exact_size(vec2(page, name.size().y), Sense::hover());
        let mut end = title.left() + side + name.size().x;
        ui.painter().galley(pos2(title.left() + side, title.top()), name, TEXT);
        if let Some(total) = self.total.filter(|t| *t > 0) {
            let count = layout(ui, &total.to_string(), Weight::Regular, 16.0, DIM, 100.0, 1);
            ui.painter().galley(pos2(end + 12.0, title.bottom() - count.size().y - 2.5), count.clone(), DIM);
            end += 12.0 + count.size().x;
        }
        if let Some(text) = self.library.overview.clone().filter(|t| !t.is_empty()) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.set_max_width(760.0);
                label(ui, &text, Weight::Regular, 15.0, DIM, 4);
            });
        }
        if self.is_library() {
            // On the line of the title when there is room, below it when not.
            let id = ui.scope_id().with("filters");
            let needed: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(600.0);
            let line = if title.right() - side - needed > end + 30.0 {
                Rect::from_min_size(pos2(title.right() - side - needed, title.center().y - CHIP / 2.0), vec2(needed + 2.0, CHIP))
            } else {
                ui.add_space(14.0);
                let (rect, _) = ui.allocate_exact_size(vec2(page, CHIP), Sense::hover());
                rect.with_min_x(rect.left() + side)
            };
            let used = at(ui, line, |ui| {
                let hidden = egui::scroll_area::ScrollBarVisibility::AlwaysHidden;
                ScrollArea::horizontal().id_salt("filters").scroll_bar_visibility(hidden).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        self.filters(ui, cx);
                        ui.min_rect().width()
                    })
                    .inner
                })
                .inner
            });
            ui.data_mut(|d| d.insert_temp(id, used));
        }
        ui.add_space(22.0);
        if self.filter != before {
            if self.filter.sort != before.sort {
                cx.settings.library_sort = self.filter.sort;
                cx.settings.save();
            }
            self.pages.clear();
            self.total = None;
            self.jump = Loader::default();
        }
    }

    fn filters(&mut self, ui: &mut Ui, cx: &mut Cx) {
        chip_toggle(ui, "Unwatched", &mut self.filter.unwatched);
        if self.library.collection_type.as_deref() == Some("movies") {
            chip_toggle(ui, "4K", &mut self.filter.only_4k);
        }
        if let Some(genres) = self.genres.get().filter(|g| !g.is_empty()) {
            chip_dropdown(ui, &self.filter.genre.clone().unwrap_or("All genres".into()), |ui| {
                if choice(ui, "All genres", self.filter.genre.is_none()) {
                    self.filter.genre = None;
                }
                for genre in genres.iter() {
                    if choice(ui, genre, self.filter.genre.as_ref() == Some(genre)) {
                        self.filter.genre = Some(genre.clone());
                    }
                }
            });
        }
        let decade = self.filter.decade.map_or("Any year".to_owned(), |d| format!("{d}s"));
        chip_dropdown(ui, &decade, |ui| {
            if choice(ui, "Any year", self.filter.decade.is_none()) {
                self.filter.decade = None;
            }
            for decade in (192..203).rev().map(|d| d * 10) {
                if choice(ui, &format!("{decade}s"), self.filter.decade == Some(decade)) {
                    self.filter.decade = Some(decade);
                }
            }
        });
        chip_dropdown(ui, self.filter.sort.label(), |ui| {
            for sort in Sort::ALL {
                if choice(ui, sort.label(), self.filter.sort == sort) && self.filter.sort != sort {
                    self.filter.sort = sort;
                    self.filter.reverse = false;
                }
            }
            ui.separator();
            if choice(ui, "Reverse order", self.filter.reverse) {
                self.filter.reverse = !self.filter.reverse;
            }
        });
        if chip_icon(ui, icon::SHUFFLE, "Open any one of these").clicked() && !self.chance.loading() {
            let (library, filter) = (self.library.clone(), self.filter.clone());
            self.chance = cx.load(move |c| c.any_child(&library, &filter));
        }
        let lines = cx.settings.library_lines;
        let (glyph, name) = if lines { (icon::SQUARES_FOUR, "Show posters") } else { (icon::LIST_BULLETS, "Show a list") };
        if chip_icon(ui, glyph, name).clicked() {
            cx.settings.library_lines = !lines;
            cx.settings.save();
        }
    }

    /// A to Z at the right edge, to get far in a long list.
    fn letters(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let area = ui.max_rect();
        let height = (area.height() - NAV_HEIGHT - 60.0).min(27.0 * 21.0);
        if self.filter.sort != Sort::Name || !self.is_library() || self.total.is_none_or(|t| t < 60) || height < 300.0 {
            return;
        }
        let step = height / 27.0;
        let top = area.center().y + NAV_HEIGHT / 2.0 - height / 2.0;
        for (i, letter) in std::iter::once('#').chain('A'..='Z').enumerate() {
            let rect = Rect::from_min_size(pos2(area.right() - margin(area.width()).min(58.0) + 6.0, top + i as f32 * step), vec2(24.0, step));
            let response = ui.interact(rect, ui.scope_id().with(("letter", i)), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Go to {letter}")));
            let color = if response.hovered() { TEXT } else { FAINT };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, Weight::Medium.font(11.5), color);
            if response.clicked() {
                if letter == '#' {
                    self.goal = Some(0);
                } else {
                    let (library, filter) = (self.library.clone(), self.filter.clone());
                    self.jump = cx.load(move |c| c.index_of(&library, &filter, letter));
                }
            }
        }
    }
}

impl Page for Library {
    fn refresh(&mut self, cx: &mut Cx) {
        for (number, page) in &mut self.pages {
            let (library, filter, start) = (self.library.clone(), self.filter.clone(), number * PAGE);
            cx.reload(page, move |c| c.children(&library, &filter, start, PAGE));
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        glow(ui, cx);
        let first = self.page(cx, 0);
        if let Some(error) = first.error().cloned() {
            if trouble(ui, cx, &error) {
                self.pages.clear();
            }
            return 0.0;
        }
        let shape = match first.get() {
            Some(list) => {
                let shape = CardShape::of(&list.items);
                self.total = Some(list.total_record_count.max(list.items.len()));
                shape
            }
            None => CardShape::Poster,
        };
        if let Some(found) = self.jump.take_ready() {
            // The order may run from Z to A.
            self.goal = Some(if self.filter.reverse { self.total.unwrap_or(0).saturating_sub(found) } else { found });
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.header(ui, cx);
            let count = self.total.unwrap_or(24);
            if self.total == Some(0) {
                let (title, text) = if self.filter == (Filter { sort: self.filter.sort, ..Default::default() }) {
                    ("Nothing here yet", "Add something to this library on your server and it will show up here.")
                } else {
                    ("Nothing matches", "Try another genre, or show everything.")
                };
                message(ui, title, text, None);
                return;
            }
            let plays = shape != CardShape::Poster;
            let by = self.filter.sort;
            let lines = cx.settings.library_lines && self.is_library();
            if let Some(goal) = self.goal.take() {
                scroll_to(ui, if lines { (1, LINE) } else { let (columns, _, line) = measure(shape, ui.available_width()); (columns, line) }, goal);
            }
            if lines {
                list(ui, count, |ui, i, rect| {
                    if let Some(item) = self.page(cx, i / PAGE).get().and_then(|list| list.items.get(i % PAGE)).cloned() {
                        list_line(ui, cx, &item, rect);
                    }
                });
                return;
            }
            grid(ui, shape, count, |ui, i, width| {
                let item = self.page(cx, i / PAGE).get().and_then(|list| list.items.get(i % PAGE)).cloned();
                match item {
                    Some(mut item) => {
                        // What the list is sorted by is worth seeing.
                        item.note = match by {
                            Sort::Rating => item.community_rating.map(|r| format!("★ {r:.1}")),
                            Sort::Length => (item.runtime_ms() > 0).then(|| duration(item.runtime_ms())),
                            _ => None,
                        };
                        card(ui, cx, &item, shape, width, plays && item.playable());
                    }
                    None => empty_card(ui, shape, width),
                }
            });
        });
        self.letters(ui, cx);
        if let Some(Some(item)) = self.chance.take_ready() {
            cx.actions.push(Action::Open(item));
        }
        output.state.clamped_offset().y
    }
}

fn empty_card(ui: &mut Ui, shape: CardShape, width: f32) {
    let (rect, _) = ui.allocate_exact_size(card_size(shape, width), Sense::hover());
    let rect = Rect::from_min_size(rect.min, vec2(width, shape.height(width)));
    ui.painter().rect_filled(rect, CARD_RADIUS, SURFACE.gamma_multiply(0.6));
}

const CARD_GAP: f32 = 18.0;

/// Columns, the width of a card and the height of a line.
fn measure(shape: CardShape, page: f32) -> (usize, f32, f32) {
    let room = page - margin(page) * 2.0;
    let columns = ((room + CARD_GAP) / (card_width(shape, page) + CARD_GAP)).round().max(2.0) as usize;
    let width = (room - CARD_GAP * (columns - 1) as f32) / columns as f32;
    (columns, width, card_size(shape, width).y + 14.0)
}

/// Puts a card right below the bar. For the place where the grid is about to start.
fn scroll_to(ui: &Ui, (columns, line): (usize, f32), index: usize) {
    let top = ui.cursor().top() + (index / columns) as f32 * line - if index < columns { 2000.0 } else { NAV_HEIGHT + 16.0 };
    ui.scroll_to_rect_animation(Rect::from_min_size(pos2(ui.cursor().left(), top), vec2(1.0, 1.0)), Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
}

/// Cards in as many columns as fit. Only the visible ones are asked for.
pub fn grid(ui: &mut Ui, shape: CardShape, count: usize, mut add: impl FnMut(&mut Ui, usize, f32)) {
    let page = ui.available_width();
    let side = margin(page);
    let (columns, width, line) = measure(shape, page);
    let size = card_size(shape, width);
    let lines = count.div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(vec2(page, lines as f32 * line + 30.0), Sense::hover());
    let clip = ui.clip_rect();
    let from = ((clip.top() - area.top()) / line).floor().max(0.0) as usize;
    let to = (((clip.bottom() - area.top()) / line).ceil().max(0.0) as usize).min(lines);
    for index in from * columns..(to * columns).min(count) {
        let place = pos2(area.left() + side + (index % columns) as f32 * (width + CARD_GAP), area.top() + (index / columns) as f32 * line);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(place, size)).id_salt(("card", index)));
        add(&mut child, index, width);
    }
}

/// The height of a title in the list.
const LINE: f32 = 88.0;

/// One below the other, across the page. Only the visible ones are asked for.
fn list(ui: &mut Ui, count: usize, mut add: impl FnMut(&mut Ui, usize, Rect)) {
    let page = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(page, count as f32 * LINE + 30.0), Sense::hover());
    let side = margin(page);
    let clip = ui.clip_rect();
    let from = ((clip.top() - area.top()) / LINE).floor().max(0.0) as usize;
    let to = (((clip.bottom() - area.top()) / LINE).ceil().max(0.0) as usize).min(count);
    for index in from..to {
        // Room for the letters on the right.
        let rect = Rect::from_min_size(pos2(area.left() + side - 12.0, area.top() + index as f32 * LINE), vec2(page - side * 2.0 - 10.0, LINE - 4.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(("line", index)));
        add(&mut child, index, rect);
    }
}

fn list_line(ui: &mut Ui, cx: &mut Cx, item: &Item, rect: Rect) {
    let response = ui.interact(rect, ui.scope_id().with("line"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, item.headline()));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus() || response.context_menu_opened(), 0.1);
    ui.painter().rect_filled(rect, 20.0, white(0.09 * hover));
    let poster = Rect::from_min_size(rect.min + vec2(12.0, 6.0), vec2(48.0, 72.0));
    ui.painter().rect_filled(poster, 9.0, SURFACE);
    picture(ui, cx, item.poster().or_else(|| item.wide()).as_ref(), poster, 9.0, 0.2, 1.0);
    // From the right: seen, rating, length, year, as far as there is room.
    let mut x = rect.right() - 20.0;
    if item.user_data.played {
        ui.painter().text(pos2(x, rect.center().y), Align2::RIGHT_CENTER, icon::CHECK, Weight::Line.font(16.0), DIM);
    }
    x -= 36.0;
    let length = if item.is("Series") || item.runtime_ms() <= 0 { String::new() } else { duration(item.runtime_ms()) };
    let rating = item.community_rating.filter(|r| *r > 0.0).map(|r| format!("{r:.1}")).unwrap_or_default();
    for (text, width) in [(rating, 56.0), (length, 100.0), (item.years(), 110.0)] {
        if x - width < rect.left() + 300.0 {
            break;
        }
        let galley = layout(ui, &text, Weight::Regular, 14.0, white(0.7), width, 1);
        ui.painter().galley(pos2(x - galley.size().x, rect.center().y - galley.size().y / 2.0), galley, DIM);
        x -= width;
    }
    let left = poster.right() + 18.0;
    let name = layout(ui, item.headline(), Weight::Semibold, 15.5, TEXT, x - left - 20.0, 1);
    let below = layout(ui, &item.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "), Weight::Regular, 13.0, white(0.6), x - left - 20.0, 1);
    let top = rect.center().y - (name.size().y + below.size().y) / 2.0;
    ui.painter().galley(pos2(left, top + name.size().y), below, DIM);
    ui.painter().galley(pos2(left, top), name, TEXT);
    if response.clicked() {
        cx.actions.push(Action::Open(item.clone()));
    }
    response.context_menu(|ui| item_menu(ui, cx, item));
}

pub struct MyList {
    films: Loader<Vec<Item>>,
    shows: Loader<Vec<Item>>,
    episodes: Loader<Vec<Item>>,
}

impl MyList {
    pub fn new(cx: &mut Cx) -> Self {
        let mut page = Self { films: Loader::default(), shows: Loader::default(), episodes: Loader::default() };
        page.refresh(cx);
        page
    }
}

impl Page for MyList {
    fn refresh(&mut self, cx: &mut Cx) {
        cx.reload(&mut self.films, |c| c.favorites("Movie,BoxSet,Video,MusicVideo,MusicAlbum"));
        cx.reload(&mut self.shows, |c| c.favorites("Series"));
        cx.reload(&mut self.episodes, |c| c.favorites("Episode"));
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        glow(ui, cx);
        if let Some(error) = self.films.error().cloned() {
            if trouble(ui, cx, &error) {
                self.refresh(cx);
            }
            return 0.0;
        }
        let (Some(films), Some(shows), Some(episodes)) = (self.films.get(), self.shows.get(), self.episodes.get()) else {
            spinner(ui, ui.max_rect().center(), 20.0);
            return 0.0;
        };
        let channels = cx.channels().is_some_and(|c| c.iter().any(|c| c.user_data.is_favorite));
        if films.is_empty() && shows.is_empty() && episodes.is_empty() && !channels {
            message(ui, "Your list is empty", "Press + on a movie or show to keep it here for later.", None);
            return 0.0;
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            page_title(ui, "My List");
            row(ui, cx, "Movies", Some(films), CardShape::Poster, false);
            row(ui, cx, "Shows", Some(shows), CardShape::Poster, false);
            row(ui, cx, "Episodes", Some(episodes), CardShape::Wide, true);
            super::live::on_now_row(ui, cx, "Channels", |c| c.user_data.is_favorite, 100);
            ui.add_space(30.0);
        });
        output.state.clamped_offset().y
    }
}

pub fn page_title(ui: &mut Ui, title: &str) {
    ui.add_space(NAV_HEIGHT + 20.0);
    let side = margin(ui.available_width());
    ui.horizontal(|ui| {
        ui.add_space(side);
        label(ui, title, Weight::Bold, 34.0, TEXT, 1);
    });
    ui.add_space(20.0);
}

/// What someone has been in.
pub struct People {
    id: String,
    name: String,
    about: Loader<Item>,
    items: Loader<Vec<Item>>,
    more: bool,
}

impl People {
    pub fn new(cx: &mut Cx, id: String, name: String) -> Self {
        let person = id.clone();
        let mut page = Self { id, name, about: cx.load(move |c| c.item(&person)), items: Loader::default(), more: false };
        page.refresh(cx);
        page
    }

    /// Face, name, and the story of their life.
    fn header(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let about = self.about.get().map(|a| a.clone()).unwrap_or_default();
        let page = ui.available_width();
        let side = margin(page);
        let size = if page > 900.0 { 190.0 } else { 120.0 };
        ui.add_space(NAV_HEIGHT + 20.0);
        let top = ui.cursor().min;
        portrait(ui, cx, about.poster().as_ref(), Rect::from_min_size(top + vec2(side, 0.0), vec2(size, size)));
        let left = side + size + 32.0;
        let place = Rect::from_min_size(top + vec2(left, 0.0), vec2((page - left - side).min(760.0), 2000.0));
        let height = at(ui, place, |ui| {
            let born = about.premiere_date.as_deref().and_then(date).map(|d| format!("Born {d}")).unwrap_or_default();
            let died = about.end_date.as_deref().and_then(date).map(|d| format!("Died {d}")).unwrap_or_default();
            let facts = [born, about.production_locations.first().cloned().unwrap_or_default(), died].into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join("    ");
            let text = layout(ui, about.overview.as_deref().unwrap_or("").trim(), Weight::Regular, 15.0, white(0.86), ui.available_width(), if self.more { 200 } else { 4 });
            // Few words stand beside the middle of the face.
            let words = 44.0 + if facts.is_empty() { 0.0 } else { 28.0 } + if text.is_empty() { 0.0 } else { text.size().y + 10.0 };
            ui.add_space(((size - words) / 2.0).max(0.0));
            label(ui, &self.name, Weight::Bold, 34.0, TEXT, 2);
            if !facts.is_empty() {
                ui.add_space(4.0);
                label(ui, &facts, Weight::Medium, 14.0, white(0.66), 2);
            }
            if !text.is_empty() {
                ui.add_space(10.0);
                let long = text.elided || self.more;
                let (rect, response) = ui.allocate_exact_size(text.size(), if long { Sense::click() } else { Sense::hover() });
                ui.painter().galley(rect.min, text, TEXT);
                if long && response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.more = !self.more;
                }
            }
            ui.min_rect().height()
        });
        ui.add_space(height.max(size) + 34.0);
    }
}

impl Page for People {
    fn refresh(&mut self, cx: &mut Cx) {
        let id = self.id.clone();
        cx.reload(&mut self.items, move |c| c.person_items(&id));
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        glow(ui, cx);
        if let Some(error) = self.items.error().cloned() {
            if trouble(ui, cx, &error) {
                self.refresh(cx);
            }
            return 0.0;
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.header(ui, cx);
            match self.items.get() {
                Some(items) => grid(ui, CardShape::Poster, items.len(), |ui, i, width| card(ui, cx, &items[i], CardShape::Poster, width, false)),
                None => spinner(ui, ui.max_rect().center(), 20.0),
            }
        });
        output.state.clamped_offset().y
    }
}
