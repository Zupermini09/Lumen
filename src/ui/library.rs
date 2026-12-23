//! Everything in a library, a collection, My List, or with one actor. Also the ways of laying things out that the other
//! browsing pages share.

use std::collections::HashMap;

use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Layout, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::jellyfin::{APART, Filter, ImageRef, Item, ItemList, Sort};

const PAGE: usize = 100;

// ---- Laying out ----

/// Part of the page between its margins, as high as what is in it.
pub fn inside<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let side = margin(ui.available_width());
    let width = ui.available_width() - side * 2.0;
    let left = ui.cursor().left() + side;
    let (height, result) = column(ui, left, width, add);
    ui.add_space(height);
    result
}

/// Things below each other at a place of their own, starting where the page is now. Returns how high it got.
pub fn column<R>(ui: &mut Ui, left: f32, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (f32, R) {
    let top = ui.cursor().top();
    let place = Rect::from_min_size(pos2(left, top), vec2(width, 100_000.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(place).layout(Layout::top_down(egui::Align::Min)));
    child.spacing_mut().item_spacing = Vec2::ZERO;
    let result = add(&mut child);
    (child.min_rect().bottom() - top, result)
}

/// Like `opening`, but a title without any picture gets the whole width for its words instead of an empty block.
pub fn opening_with(ui: &Ui, page: Rect, picture: bool) -> Opening {
    let place = opening(page, ui.ctx().content_rect().height());
    if picture {
        return place;
    }
    let side = margin(page.width());
    let top = page.top() + NAV_HEIGHT;
    let words = Rect::from_min_max(pos2(page.left() + side, top + 28.0), pos2(page.right() - side, top + 400.0));
    Opening { picture: Rect::from_min_size(pos2(page.left(), top), vec2(page.width(), 0.0)), words }
}

/// Words that stand on the lower edge of the picture next to them, or go below it. How high they are is known from the
/// last time. Returns where the picture and the words are both over.
pub fn beside(ui: &mut Ui, place: &Opening, salt: &str, add: impl FnOnce(&mut Ui)) -> f32 {
    let known = ui.scope_id().with(("words of", salt));
    let before: Option<f32> = ui.data(|d| d.get_temp(known));
    let next_to = place.words.right() <= place.picture.left();
    let top = if next_to { (place.picture.bottom() - before.unwrap_or(0.0)).max(place.words.top()) } else { place.words.top() };
    let height = at(ui, Rect::from_min_size(pos2(place.words.left(), top), vec2(place.words.width(), 4000.0)), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        add(ui);
        ui.min_rect().bottom() - top
    });
    if before.is_none_or(|b| (b - height).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(known, height));
        ui.ctx().request_discard("the height of the words is new");
    }
    (top + height).max(place.picture.bottom())
}

/// Equal places in lines and columns between the margins. Only those in sight are drawn, and one line more on either side
/// for the keyboard to go to.
pub fn places(ui: &mut Ui, salt: &str, count: usize, columns: usize, height: f32, gap: Vec2, mut add: impl FnMut(&mut Ui, usize, Rect)) {
    let side = margin(ui.available_width());
    let width = (ui.available_width() - side * 2.0 - gap.x * (columns - 1) as f32) / columns as f32;
    let lines = count.div_ceil(columns);
    let step = height + gap.y;
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), lines as f32 * step), Sense::hover());
    let clip = ui.clip_rect();
    let from = ((clip.top() - area.top()) / step).floor().max(1.0) as usize - 1;
    let to = (((clip.bottom() - area.top()) / step).ceil().max(0.0) as usize + 1).min(lines);
    for index in from * columns..(to * columns).min(count) {
        let corner = pos2(area.left() + side + (index % columns) as f32 * (width + gap.x), area.top() + (index / columns) as f32 * step);
        let place = Rect::from_min_size(corner, vec2(width, height));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt((salt, index)));
        add(&mut child, index, place);
    }
}

/// Keeps what the keyboard has chosen in sight. Call last inside a scrolling page.
pub fn follow_focus(ui: &Ui) {
    let id = Id::unique("followed");
    let focused = ui.ctx().memory(|m| m.focused());
    let before: Option<Id> = ui.data(|d| d.get_temp(id)).flatten();
    if focused == before {
        return;
    }
    ui.data_mut(|d| d.insert_temp(id, focused));
    let Some(response) = focused.and_then(|f| ui.ctx().read_response(f)) else { return };
    // Clicking also gives the focus, to something that is in sight by nature.
    if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        return;
    }
    let clip = ui.clip_rect();
    let around = response.rect.expand2(vec2(0.0, 24.0));
    if around.top() < clip.top() + NAV_HEIGHT || around.bottom() > clip.bottom() {
        let target = Rect::from_min_max(pos2(around.left(), around.top() - NAV_HEIGHT), around.max);
        ui.scroll_to_rect_animation(target, None, egui::style::ScrollAnimation::none());
    }
}

