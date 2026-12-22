//! Search as you type.

use std::time::{Duration, Instant};

use eframe::egui::{ScrollArea, Ui};
use egui_phosphor::regular as icon;

use super::library::grid;
use super::theme::*;
use super::widgets::*;
use super::{Cx, Page, loader::Loader, soon};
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
}

impl Search {
    pub fn new() -> Self {
        Self { text: String::new(), typed: Instant::now(), asked: String::new(), found: Loader::default(), focused: false }
    }

    fn ask(&mut self, cx: &mut Cx) {
        self.asked = self.text.trim().to_owned();
        let term = self.asked.clone();
        cx.reload(&mut self.found, move |c| {
            Ok(Found { titles: c.search(&term, "Movie,Series,BoxSet,MusicAlbum,Video,MusicVideo", 60)?, episodes: c.search(&term, "Episode", 20)? })
        });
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
            ui.horizontal(|ui| {
                ui.add_space(side);
                let width = (ui.available_width() - side).min(720.0);
                let edit = eframe::egui::TextEdit::singleline(&mut self.text)
                    .hint_text(eframe::egui::RichText::new("Movies, shows and episodes").color(FAINT))
                    .font(Weight::Semibold.font(30.0))
                    .margin(eframe::egui::Margin::symmetric(0, 6))
                    .desired_width(width)
                    .frame(eframe::egui::Frame::NONE);
                let field = ui.add(edit);
                if !self.focused {
                    field.request_focus();
                    self.focused = true;
                }
                if field.changed() {
                    self.typed = Instant::now();
                }
            });
            ui.add_space(18.0);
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
                    message(ui, icon::MAGNIFYING_GLASS, "Nothing found", &format!("Your server has nothing called \"{}\".", self.asked), None);
                }
                Some(found) => {
                    if !found.titles.is_empty() {
                        grid(ui, CardShape::Poster, found.titles.len(), |ui, i, width| card(ui, cx, &found.titles[i], CardShape::Poster, width, false));
                    }
                    row(ui, cx, "Episodes", Some(&found.episodes), CardShape::Wide, false);
                }
                None => spinner(ui, ui.max_rect().center_top() + eframe::egui::vec2(0.0, 260.0), 20.0),
            }
        });
        output.state.clamped_offset().y
    }
}
