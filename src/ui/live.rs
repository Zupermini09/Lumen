//! Live TV: what is on, the guide, the channels, and recordings.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CursorIcon, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::images::width_step;
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader, soon};
use crate::jellyfin::live::{Topic, day_name, local, time_of_day, time_span};
use crate::jellyfin::{ApiError, ImageRef, Item};

const HOUR: i64 = 3600;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

// ---- The channels, shared by every page ----

#[derive(Default)]
pub struct Tv {
    channels: Loader<Arc<Vec<Item>>>,
    asked: Option<Instant>,
    version: u64,
    /// The pictures of the channels' logos. Programs only know their channel.
    logos: HashMap<String, String>,
}

impl Cx {
    pub fn has_tv(&self) -> bool {
        self.libraries.iter().any(|l| l.collection_type.as_deref() == Some("livetv"))
    }

    /// All channels with what they show now. None until they have arrived.
    pub fn channels(&mut self) -> Option<Arc<Vec<Item>>> {
        if !self.has_tv() {
            return None;
        }
        let version = self.version();
        // What is on changes all the time.
        let age = self.tv.asked.map_or(Duration::MAX, |t| t.elapsed());
        let ended = || now() % 300 < 30 && age > Duration::from_secs(12);
        let old = age > Duration::from_secs(60) || version != self.tv.version || ended();
        if old && !self.tv.channels.loading() {
            self.tv.asked = Some(Instant::now());
            self.tv.version = version;
            let client = self.client.clone();
            self.tv.channels.reload(&self.ctx, move || client.channels().map(Arc::new));
        }
        let channels = self.tv.channels.get().cloned()?;
        if self.tv.logos.is_empty() {
            self.tv.logos = channels.iter().filter_map(|c| Some((c.id.clone(), c.image_tags.get("Primary")?.clone()))).collect();
        }
        Some(channels)
    }

    fn channels_error(&mut self) -> Option<ApiError> {
        self.tv.channels.error().cloned()
    }

    pub fn channel(&mut self, id: &str) -> Option<Item> {
        self.channels()?.iter().find(|c| c.id == id).cloned()
    }

    pub fn favor_channel(&mut self, channel: &Item) {
        let favorite = !channel.user_data.is_favorite;
        if let Some(channels) = self.tv.channels.get()
            && let Some(channel) = Arc::make_mut(channels).iter_mut().find(|c| c.id == channel.id)
        {
            channel.user_data.is_favorite = favorite;
        }
        self.set_favorite(&channel.id, favorite);
    }

    /// The channel a program is on.
    pub fn channel_of(&mut self, program: &Item) -> Option<Item> {
        let id = program.channel_id.clone()?;
        Some(self.channel(&id).unwrap_or_else(|| Item {
            id,
            name: program.channel_name.clone().unwrap_or_default(),
            kind: "TvChannel".into(),
            media_type: Some("Video".into()),
            ..Default::default()
        }))
    }

    /// Puts it first among the channels watched lately.
    pub fn remember_channel(&mut self, id: &str) {
        let recent = &mut self.settings.recent_channels;
        recent.retain(|c| c != id);
        recent.insert(0, id.to_owned());
        recent.truncate(12);
    }
}

// ---- Pieces ----

/// A channel's logo, whole and in the middle of `rect`, or its name.
pub fn channel_logo(ui: &Ui, cx: &Cx, channel: &Item, rect: Rect, alpha: f32) {
    let id = if channel.is_channel() { Some(&channel.id) } else { channel.channel_id.as_ref() };
    let tag = id.and_then(|id| cx.tv.logos.get(id));
    if let (Some(id), Some(tag)) = (id, tag) {
        // Close to the size it is painted in: thin letters do not survive being made much smaller here.
        let step = |points: f32| ((points * ui.ctx().pixels_per_point() * 1.3 / 40.0).ceil() as u32) * 40;
        let url = &cx.client.channel_logo_url(id, tag, (step(rect.width()), step(rect.height())));
        if let Some((texture, age)) = cx.images.logo(url) {
            let fade = (age / 0.25).min(1.0);
            if fade < 1.0 {
                ui.ctx().request_repaint();
            }
            let own = texture.resolution_vec2();
            // Square logos would look twice as big as wide ones.
            let size = own * (rect.width() / own.x).min(rect.height() / own.y);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), Rect::from_center_size(rect.center(), size), whole, Color32::WHITE.gamma_multiply(fade * alpha));
            return;
        }
        if !cx.images.logo_failed(url) {
            return;
        }
    }
    let name = if channel.is_channel() { &channel.name } else { channel.channel_name.as_deref().unwrap_or("") };
    let name = layout_centered(ui, name, Weight::Semibold, 14.0, white(0.86 * alpha), rect.width(), 2);
    ui.painter().galley(rect.center_top() + vec2(0.0, (rect.height() - name.size().y) / 2.0), name, TEXT);
}

/// "LIVE", for what is being broadcast this moment.
pub fn live_badge(ui: &Ui, corner: egui::Pos2) -> Rect {
    let galley = layout(ui, "LIVE", Weight::Bold, 11.0, Color32::BLACK, 60.0, 1);
    let rect = Rect::from_min_size(corner, vec2(galley.size().x + 14.0, 20.0));
    ui.painter().rect_filled(rect, 7.0, TEXT);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, Color32::BLACK);
    rect
}

/// A program's picture, when the server really has it: guides often name ones that are gone.
fn still(ui: &Ui, cx: &Cx, program: &Item, width: f32) -> Option<ImageRef> {
    let image = program.wide().or_else(|| program.poster())?;
    let url = cx.client.image_url(&image, width_step(width * ui.ctx().pixels_per_point()));
    (!cx.images.failed(&url)).then_some(image)
}

