//! Watching: the picture, and controls that get out of the way.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Key, OpenUrl, PointerButton, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, ViewportCommand,
    epaint::RectShape, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::images::width_step;
use super::live::channel_logo;
use super::settings::QUALITIES;
use super::theme::*;
use super::widgets::*;
use super::{Cx, loader::Loader, soon, window_drag};
use crate::config::{Settings, SkipMode};
use crate::jellyfin::playback::Reporter;
use crate::jellyfin::{Item, TICKS_PER_MS, Track};
use crate::player::render;
use crate::session::{EngineAdvice, Failure, Session, same_language};

const HIDE_AFTER: Duration = Duration::from_millis(2600);
const COUNTDOWN: f32 = 10.0;
/// The buttons at the bottom, the time line above them, and the space below.
const ROW: f32 = 60.0;
const LINE: f32 = 44.0;
const EDGE: f32 = 22.0;
/// Below this width the big buttons sit in the middle of the picture, as on a phone.
const NARROW: f32 = 720.0;
/// A line in the list of episodes.
const EPISODE: f32 = 68.0;

/// What the keyboard does here.
pub const KEYS: &[(&str, &str)] = &[
    ("Space, K", "Pause"),
    ("← →", "Skip back, forward"),
    ("J, L", "30 seconds back, forward"),
    ("PgUp, PgDn", "Chapter before, after"),
    ("N", "Next episode"),
    ("Enter", "Skip intro, play next"),
    ("↑ ↓, wheel", "Volume"),
    ("M", "Sound off, on"),
    ("[ ]", "Slower, faster"),
    ("F, double click", "Full screen"),
    ("S, C", "Next subtitles"),
    ("G, H", "Subtitles earlier, later"),
    ("Shift G, H", "Sound earlier, later"),
    ("T, A", "Sound and subtitles"),
    ("PgUp, PgDn", "TV: channel up, down"),
    ("0 to 9", "TV: channel by number"),
    ("P", "TV: the channel before"),
    ("Q", "Quality and speed"),
    ("X", "Chapters"),
    ("E", "Episodes, TV channels"),
    ("?, F1", "These keys"),
    ("Esc", "Close menu, then video"),
    ("Backspace", "Close the video"),
];

/// Where the picture made for the glass is kept.
pub fn soft_video() -> egui::Id {
    egui::Id::unique("soft video")
}

#[allow(clippy::large_enum_variant)]
pub enum Exit {
    Close,
    Play(Item),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Tracks,
    Options,
    Chapters,
    Episodes,
    Channels,
    Keys,
}

pub struct PlayerPage {
    session: Session,
    settings: Settings,
    full: Loader<Item>,
    next: Loader<Option<Item>>,
    active: Instant,
    pointer: Option<Pos2>,
    panel: Option<Panel>,
    /// Where the handle is held while dragging, 0 to 1.
    scrub: Option<f32>,
    /// A short sign in the middle: paused, 10 seconds back ...
    flash: Option<(String, Instant)>,
    /// The next episode is coming up since.
    countdown: Option<Instant>,
    /// Where the preview above the time line is in this frame.
    previewed: Option<Rect>,
    stay: bool,
    skipped: Option<i64>,
    awake: Option<keepawake::KeepAwake>,
    fullscreen: bool,
    details: bool,
    /// For the list of episodes.
    seasons: Loader<Vec<Item>>,
    season: Option<String>,
    episodes: Loader<Vec<Item>>,
    /// Scrolled, but not yet enough to change the volume.
    wheel: f32,
    /// What the glass lets through.
    behind: Option<Behind>,
    /// Enter was pressed: take what is on offer.
    accept: bool,
    /// Nothing to see since.
    waiting: Option<Instant>,
    /// The channel to go to, once the viewer has stopped at it.
    zap: Option<(Item, Instant)>,
    /// A channel number being typed.
    number: String,
    /// The channel watched before this one.
    before: Option<String>,
    find: String,
}

impl PlayerPage {
    pub fn new(cx: &mut Cx, reporter: Arc<Reporter>, item: Item, start_ms: i64) -> Self {
        let ctx = cx.ctx.clone();
        let id = item.id.clone();
        let episode = item.clone();
        let picks = cx.picks_for(&item);
        let before = if item.is_channel() {
            let before = cx.settings.recent_channels.iter().find(|c| **c != item.id).cloned();
            cx.remember_channel(&item.id);
            before
        } else {
            None
        };
        let session = Session::new(cx.client.clone(), cx.engines.clone(), reporter, &cx.settings, (item, start_ms, picks), move || ctx.request_repaint());
        Self {
            session,
            settings: cx.settings.clone(),
            full: cx.load(move |c| c.item(&id)),
            next: cx.load(move |c| if episode.is("Episode") { c.episode_after(&episode) } else { Ok(None) }),
            active: Instant::now(),
            pointer: None,
            panel: None,
            scrub: None,
            flash: None,
            countdown: None,
            previewed: None,
            stay: false,
            skipped: None,
            awake: None,
            fullscreen: false,
            details: false,
            seasons: Loader::default(),
            season: None,
            episodes: Loader::default(),
            wheel: 0.0,
            behind: None,
            accept: false,
            waiting: None,
            zap: None,
            number: String::new(),
            before,
            find: String::new(),
        }
    }

    pub fn title(&self) -> String {
        let item = &self.session.item;
        if item.is("Episode") { format!("{} – {}", item.headline(), item.subtitle()) } else { item.name.clone() }
    }

    pub fn volume(&self) -> u32 {
        self.session.volume
    }

    /// Whether the next video should start in full screen too.
    pub fn leave_fullscreen_to_next(&mut self) -> bool {
        self.fullscreen
    }

    pub fn keep_fullscreen(&mut self, full: bool) {
        self.fullscreen = full;
    }

    fn close(&mut self, ui: &Ui) -> Option<Exit> {
        if self.fullscreen {
            ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        ui.ctx().request_repaint();
        Some(Exit::Close)
    }

    fn set_fullscreen(&mut self, ui: &Ui, full: bool) {
        self.fullscreen = full;
        ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(full));
    }

    fn sign(&mut self, text: impl Into<String>) {
        self.flash = Some((text.into(), Instant::now()));
    }

    fn step(&mut self, seconds: i64) {
        if self.session.live {
            return;
        }
        self.session.skip(seconds * 1000);
        self.sign(if seconds < 0 { icon::REWIND } else { icon::FAST_FORWARD });
        self.active = Instant::now();
    }

    fn pause(&mut self) {
        self.session.toggle_pause();
        self.sign(if self.session.paused() { icon::PAUSE } else { icon::PLAY });
        self.active = Instant::now();
    }

