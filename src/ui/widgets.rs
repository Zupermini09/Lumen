//! The building blocks every page is made of.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    epaint::RectShape,
    pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::images::{cover, width_step};
use super::theme::*;
use super::{Action, Cx};
use crate::jellyfin::{ApiError, ImageRef, Item};

pub const NAV_HEIGHT: f32 = 64.0;

// ---- Pictures ----

/// Paints a picture so that it fills `rect`. Returns whether it is there yet.
pub fn picture(ui: &Ui, cx: &Cx, image: Option<&ImageRef>, rect: Rect, radius: f32, focus: f32, alpha: f32) -> bool {
    let Some(image) = image else { return false };
    let scale = ui.ctx().pixels_per_point();
    let url = cx.client.image_url(image, width_step(rect.width() * scale));
    picture_url(ui, cx, &url, rect, radius, focus, alpha)
}

pub fn picture_url(ui: &Ui, cx: &Cx, url: &str, rect: Rect, radius: f32, focus: f32, alpha: f32) -> bool {
    let Some((texture, age)) = cx.images.get(url) else { return false };
    let fade = (age / 0.25).min(1.0);
    if fade < 1.0 {
        ui.ctx().request_repaint();
    }
    let uv = cover(texture.resolution_vec2(), rect.size(), focus);
    let tint = Color32::WHITE.gamma_multiply(fade * alpha);
    ui.painter().add(RectShape::filled(rect, CornerRadius::same(radius as u8), tint).with_texture(texture.id(), uv));
    fade >= 1.0
}

/// A rectangle whose colour runs from one side to the other.
pub fn gradient(painter: &egui::Painter, rect: Rect, from: Color32, to: Color32, horizontal: bool) {
    // Several steps along an eased curve: a straight ramp leaves a visible edge where it begins.
    const STEPS: usize = 12;
    let mut mesh = Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let eased = t * t * (3.0 - 2.0 * t);
        let color = from.lerp_to_gamma(to, eased);
        let (a, b) = if horizontal {
            let x = egui::lerp(rect.x_range(), t);
            (pos2(x, rect.top()), pos2(x, rect.bottom()))
        } else {
            let y = egui::lerp(rect.y_range(), t);
            (pos2(rect.left(), y), pos2(rect.right(), y))
        };
        mesh.colored_vertex(a, color);
        mesh.colored_vertex(b, color);
        if i > 0 {
            let n = (i * 2) as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Where the picture and the words go at the top of a page that is about one film.
#[allow(dead_code)]
pub struct Opening {
    /// Uncut 16:9 against the right edge, or across the top of a narrow window. Nothing is written on it.
    pub picture: Rect,
    /// Next to it or below it, inside the margins.
    pub words: Rect,
}

/// `page` is the place of the page as it is scrolled now, `window` how high the window is.
#[allow(dead_code)]
pub fn opening(page: Rect, window: f32) -> Opening {
    let side = margin(page.width());
    let top = page.top() + NAV_HEIGHT;
    if page.width() >= 1000.0 {
        let height = (page.width() * 0.6 * 9.0 / 16.0).min((window - NAV_HEIGHT) * 0.68);
        let picture = Rect::from_min_max(pos2(page.right() - (height * 16.0 / 9.0).max(page.width() * 0.56), top), pos2(page.right(), top + height));
        let words = Rect::from_min_max(pos2(page.left() + side, top + 28.0), pos2(picture.left() - 40.0, picture.bottom()));
        Opening { picture, words }
    } else {
        let height = (window * 0.44).min(page.width() * 9.0 / 16.0);
        let picture = Rect::from_min_size(pos2(page.left(), top), vec2(page.width(), height));
        let words = Rect::from_min_max(pos2(page.left() + side, picture.bottom() + 20.0), pos2(page.right() - side, picture.bottom() + 260.0));
        Opening { picture, words }
    }
}

/// The big picture at the top of a page.
pub fn backdrop(ui: &Ui, cx: &Cx, rect: Rect, image: Option<&ImageRef>, alpha: f32) {
    picture(ui, cx, image, rect, 0.0, 0.2, alpha);
}

/// For words that have to stand on a moving picture, as in the player. Nowhere else.
pub fn backdrop_shade(ui: &Ui, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, black(0.45));
}

/// The name of a film or show in our own type, growing upwards from `bottom_left`. Returns the height it takes.
pub fn title_art(ui: &Ui, _cx: &Cx, _item: &Item, name: &str, bottom_left: Pos2, max: Vec2, _size: f32) -> f32 {
    let galley = headline(ui, name, TEXT, max.x, max.y.max(60.0));
    let height = galley.size().y;
    ui.painter().galley(bottom_left - vec2(0.0, height), galley, TEXT);
    height
}

/// Year, length, age rating and so on, set apart by space.
pub fn meta_line(ui: &mut Ui, item: &Item, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let add = |ui: &mut Ui, text: &str| {
            let galley = layout(ui, text, Weight::Medium, 15.5, color, 400.0, 1);
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(rect.min, galley, color);
        };
        let years = item.years();
        if !years.is_empty() {
            add(ui, &years);
        }
        if item.runtime_ms() > 0 && !item.is("Series") {
            add(ui, &duration(item.runtime_ms()));
        }
        if let Some(rating) = item.community_rating.filter(|r| *r > 0.0) {
            let (star, _) = ui.allocate_exact_size(vec2(6.0, 22.0), Sense::hover());
            ui.painter().text(star.left_center(), Align2::LEFT_CENTER, icon::STAR, Weight::Icon.font(14.0), color);
            add(ui, &format!("{rating:.1}"));
        }
        if let Some(rating) = item.official_rating.as_deref().filter(|r| !r.is_empty()) {
            tag(ui, rating);
        }
    });
}