const CARD_GAP: f32 = 16.0;

/// Columns and the width of a card. A short list gets larger pictures.
pub fn measure(shape: CardShape, page: f32, count: usize) -> (usize, f32) {
    let room = page - margin(page) * 2.0;
    let wanted = match shape {
        CardShape::Poster | CardShape::Square if count > 14 => (page * 0.108).clamp(132.0, 200.0),
        CardShape::Poster | CardShape::Square => (page * 0.135).clamp(140.0, 230.0),
        CardShape::Wide => (page * 0.21).clamp(220.0, 380.0),
    };
    let columns = ((room + CARD_GAP) / (wanted + CARD_GAP)).round().max(2.0) as usize;
    (columns, (room - CARD_GAP * (columns - 1) as f32) / columns as f32)
}

/// Cards in as many columns as fit.
pub fn grid(ui: &mut Ui, salt: &str, shape: CardShape, count: usize, mut add: impl FnMut(&mut Ui, usize, f32)) {
    let (columns, width) = measure(shape, ui.available_width(), count);
    places(ui, salt, count, columns, card_size(shape, width).y, vec2(CARD_GAP, 16.0), |ui, i, _| add(ui, i, width));
}

/// So few that cards would leave the page empty and look lost: large pictures with what they are about next to them.
pub const FEW: usize = 3;

pub fn few(ui: &mut Ui, cx: &mut Cx, salt: &str, shape: CardShape, items: &[Item]) {
    let page = ui.available_width();
    let columns = if page >= 1000.0 { items.len().max(1) } else { 1 };
    let size = match shape {
        CardShape::Wide if page < 700.0 => vec2(144.0, 81.0),
        CardShape::Wide if columns > 2 => vec2(208.0, 117.0),
        CardShape::Wide => vec2(352.0, 198.0),
        _ if page < 480.0 => vec2(88.0, 132.0),
        _ => vec2(168.0, 252.0),
    };
    let size = if shape == CardShape::Square { Vec2::splat(size.x) } else { size };
    places(ui, salt, items.len(), columns, size.y, vec2(36.0, 20.0), |ui, i, place| {
        let item = &items[i];
        let mut entry = Entry::new(item, size);
        entry.second = facts([item.subtitle(), if item.is("Series") { to_watch(item).unwrap_or_default() } else { runtime(item) }]);
        entry.text = item.overview.clone().unwrap_or_default();
        entry.show_item(ui, cx, place, item, item.is_audio());
    });
}

/// One line of cards with its name above, cut to what fits instead of running out of the window. A word opens the rest.
pub fn shelf(ui: &mut Ui, cx: &mut Cx, title: &str, items: Option<&[Item]>, shape: CardShape, plays: bool) {
    if items.is_some_and(|i| i.is_empty()) {
        return;
    }
    let (columns, width) = measure(shape, ui.available_width(), 100);
    let count = items.map_or(columns, |i| i.len());
    let id = ui.scope_id().with(("all of", title));
    let mut all = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    // Few columns: two lines, or there is hardly anything to choose from.
    let fits = match shape {
        CardShape::Poster | CardShape::Square if columns < 6 => columns * 2,
        _ => columns,
    };
    let shown = if all { count } else { count.min(fits) };
    inside(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_height(34.0);
            label(ui, title, Weight::Semibold, 26.0, TEXT, 1);
            if count > fits {
                ui.add_space(20.0);
                if link(ui, if all { "Fewer" } else { "Show more" }, 15.5, DIM).clicked() {
                    all = !all;
                    ui.data_mut(|d| d.insert_temp(id, all));
                }
            }
        });
    });
    ui.add_space(8.0);
    places(ui, title, shown, columns, card_size(shape, width).y, vec2(CARD_GAP, 12.0), |ui, i, _| match items {
        Some(items) => show_card(ui, cx, &items[i], shape, width, plays),
        None => empty_card(ui, shape, width),
    });
    ui.add_space(24.0);
}

/// A card that says how much of a show is left in words.
pub fn show_card(ui: &mut Ui, cx: &mut Cx, item: &Item, shape: CardShape, width: f32, plays: bool) {
    let mut item = item.clone();
    if item.is("Season") {
        item.production_year = None;
        item.note = Some(item.name.clone());
    }
    if item.is("Series") && item.note.is_none() {
        item.note = to_watch(&item);
        item.user_data.unplayed_item_count = None;
    }
    card(ui, cx, &item, shape, width, plays);
}

/// "12 to watch", for shows and seasons.
pub fn to_watch(item: &Item) -> Option<String> {
    item.user_data.unplayed_item_count.filter(|c| *c > 0 && !item.user_data.played).map(|c| format!("{c} to watch"))
}

pub fn empty_card(ui: &mut Ui, shape: CardShape, width: f32) {
    let (rect, _) = ui.allocate_exact_size(card_size(shape, width), Sense::hover());
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(width, shape.height(width))), 0.0, SURFACE);
}