/// What is on or coming up, with its channel. A click watches what is on, and tells about the rest.
fn program_card(ui: &mut Ui, cx: &mut Cx, program: &Item, width: f32, now: i64) {
    let (space, response) = ui.allocate_exact_size(card_size(CardShape::Wide, width), Sense::click());
    if !ui.is_rect_visible(space) {
        return;
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", program.name, program.channel_name.as_deref().unwrap_or(""))));
    let rest = Rect::from_min_size(space.min, vec2(width, CardShape::Wide.height(width)));
    let active = response.hovered() || response.has_focus() || response.context_menu_opened();
    let lift = ui.ctx().animate_bool_with_time_and_easing(response.id.with("lift"), active, 0.18, egui::emath::easing::cubic_out);
    let rect = rest.expand2(rest.size() * 0.02 * lift);
    if lift > 0.0 {
        ui.painter().add(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: black(0.6 * lift) }.as_shape(rect, CARD_RADIUS));
    }
    let still = still(ui, cx, program, rect.width());
    ui.painter().rect_filled(rect, CARD_RADIUS, if still.is_some() { SURFACE } else { white(0.10) });
    if still.is_some() {
        picture(ui, cx, still.as_ref(), rect, CARD_RADIUS, 0.25, 1.0);
        // The logo, on something dark enough for white ones.
        let plate = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(66.0, 38.0));
        ui.painter().rect_filled(plate, 11.0, Color32::from_rgba_unmultiplied(24, 24, 27, 214));
        channel_logo(ui, cx, program, plate.shrink2(vec2(9.0, 7.0)), 1.0);
    } else {
        channel_logo(ui, cx, program, Rect::from_center_size(rect.center(), rect.size() * vec2(0.46, 0.42)), 1.0);
    }
    ui.painter().rect_stroke(rect, CARD_RADIUS, Stroke::new(1.0, white(0.07 + 0.2 * lift)), StrokeKind::Inside);
    let aired = program.aired(now);
    if let Some(aired) = aired {
        let bar = Rect::from_min_size(pos2(rect.left() + 14.0, rect.bottom() - 16.0), vec2(rect.width() - 28.0, 4.0));
        ui.painter().rect_filled(bar.expand(3.0), 5.0, black(0.38));
        progress_bar(ui.painter(), bar, aired);
    }
    if program.timer_id.is_some() {
        record_dot(ui, pos2(rect.right() - 20.0, rect.top() + 20.0));
    }
    if aired.is_some() && lift > 0.0 {
        ui.painter().circle_filled(rect.center(), 26.0, black(0.55 * lift));
        ui.painter().text(rect.center() + vec2(1.0, 0.0), Align2::CENTER_CENTER, icon::PLAY, Weight::Icon.font(24.0), white(lift));
    }
    let title = layout(ui, &program.name, Weight::Medium, 14.0, TEXT, width, 1);
    ui.painter().galley(pos2(space.left(), rest.bottom() + 9.0), title, TEXT);
    let channel = program.channel_name.as_deref().unwrap_or("");
    let line = layout(ui, &format!("{channel}, {}", time_span(program, now)), Weight::Regular, 13.0, DIM, width, 1);
    ui.painter().galley(pos2(space.left(), rest.bottom() + 28.0), line, DIM);
    if response.clicked() {
        match cx.channel_of(program).filter(|_| aired.is_some()) {
            Some(channel) => cx.actions.push(Action::Play(channel, None)),
            None => cx.actions.push(Action::Open(program.clone())),
        }
    }
    response.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_width(210.0);
        let Some(channel) = cx.channel_of(program) else { return };
        if menu_line(ui, icon::PLAY, &format!("Watch {}", channel.name)) {
            cx.actions.push(Action::Play(channel.clone(), None));
        }
        if menu_line(ui, icon::INFO, "About the program") {
            cx.actions.push(Action::Open(program.clone()));
        }
        favorite_line(ui, cx, &channel);
    });
}

fn favorite_line(ui: &mut Ui, cx: &mut Cx, channel: &Item) {
    if menu_line(ui, icon::HEART, if channel.user_data.is_favorite { "Remove from favorites" } else { "Favorite channel" }) {
        cx.favor_channel(channel);
    }
}

fn record_dot(ui: &Ui, center: egui::Pos2) {
    ui.painter().circle_filled(center, 9.0, black(0.6));
    ui.painter().circle_filled(center, 5.0, RED);
}

/// What a channel shows now, or the channel itself when nobody knows.
fn on_now(channel: &Item, now: i64) -> Item {
    let mut program = channel.current_program.as_deref().filter(|p| p.on_air(now)).cloned().unwrap_or_else(|| Item { name: channel.name.clone(), kind: "Program".into(), ..Default::default() });
    program.channel_id = Some(channel.id.clone());
    program.channel_name = Some(channel.name.clone());
    program
}

/// A row of programs; for channels without a guide a card that just plays them.
pub fn program_row(ui: &mut Ui, cx: &mut Cx, title: &str, programs: &[Item]) {
    if programs.is_empty() {
        return;
    }
    let now = now();
    section_title(ui, title);
    ui.add_space(4.0);
    let width = card_width(CardShape::Wide, ui.available_width());
    strip(ui, title, programs.len(), card_size(CardShape::Wide, width), |ui, i| program_card(ui, cx, &programs[i], width, now));
    ui.add_space(20.0);
}

/// What these channels show now, for other pages. The viewer's own channels come first.
pub fn on_now_row(ui: &mut Ui, cx: &mut Cx, title: &str, wanted: impl Fn(&Item) -> bool, limit: usize) {
    let Some(channels) = cx.channels() else { return };
    let now = now();
    let mut shown: Vec<&Item> = channels.iter().filter(|c| wanted(c)).collect();
    shown.sort_by_key(|c| {
        let recent = cx.settings.recent_channels.iter().position(|id| *id == c.id).unwrap_or(usize::MAX);
        (!c.user_data.is_favorite, recent, !c.current_program.as_deref().is_some_and(|p| p.on_air(now)))
    });
    let programs: Vec<Item> = shown.into_iter().take(limit).map(|c| on_now(c, now)).collect();
    program_row(ui, cx, title, &programs);
}

