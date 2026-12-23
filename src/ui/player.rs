//! Watching: the picture, and a strip of controls below it that says what is playing and how.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, Key, Modifiers, OpenUrl, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2, ViewportCommand,
    epaint::RectShape, pos2, vec2,
};
use egui_phosphor::regular as icon;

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
const READOUT: Duration = Duration::from_millis(1500);
const COUNTDOWN: f32 = 10.0;
/// The time line, and the row of controls under it.
const LINE: f32 = 22.0;
const ROW: f32 = 56.0;
/// How wide the window has to be for the volume to have a place in the strip.
const VOLUME_FROM: f32 = 700.0;
/// A line in a menu, and one in the list of episodes.
const ENTRY: f32 = 38.0;
const EPISODE: f32 = 52.0;

/// Every key the player knows, for its own list and for Settings.
pub const KEYS: &[(&str, &str)] = &[
    ("Space, K", "Pause"),
    ("← →", "Skip back, forward"),
    ("J, L", "30 seconds back, forward"),
    ("PgUp PgDn", "Chapter before, after"),
    ("N", "Next episode"),
    ("Enter", "Skip intro, play next"),
    ("↑ ↓, wheel", "Volume"),
    ("M", "Sound off, on"),
    ("S, C", "Next subtitles"),
    ("G, H", "Subtitles earlier, later"),
    ("Shift G, H", "Sound earlier, later"),
    ("[ ]", "Slower, faster"),
    ("F, double click", "Full screen"),
    ("T", "List of subtitles"),
    ("A", "List of sound tracks"),
    ("E", "Episodes"),
    ("X", "Chapters"),
    ("Q", "Quality"),
    ("R", "Speed"),
    ("I", "About this file"),
    ("O", "Keep the controls up"),
    ("?, F1", "These keys"),
    ("Esc", "Close menu, then video"),
    ("Backspace", "Close the video"),
];