    fn change_volume(&mut self, by: i32) {
        let volume = (self.session.volume as i32 + by).clamp(0, 100) as u32;
        self.session.set_volume(volume, false);
        self.session.say(format!("Volume {volume}%"));
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Exit> {
        self.session.tick();
        self.keep_awake();
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);

        if let Some(exit) = self.zapping(ui) {
            return Some(exit);
        }
        if let Some(failure) = self.session.failure().cloned() {
            return self.failure(ui, cx, &failure);
        }
        if let Some((sink, plan)) = self.session.picture() {
            let shape = plan.source.video().and_then(|v| v.aspect_ratio.as_deref()).and_then(ratio);
            let pixels = (plan.hint.width > 0).then(|| plan.hint.width as f32 / plan.hint.height.max(1) as f32);
            let aspect = shape.or(pixels).unwrap_or(16.0 / 9.0);
            let rect = render::paint(ui.painter(), area, sink, plan.hint, aspect);
            let soft = ui.data(|d| d.get_temp::<egui::TextureId>(soft_video()));
            self.behind = Some(Behind { rect, layers: Vec::new(), dim: false, video: soft });
        }
        if self.session.item.is_audio() || self.session.picture().is_none() {
            // Something to look at while it opens.
            let item = self.session.item.clone();
            self.behind = self.art(ui, cx, &item, area, self.session.item.is_audio());
        }

        let screen = ui.interact(area, ui.scope_id().with("screen"), Sense::click());
        if screen.clicked() && self.panel.take().is_none() {
            self.pause();
        }
        if screen.double_clicked() {
            self.set_fullscreen(ui, !self.fullscreen);
        }
        if let Some(exit) = self.keys(ui, cx) {
            return Some(exit);
        }
        if screen.hovered() && self.panel.is_none() {
            self.wheel += ui.input(|i| i.smooth_scroll_delta().y);
            if self.wheel.abs() >= 20.0 {
                self.change_volume((self.wheel / 10.0) as i32);
                self.wheel = 0.0;
            }
        }

        // The controls show while the mouse moves, while paused, and while something is open.
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if pointer != self.pointer {
            if self.pointer.is_some() {
                self.active = Instant::now();
            }
            self.pointer = pointer;
        }
        let over_controls = pointer.is_some_and(|p| area.contains(p) && p.y > area.bottom() - (EDGE + ROW + LINE + 30.0));
        let busy = over_controls || self.panel.is_some() || self.scrub.is_some() || self.session.paused() || self.session.picture().is_none() || self.session.item.is_audio();
        let shown = busy || self.active.elapsed() < HIDE_AFTER;
        let alpha = ui.ctx().animate_bool_with_time(ui.scope_id().with("controls"), shown, 0.2);
        if !shown {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        } else if !busy {
            soon(ui, (HIDE_AFTER.saturating_sub(self.active.elapsed()).as_millis() as u64) + 20);
        }

        self.middle(ui, cx, area, alpha);
        let mut exit = None;
        if alpha > 0.0 {
            let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt("overlay"));
            child.multiply_opacity(alpha);
            if !shown {
                child.disable();
            }
            exit = self.controls(&mut child, cx, area);
        }
        if let Some(e) = self.skips(ui, cx, area, alpha) {
            exit = Some(e);
        }
        self.accept = false;
        if self.session.finished() && exit.is_none() {
            exit = match self.next.get().and_then(|n| n.clone()) {
                Some(next) if self.settings.autoplay_next && !self.stay => Some(Exit::Play(next)),
                _ => self.close(ui),
            };
        }
        // Positions and the remaining time move on even when no picture arrives.
        if !self.session.paused() {
            soon(ui, 250);
        }
        exit
    }

    /// The picture that belongs to a title: out of focus, or sharp with a cover in front of it for music.
    fn art(&self, ui: &Ui, cx: &Cx, item: &Item, area: Rect, cover: bool) -> Option<Behind> {
        let image = item.backdrop().or_else(|| item.wide()).or_else(|| item.poster())?;
        let url = cx.client.image_url(&image, width_step(area.width() * ui.ctx().pixels_per_point()).min(2160));
        picture_url(ui, cx, &url, area, 0.0, 0.2, 1.0);
        soft_picture(ui, &cx.images, &url, area, area, 0.0, if cover { 1.0 } else { 0.0 });
        ui.painter().rect_filled(area, 0.0, black(0.5));
        if cover {
            let side = (area.width().min(area.height()) * 0.42).min(460.0);
            let rect = Rect::from_center_size(area.center() - vec2(0.0, 60.0), Vec2::splat(side));
            picture(ui, cx, item.poster().or_else(|| item.wide()).as_ref(), rect, CARD_RADIUS, 0.5, 1.0);
        }
        Some(Behind::art(area, vec![(url, 1.0)]))
    }

    fn next_episode(&mut self) -> Option<Item> {
        self.next.get().and_then(|n| n.clone())
    }

    fn open(&mut self, cx: &Cx, panel: Panel) {
        let there = match panel {
            Panel::Chapters => self.full.get().is_some_and(|i| i.chapters.len() > 1),
            Panel::Episodes => self.session.item.is("Episode") && self.session.item.series_id.is_some(),
            Panel::Channels => self.session.live,
            _ => true,
        };
        let open = self.panel == Some(panel);
        self.panel = (there && !open).then_some(panel);
        if self.panel == Some(Panel::Episodes) {
            self.load_episodes(cx);
        }
    }

    /// Up or down from the channel that is on, or from the one on its way.
    fn zap(&mut self, cx: &mut Cx, by: i32) {
        let Some(channels) = cx.channels().filter(|c| c.len() > 1) else { return };
        let from = self.zap.as_ref().map_or(&self.session.item.id, |(c, _)| &c.id);
        let at = channels.iter().position(|c| c.id == *from).unwrap_or(0) as i32;
        let next = (at + by).rem_euclid(channels.len() as i32) as usize;
        self.zap = Some((channels[next].clone(), Instant::now()));
        self.active = Instant::now();
    }

    /// Tuning in takes the server a while, so only do it once the viewer has settled on a channel.
    fn zapping(&mut self, ui: &Ui) -> Option<Exit> {
        const SETTLE: Duration = Duration::from_millis(700);
        let (channel, since) = self.zap.as_ref()?;
        if since.elapsed() < SETTLE {
            soon(ui, 50);
            return None;
        }
        let channel = channel.clone();
        self.zap = None;
        (channel.id != self.session.item.id).then_some(Exit::Play(channel))
    }

    /// What the channel shows now.
    fn program(&self, cx: &mut Cx) -> Option<Item> {
        let now = super::live::now();
        cx.channel(&self.session.item.id)?.current_program.filter(|p| p.on_air(now)).map(|p| *p)
    }

    /// Keys that only mean something on television.
    fn live_keys(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pressed = |key: Key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if pressed(Key::PageUp) {
            self.zap(cx, 1);
        }
        if pressed(Key::PageDown) {
            self.zap(cx, -1);
        }
        if pressed(Key::E) {
            self.open(cx, Panel::Channels);
        }
        if pressed(Key::P)
            && let Some(before) = self.before.clone().and_then(|id| cx.channel(&id))
        {
            self.zap = Some((before, Instant::now() - Duration::from_secs(1)));
        }
        const DIGITS: [Key; 10] = [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (digit, key) in DIGITS.into_iter().enumerate() {
            if pressed(key) {
                if self.zap.is_none() {
                    self.number.clear();
                }
                self.number += &digit.to_string();
                let channel = cx.channels().and_then(|c| c.iter().find(|c| c.channel_number() == self.number).cloned());
                match channel {
                    // More digits may follow.
                    Some(channel) => self.zap = Some((channel, Instant::now() + Duration::from_millis(500))),
                    None if self.number.len() < 4 && cx.channels().is_some_and(|c| c.iter().any(|c| c.channel_number().starts_with(&self.number))) => {
                        self.zap = Some((self.session.item.clone(), Instant::now() + Duration::from_millis(800)));
                    }
                    None => {
                        self.session.say(format!("There is no channel {}", self.number));
                        self.zap = None;
                    }
                }
            }
        }
    }

    /// To the chapter before or after this one.
    fn chapter(&mut self, forward: bool) {
        let now = self.session.position_ms();
        let Some(full) = self.full.get() else { return };
        let mut starts = full.chapters.iter().map(|c| (c.start_position_ticks / TICKS_PER_MS, c.name.clone().unwrap_or_default()));
        // Going back shortly after a chapter began means the one before it.
        let goal = if forward { starts.find(|(start, _)| *start > now + 500) } else { starts.rfind(|(start, _)| *start < now - 3000) };
        if let Some((start, name)) = goal {
            self.session.seek(start);
            self.session.say(name);
        }
    }

    fn keep_awake(&mut self) {
        let playing = self.session.picture().is_some() && !self.session.paused();
        if playing && self.awake.is_none() {
            self.awake = keepawake::Builder::default().display(true).idle(true).reason("Playing a video").app_name("Lumen").app_reverse_domain("io.github.zupermini09.lumen").create().ok();
        } else if !playing {
            self.awake = None;
        }
    }

    fn keys(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Exit> {
        // Letters belong to the search field while someone types there.
        if ui.ctx().text_edit_focused() {
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.panel = None;
            }
            return None;
        }
        if self.session.live {
            self.live_keys(ui, cx);
        }
        // Shifted ones first: the plain ones below do not mind Shift.
        for (key, by) in [(Key::G, -100), (Key::H, 100)] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, key)) {
                let delay = self.session.audio_delay_ms + by;
                self.session.set_audio_delay(delay);
                self.session.say(format!("Sound {:+.1} s", delay as f32 / 1000.0));
            }
        }
        let pressed = |key: Key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let step = self.settings.skip_seconds as i64;
        if pressed(Key::Space) || pressed(Key::K) {
            self.pause();
        }
        if pressed(Key::ArrowLeft) {
            self.step(-step);
        }
        if pressed(Key::ArrowRight) {
            self.step(step);
        }
        if pressed(Key::J) {
            self.step(-30);
        }
        if pressed(Key::L) {
            self.step(30);
        }
        if pressed(Key::ArrowUp) {
            self.change_volume(5);
        }
        if pressed(Key::ArrowDown) {
            self.change_volume(-5);
        }
        if pressed(Key::M) {
            let muted = !self.session.muted;
            self.session.set_volume(self.session.volume, muted);
            self.session.say(if muted { "Sound off" } else { "Sound on" });
        }
        if pressed(Key::F) || pressed(Key::F11) {
            self.set_fullscreen(ui, !self.fullscreen);
        }
        if pressed(Key::S) || pressed(Key::C) {
            self.next_subtitle();
        }
        for (key, by) in [(Key::G, -100), (Key::H, 100)] {
            if pressed(key) && self.session.can_shift_subtitles() {
                let delay = self.session.subtitle_delay_ms + by;
                self.session.set_subtitle_delay(delay);
                self.session.say(format!("Subtitles {:+.1} s", delay as f32 / 1000.0));
            }
        }
        for (key, by) in [(Key::OpenBracket, -0.25), (Key::CloseBracket, 0.25)] {
            if pressed(key) && !self.session.live {
                let rate = (self.session.rate + by).clamp(0.5, 2.0);
                self.session.set_rate(rate);
                self.session.say(format!("Speed {rate}×"));
            }
        }
        if pressed(Key::PageUp) {
            self.chapter(false);
        }
        if pressed(Key::PageDown) {
            self.chapter(true);
        }
        let menus = [
            (Key::T, Panel::Tracks),
            (Key::A, Panel::Tracks),
            (Key::Q, Panel::Options),
            (Key::X, Panel::Chapters),
            (Key::E, Panel::Episodes),
            (Key::Questionmark, Panel::Keys),
            (Key::F1, Panel::Keys),
        ];
        for (key, panel) in menus {
            if pressed(key) {
                self.open(cx, panel);
            }
        }
        if pressed(Key::Enter) {
            self.accept = true;
        }
        if pressed(Key::N)
            && let Some(next) = self.next_episode()
        {
            return Some(Exit::Play(next));
        }
        if pressed(Key::Escape) {
            if self.panel.take().is_some() {
            } else if self.countdown.is_some() && !self.stay {
                self.stay = true;
            } else if self.fullscreen {
                self.set_fullscreen(ui, false);
            } else {
                return self.close(ui);
            }
        }
        if pressed(Key::Backspace) || ui.input(|i| i.pointer.button_clicked(PointerButton::Extra1)) {
            return self.close(ui);
        }
        None
    }

    fn next_subtitle(&mut self) {
        let Some(source) = self.session.source() else { return };
        let list: Vec<(i32, String)> = source.tracks("Subtitle").into_iter().map(|t| (t.index, t.name)).collect();
        let at = self.session.subtitle().and_then(|c| list.iter().position(|(i, _)| *i == c));
        let next = at.map_or(0, |a| a + 1);
        let pick = list.get(next).cloned();
        self.session.say(pick.as_ref().map_or("Subtitles off".to_owned(), |(_, name)| name.clone()));
        self.session.pick_subtitle(pick.map(|(i, _)| i));
    }

    /// Waiting, short signs, and messages.
    fn middle(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect, controls: f32) {
        let behind = self.behind.as_ref();
        // On a narrow screen the buttons are here.
        let taken = area.width() < NARROW && controls > 0.0;
        // Changing channels: where it is going, large enough to read from the sofa.
        let going = self.zap.as_ref().map(|(channel, _)| channel.clone());
        if let Some(channel) = going.or_else(|| (self.session.live && self.session.picture().is_none()).then(|| self.session.item.clone())) {
            self.waiting.get_or_insert_with(Instant::now);
            self.tuning(ui, cx, area, &channel);
            return;
        }
        if self.session.waiting() {
            let since = *self.waiting.get_or_insert_with(Instant::now);
            spinner(ui, area.center(), if taken { 40.0 } else { 24.0 });
            // When it takes long, say what it is waiting for.
            if let Some((engine, converted)) = self.session.opening().filter(|_| since.elapsed().as_secs() >= 4) {
                let text = if converted { "The server is converting this video".to_owned() } else { format!("Opening with {}", engine.name()) };
                let galley = layout(ui, &text, Weight::Medium, 15.0, white(0.8), area.width() - 60.0, 1);
                ui.painter().galley(pos2(area.center().x - galley.size().x / 2.0, area.center().y + 58.0), galley, TEXT);
            }
        } else {
            self.waiting = None;
            if let Some((glyph, at)) = self.flash.as_ref().filter(|_| !taken) {
                let t = at.elapsed().as_secs_f32() / 0.6;
                if t < 1.0 {
                    let fade = 1.0 - t * t;
                    let mut child = ui.new_child(UiBuilder::new().max_rect(area));
                    child.multiply_opacity(fade);
                    let circle = Rect::from_center_size(area.center(), Vec2::splat(88.0 + 12.0 * t));
                    glass(&child, &cx.images, behind, circle, circle.width() / 2.0);
                    child.painter().text(area.center(), Align2::CENTER_CENTER, glyph, Weight::Icon.font(36.0), TEXT);
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some(notice) = self.session.notice() {
            let galley = layout(ui, notice, Weight::Medium, 15.0, TEXT, area.width() - 100.0, 1);
            let rect = Rect::from_center_size(pos2(area.center().x, area.top() + 96.0), galley.size() + vec2(40.0, 20.0));
            thick_glass(ui, &cx.images, behind, rect, rect.height() / 2.0);
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, TEXT);
            soon(ui, 300);
        }
    }

    /// The channel that is on its way.
    fn tuning(&self, ui: &mut Ui, cx: &mut Cx, area: Rect, channel: &Item) {
        let channel = cx.channel(&channel.id).unwrap_or_else(|| channel.clone());
        let size = vec2(420.0_f32.min(area.width() - 40.0), 216.0);
        let rect = Rect::from_center_size(area.center() - vec2(0.0, 20.0), size);
        thick_glass(ui, &cx.images, self.behind.as_ref(), rect, 30.0);
        channel_logo(ui, cx, &channel, Rect::from_center_size(pos2(rect.center().x, rect.top() + 62.0), vec2(150.0, 64.0)), 1.0);
        let settled = self.zap.is_none();
        let number = if !self.number.is_empty() && !settled { self.number.as_str() } else { channel.channel_number() };
        let title = if settled { format!("Tuning in to {}", channel.name) } else { format!("{number}   {}", channel.name) };
        let program = channel.current_program.as_deref().filter(|p| p.on_air(super::live::now())).map(|p| p.name.clone()).unwrap_or_default();
        let since = self.waiting.map_or(0, |w| w.elapsed().as_secs());
        let note = match since {
            _ if !settled => "",
            0..8 => "",
            8..30 => "The first picture can take half a minute.",
            _ => "Still waiting for the channel to answer.",
        };
        for (text, weight, size, color, y) in [(title.trim(), Weight::Semibold, 18.0, TEXT, 108.0), (program.as_str(), Weight::Regular, 14.5, white(0.72), 138.0), (note, Weight::Regular, 13.0, white(0.6), 184.0)] {
            let line = layout(ui, text, weight, size, color, rect.width() - 48.0, 1);
            ui.painter().galley(pos2(rect.center().x - line.size().x / 2.0, rect.top() + y), line, color);
        }
        if settled {
            // Nobody knows how long it takes, so this only says that it is alive.
            let line = Rect::from_center_size(pos2(rect.center().x, rect.top() + 174.0), vec2(120.0, 3.0));
            let t = (ui.input(|i| i.time) as f32 * 0.8).sin() * 0.5 + 0.5;
            ui.painter().rect_filled(line, 1.5, white(0.16));
            ui.painter().rect_filled(Rect::from_min_size(line.min + vec2(80.0 * t, 0.0), vec2(40.0, 3.0)), 1.5, TEXT);
            ui.ctx().request_repaint();
        }
    }

    fn controls(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect) -> Option<Exit> {
        let mut exit = None;
        let bottom = Rect::from_min_max(pos2(area.left(), area.bottom() - 340.0), area.max);
        gradient(ui.painter(), bottom, black(0.0), black(0.62), false);
        let side = margin(area.width()).min(40.0);

        window_drag(ui, Rect::from_min_size(area.min, vec2(area.width(), 60.0)));
        let mac_inset = if cfg!(target_os = "macos") && !self.fullscreen { 34.0 } else { 0.0 };
        let back = Rect::from_min_size(pos2(area.left() + side, area.top() + EDGE + mac_inset), Vec2::splat(48.0));
        if self.round(ui, cx, back, icon::CARET_LEFT, "Back (Esc)", false).clicked() {
            exit = self.close(ui);
        }

        // From the edge up: buttons, the time line, the title.
        let y = area.bottom() - EDGE - ROW;
        let buttons = Rect::from_min_max(pos2(area.left() + side, y), pos2(area.right() - side, y + ROW));
        let line = Rect::from_min_max(pos2(buttons.left(), y - 10.0 - LINE), pos2(buttons.right(), y - 10.0));
        // A click that just misses a button should not pause.
        ui.interact(Rect::from_min_max(pos2(area.left(), line.top()), area.max), ui.scope_id().with("strip"), Sense::click());
        if let Some(e) = self.buttons(ui, cx, area, buttons) {
            exit = Some(e);
        }
        glass(ui, &cx.images, self.behind.as_ref(), line, LINE / 2.0);
        let program = if self.session.live { self.program(cx) } else { None };
        if self.session.live {
            self.air_line(ui, program.as_ref(), line.shrink2(vec2(18.0, 0.0)));
        } else {
            self.time_line(ui, cx, line.shrink2(vec2(18.0, 0.0)));
        }

        let mut item = self.session.item.clone();
        let mut title_y = line.top() - 14.0;
        if self.session.live {
            let channel = cx.channel(&item.id).unwrap_or_else(|| item.clone());
            let logo = Rect::from_min_size(pos2(line.right() - 104.0, title_y - 46.0), vec2(100.0, 44.0));
            if self.panel.is_none() {
                channel_logo(ui, cx, &channel, logo, 0.95);
            }
            if let Some(program) = &program {
                let part = program.part();
                let below = if part.is_empty() { channel.name.clone() } else { format!("{part}   {}", channel.name) };
                let galley = layout(ui, &below, Weight::Medium, 15.5, white(0.8), area.width() * 0.6, 1);
                title_y -= galley.size().y;
                ui.painter().galley(pos2(line.left() + 4.0, title_y), galley, TEXT);
                title_y -= 2.0;
                item.name = program.name.clone();
            }
        }
        let left_ms = self.session.length_ms() - self.session.position_ms();
        let left = line.left() + 4.0;
        let covered = self.previewed.is_some_and(|p| p.right() > line.right() - 130.0);
        if self.panel.is_none() && self.session.picture().is_some() && left_ms > 0 && !covered {
            let end = chrono::Local::now() + chrono::Duration::milliseconds((left_ms as f32 / self.session.rate) as i64);
            let galley = layout(ui, &format!("Ends at {}", end.format("%H:%M")), Weight::Medium, 14.0, white(0.8), 200.0, 1);
            ui.painter().galley(pos2(line.right() - 4.0 - galley.size().x, title_y - galley.size().y), galley, TEXT);
        }
        if item.is("Episode") {
            let galley = layout(ui, &item.subtitle(), Weight::Medium, 15.5, white(0.8), area.width() * 0.6, 1);
            title_y -= galley.size().y;
            ui.painter().galley(pos2(left, title_y), galley, TEXT);
            title_y -= 2.0;
        }
        let galley = layout(ui, item.headline(), Weight::Bold, 27.0, TEXT, area.width() * 0.6, 1);
        ui.painter().galley(pos2(left, title_y - galley.size().y), galley, TEXT);

        if let Some(panel) = self.panel
            && let Some(episode) = self.show_panel(ui, cx, panel, area, line.top() - 14.0, side)
        {
            exit = Some(Exit::Play(episode));
        }
        exit
    }

    /// A round button of its own piece of glass.
    fn round(&self, ui: &mut Ui, cx: &Cx, rect: Rect, glyph: &str, name: &str, filled: bool) -> egui::Response {
        glass(ui, &cx.images, self.behind.as_ref(), rect, rect.width() / 2.0);
        at(ui, rect, |ui| player_button(ui, glyph, rect.width(), name, filled))
    }

    fn buttons(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect, rect: Rect) -> Option<Exit> {
        const SMALL: f32 = 48.0;
        const GAP: f32 = 12.0;
        let mut exit = None;
        let step = self.settings.skip_seconds as i64;
        let narrow = area.width() < NARROW;
        let y = rect.center().y;

        let volume = Rect::from_min_size(pos2(rect.left(), y - SMALL / 2.0), vec2(if area.width() < 860.0 { SMALL } else { 162.0 }, SMALL));
        glass(ui, &cx.images, self.behind.as_ref(), volume, SMALL / 2.0);
        at(ui, volume, |ui| ui.horizontal_centered(|ui| self.volume_control(ui, volume.width() > SMALL)));

        // Play stays put with or without a next episode.
        let middle = if narrow { area.center() } else { rect.center() };
        let place = |by: f32, size: f32| Rect::from_center_size(middle + vec2(by, 0.0), Vec2::splat(size));
        let (glyph, name) = if self.session.paused() { (icon::PLAY, "Play (Space)") } else { (icon::PAUSE, "Pause (Space)") };
        if !(narrow && self.session.waiting()) && self.round(ui, cx, place(0.0, ROW), glyph, name, true).clicked() {
            self.pause();
        }
        let next_to = (ROW + SMALL) / 2.0 + GAP;
        if self.session.live {
            for (by, glyph, name) in [(-1, icon::CARET_DOWN, "Channel down (PgDn)"), (1, icon::CARET_UP, "Channel up (PgUp)")] {
                if self.round(ui, cx, place(next_to * by as f32, SMALL), glyph, name, false).clicked() {
                    self.zap(cx, by);
                }
            }
        }
        for (by, glyph, name) in [(-1, icon::ARROW_COUNTER_CLOCKWISE, format!("{step} seconds back (←)")), (1, icon::ARROW_CLOCKWISE, format!("{step} seconds forward (→)"))] {
            if self.session.live {
                break;
            }
            let place = place(next_to * by as f32, SMALL);
            let response = self.round(ui, cx, place, "", &name, false);
            ui.painter().text(place.center(), Align2::CENTER_CENTER, glyph, Weight::Line.font(29.0), TEXT);
            ui.painter().text(place.center() + vec2(0.0, 0.5), Align2::CENTER_CENTER, step, Weight::Bold.font(9.0), TEXT);
            if response.clicked() {
                self.step(step * by);
            }
        }
        if let Some(next) = self.next_episode()
            && self.round(ui, cx, place(next_to + SMALL + GAP, SMALL), icon::SKIP_FORWARD, &format!("Next: {}", next.subtitle()), true).clicked()
        {
            exit = Some(Exit::Play(next));
        }

        let (glyph, name) = if self.fullscreen { (icon::CORNERS_IN, "Leave full screen (F)") } else { (icon::CORNERS_OUT, "Full screen (F)") };
        let mut panels = Vec::new();
        if self.session.item.is("Episode") && self.session.item.series_id.is_some() {
            panels.push((Panel::Episodes, icon::STACK, "Episodes (E)"));
        }
        if self.full.get().is_some_and(|i| i.chapters.len() > 1) {
            panels.push((Panel::Chapters, icon::BOOKMARK_SIMPLE, "Chapters (X)"));
        }
        if self.session.live {
            panels.push((Panel::Channels, icon::LIST, "Channels (E)"));
        }
        panels.push((Panel::Tracks, icon::SUBTITLES, "Sound and subtitles (T)"));
        panels.push((Panel::Options, icon::SLIDERS_HORIZONTAL, "Quality and speed (Q)"));
        let width = (panels.len() + 1) as f32 * 42.0 + 10.0;
        let group = Rect::from_min_size(pos2(rect.right() - width, y - SMALL / 2.0), vec2(width, SMALL));
        glass(ui, &cx.images, self.behind.as_ref(), group, SMALL / 2.0);
        at(ui, group.shrink(5.0), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (panel, glyph, name) in panels {
                    let open = self.panel == Some(panel);
                    if open {
                        ui.painter().circle_filled(ui.cursor().left_center() + vec2(19.0, 0.0), 19.0, white(0.22));
                    }
                    if player_button(ui, glyph, 38.0, name, open).clicked() {
                        self.open(cx, panel);
                    }
                }
                if player_button(ui, glyph, 38.0, name, false).clicked() {
                    self.set_fullscreen(ui, !self.fullscreen);
                }
            });
        });
        exit
    }

    fn volume_control(&mut self, ui: &mut Ui, whole: bool) {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (volume, muted) = (self.session.volume, self.session.muted);
        let glyph = match volume {
            _ if muted || volume == 0 => icon::SPEAKER_SLASH,
            1..50 => icon::SPEAKER_LOW,
            _ => icon::SPEAKER_HIGH,
        };
        if player_button(ui, glyph, 48.0, "Sound (M)", true).clicked() {
            self.session.set_volume(volume, !muted);
        }
        if !whole {
            return;
        }
        let (rect, response) = ui.allocate_exact_size(vec2(96.0, 44.0), Sense::click_and_drag());
        let track = Rect::from_center_size(rect.center(), vec2(88.0, 4.0));
        let level = if muted { 0.0 } else { volume as f32 / 100.0 };
        ui.painter().rect_filled(track, 2.0, white(0.3));
        ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * level, 4.0)), 2.0, TEXT);
        ui.painter().circle_filled(pos2(track.left() + track.width() * level, track.center().y), 6.0, TEXT);
        if let Some(pos) = response.interact_pointer_pos() {
            let level = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            self.session.set_volume((level * 100.0).round() as u32, false);
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }

    /// For television: when the program began, how far it is, and when it ends.
    fn air_line(&mut self, ui: &mut Ui, program: Option<&Item>, rect: Rect) {
        let now = super::live::now();
        let behind = self.session.behind().as_secs();
        // The badge turns into the way back after a pause.
        let late = behind >= 5 && self.session.picture().is_some();
        let badge = pos2(rect.left() - 4.0, rect.center().y - 10.0);
        let mut x = if late {
            let text = layout(ui, "Go live", Weight::Semibold, 13.0, TEXT, 100.0, 1);
            let place = Rect::from_min_size(pos2(badge.x - 4.0, rect.center().y - 14.0), vec2(text.size().x + 22.0, 28.0));
            let response = ui.interact(place, ui.scope_id().with("go live"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Go live"));
            ui.painter().rect_filled(place, 14.0, white(if response.hovered() { 0.30 } else { 0.20 }));
            ui.painter().galley(place.center() - text.size() / 2.0, text, TEXT);
            if response.clicked() {
                self.session.go_live();
            }
            place.right() + 12.0
        } else {
            super::live::live_badge(ui, badge).right() + 14.0
        };
        if late {
            let text = layout(ui, &format!("{} behind", clock(behind as i64 * 1000)), Weight::Medium, 14.0, white(0.75), 120.0, 1);
            ui.painter().galley(pos2(x, rect.center().y - text.size().y / 2.0), text.clone(), TEXT);
            x += text.size().x + 18.0;
        }
        let Some((program, (start, end))) = program.and_then(|p| Some((p, p.airs()?))) else {
            let text = layout(ui, "No program information", Weight::Medium, 14.0, white(0.6), rect.right() - x, 1);
            ui.painter().galley(pos2(x, rect.center().y - text.size().y / 2.0), text, TEXT);
            return;
        };
        let from = layout(ui, &crate::jellyfin::live::time_of_day(start), Weight::Medium, 14.0, TEXT, 90.0, 1);
        let until = layout(ui, &crate::jellyfin::live::time_of_day(end), Weight::Medium, 14.0, white(0.75), 90.0, 1);
        ui.painter().galley(pos2(x, rect.center().y - from.size().y / 2.0), from.clone(), TEXT);
        x += from.size().x + 14.0;
        ui.painter().galley(pos2(rect.right() - until.size().x, rect.center().y - until.size().y / 2.0), until.clone(), TEXT);
        let track = Rect::from_min_max(pos2(x, rect.center().y - 2.0), pos2((rect.right() - until.size().x - 14.0).max(x + 10.0), rect.center().y + 2.0));
        let place = |time: i64| track.left() + track.width() * ((time - start) as f32 / (end - start) as f32).clamp(0.0, 1.0);
        ui.painter().rect_filled(track, 2.0, white(0.28));
        // What has been broadcast, and what has been seen of it.
        if program.on_air(now) && late {
            ui.painter().rect_filled(track.with_max_x(place(now)), 2.0, white(0.3));
        }
        ui.painter().rect_filled(track.with_max_x(place(now - behind as i64)), 2.0, TEXT);
    }

    fn time_line(&mut self, ui: &mut Ui, cx: &mut Cx, rect: Rect) {
        let length = self.session.length_ms().max(1);
        let now = self.session.position_ms();
        let left_text = layout(ui, &clock(self.scrub.map_or(now, |s| (s * length as f32) as i64)), Weight::Medium, 14.0, TEXT, 90.0, 1);
        let right_text = layout(ui, &format!("-{}", clock(length - now)), Weight::Medium, 14.0, white(0.75), 90.0, 1);
        let inset = 66.0;
        ui.painter().galley(pos2(rect.left(), rect.center().y - left_text.size().y / 2.0), left_text, TEXT);
        ui.painter().galley(pos2(rect.right() - right_text.size().x, rect.center().y - right_text.size().y / 2.0), right_text, TEXT);
        let area = Rect::from_min_max(pos2(rect.left() + inset, rect.top()), pos2(rect.right() - inset - 8.0, rect.bottom()));
        let response = ui.interact(area, ui.scope_id().with("time"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        let grow = ui.ctx().animate_bool_with_time(response.id, response.hovered() || self.scrub.is_some(), 0.12);
        let track = Rect::from_center_size(area.center(), vec2(area.width(), 4.0 + 3.0 * grow));
        let place = |ms: i64| track.left() + track.width() * (ms as f32 / length as f32).clamp(0.0, 1.0);
        ui.painter().rect_filled(track, 3.5, white(0.28));
        let head = self.scrub.map_or(place(now), |s| track.left() + track.width() * s);
        ui.painter().rect_filled(Rect::from_min_max(track.min, pos2(head, track.bottom())), 3.5, TEXT);
        if let Some(full) = self.full.get() {
            for chapter in full.chapters.iter().skip(1) {
                let x = place(chapter.start_position_ticks / TICKS_PER_MS);
                ui.painter().rect_filled(Rect::from_center_size(pos2(x, track.center().y), vec2(2.0, track.height())), 0.0, black(0.75 * grow));
            }
        }
        ui.painter().circle_filled(pos2(head, track.center().y), 6.0 + 2.0 * grow, Color32::WHITE);

        let at = |pos: Pos2| ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        if let Some(pos) = response.interact_pointer_pos().or(response.hover_pos().filter(|_| response.clicked())) {
            self.scrub = Some(at(pos));
        }
        if (response.drag_stopped() || response.clicked())
            && let Some(target) = self.scrub.take()
        {
            self.session.seek((target * length as f32) as i64);
        }
        if let Some(pos) = response.hover_pos().or(response.interact_pointer_pos()) {
            self.preview(ui, cx, at(pos), track, length);
        }
    }

    /// What is at this point of the film.
    fn preview(&mut self, ui: &mut Ui, cx: &Cx, position: f32, track: Rect, length: i64) {
        let ms = (position * length as f32) as i64;
        let mut text = clock(ms);
        let mut sheet = None;
        let source = self.session.source().and_then(|s| s.id.clone());
        if let Some(full) = self.full.get() {
            if let Some(chapter) = full.chapters.iter().rev().find(|c| c.start_position_ticks / TICKS_PER_MS <= ms).and_then(|c| c.name.clone()) {
                text = format!("{text}   {chapter}");
            }
            let source = source.or_else(|| full.trickplay.keys().next().cloned());
            let sizes = source.as_ref().and_then(|s| full.trickplay.get(s));
            if let (Some(source), Some(info)) = (source, sizes.and_then(|s| s.values().min_by_key(|t| t.width.abs_diff(320)))) {
                let per_sheet = (info.tile_width * info.tile_height).max(1) as usize;
                let index = ((ms / info.interval.max(1)) as usize).min(info.thumbnail_count.saturating_sub(1));
                let url = cx.client.trickplay_url(&full.id, &source, info.width, index / per_sheet);
                sheet = Some((url, *info, index % per_sheet));
            }
        }
        let x = track.left() + track.width() * position;
        let mut y = track.top() - 14.0;
        let galley = layout(ui, &text, Weight::Medium, 13.5, TEXT, 260.0, 1);
        let label = galley.size() + vec2(24.0, 10.0);
        let keep = |center: f32, width: f32| center.clamp(track.left() - 40.0 + width / 2.0, track.right() + 40.0 - width / 2.0);
        let rect = Rect::from_min_size(pos2(keep(x, label.x) - label.x / 2.0, y - label.y), label);
        thick_glass(ui, &cx.images, self.behind.as_ref(), rect, rect.height() / 2.0);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, TEXT);
        self.previewed = Some(rect);
        y = rect.top() - 6.0;
        if let Some((url, info, tile)) = sheet
            && let Some((texture, _)) = cx.images.get(&url)
        {
            let size = vec2(240.0, 240.0 * info.height as f32 / info.width.max(1) as f32);
            let rect = Rect::from_min_size(pos2(keep(x, size.x) - size.x / 2.0, y - size.y), size);
            let (column, line) = (tile as u32 % info.tile_width, tile as u32 / info.tile_width);
            let whole = texture.resolution_vec2();
            let uv = Rect::from_min_size(
                pos2(column as f32 * info.width as f32 / whole.x, line as f32 * info.height as f32 / whole.y),
                vec2(info.width as f32 / whole.x, info.height as f32 / whole.y),
            );
            self.previewed = self.previewed.map(|p| p.union(rect));
            ui.painter().add(RectShape::filled(rect, 14.0, Color32::WHITE).with_texture(texture.id(), uv));
            ui.painter().rect_stroke(rect, 14.0, Stroke::new(1.0, white(0.25)), egui::StrokeKind::Outside);
        }
    }

    fn load_episodes(&mut self, cx: &Cx) {
        let item = &self.session.item;
        let Some(series) = item.series_id.clone() else { return };
        if self.seasons.get().is_none() && !self.seasons.loading() {
            let id = series.clone();
            self.seasons = cx.load(move |c| c.seasons(&id));
        }
        if self.season.is_none() {
            self.season = item.season_id.clone();
        }
        if let Some(season) = self.season.clone()
            && self.episodes.get().is_none()
            && !self.episodes.loading()
        {
            self.episodes = cx.load(move |c| c.episodes(&series, &season));
        }
    }

    /// Returns the episode to play instead.
    fn show_panel(&mut self, ui: &mut Ui, cx: &mut Cx, panel: Panel, area: Rect, bottom: f32, side: f32) -> Option<Item> {
        const TITLE: f32 = 60.0;
        const TRACK: f32 = 48.0;
        const DELAY: f32 = 44.0;
        // As large as what is in it, up to a point.
        let (width, content) = match (panel, self.session.source()) {
            (Panel::Tracks, Some(source)) => {
                let (sounds, subtitles) = (source.streams("Audio").count() as f32, source.streams("Subtitle").count() as f32);
                (540.0_f32, (sounds * TRACK).max(subtitles * TRACK + 36.0) + DELAY)
            }
            (Panel::Tracks, None) => (540.0, 100.0),
            (Panel::Chapters, _) => (330.0, self.full.get().map_or(1, |i| i.chapters.len()) as f32 * 36.0),
            (Panel::Options, _) => (430.0, 6.0 * 36.0 + 40.0),
            (Panel::Keys, _) => (640.0, KEYS.len().div_ceil(2) as f32 * 27.0 + 6.0),
            (Panel::Channels, _) => (420.0, 460.0),
            (Panel::Episodes, _) => (420.0, self.episodes.get().map_or(4, |e| e.len().max(1)) as f32 * EPISODE + 10.0),
        };
        let width = width.min(area.width() - side * 2.0);
        let height = (bottom - area.top() - 90.0).min((content + TITLE).min(460.0));
        let rect = Rect::from_min_size(pos2(area.right() - side - width, bottom - height), vec2(width, height));
        // Catches clicks that would pause the video.
        ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
        thick_glass(ui, &cx.images, self.behind.as_ref(), rect, 26.0);
        let inside = rect.shrink2(vec2(10.0, 14.0));
        match panel {
            Panel::Chapters => {
                let chapters = self.full.get().map(|i| i.chapters.clone()).unwrap_or_default();
                let now = self.session.position_ms();
                let current = chapters.iter().rposition(|c| c.start_position_ticks / TICKS_PER_MS <= now + 500);
                let lead = if chapters.last().is_some_and(|c| c.start_position_ticks / TICKS_PER_MS >= 3_600_000) { 64.0 } else { 48.0 };
                // Opens at the chapter that plays.
                let (seen, pass) = (ui.scope_id().with("chapters"), ui.ctx().cumulative_pass_nr());
                let opened = ui.data(|d| d.get_temp::<u64>(seen)).is_none_or(|last| last + 1 < pass);
                ui.data_mut(|d| d.insert_temp(seen, pass));
                self.column(ui, inside, "Chapters", |ui, page| {
                    for (i, chapter) in chapters.iter().enumerate() {
                        let start = chapter.start_position_ticks / TICKS_PER_MS;
                        let name = chapter.name.clone().unwrap_or_else(|| format!("Chapter {}", i + 1));
                        if opened && Some(i) == current {
                            let place = Rect::from_min_size(ui.cursor().min, vec2(10.0, 34.0));
                            ui.scroll_to_rect_animation(place, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                        }
                        if led_choice(ui, &clock(start), lead, &name, Some(i) == current) {
                            page.session.seek(start);
                            page.panel = None;
                        }
                    }
                });
            }
            Panel::Episodes => return self.episode_panel(ui, cx, inside),
            Panel::Channels => return self.channel_panel(ui, cx, inside),
            Panel::Keys => self.column(ui, inside, "Keys", |ui, _| key_table(ui, 2)),
            Panel::Tracks => {
                let source = self.session.source()?;
                let (mut sounds, mut subtitles) = (source.tracks("Audio"), source.tracks("Subtitle"));
                // The languages the viewer asked for come first.
                let first = |tracks: &mut Vec<Track>, wanted: &Option<String>| {
                    if let Some(wanted) = wanted {
                        tracks.sort_by_key(|t| !t.language.as_deref().is_some_and(|l| same_language(l, wanted)));
                    }
                };
                first(&mut sounds, &self.settings.audio_language);
                first(&mut subtitles, &self.settings.subtitle_language);
                let (left, right) = inside.split_left_right_at_fraction(0.5);
                let split = |rect: Rect| rect.split_top_bottom_at_y(rect.bottom() - DELAY + 8.0);
                let ((left, left_foot), (right, right_foot)) = (split(left), split(right));
                self.column(ui, left, "Sound", |ui, page| {
                    for track in &sounds {
                        if track_choice(ui, &track.name, &track.detail, page.session.audio() == Some(track.index)) {
                            page.session.pick_audio(track.index);
                        }
                    }
                });
                if let Some(delay) = delay_line(ui, left_foot, "Delay", self.session.audio_delay_ms) {
                    self.session.set_audio_delay(delay);
                }
                self.column(ui, right, "Subtitles", |ui, page| {
                    if choice(ui, "Off", page.session.subtitle().is_none()) {
                        page.session.pick_subtitle(None);
                    }
                    for track in &subtitles {
                        if track_choice(ui, &track.name, &track.detail, page.session.subtitle() == Some(track.index)) {
                            page.session.pick_subtitle(Some(track.index));
                        }
                    }
                });
                if self.session.can_shift_subtitles()
                    && let Some(delay) = delay_line(ui, right_foot, "Delay", self.session.subtitle_delay_ms)
                {
                    self.session.set_subtitle_delay(delay);
                }
            }
            Panel::Options => {
                let (top, foot) = inside.split_top_bottom_at_y(inside.bottom() - 42.0);
                // Television cannot be hurried.
                let (left, right) = top.split_left_right_at_fraction(if self.session.live { 1.0 } else { 0.58 });
                // Nothing is gained by asking for more than the file has.
                let most = self.session.source().and_then(|s| s.bitrate).filter(|b| *b > 0).unwrap_or(i64::MAX);
                let chosen = self.session.quality();
                self.column(ui, left, "Quality", |ui, page| {
                    for (value, name) in QUALITIES.iter().filter(|(v, _)| v.is_none_or(|v| v < most) || *v == chosen) {
                        if choice(ui, name, chosen == *value) {
                            page.session.set_quality(*value);
                        }
                    }
                });
                if !self.session.live {
                    self.column(ui, right, "Speed", |ui, page| {
                    for rate in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
                        let name = if rate == 1.0 { "Normal".to_owned() } else { format!("{rate}×") };
                        if choice(ui, &name, page.session.rate == rate) {
                            page.session.set_rate(rate);
                        }
                    }
                    });
                }
                for (i, text) in self.session.how().iter().enumerate() {
                    let galley = layout(ui, text, Weight::Regular, 12.5, DIM, foot.width() - 24.0, 1);
                    ui.painter().galley(pos2(foot.left() + 12.0, foot.top() + 6.0 + i as f32 * 18.0), galley, DIM);
                }
            }
        }
        None
    }

    fn episode_panel(&mut self, ui: &mut Ui, cx: &mut Cx, inside: Rect) -> Option<Item> {
        let mut chosen = None;
        let seasons = self.seasons.get().map(|s| s.to_vec()).unwrap_or_default();
        let name = seasons.iter().find(|s| Some(&s.id) == self.season.as_ref()).map_or("Episodes".to_owned(), |s| s.name.clone());
        let (head, list) = inside.split_top_bottom_at_y(inside.top() + 34.0);
        at(ui, head.shrink2(vec2(12.0, 0.0)), |ui| {
            if seasons.len() < 2 {
                label(ui, &name, Weight::Semibold, 14.0, DIM, 1);
                return;
            }
            text_dropdown(ui, &name, |ui| {
                for season in &seasons {
                    if choice(ui, &season.name, Some(&season.id) == self.season.as_ref()) {
                        chosen = Some(season.id.clone());
                    }
                }
            });
        });
        if let Some(season) = chosen {
            self.season = Some(season);
            self.episodes = Loader::default();
            self.load_episodes(cx);
        }
        let Some(episodes) = self.episodes.get().map(|e| e.to_vec()) else {
            spinner(ui, list.center(), 12.0);
            return None;
        };
        let current = self.session.item.id.clone();
        let mut play = None;
        let season = self.season.clone();
        at(ui, list, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().id_salt(("episodes", &season)).auto_shrink(false).show(ui, |ui| {
                for episode in &episodes {
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), EPISODE), Sense::click());
                    let here = episode.id == current;
                    // Opens at the one that is playing.
                    let seen = response.id.with("seen");
                    if here && !ui.data(|d| d.get_temp::<bool>(seen).unwrap_or(false)) {
                        ui.data_mut(|d| d.insert_temp(seen, true));
                        ui.scroll_to_rect_animation(rect, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, here, episode.subtitle()));
                    if response.hovered() {
                ui.painter().rect_filled(rect, 14.0, white(0.10));
                    }
                    let still = Rect::from_min_size(rect.min + vec2(12.0, 7.0), vec2(96.0, 54.0));
                    ui.painter().rect_filled(still, 10.0, SURFACE_HIGH);
                    picture(ui, cx, episode.wide().as_ref(), still, 10.0, 0.4, if episode.user_data.played && !here { 0.55 } else { 1.0 });
                    if let Some(progress) = episode.progress().filter(|_| !here) {
                        progress_bar(ui.painter(), Rect::from_min_size(pos2(still.left() + 6.0, still.bottom() - 8.0), vec2(84.0, 3.0)), progress);
                    }
                    if here {
                        ui.painter().rect_filled(Rect::from_min_size(pos2(rect.left() + 3.0, still.top()), vec2(3.0, 54.0)), 1.5, TEXT);
                    }
                    let x = still.right() + 14.0;
                    let number = episode.index_number.map(|n| format!("{n}.  ")).unwrap_or_default();
                    let title = layout(ui, &format!("{number}{}", episode.name), Weight::Medium, 14.0, TEXT, rect.right() - x - 10.0, 1);
                    ui.painter().galley(pos2(x, rect.top() + 14.0), title, TEXT);
                    let below = if here { "Playing".to_owned() } else { duration(episode.runtime_ms()) };
                    let below = layout(ui, &below, Weight::Regular, 12.5, DIM, 200.0, 1);
                    ui.painter().galley(pos2(x, rect.top() + 35.0), below, DIM);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !here {
                        play = Some(episode.clone());
                    }
                }
            });
        });
        play
    }

    /// Every channel and what it shows. Returns the one to go to.
    fn channel_panel(&mut self, ui: &mut Ui, cx: &mut Cx, inside: Rect) -> Option<Item> {
        const CHANNEL: f32 = 62.0;
        let (head, list) = inside.split_top_bottom_at_y(inside.top() + 48.0);
        let field = Rect::from_min_size(head.min + vec2(4.0, 0.0), vec2(head.width() - 8.0, 38.0));
        ui.painter().rect_filled(field, 19.0, white(0.10));
        ui.painter().text(field.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, icon::MAGNIFYING_GLASS, Weight::Line.font(15.0), white(0.7));
        let font = Weight::Medium.font(14.0);
        let edit = egui::TextEdit::singleline(&mut self.find)
            .hint_text(egui::RichText::new("Name or number").font(font.clone()).color(white(0.5)))
            .font(font)
            .margin(egui::Margin::ZERO)
            .align(Align2::LEFT_CENTER)
            .desired_width(field.width() - 54.0)
            .frame(egui::Frame::NONE);
        let inner = Rect::from_min_max(pos2(field.left() + 38.0, field.top()), pos2(field.right() - 14.0, field.bottom()));
        let entered = ui.put(inner, edit).lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let Some(channels) = cx.channels() else {
            spinner(ui, list.center(), 12.0);
            return None;
        };
        let wanted = self.find.trim().to_lowercase();
        let mut found: Vec<&Item> = channels.iter().filter(|c| super::live::matches(c, &wanted)).collect();
        // Favorites are what one goes to most.
        found.sort_by_key(|c| !c.user_data.is_favorite);
        let current = self.session.item.id.clone();
        let now = super::live::now();
        let mut play = None;
        if entered && !wanted.is_empty() {
            play = found.first().filter(|c| c.id != current).map(|c| (*c).clone());
        }
        at(ui, list, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().id_salt("channels").auto_shrink(false).show(ui, |ui| {
                for channel in found {
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), CHANNEL), Sense::click());
                    let here = channel.id == current;
                    // Opens at the one that is on.
                    let seen = response.id.with("seen");
                    if here && !ui.data(|d| d.get_temp::<bool>(seen).unwrap_or(false)) {
                        ui.data_mut(|d| d.insert_temp(seen, true));
                        ui.scroll_to_rect_animation(rect, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, here, &channel.name));
                    if here || response.hovered() || response.has_focus() {
                        ui.painter().rect_filled(rect, 14.0, white(if here { 0.14 } else { 0.10 }));
                    }
                    channel_logo(ui, cx, channel, Rect::from_min_size(rect.min + vec2(12.0, 13.0), vec2(76.0, 36.0)), 1.0);
                    let x = rect.left() + 104.0;
                    let width = rect.right() - x - 14.0;
                    let program = channel.current_program.as_deref().filter(|p| p.on_air(now));
                    let title = layout(ui, program.map_or(channel.name.as_str(), |p| p.name.as_str()), Weight::Medium, 14.0, TEXT, width, 1);
                    ui.painter().galley(pos2(x, rect.top() + 9.0), title, TEXT);
                    let until = program.and_then(|p| p.airs()).map(|(_, end)| format!(", until {}", crate::jellyfin::live::time_of_day(end))).unwrap_or_default();
                    let below = layout(ui, format!("{}  {}{until}", channel.channel_number(), channel.name).trim(), Weight::Regular, 12.5, DIM, width, 1);
                    ui.painter().galley(pos2(x, rect.top() + 30.0), below, DIM);
                    if let Some(aired) = program.and_then(|p| p.aired(now)) {
                        progress_bar(ui.painter(), Rect::from_min_size(pos2(x, rect.bottom() - 7.0), vec2(width, 2.0)), aired);
                    }
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !here {
                        play = Some(channel.clone());
                    }
                }
            });
        });
        play
    }

    fn column(&mut self, ui: &mut Ui, rect: Rect, title: &str, add: impl FnOnce(&mut Ui, &mut Self)) {
        at(ui, rect, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                label(ui, title, Weight::Semibold, 14.0, DIM, 1);
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt(title).auto_shrink(false).show(ui, |ui| add(ui, self));
        });
    }

    /// "Skip intro", and the next episode towards the end.
    fn skips(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect, controls: f32) -> Option<Exit> {
        let previewed = self.previewed.take();
        if self.session.picture().is_none() || self.panel.is_some() {
            return None;
        }
        let side = margin(area.width()).min(48.0);
        let mut bottom = area.bottom() - 40.0 - 140.0 * controls;
        // Above the preview, not on it.
        if let Some(preview) = previewed.filter(|p| p.right() > area.right() - side - 430.0) {
            bottom = bottom.min(preview.top() - 12.0);
        }
        let now = self.session.position_ms();
        let length = self.session.length_ms();
        let segment = self.session.segment().cloned();
        let credits = segment.as_ref().is_some_and(|s| s.kind == "Outro");

        // The next episode: during the credits, or for the last seconds when nobody knows where they start.
        let knows_credits = self.session.segments.iter().any(|s| s.kind == "Outro");
        let near_end = length > 0 && (credits || (!knows_credits && now > length - 25_000));
        if near_end && !self.stay && let Some(next) = self.next.get().and_then(|n| n.clone()) {
            let since = *self.countdown.get_or_insert_with(Instant::now);
            let left = COUNTDOWN - since.elapsed().as_secs_f32();
            let counting = self.settings.autoplay_next && !self.session.paused();
            if !counting {
                self.countdown = Some(Instant::now());
            }
            let skip_now = credits && self.settings.skip_credits == SkipMode::Always;
            if self.accept || (counting && (left <= 0.0 || skip_now)) {
                return Some(Exit::Play(next));
            }
            return self.next_card(ui, cx, &next, pos2(area.right() - side, bottom), counting.then_some(left / COUNTDOWN));
        }
        if !near_end {
            self.countdown = None;
        }

        let segment = segment?;
        let (mode, text) = match segment.kind.as_str() {
            "Intro" => (self.settings.skip_intros, "Skip intro"),
            "Recap" => (self.settings.skip_intros, "Skip recap"),
            "Preview" => (self.settings.skip_credits, "Skip preview"),
            "Commercial" => (self.settings.skip_intros, "Skip ad"),
            "Outro" => (self.settings.skip_credits, "Skip credits"),
            _ => return None,
        };
        let end = segment.end_ticks / TICKS_PER_MS;
        let skip = match mode {
            SkipMode::Never => false,
            // Once only: whoever goes back wants to see it.
            SkipMode::Always => self.skipped != Some(end),
            SkipMode::Ask => {
                let rect = Rect::from_min_size(pos2(area.right() - side - 150.0, bottom - 44.0), vec2(150.0, 44.0));
                self.accept || at(ui, rect, |ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| primary_button(ui, "", text).clicked()).inner)
            }
        };
        if skip {
            self.skipped = Some(end);
            self.session.seek(end);
        }
        None
    }

    fn next_card(&mut self, ui: &mut Ui, cx: &mut Cx, next: &Item, corner: Pos2, left: Option<f32>) -> Option<Exit> {
        let size = vec2(420.0, 116.0);
        let rect = Rect::from_min_size(corner - size, size);
        ui.interact(rect, ui.scope_id().with("next card"), Sense::click());
        thick_glass(ui, &cx.images, self.behind.as_ref(), rect, 26.0);
        let still = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(170.0, 96.0));
        ui.painter().rect_filled(still, 16.0, SURFACE_HIGH);
        picture(ui, cx, next.wide().as_ref(), still, 16.0, 0.4, 1.0);
        let x = still.right() + 16.0;
        let title = layout(ui, "Next episode", Weight::Regular, 13.0, DIM, 200.0, 1);
        ui.painter().galley(pos2(x, rect.top() + 12.0), title, DIM);
        let name = layout(ui, &next.subtitle(), Weight::Semibold, 14.5, TEXT, rect.right() - x - 14.0, 1);
        ui.painter().galley(pos2(x, rect.top() + 32.0), name, TEXT);
        let mut exit = None;
        at(ui, Rect::from_min_size(pos2(x, rect.top() + 64.0), vec2(210.0, 40.0)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (button, response) = ui.allocate_exact_size(vec2(112.0, 38.0), Sense::click());
                ui.painter().rect_filled(button, 19.0, white(if left.is_some() { 0.62 } else { 1.0 }));
                if let Some(left) = left {
                    let filled = Rect::from_min_size(button.min, vec2(button.width() * (1.0 - left).clamp(0.0, 1.0), button.height()));
                    ui.painter().with_clip_rect(filled).rect_filled(button, 19.0, Color32::WHITE);
                    ui.ctx().request_repaint();
                }
                ui.painter().text(button.center(), Align2::CENTER_CENTER, "Play now", Weight::Semibold.font(14.5), Color32::BLACK);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    exit = Some(Exit::Play(next.clone()));
                }
                if link(ui, "Not now", 14.0, DIM).clicked() {
                    self.stay = true;
                }
            });
        });
        exit
    }

    /// Nothing worked: say so in a way that helps.
    fn failure(&mut self, ui: &mut Ui, cx: &mut Cx, failure: &Failure) -> Option<Exit> {
        self.awake = None;
        let area = ui.max_rect();
        let item = self.session.item.clone();
        if let Some(behind) = self.art(ui, cx, &item, area, false) {
            soft_picture(ui, &cx.images, &behind.layers[0].0, area, area, 0.0, 1.0);
            ui.painter().rect_filled(area, 0.0, black(0.72));
        }
        window_drag(ui, Rect::from_min_size(area.min, vec2(area.width(), 60.0)));
        let width = 600.0_f32.min(area.width() - 60.0);
        let mut exit = None;
        let mut middle = area.center().x;
        if self.session.live {
            if !ui.ctx().text_edit_focused() {
                self.live_keys(ui, cx);
                self.panel = None;
            }
            if let Some((channel, _)) = self.zap.clone() {
                self.tuning(ui, cx, area, &channel);
                return None;
            }
            // Beside the bad news: everything else that is on.
            if area.width() >= 1120.0 {
                middle = area.center().x - 230.0;
                let list = Rect::from_center_size(pos2(area.center().x + 330.0, area.center().y), vec2(420.0, (area.height() - 160.0).min(620.0)));
                thick_glass(ui, &cx.images, self.behind.as_ref(), list, 26.0);
                if let Some(channel) = self.channel_panel(ui, cx, list.shrink(10.0)) {
                    return Some(Exit::Play(channel));
                }
            }
        }
        let column = Rect::from_min_max(pos2(middle - width / 2.0, area.top()), pos2(middle + width / 2.0, area.bottom()));
        at(ui, column, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let height_id = ui.scope_id().with("height");
                let height: f32 = ui.data(|d| d.get_temp(height_id)).unwrap_or(420.0);
                ui.add_space(((area.height() - height) * 0.42).max(70.0));
                let top = ui.cursor().top();
                label(ui, &failure.title, Weight::Bold, 32.0, TEXT, 3);
                ui.add_space(12.0);
                label(ui, &failure.message, Weight::Regular, 16.0, white(0.8), 12);
                ui.add_space(24.0);
                for advice in &failure.engines {
                    egui::Frame::new().fill(white(0.09)).stroke(Stroke::new(1.0, white(0.10))).corner_radius(22.0).inner_margin(egui::Margin::symmetric(20, 16)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        advise(ui, advice);
                    });
                    ui.add_space(10.0);
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if primary_button(ui, icon::ARROW_CLOCKWISE, "Try again").clicked() {
                        self.session.start_over();
                    }
                    if self.session.live && area.width() < 1120.0 && quiet_button(ui, "", "Next channel").clicked() {
                        self.zap(cx, 1);
                    }
                    if quiet_button(ui, "", "Back").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        exit = self.close(ui);
                    }
                });
                ui.add_space(26.0);
                if link(ui, if self.details { "Hide technical details" } else { "Show technical details" }, 13.5, FAINT).clicked() {
                    self.details = !self.details;
                }
                if self.details {
                    ui.add_space(10.0);
                    label(ui, &failure.details, Weight::Regular, 13.0, DIM, 30);
                    ui.add_space(8.0);
                    if link(ui, "Copy", 13.5, DIM).clicked() {
                        ui.ctx().copy_text(format!("Lumen {} on {}\n{}\n{}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, failure.title, failure.details));
                    }
                }
                let used = ui.cursor().top() - top;
                ui.data_mut(|d| d.insert_temp(height_id, used));
                ui.add_space(40.0);
            });
        });
        exit
    }
}