/// One channel: its logo, what is on, and what comes next.
pub fn channel_tile(ui: &mut Ui, cx: &mut Cx, channel: &Item, next: Option<&Item>, rect: Rect) {
    let now = now();
    let response = ui.interact(rect, ui.scope_id().with(("channel", &channel.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let on = channel.current_program.as_deref().filter(|p| p.on_air(now));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", channel.name, on.map_or("", |p| p.name.as_str()))));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
    ui.painter().rect_filled(rect, CARD_RADIUS, white(0.075 + 0.07 * hover));
    focus_ring(ui, &response, rect, CARD_RADIUS);
    let logo = Rect::from_min_size(rect.min, vec2(126.0, rect.height())).shrink2(vec2(20.0, 24.0));
    channel_logo(ui, cx, channel, logo, 1.0);

    let x = rect.left() + 134.0;
    let heart = Rect::from_center_size(pos2(rect.right() - 30.0, rect.top() + 28.0), Vec2::splat(36.0));
    let favorite = channel.user_data.is_favorite;
    let width = rect.right() - x - 20.0;
    let number = channel.channel_number();
    let name = if number.is_empty() { channel.name.clone() } else { format!("{number}   {}", channel.name) };
    let name = layout(ui, &name, Weight::Regular, 13.0, DIM, width - 40.0, 1);
    let title = layout(ui, on.map_or("No program information", |p| p.name.as_str()), Weight::Medium, 15.0, if on.is_some() { TEXT } else { DIM }, width, 1);
    let mut y = rect.top() + 14.0;
    ui.painter().galley(pos2(x, y), name, DIM);
    y += 20.0;
    ui.painter().galley(pos2(x, y), title, TEXT);
    y += 28.0;
    if let Some(on) = on
        && let (Some(aired), Some((_, end))) = (on.aired(now), on.airs())
    {
        let until = layout(ui, &format!("until {}", time_of_day(end)), Weight::Regular, 12.5, DIM, 90.0, 1);
        let bar = Rect::from_min_size(pos2(x, y + 7.0), vec2((width - until.size().x - 14.0).max(40.0), 3.0));
        progress_bar(ui.painter(), bar, aired);
        ui.painter().galley(pos2(bar.right() + 14.0, y), until, DIM);
        y += 21.0;
    }
    if let Some((next, start)) = next.and_then(|n| Some((n, n.airs()?.0))) {
        let line = layout(ui, &format!("{}  {}", time_of_day(start), next.name), Weight::Regular, 12.5, white(0.5), width, 1);
        ui.painter().galley(pos2(x, y), line, DIM);
    }
    if favorite || hover > 0.0 {
        let alpha = if favorite { 1.0 } else { hover };
        let pressed = at(ui, heart, |ui| {
            ui.multiply_opacity(alpha);
            icon_button(ui, icon::HEART, 36.0, if favorite { "Remove from favorites" } else { "Favorite" }, false, favorite).clicked()
        });
        if pressed {
            cx.favor_channel(channel);
        }
    }
    if response.clicked() {
        cx.actions.push(Action::Play(channel.clone(), None));
    }
    response.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_width(210.0);
        if menu_line(ui, icon::PLAY, "Watch") {
            cx.actions.push(Action::Play(channel.clone(), None));
        }
        if let Some(on) = on
            && menu_line(ui, icon::INFO, "About the program")
        {
            cx.actions.push(Action::Open(on.clone()));
        }
        favorite_line(ui, cx, channel);
    });
}

/// Channels below each other, in as many columns as fit.
pub fn channel_tiles(ui: &mut Ui, cx: &mut Cx, channels: &[Item], next: impl Fn(&Item) -> Option<Item>) {
    const HEIGHT: f32 = 118.0;
    const GAP: f32 = 14.0;
    let page = ui.available_width();
    let side = margin(page);
    let columns = ((page - side * 2.0 + GAP) / (390.0 + GAP)).floor().max(1.0) as usize;
    let width = (page - side * 2.0 - GAP * (columns - 1) as f32) / columns as f32;
    let lines = channels.len().div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(vec2(page, lines as f32 * (HEIGHT + GAP) + 16.0), Sense::hover());
    for (i, channel) in channels.iter().enumerate() {
        let place = area.min + vec2(side + (i % columns) as f32 * (width + GAP), (i / columns) as f32 * (HEIGHT + GAP));
        let rect = Rect::from_min_size(place, vec2(width, HEIGHT));
        if ui.is_rect_visible(rect) {
            channel_tile(ui, cx, channel, next(channel).as_ref(), rect);
        }
    }
}

// ---- The page ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Now,
    Guide,
    Channels,
    Recordings,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Now => "On now",
            Part::Guide => "Guide",
            Part::Channels => "Channels",
            Part::Recordings => "Recordings",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Favorites,
    Topic(Topic),
}

struct Taped {
    recordings: Vec<Item>,
    timers: Vec<Item>,
    series: Vec<Item>,
}

pub struct Live {
    part: Part,
    /// The next hours on every channel.
    soon: Loader<Vec<Item>>,
    soon_asked: Instant,
    taped: Loader<Taped>,
    find: String,
    favorites: bool,
    guide: Guide,
}

