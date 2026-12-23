//! Search as you type.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::library::grid;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader, soon};
use crate::jellyfin::Item;

struct Found {
    titles: Vec<Item>,
    episodes: Vec<Item>,
    people: Vec<Item>,
    programs: Vec<Item>,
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
        let tv = cx.has_tv();
        cx.reload(&mut self.found, move |c| {
            Ok(Found { titles: c.search(&term, "Movie,Series,BoxSet,MusicAlbum,Video,MusicVideo", 60)?, episodes: c.search(&term, "Episode", 20)?, people: c.search_people(&term).unwrap_or_default(), programs: if tv { c.search_programs(&term).unwrap_or_default() } else { Vec::new() } })
        });
    }

    /// Before anything is typed: a way in for those who do not know what they want.
    fn browse(&mut self, ui: &mut Ui, cx: &mut Cx, side: f32) {
        let Some(genres) = self.genres.get().filter(|g| !g.is_empty()) else { return };
        const GAP: f32 = 12.0;
        const TILE: f32 = 62.0;
        section_title(ui, "Genres");
        ui.add_space(12.0);
        let room = ui.available_width() - side * 2.0;
        let columns = ((room + GAP) / 230.0).floor().clamp(1.0, 7.0);
        let width = (room - GAP * (columns - 1.0)) / columns;
        let lines = genres.len().div_ceil(columns as usize);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), lines as f32 * (TILE + GAP) + 30.0), Sense::hover());
        for (i, genre) in genres.iter().enumerate() {
            let (column, line) = (i % columns as usize, i / columns as usize);
            let place = Rect::from_min_size(area.min + vec2(side + column as f32 * (width + GAP), line as f32 * (TILE + GAP)), vec2(width, TILE));
            let response = ui.interact(place, ui.scope_id().with(("genre", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, genre));
            let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
            ui.painter().rect_filled(place, CARD_RADIUS, white(0.09 + 0.09 * hover));
            focus_ring(ui, &response, place, CARD_RADIUS);
            let name = layout(ui, genre, Weight::Semibold, 15.5, TEXT, width - 36.0, 1);
            ui.painter().galley(pos2(place.left() + 18.0, place.center().y - name.size().y / 2.0), name, TEXT);
            if response.clicked() {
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
        glow(ui, cx);
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let side = margin(ui.available_width());
            ui.add_space(NAV_HEIGHT + 20.0);
            let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
            let line = Rect::from_min_size(pos2(space.center().x - (space.width() - side * 2.0).min(720.0) / 2.0, space.top()), vec2((space.width() - side * 2.0).min(720.0), 56.0));
            glass(ui, &cx.images, cx.behind.as_ref(), line, 28.0);
            ui.painter().text(line.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, icon::MAGNIFYING_GLASS, Weight::Line.font(20.0), white(0.7));
            let font = Weight::Medium.font(18.0);
            let inner = Rect::from_min_max(pos2(line.left() + 52.0, line.top()), pos2(line.right() - 54.0, line.bottom()));
            let edit = egui::TextEdit::singleline(&mut self.text)
                .hint_text(egui::RichText::new("Movies, shows, people and channels").font(font.clone()).color(white(0.5)))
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
            let clear = Rect::from_center_size(line.right_center() - vec2(28.0, 0.0), Vec2::splat(32.0));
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
            let wanted = self.asked.to_lowercase();
            let channels: Vec<Item> = cx.channels().map(|c| c.iter().filter(|c| super::live::matches(c, &wanted)).take(12).cloned().collect()).unwrap_or_default();
            match self.found.get() {
                Some(found) if found.titles.is_empty() && found.episodes.is_empty() && found.people.is_empty() && found.programs.is_empty() && channels.is_empty() && !loading => {
                    message(ui, "Nothing found", &format!("Your server has nothing called \"{}\".", self.asked), None);
                }
                Some(found) => {
                    if !channels.is_empty() {
                        section_title(ui, "Channels");
                        ui.add_space(12.0);
                        super::live::channel_tiles(ui, cx, &channels, |_| None);
                        ui.add_space(16.0);
                    }
                    if !found.titles.is_empty() {
                        section_title(ui, "Movies and shows");
                        ui.add_space(12.0);
                        grid(ui, CardShape::Poster, found.titles.len(), |ui, i, width| card(ui, cx, &found.titles[i], CardShape::Poster, width, false));
                    }
                    let people: Vec<_> = found.people.iter().map(|p| (p.id.as_str(), p.name.as_str(), String::new(), p.poster())).collect();
                    faces(ui, cx, "People", &people);
                    row(ui, cx, "Episodes", Some(&found.episodes), CardShape::Wide, false);
                    super::live::program_row(ui, cx, "On TV", &found.programs);
                }
                None => spinner(ui, ui.max_rect().center_top() + vec2(0.0, 260.0), 20.0),
            }
        });
        output.state.clamped_offset().y
    }
}