fn player_button(ui: &mut Ui, glyph: &str, size: f32, name: &str, filled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.1);
    ui.painter().circle_filled(rect.center(), size / 2.0, white(0.16 * hover));
    let weight = if filled { Weight::Icon } else { Weight::Line };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, weight.font(size * 0.5), white(0.9 + 0.1 * hover));
    // Keys belong to the video here, so no button keeps the focus.
    if response.has_focus() {
        response.surrender_focus();
    }
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

/// All keys, in columns.
pub fn key_table(ui: &mut Ui, columns: usize) {
    const HEIGHT: f32 = 27.0;
    let rows = KEYS.len().div_ceil(columns);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * HEIGHT), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, KEYS.iter().map(|(key, does)| format!("{key}: {does}")).collect::<Vec<_>>().join(". ")));
    let width = rect.width() / columns as f32;
    for (i, (key, does)) in KEYS.iter().enumerate() {
        let corner = rect.min + vec2((i / rows) as f32 * width + 12.0, (i % rows) as f32 * HEIGHT + 3.0);
        ui.painter().galley(corner, layout(ui, key, Weight::Medium, 13.5, TEXT, 110.0, 1), TEXT);
        ui.painter().galley(corner + vec2(116.0, 0.0), layout(ui, does, Weight::Regular, 13.5, DIM, width - 134.0, 1), DIM);
    }
}