/// A small picture with words next to it. The words get a step of light under the pointer.
#[derive(Default)]
pub struct Entry {
    pub image: Option<ImageRef>,
    /// Zero for no picture at all.
    pub picture: Vec2,
    pub name: String,
    pub second: String,
    /// Reading matter below, as much as fits.
    pub text: String,
    /// More facts in columns of their own, from the right edge: how wide, and what.
    pub columns: Vec<(f32, String)>,
    pub played: bool,
    pub progress: Option<f32>,
    /// Somebody, who gets a drawing when there is no portrait.
    pub person: bool,
}

impl Entry {
    pub fn new(item: &Item, picture: Vec2) -> Self {
        let wide = picture.x > picture.y;
        Self {
            image: if wide { item.wide().or_else(|| item.poster()) } else { item.poster().or_else(|| item.wide()) },
            picture,
            name: item.headline().to_owned(),
            second: item.subtitle(),
            played: item.user_data.played,
            progress: item.progress(),
            ..Default::default()
        }
    }

    pub fn show(&self, ui: &mut Ui, cx: &Cx, rect: Rect) -> Response {
        let response = ui.interact(rect, ui.scope_id().with("entry"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", self.name, self.second)));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        // Where there is little room the words need it more than the picture and the facts at the end.
        let small = !self.person && self.picture.x > self.picture.y && rect.width() < self.picture.x + 240.0;
        let size = if small { self.picture * (rect.width() * 0.36 / self.picture.x).min(1.0) } else { self.picture };
        let picture = Rect::from_min_size(rect.min + vec2(0.0, (rect.height().min(self.picture.y) - size.y) / 2.0), size);
        let words = Rect::from_min_max(pos2(picture.right(), rect.top()), rect.max);
        let pointed = response.hovered() || response.has_focus() || response.context_menu_opened();
        let (color, dim) = (TEXT, DIM);
        if pointed {
            ui.painter().rect_filled(words, 0.0, SURFACE_HIGH);
        }
        if self.picture.x > 0.0 {
            if self.person {
                face(ui, cx, self.image.as_ref(), picture);
            } else {
                ui.painter().rect_filled(picture, 0.0, SURFACE);
                super::widgets::picture(ui, cx, self.image.as_ref(), picture, 0.0, 0.2, 1.0);
            }
            if let Some(progress) = self.progress {
                progress_bar(ui.painter(), Rect::from_min_max(picture.left_bottom() - vec2(0.0, 5.0), picture.max), progress);
            }
            if self.played {
                corner_mark(ui, picture, icon::CHECK);
            }
        }
        // Next to a large picture the words grow with it.
        let large = self.picture.y >= 180.0;
        let left = words.left() + if large { 24.0 } else if self.picture.x > 0.0 { 14.0 } else { 10.0 };
        let mut right = words.right() - 12.0;
        let mut ends = Vec::new();
        for (i, (width, text)) in self.columns.iter().filter(|_| !small).enumerate() {
            right -= width;
            let galley = layout(ui, text, Weight::Regular, 15.0, dim, width - 12.0, 1);
            // The last one ends where the line ends.
            ends.push((if i == 0 { words.right() - 12.0 - galley.size().x } else { right }, galley));
        }
        let width = right - left;
        let (name_size, text_size) = if large { (28.0, 16.5) } else { (18.0, 14.5) };
        let name = layout(ui, &self.name, Weight::Semibold, name_size, color, width.min(620.0), if large || (self.text.is_empty() && self.picture.y > 70.0) { 2 } else { 1 });
        let second = (!self.second.is_empty()).then(|| layout(ui, &self.second, Weight::Regular, 14.5, dim, width, 1));
        let head = name.size().y + second.as_ref().map_or(0.0, |s| s.size().y);
        let rows = ((rect.height() - head - 16.0) / (text_size * 1.42)).floor() as usize;
        let text = (!self.text.is_empty() && rows > 0).then(|| layout(ui, &self.text, Weight::Regular, text_size, color, width.min(620.0), rows));
        // Words with something to read below them start at the top, all others are in the middle.
        let mut y = if text.is_some() { rect.top() + 6.0 } else { rect.center().y - head / 2.0 };
        let middle = y + name.size().y / 2.0;
        for (x, galley) in ends {
            ui.painter().galley(pos2(x, middle.max(rect.top()) - galley.size().y / 2.0 + if text.is_none() { rect.center().y - middle } else { 0.0 }), galley, dim);
        }
        for galley in [Some(name), second].into_iter().flatten() {
            let height = galley.size().y;
            ui.painter().galley(pos2(left, y), galley, color);
            y += height;
        }
        if let Some(text) = text {
            ui.painter().galley(pos2(left, y + 4.0), text, color);
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    /// For a film, show or episode: a click opens or plays it, the other button has the menu.
    pub fn show_item(&self, ui: &mut Ui, cx: &mut Cx, rect: Rect, item: &Item, plays: bool) -> Response {
        let response = self.show(ui, cx, rect);
        if response.clicked() {
            cx.actions.push(if plays { Action::Play(item.clone(), None) } else { Action::Open(item.clone()) });
        }
        response.context_menu(|ui| item_menu(ui, cx, item));
        response
    }
}

/// Facts that are there, with space between them.
pub fn facts(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(APART)
}

pub fn runtime(item: &Item) -> String {
    if item.runtime_ms() > 0 && !item.is("Series") { duration(item.runtime_ms()) } else { String::new() }
}

/// A person, square like everybody else.
pub fn face(ui: &Ui, cx: &Cx, image: Option<&ImageRef>, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, SURFACE);
    if image.is_none() {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon::USER, Weight::Line.font(rect.width() * 0.4), FAINT);
    }
    picture(ui, cx, image, rect, 0.0, 0.15, 1.0);
}

/// Something to say where a list would have been.
pub fn nothing(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(12.0);
    inside(ui, |ui| {
        ui.set_max_width(ui.available_width().min(620.0));
        label(ui, title, Weight::Semibold, 26.0, TEXT, 2);
        ui.add_space(4.0);
        label(ui, text, Weight::Regular, 16.0, DIM, 4);
    });
}

/// The title of a page that is a list.
pub fn page_title(ui: &mut Ui, title: &str, beside: &str) {
    ui.add_space(NAV_HEIGHT + 20.0);
    inside(ui, |ui| {
        let title = headline(ui, title, TEXT, ui.available_width(), 76.0);
        let beside = layout(ui, beside, Weight::Semibold, 20.0, DIM, 400.0, 1);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), title.size().y), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title.text()));
        let end = rect.left() + title.size().x + 16.0;
        let fits = end + beside.size().x < rect.right();
        // On the line the letters stand on.
        let line = rect.bottom() - title.size().y * 0.12 / title.rows.len().max(1) as f32;
        ui.painter().galley(rect.min, title, TEXT);
        if fits {
            ui.painter().galley(pos2(end, line - beside.size().y * 0.86), beside, DIM);
        } else {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            ui.painter().galley(rect.min, beside, DIM);
        }
    });
    ui.add_space(12.0);
}

