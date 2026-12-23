//! Search as you type.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Key, Rect, ScrollArea, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::library::*;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader, soon};
use crate::jellyfin::Item;

struct Found {
    titles: Vec<Item>,
    people: Vec<Item>,
    episodes: Vec<Item>,
}

pub struct Search {
    text: String,
    typed: Instant,
    asked: String,
    found: Loader<Found>,
    focused: bool,
    /// Enter was pressed: open the first result as soon as there is one.
    open: bool,
    genres: Loader<Vec<String>>,
}

impl Search {
    pub fn new(cx: &mut Cx) -> Self {
        Self { text: String::new(), typed: Instant::now(), asked: String::new(), found: Loader::default(), focused: false, open: false, genres: cx.load(|c| c.all_genres()) }
    }

    fn ask(&mut self, cx: &mut Cx) {
        self.asked = self.text.trim().to_owned();
        let term = self.asked.clone();
        cx.reload(&mut self.found, move |c| {
            Ok(Found {
                titles: c.search(&term, "Movie,Series,BoxSet,MusicAlbum,Video,MusicVideo", 60)?,
                // Nice to have; titles are what people come for.
                people: c.search_people(&term).unwrap_or_default(),
                episodes: c.search(&term, "Episode", 20)?,
            })
        });
    }

    /// Before anything is typed: a way in for those who do not know what they want.
    fn browse(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(genres) = self.genres.get().filter(|g| !g.is_empty()) else { return };
        inside(ui, |ui| label(ui, "Or by genre", Weight::Medium, 15.5, DIM, 1));
        ui.add_space(8.0);
        let side = margin(ui.available_width());
        let columns = (((ui.available_width() - side * 2.0) / 250.0) as usize).clamp(1, 5);
        let lines = genres.len().div_ceil(columns);
        places(ui, "genres", lines * columns, columns, 44.0, vec2(28.0, 0.0), |ui, i, place| {
            // Down first, as in an index.
            let Some(genre) = genres.get(i % columns * lines + i / columns) else { return };
            let (rect, response) = ui.allocate_exact_size(place.size(), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, genre));
            let (color, _) = menu_ground(ui, &response, Rect::from_min_max(rect.min - vec2(10.0, 0.0), rect.max));
            let name = layout(ui, genre, Weight::Semibold, 24.0, color, rect.width() - 10.0, 1);
            ui.painter().galley(pos2(rect.left(), rect.center().y - name.size().y / 2.0), name, color);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                cx.actions.push(Action::Open(Item { name: genre.clone(), kind: "Genre".into(), is_folder: true, ..Default::default() }));
            }
        });
    }

    /// The words that were typed are the title of the page. Returns whether the keyboard wants to go to the results.
    fn field(&mut self, ui: &mut Ui) -> bool {
        ui.add_space(NAV_HEIGHT + 20.0);
        let mut down = false;
        inside(ui, |ui| {
            let size = (ui.available_width() * 0.11).clamp(30.0, 66.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), size + 12.0), Sense::hover());
            let font = Weight::Bold.font(size);
            let inner = Rect::from_min_max(line.min, pos2(line.right() - 56.0, line.bottom() - 4.0));
            let edit = egui::TextEdit::singleline(&mut self.text)
                .hint_text(egui::RichText::new("Title or person").font(font.clone()).color(FAINT))
                .font(font)
                .margin(egui::Margin::ZERO)
                .align(Align2::LEFT_CENTER)
                .desired_width(inner.width())
                .frame(egui::Frame::NONE);
            let field = ui.put(inner, edit);
            ui.painter().rect_filled(Rect::from_min_max(pos2(line.left(), line.bottom() - 4.0), line.max), 0.0, TEXT);
            if !self.focused {
                field.request_focus();
                self.focused = true;
            }
            if field.changed() {
                self.typed = Instant::now();
                self.open = false;
            }
            self.open |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            down = field.has_focus() && ui.input(|i| i.key_pressed(Key::ArrowDown));
            let clear = Rect::from_center_size(line.right_center() - vec2(22.0, 2.0), Vec2::splat(44.0));
            if !self.text.is_empty() && at(ui, clear, |ui| icon_button(ui, icon::X, 44.0, "Clear", false, false)).clicked() {
                self.text.clear();
                field.request_focus();
            }
        });
        ui.add_space(24.0);
        down
    }
}

