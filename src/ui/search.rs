//! Search as you type.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Rect, ScrollArea, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::library::grid;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader, soon};
use crate::jellyfin::Item;

struct Found {
    titles: Vec<Item>,
    episodes: Vec<Item>,
}

pub struct Search {
    text: String,
    typed: Instant,
    asked: String,
    found: Loader<Found>,
    focused: bool,
    genres: Loader<Vec<String>>,
}

impl Search {
    pub fn new(cx: &mut Cx) -> Self {
        Self { text: String::new(), typed: Instant::now(), asked: String::new(), found: Loader::default(), focused: false, genres: cx.load(|c| c.all_genres()) }
    }

    fn ask(&mut self, cx: &mut Cx) {
        self.asked = self.text.trim().to_owned();
        let term = self.asked.clone();
        cx.reload(&mut self.found, move |c| {
            Ok(Found { titles: c.search(&term, "Movie,Series,BoxSet,MusicAlbum,Video,MusicVideo", 60)?, episodes: c.search(&term, "Episode", 20)? })
        });
    }

    /// Before anything is typed: a way in for those who do not know what they want.
    fn browse(&mut self, ui: &mut Ui, cx: &mut Cx, side: f32) {
        let Some(genres) = self.genres.get().filter(|g| !g.is_empty()) else { return };
        const COLUMN: f32 = 230.0;
        const LINE: f32 = 40.0;
        let columns = (((ui.available_width() - side * 2.0) / COLUMN) as usize).clamp(1, 5);
        let lines = genres.len().div_ceil(columns);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), lines as f32 * LINE + 30.0), Sense::hover());
        for (i, genre) in genres.iter().enumerate() {
            // Down first, as in an index.
            let corner = pos2(area.left() + side + (i / lines) as f32 * COLUMN, area.top() + (i % lines) as f32 * LINE);
            let place = Rect::from_min_size(corner, vec2(COLUMN - 16.0, LINE));
            if at(ui, place, |ui| link(ui, genre, 19.0, DIM)).clicked() {
                cx.actions.push(Action::Open(Item { name: genre.clone(), kind: "Genre".into(), is_folder: true, ..Default::default() }));
            }
        }
    }
}

impl Page for Search {
    fn refresh(&mut self, cx: &mut Cx) {
        if !self.asked.is_empty() {
            self.ask(cx);
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let side = margin(ui.available_width());
            ui.add_space(NAV_HEIGHT + 20.0);
            let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let line = Rect::from_min_size(pos2(space.left() + side, space.top()), vec2((space.width() - side * 2.0).min(760.0), 52.0));
            ui.painter().text(line.left_center(), Align2::LEFT_CENTER, icon::MAGNIFYING_GLASS, Weight::Line.font(24.0), DIM);
            ui.painter().hline(line.x_range(), line.bottom(), Stroke::new(1.0, white(0.15)));
            let font = Weight::Semibold.font(26.0);
            let inner = Rect::from_min_max(pos2(line.left() + 38.0, line.top()), pos2(line.right() - 44.0, line.bottom()));
            let edit = egui::TextEdit::singleline(&mut self.text)
                .hint_text(egui::RichText::new("Movies, shows and episodes").font(font.clone()).color(FAINT))
                .font(font)
                .margin(egui::Margin::ZERO)
                .align(Align2::LEFT_CENTER)
                .desired_width(inner.width())
                .frame(egui::Frame::NONE);
            let field = ui.put(inner, edit);
            if !self.focused {
                field.request_focus();
                self.focused = true;
            }
            if field.changed() {
                self.typed = Instant::now();
            }
            let clear = Rect::from_center_size(line.right_center() - vec2(16.0, 0.0), Vec2::splat(32.0));
            if !self.text.is_empty() && at(ui, clear, |ui| icon_button(ui, icon::X, 32.0, "Clear", false, false)).clicked() {
                self.text.clear();
                field.request_focus();
            }
            ui.add_space(26.0);
            let term = self.text.trim();
            if term != self.asked {
                if term.is_empty() {
                    self.asked.clear();
                    self.found = Loader::default();
                } else if self.typed.elapsed() > Duration::from_millis(280) {
                    self.ask(cx);
                } else {
                    soon(ui, 100);
                }
            }
            if self.asked.is_empty() {
                self.browse(ui, cx, side);
                return;
            }
            if let Some(error) = self.found.error().cloned() {
                if trouble(ui, cx, &error) {
                    self.ask(cx);
                }
                return;
            }
            let loading = self.found.loading();
            match self.found.get() {
                Some(found) if found.titles.is_empty() && found.episodes.is_empty() && !loading => {
                    message(ui, "Nothing found", &format!("Your server has nothing called \"{}\".", self.asked), None);
                }
                Some(found) => {
                    if !found.titles.is_empty() {
                        section_title(ui, "Movies and shows");
                        ui.add_space(12.0);
                        grid(ui, CardShape::Poster, found.titles.len(), |ui, i, width| card(ui, cx, &found.titles[i], CardShape::Poster, width, false));
                    }
                    row(ui, cx, "Episodes", Some(&found.episodes), CardShape::Wide, false);
                }
                None => spinner(ui, ui.max_rect().center_top() + vec2(0.0, 260.0), 20.0),
            }
        });
        output.state.clamped_offset().y
    }
}