/// A small outlined word.
pub fn tag(ui: &mut Ui, text: &str) {
    let galley = layout(ui, text, Weight::Medium, 13.0, TEXT, 200.0, 1);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 3.0), Sense::hover());
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.5, FAINT), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, DIM);
}

pub fn duration(ms: i64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{} min", m.max(1)),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// "2019-03-12T00:00:00Z" as "12 Mar 2019".
pub fn date(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = text.get(..10)?.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?.parse::<usize>().ok()?, parts.next()?.parse::<u32>().ok()?);
    Some(format!("{day} {} {year}", MONTHS.get(month.checked_sub(1)?)?))
}

/// "1:02:03" or "4:05".
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// A flat line, part paper: how far something was watched. Lies against the lower edge of its picture.
pub fn progress_bar(painter: &egui::Painter, rect: Rect, progress: f32) {
    painter.rect_filled(rect, 0.0, SURFACE_HIGH);
    painter.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * progress.clamp(0.0, 1.0), rect.height())), 0.0, TEXT);
}

// ---- Buttons ----

/// Where the keyboard is: a line around it, with a little space.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, _radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), 0.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
    }
}

pub const BUTTON_HEIGHT: f32 = 46.0;

fn labelled_button(ui: &mut Ui, glyph: &str, text: &str, strong: bool) -> Response {
    let label = layout(ui, text, Weight::Semibold, 19.0, TEXT, 320.0, 1);
    let glyph_width = if glyph.is_empty() { 0.0 } else { 26.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(label.size().x + glyph_width + 44.0, BUTTON_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    // No fading: it turns the moment the pointer is there.
    let (pointed, down) = (response.hovered(), response.is_pointer_button_down_on());
    let (fill, color) = match (strong, pointed) {
        (true, _) => (if down { DIM } else if pointed { Color32::WHITE } else { TEXT }, INK),
        (false, true) => (if down { DIM } else { TEXT }, INK),
        (false, false) => (Color32::TRANSPARENT, TEXT),
    };
    ui.painter().rect(rect, 0.0, fill, Stroke::new(if strong { 0.0 } else { 2.0 }, TEXT), StrokeKind::Inside);
    let mut x = rect.left() + 22.0;
    if !glyph.is_empty() {
        ui.painter().text(pos2(x - 2.0, rect.center().y), Align2::LEFT_CENTER, glyph, Weight::Icon.font(18.0), color);
        x += glyph_width;
    }
    ui.painter().galley_with_override_text_color(pos2(x, rect.center().y - label.size().y / 2.0), label, color);
    focus_ring(ui, &response, rect, 0.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn primary_button(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    labelled_button(ui, glyph, text, true)
}

pub fn quiet_button(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    labelled_button(ui, glyph, text, false)
}

/// A square button with an icon. `lit` shows that something is switched on.
pub fn icon_button(ui: &mut Ui, glyph: &str, size: f32, name: &str, filled: bool, lit: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let pointed = response.hovered() || response.is_pointer_button_down_on();
    let (fill, color) = match (lit, pointed) {
        (true, false) => (TEXT, INK),
        (true, true) => (Color32::WHITE, INK),
        (false, true) => (white(0.20), TEXT),
        (false, false) => (Color32::TRANSPARENT, TEXT),
    };
    ui.painter().rect(rect, 0.0, fill, Stroke::new(if filled { 2.0 } else { 0.0 }, TEXT), StrokeKind::Inside);
    // A filled tick is a box.
    let weight = if lit && glyph != icon::CHECK { Weight::Icon } else { Weight::Line };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, weight.font(size * 0.48), color);
    focus_ring(ui, &response, rect, 0.0);
    explained(response.on_hover_cursor(CursorIcon::PointingHand), name)
}

/// The name of something that shows only an icon, once the pointer rests on it.
pub fn explained(response: Response, text: &str) -> Response {
    response.on_hover_ui(|ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| label(ui, text, Weight::Medium, 14.5, TEXT, 2));
    })
}

/// The way back.
pub fn back_button(ui: &mut Ui) -> Response {
    icon_button(ui, icon::ARROW_LEFT, 36.0, "Back", false, false)
}

/// A word that is on or off, such as a filter: on is paper with ink.
#[allow(dead_code)]
pub fn toggle_word(ui: &mut Ui, text: &str, on: bool) -> Response {
    let galley = layout(ui, text, Weight::Semibold, 17.0, TEXT, 260.0, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 34.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    let fill = if on { TEXT } else if response.hovered() { SURFACE_HIGH } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter().galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, if on { INK } else { TEXT });
    focus_ring(ui, &response, rect, 0.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Plain text that can be clicked.
pub fn link(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let galley = layout(ui, text, Weight::Medium, size, color, 500.0, 1);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, text));
    if response.hovered() || response.has_focus() {
        ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(2.0, color));
    }
    ui.painter().galley(rect.min, galley, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A menu that opens from plain text: nothing around it until the pointer comes. The text starts at the left edge.
pub fn text_dropdown(ui: &mut Ui, text: &str, contents: impl FnOnce(&mut Ui)) {
    dropdown(ui, text, Weight::Semibold, 17.0, TEXT, contents);
}

/// The same as the title of what follows.
pub fn title_dropdown(ui: &mut Ui, text: &str, contents: impl FnOnce(&mut Ui)) {
    dropdown(ui, text, Weight::Semibold, 26.0, TEXT, contents);
}

fn dropdown(ui: &mut Ui, text: &str, weight: Weight, size: f32, color: Color32, contents: impl FnOnce(&mut Ui)) {
    let galley = layout(ui, text, weight, size, color, 320.0, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + size * 1.15, (size * 1.6).max(34.0)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, text));
    let around = rect.expand2(vec2(9.0, 0.0));
    if response.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response)) {
        ui.painter().rect_filled(around, 0.0, SURFACE_HIGH);
    }
    ui.painter().galley_with_override_text_color(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
    ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, icon::CARET_DOWN, Weight::Line.font(size * 0.72), color);
    focus_ring(ui, &response, around, 0.0);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    egui::Popup::menu(&response).gap(6.0).show(|ui| {
        ui.set_width(rect.width().max(230.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().max_height(380.0).show(ui, contents);
    });
}

/// A track in a menu: its name, and below it what it is made of.
pub fn track_choice(ui: &mut Ui, name: &str, detail: &str, selected: bool) -> bool {
    let room = (ui.available_width() - 54.0).max(120.0);
    let name_line = layout(ui, name, Weight::Medium, 15.5, TEXT, room, 1);
    let detail = layout(ui, detail, Weight::Regular, 13.5, DIM, room, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    let (color, second) = menu_ground(ui, &response, rect);
    if selected {
        ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, icon::CHECK, Weight::Line.font(16.0), color);
    }
    ui.painter().galley_with_override_text_color(pos2(rect.left() + 42.0, rect.top() + 5.0), name_line, color);
    ui.painter().galley_with_override_text_color(pos2(rect.left() + 42.0, rect.top() + 26.0), detail, second);
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The line of a menu or list under the pointer turns to paper. Returns the colours for its words.
pub fn menu_ground(ui: &Ui, response: &Response, rect: Rect) -> (Color32, Color32) {
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 0.0, TEXT);
        (INK, INK_DIM)
    } else {
        (TEXT, DIM)
    }
}

