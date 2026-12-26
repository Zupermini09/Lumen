//! The building blocks every page is made of.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    epaint::{RectShape, Shadow},
    pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::images::{Images, cover, width_step};
use super::theme::*;
use super::{Action, Cx};
use crate::jellyfin::{ApiError, ImageRef, Item};

pub const NAV_HEIGHT: f32 = 84.0;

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

/// What a page has painted across the whole window, so that glass on top of it knows what to let through.
pub struct Behind {
    pub rect: Rect,
    /// Pictures from back to front, with how strongly each shows.
    pub layers: Vec<(String, f32)>,
    /// The pictures are dimmed, as `glow` paints them.
    pub dim: bool,
    /// Or a video, already out of focus.
    pub video: Option<egui::TextureId>,
}

impl Behind {
    pub fn art(rect: Rect, layers: Vec<(String, f32)>) -> Self {
        Self { rect, layers, dim: false, video: None }
    }
}

/// Paints the soft version of what is behind `rect`.
pub fn soft_picture(ui: &Ui, images: &Images, url: &str, whole: Rect, rect: Rect, radius: f32, alpha: f32) {
    paint_part(ui, images.soft(url), whole, rect, radius, alpha);
}

fn paint_part(ui: &Ui, picture: Option<(egui::TextureHandle, f32)>, whole: Rect, rect: Rect, radius: f32, alpha: f32) {
    let Some((texture, age)) = picture else { return };
    let fade = (age / 0.25).min(1.0);
    if fade < 1.0 {
        ui.ctx().request_repaint();
    }
    let part = cover(texture.resolution_vec2(), whole.size(), 0.2);
    let place = |p: Pos2| part.min + (p - whole.min) / whole.size() * part.size();
    let uv = Rect::from_min_max(place(rect.min), place(rect.max));
    let tint = Color32::WHITE.gamma_multiply(fade * alpha);
    ui.painter().add(RectShape::filled(rect, radius, tint).with_texture(texture.id(), uv));
}

/// How much of what is behind the glass gets lost: a little for buttons, more where there is text to read.
const THIN: u8 = 150;
const THICK: u8 = 206;

/// A pane of tinted glass. Without anything known behind it, it is nearly solid.
pub fn glass(ui: &Ui, images: &Images, behind: Option<&Behind>, rect: Rect, radius: f32) {
    pane(ui, images, behind, rect, radius, THIN);
}

/// The same for lists and text.
pub fn thick_glass(ui: &Ui, images: &Images, behind: Option<&Behind>, rect: Rect, radius: f32) {
    pane(ui, images, behind, rect, radius, THICK);
}

fn pane(ui: &Ui, images: &Images, behind: Option<&Behind>, rect: Rect, radius: f32, tint: u8) {
    let painter = ui.painter();
    painter.add(Shadow { offset: [0, 6], blur: 26, spread: 0, color: black(0.28) }.as_shape(rect, radius));
    match behind {
        Some(behind) => {
            painter.rect_filled(rect, radius, SURFACE);
            for (url, alpha) in &behind.layers {
                paint_part(ui, if behind.dim { images.glow(url) } else { images.soft(url) }, behind.rect, rect, radius, *alpha);
            }
            if let Some(video) = behind.video {
                // The video may end before the glass does.
                let part = Rect::from_min_max(((rect.min - behind.rect.min) / behind.rect.size()).to_pos2(), ((rect.max - behind.rect.min) / behind.rect.size()).to_pos2());
                painter.with_clip_rect(behind.rect.intersect(painter.clip_rect())).add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(video, part));
            }
            painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(34, 34, 38, tint));
        }
        None => {
            painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(40, 40, 43, 244));
        }
    }
    // Light catches the edge.
    painter.rect_stroke(rect, radius, Stroke::new(1.0, white(0.13)), StrokeKind::Inside);
}

/// A round glass button with an icon.
pub fn glass_button(ui: &mut Ui, images: &Images, behind: Option<&Behind>, glyph: &str, size: f32, name: &str, lit: bool) -> Response {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::splat(size));
    glass(ui, images, behind, rect, size / 2.0);
    icon_button(ui, glyph, size, name, false, lit)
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