#[allow(clippy::large_enum_variant)]
pub enum Exit {
    Close,
    Play(Item),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Panel {
    Episodes,
    Chapters,
    Sound,
    Subtitles,
    Quality,
    Speed,
    Keys,
    /// Only a line under "More", which turns the sound off.
    Volume,
    /// What does not fit in the strip.
    More,
}

/// A control that shows its name, its key and what it is set to.
struct Cell {
    panel: Panel,
    name: &'static str,
    key: &'static str,
    value: String,
}

/// Moving through an open menu with the keyboard.
#[derive(Default)]
struct Menu {
    /// Lines counted so far in this frame, and in the last one.
    at: usize,
    count: usize,
    cursor: Option<usize>,
    /// The cursor shows only once a key was used.
    keyed: bool,
    reveal: bool,
    enter: bool,
}

struct Readout {
    text: String,
    at: Instant,
    on_strip: bool,
}

pub struct PlayerPage {
    session: Session,
    settings: Settings,
    full: Loader<Item>,
    next: Loader<Option<Item>>,
    active: Instant,
    pointer: Option<Pos2>,
    panel: Option<Panel>,
    menu: Menu,
    /// The control the open menu stands on.
    anchor: Rect,
    /// Where the handle is held while dragging, 0 to 1.
    scrub: Option<f32>,
    /// What the last key did.
    readout: Option<Readout>,
    /// The next episode is coming up since.
    countdown: Option<Instant>,
    stay: bool,
    skipped: Option<i64>,
    /// Enter was pressed, for the offer on screen.
    accept: bool,
    awake: Option<keepawake::KeepAwake>,
    fullscreen: bool,
    /// Controls stay up without the mouse.
    pinned: bool,
    about: bool,
    waiting: Option<Instant>,
    /// The page that says what is wrong stays while everything is tried again.
    failed: Option<Failure>,
    /// For the list of episodes.
    seasons: Loader<Vec<Item>>,
    season: Option<String>,
    choosing_season: bool,
    episodes: Loader<Vec<Item>>,
    /// Scrolled, but not yet enough to change the volume.
    wheel: f32,
    /// Everything grows with the window, for a television across the room.
    k: f32,
}

impl PlayerPage {
    pub fn new(cx: &mut Cx, reporter: Arc<Reporter>, item: Item, start_ms: i64) -> Self {
        let ctx = cx.ctx.clone();
        let id = item.id.clone();
        let episode = item.clone();
        let picks = cx.picks_for(&item);
        let session = Session::new(cx.client.clone(), cx.engines.clone(), reporter, &cx.settings, (item, start_ms, picks), move || ctx.request_repaint());
        Self {
            session,
            settings: cx.settings.clone(),
            full: cx.load(move |c| c.item(&id)),
            next: cx.load(move |c| if episode.is("Episode") { c.episode_after(&episode) } else { Ok(None) }),
            active: Instant::now(),
            pointer: None,
            panel: None,
            menu: Menu::default(),
            anchor: Rect::NOTHING,
            scrub: None,
            readout: None,
            countdown: None,
            stay: false,
            skipped: None,
            accept: false,
            awake: None,
            fullscreen: false,
            pinned: false,
            about: false,
            waiting: None,
            failed: None,
            seasons: Loader::default(),
            season: None,
            choosing_season: false,
            episodes: Loader::default(),
            wheel: 0.0,
            k: 1.0,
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

    fn tell(&mut self, text: impl Into<String>) {
        self.readout = Some(Readout { text: text.into(), at: Instant::now(), on_strip: false });
    }

    /// The same for what the strip shows anyway while it is there.
    fn tell_unless_seen(&mut self, text: impl Into<String>) {
        self.tell(text);
        self.readout.iter_mut().for_each(|r| r.on_strip = true);
    }

    /// "24:42 / 42:12"
    fn place(&self) -> String {
        format!("{} / {}", clock(self.session.position_ms()), clock(self.session.length_ms()))
    }

    fn step(&mut self, seconds: i64) {
        self.session.skip(seconds * 1000);
        self.tell_unless_seen(format!("{}{} s    {}", if seconds < 0 { "−" } else { "+" }, seconds.abs(), self.place()));
    }

    fn pause(&mut self) {
        self.session.toggle_pause();
        // While paused it says so by itself.
        self.readout = None;
        if !self.session.paused() {
            self.tell_unless_seen("Playing");
        }
    }

    fn change_volume(&mut self, by: i32) {
        let volume = (self.session.volume as i32 + by).clamp(0, 100) as u32;
        self.session.set_volume(volume, false);
        self.tell_unless_seen(format!("Volume {volume}"));
    }

    fn mute(&mut self) {
        let muted = !self.session.muted;
        self.session.set_volume(self.session.volume, muted);
        self.tell_unless_seen(if muted { "Sound off" } else { "Sound on" });
    }

    fn set_speed(&mut self, rate: f32) {
        self.session.set_rate(rate);
        self.tell_unless_seen(format!("Speed {}", speed(rate)));
    }

    fn shift(&mut self, subtitles: bool, by: i64) {
        let delay = if subtitles { self.session.subtitle_delay_ms } else { self.session.audio_delay_ms } + by;
        if subtitles {
            self.session.set_subtitle_delay(delay);
        } else {
            self.session.set_audio_delay(delay);
        }
        self.tell(format!("{} {}", if subtitles { "Subtitles" } else { "Sound" }, delay_text(delay)));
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
            self.tell_unless_seen(format!("{name}    {}", self.place()));
        }
    }

    fn open(&mut self, cx: &Cx, panel: Panel, keyed: bool) {
        let open = self.panel == Some(panel);
        self.panel = (!open).then_some(panel);
        self.menu = Menu { keyed, reveal: true, ..Default::default() };
        self.choosing_season = false;
        if panel == Panel::Episodes && !open {
            self.load_episodes(cx);
        }
    }

    fn next_episode(&mut self) -> Option<Item> {
        self.next.get().and_then(|n| n.clone())
    }

    fn has_chapters(&mut self) -> bool {
        self.full.get().is_some_and(|i| i.chapters.len() > 1)
    }

    fn has_episodes(&self) -> bool {
        self.session.item.is("Episode") && self.session.item.series_id.is_some()
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Exit> {
        self.session.tick();
        self.keep_awake();
        let area = ui.max_rect();
        self.k = (area.width() / 1440.0).min(area.height() / 860.0).clamp(1.0, 2.4);
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);

        if let Some(failure) = self.session.failure() {
            self.failed = Some(failure.clone());
        } else if self.session.picture().is_some() {
            self.failed = None;
        }
        if let Some(failure) = self.failed.clone() {
            return self.failure(ui, &failure);
        }
        self.picture(ui, cx, area);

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

        // The controls follow the mouse, and nothing else: keys answer with a line of text instead.
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if pointer != self.pointer {
            if self.pointer.is_some() {
                self.active = Instant::now();
                self.menu.keyed = false;
            }
            self.pointer = pointer;
        }
        let strip = Rect::from_min_max(pos2(area.left(), area.bottom() - (LINE + ROW) * self.k), area.max);
        let over = pointer.is_some_and(|p| strip.expand2(vec2(0.0, 12.0)).contains(p));
        let busy = over || self.pinned || self.panel.is_some() || self.scrub.is_some() || self.session.item.is_audio();
        let shown = busy || self.active.elapsed() < HIDE_AFTER;
        if !shown {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        } else if !busy {
            soon(ui, (HIDE_AFTER.saturating_sub(self.active.elapsed()).as_millis() as u64) + 20);
        }

        let mut exit = None;
        let mut below = area.top();
        if shown || self.about {
            (exit, below) = self.heading(ui, area, shown);
        }
        self.readouts(ui, area, below, shown);
        if shown {
            exit = self.strip(ui, cx, area, strip).or(exit);
        }
        let floor = if shown { strip.top() } else { area.bottom() };
        exit = self.offers(ui, cx, area, floor).or(exit);
        self.accept = false;
        self.menu.enter = false;
        if self.session.finished() && exit.is_none() {
            exit = match self.next_episode() {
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

    fn picture(&self, ui: &Ui, cx: &Cx, area: Rect) {
        let item = &self.session.item;
        if let Some((sink, plan)) = self.session.picture() {
            let shape = plan.source.video().and_then(|v| v.aspect_ratio.as_deref()).and_then(ratio);
            let pixels = (plan.hint.width > 0).then(|| plan.hint.width as f32 / plan.hint.height.max(1) as f32);
            let aspect = shape.or(pixels).unwrap_or(16.0 / 9.0);
            render::paint(ui.painter(), area, sink, plan.hint, aspect);
        } else if !item.is_audio() {
            // Something to look at while it opens.
            picture(ui, cx, item.backdrop().or_else(|| item.wide()).or_else(|| item.poster()).as_ref(), area, 0.0, 0.3, 1.0);
        }
        if item.is_audio() {
            let side = area.width().min(area.height()) * 0.56;
            let cover = Rect::from_center_size(area.center() - vec2(0.0, ROW / 2.0), Vec2::splat(side));
            picture(ui, cx, item.poster().or_else(|| item.wide()).as_ref(), cover, 0.0, 0.5, 1.0);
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
        let shifted = |key: Key| ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, key));
        let pressed = |key: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let step = self.settings.skip_seconds as i64;
        // First, so that Escape and the key of another menu in one slow frame open the other menu.
        if self.panel.is_some() && pressed(Key::Escape) {
            self.panel = None;
        }
        if self.panel.is_some() {
            // An open menu takes the keys that move through it.
            for (key, by) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1), (Key::PageUp, -8), (Key::PageDown, 8)] {
                if pressed(key) {
                    self.menu.go(by);
                }
            }
            if pressed(Key::Enter) {
                self.menu.enter = self.menu.keyed;
            }
        }
        // The question mark first: on many keyboards it is Shift and another key.
        if pressed(Key::Questionmark) || pressed(Key::F1) {
            self.open(cx, Panel::Keys, true);
        }
        for (key, by) in [(Key::G, -100), (Key::H, 100)] {
            if shifted(key) {
                self.shift(false, by);
            }
            if pressed(key) && self.session.can_shift_subtitles() {
                self.shift(true, by);
            }
        }
        if pressed(Key::Space) || pressed(Key::K) {
            self.pause();
        }
        for (key, seconds) in [(Key::ArrowLeft, -step), (Key::ArrowRight, step), (Key::J, -30), (Key::L, 30)] {
            if pressed(key) {
                self.step(seconds);
            }
        }
        if pressed(Key::PageUp) {
            self.chapter(false);
        }
        if pressed(Key::PageDown) {
            self.chapter(true);
        }
        if pressed(Key::ArrowUp) {
            self.change_volume(5);
        }
        if pressed(Key::ArrowDown) {
            self.change_volume(-5);
        }
        if pressed(Key::M) {
            self.mute();
        }
        if pressed(Key::F) || pressed(Key::F11) {
            self.set_fullscreen(ui, !self.fullscreen);
        }
        if pressed(Key::S) || pressed(Key::C) {
            self.next_subtitle();
        }
        for (key, by) in [(Key::OpenBracket, -0.25), (Key::CloseBracket, 0.25)] {
            if pressed(key) {
                self.set_speed((self.session.rate + by).clamp(0.5, 2.0));
            }
        }
        for (key, panel) in [(Key::T, Panel::Subtitles), (Key::A, Panel::Sound), (Key::Q, Panel::Quality), (Key::R, Panel::Speed)] {
            if pressed(key) {
                self.open(cx, panel, true);
            }
        }
        if pressed(Key::X) && self.has_chapters() {
            self.open(cx, Panel::Chapters, true);
        }
        if pressed(Key::E) && self.has_episodes() {
            self.open(cx, Panel::Episodes, true);
        }
        if pressed(Key::I) {
            self.about = !self.about;
        }
        if pressed(Key::O) {
            self.pinned = !self.pinned;
            self.active = Instant::now() - HIDE_AFTER;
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
            if self.countdown.is_some() && !self.stay {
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
        if list.is_empty() {
            self.tell("No subtitles in this file");
            return;
        }
        let at = self.session.subtitle().and_then(|c| list.iter().position(|(i, _)| *i == c));
        let next = at.map_or(0, |a| a + 1);
        let pick = list.get(next).cloned();
        self.tell(format!("Subtitles {}", pick.as_ref().map_or("off", |(_, name)| name)));
        self.session.pick_subtitle(pick.map(|(i, _)| i));
    }

    /// What is happening, in words, in the upper left corner. With the controls away a thin line shows the place too.
    fn readouts(&mut self, ui: &Ui, area: Rect, mut top: f32, shown: bool) {
        let k = self.k;
        let mut lines: Vec<String> = Vec::new();
        if let Some(notice) = self.session.notice() {
            lines.push(notice.to_owned());
            soon(ui, 300);
        }
        let waiting = self.session.waiting();
        if !waiting {
            self.waiting = None;
        }
        let since = if waiting { self.waiting.get_or_insert_with(Instant::now).elapsed().as_secs_f32() } else { 0.0 };
        let mut place = false;
        let whole = area.width() >= VOLUME_FROM * k;
        if let Some(readout) = &self.readout {
            if readout.at.elapsed() < READOUT {
                if !(shown && whole && readout.on_strip) {
                    lines.push(readout.text.clone());
                }
                place = true;
                soon(ui, 100);
            } else {
                self.readout = None;
            }
        }
        // A short jump needs no explanation.
        if waiting && since > 0.4 {
            let doing = match (self.session.opening(), self.session.source().is_some()) {
                (Some((engine, true)), _) => format!("The server is converting it for {}", engine.name()),
                (Some((engine, false)), _) => format!("Opening with {}", engine.name()),
                (None, true) => "Waiting for the network".to_owned(),
                (None, false) => "Asking the server".to_owned(),
            };
            lines.push(if since > 3.0 { format!("{doing}, {since:.0} s") } else { doing });
        } else if self.session.paused() && !shown && lines.is_empty() {
            lines.push(format!("Paused    {}", self.place()));
            place = true;
        }
        if !shown && (place || waiting) {
            let line = Rect::from_min_max(pos2(area.left(), area.bottom() - 5.0 * k), area.max);
            ui.painter().rect_filled(line, 0.0, band());
            ui.painter().rect_filled(line, 0.0, white(0.3));
            let done = self.session.position_ms() as f32 / self.session.length_ms().max(1) as f32;
            ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(line.width() * done.clamp(0.0, 1.0), line.height())), 0.0, TEXT);
            if waiting {
                super::widgets::waiting(ui, line, Color32::TRANSPARENT, TEXT);
            }
        }
        for text in &lines {
            let galley = layout(ui, text, Weight::Semibold, 21.0 * k, TEXT, area.width() - 40.0 * k, 2);
            let rect = Rect::from_min_size(pos2(area.left(), top), galley.size() + vec2(32.0, 14.0) * k);
            ui.painter().rect_filled(rect, 0.0, band());
            ui.painter().galley(rect.min + vec2(16.0, 7.0) * k, galley, TEXT);
            top = rect.bottom();
        }
    }

    /// The upper left corner: the way back, and what this is. Also returns where it ends.
    fn heading(&mut self, ui: &mut Ui, area: Rect, shown: bool) -> (Option<Exit>, f32) {
        let k = self.k;
        if shown {
            window_drag(ui, Rect::from_min_size(area.min, vec2(area.width(), 60.0)));
        }
        let item = &self.session.item;
        let facts = if self.about { self.session.how() } else { Default::default() };
        let mac = if cfg!(target_os = "macos") && !self.fullscreen { 30.0 } else { 0.0 };
        let back = Rect::from_min_size(area.min + vec2(0.0, mac), vec2(64.0, ROW) * k);
        let room = area.right() - back.right() - 32.0 * k;
        let mut lines = vec![layout(ui, item.headline(), Weight::Bold, 40.0 * k, TEXT, room, 1)];
        let below = [item.subtitle(), facts[0].clone(), facts[1].clone()];
        lines.extend(below.iter().filter(|f| !f.is_empty()).map(|f| layout(ui, &spaced(f), Weight::Medium, 16.0 * k, TEXT, room, 2)));
        let size = lines.iter().fold(Vec2::ZERO, |size, g| vec2(size.x.max(g.size().x), size.y + g.size().y));
        let plate = Rect::from_min_max(area.min, pos2(back.right() + size.x + 24.0 * k, (back.top() + size.y + 18.0 * k).max(back.bottom())));
        ui.interact(plate, ui.scope_id().with("heading"), Sense::click());
        ui.painter().rect_filled(plate, 0.0, band());
        let mut y = back.top() + 9.0 * k;
        for line in lines {
            let height = line.size().y;
            ui.painter().galley(pos2(back.right() + 6.0 * k, y), line, TEXT);
            y += height;
        }
        let response = press(ui, back, "Back");
        paint_cell(ui, back, "Esc", "", "Back", response.hovered(), false, k);
        (if response.clicked() { self.close(ui) } else { None }, plate.bottom())
    }

    /// The controls that open something, in the order they stand in.
    fn cells(&mut self) -> Vec<Cell> {
        let now = self.session.position_ms();
        let mut cells = Vec::new();
        let mut add = |panel, name, key, value| cells.push(Cell { panel, name, key, value });
        if self.has_episodes() {
            add(Panel::Episodes, "Episode", "E", self.session.item.episode_code().unwrap_or_else(|| "List".into()));
        }
        if let Some(full) = self.full.get().filter(|f| f.chapters.len() > 1) {
            let at = full.chapters.iter().rposition(|c| c.start_position_ticks / TICKS_PER_MS <= now + 500).unwrap_or(0);
            let name = full.chapters[at].name.clone().unwrap_or_else(|| format!("Chapter {}", at + 1));
            add(Panel::Chapters, "Chapter", "X", name);
        }
        let name_of = |kind, index: Option<i32>| self.session.source().and_then(|s| s.tracks(kind).into_iter().find(|t| Some(t.index) == index)).map(|t| t.name);
        add(Panel::Sound, "Sound", "A", name_of("Audio", self.session.audio()).unwrap_or_else(|| "None".into()));
        add(Panel::Subtitles, "Subtitles", "T", name_of("Subtitle", self.session.subtitle()).unwrap_or_else(|| "Off".into()));
        if !self.session.item.is_audio() {
            add(Panel::Quality, "Quality", "Q", self.session.quality().map_or("Original".into(), |b| format!("{} Mbit/s", b / 1_000_000)));
        }
        add(Panel::Speed, "Speed", "R", speed(self.session.rate));
        cells
    }

    fn strip(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect, rect: Rect) -> Option<Exit> {
        let k = self.k;
        let mut exit = None;
        // A click that just misses a control should not pause.
        ui.interact(rect, ui.scope_id().with("strip"), Sense::click());
        ui.painter().rect_filled(rect, 0.0, band());
        let row = Rect::from_min_max(pos2(rect.left(), rect.top() + LINE * k), rect.max);
        let (keys, volume, skips) = (row.width() >= 900.0 * k, row.width() >= VOLUME_FROM * k, row.width() >= 600.0 * k);
        let tiny = row.width() < 480.0 * k;

        // From the left: play, skip, time, next.
        let mut left = row.left();
        let mut take = |width: f32| {
            let cell = Rect::from_min_size(pos2(left, row.top()), vec2(width * k, row.height()));
            left = cell.right();
            cell
        };
        let paused = self.session.paused();
        if glyph_cell(ui, take(68.0), if paused { icon::PLAY } else { icon::PAUSE }, 27.0 * k, if paused { "Play (Space)" } else { "Pause (Space)" }).clicked() {
            self.pause();
        }
        if skips {
            let step = self.settings.skip_seconds as i64;
            for (key, seconds, name) in [("←", -step, "seconds back"), ("→", step, "seconds forward")] {
                let cell = take(56.0);
                let response = press(ui, cell, &format!("{step} {name}"));
                paint_cell(ui, cell, key, "", &format!("{}{step} s", if seconds < 0 { "−" } else { "+" }), response.hovered(), false, k);
                if response.clicked() {
                    self.step(seconds);
                }
            }
        }
        let long = self.session.length_ms() >= 3_600_000;
        let time = take(if tiny { 84.0 } else if long { 158.0 } else { 122.0 });
        self.time(ui, time, tiny);
        if keys && let Some(next) = self.next_episode() {
            let cell = take(82.0);
            let response = press(ui, cell, &format!("Next: {}", next.subtitle()));
            paint_cell(ui, cell, "Next", "N", &next.episode_code().unwrap_or_else(|| "Episode".into()), response.hovered(), false, k);
            if response.on_hover_text(&next.name).clicked() {
                exit = Some(Exit::Play(next));
            }
        }

        // From the right: full screen, keys, volume.
        let mut right = row.right();
        let from_right = |right: &mut f32, width: f32| {
            let cell = Rect::from_min_max(pos2(*right - width, row.top()), pos2(*right, row.bottom()));
            *right = cell.left();
            cell
        };
        let (glyph, name) = if self.fullscreen { (icon::CORNERS_IN, "Leave full screen (F)") } else { (icon::CORNERS_OUT, "Full screen (F)") };
        if glyph_cell(ui, from_right(&mut right, 56.0 * k), glyph, 23.0 * k, name).clicked() {
            self.set_fullscreen(ui, !self.fullscreen);
        }
        if keys {
            let cell = from_right(&mut right, 56.0 * k);
            let response = press(ui, cell, "Keys");
            if response.clicked() {
                self.open(cx, Panel::Keys, false);
            }
            if self.panel == Some(Panel::Keys) {
                self.anchor = cell;
            }
            paint_cell(ui, cell, "?", "", "Keys", response.hovered(), self.panel == Some(Panel::Keys), k);
        }
        if volume {
            self.volume_cell(ui, from_right(&mut right, 128.0 * k));
        }

        // Between them as many of the rest as fit; the others go under "More". Subtitles and sound give way last.
        let mut cells = self.cells();
        let mut hidden = Vec::new();
        let more = 72.0 * k;
        let room = right - left;
        let width_of = |cell: &Cell| cell_width(ui, cell.name, cell.key, &cell.value, k);
        let fits = |cells: &[Cell], hidden: usize| cells.iter().map(width_of).sum::<f32>() + if hidden > 0 || !keys { more } else { 0.0 } <= room;
        for panel in [Panel::Speed, Panel::Quality, Panel::Chapters, Panel::Episodes, Panel::Sound, Panel::Subtitles] {
            if fits(&cells, hidden.len()) {
                break;
            }
            // Playing at another speed is worth knowing.
            if panel == Panel::Speed && self.session.rate != 1.0 && row.width() > 1000.0 * k {
                continue;
            }
            if let Some(at) = cells.iter().position(|c| c.panel == panel) {
                hidden.insert(0, cells.remove(at));
            }
        }
        if !volume {
            hidden.push(Cell { panel: Panel::Volume, name: if self.session.muted { "Sound on" } else { "Sound off" }, key: "M", value: format!("Volume {}", self.session.volume) });
        }
        if !keys {
            hidden.push(Cell { panel: Panel::Keys, name: "Keys", key: "?", value: String::new() });
        }
        if !hidden.is_empty() {
            let cell = from_right(&mut right, more);
            let response = press(ui, cell, "More");
            if response.clicked() {
                self.open(cx, Panel::More, false);
            }
            let open = self.panel.is_some_and(|p| p == Panel::More || hidden.iter().any(|h| h.panel == p));
            if open {
                self.anchor = cell;
            }
            paint_cell(ui, cell, &hidden.len().to_string(), "", "More", response.hovered(), open, k);
        }
        let mut placed = Vec::new();
        for cell in cells.iter().rev() {
            let place = from_right(&mut right, cell_width(ui, cell.name, cell.key, &cell.value, k));
            let response = press(ui, place, &format!("{}: {}", cell.name, cell.value));
            if response.clicked() {
                self.open(cx, cell.panel, false);
            }
            placed.push((place, response.hovered(), cell));
        }
        // Painted after all of them had their say, so that no two look open.
        for (place, hovered, cell) in placed {
            let open = self.panel == Some(cell.panel);
            if open {
                self.anchor = place;
            }
            paint_cell(ui, place, cell.name, cell.key, &cell.value, hovered, open, k);
        }

        self.time_line(ui, cx, Rect::from_min_max(rect.min, pos2(rect.right(), row.top())));
        if let Some(panel) = self.panel {
            self.menu.begin();
            if let Some(episode) = self.show_panel(ui, cx, panel, area, rect.top(), &hidden) {
                exit = Some(Exit::Play(episode));
            }
            self.menu.count = self.menu.at;
        }
        exit
    }

    fn time(&self, ui: &Ui, cell: Rect, short: bool) {
        let k = self.k;
        let now = self.scrub.map_or(self.session.position_ms(), |s| (s * self.session.length_ms() as f32) as i64);
        let left = self.session.length_ms() - now;
        let above = if self.session.length_ms() <= 0 {
            String::new()
        } else {
            let end = chrono::Local::now() + chrono::Duration::milliseconds((left as f32 / self.session.rate) as i64);
            format!("Ends {}", end.format("%H:%M"))
        };
        paint_cell(ui, cell, &above, "", "", false, false, k);
        let (x, y) = (cell.left() + 12.0 * k, cell.top() + VALUE * k);
        let now = clock(now);
        let galley = layout(ui, &now, Weight::Semibold, 18.0 * k, TEXT, cell.width(), 1);
        ui.painter().galley(pos2(x, y), galley, TEXT);
        if !short {
            // Digits differ in width; the total should not dance.
            let widest: String = now.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
            let x = x + layout(ui, &widest, Weight::Semibold, 18.0 * k, TEXT, cell.width(), 1).size().x + 5.0 * k;
            let galley = layout(ui, &format!("/ {}", clock(self.session.length_ms())), Weight::Semibold, 18.0 * k, DIM, cell.width(), 1);
            ui.painter().galley(pos2(x, y), galley, DIM);
        }
    }

    fn volume_cell(&mut self, ui: &mut Ui, cell: Rect) {
        let k = self.k;
        let (volume, muted) = (self.session.volume, self.session.muted);
        let (head, body) = cell.split_top_bottom_at_y(cell.top() + 27.0 * k);
        let name = press(ui, head, if muted { "Sound on (M)" } else { "Sound off (M)" });
        if name.on_hover_text(if muted { "Click for sound" } else { "Click for silence" }).clicked() {
            self.mute();
        }
        let value = if muted { "Off".to_owned() } else { volume.to_string() };
        paint_cell(ui, cell, "Volume", "M", "", false, false, k);
        let galley = layout(ui, &value, Weight::Semibold, 18.0 * k, TEXT, 60.0 * k, 1);
        ui.painter().galley(pos2(cell.right() - 10.0 * k - galley.size().x, cell.top() + VALUE * k), galley, TEXT);
        let track = Rect::from_min_size(pos2(cell.left() + 12.0 * k, cell.top() + 36.5 * k), vec2(68.0, 6.0) * k);
        let grip = Rect::from_min_max(pos2(cell.left(), body.top()), pos2(track.right() + 8.0 * k, body.bottom()));
        let response = ui.interact(grip, ui.scope_id().with("volume"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(volume), "Volume"));
        if let Some(pos) = response.interact_pointer_pos() {
            let level = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            self.session.set_volume((level * 100.0).round() as u32, false);
        }
        if ui.rect_contains_pointer(cell) {
            self.wheel += ui.input(|i| i.smooth_scroll_delta().y);
            if self.wheel.abs() >= 20.0 {
                self.session.set_volume((volume as i32 + (self.wheel / 10.0) as i32).clamp(0, 100) as u32, false);
                self.wheel = 0.0;
            }
        }
        let level = if self.session.muted { 0.0 } else { self.session.volume as f32 / 100.0 };
        ui.painter().rect_filled(track, 0.0, white(0.3));
        ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * level, track.height())), 0.0, TEXT);
        response.on_hover_cursor(CursorIcon::PointingHand);
    }

    /// The whole width of the window, cut where chapters begin; intro and credits stand out a little.
    fn time_line(&mut self, ui: &mut Ui, cx: &mut Cx, zone: Rect) {
        let k = self.k;
        let length = self.session.length_ms().max(1);
        let now = self.session.position_ms();
        // Easier to hit than it is to see.
        let grip = Rect::from_min_max(zone.min - vec2(0.0, 6.0 * k), zone.max);
        let response = ui.interact(grip, ui.scope_id().with("time"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::slider(true, now as f64 / 1000.0, "Time"));
        let held = response.hovered() || self.scrub.is_some();
        let track = Rect::from_center_size(zone.center(), vec2(zone.width(), if held { 10.0 } else { 6.0 } * k));
        let place = |ms: i64| track.left() + track.width() * (ms as f32 / length as f32).clamp(0.0, 1.0);
        let head = self.scrub.map_or(place(now), |s| track.left() + track.width() * s);
        let mut cuts = vec![0];
        if let Some(full) = self.full.get() {
            cuts.extend(full.chapters.iter().skip(1).map(|c| c.start_position_ticks / TICKS_PER_MS));
        }
        let painter = ui.painter();
        let piece = |from: f32, to: f32, color: Color32| {
            if to > from {
                painter.rect_filled(Rect::from_min_max(pos2(from, track.top()), pos2(to, track.bottom())), 0.0, color);
            }
        };
        for (i, start) in cuts.iter().enumerate() {
            let from = place(*start) + if i > 0 { 1.5 * k } else { 0.0 };
            let to = cuts.get(i + 1).map_or(track.right(), |next| place(*next) - 1.5 * k);
            piece(from.max(head), to, white(0.3));
            for segment in self.session.segments.iter().filter(|s| !segment_name(&s.kind).is_empty()) {
                piece(from.max(head).max(place(segment.start_ticks / TICKS_PER_MS)), to.min(place(segment.end_ticks / TICKS_PER_MS)), white(0.3));
            }
            piece(from, to.min(head), TEXT);
        }
        let handle = pos2(head.clamp(track.left() + 3.0 * k, track.right() - 3.0 * k), track.center().y);
        painter.rect_filled(Rect::from_center_size(handle, vec2(6.0, 20.0) * k), 0.0, TEXT);
        if self.waiting.is_some_and(|w| w.elapsed() > Duration::from_millis(400)) {
            waiting(ui, track, Color32::TRANSPARENT, TEXT);
        }

        let at = |pos: Pos2| ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        if let Some(pos) = response.interact_pointer_pos().or(response.hover_pos().filter(|_| response.clicked())) {
            self.scrub = Some(at(pos));
        }
        if (response.drag_stopped() || response.clicked())
            && let Some(target) = self.scrub.take()
        {
            self.session.seek((target * length as f32) as i64);
        }
        if let Some(pos) = response.hover_pos().or(response.interact_pointer_pos())
            && self.panel.is_none()
        {
            self.preview(ui, cx, at(pos), track, length);
        }
    }

    /// What is at this point of the film.
    fn preview(&mut self, ui: &mut Ui, cx: &Cx, position: f32, track: Rect, length: i64) {
        let k = self.k;
        let zone_top = track.center().y - LINE * k / 2.0;
        let ms = (position * length as f32) as i64;
        let mut text = clock(ms);
        let mut sheet = None;
        let source = self.session.source().and_then(|s| s.id.clone());
        if let Some(full) = self.full.get() {
            if let Some(chapter) = full.chapters.iter().rev().find(|c| c.start_position_ticks / TICKS_PER_MS <= ms).and_then(|c| c.name.clone()) {
                text = format!("{text}    {chapter}");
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
        if let Some(segment) = self.session.segments.iter().find(|s| s.kind != "Unknown" && (s.start_ticks..s.end_ticks).contains(&(ms * TICKS_PER_MS))) {
            let name = segment_name(&segment.kind);
            if !text.contains(name) {
                text = format!("{text}    {name}");
            }
        }
        let picture = sheet.and_then(|(url, info, tile)| cx.images.get(&url).map(|(texture, _)| (texture, info, tile)));
        let galley = layout(ui, &text, Weight::Medium, 15.5 * k, TEXT, if picture.is_some() { 216.0 } else { 320.0 } * k, 1);
        let line = galley.size().y + 8.0 * k;
        let size = match &picture {
            Some((_, info, _)) => vec2(240.0, 240.0 * info.height as f32 / info.width.max(1) as f32) * k,
            None => Vec2::ZERO,
        };
        let width = size.x.max(galley.size().x + 24.0 * k);
        let center = (track.left() + track.width() * position).clamp(track.left() + width / 2.0, (track.right() - width / 2.0).max(track.left() + width / 2.0));
        let rect = Rect::from_min_max(pos2(center - width / 2.0, zone_top - size.y - line), pos2(center + width / 2.0, zone_top));
        ui.painter().rect_filled(rect, 0.0, SURFACE);
        ui.painter().galley(pos2(rect.left() + 12.0 * k, rect.bottom() - line + 4.0 * k), galley, TEXT);
        if let Some((texture, info, tile)) = picture {
            let still = Rect::from_min_size(pos2(center - size.x / 2.0, rect.top()), size);
            let (column, line) = (tile as u32 % info.tile_width, tile as u32 / info.tile_width);
            let whole = texture.resolution_vec2();
            let uv = Rect::from_min_size(
                pos2(column as f32 * info.width as f32 / whole.x, line as f32 * info.height as f32 / whole.y),
                vec2(info.width as f32 / whole.x, info.height as f32 / whole.y),
            );
            ui.painter().add(RectShape::filled(still, 0.0, Color32::WHITE).with_texture(texture.id(), uv));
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

    /// A menu stands on the control it belongs to. Returns the episode to play instead.
    fn show_panel(&mut self, ui: &mut Ui, cx: &mut Cx, panel: Panel, area: Rect, floor: f32, hidden: &[Cell]) -> Option<Item> {
        let k = self.k;
        let tracks = |kind| self.session.source().map(|s| s.tracks(kind)).unwrap_or_default();
        let (mut sounds, mut subtitles) = (tracks("Audio"), tracks("Subtitle"));
        // The languages the viewer asked for come first.
        let first = |tracks: &mut Vec<Track>, wanted: &Option<String>| {
            if let Some(wanted) = wanted {
                tracks.sort_by_key(|t| !t.language.as_deref().is_some_and(|l| same_language(l, wanted)));
            }
        };
        first(&mut sounds, &self.settings.audio_language);
        first(&mut subtitles, &self.settings.subtitle_language);
        // Nothing is gained by asking for more than the file has.
        let most = self.session.source().and_then(|s| s.bitrate).filter(|b| *b > 0).unwrap_or(i64::MAX);
        let chosen = self.session.quality();
        let qualities: Vec<_> = QUALITIES.iter().filter(|(v, _)| v.is_none_or(|v| v < most) || *v == chosen).collect();
        let chapters = self.full.get().map(|i| i.chapters.clone()).unwrap_or_default();
        let seasons = self.seasons.get().map(|s| s.to_vec()).unwrap_or_default();
        let columns = if area.width() > 640.0 * k { 2 } else { 1 };

        // As large as what is in it, up to a point. The second number is what stays put below the list.
        let lines = |count: usize| count as f32 * ENTRY;
        let (width, list, foot) = match panel {
            Panel::Sound => (400.0, lines(sounds.len()), 46.0),
            Panel::Subtitles => (360.0, lines(subtitles.len() + 1), 46.0),
            Panel::Quality => (400.0, lines(qualities.len()), 58.0),
            Panel::Speed => (180.0, lines(SPEEDS.len()), 0.0),
            Panel::Chapters => (400.0, lines(chapters.len()), 0.0),
            Panel::Episodes if self.choosing_season => (460.0, lines(seasons.len()), ROW - 12.0),
            Panel::Episodes => (460.0, self.episodes.get().map_or(4, |e| e.len().max(1)) as f32 * EPISODE, ROW - 12.0),
            Panel::Keys => (320.0 * columns as f32, KEYS.len().div_ceil(columns) as f32 * 28.0, 0.0),
            Panel::Volume => (0.0, 0.0, 0.0),
            Panel::More => (300.0, lines(hidden.len()), 0.0),
        };
        let pad = 8.0 * k;
        let size = vec2((width * k).min(area.width()), ((list + foot) * k + pad * 2.0).min(floor - area.top()).min((620.0 * k).max(area.height() * 0.62)));
        let left = (self.anchor.right() - size.x).max(area.left());
        let rect = Rect::from_min_size(pos2(left, floor - size.y), size);
        // Catches clicks that would pause the video.
        ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
        ui.painter().rect_filled(rect, 0.0, SURFACE);
        let inside = rect.shrink2(vec2(0.0, pad));
        let (body, foot) = inside.split_top_bottom_at_y(inside.bottom() - foot * k);

        let mut play = None;
        match panel {
            Panel::Sound => {
                self.list(ui, body, "sound", |ui, page| {
                    for track in &sounds {
                        if page.entry(ui, &track.name, &track.detail, page.session.audio() == Some(track.index)) {
                            page.session.pick_audio(track.index);
                        }
                    }
                });
                if let Some(by) = delay_line(ui, foot, "Shift G, H", self.session.audio_delay_ms, k) {
                    self.shift(false, by);
                }
            }
            Panel::Subtitles => {
                self.list(ui, body, "subtitles", |ui, page| {
                    if page.entry(ui, "Off", "", page.session.subtitle().is_none()) {
                        page.session.pick_subtitle(None);
                    }
                    for track in &subtitles {
                        if page.entry(ui, &track.name, &track.detail, page.session.subtitle() == Some(track.index)) {
                            page.session.pick_subtitle(Some(track.index));
                        }
                    }
                });
                if self.session.can_shift_subtitles() {
                    if let Some(by) = delay_line(ui, foot, "G, H", self.session.subtitle_delay_ms, k) {
                        self.shift(true, by);
                    }
                } else {
                    let why = match (subtitles.is_empty(), self.session.subtitle()) {
                        (true, _) => "This file has no subtitles",
                        (_, None) => "S switches to the next one",
                        _ => "Part of the picture, so they cannot be shifted",
                    };
                    note(ui, foot, &[why], k);
                }
            }
            Panel::Quality => {
                self.list(ui, body, "quality", |ui, page| {
                    for (value, name) in &qualities {
                        let (name, detail) = name.split_once(", ").unwrap_or((name, "The file as it is"));
                        if page.entry(ui, name, detail, chosen == *value) {
                            page.session.set_quality(*value);
                        }
                    }
                });
                let how = self.session.how();
                note(ui, foot, &[&how[0], &how[1]], k);
            }
            Panel::Speed => self.list(ui, body, "speed", |ui, page| {
                for rate in SPEEDS {
                    if page.entry(ui, &speed(rate), "", page.session.rate == rate) {
                        page.session.set_rate(rate);
                    }
                }
            }),
            Panel::Chapters => {
                let now = self.session.position_ms();
                let current = chapters.iter().rposition(|c| c.start_position_ticks / TICKS_PER_MS <= now + 500);
                self.list(ui, body, "chapters", |ui, page| {
                    for (i, chapter) in chapters.iter().enumerate() {
                        let start = chapter.start_position_ticks / TICKS_PER_MS;
                        let name = chapter.name.clone().unwrap_or_else(|| format!("Chapter {}", i + 1));
                        if page.entry(ui, &name, &clock(start), Some(i) == current) {
                            page.session.seek(start);
                            page.panel = None;
                        }
                    }
                });
            }
            Panel::Episodes => play = self.episode_panel(ui, cx, body, foot, &seasons),
            Panel::Keys => self.list(ui, body, "keys", |ui, page| {
                key_table(ui, columns, k);
                // The arrows have nothing to choose here.
                page.menu.keyed = false;
            }),
            Panel::Volume => {}
            Panel::More => self.list(ui, body, "more", |ui, page| {
                for cell in hidden {
                    // Cut the value here: the name and the key have to stay whole.
                    let mut value: String = cell.value.chars().take(20).collect();
                    if value.len() < cell.value.len() {
                        value = format!("{}…", value.trim_end());
                    }
                    let detail = if value.is_empty() { cell.key.to_owned() } else { format!("{value}    {}", cell.key) };
                    if page.entry(ui, cell.name, &detail, false) {
                        let keyed = page.menu.keyed;
                        if cell.panel == Panel::Volume {
                            page.mute();
                            continue;
                        }
                        page.open(cx, cell.panel, keyed);
                        ui.ctx().request_repaint();
                    }
                }
            }),
        }
        play
    }

    fn episode_panel(&mut self, ui: &mut Ui, cx: &mut Cx, body: Rect, foot: Rect, seasons: &[Item]) -> Option<Item> {
        let k = self.k;
        let at_season = seasons.iter().position(|s| Some(&s.id) == self.season.as_ref());
        let mut season = None;
        // The season stands below the list, next to the control that opened it.
        if let Some(at) = at_season {
            let button = |x: f32, width: f32| Rect::from_min_size(pos2(x, foot.top() + 8.0 * k), vec2(width, foot.height() - 8.0 * k));
            let side = 48.0 * k;
            let name = button(foot.left() + side, foot.width() - side * 2.0);
            if seasons.len() > 1 {
                for (glyph, x, other, says) in [(icon::CARET_LEFT, foot.left(), at.checked_sub(1), "Season before"), (icon::CARET_RIGHT, foot.right() - side, Some(at + 1), "Season after")] {
                    if let Some(other) = other.and_then(|o| seasons.get(o))
                        && glyph_cell(ui, button(x, side), glyph, 18.0 * k, says).clicked()
                    {
                        season = Some(other.id.clone());
                    }
                }
                let response = press(ui, name, "Choose season");
                if response.hovered() || self.choosing_season {
                    ui.painter().rect_filled(name, 0.0, SURFACE_HIGH);
                }
                if response.clicked() {
                    self.choosing_season = !self.choosing_season;
                    self.menu = Menu { reveal: true, ..Default::default() };
                    ui.ctx().request_repaint();
                }
            }
            let galley = layout(ui, &seasons[at].name, Weight::Semibold, 19.0 * k, TEXT, name.width() - 20.0 * k, 1);
            ui.painter().galley(name.center() - galley.size() / 2.0, galley, TEXT);
        }
        if self.choosing_season {
            self.list(ui, body, "seasons", |ui, page| {
                for (i, item) in seasons.iter().enumerate() {
                    if page.entry(ui, &item.name, "", Some(i) == at_season) {
                        season = Some(item.id.clone());
                    }
                }
            });
        }
        if let Some(season) = season {
            self.season = Some(season);
            self.choosing_season = false;
            self.episodes = Loader::default();
            self.menu = Menu { keyed: self.menu.keyed, reveal: true, ..Default::default() };
            self.load_episodes(cx);
            ui.ctx().request_repaint();
            return None;
        }
        if self.choosing_season {
            return None;
        }
        if self.episodes.error().is_some() {
            note(ui, body, &["The list did not load. Close it and open it again."], k);
            self.episodes = Loader::default();
            return None;
        }
        let Some(episodes) = self.episodes.get().map(|e| e.to_vec()) else {
            note(ui, body, &["Loading"], k);
            return None;
        };
        let current = self.session.item.id.clone();
        let mut play = None;
        let id = self.season.clone().unwrap_or_default();
        self.list(ui, body, &id, |ui, page| {
            for episode in &episodes {
                let here = episode.id == current;
                let (rect, clicked, (ink, soft)) = page.line(ui, EPISODE, &episode.subtitle(), here);
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let still = Rect::from_min_size(rect.min + vec2(42.0, 4.0) * k, vec2(78.0, 44.0) * k);
                ui.painter().rect_filled(still, 0.0, SURFACE_HIGH);
                picture(ui, cx, episode.wide().as_ref(), still, 0.0, 0.4, 1.0);
                if let Some(progress) = episode.progress().filter(|_| !here) {
                    progress_bar(ui.painter(), Rect::from_min_size(pos2(still.left(), still.bottom() - 4.0 * k), vec2(still.width(), 4.0 * k)), progress);
                }
                let state = match episode.progress() {
                    _ if here => "Playing".to_owned(),
                    _ if episode.user_data.played => "Watched".to_owned(),
                    Some(_) => format!("{} left", duration(episode.runtime_ms() - episode.resume_ms())),
                    None => duration(episode.runtime_ms()),
                };
                let state = layout(ui, &state, Weight::Regular, 14.5 * k, soft, 120.0 * k, 1);
                let x = rect.right() - 16.0 * k - state.size().x;
                let number = episode.index_number.map(|n| n.to_string()).unwrap_or_default();
                let number = layout(ui, &number, Weight::Medium, 15.5 * k, soft, 40.0 * k, 1);
                let left = still.right() + 12.0 * k;
                let name = layout(ui, &episode.name, Weight::Medium, 15.5 * k, ink, x - left - 38.0 * k, 1);
                for (x, galley) in [(left, number), (left + 26.0 * k, name), (x, state)] {
                    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
                }
                if clicked && !here {
                    play = Some(episode.clone());
                }
            }
        });
        play
    }

    fn list(&mut self, ui: &mut Ui, rect: Rect, id: &str, add: impl FnOnce(&mut Ui, &mut Self)) {
        at(ui, rect, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The bar stays visible: it says that there is more.
            ui.spacing_mut().scroll = egui::style::ScrollStyle { dormant_handle_opacity: 0.5, ..egui::style::ScrollStyle::floating() };
            egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| add(ui, self));
        });
    }

    /// One line to choose in a menu: where it is, whether it was chosen, and the colours for what is written on it.
    fn line(&mut self, ui: &mut Ui, height: f32, name: &str, selected: bool) -> (Rect, bool, (Color32, Color32)) {
        let k = self.k;
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height * k), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
        let i = self.menu.at;
        self.menu.at += 1;
        if selected && self.menu.cursor.is_none() {
            self.menu.cursor = Some(i);
        }
        let here = self.menu.cursor == Some(i);
        if here && std::mem::take(&mut self.menu.reveal) {
            ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
        }
        // One line is paper at a time: the one the keys are on, or the one under the pointer.
        let lit = if self.menu.keyed { here } else { response.hovered() };
        let ink = if lit { (INK, INK_DIM) } else { (TEXT, DIM) };
        if lit {
            ui.painter().rect_filled(rect, 0.0, TEXT);
        }
        if selected {
            ui.painter().text(rect.left_center() + vec2(14.0 * k, 0.0), Align2::LEFT_CENTER, icon::CHECK, Weight::Line.font(16.0 * k), ink.0);
        }
        let clicked = response.on_hover_cursor(CursorIcon::PointingHand).clicked() || (lit && self.menu.keyed && std::mem::take(&mut self.menu.enter));
        (rect, clicked, ink)
    }

    fn entry(&mut self, ui: &mut Ui, name: &str, detail: &str, selected: bool) -> bool {
        let k = self.k;
        let (rect, clicked, (ink, soft)) = self.line(ui, ENTRY, name, selected);
        let detail = layout(ui, &spaced(detail), Weight::Regular, 14.5 * k, soft, rect.width() * 0.62, 1);
        let x = rect.right() - 16.0 * k - detail.size().x;
        let left = rect.left() + 42.0 * k;
        let name = layout(ui, name, Weight::Medium, 15.5 * k, ink, x - left - 12.0 * k, 1);
        ui.painter().galley(pos2(left, rect.center().y - name.size().y / 2.0), name, ink);
        ui.painter().galley(pos2(x, rect.center().y - detail.size().y / 2.0), detail, soft);
        clicked
    }

    /// "Skip intro", and the next episode towards the end. They stand in the lower right corner, where Enter takes them.
    fn offers(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect, floor: f32) -> Option<Exit> {
        if self.session.picture().is_none() || self.panel.is_some() {
            return None;
        }
        let now = self.session.position_ms();
        let length = self.session.length_ms();
        let segment = self.session.segment().cloned();
        let credits = segment.as_ref().is_some_and(|s| s.kind == "Outro");

        // The next episode: during the credits, or for the last seconds when nobody knows where they start.
        let knows_credits = self.session.segments.iter().any(|s| s.kind == "Outro");
        let near_end = length > 0 && (credits || (!knows_credits && now > length - 25_000));
        if near_end && !self.stay && let Some(next) = self.next_episode() {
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
            return self.next_offer(ui, cx, &next, pos2(area.right(), floor), counting.then_some(left));
        }
        if !near_end {
            self.countdown = None;
        } else if self.stay {
            // Whoever wants to see the credits is not asked a second time.
            return None;
        }

        let segment = segment?;
        let mode = match segment.kind.as_str() {
            "Intro" | "Recap" | "Commercial" => self.settings.skip_intros,
            "Preview" | "Outro" => self.settings.skip_credits,
            _ => return None,
        };
        let end = segment.end_ticks / TICKS_PER_MS;
        let skip = match mode {
            SkipMode::Never => false,
            // Once only: whoever goes back wants to see it.
            SkipMode::Always => self.skipped != Some(end),
            SkipMode::Ask => {
                let text = format!("Skip {}", segment_name(&segment.kind).to_lowercase());
                offer(ui, pos2(area.right(), floor), &format!("Enter, to {}", clock(end)), &text, self.k) || self.accept
            }
        };
        if skip {
            self.skipped = Some(end);
            self.session.seek(end);
            self.tell(format!("Skipped {}", segment_name(&segment.kind).to_lowercase()));
        }
        None
    }

    fn next_offer(&mut self, ui: &mut Ui, cx: &mut Cx, next: &Item, corner: Pos2, left: Option<f32>) -> Option<Exit> {
        let k = self.k;
        let still = vec2(178.0, 100.0) * k;
        let width = (478.0 * k).min(ui.max_rect().width());
        let rect = Rect::from_min_max(corner - vec2(width, still.y), corner);
        ui.interact(rect, ui.scope_id().with("next"), Sense::click());
        ui.painter().rect_filled(rect, 0.0, SURFACE);
        let mut x = rect.left();
        if width > 400.0 * k {
            let still = Rect::from_min_size(rect.min, still);
            ui.painter().rect_filled(still, 0.0, SURFACE_HIGH);
            picture(ui, cx, next.wide().as_ref(), still, 0.0, 0.4, 1.0);
            x = still.right();
        }
        let above = match left {
            Some(left) => format!("Next episode in {:.0} s", left.max(0.0).ceil()),
            None => "Next episode".to_owned(),
        };
        let above = layout(ui, &above, Weight::Regular, 14.0 * k, DIM, 200.0 * k, 1);
        ui.painter().galley(pos2(x + 14.0 * k, rect.top() + 5.0 * k), above, DIM);
        let name = layout(ui, &spaced(&next.subtitle()), Weight::Semibold, 18.0 * k, TEXT, rect.right() - x - 26.0 * k, 1);
        ui.painter().galley(pos2(x + 14.0 * k, rect.top() + 21.0 * k), name, TEXT);
        let buttons = Rect::from_min_max(pos2(x, rect.bottom() - 52.0 * k), rect.max);
        let (now, later) = buttons.split_left_right_at_fraction(0.5);
        let mut exit = None;
        let response = press(ui, now, "Play now");
        ui.painter().rect_filled(now, 0.0, if response.hovered() { Color32::WHITE } else { TEXT });
        paint_two(ui, now, "Enter", "", "Play now", (INK, INK_DIM), k);
        if response.clicked() {
            exit = Some(Exit::Play(next.clone()));
        }
        let response = press(ui, later, "Keep watching");
        paint_cell(ui, later, "Esc", "", "Keep watching", response.hovered(), false, k);
        if response.clicked() {
            self.stay = true;
        }
        if let Some(left) = left {
            let line = Rect::from_min_size(rect.min, vec2(rect.width() * (left / COUNTDOWN).clamp(0.0, 1.0), 3.0 * k));
            ui.painter().rect_filled(line, 0.0, TEXT);
            soon(ui, 30);
        }
        exit
    }

    /// Nothing worked: say what is wrong, then what to do, then what was tried.
    fn failure(&mut self, ui: &mut Ui, failure: &Failure) -> Option<Exit> {
        self.awake = None;
        let k = self.k;
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, BACKGROUND);
        window_drag(ui, Rect::from_min_size(area.min, vec2(area.width(), 60.0)));
        let trying = self.session.failure().is_none();
        // Coming back to the window after installing something is reason enough to look again.
        let back_again = !failure.engines.is_empty() && ui.input(|i| i.events.iter().any(|e| matches!(e, Event::WindowFocused(true))));
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape) || i.key_pressed(Key::Backspace)));
        let mut again = back_again || enter;
        let mut close = escape;

        let side = margin(area.width());
        let page = area.shrink2(vec2(side, 0.0));
        let buttons = |ui: &mut Ui, again: &mut bool, close: &mut bool| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                *again |= primary_button(ui, "", if trying { "Trying again…" } else { "Try again" }).clicked();
                *close |= quiet_button(ui, "", "Back").clicked();
            });
        };
        // When the page is longer than the window, the way out stays in sight below it.
        let id = ui.scope_id().with("height");
        let pinned = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0) > area.height();
        let (body, foot) = page.split_top_bottom_at_y(page.bottom() - if pinned { BUTTON_HEIGHT + 32.0 } else { 0.0 });
        let used = at(ui, body, |ui| {
            let list = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let reading = ui.available_width().min(620.0 * k);
                let read = |ui: &mut Ui, text: &str, weight: Weight, size: f32, color: Color32| {
                    ui.scope(|ui| {
                        ui.set_max_width(reading);
                        label(ui, text, weight, size * k, color, 30);
                    });
                };
                ui.add_space((area.height() * 0.09).clamp(28.0, 90.0));
                let title = headline(ui, &failure.title, TEXT, ui.available_width(), (area.height() * 0.2).max(80.0));
                let (place, response) = ui.allocate_exact_size(title.size(), Sense::hover());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &failure.title));
                ui.painter().galley(place.min, title, TEXT);
                ui.add_space(14.0 * k);
                read(ui, &failure.message, Weight::Regular, 17.0, TEXT);
                ui.add_space(28.0 * k);
                let gap = 44.0 * k;
                let beside = failure.engines.len() == 2 && ui.available_width() > 1000.0 * k;
                if beside {
                    let width = ((ui.available_width() - gap) / 2.0).min(520.0 * k);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for advice in &failure.engines {
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                advise(ui, advice, k);
                            });
                        }
                    });
                } else {
                    for advice in &failure.engines {
                        ui.scope(|ui| {
                            ui.set_max_width(reading);
                            advise(ui, advice, k);
                        });
                        ui.add_space(22.0 * k);
                    }
                }
                ui.add_space(if beside { 34.0 } else { 6.0 } * k);
                if !pinned {
                    buttons(ui, &mut again, &mut close);
                    ui.add_space(36.0 * k);
                }
                read(ui, "What Lumen tried", Weight::Semibold, 19.0, TEXT);
                ui.add_space(4.0 * k);
                read(ui, &failure.details, Weight::Regular, 14.5, DIM);
                ui.add_space(8.0 * k);
                if link(ui, "Copy this for a bug report", 15.0 * k, TEXT).clicked() {
                    ui.ctx().copy_text(format!("Lumen {} on {}\n{}\n{}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, failure.title, failure.details));
                }
                ui.add_space(28.0);
            });
            list.content_size.y
        });
        ui.data_mut(|d| d.insert_temp(id, used + if pinned { BUTTON_HEIGHT + 36.0 * k } else { 0.0 }));
        if pinned {
            at(ui, foot.translate(vec2(0.0, 16.0)), |ui| buttons(ui, &mut again, &mut close));
        }
        if again && !trying {
            self.session.start_over();
        }
        if trying {
            soon(ui, 200);
        }
        if close { self.close(ui) } else { None }
    }
}