impl Live {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            part: Part::Now,
            soon: Self::load_soon(cx),
            soon_asked: Instant::now(),
            taped: Self::load_taped(cx),
            find: String::new(),
            favorites: false,
            guide: Guide::new(cx),
        }
    }

    fn load_soon(cx: &Cx) -> Loader<Vec<Item>> {
        cx.load(|c| c.programs(now(), now() + 8 * HOUR, None))
    }

    fn load_taped(cx: &Cx) -> Loader<Taped> {
        // Not everybody may see what is planned.
        cx.load(|c| Ok(Taped { recordings: c.recordings()?, timers: c.timers().unwrap_or_default(), series: c.series_timers().unwrap_or_default() }))
    }

    /// When a program ends, the next one is known here before the server is asked again.
    fn fill_in(&mut self, channels: Arc<Vec<Item>>) -> Arc<Vec<Item>> {
        let now = now();
        let on = |c: &Item| c.current_program.as_deref().is_some_and(|p| p.on_air(now));
        if channels.iter().all(on) {
            return channels;
        }
        let Some(programs) = self.soon.get() else { return channels };
        let on_air: HashMap<&String, &Item> = programs.iter().filter(|p| p.on_air(now)).filter_map(|p| Some((p.channel_id.as_ref()?, p))).collect();
        let mut channels = (*channels).clone();
        for channel in channels.iter_mut().filter(|c| !on(c)) {
            channel.current_program = on_air.get(&channel.id).map(|p| Box::new((*p).clone()));
        }
        Arc::new(channels)
    }

    fn header(&mut self, ui: &mut Ui, cx: &mut Cx) {
        const HEIGHT: f32 = 44.0;
        let page = ui.available_width();
        let side = margin(page);
        ui.add_space(NAV_HEIGHT + 20.0);
        let title = layout(ui, "Live TV", Weight::Bold, 34.0, TEXT, 400.0, 1);
        let mut parts = vec![Part::Now, Part::Guide, Part::Channels];
        if cx.can_record || self.taped.get().is_some_and(|t| !t.recordings.is_empty()) {
            parts.push(Part::Recordings);
        }
        let names: Vec<_> = parts.iter().map(|p| layout(ui, p.name(), Weight::Medium, 14.5, TEXT, 200.0, 1)).collect();
        let width = names.iter().map(|n| n.size().x + 32.0).sum::<f32>() + 8.0;
        // Beside the title when there is room, else below it.
        let beside = page - side * 2.0 > title.size().x + width + 30.0;
        let (space, _) = ui.allocate_exact_size(vec2(page, if beside { HEIGHT } else { HEIGHT * 2.0 + 10.0 }), Sense::hover());
        let title_size = title.size();
        ui.painter().galley(pos2(space.left() + side, space.top() + (HEIGHT - title_size.y) / 2.0), title, TEXT);
        let pill = if beside {
            Rect::from_min_size(pos2(space.right() - side - width, space.top()), vec2(width, HEIGHT))
        } else {
            Rect::from_min_size(pos2(space.left() + side, space.bottom() - HEIGHT), vec2(width, HEIGHT))
        };
        glass(ui, &cx.images, cx.behind.as_ref(), pill, HEIGHT / 2.0);
        at(ui, pill.shrink(4.0), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal_centered(|ui| {
                for (part, name) in parts.into_iter().zip(names) {
                    let current = part == self.part;
                    let (rect, response) = ui.allocate_exact_size(vec2(name.size().x + 32.0, HEIGHT - 8.0), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, current, part.name()));
                    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
                    ui.painter().rect_filled(rect, rect.height() / 2.0, white(if current { 0.20 } else { 0.10 * hover }));
                    focus_ring(ui, &response, rect.shrink(3.0), rect.height() / 2.0 - 3.0);
                    ui.painter().galley(rect.center() - name.size() / 2.0, name, TEXT);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.part = part;
                    }
                }
            });
        });
        ui.add_space(22.0);
    }

    fn on_now(&mut self, ui: &mut Ui, cx: &mut Cx, channels: &[Item]) {
        let now = now();
        let recent = cx.settings.recent_channels.clone();
        let favorites: Vec<Item> = channels.iter().filter(|c| c.user_data.is_favorite).map(|c| on_now(c, now)).collect();
        program_row(ui, cx, "Favorites", &favorites);
        let recent: Vec<Item> = recent.iter().filter_map(|id| channels.iter().find(|c| c.id == *id && !c.user_data.is_favorite)).map(|c| on_now(c, now)).collect();
        program_row(ui, cx, "Watched lately", &recent);
        let all: Vec<Item> = channels.iter().map(|c| on_now(c, now)).collect();
        program_row(ui, cx, "On now", &all);
        let Some(programs) = self.soon.get() else {
            if self.soon.loading() {
                let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                spinner(ui, space.center(), 14.0);
            }
            return;
        };
        for topic in Topic::ALL {
            let list = about(programs, topic, now);
            program_row(ui, cx, topic.name(), &list);
        }
    }

    fn channels(&mut self, ui: &mut Ui, cx: &mut Cx, channels: &[Item]) {
        let side = margin(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add_space(side);
            let (rect, _) = ui.allocate_exact_size(vec2(260.0_f32.min(ui.available_width() - 130.0), CHIP), Sense::hover());
            ui.painter().rect_filled(rect, CHIP / 2.0, white(0.12));
            ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, icon::MAGNIFYING_GLASS, Weight::Line.font(15.0), white(0.7));
            let font = Weight::Medium.font(14.0);
            let inner = Rect::from_min_max(pos2(rect.left() + 38.0, rect.top()), pos2(rect.right() - 14.0, rect.bottom()));
            let edit = egui::TextEdit::singleline(&mut self.find)
                .hint_text(egui::RichText::new("Name or number").font(font.clone()).color(white(0.5)))
                .font(font)
                .margin(egui::Margin::ZERO)
                .align(Align2::LEFT_CENTER)
                .desired_width(inner.width())
                .frame(egui::Frame::NONE);
            at(ui, inner, |ui| ui.put(inner, edit));
            chip_toggle(ui, "Favorites", &mut self.favorites);
        });
        ui.add_space(20.0);
        let wanted = self.find.trim().to_lowercase();
        let list: Vec<Item> = channels.iter().filter(|c| (!self.favorites || c.user_data.is_favorite) && matches(c, &wanted)).cloned().collect();
        if list.is_empty() {
            let text = if self.favorites && wanted.is_empty() { "Press the heart on a channel to keep it here." } else { "No channel has that name or number." };
            ui.horizontal(|ui| {
                ui.add_space(side);
                label(ui, text, Weight::Regular, 15.0, DIM, 1);
            });
            return;
        }
        let now = now();
        let programs = self.soon.get().map(|p| p.as_slice()).unwrap_or_default();
        channel_tiles(ui, cx, &list, |channel| programs.iter().find(|p| p.channel_id.as_ref() == Some(&channel.id) && p.airs().is_some_and(|(start, _)| start > now)).cloned());
    }

    fn recordings(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some(error) = self.taped.error().cloned() {
            if trouble(ui, cx, &error) {
                self.taped = Self::load_taped(cx);
            }
            return;
        }
        let Some(taped) = self.taped.get() else {
            spinner(ui, ui.max_rect().center_top() + vec2(0.0, 260.0), 20.0);
            return;
        };
        if taped.recordings.is_empty() && taped.timers.is_empty() && taped.series.is_empty() {
            message(ui, "No recordings", "Choose a program in the guide and press Record.", None);
            return;
        }
        row(ui, cx, "Recorded", Some(&taped.recordings), CardShape::Wide, true);
        let mut cancel = None;
        for (title, list, series) in [("Coming up", &taped.timers, false), ("Every episode", &taped.series, true)] {
            if list.is_empty() {
                continue;
            }
            section_title(ui, title);
            ui.add_space(10.0);
            let side = margin(ui.available_width());
            for timer in list {
                let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
                let rect = Rect::from_min_max(pos2(line.left() + side, line.top()), pos2((line.right() - side).min(line.left() + side + 900.0), line.bottom() - 8.0));
                ui.painter().rect_filled(rect, CARD_RADIUS, white(0.075));
                channel_logo(ui, cx, timer, Rect::from_min_size(rect.min, vec2(110.0, rect.height())).shrink2(vec2(18.0, 14.0)), 1.0);
                let x = rect.left() + 122.0;
                let width = rect.right() - x - 110.0;
                let channel = timer.channel_name.as_deref().unwrap_or("");
                let below = if series {
                    if channel.is_empty() { "All channels".to_owned() } else { channel.to_owned() }
                } else if timer.status.as_deref() == Some("InProgress") {
                    format!("Recording now, {channel}")
                } else {
                    let start = timer.airs().map_or(0, |a| a.0);
                    let day = if local(start).date_naive() == local(now()).date_naive() { "Today " } else { "" };
                    format!("{day}{}, {channel}", time_span(timer, now()))
                };
                let name = layout(ui, &timer.name, Weight::Medium, 15.0, TEXT, width, 1);
                ui.painter().galley(pos2(x, rect.top() + 11.0), name, TEXT);
                let below = layout(ui, &below, Weight::Regular, 13.0, DIM, width, 1);
                ui.painter().galley(pos2(x, rect.top() + 34.0), below, DIM);
                let button = Rect::from_min_max(pos2(rect.right() - 74.0, rect.center().y - 10.0), rect.right_bottom());
                if at(ui, button, |ui| ui.push_id(&timer.id, |ui| link(ui, if !series && timer.on_air(crate::ui::live::now()) { "Stop" } else { "Cancel" }, 14.0, DIM).clicked()).inner) {
                    cancel = Some((timer.id.clone(), series));
                }
            }
            ui.add_space(24.0);
        }
        if let Some((id, series)) = cancel {
            taped.timers.retain(|t| t.id != id);
            taped.series.retain(|t| t.id != id);
            cx.change(move |c| c.cancel_recording(&id, series));
        }
    }
}