/// How far, and how much is left.
pub fn progress_line(ui: &Ui, item: &Item, corner: Pos2) {
    let Some(progress) = item.progress() else { return };
    progress_bar(ui.painter(), Rect::from_min_size(corner + vec2(0.0, 6.0), vec2(150.0, 5.0)), progress);
    let left = layout(ui, &format!("{} left", duration(item.runtime_ms() - item.resume_ms())), Weight::Regular, 15.0, DIM, 200.0, 1);
    ui.painter().galley(corner + vec2(164.0, 8.5 - left.size().y / 2.0), left, DIM);
}

/// A line in a menu, with a tick when it is the current choice.
pub fn choice(ui: &mut Ui, text: &str, selected: bool) -> bool {
    menu_line(ui, if selected { icon::CHECK } else { " " }, text)
}

pub fn menu_line(ui: &mut Ui, glyph: &str, text: &str) -> bool {
    let galley = layout(ui, text, Weight::Medium, 15.5, TEXT, (ui.available_width() - 56.0).clamp(140.0, 320.0), 1);
    let width = ui.available_width().max(galley.size().x + 56.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let (color, _) = menu_ground(ui, &response, rect);
    ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, glyph, Weight::Line.font(16.0), color);
    ui.painter().galley_with_override_text_color(pos2(rect.left() + 42.0, rect.center().y - galley.size().y / 2.0), galley, color);
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 26.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
    let changed = response.clicked();
    if changed {
        *on = !*on;
    }
    let rect_on = if *on { TEXT } else { Color32::TRANSPARENT };
    ui.painter().rect(rect, 0.0, rect_on, Stroke::new(2.0, if *on || response.hovered() { TEXT } else { FAINT }), StrokeKind::Inside);
    let half = Rect::from_center_size(rect.center() + vec2(if *on { 9.0 } else { -9.0 }, 0.0), Vec2::splat(14.0));
    ui.painter().rect_filled(half, 0.0, if *on { INK } else { TEXT });
    focus_ring(ui, &response, rect, 0.0);
    response.on_hover_cursor(CursorIcon::PointingHand);
    changed
}