impl Menu {
    fn begin(&mut self) {
        self.at = 0;
    }

    fn go(&mut self, by: i32) {
        let last = self.count.saturating_sub(1) as i32;
        let from = self.cursor.map_or(if by > 0 { -1 } else { last + 1 }, |c| c as i32);
        self.cursor = Some((from + by).clamp(0, last) as usize);
        self.keyed = true;
        self.reveal = true;
    }
}

const SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

fn speed(rate: f32) -> String {
    if rate == 1.0 { "Normal".into() } else { format!("{rate}×") }
}

/// "0.3 s later"
fn delay_text(ms: i64) -> String {
    match ms {
        0 => "on time".into(),
        _ => format!("{:.1} s {}", ms.abs() as f32 / 1000.0, if ms < 0 { "earlier" } else { "later" }),
    }
}

/// Facts are set apart by space alone.
fn spaced(text: &str) -> String {
    text.replace("  ·  ", " · ").replace(" · ", "   ")
}

fn segment_name(kind: &str) -> &'static str {
    match kind {
        "Intro" => "Intro",
        "Recap" => "Recap",
        "Preview" => "Preview",
        "Commercial" => "Ad",
        "Outro" => "Credits",
        _ => "",
    }
}

/// Where the second line of a control begins.
const VALUE: f32 = 26.0;