// ---- Libraries ----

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
    /// Lines of text instead of posters.
    lines: bool,
}

impl Library {
    pub fn new(cx: &mut Cx, library: Item) -> Self {
        let folder = library.clone();
        let sort = if library.is("BoxSet") { Sort::Released } else { cx.settings.library_sort };
        Self {
            genres: cx.load(move |c| c.genres(&folder)),
            // A set of films is watched in the order they were made.
            filter: Filter { sort, reverse: library.is("BoxSet"), ..Default::default() },
            pages: HashMap::new(),
            total: None,
            jump: Loader::default(),
            chance: Loader::default(),
            goal: None,
            lines: cx.settings.library_lines,
            library,
        }
    }

    fn is_set(&self) -> bool {
        self.library.is("BoxSet")
    }

    fn page<'a>(&'a mut self, cx: &Cx, number: usize) -> &'a mut Loader<ItemList> {
        let credits = self.lines || self.is_set();
        self.pages.entry(number).or_insert_with(|| {
            let (library, filter) = (self.library.clone(), self.filter.clone());
            cx.load(move |c| c.children(&library, &filter, number * PAGE, PAGE, credits))
        })
    }

    fn item(&mut self, cx: &Cx, index: usize) -> Option<Item> {
        self.page(cx, index / PAGE).get().and_then(|list| list.items.get(index % PAGE)).cloned()
    }

    fn is_library(&self) -> bool {
        matches!(self.library.kind.as_str(), "CollectionFolder" | "UserView")
    }

    fn unfiltered(&self) -> bool {
        self.filter == Filter { sort: self.filter.sort, reverse: self.filter.reverse, ..Default::default() }
    }

    fn header(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let total = self.total.filter(|t| *t > 0);
        let whole = total.is_some_and(|t| t <= PAGE);
        let list = if self.is_set() && whole { self.page(cx, 0).get().map(|l| l.items.clone()).unwrap_or_default() } else { Vec::new() };
        let mut beside = total.map(|t| t.to_string()).unwrap_or_default();
        if !list.is_empty() {
            let length: i64 = list.iter().filter(|i| !i.is("Series")).map(|i| i.runtime_ms()).sum();
            let seen = list.iter().filter(|i| i.user_data.played).count();
            beside = facts([
                if list.len() == 1 { "1 title".into() } else { format!("{} titles", list.len()) },
                if length > 0 { duration(length) } else { String::new() },
                if seen > 0 { format!("{seen} watched") } else { String::new() },
            ]);
        }
        page_title(ui, &self.library.name.clone(), &beside);
        if let Some(text) = self.library.overview.clone().filter(|t| !t.is_empty()) {
            inside(ui, |ui| {
                ui.set_max_width(620.0);
                label(ui, &text, Weight::Regular, 16.0, TEXT, 6);
            });
            ui.add_space(16.0);
        }
        if let Some(next) = list.iter().find(|i| !i.user_data.played && (i.playable() || i.is("Series"))) {
            let verb = if next.progress().is_some() { "Resume" } else { "Play" };
            inside(ui, |ui| {
                if primary_button(ui, icon::PLAY, &format!("{verb} {}", next.name)).clicked() {
                    cx.actions.push(Action::Play(next.clone(), None));
                }
            });
            ui.add_space(16.0);
        }
        if self.is_library() || self.library.is("Genre") {
            self.filters(ui, cx);
        }
        ui.add_space(20.0);
    }

    fn filters(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let before = (self.filter.clone(), self.lines);
        inside(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                // Dropdowns bring their arrow, toggles their own space.
                let gap = |ui: &mut Ui| ui.add_space(14.0);
                text_dropdown(ui, self.filter.sort.label(), |ui| {
                    for sort in Sort::ALL {
                        if choice(ui, sort.label(), self.filter.sort == sort) && self.filter.sort != sort {
                            self.filter.sort = sort;
                            self.filter.reverse = false;
                        }
                    }
                    let other = match self.filter.sort {
                        Sort::Name => "From Z to A",
                        Sort::Length => "Shortest first",
                        Sort::Rating => "Lowest first",
                        Sort::Added | Sort::Released => "Oldest first",
                    };
                    ui.add_space(8.0);
                    if choice(ui, other, self.filter.reverse) {
                        self.filter.reverse = !self.filter.reverse;
                    }
                });
                gap(ui);
                if let Some(genres) = self.genres.get().filter(|g| !g.is_empty() && !self.library.is("Genre")) {
                    text_dropdown(ui, &self.filter.genre.clone().unwrap_or("All genres".into()), |ui| {
                        if choice(ui, "All genres", self.filter.genre.is_none()) {
                            self.filter.genre = None;
                        }
                        for genre in genres.iter() {
                            if choice(ui, genre, self.filter.genre.as_ref() == Some(genre)) {
                                self.filter.genre = Some(genre.clone());
                            }
                        }
                    });
                    gap(ui);
                }
                let decade = self.filter.decade.map_or("Any year".to_owned(), |d| format!("{d}s"));
                text_dropdown(ui, &decade, |ui| {
                    if choice(ui, "Any year", self.filter.decade.is_none()) {
                        self.filter.decade = None;
                    }
                    for decade in (192..203).rev().map(|d| d * 10) {
                        if choice(ui, &format!("{decade}s"), self.filter.decade == Some(decade)) {
                            self.filter.decade = Some(decade);
                        }
                    }
                });
                ui.add_space(4.0);
                if self.library.is("Genre") {
                    for (kind, name) in [("Movie", "Movies"), ("Series", "Shows")] {
                        let on = self.filter.kind == Some(kind);
                        if toggle_word(ui, name, on).clicked() {
                            self.filter.kind = (!on).then_some(kind);
                        }
                    }
                }
                if toggle_word(ui, "Not watched", self.filter.unwatched).clicked() {
                    self.filter.unwatched = !self.filter.unwatched;
                }
                if self.library.collection_type.as_deref() == Some("movies") && toggle_word(ui, "4K", self.filter.only_4k).clicked() {
                    self.filter.only_4k = !self.filter.only_4k;
                }
                if toggle_word(ui, "As a list", self.lines).clicked() {
                    self.lines = !self.lines;
                }
                if toggle_word(ui, "Pick one for me", false).on_hover_text("Opens any one of these").clicked() && !self.chance.loading() {
                    let (library, filter) = (self.library.clone(), self.filter.clone());
                    self.chance = cx.load(move |c| c.any_child(&library, &filter));
                }
            });
        });
        if (&self.filter, self.lines) != (&before.0, before.1) {
            if self.filter.sort != before.0.sort || self.lines != before.1 {
                cx.settings.library_sort = self.filter.sort;
                cx.settings.library_lines = self.lines;
                cx.settings.save();
            }
            self.pages.clear();
            if self.filter != before.0 {
                self.total = None;
            }
            self.jump = Loader::default();
        }
    }

    /// A to Z at the right edge, to get far in a long list.
    fn letters(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let area = ui.max_rect();
        let height = (area.height() - NAV_HEIGHT - 40.0).min(27.0 * 24.0);
        if self.filter.sort != Sort::Name || !self.is_library() || self.total.is_none_or(|t| t < 60) || height < 300.0 {
            return;
        }
        let step = height / 27.0;
        let top = area.center().y + NAV_HEIGHT / 2.0 - height / 2.0;
        for (i, letter) in std::iter::once('#').chain('A'..='Z').enumerate() {
            let rect = Rect::from_min_size(pos2(area.right() - margin(area.width()) / 2.0 - 12.0, top + i as f32 * step), vec2(24.0, step));
            let response = ui.interact(rect, ui.scope_id().with(("letter", i)), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Go to {letter}")));
            let color = if response.hovered() { TEXT } else { DIM };
            if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, SURFACE_HIGH);
            }
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, Weight::Semibold.font(15.0), color);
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

    /// The films of a collection in their order, with the year in front: what to watch first is the question here.
    fn set(&mut self, ui: &mut Ui, cx: &mut Cx, count: usize) {
        let page = ui.available_width();
        let columns = if page >= 1000.0 { 2 } else { 1 };
        places(ui, "set", count, columns, 156.0, vec2(28.0, 20.0), |ui, i, place| {
            let Some(item) = self.item(cx, i) else {
                ui.painter().rect_filled(Rect::from_min_size(place.min, vec2(104.0, 156.0)), 0.0, SURFACE);
                return;
            };
            let mut entry = Entry::new(&item, vec2(104.0, 156.0));
            entry.second = facts([item.years(), runtime(&item), item.directed_by()]);
            entry.text = item.overview.clone().unwrap_or_default();
            entry.show_item(ui, cx, place, &item, false);
        });
    }

    fn table(&mut self, ui: &mut Ui, cx: &mut Cx, count: usize) {
        let page = ui.available_width();
        places(ui, "table", count, 1, 60.0, vec2(0.0, 4.0), |ui, i, place| {
            let Some(item) = self.item(cx, i) else {
                ui.painter().rect_filled(Rect::from_min_size(place.min, vec2(40.0, 60.0)), 0.0, SURFACE);
                return;
            };
            if item.is_audio() {
                let mut entry = Entry::new(&item, Vec2::ZERO);
                entry.name = facts([item.index_number.map(|n| n.to_string()).unwrap_or_default(), item.name.clone()]);
                entry.columns = vec![(80.0, clock(item.runtime_ms()))];
                entry.show_item(ui, cx, place, &item, true);
                return;
            }
            let mut entry = Entry::new(&item, vec2(40.0, 60.0));
            let rating = item.community_rating.filter(|r| *r > 0.0).map(|r| format!("{r:.1}")).unwrap_or_default();
            let length = if item.is("Series") { to_watch(&item).unwrap_or_default() } else { runtime(&item) };
            if page >= 1000.0 {
                entry.second = String::new();
                entry.columns = vec![(60.0, rating), (120.0, length), (page * 0.2, item.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", ")), (page * 0.18, item.directed_by()), (120.0, item.years())];
            } else {
                entry.second = facts([item.years(), item.directed_by()]);
                entry.columns = vec![(110.0, length)];
            }
            entry.show_item(ui, cx, place, &item, false);
        });
    }
}