// ---- Cards ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardShape {
    Poster,
    Wide,
    Square,
}

impl CardShape {
    pub fn height(self, width: f32) -> f32 {
        match self {
            CardShape::Poster => width * 1.5,
            CardShape::Wide => width * 9.0 / 16.0,
            CardShape::Square => width,
        }
    }

    pub fn of(items: &[Item]) -> Self {
        match items.first().map(|i| i.kind.as_str()) {
            Some("Audio" | "MusicAlbum" | "MusicArtist") => Self::Square,
            Some("Episode" | "Video" | "MusicVideo") => Self::Wide,
            _ => Self::Poster,
        }
    }
}

/// Below the picture: one line of name and one of details, two of name under a narrow poster.
fn card_text(shape: CardShape) -> f32 {
    if shape == CardShape::Poster { 78.0 } else { 58.0 }
}

pub fn card_size(shape: CardShape, width: f32) -> Vec2 {
    vec2(width, shape.height(width) + card_text(shape))
}

/// One film, show or episode. With `plays`, a click starts it instead of opening its page.
pub fn card(ui: &mut Ui, cx: &mut Cx, item: &Item, shape: CardShape, width: f32, plays: bool) {
    let (space, response) = ui.allocate_exact_size(card_size(shape, width), Sense::click());
    if !ui.is_rect_visible(space) {
        return;
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", item.headline(), item.subtitle())));
    let rest = Rect::from_min_size(space.min, vec2(width, shape.height(width)));
    let active = response.hovered() || response.has_focus() || response.context_menu_opened();
    let rect = rest;
    ui.painter().rect_filled(rect, 0.0, SURFACE);
    let image = if shape == CardShape::Wide { item.wide().or_else(|| item.poster()) } else { item.poster().or_else(|| item.wide()) };
    if !picture(ui, cx, image.as_ref(), rect, 0.0, 0.2, 1.0) && image.is_none() {
        let name = headline(ui, item.headline(), DIM, width - 28.0, rect.height() - 24.0);
        ui.painter().galley(rect.min + vec2(14.0, 12.0), name, DIM);
    }
    if let Some(progress) = item.progress() {
        progress_bar(ui.painter(), Rect::from_min_size(rect.left_bottom(), vec2(rect.width(), 5.0)), progress);
    }
    if item.user_data.played {
        corner_mark(ui, rect, icon::CHECK);
    }
    if active {
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(4.0, TEXT), StrokeKind::Outside);
        if plays {
            let block = Rect::from_min_size(rect.left_bottom() - vec2(0.0, 44.0), Vec2::splat(44.0));
            ui.painter().rect_filled(block, 0.0, TEXT);
            ui.painter().text(block.center(), Align2::CENTER_CENTER, icon::PLAY, Weight::Icon.font(19.0), INK);
        }
    }

    let title = layout(ui, item.headline(), Weight::Semibold, 18.0, TEXT, width, if shape == CardShape::Poster { 2 } else { 1 });
    let below = rest.bottom() + 12.0 + title.size().y;
    ui.painter().galley(pos2(space.left(), rest.bottom() + 12.0), title, TEXT);
    let line = match item.progress() {
        Some(_) if plays && item.runtime_ms() > 0 => {
            let left = format!("{} left", duration(item.runtime_ms() - item.resume_ms()));
            item.episode_code().map_or(left.clone(), |code| format!("{code}, {left}"))
        }
        _ => match item.user_data.unplayed_item_count.filter(|c| *c > 0 && item.is("Series") && !item.user_data.played) {
            Some(count) => format!("{}, {count} new", item.subtitle()),
            None => item.subtitle(),
        },
    };
    let line = match &item.note {
        Some(note) if line.is_empty() => note.clone(),
        Some(note) => format!("{line}, {note}"),
        None => line,
    };
    let line = layout(ui, &line, Weight::Regular, 14.5, DIM, width, 1);
    ui.painter().galley(pos2(space.left(), below), line, DIM);

    if response.clicked() {
        cx.actions.push(if plays { Action::Play(item.clone(), None) } else { Action::Open(item.clone()) });
    }
    response.context_menu(|ui| item_menu(ui, cx, item));
}