/// What words stand on over a video. The same everywhere, so the picture beside it stays as it is.
fn band() -> Color32 {
    black(0.8)
}

/// A place to click, before anything is painted on it.
fn press(ui: &mut Ui, rect: Rect, name: &str) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("cell", name)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    // Keys belong to the video here, so no control keeps the focus.
    if response.has_focus() {
        response.surrender_focus();
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A name with its key above, what it is set to below.
#[allow(clippy::too_many_arguments)]
fn paint_cell(ui: &Ui, rect: Rect, name: &str, key: &str, value: &str, hovered: bool, open: bool, k: f32) {
    if open || hovered {
        ui.painter().rect_filled(rect, 0.0, if open { TEXT } else { white(0.2) });
    }
    paint_two(ui, rect, name, key, value, if open { (INK, INK_DIM) } else { (TEXT, DIM) }, k);
}

fn paint_two(ui: &Ui, rect: Rect, name: &str, key: &str, value: &str, (ink, soft): (Color32, Color32), k: f32) {
    let x = rect.left() + 12.0 * k;
    let room = rect.width() - 20.0 * k;
    let above = layout(ui, name, Weight::Regular, 13.5 * k, soft, room, 1);
    let after = x + above.size().x + 7.0 * k;
    ui.painter().galley(pos2(x, rect.top() + 7.0 * k), above, soft);
    if !key.is_empty() {
        let key = layout(ui, key, Weight::Medium, 13.5 * k, ink, 60.0 * k, 1);
        ui.painter().galley(pos2(after, rect.top() + 7.0 * k), key, ink);
    }
    let value = layout(ui, value, Weight::Semibold, 18.0 * k, ink, room, 1);
    ui.painter().galley(pos2(x, rect.top() + VALUE * k), value, ink);
}

fn cell_width(ui: &Ui, name: &str, key: &str, value: &str, k: f32) -> f32 {
    let head = layout(ui, name, Weight::Regular, 13.5 * k, DIM, 200.0 * k, 1).size().x + 7.0 * k + layout(ui, key, Weight::Medium, 13.5 * k, DIM, 60.0 * k, 1).size().x;
    let value = layout(ui, value, Weight::Semibold, 18.0 * k, TEXT, 130.0 * k, 1).size().x;
    // In steps, so that the row does not shuffle with every other name.
    ((head.max(value) + 24.0 * k) / (12.0 * k)).ceil() * 12.0 * k
}

/// The few things everybody knows by their sign.
fn glyph_cell(ui: &mut Ui, rect: Rect, glyph: &str, size: f32, name: &str) -> Response {
    let response = press(ui, rect, name);
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, white(0.2));
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, Weight::Icon.font(size), TEXT);
    response.on_hover_text(name)
}