/// What is wrong with a player, and what to do about it.
fn advise(ui: &mut Ui, advice: &EngineAdvice) {
    label(ui, &advice.problem, Weight::Semibold, 16.5, TEXT, 3);
    ui.add_space(4.0);
    match advice.advice.split_once("run: ") {
        Some((before, command)) => {
            // "In a terminal, run:" says little to somebody who has never done it.
            let known = before.trim_end().trim_end_matches("In a terminal,").trim();
            label(ui, format!("{known} Open a terminal, paste this and press Enter:").trim(), Weight::Regular, 14.5, white(0.7), 3);
            ui.add_space(10.0);
            command_line(ui, command);
        }
        None => {
            label(ui, &advice.advice, Weight::Regular, 14.5, white(0.7), 6);
        }
    }
    ui.add_space(12.0);
    if link(ui, &format!("Go to the {} website", advice.engine.name()), 14.5, TEXT).on_hover_text(advice.engine.website()).clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(advice.engine.website()));
    }
}

/// Something to type into a terminal, with a way to copy it.
fn command_line(ui: &mut Ui, command: &str) {
    let width = ui.available_width();
    let text = layout(ui, command, Weight::Medium, 14.0, TEXT, width - 124.0, 3);
    let (rect, _) = ui.allocate_exact_size(vec2(width, text.size().y + 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 14.0, black(0.4));
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - text.size().y / 2.0), text, TEXT);
    let button = Rect::from_center_size(pos2(rect.right() - 46.0, rect.center().y), vec2(78.0, 32.0));
    let response = ui.interact(button, ui.scope_id().with(command), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Copy {command}")));
    let copied = response.id.with("copied");
    if response.clicked() {
        ui.ctx().copy_text(command.to_owned());
        ui.data_mut(|d| d.insert_temp(copied, true));
    }
    let done = ui.data(|d| d.get_temp::<bool>(copied)).unwrap_or(false);
    ui.painter().rect_filled(button, 16.0, white(if response.hovered() { 0.28 } else { 0.18 }));
    focus_ring(ui, &response, button, 16.0);
    let word = layout(ui, if done { "Copied" } else { "Copy" }, Weight::Semibold, 13.5, TEXT, 80.0, 1);
    ui.painter().galley(button.center() - word.size() / 2.0, word, TEXT);
}