/// A small block of paper in the upper right corner of a picture, against both edges.
pub fn corner_mark(ui: &Ui, picture: Rect, glyph: &str) {
    let rect = Rect::from_min_size(picture.right_top() - vec2(26.0, 0.0), Vec2::splat(26.0));
    ui.painter().rect_filled(rect, 0.0, TEXT);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, Weight::Line.font(15.0), INK);
}

pub fn item_menu(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.set_width(250.0);
    if item.playable() || item.is("Series") || item.is("Season") {
        if menu_line(ui, icon::PLAY, if item.progress().is_some() { "Resume" } else { "Play" }) {
            cx.actions.push(Action::Play(item.clone(), None));
        }
        if item.progress().is_some() && menu_line(ui, icon::ARROW_COUNTER_CLOCKWISE, "Play from the beginning") {
            cx.actions.push(Action::Play(item.clone(), Some(0)));
        }
    }
    if menu_line(ui, icon::INFO, "Details") {
        cx.actions.push(Action::Open(item.clone()));
    }
    if item.is("Episode")
        && let Some(series) = &item.series_id
        && menu_line(ui, icon::TELEVISION, "Go to show")
    {
        cx.actions.push(Action::Open(Item { id: series.clone(), kind: "Series".into(), name: item.headline().into(), is_folder: true, ..Default::default() }));
    }
    let played = item.user_data.played;
    if menu_line(ui, icon::CHECK, if played { "Mark as not watched" } else { "Mark as watched" }) {
        cx.set_played(&item.id, !played);
    }
    let favorite = item.user_data.is_favorite;
    if menu_line(ui, icon::BOOKMARK_SIMPLE, if favorite { "Remove from My List" } else { "Add to My List" }) {
        cx.set_favorite(&item.id, !favorite);
    }
}