/// A white block in the corner. Returns whether it was taken.
fn offer(ui: &mut Ui, corner: Pos2, above: &str, text: &str, k: f32) -> bool {
    let width = cell_width(ui, above, "", text, k) + 24.0 * k;
    let rect = Rect::from_min_max(corner - vec2(width, ROW * k), corner);
    let response = press(ui, rect, text);
    ui.painter().rect_filled(rect, 0.0, if response.hovered() { Color32::WHITE } else { TEXT });
    paint_two(ui, rect, above, "", text, (INK, INK_DIM), k);
    response.clicked()
}

/// Small print at the foot of a menu.
fn note(ui: &Ui, rect: Rect, lines: &[&str], k: f32) {
    let mut y = rect.top() + 10.0 * k;
    for text in lines.iter().filter(|t| !t.is_empty()) {
        let galley = layout(ui, &spaced(text), Weight::Regular, 14.0 * k, DIM, rect.width() - 30.0 * k, 1);
        let height = galley.size().y;
        ui.painter().galley(pos2(rect.left() + 16.0 * k, y), galley, DIM);
        y += height + 1.0 * k;
    }
}

/// Shift sound or subtitles a little. Returns by how much.
fn delay_line(ui: &mut Ui, rect: Rect, keys: &str, delay: i64, k: f32) -> Option<i64> {
    let mut by = None;
    let row = Rect::from_min_max(pos2(rect.left(), rect.top() + 8.0 * k), rect.max);
    let text = if delay == 0 { "On time".to_owned() } else { delay_text(delay) };
    let button = |right: f32, width: f32| Rect::from_min_max(pos2(right - width * k, row.top()), pos2(right, row.bottom()));
    let later = button(row.right(), 64.0);
    let earlier = button(later.left(), 72.0);
    for (rect, name, step) in [(earlier, "Earlier", -100), (later, "Later", 100)] {
        let response = press(ui, rect, name);
        if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, SURFACE_HIGH);
        }
        let galley = layout(ui, name, Weight::Semibold, 17.0 * k, TEXT, rect.width(), 1);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, TEXT);
        if response.clicked() {
            by = Some(step);
        }
    }
    let text = layout(ui, &text, Weight::Medium, 15.5 * k, TEXT, 130.0 * k, 1);
    let x = rect.left() + 16.0 * k + text.size().x + 12.0 * k;
    ui.painter().galley(pos2(rect.left() + 16.0 * k, row.center().y - text.size().y / 2.0), text, TEXT);
    let keys = layout(ui, keys, Weight::Regular, 13.5 * k, DIM, 90.0 * k, 1);
    ui.painter().galley(pos2(x, row.center().y - keys.size().y / 2.0), keys, DIM);
    by
}

