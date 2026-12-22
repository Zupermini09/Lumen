//! Everything in a library, a collection, My List, or with one actor.

use std::collections::HashMap;

use eframe::egui::{ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{Cx, Page, loader::Loader};
use crate::jellyfin::{Filter, Item, ItemList, Sort};

const PAGE: usize = 100;

pub struct Library {
    library: Item,
    filter: Filter,
    pages: HashMap<usize, Loader<ItemList>>,
    total: Option<usize>,
    genres: Loader<Vec<String>>,
}

impl Library {
    pub fn new(cx: &mut Cx, library: Item) -> Self {
        let folder = library.clone();
        let sort = if library.is("BoxSet") { Sort::Released } else { cx.settings.library_sort };
        Self { genres: cx.load(move |c| c.genres(&folder)), library, filter: Filter { sort, ..Default::default() }, pages: HashMap::new(), total: None }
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
        let side = margin(ui.available_width());
        ui.add_space(NAV_HEIGHT + 20.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            let name = layout(ui, &self.library.name, Weight::Bold, 34.0, TEXT, ui.available_width() - side, 1);
            let (rect, _) = ui.allocate_exact_size(name.size(), Sense::hover());
            ui.painter().galley(rect.min, name, TEXT);
            if let Some(total) = self.total.filter(|t| *t > 0) {
                ui.add_space(12.0);
                let count = layout(ui, &total.to_string(), Weight::Regular, 18.0, FAINT, 100.0, 1);
                let (rect, _) = ui.allocate_exact_size(vec2(count.size().x, name_height(34.0)), Sense::hover());
                ui.painter().galley(pos2(rect.left(), rect.bottom() - count.size().y - 3.0), count, FAINT);
            }
        });
        if let Some(text) = self.library.overview.clone().filter(|t| !t.is_empty()) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.set_max_width(760.0);
                label(ui, &text, Weight::Regular, 15.0, DIM, 4);
            });
        }
        ui.add_space(16.0);
        if self.is_library() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.add_space(side);
                dropdown(ui, &format!("Sort: {}", self.filter.sort.label()), |ui| {
                    for sort in Sort::ALL {
                        if choice(ui, sort.label(), self.filter.sort == sort) {
                            self.filter.sort = sort;
                        }
                    }
                });
                if let Some(genres) = self.genres.get().filter(|g| !g.is_empty()) {
                    dropdown(ui, &self.filter.genre.clone().unwrap_or("All genres".into()), |ui| {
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
                dropdown(ui, if self.filter.unwatched { "Not watched" } else { "Everything" }, |ui| {
                    if choice(ui, "Everything", !self.filter.unwatched) {
                        self.filter.unwatched = false;
                    }
                    if choice(ui, "Not watched", self.filter.unwatched) {
                        self.filter.unwatched = true;
                    }
                });
            });
            ui.add_space(18.0);
        }
        if self.filter != before {
            if self.filter.sort != before.sort {
                cx.settings.library_sort = self.filter.sort;
                cx.settings.save();
            }
            self.pages.clear();
            self.total = None;
        }
    }
}

fn name_height(size: f32) -> f32 {
    size * 1.12
}

impl Page for Library {
    fn refresh(&mut self, cx: &mut Cx) {
        for (number, page) in &mut self.pages {
            let (library, filter, start) = (self.library.clone(), self.filter.clone(), number * PAGE);
            cx.reload(page, move |c| c.children(&library, &filter, start, PAGE));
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
        let shape = match first.get() {
            Some(list) => {
                let shape = CardShape::of(&list.items);
                self.total = Some(list.total_record_count.max(list.items.len()));
                shape
            }
            None => CardShape::Poster,
        };
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.header(ui, cx);
            let count = self.total.unwrap_or(24);
            if self.total == Some(0) {
                let (title, text) = if self.filter == (Filter { sort: self.filter.sort, ..Default::default() }) {
                    ("Nothing here yet", "Add something to this library on your server and it will show up here.")
                } else {
                    ("Nothing matches", "Try another genre, or show everything.")
                };
                message(ui, icon::FILM_STRIP, title, text, None);
                return;
            }
            let plays = shape != CardShape::Poster;
            grid(ui, shape, count, |ui, i, width| {
                let item = self.page(cx, i / PAGE).get().and_then(|list| list.items.get(i % PAGE)).cloned();
                match item {
                    Some(item) => card(ui, cx, &item, shape, width, plays && item.playable()),
                    None => empty_card(ui, shape, width),
                }
            });
        });
        output.state.clamped_offset().y
    }
}

fn empty_card(ui: &mut Ui, shape: CardShape, width: f32) {
    let (rect, _) = ui.allocate_exact_size(card_size(shape, width), Sense::hover());
    let rect = eframe::egui::Rect::from_min_size(rect.min, vec2(width, shape.height(width)));
    ui.painter().rect_filled(rect, CARD_RADIUS, SURFACE.gamma_multiply(0.6));
}

/// Cards in as many columns as fit. Only the visible ones are asked for.
pub fn grid(ui: &mut Ui, shape: CardShape, count: usize, mut add: impl FnMut(&mut Ui, usize, f32)) {
    const GAP: f32 = 18.0;
    let page = ui.available_width();
    let side = margin(page);
    let room = page - side * 2.0;
    let columns = ((room + GAP) / (card_width(shape, page) + GAP)).round().max(2.0) as usize;
    let width = (room - GAP * (columns - 1) as f32) / columns as f32;
    let size = card_size(shape, width);
    let line = size.y + 14.0;
    let lines = count.div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(vec2(page, lines as f32 * line + 30.0), Sense::hover());
    let clip = ui.clip_rect();
    let from = ((clip.top() - area.top()) / line).floor().max(0.0) as usize;
    let to = (((clip.bottom() - area.top()) / line).ceil().max(0.0) as usize).min(lines);
    for index in from * columns..(to * columns).min(count) {
        let place = pos2(area.left() + side + (index % columns) as f32 * (width + GAP), area.top() + (index / columns) as f32 * line);
        let mut child = ui.new_child(eframe::egui::UiBuilder::new().max_rect(eframe::egui::Rect::from_min_size(place, size)).id_salt(("card", index)));
        add(&mut child, index, width);
    }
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
        if films.is_empty() && shows.is_empty() && episodes.is_empty() {
            message(ui, icon::BOOKMARK_SIMPLE, "Your list is empty", "Press + on a movie or show to keep it here for later.", None);
            return 0.0;
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            page_title(ui, "My List");
            row(ui, cx, "Movies", Some(films), CardShape::Poster, false);
            row(ui, cx, "Shows", Some(shows), CardShape::Poster, false);
            row(ui, cx, "Episodes", Some(episodes), CardShape::Wide, true);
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
    items: Loader<Vec<Item>>,
}

impl People {
    pub fn new(cx: &mut Cx, id: String, name: String) -> Self {
        let mut page = Self { id, name, items: Loader::default() };
        page.refresh(cx);
        page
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
            page_title(ui, &self.name);
            match self.items.get() {
                Some(items) => grid(ui, CardShape::Poster, items.len(), |ui, i, width| card(ui, cx, &items[i], CardShape::Poster, width, false)),
                None => spinner(ui, ui.max_rect().center(), 20.0),
            }
        });
        output.state.clamped_offset().y
    }
}