/// By part of the name, or by the start of the number.
pub fn matches(channel: &Item, wanted: &str) -> bool {
    wanted.is_empty() || channel.name.to_lowercase().contains(wanted) || (!channel.channel_number().is_empty() && channel.channel_number().starts_with(wanted))
}

/// What is on first, then what comes; each program once.
fn about(programs: &[Item], topic: Topic, now: i64) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut list: Vec<Item> = programs.iter().filter(|p| p.airs().is_some_and(|(_, end)| end > now + 120) && p.about(topic) && seen.insert(p.name.clone())).take(24).cloned().collect();
    list.sort_by_key(|p| p.airs().map(|(start, _)| start.max(now)));
    list
}

impl Page for Live {
    fn refresh(&mut self, cx: &mut Cx) {
        self.taped = Self::load_taped(cx);
        cx.reload(&mut self.soon, |c| c.programs(now(), now() + 8 * HOUR, None));
        self.guide.forget();
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        glow(ui, cx);
        soon(ui, 15_000);
        if self.soon_asked.elapsed() > Duration::from_secs(600) {
            self.soon_asked = Instant::now();
            cx.reload(&mut self.soon, |c| c.programs(now(), now() + 8 * HOUR, None));
        }
        let Some(channels) = cx.channels() else {
            if let Some(error) = cx.channels_error() {
                if trouble(ui, cx, &error) {
                    cx.tv = Tv::default();
                }
            } else {
                spinner(ui, ui.max_rect().center(), 20.0);
            }
            return 0.0;
        };
        let channels = self.fill_in(channels);
        if channels.is_empty() {
            message(ui, "No channels yet", "Whoever runs the server can add a TV tuner or a channel list under Live TV in Jellyfin.", None);
            return 0.0;
        }
        if self.part == Part::Guide {
            self.header(ui, cx);
            self.guide.show(ui, cx, &channels);
            return 0.0;
        }
        let output = ScrollArea::vertical().id_salt(self.part.name()).auto_shrink(false).show(ui, |ui| {
            self.header(ui, cx);
            match self.part {
                Part::Now => self.on_now(ui, cx, &channels),
                Part::Channels => self.channels(ui, cx, &channels),
                _ => self.recordings(ui, cx),
            }
            ui.add_space(30.0);
        });
        output.state.clamped_offset().y
    }
}

// ---- The guide ----

/// How much is fetched at once.
const SPAN: i64 = 6 * HOUR;
/// The width of an hour, and the height of a channel.
const WIDE: f32 = 300.0;
const LINE: f32 = 70.0;

struct Guide {
    /// Where the guide begins.
    from: i64,
    until: Loader<i64>,
    /// By channel, for every stretch of time looked at.
    spans: HashMap<i64, Loader<HashMap<String, Vec<Item>>>>,
    show: Show,
    /// Where it is going, in points from the left.
    goal: Option<f32>,
    at: f32,
}

impl Guide {
    fn new(cx: &Cx) -> Self {
        Self { from: now().div_euclid(1800) * 1800, until: cx.load(|c| c.guide_end()), spans: HashMap::new(), show: Show::All, goal: None, at: 0.0 }
    }

    fn forget(&mut self) {
        self.spans.clear();
    }

    fn time_at(&self, x: f32) -> i64 {
        self.from + (x / WIDE * HOUR as f32) as i64
    }

    fn place(&self, time: i64) -> f32 {
        (time - self.from) as f32 / HOUR as f32 * WIDE
    }

    fn load(&mut self, cx: &Cx, span: i64) {
        let from = self.from + span * SPAN;
        self.spans.entry(span).or_insert_with(|| {
            cx.load(move |c| {
                let mut lines: HashMap<String, Vec<Item>> = HashMap::new();
                for program in c.programs(from, from + SPAN, None)? {
                    if let Some(channel) = program.channel_id.clone() {
                        lines.entry(channel).or_default().push(program);
                    }
                }
                Ok(lines)
            })
        });
    }