/// What is wrong with a player, and what to do about it.
fn advise(ui: &mut Ui, advice: &EngineAdvice, k: f32) {
    ui.spacing_mut().item_spacing.y = 0.0;
    label(ui, &advice.problem, Weight::Semibold, 24.0 * k, TEXT, 3);
    ui.add_space(4.0 * k);
    match advice.advice.split_once("run: ") {
        Some((before, command)) => {
            // "In a terminal, run:" says little to somebody who has never done it.
            let known = before.trim_end().trim_end_matches("In a terminal,").trim();
            label(ui, format!("{known} Open a terminal, paste this and press Enter:").trim(), Weight::Regular, 16.0 * k, DIM, 3);
            ui.add_space(8.0 * k);
            command_line(ui, command, k);
        }
        None => {
            label(ui, &advice.advice, Weight::Regular, 16.0 * k, DIM, 6);
        }
    }
    ui.add_space(10.0 * k);
    let site = advice.engine.website();
    if link(ui, &format!("Or go to the {} website", advice.engine.name()), 15.0 * k, TEXT).on_hover_text(site).clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(site));
    }
}

/// Something to type into a terminal, with a way to copy it.
fn command_line(ui: &mut Ui, command: &str, k: f32) {
    let width = ui.available_width();
    let text = layout(ui, command, Weight::Medium, 15.0 * k, TEXT, width - 110.0 * k, 3);
    let (rect, _) = ui.allocate_exact_size(vec2(width, text.size().y + 20.0 * k), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, SURFACE);
    ui.painter().galley(pos2(rect.left() + 14.0 * k, rect.center().y - text.size().y / 2.0), text, TEXT);
    let button = Rect::from_min_max(pos2(rect.right() - 82.0 * k, rect.top()), rect.max);
    let response = ui.interact(button, ui.scope_id().with(command), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Copy {command}")));
    let copied = response.id.with("copied");
    if response.clicked() {
        ui.ctx().copy_text(command.to_owned());
        ui.data_mut(|d| d.insert_temp(copied, true));
    }
    let done = ui.data(|d| d.get_temp::<bool>(copied)).unwrap_or(false);
    ui.painter().rect_filled(button, 0.0, if response.hovered() || response.has_focus() { BACKGROUND } else { SURFACE_HIGH });
    let word = layout(ui, if done { "Copied" } else { "Copy" }, Weight::Semibold, 17.0 * k, TEXT, 80.0 * k, 1);
    ui.painter().galley(button.center() - word.size() / 2.0, word, TEXT);
}

/// All keys, in columns.
pub fn key_table(ui: &mut Ui, columns: usize, k: f32) {
    let rows = KEYS.len().div_ceil(columns);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * 28.0 * k), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, KEYS.iter().map(|(key, does)| format!("{key}: {does}")).collect::<Vec<_>>().join(". ")));
    let width = rect.width() / columns as f32;
    for (i, (key, does)) in KEYS.iter().enumerate() {
        let corner = rect.min + vec2((i / rows) as f32 * width + 16.0 * k, (i % rows) as f32 * 28.0 * k + 3.0 * k);
        let key = layout(ui, key, Weight::Medium, 15.0 * k, TEXT, 116.0 * k, 1);
        ui.painter().galley(corner, key, TEXT);
        let does = layout(ui, does, Weight::Regular, 15.0 * k, DIM, width - 146.0 * k, 1);
        ui.painter().galley(corner + vec2(120.0 * k, 0.0), does, DIM);
    }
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

    #[test]
    fn says_delays_in_words() {
        assert_eq!(delay_text(0), "on time");
        assert_eq!(delay_text(-300), "0.3 s earlier");
        assert_eq!(delay_text(1200), "1.2 s later");
    }

    #[test]
    fn menus_move_with_the_keyboard() {
        let mut menu = Menu { count: 3, ..Default::default() };
        menu.go(1);
        assert_eq!(menu.cursor, Some(0));
        menu.go(8);
        assert_eq!(menu.cursor, Some(2));
        menu.go(-1);
        assert_eq!(menu.cursor, Some(1));
    }
}