/// What kind of thing was found, in a word.
fn kind(item: &Item) -> &'static str {
    match item.kind.as_str() {
        "Series" => "Show",
        "Movie" => "Movie",
        "BoxSet" => "Collection",
        "MusicAlbum" => "Album",
        "MusicVideo" => "Music video",
        _ => "Video",
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(20.0);
    inside(ui, |ui| label(ui, text, Weight::Semibold, 26.0, TEXT, 1));
    ui.add_space(8.0);
}

impl Page for Search {
    fn refresh(&mut self, cx: &mut Cx) {
        if !self.asked.is_empty() {
            self.ask(cx);
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let down = self.field(ui);
            let term = self.text.trim();
            if term != self.asked {
                if term.is_empty() {
                    self.asked.clear();
                    self.found = Loader::default();
                } else if self.typed.elapsed() > Duration::from_millis(280) || self.open {
                    self.ask(cx);
                } else {
                    soon(ui, 100);
                }
            }
            if self.asked.is_empty() {
                self.browse(ui, cx);
                follow_focus(ui);
                return;
            }
            if let Some(error) = self.found.error().cloned() {
                if trouble(ui, cx, &error) {
                    self.ask(cx);
                }
                return;
            }
            let loading = self.found.loading();
            let Some(found) = self.found.get() else {
                wait_here(ui);
                return;
            };
            if found.titles.is_empty() && found.episodes.is_empty() && found.people.is_empty() {
                if loading {
                    wait_here(ui);
                } else {
                    nothing(ui, &format!("Nothing is called \"{}\"", self.asked), "Part of a title or name is enough.");
                }
                return;
            }
            let page = ui.available_width();
            let columns = if page >= 1000.0 { 3 } else if page >= 700.0 { 2 } else { 1 };
            // Enter opens the first one, the arrow down goes there.
            let mut first = true;
            let mut lead = |response: &egui::Response| {
                if std::mem::take(&mut first) && down {
                    response.request_focus();
                }
            };
            if self.open && !loading && self.asked == self.text.trim() && let Some(item) = found.titles.first() {
                self.open = false;
                cx.actions.push(Action::Open(item.clone()));
            }
            if !found.titles.is_empty() && found.titles.len() <= FEW && !down {
                few(ui, cx, "titles", CardShape::Poster, &found.titles);
                ui.add_space(8.0);
            } else if !found.titles.is_empty() {
                places(ui, "titles", found.titles.len(), columns, 132.0, vec2(28.0, 16.0), |ui, i, place| {
                    let item = &found.titles[i];
                    let mut entry = Entry::new(item, vec2(88.0, 132.0));
                    entry.second = facts([kind(item).into(), if item.is("BoxSet") { String::new() } else { item.years() }, runtime(item)]);
                    entry.text = item.overview.clone().unwrap_or_default();
                    lead(&entry.show_item(ui, cx, place, item, false));
                });
            }
            if !found.people.is_empty() {
                heading(ui, "People");
                places(ui, "people", found.people.len(), columns + 1, 70.0, vec2(16.0, 10.0), |ui, i, place| {
                    let person = &found.people[i];
                    let mut entry = Entry::new(person, vec2(56.0, 70.0));
                    entry.person = true;
                    let response = entry.show(ui, cx, place);
                    lead(&response);
                    if response.clicked() {
                        cx.actions.push(Action::Person { id: person.id.clone(), name: person.name.clone() });
                    }
                });
            }
            if !found.episodes.is_empty() {
                heading(ui, "Episodes");
                episode_entries(ui, cx, &found.episodes);
            }
            ui.add_space(28.0);
            follow_focus(ui);
        });
        output.state.clamped_offset().y
    }
}
