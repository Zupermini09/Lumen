//! The first page: what was started, what is new, and what fits in the evening.

use std::collections::HashSet;

use eframe::egui::{self, CursorIcon, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use super::library::*;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::jellyfin::Item;

pub struct Home {
    resume: Loader<Vec<Item>>,
    next: Loader<Vec<Item>>,
    latest: Vec<(Item, Loader<Vec<Item>>)>,
    unseen: Loader<Vec<Item>>,
    /// Whose picture is up while the pointer is on its name.
    pointed: Option<String>,
}

/// When something that long would be over, by the clock on the wall.
pub fn ends(ms: i64) -> String {
    let end = chrono::Local::now() + chrono::Duration::milliseconds(ms);
    format!("Ends at {}", end.format("%H:%M"))
}

/// What is left of something started, or that it is the next one of its show.
fn remaining(item: &Item) -> String {
    match item.progress() {
        Some(_) if item.runtime_ms() > 0 => format!("{} left", duration(item.runtime_ms() - item.resume_ms())),
        _ => runtime(item),
    }
}

impl Home {
    pub fn new(cx: &mut Cx) -> Self {
        Self { resume: cx.load(|c| c.continue_watching()), next: cx.load(|c| c.next_up()), latest: Vec::new(), unseen: cx.load(|c| c.unseen_films()), pointed: None }
    }

    /// Everything that is under way, the last one first: half-watched things, then the next episodes of shows.
    fn started(&mut self) -> Vec<Item> {
        let mut list: Vec<Item> = self.resume.get().map(|r| r.clone()).unwrap_or_default();
        let shows: HashSet<String> = list.iter().filter_map(|i| i.series_id.clone()).collect();
        let next = self.next.get().map(|n| n.clone()).unwrap_or_default();
        list.extend(next.into_iter().filter(|e| e.series_id.as_ref().is_none_or(|s| !shows.contains(s))));
        list
    }

    /// The last thing that was started, large, with the others by name next to it. Returns them if there are too many for that.
    fn top(&mut self, ui: &mut Ui, cx: &mut Cx, mut started: Vec<Item>) -> Vec<Item> {
        // Nothing under way: the newest film or show there is.
        let fresh = started.is_empty();
        if fresh {
            started.extend(self.latest.iter_mut().find_map(|(_, l)| l.get().and_then(|l| l.first().cloned())));
        }
        let page = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 10.0));
        let Some(lead) = started.first().cloned() else {
            let place = opening_with(ui, page, true);
            if self.resume.loading() || self.latest.iter().any(|(_, l)| l.loading()) || cx.libraries.is_empty() {
                ui.painter().rect_filled(place.picture, 0.0, SURFACE);
                waiting(ui, Rect::from_min_size(place.words.min, vec2(120.0, 4.0)), SURFACE_HIGH, TEXT);
            }
            ui.add_space(place.picture.bottom() - page.top());
            return Vec::new();
        };
        let art = |item: &Item| item.backdrop().or_else(|| item.wide()).or_else(|| item.poster());
        let mut place = opening_with(ui, page, started.iter().any(|i| art(i).is_some()));
        if place.words.right() <= place.picture.left() {
            // The first row of cards below has to be whole, or the page looks cut off.
            let window = ui.ctx().content_rect().height() - NAV_HEIGHT;
            let row = card_size(CardShape::Poster, measure(CardShape::Poster, page.width(), 100).1).y + 88.0;
            let bottom = place.picture.top() + (window - row).max(window * 0.45);
            place.picture.max.y = place.picture.bottom().min(bottom);
        }
        let mut words = place.words;
        let next_to = words.right() <= place.picture.left();
        if next_to {
            words.max.y = place.picture.bottom();
        }
        ui.painter().rect_filled(place.picture, 0.0, SURFACE);
        let up = self.pointed.as_ref().and_then(|id| started.iter().find(|i| i.id == *id)).unwrap_or(&lead);
        backdrop(ui, cx, place.picture, art(up).as_ref(), 1.0);
        let on_picture = ui.interact(place.picture, ui.scope_id().with("picture"), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
        on_picture.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Details of {}", lead.headline())));
        if on_picture.clicked() {
            cx.actions.push(Action::Open(lead.clone()));
        }

        const LINE: f32 = 36.0;
        // A few stand next to the picture by name. More than there is room for get a row of pictures below instead.
        let all = &started[1..];
        let fit = if next_to { ((words.height() - 244.0) / LINE).clamp(0.0, 4.0) as usize } else { 4 };
        let rest = if all.len() <= fit { all } else { &[] };
        let mut pointed = None;
        let bottom = beside(ui, &place, &lead.id, |ui| {
            let many = rest.len() as f32;
            let room = if next_to { words.height() - 170.0 - if rest.is_empty() { 0.0 } else { 58.0 + many * LINE } } else { (ui.ctx().content_rect().height() * 0.25).min(120.0) };
            let name = headline(ui, lead.headline(), TEXT, words.width(), room.max(if next_to { 80.0 } else { 50.0 }));
            let (rect, response) = ui.allocate_exact_size(name.size(), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, lead.headline()));
            ui.painter().galley(rect.min, name, TEXT);
            ui.add_space(10.0);
            if let Some(code) = lead.episode_code() {
                label(ui, &facts([code, lead.name.clone()]), Weight::Semibold, 19.0, TEXT, 1);
                ui.add_space(4.0);
            }
            let left = if lead.runtime_ms() > 0 { ends(lead.runtime_ms() - lead.resume_ms()) } else { String::new() };
            label(ui, &facts([if fresh { lead.years() } else { String::new() }, remaining(&lead), left]), Weight::Medium, 15.5, DIM, 1);
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if primary_button(ui, icon::PLAY, if lead.progress().is_some() { "Resume" } else { "Play" }).clicked() {
                    cx.actions.push(Action::Play(lead.clone(), None));
                }
                if quiet_button(ui, "", "Details").clicked() {
                    cx.actions.push(Action::Open(lead.clone()));
                }
            });
            if rest.is_empty() {
                return;
            }
            ui.add_space(26.0);
            label(ui, "Also started", Weight::Medium, 15.5, DIM, 1);
            ui.add_space(4.0);
            for item in rest {
                let (rect, response) = ui.push_id(&item.id, |ui| ui.allocate_exact_size(vec2(words.width(), LINE), Sense::click())).inner;
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Resume {} {}", item.headline(), item.subtitle())));
                let ground = Rect::from_min_max(rect.min - vec2(10.0, 0.0), rect.max);
                let (color, dim) = menu_ground(ui, &response, ground);
                if response.hovered() || response.has_focus() {
                    pointed = Some(item.id.clone());
                }
                let end = facts([item.episode_code().unwrap_or_default(), remaining(item)]);
                let end = layout(ui, &end, Weight::Regular, 14.5, dim, 200.0, 1);
                let name = layout(ui, item.headline(), Weight::Semibold, 18.0, color, rect.width() - end.size().x - 26.0, 1);
                ui.painter().galley(pos2(rect.left(), rect.center().y - name.size().y / 2.0), name, color);
                ui.painter().galley(pos2(rect.right() - 10.0 - end.size().x, rect.center().y - end.size().y / 2.0), end, dim);
                if response.clicked() {
                    cx.actions.push(Action::Play(item.clone(), None));
                }
                response.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| item_menu(ui, cx, item));
            }
        });
        if self.pointed != pointed {
            self.pointed = pointed;
            ui.ctx().request_repaint();
        }
        ui.add_space(bottom - page.top());
        if rest.is_empty() { all.to_vec() } else { Vec::new() }
    }

    /// Films nobody here has seen, by how long they take.
    fn by_length(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(films) = self.unseen.get() else { return };
        const MINUTE: i64 = 60_000;
        let groups = [("Under an hour and a half", 1, 90), ("Up to two hours", 90, 120), ("Longer", 120, i64::MAX / MINUTE)];
        let mut groups: Vec<(&str, Vec<&Item>)> = groups
            .iter()
            .map(|(name, from, to)| (*name, films.iter().filter(|f| f.progress().is_none() && (from * MINUTE..to * MINUTE).contains(&f.runtime_ms())).collect()))
            .filter(|(_, list): &(_, Vec<_>)| !list.is_empty())
            .collect();
        if groups.is_empty() {
            return;
        }
        for (_, list) in &mut groups {
            list.truncate(5);
            list.sort_by_key(|f| f.runtime_ms());
        }
        inside(ui, |ui| label(ui, "Not watched yet, by length", Weight::Semibold, 26.0, TEXT, 1));
        ui.add_space(8.0);
        let page = ui.available_width();
        let side = margin(page);
        // Next to each other where there is room, otherwise below each other.
        let columns = if page >= 1000.0 { groups.len() } else { 1 };
        let width = ((page - side * 2.0 - 28.0 * (columns - 1) as f32) / columns as f32).min(620.0);
        let start = ui.cursor().left() + side;
        let mut tallest: f32 = 0.0;
        for (i, (name, list)) in groups.iter().enumerate() {
            let left = start + if columns > 1 { i as f32 * (width + 28.0) } else { 0.0 };
            let (height, ()) = column(ui, left, width, |ui| {
                label(ui, name, Weight::Medium, 15.5, DIM, 1);
                ui.add_space(8.0);
                for film in list {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 84.0), Sense::hover());
                    let mut entry = Entry::new(film, vec2(56.0, 84.0));
                    entry.second = facts([film.years(), film.directed_by()]);
                    entry.columns = vec![(92.0, runtime(film))];
                    ui.push_id(&film.id, |ui| entry.show_item(ui, cx, rect, film, false));
                    ui.add_space(8.0);
                }
            });
            if columns == 1 {
                ui.add_space(height + 12.0);
            }
            tallest = tallest.max(height);
        }
        ui.add_space(if columns > 1 { tallest } else { 0.0 } + 28.0);
    }
}

