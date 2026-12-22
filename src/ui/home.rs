//! The first page: something to watch tonight, and everything that was started.

use std::time::Instant;

use eframe::egui::{Align2, Rect, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::jellyfin::Item;

pub struct Home {
    featured: Loader<Vec<Item>>,
    resume: Loader<Vec<Item>>,
    next: Loader<Vec<Item>>,
    latest: Vec<(Item, Loader<Vec<Item>>)>,
    shown: usize,
    before: Option<usize>,
    since: Instant,
}

impl Home {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            featured: cx.load(|c| c.featured()),
            resume: cx.load(|c| c.continue_watching()),
            next: cx.load(|c| c.next_up()),
            latest: Vec::new(),
            shown: 0,
            before: None,
            since: Instant::now(),
        }
    }

    fn turn_to(&mut self, index: usize) {
        if index != self.shown {
            self.before = Some(self.shown);
            self.shown = index;
        }
        self.since = Instant::now();
    }

    fn hero(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let height = (ui.ctx().content_rect().height() * 0.64).clamp(430.0, 760.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        // First what the viewer is in the middle of, then things they have not seen.
        let mut items: Vec<Item> = self.resume.get().and_then(|r| r.first().cloned()).into_iter().collect();
        items.extend(self.featured.get().map(|i| i.clone()).unwrap_or_default());
        items.truncate(6);
        if self.resume.loading() && self.resume.get().is_none() {
            items.clear();
        }
        let Some(item) = items.get(self.shown.min(items.len().saturating_sub(1))) else {
            if self.featured.loading() || self.resume.loading() {
                spinner(ui, rect.center(), 20.0);
            }
            return;
        };
        let age = self.since.elapsed().as_secs_f32();
        let fade = if self.before.is_some() { (age / 0.9).min(1.0) } else { 1.0 };
        if let Some(previous) = self.before.and_then(|i| items.get(i)) {
            backdrop(ui, cx, rect, previous.backdrop().as_ref(), 1.0);
        }
        backdrop(ui, cx, rect, item.backdrop().as_ref(), fade);
        backdrop_shade(ui, rect);
        if fade < 1.0 {
            ui.ctx().request_repaint();
        }

        let side = margin(rect.width());
        let left = rect.left() + side;
        let width = (rect.width() * 0.42).clamp(340.0, 620.0);
        let overview = layout(ui, item.overview.as_deref().unwrap_or(""), Weight::Regular, 15.5, white(0.86), width, 3);
        let mut y = rect.bottom() - 76.0 - 44.0;
        let resume = item.progress().is_some();
        if resume {
            y -= 24.0;
            progress_line(ui, item, pos2(left, y + 58.0));
        }
        at(ui, Rect::from_min_size(pos2(left, y), vec2(width + 200.0, 44.0)), |ui| {
            let verb = match (resume, item.episode_code()) {
                (true, Some(code)) => format!("Resume {code}"),
                (true, None) => "Resume".into(),
                _ => "Play".to_owned(),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if primary_button(ui, icon::PLAY, &verb).clicked() {
                    cx.actions.push(Action::Play(item.clone(), None));
                }
                if quiet_button(ui, "", "Details").clicked() {
                    cx.actions.push(Action::Open(item.clone()));
                }
            });
        });
        y -= 22.0 + overview.size().y;
        ui.painter().galley(pos2(left, y), overview, TEXT);
        y -= 32.0;
        at(ui, Rect::from_min_size(pos2(left, y), vec2(width + 200.0, 22.0)), |ui| meta_line(ui, item, white(0.86)));
        y -= 18.0;
        if item.is("Episode") {
            let name = layout(ui, &item.subtitle(), Weight::Semibold, 18.0, TEXT, width, 1);
            y -= name.size().y;
            ui.painter().galley(pos2(left, y), name, TEXT);
            y -= 10.0;
        }
        title_art(ui, cx, item, item.headline(), pos2(left, y), vec2(width * 0.85, (height * 0.24).min(170.0).min(y - rect.top() - NAV_HEIGHT - 6.0).max(20.0)), 54.0);

        // Which of the suggestions this is.
        if items.len() > 1 {
            let mut chosen = None;
            for i in 0..items.len() {
                let center = pos2(rect.right() - side - (items.len() - 1 - i) as f32 * 18.0 - 6.0, rect.bottom() - 98.0);
                let dot = ui.interact(Rect::from_center_size(center, Vec2::splat(18.0)), ui.scope_id().with(("dot", i)), Sense::click());
                let on = i == self.shown;
                ui.painter().circle_filled(center, 3.0, white(if on { 1.0 } else if dot.hovered() { 0.7 } else { 0.32 }));
                if dot.clicked() {
                    chosen = Some(i);
                }
            }
            if let Some(i) = chosen {
                self.turn_to(i);
            }
        }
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
        let output = eframe::egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let empty = self.featured.get().is_some_and(|f| f.is_empty()) && self.resume.get().is_some_and(|r| r.is_empty());
            if empty {
                ui.add_space(NAV_HEIGHT + 24.0);
            } else {
                self.hero(ui, cx);
                // The first row looks out from under the picture.
                ui.add_space(-44.0);
            }
            row(ui, cx, "Continue Watching", self.resume.get().map(|v| v.as_slice()), CardShape::Wide, true);
            if let Some(items) = self.next.get() {
                row(ui, cx, "Next Up", Some(items), CardShape::Wide, true);
            }
            for (library, latest) in &mut self.latest {
                let title = format!("New in {}", library.name);
                let items = latest.get().map(|v| v.as_slice());
                let shape = items.map_or(CardShape::Poster, |i| if i.first().is_some_and(|i| i.is("Episode")) { CardShape::Poster } else { CardShape::of(i) });
                row(ui, cx, &title, items, shape, false);
            }
            if empty && self.latest.is_empty() && !cx.libraries.is_empty() {
                ui.painter().text(ui.max_rect().center(), Align2::CENTER_CENTER, "Nothing here yet", Weight::Medium.font(18.0), DIM);
            }
            ui.add_space(30.0);
        });
        output.state.clamped_offset().y
    }
}