    /// The day, the hours, and which channels.
    fn choices(&mut self, ui: &mut Ui, end: i64) {
        let side = margin(ui.available_width());
        let now = now();
        let first = self.time_at(self.goal.unwrap_or(self.at));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add_space(side);
            chip_dropdown(ui, &day_name(first, now), |ui| {
                for day in 0..=(end - self.from) / (24 * HOUR) {
                    let time = now + day * 24 * HOUR;
                    let name = day_name(time, now);
                    if choice(ui, &name, name == day_name(first, now)) {
                        // The same time of day; today that is now at the earliest.
                        let clock = (first - self.from).rem_euclid(24 * HOUR);
                        self.goal = Some(self.place(if day == 0 { self.from } else { self.from + day * 24 * HOUR + clock % (24 * HOUR) }));
                    }
                }
            });
            if chip_icon(ui, icon::CARET_LEFT, "Earlier").clicked() {
                self.goal = Some(self.goal.unwrap_or(self.at) - 2.0 * WIDE);
            }
            if chip_icon(ui, icon::CARET_RIGHT, "Later").clicked() {
                self.goal = Some(self.goal.unwrap_or(self.at) + 2.0 * WIDE);
            }
            if self.at > 40.0 && link(ui, "Now", 14.5, TEXT).clicked() {
                self.goal = Some(0.0);
            }
            if ui.available_width() > 230.0 {
                let evening = evening(first, now);
                if evening < end && (self.place(evening) - self.goal.unwrap_or(self.at)).abs() > 40.0 && link(ui, "20:00", 14.5, TEXT).clicked() {
                    self.goal = Some(self.place(evening));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(side);
                let name = match self.show {
                    Show::All => "All channels",
                    Show::Favorites => "Favorites",
                    Show::Topic(topic) => topic.name(),
                };
                chip_dropdown(ui, name, |ui| {
                    let choices = [(Show::All, "All channels"), (Show::Favorites, "Favorites")].into_iter().chain(Topic::ALL.map(|t| (Show::Topic(t), t.name())));
                    for (show, name) in choices {
                        if choice(ui, name, self.show == show) {
                            self.show = show;
                        }
                    }
                });
            });
        });
        ui.add_space(16.0);
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx, channels: &[Item]) {
        let end = self.until.get().copied().unwrap_or(0).max(self.from + 24 * HOUR);
        self.choices(ui, end);
        let side = margin(ui.available_width());
        let logos = if ui.available_width() > 800.0 { 148.0 } else { 96.0 };
        const HOURS: f32 = 34.0;
        let whole = Rect::from_min_max(ui.cursor().min, ui.max_rect().max);
        let body = Rect::from_min_max(whole.min + vec2(side + logos, HOURS), whole.max);
        let list: Vec<&Item> = channels.iter().filter(|c| self.show != Show::Favorites || c.user_data.is_favorite).collect();
        if list.is_empty() {
            at(ui, Rect::from_min_max(whole.min + vec2(side, 20.0), whole.max), |ui| label(ui, "Press the heart on a channel to keep it here.", Weight::Regular, 15.0, DIM, 1));
            return;
        }
        let size = vec2(self.place(end) + 40.0, list.len() as f32 * LINE + 30.0);

        // Glide to where a button points.
        let mut scroll = ScrollArea::both()
            .id_salt("guide")
            .auto_shrink(false)
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() })
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(goal) = self.goal {
            let goal = goal.clamp(0.0, (size.x - body.width()).max(0.0));
            let next = self.at + (goal - self.at) * (1.0 - (-14.0 * ui.input(|i| i.stable_dt).min(0.05)).exp());
            let there = (goal - next).abs() < 1.0;
            scroll = scroll.horizontal_scroll_offset(if there { goal } else { next });
            self.goal = (!there).then_some(goal);
            ui.ctx().request_repaint();
        }
        let now = now();
        let output = at(ui, body, |ui| {
            scroll.show_viewport(ui, |ui, view| {
                ui.set_min_size(size);
                let origin = ui.max_rect().min;
                let spans = self.time_at(view.left()).max(self.from)..self.time_at(view.right());
                let (first, last) = ((spans.start - self.from) / SPAN, (spans.end - self.from) / SPAN);
                // Moving fast past days should not ask for all of them.
                if self.goal.is_none() {
                    for span in first..=last {
                        self.load(cx, span);
                    }
                    self.load(cx, last + 1);
                }
                for (line, channel) in list.iter().enumerate() {
                    let y = origin.y + line as f32 * LINE;
                    let strip = Rect::from_min_size(pos2(origin.x + view.left(), y), vec2(view.width(), LINE));
                    if !ui.is_rect_visible(strip) {
                        continue;
                    }
                    self.line(ui, cx, channel, (first, last), (origin.x, strip), now);
                }
                view.min
            })
        });
        let offset = output.inner;
        self.at = offset.x;
        if ui.rect_contains_pointer(body) && ui.input(|i| i.smooth_scroll_delta().x != 0.0 || i.pointer.any_down()) {
            self.goal = None;
        }

        // The hours above and the channels to the left stay where they are.
        let head = Rect::from_min_max(pos2(body.left(), whole.top()), pos2(whole.right(), body.top()));
        let painter = ui.painter().with_clip_rect(head);
        let left = output.inner_rect.left() - self.at;
        let half = WIDE / 2.0;
        for i in (self.at / half).floor() as i64..=((self.at + body.width()) / half).ceil() as i64 {
            let time = self.from + i * HOUR / 2;
            let text = layout(ui, &time_of_day(time), Weight::Medium, 13.0, DIM, 80.0, 1);
            // The time it is now stands in front.
            if (i as f32 * half + 18.0 - self.place(now)).abs() > 46.0 {
                painter.galley(pos2(left + i as f32 * half + 2.0, head.top() + 4.0), text, DIM);
            }
        }
        let x = left + self.place(now);
        if x >= body.left() - 1.0 {
            let painter = ui.painter().with_clip_rect(whole);
            let time = layout(ui, &time_of_day(now), Weight::Semibold, 12.5, Color32::BLACK, 80.0, 1);
            let pill = Rect::from_center_size(pos2(x.max(body.left() + 26.0), head.top() + 13.0), vec2(time.size().x + 16.0, 22.0));
            painter.rect_filled(Rect::from_min_max(pos2(x - 1.0, body.top() - 14.0), pos2(x + 1.0, body.top() - 5.0)), 1.0, TEXT);
            painter.rect_filled(pill, 11.0, TEXT);
            painter.galley(pill.center() - time.size() / 2.0, time, Color32::BLACK);
        }
        let column = Rect::from_min_max(pos2(whole.left(), body.top()), pos2(body.left(), body.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(column).id_salt("logos"));
        child.set_clip_rect(column.intersect(ui.clip_rect()));
        for (line, channel) in list.iter().enumerate() {
            let y = body.top() + line as f32 * LINE - offset.y;
            let rect = Rect::from_min_size(pos2(column.left() + side, y), vec2(logos - 10.0, LINE - 6.0));
            if !child.is_rect_visible(rect) {
                continue;
            }
            let response = child.interact(rect, child.scope_id().with(&channel.id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Watch {}", channel.name)));
            let hover = child.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
            child.painter().rect_filled(rect, 14.0, white(0.10 * hover));
            channel_logo(&child, cx, channel, rect.shrink2(vec2(rect.width() * 0.16, 14.0)), 1.0);
            let number = if channel.channel_number().is_empty() { String::new() } else { format!("{}  ", channel.channel_number()) };
            let response = response.on_hover_text(format!("{number}{}", channel.name));
            if response.clicked() {
                cx.actions.push(Action::Play((*channel).clone(), None));
            }
            response.context_menu(|ui| {
                ui.set_width(210.0);
                favorite_line(ui, cx, channel);
            });
        }
    }

    /// One channel's programs.
    fn line(&mut self, ui: &mut Ui, cx: &mut Cx, channel: &Item, (first, last): (i64, i64), (origin, strip): (f32, Rect), now: i64) {
        let (from, topic) = (self.from, self.show);
        let place = |time: i64| origin + (time - from) as f32 / HOUR as f32 * WIDE;
        let mut any = false;
        let mut waiting = false;
        for span in first..=last {
            let Some(loader) = self.spans.get_mut(&span) else {
                waiting = true;
                continue;
            };
            let Some(lines) = loader.get() else {
                waiting |= loader.loading();
                continue;
            };
            for program in lines.get(&channel.id).map(|l| l.as_slice()).unwrap_or_default() {
                let Some((start, end)) = program.airs() else { continue };
                // What reaches over from the stretch before was drawn there.
                if span > first && start < from + span * SPAN {
                    any = true;
                    continue;
                }
                let rect = Rect::from_min_max(pos2(place(start).max(origin) + 2.0, strip.top()), pos2(place(end) - 2.0, strip.bottom() - 6.0));
                if rect.width() < 1.0 || !rect.intersects(strip) {
                    continue;
                }
                any = true;
                let on = program.on_air(now);
                let fits = !matches!(topic, Show::Topic(t) if !program.about(t));
                cell(ui, cx, program, rect, strip, on.then(|| place(now)), if fits { 1.0 } else { 0.28 });
            }
        }
        if !any {
            let rect = strip.shrink2(vec2(2.0, 0.0)).with_max_y(strip.bottom() - 6.0);
            ui.painter().rect_filled(rect, 14.0, white(0.03));
            if !waiting {
                let text = layout(ui, "No program information", Weight::Regular, 13.5, FAINT, rect.width() - 30.0, 1);
                ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - text.size().y / 2.0), text, FAINT);
            }
        }
    }
}