impl Page for Library {
    fn refresh(&mut self, cx: &mut Cx) {
        let credits = self.lines || self.is_set();
        for (number, page) in &mut self.pages {
            let (library, filter, start) = (self.library.clone(), self.filter.clone(), number * PAGE);
            cx.reload(page, move |c| c.children(&library, &filter, start, PAGE, credits));
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        let first = self.page(cx, 0);
        if let Some(error) = first.error().cloned() {
            if trouble(ui, cx, &error) {
                self.pages.clear();
            }
            return 0.0;
        }
        let (mut shape, mut audio) = (CardShape::Poster, false);
        if let Some(list) = first.get() {
            shape = CardShape::of(&list.items);
            audio = list.items.first().is_some_and(|i| i.is_audio());
            self.total = Some(list.total_record_count.max(list.items.len()));
        }
        // Shows have landscape pictures, so that the page looks like what is on it.
        if self.library.collection_type.as_deref() == Some("tvshows") {
            shape = CardShape::Wide;
        }
        if let Some(found) = self.jump.take_ready() {
            // The order may run from Z to A.
            self.goal = Some(if self.filter.reverse { self.total.unwrap_or(0).saturating_sub(found) } else { found });
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.header(ui, cx);
            let count = self.total.unwrap_or(24);
            if self.total == Some(0) {
                if self.unfiltered() {
                    nothing(ui, "Nothing in here yet", "What is added to this library on the server shows up here.");
                } else {
                    nothing(ui, "Nothing matches", "Take away a filter to see more.");
                    ui.add_space(16.0);
                    if inside(ui, |ui| quiet_button(ui, "", "Show everything")).clicked() {
                        self.filter = Filter { sort: self.filter.sort, reverse: self.filter.reverse, ..Default::default() };
                        self.pages.clear();
                        self.total = None;
                    }
                }
                return;
            }
            let lines = audio || (self.lines && !self.is_set());
            if let Some(goal) = self.goal.take() {
                let (columns, width) = if lines { (1, 0.0) } else { measure(shape, ui.available_width(), count) };
                let step = if lines { 64.0 } else { card_size(shape, width).y + 16.0 };
                let line = goal / columns;
                let top = ui.cursor().top() + if line == 0 { -2000.0 } else { line as f32 * step - NAV_HEIGHT - 16.0 };
                ui.scroll_to_rect_animation(Rect::from_min_size(pos2(ui.cursor().left(), top), vec2(1.0, 1.0)), Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
            }
            if self.is_set() {
                self.set(ui, cx, count);
            } else if lines {
                self.table(ui, cx, count);
            } else if self.total.is_some_and(|t| t <= FEW) {
                let items: Vec<Item> = (0..count).filter_map(|i| self.item(cx, i)).collect();
                few(ui, cx, "library", shape, &items);
            } else {
                let by = self.filter.sort;
                grid(ui, "library", shape, count, |ui, i, width| match self.item(cx, i) {
                    Some(mut item) => {
                        // What the list is sorted by is worth seeing.
                        item.note = match by {
                            Sort::Rating => item.community_rating.map(|r| format!("{r:.1}")),
                            _ if item.is("Movie") && item.runtime_ms() > 0 => Some(duration(item.runtime_ms())),
                            _ => None,
                        };
                        let plays = item.playable() && !item.is("Movie");
                        show_card(ui, cx, &item, shape, width, plays);
                    }
                    None => empty_card(ui, shape, width),
                });
            }
            ui.add_space(28.0);
            follow_focus(ui);
        });
        self.letters(ui, cx);
        if let Some(Some(item)) = self.chance.take_ready() {
            cx.actions.push(Action::Open(item));
        }
        output.state.clamped_offset().y
    }
}

// ---- My List ----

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
        if let Some(error) = self.films.error().cloned() {
            if trouble(ui, cx, &error) {
                self.refresh(cx);
            }
            return 0.0;
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (Some(films), Some(shows), Some(episodes)) = (self.films.get(), self.shows.get(), self.episodes.get()) else {
                page_title(ui, "My List", "");
                wait_here(ui);
                return;
            };
            let count = films.len() + shows.len() + episodes.len();
            page_title(ui, "My List", &if count > 0 { count.to_string() } else { String::new() });
            if count == 0 {
                nothing(ui, "Nothing kept yet", "Press the plus on the page of a movie or show, or right-click it anywhere, to keep it here.");
                return;
            }
            let heading = |ui: &mut Ui, text: &str| {
                inside(ui, |ui| label(ui, text, Weight::Semibold, 26.0, TEXT, 1));
                ui.add_space(8.0);
            };
            // Alone on the page they need no heading of their own.
            let mixed = [films.is_empty(), shows.is_empty(), episodes.is_empty()].iter().filter(|e| !**e).count() > 1;
            ui.add_space(if mixed { 20.0 } else { 8.0 });
            if !films.is_empty() {
                if mixed {
                    heading(ui, "Movies");
                }
                if films.len() <= FEW {
                    few(ui, cx, "films", CardShape::Poster, films);
                } else {
                    grid(ui, "films", CardShape::Poster, films.len(), |ui, i, width| {
                        let mut item = films[i].clone();
                        item.note = Some(runtime(&item)).filter(|r| !r.is_empty());
                        show_card(ui, cx, &item, CardShape::Poster, width, false);
                    });
                }
                ui.add_space(20.0);
            }
            if !shows.is_empty() {
                if mixed {
                    heading(ui, "Shows");
                }
                if shows.len() <= FEW {
                    few(ui, cx, "shows", CardShape::Wide, shows);
                } else {
                    grid(ui, "shows", CardShape::Wide, shows.len(), |ui, i, width| show_card(ui, cx, &shows[i], CardShape::Wide, width, false));
                }
                ui.add_space(20.0);
            }
            if !episodes.is_empty() {
                if mixed {
                    heading(ui, "Episodes");
                }
                episode_entries(ui, cx, episodes);
            }
            ui.add_space(28.0);
            follow_focus(ui);
        });
        output.state.clamped_offset().y
    }
}