/// Artwork across the whole window, from back to front. As the page scrolls (0 to 1) it goes out of focus and makes room.
pub fn full_art(ui: &Ui, cx: &mut Cx, area: Rect, layers: Vec<(String, f32)>, scrolled: f32) {
    for (url, alpha) in &layers {
        picture_url(ui, cx, url, area, 0.0, 0.2, *alpha);
    }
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
    cx.behind = Some(Behind::art(area, layers));
}

/// How far the art of a page has gone out of focus, by how far the page was scrolled in the last frame.
pub fn scrolled(ui: &Ui, area: Rect) -> f32 {
    let offset: f32 = ui.data(|d| d.get_temp(ui.scope_id().with("scrolled"))).unwrap_or(0.0);
    (offset / (area.height() * 0.45)).clamp(0.0, 1.0)
}

pub fn remember_scroll(ui: &Ui, offset: f32) {
    let place = ui.scope_id().with("scrolled");
    if ui.data(|d| d.get_temp::<f32>(place)) != Some(offset) {
        ui.data_mut(|d| d.insert_temp(place, offset));
        ui.ctx().request_repaint();
    }
}

/// For pages about many things: the light of the last front page, far out of focus.
pub fn glow(ui: &Ui, cx: &mut Cx) {
    let area = ui.max_rect();
    let Some(url) = cx.settings.server.as_ref().and_then(|s| s.picture.clone()) else { return };
    paint_part(ui, cx.images.glow(&url), area, area, 0.0, 1.0);
    cx.behind = Some(Behind { dim: true, ..Behind::art(area, vec![(url, 1.0)]) });
}

/// The logo of a film or show, or its name in large type. Returns the height it takes.
pub fn title_art(ui: &Ui, cx: &Cx, item: &Item, name: &str, bottom_left: Pos2, max: Vec2, size: f32) -> f32 {
    if let Some(logo) = item.logo() {
        let url = cx.client.image_url(&logo, width_step(max.x * ui.ctx().pixels_per_point()));
        if let Some((texture, age)) = cx.images.get(&url) {
            let fade = (age / 0.25).min(1.0);
            if fade < 1.0 {
                ui.ctx().request_repaint();
            }
            let own = texture.resolution_vec2();
            let scaled = own * (max.x / own.x).min(max.y / own.y);
            let rect = Rect::from_min_size(bottom_left - vec2(0.0, scaled.y), scaled);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), rect, uv, Color32::WHITE.gamma_multiply(fade));
            return scaled.y;
        }
        if !cx.images.failed(&url) {
            return max.y * 0.7;
        }
    }
    let galley = layout(ui, name, Weight::Bold, size, TEXT, max.x * 1.3, 2);
    let height = galley.size().y;
    ui.painter().galley(bottom_left - vec2(0.0, height), galley, TEXT);
    height
}

/// Year, length, age rating and so on, set apart by space.
pub fn meta_line(ui: &mut Ui, item: &Item, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let add = |ui: &mut Ui, text: &str| {
            let galley = layout(ui, text, Weight::Medium, 14.0, color, 400.0, 1);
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
            ui.painter().text(ui.cursor().left_center(), Align2::LEFT_CENTER, icon::STAR, Weight::Icon.font(13.0), color);
            ui.add_space(17.0);
            add(ui, &format!("{rating:.1}"));
        }
        if let Some(rating) = item.age() {
            tag(ui, rating);
        }
    });
}

/// A small outlined word.
pub fn tag(ui: &mut Ui, text: &str) {
    let galley = layout(ui, text, Weight::Medium, 11.5, white(0.86), 200.0, 1);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 4.0), Sense::hover());
    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, white(0.5)), StrokeKind::Inside);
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

/// "2019-03-12T00:00:00Z" as "12 Mar 2019". Servers store midnight where they are, which in UTC may be the evening before.
pub fn date(text: &str) -> Option<String> {
    let time = chrono::NaiveDateTime::parse_from_str(text.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()?;
    Some((time + chrono::Duration::hours(12)).format("%-d %b %Y").to_string())
}

/// "1:02:03" or "4:05".
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn progress_bar(painter: &egui::Painter, rect: Rect, progress: f32) {
    painter.rect_filled(rect, 2.0, white(0.36));
    painter.rect_filled(Rect::from_min_size(rect.min, vec2((rect.width() * progress).max(rect.height()), rect.height())), 2.0, Color32::WHITE);
}

// ---- Buttons ----

pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), radius + 3.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
    }
}