/// Eight in the evening of the day that is shown, or of the next one when that has passed.
fn evening(shown: i64, now: i64) -> i64 {
    let day = local(shown).date_naive();
    let at = |day: chrono::NaiveDate| day.and_hms_opt(20, 0, 0).and_then(|t| t.and_local_timezone(chrono::Local).earliest()).map_or(shown, |t| t.timestamp());
    let evening = at(day);
    if evening + HOUR < now { at(day.succ_opt().unwrap_or(day)) } else { evening }
}

fn cell(ui: &mut Ui, cx: &mut Cx, program: &Item, rect: Rect, strip: Rect, on: Option<f32>, alpha: f32) {
    let response = ui.interact(rect.intersect(strip), ui.scope_id().with(("program", &program.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &program.name));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.1);
    let fill = if on.is_some() { 0.11 } else { 0.065 };
    ui.painter().rect_filled(rect, 14.0, white((fill + 0.08 * hover) * alpha.max(0.5)));
    // What has gone by is lighter.
    if let Some(x) = on {
        let clip = ui.clip_rect().intersect(rect.with_max_x(x));
        ui.painter().with_clip_rect(clip).rect_filled(rect, 14.0, white(0.10 * alpha.max(0.5)));
        ui.painter().with_clip_rect(ui.clip_rect().intersect(rect)).rect_filled(Rect::from_x_y_ranges(x - 1.0..=x + 1.0, rect.y_range()), 0.0, white(0.30));
    }
    focus_ring(ui, &response, rect.shrink(3.0), 11.0);
    // The name stays in sight while the program is.
    let left = rect.left().max(strip.left()) + 13.0;
    let room = rect.right() - left - 10.0;
    if room > 26.0 {
        let name = layout(ui, &program.name, Weight::Medium, 14.0, white(0.96 * alpha), room, 1);
        ui.painter().galley(pos2(left, rect.top() + 11.0), name, TEXT);
        let start = program.airs().map(|a| time_of_day(a.0)).unwrap_or_default();
        let part = program.part();
        let below = if part.is_empty() { start } else { format!("{start}  {part}") };
        let below = layout(ui, &below, Weight::Regular, 12.5, white(0.58 * alpha), room, 1);
        ui.painter().galley(pos2(left, rect.top() + 32.0), below, DIM);
    }
    if program.timer_id.is_some() && rect.right() - 18.0 > strip.left() {
        record_dot(ui, pos2(rect.right() - 16.0, rect.top() + 16.0));
    }
    if response.clicked() {
        cx.actions.push(Action::Open(program.clone()));
    }
}

// ---- About one program ----

pub struct Sheet {
    program: Item,
    full: Loader<Item>,
    later: Loader<Vec<Item>>,
    /// Starting or cancelling a recording.
    work: Loader<()>,
}

impl Sheet {
    pub fn new(cx: &Cx, program: Item) -> Self {
        let (id, name, this) = (program.id.clone(), program.name.clone(), program.id.clone());
        Self {
            full: cx.load(move |c| c.program(&id)),
            later: cx.load(move |c| Ok(c.search_programs(&name)?.into_iter().filter(|p| p.name == name && p.id != this).take(4).collect())),
            work: Loader::default(),
            program,
        }
    }