/// How wide cards are in a page of this width.
pub fn card_width(shape: CardShape, page: f32) -> f32 {
    match shape {
        CardShape::Poster => (page * 0.125).clamp(140.0, 210.0),
        CardShape::Square => (page * 0.13).clamp(140.0, 210.0),
        CardShape::Wide => (page * 0.215).clamp(230.0, 350.0),
    }
}

pub fn section_title(ui: &mut Ui, title: &str) -> Response {
    let side = margin(ui.available_width());
    ui.horizontal(|ui| {
        ui.add_space(side);
        label(ui, title, Weight::Semibold, 26.0, TEXT, 1)
    })
    .inner
}

const GAP: f32 = 16.0;

/// A titled row of cards that scrolls sideways.
pub fn row(ui: &mut Ui, cx: &mut Cx, title: &str, items: Option<&[Item]>, shape: CardShape, plays: bool) {
    if items.is_some_and(|i| i.is_empty()) {
        return;
    }
    section_title(ui, title);
    ui.add_space(4.0);
    let width = card_width(shape, ui.available_width());
    let count = items.map_or(8, |i| i.len());
    strip(ui, title, count, card_size(shape, width), |ui, i| match items {
        Some(items) => card(ui, cx, &items[i], shape, width, plays),
        None => {
            let (rect, _) = ui.allocate_exact_size(card_size(shape, width), Sense::hover());
            let rect = Rect::from_min_size(rect.min, vec2(width, shape.height(width)));
            ui.painter().rect_filled(rect, CARD_RADIUS, SURFACE.gamma_multiply(0.6));
        }
    });
    ui.add_space(if shape == CardShape::Poster { 6.0 } else { 20.0 });
}

/// Things next to each other, across the whole page, with arrows to page through them.
pub fn strip(ui: &mut Ui, id: &str, count: usize, size: Vec2, mut add: impl FnMut(&mut Ui, usize)) {
    let side = margin(ui.available_width());
    let page = ui.available_width();
    let id = ui.scope_id().with(("strip", id));
    let area = Rect::from_min_size(ui.cursor().min, vec2(page, size.y + 16.0));
    let mut target: Option<f32> = ui.data(|d| d.get_temp(id)).flatten();
    let mut scroll = egui::ScrollArea::horizontal()
        .id_salt(id)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::OnTouch, ..Default::default() })
        .auto_shrink([false, true]);
    let position: f32 = ui.data(|d| d.get_temp(id.with("at"))).unwrap_or(0.0);
    if let Some(goal) = target {
        let next = position + (goal - position) * (1.0 - (-14.0 * ui.input(|i| i.stable_dt).min(0.05)).exp());
        let next = if (goal - next).abs() < 1.0 { goal } else { next };
        if next == goal {
            target = None;
        }
        scroll = scroll.horizontal_scroll_offset(next);
        ui.ctx().request_repaint();
    }
    let output = scroll.show(ui, |ui| {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.add_space(side);
            for i in 0..count {
                add(ui, i);
            }
            ui.add_space(side - GAP);
        });
        ui.add_space(8.0);
    });
    let offset = output.state.clamped_offset().x;
    let end = (output.content_size.x - page).max(0.0);
    let over = ui.rect_contains_pointer(area);
    for (forward, possible) in [(false, offset > 4.0), (true, offset < end - 4.0)] {
        if !(over && possible) {
            continue;
        }
        // Against the edge of the window, half way up the pictures.
        let x = if forward { area.right() - 22.0 } else { area.left() + 22.0 };
        let center = pos2(x, area.top() + 8.0 + (size.y - 64.0) / 2.0);
        let rect = Rect::from_center_size(center, vec2(44.0, 64.0));
        let arrow = ui.interact(rect, id.with(("arrow", forward)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, 0.0, if arrow.hovered() { Color32::WHITE } else { TEXT });
        let glyph = if forward { icon::ARROW_RIGHT } else { icon::ARROW_LEFT };
        ui.painter().text(center, Align2::CENTER_CENTER, glyph, Weight::Line.font(20.0), INK);
        if arrow.clicked() {
            let step = ((page - side * 2.0) / (size.x + GAP)).floor().max(1.0) * (size.x + GAP);
            target = Some((target.unwrap_or(offset) + if forward { step } else { -step }).clamp(0.0, end));
            ui.ctx().request_repaint();
        }
    }
    // Scrolling by hand wins over an arrow that is still moving.
    if over && ui.input(|i| i.smooth_scroll_delta().x != 0.0) {
        target = None;
    }
    ui.data_mut(|d| {
        d.insert_temp(id, target);
        d.insert_temp(id.with("at"), offset);
    });
}