fn labelled_button(ui: &mut Ui, glyph: &str, text: &str, strong: bool) -> Response {
    let color = if strong { Color32::BLACK } else { TEXT };
    let label = layout(ui, text, Weight::Semibold, 15.0, color, 320.0, 1);
    let glyph_width = if glyph.is_empty() { 0.0 } else { 26.0 };
    let size = vec2(label.size().x + glyph_width + 40.0, 44.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    let press = if response.is_pointer_button_down_on() { 0.12 } else { 0.0 };
    let fill = if strong { TEXT.lerp_to_gamma(Color32::from_gray(205), hover * 0.8 + press) } else { white(0.14 + hover * 0.08 + press) };
    ui.painter().rect_filled(rect, 22.0, fill);
    let mut x = rect.left() + 20.0;
    if !glyph.is_empty() {
        ui.painter().text(pos2(x - 1.0, rect.center().y), Align2::LEFT_CENTER, glyph, Weight::Icon.font(18.0), color);
        x += glyph_width;
    }
    ui.painter().galley(pos2(x, rect.center().y - label.size().y / 2.0), label, color);
    focus_ring(ui, &response, rect, 22.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn primary_button(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    labelled_button(ui, glyph, text, true)
}

pub fn quiet_button(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    labelled_button(ui, glyph, text, false)
}

/// A round button with an icon. `lit` shows that something is switched on.
pub fn icon_button(ui: &mut Ui, glyph: &str, size: f32, name: &str, filled: bool, lit: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.is_pointer_button_down_on(), 0.12);
    ui.painter().circle_filled(rect.center(), size / 2.0, white(if filled { 0.14 } else { 0.0 } + hover * 0.12));
    // A filled tick is a box.
    let weight = if lit && glyph != icon::CHECK { Weight::Icon } else { Weight::Line };
    let color = TEXT;
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, weight.font(size * 0.48), color);
    focus_ring(ui, &response, rect, size / 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

/// Plain text that can be clicked.
pub fn link(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let galley = layout(ui, text, Weight::Medium, size, color, 500.0, 1);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, text));
    let color = if response.hovered() || response.has_focus() { TEXT } else { color };
    ui.painter().galley_with_override_text_color(rect.min, galley, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A menu that opens from plain text: nothing around it until the pointer comes. The text starts at the left edge.
pub fn text_dropdown(ui: &mut Ui, text: &str, contents: impl FnOnce(&mut Ui)) {
    dropdown(ui, text, Weight::Medium, 14.0, DIM, contents);
}

/// The height of a filter.
pub const CHIP: f32 = 36.0;

/// A capsule with a choice in it.
pub fn chip_dropdown(ui: &mut Ui, text: &str, contents: impl FnOnce(&mut Ui)) {
    let galley = layout(ui, text, Weight::Medium, 14.0, TEXT, 260.0, 1);
    let (rect, response) = chip(ui, galley.size().x + 50.0, text, false);
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    ui.painter().text(rect.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, icon::CARET_DOWN, Weight::Line.font(12.0), TEXT);
    menu_below(&response, rect.width(), contents);
}

/// A capsule that is on or off.
pub fn chip_toggle(ui: &mut Ui, text: &str, on: &mut bool) {
    let color = if *on { Color32::BLACK } else { TEXT };
    let galley = layout(ui, text, Weight::Medium, 14.0, color, 200.0, 1);
    let (rect, response) = chip(ui, galley.size().x + 32.0, text, *on);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    if response.clicked() {
        *on = !*on;
    }
}

/// An icon in a capsule.
pub fn chip_icon(ui: &mut Ui, glyph: &str, name: &str) -> Response {
    let (rect, response) = chip(ui, CHIP + 6.0, name, false);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, Weight::Line.font(18.0), TEXT);
    response.on_hover_text(name)
}

fn chip(ui: &mut Ui, width: f32, name: &str, on: bool) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, CHIP), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    ui.painter().rect_filled(rect, CHIP / 2.0, if on { TEXT } else { white(0.12 + 0.08 * hover) });
    focus_ring(ui, &response, rect, CHIP / 2.0);
    (rect, response.on_hover_cursor(CursorIcon::PointingHand))
}

fn menu_below(response: &Response, width: f32, contents: impl FnOnce(&mut Ui)) {
    egui::Popup::menu(response).gap(6.0).show(|ui| {
        ui.set_width(width.max(230.0));
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().max_height(380.0).show(ui, contents);
    });
}