/// Episodes of different shows: a click plays them.
pub fn episode_entries(ui: &mut Ui, cx: &mut Cx, episodes: &[Item]) {
    let columns = if ui.available_width() >= 1000.0 { 2 } else { 1 };
    places(ui, "episodes", episodes.len(), columns, 90.0, vec2(28.0, 12.0), |ui, i, place| {
        let mut entry = Entry::new(&episodes[i], vec2(160.0, 90.0));
        entry.columns = vec![(90.0, runtime(&episodes[i]))];
        entry.show_item(ui, cx, place, &episodes[i], true);
    });
}

pub fn wait_here(ui: &mut Ui) {
    ui.add_space(20.0);
    let left = ui.cursor().left() + margin(ui.available_width());
    waiting(ui, Rect::from_min_size(pos2(left, ui.cursor().top()), vec2(120.0, 4.0)), SURFACE_HIGH, TEXT);
}

// ---- People ----

/// Someone, and what they made.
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

    fn header(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.add_space(NAV_HEIGHT + 28.0);
        let about = self.about.get().map(|a| a.clone()).unwrap_or_default();
        let page = ui.available_width();
        let side = margin(page);
        let portrait = if page >= 1000.0 { 200.0 } else { 140.0 };
        let left = ui.cursor().left() + side;
        let place = Rect::from_min_size(pos2(left, ui.cursor().top()), vec2(portrait, portrait * 1.5));
        // Many have no portrait. Then the words start where everything starts.
        let image = about.poster();
        let shift = if image.is_some() { portrait + 28.0 } else { 0.0 };
        if image.is_some() {
            face(ui, cx, image.as_ref(), place);
        }
        let (height, ()) = column(ui, left + shift, page - side * 2.0 - shift, |ui| {
            let name = headline(ui, &self.name, TEXT, ui.available_width(), 180.0);
            let (rect, response) = ui.allocate_exact_size(name.size(), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &self.name));
            ui.painter().galley(rect.min, name, TEXT);
            ui.add_space(8.0);
            let born = about.premiere_date.as_deref().and_then(date).map(|d| format!("Born {d}")).unwrap_or_default();
            let died = about.end_date.as_deref().and_then(date).map(|d| format!("Died {d}")).unwrap_or_default();
            let line = facts([born, about.production_locations.first().cloned().unwrap_or_default(), died]);
            if !line.is_empty() {
                label(ui, &line, Weight::Medium, 15.5, DIM, 2);
                ui.add_space(10.0);
            }
            if let Some(text) = about.overview.as_deref().filter(|t| !t.is_empty()) {
                ui.set_max_width(ui.available_width().min(620.0));
                reading(ui, text, if image.is_some() { 6 } else { 4 }, &mut self.more);
            }
        });
        ui.add_space(if image.is_some() { height.max(place.height()) } else { height });
        ui.add_space(32.0);
    }
}