impl Page for Home {
    fn refresh(&mut self, cx: &mut Cx) {
        cx.reload(&mut self.resume, |c| c.continue_watching());
        cx.reload(&mut self.next, |c| c.next_up());
        for (library, latest) in &mut self.latest {
            let id = library.id.clone();
            cx.reload(latest, move |c| c.latest(&id));
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        if self.latest.is_empty() && !cx.libraries.is_empty() {
            self.latest = cx
                .libraries
                .clone()
                .into_iter()
                .filter(|l| !matches!(l.collection_type.as_deref(), Some("boxsets" | "playlists" | "livetv")))
                .map(|library| {
                    let id = library.id.clone();
                    let latest = cx.load(move |c| c.latest(&id));
                    (library, latest)
                })
                .collect();
        }
        if let Some(error) = self.resume.error().cloned() {
            if trouble(ui, cx, &error) {
                *self = Self::new(cx);
            }
            return 0.0;
        }
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let started = self.started();
            let bare = started.is_empty() && !self.latest.is_empty() && self.latest.iter_mut().all(|(_, l)| l.get().is_some_and(|l| l.is_empty()));
            if bare {
                page_title(ui, "Nothing here yet", "");
                nothing(ui, "The libraries are empty", "What is added on the server shows up here.");
                return;
            }
            let rest = self.top(ui, cx, started);
            ui.add_space(36.0);
            shelf(ui, cx, "Also started", Some(&rest), CardShape::Wide, true);
            let mut shown = false;
            for i in 0..self.latest.len() {
                let (library, latest) = &mut self.latest[i];
                let shows = library.collection_type.as_deref() == Some("tvshows");
                let title = format!("New in {}", library.name);
                let items = latest.get().map(|v| v.as_slice());
                let shape = if shows { CardShape::Wide } else { items.map_or(CardShape::Poster, CardShape::of) };
                shelf(ui, cx, &title, items, shape, false);
                // Between the first shelf and the next, so that not one row of pictures follows the other.
                if !shown {
                    shown = true;
                    self.by_length(ui, cx);
                }
            }
            ui.add_space(12.0);
            follow_focus(ui);
        });
        output.state.clamped_offset().y
    }
}