/// The same as the title of what follows.
pub fn title_dropdown(ui: &mut Ui, text: &str, contents: impl FnOnce(&mut Ui)) {
    dropdown(ui, text, Weight::Semibold, 20.0, TEXT, contents);
}

fn dropdown(ui: &mut Ui, text: &str, weight: Weight, size: f32, color: Color32, contents: impl FnOnce(&mut Ui)) {
    let galley = layout(ui, text, weight, size, color, 320.0, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + size * 1.3, size * 2.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, text));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
    let around = rect.expand2(vec2(9.0, 0.0));
    ui.painter().rect_filled(around, 12.0, white(0.10 * hover));
    let color = color.lerp_to_gamma(TEXT, hover);
    ui.painter().galley_with_override_text_color(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
    ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, icon::CARET_DOWN, Weight::Line.font(size * 0.86), color);
    focus_ring(ui, &response, around, 12.0);
    menu_below(&response.on_hover_cursor(CursorIcon::PointingHand), rect.width(), contents);
}

/// A track in a menu: its name, and below it what it is made of.
pub fn track_choice(ui: &mut Ui, name: &str, detail: &str, selected: bool) -> bool {
    let room = (ui.available_width() - 50.0).max(120.0);
    let name_line = layout(ui, name, Weight::Medium, 14.0, TEXT, room, 1);
    let detail = layout(ui, detail, Weight::Regular, 12.0, DIM, room, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 12.0, white(0.10));
    }
    if selected {
        ui.painter().text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, icon::CHECK, Weight::Line.font(15.0), TEXT);
    }
    let top = if detail.is_empty() { rect.center().y - name_line.size().y / 2.0 } else { rect.top() + 4.0 };
    ui.painter().galley(pos2(rect.left() + 38.0, top), name_line, TEXT);
    ui.painter().galley(pos2(rect.left() + 38.0, rect.top() + 24.0), detail, DIM);
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// How far, and how much is left.
pub fn progress_line(ui: &Ui, item: &Item, corner: Pos2) {
    let Some(progress) = item.progress() else { return };
    progress_bar(ui.painter(), Rect::from_min_size(corner + vec2(0.0, 8.0), vec2(124.0, 3.0)), progress);
    let left = layout(ui, &format!("{} left", duration(item.runtime_ms() - item.resume_ms())), Weight::Regular, 13.5, DIM, 200.0, 1);
    ui.painter().galley(corner + vec2(138.0, 9.5 - left.size().y / 2.0), left, DIM);
}

/// A line in a menu, with a tick when it is the current choice.
pub fn choice(ui: &mut Ui, text: &str, selected: bool) -> bool {
    menu_line(ui, if selected { icon::CHECK } else { " " }, text)
}

/// With something short in front, `lead` wide so that the lines below each other match.
pub fn led_choice(ui: &mut Ui, before: &str, lead: f32, text: &str, selected: bool) -> bool {
    let start = ui.cursor().min + vec2(38.0, 0.0);
    let clicked = line(ui, if selected { icon::CHECK } else { " " }, lead, text);
    let galley = layout(ui, before, Weight::Regular, 14.0, DIM, lead, 1);
    ui.painter().galley(start + vec2(0.0, 17.0 - galley.size().y / 2.0), galley, DIM);
    clicked
}

pub fn menu_line(ui: &mut Ui, glyph: &str, text: &str) -> bool {
    line(ui, glyph, 0.0, text)
}