    /// Returns false when it is done with.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        if self.work.take_ready().is_some() {
            let id = self.program.id.clone();
            cx.reload(&mut self.full, move |c| c.program(&id));
            cx.changes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(full) = self.full.get() {
            self.program = full.clone();
        }
        let screen = ui.max_rect();
        let width = 620.0_f32.min(screen.width() - 40.0);
        let frame = egui::Frame::new().fill(Color32::from_rgb(34, 34, 38)).stroke(Stroke::new(1.0, white(0.13))).corner_radius(30.0);
        let mut keep = true;
        let mut other = None;
        let modal = egui::Modal::new(egui::Id::unique("program")).frame(frame).backdrop_color(black(0.6)).show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ScrollArea::vertical().max_height(screen.height() - 60.0).min_scrolled_height(screen.height() - 60.0).show(ui, |ui| {
                other = self.contents(ui, cx, width, &mut keep);
            });
        });
        if let Some(program) = other {
            *self = Self::new(cx, program);
        }
        keep && !modal.should_close()
    }

    fn contents(&mut self, ui: &mut Ui, cx: &mut Cx, width: f32, keep: &mut bool) -> Option<Item> {
        const INSET: f32 = 28.0;
        let program = self.program.clone();
        let now = now();
        let channel = cx.channel_of(&program);
        let still = still(ui, cx, &program, width);
        let top = ui.cursor().min;
        if still.is_some() {
            let (rect, _) = ui.allocate_exact_size(vec2(width, (width * 0.46).min(300.0)), Sense::hover());
            picture(ui, cx, still.as_ref(), rect, 30.0, 0.25, 1.0);
            gradient(ui.painter(), Rect::from_min_max(pos2(rect.left(), rect.bottom() - 130.0), rect.max), Color32::TRANSPARENT, Color32::from_rgb(34, 34, 38), false);
            ui.add_space(-6.0);
        } else {
            ui.add_space(INSET);
        }
        let mut other = None;
        egui::Frame::new().inner_margin(egui::Margin { left: INSET as i8, right: INSET as i8, top: 0, bottom: INSET as i8 }).show(ui, |ui| {
            let room = width - INSET * 2.0;
            ui.set_width(room);
            let title = layout(ui, &program.name, Weight::Bold, 27.0, TEXT, room - if still.is_some() { 0.0 } else { 50.0 }, 3);
            let (rect, _) = ui.allocate_exact_size(vec2(room, title.size().y), Sense::hover());
            ui.painter().galley(rect.min, title, TEXT);
            let part = program.part();
            if !part.is_empty() {
                ui.add_space(4.0);
                label(ui, &part, Weight::Medium, 15.0, white(0.8), 2);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if program.channel_id.as_ref().is_some_and(|id| cx.tv.logos.contains_key(id)) {
                    let (logo, _) = ui.allocate_exact_size(vec2(64.0, 34.0), Sense::hover());
                    channel_logo(ui, cx, &program, logo, 1.0);
                }
                let name = program.channel_name.as_deref().unwrap_or("");
                let day = if program.airs().is_some_and(|(start, _)| start > now && local(start).date_naive() == local(now).date_naive()) { "Today " } else { "" };
                label(ui, &format!("{name}   {day}{}", time_span(&program, now)), Weight::Medium, 14.5, white(0.86), 1);
                if program.is_live == Some(true) {
                    tag(ui, "Live");
                }
                if program.is_premiere == Some(true) {
                    tag(ui, "New");
                } else if program.is_repeat == Some(true) {
                    tag(ui, "Repeat");
                }
            });
            if let Some(aired) = program.aired(now) {
                ui.add_space(14.0);
                let (bar, _) = ui.allocate_exact_size(vec2(room, 4.0), Sense::hover());
                progress_bar(ui.painter(), bar, aired);
            }
            ui.add_space(20.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                if let Some(channel) = &channel
                    && primary_button(ui, icon::PLAY, if program.on_air(now) { "Watch".to_owned() } else { format!("Watch {}", channel.name) }.as_str()).clicked()
                {
                    cx.actions.push(Action::Play(channel.clone(), None));
                    *keep = false;
                }
                let over = program.airs().is_none_or(|(_, end)| end <= now);
                if cx.can_record && !over && !self.work.loading() {
                    let id = program.id.clone();
                    match program.timer_id.clone() {
                        Some(timer) => {
                            if quiet_button(ui, icon::STOP, if program.on_air(now) { "Stop recording" } else { "Don't record" }).clicked() {
                                self.work = cx.load(move |c| c.cancel_recording(&timer, false));
                            }
                        }
                        None => {
                            if quiet_button(ui, icon::RECORD, "Record").clicked() {
                                self.work = cx.load(move |c| c.record(&id, false));
                            }
                        }
                    }
                    let id = program.id.clone();
                    if let Some(timer) = program.series_timer_id.clone() {
                        if quiet_button(ui, "", "Stop recording every episode").clicked() {
                            self.work = cx.load(move |c| c.cancel_recording(&timer, true));
                        }
                    } else if program.is_series == Some(true) && quiet_button(ui, icon::STACK, "Record every episode").clicked() {
                        self.work = cx.load(move |c| c.record(&id, true));
                    }
                }
            });
            if let Some(error) = self.work.error() {
                ui.add_space(12.0);
                label(ui, &format!("That did not work. {error}"), Weight::Regular, 14.0, RED, 3);
            }
            if let Some(overview) = program.overview.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
                ui.add_space(20.0);
                label(ui, overview, Weight::Regular, 15.0, white(0.86), 14);
            }
            if !program.genres.is_empty() {
                ui.add_space(12.0);
                label(ui, &program.genres.iter().take(4).cloned().collect::<Vec<_>>().join(", "), Weight::Regular, 13.0, DIM, 1);
            }
            let later = self.later.get().map(|l| l.to_vec()).unwrap_or_default();
            if !later.is_empty() {
                ui.add_space(22.0);
                label(ui, "Also on", Weight::Semibold, 15.0, TEXT, 1);
                ui.add_space(6.0);
                for showing in later {
                    let (rect, response) = ui.allocate_exact_size(vec2(room, 40.0), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, time_span(&showing, now)));
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_filled(rect.expand2(vec2(10.0, 0.0)), 12.0, white(0.08));
                    }
                    let start = showing.airs().map_or(now, |a| a.0);
                    let time = layout(ui, &format!("{} {}", day_name(start, now), time_of_day(start)), Weight::Medium, 14.0, TEXT, 220.0, 1);
                    ui.painter().galley(pos2(rect.left(), rect.center().y - time.size().y / 2.0), time, TEXT);
                    let line = format!("{}   {}", showing.channel_name.as_deref().unwrap_or(""), showing.part());
                    let line = layout(ui, line.trim(), Weight::Regular, 14.0, DIM, room - 200.0, 1);
                    ui.painter().galley(pos2(rect.left() + 200.0, rect.center().y - line.size().y / 2.0), line, DIM);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        other = Some(showing);
                    }
                }
            }
        });
        let close = Rect::from_min_size(top + vec2(width - 56.0, 16.0), Vec2::splat(40.0));
        ui.painter().circle_filled(close.center(), 20.0, Color32::from_rgba_unmultiplied(24, 24, 27, 190));
        if at(ui, close, |ui| icon_button(ui, icon::X, 40.0, "Close", false, false)).clicked() {
            *keep = false;
        }
        other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, start: i64, minutes: i64, genre: &str) -> Item {
        let stamp = |t: i64| local(t).to_rfc3339();
        Item { id: format!("{name}{start}"), name: name.into(), kind: "Program".into(), start_date: Some(stamp(start)), end_date: Some(stamp(start + minutes * 60)), genres: vec![genre.into()], ..Default::default() }
    }

    #[test]
    fn a_topic_lists_each_program_once() {
        let now = 1_800_000_000;
        let list = [program("Nyheter", now - 600, 30, "News"), program("Nyheter", now + 7200, 30, "News"), program("Vær", now + 60, 10, "News"), program("Gamle nytt", now - 7200, 30, "News"), program("Elf", now, 100, "Film")];
        let names: Vec<String> = about(&list, Topic::News, now).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Nyheter", "Vær"]);
    }

    #[test]
    fn channels_are_found_by_name_and_number() {
        let channel = Item { name: "NRK3".into(), number: Some("13".into()), ..Default::default() };
        assert!(matches(&channel, "") && matches(&channel, "nrk") && matches(&channel, "1") && matches(&channel, "13"));
        assert!(!matches(&channel, "tv 2") && !matches(&channel, "31"));
        assert!(!matches(&Item { name: "Viasat".into(), ..Default::default() }, "3"));
    }

    #[test]
    fn the_evening_is_never_long_gone() {
        let now = chrono::Local::now().timestamp();
        let evening = evening(now, now);
        assert_eq!(time_of_day(evening), "20:00");
        assert!(evening > now - HOUR - 1 && evening < now + 26 * HOUR);
    }
}