/// Shift sound or subtitles a little. Returns the new delay.
fn delay_line(ui: &mut Ui, rect: Rect, name: &str, delay: i64) -> Option<i64> {
    let mut changed = None;
    at(ui, rect.shrink2(vec2(12.0, 0.0)), |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let galley = layout(ui, name, Weight::Regular, 13.5, DIM, 80.0, 1);
            let (space, _) = ui.allocate_exact_size(vec2(galley.size().x + 10.0, 28.0), Sense::hover());
            ui.painter().galley(pos2(space.left(), space.center().y - galley.size().y / 2.0), galley, DIM);
            if icon_button(ui, icon::MINUS, 28.0, "Earlier", false, false).clicked() {
                changed = Some(delay - 100);
            }
            let galley = layout(ui, &format!("{delay} ms"), Weight::Regular, 13.5, if delay == 0 { DIM } else { TEXT }, 80.0, 1);
            let (space, _) = ui.allocate_exact_size(vec2(68.0, 28.0), Sense::hover());
            ui.painter().galley(space.center() - galley.size() / 2.0, galley, DIM);
            if icon_button(ui, icon::PLUS, 28.0, "Later", false, false).clicked() {
                changed = Some(delay + 100);
            }
        });
    });
    changed
}

/// "16:9" or "2.35:1" as a number.
fn ratio(text: &str) -> Option<f32> {
    let (w, h) = text.split_once(':')?;
    let ratio = w.trim().parse::<f32>().ok()? / h.trim().parse::<f32>().ok()?;
    (0.2..6.0).contains(&ratio).then_some(ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ratios() {
        assert_eq!(ratio("4:3"), Some(4.0 / 3.0));
        assert_eq!(ratio("2.40:1"), Some(2.4));
        assert_eq!(ratio("0:1"), None);
        assert_eq!(ratio("wide"), None);
    }
}