fn line(ui: &mut Ui, glyph: &str, lead: f32, text: &str) -> bool {
    let galley = layout(ui, text, Weight::Regular, 14.0, TEXT, (ui.available_width() - 48.0 - lead).clamp(140.0 - lead, 320.0), 1);
    let width = ui.available_width().max(galley.size().x + 48.0 + lead);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 12.0, white(0.10));
    }
    ui.painter().text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, glyph, Weight::Line.font(15.0), TEXT);
    ui.painter().galley(pos2(rect.left() + 38.0 + lead, rect.center().y - galley.size().y / 2.0), galley, TEXT);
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
    let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.15);
    ui.painter().rect_filled(rect, 13.0, white(0.16).lerp_to_gamma(ON, t));
    ui.painter().circle_filled(pos2(egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, t), rect.center().y), 10.0, Color32::WHITE);
    focus_ring(ui, &response, rect, 13.0);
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
    if shape == CardShape::Poster { 68.0 } else { 50.0 }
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
    let lift = ui.ctx().animate_bool_with_time_and_easing(response.id.with("lift"), active, 0.18, egui::emath::easing::cubic_out);
    let rect = rest.expand2(rest.size() * 0.02 * lift);
    if lift > 0.0 {
        let shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: black(0.6 * lift) };
        ui.painter().add(shadow.as_shape(rect, CARD_RADIUS));
    }
    ui.painter().rect_filled(rect, CARD_RADIUS, SURFACE);
    let image = if shape == CardShape::Wide { item.wide().or_else(|| item.poster()) } else { item.poster().or_else(|| item.wide()) };
    if !picture(ui, cx, image.as_ref(), rect, CARD_RADIUS, 0.2, 1.0) && image.is_none() {
        let name = layout(ui, item.headline(), Weight::Semibold, 15.0, DIM, width - 24.0, 4);
        ui.painter().galley(rect.center() - name.size() / 2.0, name, DIM);
    }
    ui.painter().rect_stroke(rect, CARD_RADIUS, Stroke::new(1.0, white(0.07 + 0.2 * lift)), StrokeKind::Inside);

    if let Some(progress) = item.progress() {
        let bar = Rect::from_min_size(pos2(rect.left() + 14.0, rect.bottom() - 16.0), vec2(rect.width() - 28.0, 4.0));
        // White on white pictures needs something dark around it.
        ui.painter().rect_filled(bar.expand(3.0), 5.0, black(0.38));
        progress_bar(ui.painter(), bar, progress);
    }
    // Someone who is watching it again is not done with it.
    if item.user_data.played && item.progress().is_none() {
        badge(ui, rect, icon::CHECK);
    }
    if plays && lift > 0.0 {
        ui.painter().circle_filled(rect.center(), 26.0, black(0.55 * lift));
        ui.painter().text(rect.center() + vec2(1.0, 0.0), Align2::CENTER_CENTER, icon::PLAY, Weight::Icon.font(24.0), white(lift));
    }

    let title = layout(ui, item.headline(), Weight::Medium, 14.0, TEXT, width, if shape == CardShape::Poster { 2 } else { 1 });
    let below = rest.bottom() + 9.0 + title.size().y - 1.0;
    ui.painter().galley(pos2(space.left(), rest.bottom() + 9.0), title, TEXT);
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
    let line = layout(ui, &line, Weight::Regular, 13.0, DIM, width, 1);
    ui.painter().galley(pos2(space.left(), below), line, DIM);

    if response.clicked() {
        cx.actions.push(if plays { Action::Play(item.clone(), None) } else { Action::Open(item.clone()) });
    }
    response.context_menu(|ui| item_menu(ui, cx, item));
}

fn badge(ui: &Ui, card: Rect, text: &str) {
    let galley = layout(ui, text, Weight::Semibold, 12.0, TEXT, 60.0, 1);
    let size = vec2((galley.size().x + 12.0).max(24.0), 24.0);
    let rect = Rect::from_min_size(pos2(card.right() - 8.0 - size.x, card.top() + 8.0), size);
    ui.painter().rect_filled(rect, 12.0, black(0.62));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, TEXT);
}

