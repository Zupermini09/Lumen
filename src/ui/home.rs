//! The front page: one title fills the window, the shelf below it says which.

use std::time::Instant;

use eframe::egui::{self, Align2, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind, Ui, epaint::Shadow, pos2, vec2};
use egui_phosphor::regular as icon;

use super::images::width_step;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::jellyfin::Item;

/// How long the pointer has to rest on a title before the page turns to it.
const REST: f32 = 0.12;
const TURN: f32 = 0.45;

pub struct Home {
    featured: Loader<Vec<Item>>,
    resume: Loader<Vec<Item>>,
    next: Loader<Vec<Item>>,
    latest: Vec<(Item, Loader<Vec<Item>>)>,
    /// What the page is about, by id.
    shown: Option<String>,
    /// The pictures across the window: this one, and the one it takes over from.
    art: Option<String>,
    before: Option<String>,
    turned: Instant,
    /// What the pointer rests on, and since when.
    resting: Option<(String, Instant)>,
}

/// What was started, what comes next, then things not seen yet.
fn shelf(sources: [Option<&Vec<Item>>; 3]) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for item in sources.into_iter().flatten().flatten() {
        let show = |i: &Item| i.series_id.clone().unwrap_or_else(|| i.id.clone());
        if !items.iter().any(|i| show(i) == show(item)) {
            items.push(item.clone());
        }
    }
    items
}