// ---- Messages ----

/// Waiting: a short piece of paper running along a line. `radius` is half its width.
pub fn spinner(ui: &Ui, center: Pos2, radius: f32) {
    waiting(ui, Rect::from_center_size(center, vec2((radius * 3.0).max(30.0), 4.0)), SURFACE_HIGH, TEXT);
}

pub fn waiting(ui: &Ui, line: Rect, ground: Color32, color: Color32) {
    let time = ui.input(|i| i.time) as f32;
    let part = line.width() * 0.3;
    let x = line.left() - part + (time * 0.9).fract() * (line.width() + part);
    ui.painter().rect_filled(line, 0.0, ground);
    let piece = Rect::from_min_size(pos2(x, line.top()), vec2(part, line.height())).intersect(line);
    ui.painter().rect_filled(piece, 0.0, color);
    ui.ctx().request_repaint();
}

/// Says why a page is empty. Returns true when the user wants to try again.
pub fn trouble(ui: &mut Ui, cx: &mut Cx, error: &ApiError) -> bool {
    if *error == ApiError::SignedOut {
        cx.actions.push(Action::SignedOut);
    }
    message(ui, "That did not load", &error.to_string(), Some("Try again"))
}

/// Says something on an otherwise empty page, where the title of the page would be.
pub fn message(ui: &mut Ui, title: &str, text: &str, button: Option<&str>) -> bool {
    let mut clicked = false;
    let side = margin(ui.available_width());
    ui.add_space(if ui.cursor().top() < NAV_HEIGHT { NAV_HEIGHT + 32.0 } else { 32.0 });
    ui.horizontal(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - side).min(620.0));
            label(ui, title, Weight::Bold, 56.0, TEXT, 3);
            ui.add_space(10.0);
            label(ui, text, Weight::Regular, 17.0, DIM, 6);
            if let Some(button) = button {
                ui.add_space(22.0);
                clicked = primary_button(ui, "", button).clicked();
            }
        });
    });
    clicked
}

/// A part of the page with its own layout, at an exact place.
pub fn at<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    add(&mut child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(clock(65_000), "1:05");
        assert_eq!(clock(3_723_000), "1:02:03");
        assert_eq!(clock(-5), "0:00");
        assert_eq!(date("2019-03-12T00:00:00.0000000Z").as_deref(), Some("12 Mar 2019"));
        assert_eq!(date("2019-13-12"), None);
        assert_eq!(date("soon"), None);
        assert_eq!(duration(5_400_000), "1 h 30 min");
        assert_eq!(duration(7_200_000), "2 h");
        assert_eq!(duration(10_000), "1 min");
    }
}