/// A piece of text to read. When it is long, a word below opens the rest.
pub fn reading(ui: &mut Ui, text: &str, rows: usize, open: &mut bool) {
    let galley = layout(ui, text.trim(), Weight::Regular, 16.5, TEXT, ui.available_width(), if *open { 400 } else { rows });
    let long = galley.elided || *open;
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(rect.min, galley, TEXT);
    if long {
        ui.add_space(6.0);
        if link(ui, if *open { "Read less" } else { "Read more" }, 15.5, DIM).clicked() {
            *open = !*open;
        }
    }
}

impl Page for People {
    fn refresh(&mut self, cx: &mut Cx) {
        let id = self.id.clone();
        cx.reload(&mut self.items, move |c| c.person_items(&id));
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        if let Some(error) = self.items.error().cloned() {
            if trouble(ui, cx, &error) {
                self.refresh(cx);
            }
            return 0.0;
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.header(ui, cx);
            let Some(items) = self.items.get() else {
                wait_here(ui);
                return;
            };
            if items.is_empty() {
                nothing(ui, "Nothing here", "No movie or show on the server lists this person.");
                return;
            }
            // By year, and what they did in each: that is what a list of somebody's work is for.
            let columns = if ui.available_width() >= 1000.0 { 2 } else { 1 };
            places(ui, "works", items.len(), columns, 108.0, vec2(28.0, 16.0), |ui, i, place| {
                let item = &items[i];
                let mut entry = Entry::new(item, vec2(72.0, 108.0));
                let mut parts: Vec<String> = Vec::new();
                for person in item.people.iter().filter(|p| p.id == self.id) {
                    let part = person.role.clone().filter(|r| !r.is_empty()).or(person.kind.clone()).unwrap_or_default();
                    if !parts.contains(&part) {
                        parts.push(part);
                    }
                }
                entry.second = parts.join(", ");
                entry.columns = vec![(if item.is("Series") { 110.0 } else { 60.0 }, item.years())];
                entry.show_item(ui, cx, place, item, false);
            });
            ui.add_space(28.0);
            follow_focus(ui);
        });
        output.state.clamped_offset().y
    }
}

/// 4 px of paper around something that is chosen, and in its corner the sign that a click plays it. As on a card.
pub fn chosen(ui: &Ui, rect: Rect, plays: bool) {
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(4.0, TEXT), StrokeKind::Outside);
    if plays {
        let block = Rect::from_min_size(rect.left_bottom() - vec2(0.0, 40.0), Vec2::splat(40.0));
        ui.painter().rect_filled(block, 0.0, TEXT);
        ui.painter().text(block.center(), Align2::CENTER_CENTER, icon::PLAY, Weight::Icon.font(18.0), INK);
    }
}

/// Words with a paper ground when they are the current ones, dark when pointed at.
pub fn ground(ui: &Ui, rect: Rect, current: bool, response: &Response) -> (Color32, Color32) {
    if current {
        ui.painter().rect_filled(rect, 0.0, TEXT);
        (INK, INK_DIM)
    } else {
        if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, SURFACE_HIGH);
        }
        (TEXT, DIM)
    }
}