impl Home {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            featured: cx.load(|c| c.featured()),
            resume: cx.load(|c| c.continue_watching()),
            next: cx.load(|c| c.next_up()),
            latest: Vec::new(),
            shown: None,
            art: None,
            before: None,
            turned: Instant::now(),
            resting: None,
        }
    }

    /// The picture across the window. It changes once the new one has arrived, never to black.
    fn paint_art(&mut self, ui: &Ui, cx: &mut Cx, area: Rect, item: Option<&Item>, scrolled: f32) {
        let width = width_step(area.width() * ui.ctx().pixels_per_point()).min(2160);
        let wanted = item.and_then(|i| i.backdrop().or_else(|| i.wide())).map(|image| cx.client.image_url(&image, width));
        if let Some(url) = wanted.filter(|url| self.art.as_ref() != Some(url))
            && cx.images.get(&url).is_some()
        {
            self.before = self.art.replace(url);
            self.turned = Instant::now();
        }
        let turn = (self.turned.elapsed().as_secs_f32() / TURN).min(1.0);
        let turn = turn * turn * (3.0 - 2.0 * turn);
        if turn < 1.0 && self.art.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.before = None;
        }
        let layers: Vec<(String, f32)> = self.before.iter().map(|b| (b.clone(), 1.0)).chain(self.art.iter().map(|a| (a.clone(), turn))).collect();
        for (url, alpha) in &layers {
            picture_url(ui, cx, url, area, 0.0, 0.2, *alpha);
        }
        // Further down the page it goes out of focus and makes room for the rows.
        if scrolled > 0.0 {
            for (url, alpha) in &layers {
                soft_picture(ui, &cx.images, url, area, area, 0.0, alpha * scrolled);
            }
            ui.painter().rect_filled(area, 0.0, black(0.5 * scrolled));
        }
        let left = Rect::from_min_size(area.min, vec2(area.width() * 0.68, area.height()));
        gradient(ui.painter(), left, black(0.72), black(0.0), true);
        let bottom = Rect::from_min_max(pos2(area.left(), area.top() + area.height() * 0.4), area.max);
        gradient(ui.painter(), bottom, black(0.0), black(0.84), false);
        gradient(ui.painter(), Rect::from_min_size(area.min, vec2(area.width(), 130.0)), black(0.32), black(0.0), false);
        // Kept for the sign-in page.
        if let (Some(url), Some(server)) = (&self.art, &mut cx.settings.server)
            && server.picture.as_ref() != Some(url)
        {
            server.picture = Some(url.clone());
        }
        cx.behind = Some(Behind { rect: area, layers });
    }

    /// Name, facts and buttons of what is shown, ending at the bottom of `rect`.
    fn about(&self, ui: &mut Ui, cx: &mut Cx, rect: Rect, item: &Item) {
        let left = rect.left() + margin(rect.width());
        let width = (rect.width() * 0.40).clamp(320.0, 560.0).min(rect.width() - margin(rect.width()) * 2.0);
        let mut y = rect.bottom() - 48.0;
        at(ui, Rect::from_min_size(pos2(left, y), vec2(width + 200.0, 48.0)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let verb = if item.progress().is_some() { "Resume" } else { "Play" };
                let text = item.episode_code().map_or(verb.to_owned(), |code| format!("{verb} {code}"));
                if primary_button(ui, icon::PLAY, &text).clicked() {
                    cx.actions.push(Action::Play(item.clone(), None));
                }
                if glass_button(ui, &cx.images, cx.behind.as_ref(), icon::INFO, 44.0, "Details", false).clicked() {
                    cx.actions.push(Action::Open(item.clone()));
                }
            });
        });
        let room = rect.height();
        if room > 330.0 {
            let overview = layout(ui, item.overview.as_deref().unwrap_or(""), Weight::Regular, 15.5, white(0.88), width, 3);
            y -= 16.0 + overview.size().y;
            ui.painter().galley(pos2(left, y), overview, TEXT);
        }
        if item.is("Episode") && room > 250.0 {
            let name = layout(ui, &item.name, Weight::Semibold, 17.0, TEXT, width, 1);
            y -= 6.0 + name.size().y;
            ui.painter().galley(pos2(left, y), name, TEXT);
        }
        if room > 200.0 {
            y -= 32.0;
            at(ui, Rect::from_min_size(pos2(left, y), vec2(width + 200.0, 22.0)), |ui| meta_line(ui, item, white(0.86)));
        }
        let max = vec2(width * 0.85, (room * 0.34).min(160.0).min(y - rect.top() - 18.0).max(20.0));
        title_art(ui, cx, item, item.headline(), pos2(left, y - 18.0), max, 50.0);
    }

    fn up_next(&mut self, ui: &mut Ui, cx: &mut Cx, items: &[Item], width: f32) {
        section_title(ui, "Up Next");
        ui.add_space(6.0);
        let picture = CardShape::Wide.height(width);
        let size = vec2(width, picture + 58.0);
        let keyboard = ui.memory(|m| m.focused().is_none()) && !egui::Popup::is_any_open(ui.ctx());
        let step = ui.input(|i| i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32);
        let current = items.iter().position(|i| Some(&i.id) == self.shown.as_ref()).unwrap_or(0);
        // From here the arrow that was pressed moves on by itself.
        let jump = (keyboard && step != 0).then_some(current);
        let mut over = None;
        strip(ui, "Up Next", items.len(), size, |ui, i| {
            let item = &items[i];
            let (space, response) = ui.allocate_exact_size(size, Sense::click());
            if jump == Some(i) {
                response.request_focus();
            }
            if response.gained_focus() || jump == Some(i) {
                ui.scroll_to_rect(space.expand2(vec2(margin(ui.ctx().content_rect().width()), 0.0)), None);
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", item.headline(), item.subtitle())));
            if response.has_focus() {
                over = Some((item.id.clone(), true));
            } else if response.hovered() {
                over = Some((item.id.clone(), false));
            }
            if !ui.is_rect_visible(space) {
                return;
            }
            let on = i == current;
            let lift = ui.ctx().animate_bool_with_time_and_easing(response.id.with("lift"), on, 0.22, egui::emath::easing::cubic_out);
            let rest = Rect::from_min_size(space.min, vec2(width, picture));
            let rect = rest.expand2(rest.size() * 0.03 * lift);
            ui.painter().add(Shadow { offset: [0, 10], blur: 30, spread: 0, color: black(0.25 + 0.35 * lift) }.as_shape(rect, CARD_RADIUS));
            ui.painter().rect_filled(rect, CARD_RADIUS, SURFACE);
            let image = item.wide().or_else(|| item.poster());
            if !super::widgets::picture(ui, cx, image.as_ref(), rect, CARD_RADIUS, 0.2, 1.0) && image.is_none() {
                let name = layout(ui, item.headline(), Weight::Semibold, 15.0, DIM, width - 24.0, 3);
                ui.painter().galley(rect.center() - name.size() / 2.0, name, DIM);
            }
            if let Some(progress) = item.progress() {
                let bar = Rect::from_min_size(pos2(rect.left() + 14.0, rect.bottom() - 16.0), vec2(rect.width() - 28.0, 4.0));
                ui.painter().rect_filled(bar.expand(3.0), 5.0, black(0.38));
                progress_bar(ui.painter(), bar, progress);
            }
            ui.painter().rect_stroke(rect, CARD_RADIUS, Stroke::new(1.0 + 2.0 * lift, white(0.10 + 0.88 * lift)), StrokeKind::Outside);
            let title = layout(ui, item.headline(), Weight::Medium, 14.5, white(0.80 + 0.20 * lift), width, 1);
            let line = match item.progress() {
                Some(_) => {
                    let left = format!("{} left", duration(item.runtime_ms() - item.resume_ms()));
                    item.episode_code().map_or(left.clone(), |code| format!("{code}, {left}"))
                }
                None => item.subtitle(),
            };
            let line = layout(ui, &line, Weight::Regular, 13.0, white(0.62), width, 1);
            let below = rest.bottom() + 14.0;
            ui.painter().galley(pos2(space.left(), below + title.size().y), line, DIM);
            ui.painter().galley(pos2(space.left(), below), title, TEXT);
            if response.clicked() {
                // Something started goes on; something new is looked at first.
                let goes_on = item.is("Episode") || item.progress().is_some();
                cx.actions.push(if goes_on { Action::Play(item.clone(), None) } else { Action::Open(item.clone()) });
            }
            response.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| item_menu(ui, cx, item));
        });
        match over {
            Some((id, true)) => {
                self.shown = Some(id);
                self.resting = None;
            }
            Some((id, false)) if Some(&id) != self.shown.as_ref() => match &self.resting {
                Some((resting, since)) if *resting == id => {
                    if since.elapsed().as_secs_f32() > REST {
                        self.shown = Some(id);
                        self.resting = None;
                    }
                    ui.ctx().request_repaint();
                }
                _ => {
                    self.resting = Some((id, Instant::now()));
                    ui.ctx().request_repaint();
                }
            },
            _ => self.resting = None,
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
        let area = ui.max_rect();
        let waiting = self.resume.get().is_none() || (self.next.get().is_none() && self.next.error().is_none());
        let items = if waiting { Vec::new() } else { shelf([self.resume.get().map(|v| &*v), self.next.get().map(|v| &*v), self.featured.get().map(|v| &*v)]) };
        let item = items.iter().find(|i| Some(&i.id) == self.shown.as_ref()).or(items.first()).cloned();
        self.shown = item.as_ref().map(|i| i.id.clone());
        let place = ui.scope_id().with("scrolled");
        let scrolled: f32 = ui.data(|d| d.get_temp(place)).unwrap_or(0.0);
        self.paint_art(ui, cx, area, item.as_ref(), (scrolled / (area.height() * 0.45)).clamp(0.0, 1.0));

        let output = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if items.is_empty() {
                if waiting || self.featured.loading() {
                    spinner(ui, area.center(), 18.0);
                    ui.add_space(area.height());
                } else {
                    ui.add_space(NAV_HEIGHT + 24.0);
                }
            } else {
                // The shelf sits at the bottom of the window, with a glimpse of more below.
                let width = (area.width() * 0.2).clamp(200.0, 380.0).min(area.height() * 0.36);
                let shelf = CardShape::Wide.height(width) + 58.0 + 16.0 + 36.0 + 26.0;
                let (above, _) = ui.allocate_exact_size(vec2(ui.available_width(), (area.height() - shelf).max(260.0)), Sense::hover());
                if let Some(item) = &item {
                    let about = Rect::from_min_max(pos2(above.left(), above.top() + NAV_HEIGHT), above.max - vec2(0.0, 26.0));
                    self.about(ui, cx, about, item);
                }
                self.up_next(ui, cx, &items, width);
                ui.add_space(40.0);
            }
            for (library, latest) in &mut self.latest {
                let title = format!("New in {}", library.name);
                let items = latest.get().map(|v| v.as_slice());
                let shape = items.map_or(CardShape::Poster, |i| if i.first().is_some_and(|i| i.is("Episode")) { CardShape::Poster } else { CardShape::of(i) });
                row(ui, cx, &title, items, shape, false);
            }
            if items.is_empty() && !waiting && self.latest.is_empty() && !cx.libraries.is_empty() {
                ui.painter().text(area.center(), Align2::CENTER_CENTER, "Nothing here yet", Weight::Medium.font(18.0), DIM);
            }
            ui.add_space(30.0);
        });
        let offset = output.state.clamped_offset().y;
        ui.data_mut(|d| d.insert_temp(place, offset));
        if offset != scrolled {
            ui.ctx().request_repaint();
        }
        offset
    }
}