pub fn item_menu(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.set_width(210.0);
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
        label(ui, title, Weight::Semibold, 20.0, TEXT, 1)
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
        let shown = ui.ctx().animate_bool_with_time(id.with(forward), over && possible, 0.15);
        if shown <= 0.0 {
            continue;
        }
        let x = if forward { area.right() - side / 2.0 - 4.0 } else { area.left() + side / 2.0 + 4.0 };
        let center = pos2(x.clamp(area.left() + 26.0, area.right() - 26.0), area.top() + 8.0 + (size.y - 56.0) / 2.0);
        let rect = Rect::from_center_size(center, Vec2::splat(44.0));
        let arrow = ui.interact(rect, id.with(("arrow", forward)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let fill = if arrow.hovered() { Color32::WHITE } else { Color32::from_rgba_unmultiplied(58, 58, 61, 236) };
        let glyph = if arrow.hovered() { Color32::BLACK } else { TEXT };
        ui.painter().add(Shadow { offset: [0, 3], blur: 14, spread: 0, color: black(0.5 * shown) }.as_shape(rect, 22.0));
        ui.painter().circle_filled(center, 22.0, fill.gamma_multiply(shown));
        let caret = if forward { icon::CARET_RIGHT } else { icon::CARET_LEFT };
        ui.painter().text(center, Align2::CENTER_CENTER, caret, Weight::Line.font(20.0), glyph.gamma_multiply(shown));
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

/// Faces in circles, with a name and something below it.
pub fn faces(ui: &mut Ui, cx: &mut Cx, title: &str, people: &[(&str, &str, String, Option<ImageRef>)]) {
    if people.is_empty() {
        return;
    }
    const SIZE: Vec2 = vec2(112.0, 180.0);
    section_title(ui, title);
    ui.add_space(4.0);
    strip(ui, title, people.len(), SIZE, |ui, i| {
        let (id, name, role, image) = &people[i];
        let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
        let lift = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.15);
        let face = Rect::from_min_size(rect.min, Vec2::splat(SIZE.x)).expand(2.0 * lift);
        portrait(ui, cx, image.as_ref(), face);
        ui.painter().circle_stroke(face.center(), face.width() / 2.0, Stroke::new(1.0 + 1.5 * lift, white(0.08 + 0.85 * lift)));
        for (text, weight, size, color, y) in [(*name, Weight::Medium, 13.5, TEXT, 122.0), (role.as_str(), Weight::Regular, 12.5, white(0.6), 142.0)] {
            let line = layout(ui, text, weight, size, color, SIZE.x + 6.0, 1);
            ui.painter().galley(pos2(rect.center().x - line.size().x / 2.0, rect.top() + y), line, color);
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cx.actions.push(Action::Person { id: (*id).into(), name: (*name).into() });
        }
    });
    ui.add_space(20.0);
}

pub fn portrait(ui: &Ui, cx: &Cx, image: Option<&ImageRef>, face: Rect) {
    ui.painter().circle_filled(face.center(), face.width() / 2.0, SURFACE_HIGH);
    if !picture(ui, cx, image, face, face.width() / 2.0, 0.15, 1.0) && image.is_none() {
        ui.painter().text(face.center(), Align2::CENTER_CENTER, icon::USER, Weight::Line.font(face.width() * 0.33), FAINT);
    }
}

// ---- Messages ----

pub fn spinner(ui: &Ui, center: Pos2, radius: f32) {
    let time = ui.input(|i| i.time) as f32;
    let points: Vec<Pos2> = (0..=28)
        .map(|i| {
            let angle = time * 5.0 + i as f32 / 28.0 * 4.4;
            center + radius * vec2(angle.cos(), angle.sin())
        })
        .collect();
    ui.painter().circle_stroke(center, radius, Stroke::new(3.0, white(0.15)));
    ui.painter().add(Shape::line(points, Stroke::new(3.0, TEXT)));
    ui.ctx().request_repaint();
}

/// Says why a page is empty. Returns true when the user wants to try again.
pub fn trouble(ui: &mut Ui, cx: &mut Cx, error: &ApiError) -> bool {
    if *error == ApiError::SignedOut {
        cx.actions.push(Action::SignedOut);
    }
    message(ui, "That did not load", &error.to_string(), Some("Try again"))
}

pub fn message(ui: &mut Ui, title: &str, text: &str, button: Option<&str>) -> bool {
    let mut clicked = false;
    ui.add_space((ui.ctx().content_rect().height() * 0.32).max(40.0));
    ui.vertical_centered(|ui| {
        ui.set_max_width(460.0);
        ui.label(egui::RichText::new(title).font(Weight::Semibold.font(22.0)));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(text).size(15.0).color(DIM));
        if let Some(button) = button {
            ui.add_space(14.0);
            clicked = primary_button(ui, "", button).clicked();
        }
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
        assert_eq!(date("1965-04-03T22:00:00.0000000Z").as_deref(), Some("4 Apr 1965"));
        assert_eq!(date("2012-10-10T07:00:00Z").as_deref(), Some("10 Oct 2012"));
        assert_eq!(date("2019-13-12T00:00:00Z"), None);
        assert_eq!(date("soon"), None);
        assert_eq!(duration(5_400_000), "1 h 30 min");
        assert_eq!(duration(7_200_000), "2 h");
        assert_eq!(duration(10_000), "1 min");
    }
}
