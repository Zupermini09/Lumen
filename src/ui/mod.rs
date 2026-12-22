//! The user interface.

mod details;
mod home;
mod images;
mod library;
mod loader;
mod player;
mod search;
mod settings;
mod signin;
mod theme;
mod widgets;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CursorIcon, Key, Rect, Sense, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2};
use egui_phosphor::regular as icon;

use crate::config::{self, Server, Settings};
use crate::jellyfin::playback::Reporter;
use crate::jellyfin::{ApiError, AuthResult, Client, Item, User};
use crate::player::Engines;
use crate::player::render::VideoRenderer;
use crate::probe::Screenshot;
use crate::session::Picks;
use images::Images;
use loader::Loader;
use player::{Exit, PlayerPage};
use signin::SignIn;
use theme::*;
use widgets::*;

/// What pages ask the app to do.
pub enum Action {
    Open(Item),
    Person { id: String, name: String },
    /// Where to start; None continues where it was left.
    Play(Item, Option<i64>),
    Back,
    SignOut,
    /// The server no longer accepts our session.
    SignedOut,
}

/// What every page can use.
pub struct Cx {
    pub ctx: egui::Context,
    pub client: Client,
    pub images: Images,
    pub settings: Settings,
    pub engines: Arc<Engines>,
    pub actions: Vec<Action>,
    /// Goes up whenever something was watched, rated or listed, so that pages know they are out of date.
    pub changes: Arc<AtomicU64>,
    pub libraries: Vec<Item>,
    /// Version, sound and subtitles chosen before pressing Play, by item.
    pub picks: HashMap<String, Picks>,
}

impl Cx {
    pub fn picks_for(&self, item: &Item) -> Picks {
        self.picks.get(&item.id).cloned().unwrap_or_default()
    }

    pub fn load<T: Send + 'static>(&self, fetch: impl FnOnce(&Client) -> Result<T, ApiError> + Send + 'static) -> Loader<T> {
        let client = self.client.clone();
        Loader::start(&self.ctx, move || fetch(&client))
    }

    pub fn reload<T: Send + 'static>(&self, loader: &mut Loader<T>, fetch: impl FnOnce(&Client) -> Result<T, ApiError> + Send + 'static) {
        let client = self.client.clone();
        loader.reload(&self.ctx, move || fetch(&client));
    }

    fn change(&self, change: impl FnOnce(&Client) -> Result<(), ApiError> + Send + 'static) {
        let (client, changes, ctx) = (self.client.clone(), self.changes.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            if let Err(e) = change(&client) {
                log::warn!("change not saved: {e:?}");
            }
            changes.fetch_add(1, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    pub fn set_played(&self, id: &str, played: bool) {
        let id = id.to_owned();
        self.change(move |c| c.set_played(&id, played));
    }

    pub fn set_favorite(&self, id: &str, favorite: bool) {
        let id = id.to_owned();
        self.change(move |c| c.set_favorite(&id, favorite));
    }

    pub fn version(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }
}

pub trait Page {
    /// Draws the page and returns how far it is scrolled.
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32;
    /// Fetch again; something changed.
    fn refresh(&mut self, cx: &mut Cx);
}

struct Open {
    page: Box<dyn Page>,
    version: u64,
    scroll: f32,
}

#[derive(Clone, PartialEq, Eq)]
enum Tab {
    Home,
    Library(String),
    MyList,
    Search,
    Settings,
}

struct Main {
    cx: Cx,
    tab: Tab,
    stack: Vec<Open>,
    libraries: Loader<Vec<Item>>,
    me: Loader<User>,
    player: Option<PlayerPage>,
    /// Which episode to start for "Play" on a show.
    starting: Option<Loader<Option<Item>>>,
    reporter: Arc<Reporter>,
}

enum Screen {
    SignIn(Box<SignIn>),
    Main(Box<Main>),
}

pub struct App {
    screen: Screen,
    title: String,
    screenshot: Option<Screenshot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        if let Some(state) = &cc.wgpu_render_state {
            log::info!("graphics: {} ({:?})", state.adapter.get_info().name, state.adapter.get_info().backend);
            let mut renderer = state.renderer.write();
            renderer.callback_resources.insert(VideoRenderer::new(&state.device, state.target_format));
        }
        let settings = Settings::load();
        let ctx = &cc.egui_ctx;
        let session = settings.server.clone().and_then(|s| config::token::load(&s.user_id).map(|t| (s, t)));
        let screen = match session {
            Some((server, token)) => {
                let client = Client::new(&server.address, &settings.device_id).signed_in(&server.user_id, &token);
                Screen::Main(Box::new(Main::new(ctx, client, settings)))
            }
            None => Screen::SignIn(Box::new(SignIn::new(settings, None))),
        };
        Self { screen, title: String::new(), screenshot: Screenshot::wanted() }
    }
}

/// Notes when something held up the interface; nothing is allowed to.
struct SlowFrame(Instant);

impl Drop for SlowFrame {
    fn drop(&mut self) {
        let took = self.0.elapsed();
        if took > Duration::from_millis(50) {
            log::debug!("slow interface: {} ms", took.as_millis());
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let _watch = SlowFrame(Instant::now());
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, BACKGROUND);
        if let Some(screenshot) = &mut self.screenshot {
            screenshot.update(ui.ctx());
        }
        let mut next = None;
        let mut title = "Lumen".to_owned();
        match &mut self.screen {
            Screen::SignIn(page) => {
                if let Some((client, auth, server)) = page.show(ui) {
                    next = Some(Self::signed_in(ui.ctx(), page.settings.clone(), client, auth, server));
                }
            }
            Screen::Main(main) => {
                if let Some(player) = &main.player {
                    title = player.title();
                }
                if let Some(reason) = main.show(ui) {
                    let mut settings = main.cx.settings.clone();
                    if let Some(server) = &settings.server {
                        config::token::forget(&server.user_id);
                    }
                    if reason.is_none() {
                        let client = main.cx.client.clone();
                        std::thread::spawn(move || client.sign_out());
                    }
                    if let Some(server) = &mut settings.server {
                        server.user_id.clear();
                    }
                    settings.save();
                    next = Some(Screen::SignIn(Box::new(SignIn::new(settings, reason))));
                }
            }
        }
        if let Some(screen) = next {
            self.screen = screen;
            ui.ctx().request_repaint();
        }
        if self.title != title {
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn on_exit(&mut self) {
        if let Screen::Main(main) = &mut self.screen {
            main.player = None;
            main.cx.settings.save();
            main.reporter.finish();
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

impl App {
    fn signed_in(ctx: &egui::Context, mut settings: Settings, client: Client, auth: AuthResult, server_name: String) -> Screen {
        config::token::save(&auth.user.id, &auth.access_token);
        let client = client.signed_in(&auth.user.id, &auth.access_token);
        settings.server = Some(Server {
            address: client.address.clone(),
            name: server_name,
            user_id: auth.user.id,
            user_name: auth.user.name,
            avatar_tag: auth.user.primary_image_tag,
        });
        settings.save();
        Screen::Main(Box::new(Main::new(ctx, client, settings)))
    }
}

impl Main {
    fn new(ctx: &egui::Context, client: Client, settings: Settings) -> Self {
        let changes = Arc::new(AtomicU64::new(0));
        let reporter = {
            let (changes, ctx) = (changes.clone(), ctx.clone());
            Arc::new(Reporter::new(client.clone(), move || {
                changes.fetch_add(1, Ordering::Relaxed);
                ctx.request_repaint();
            }))
        };
        let mut cx = Cx {
            ctx: ctx.clone(),
            images: Images::new(ctx, config::cache_dir()),
            engines: Arc::new(Engines::default()),
            actions: Vec::new(),
            libraries: Vec::new(),
            picks: HashMap::new(),
            client,
            settings,
            changes,
        };
        // Loading a player takes a moment the first time; do it while the user is still choosing.
        let (engines, order, scale) = (cx.engines.clone(), cx.settings.engine.order(), cx.settings.subtitle_scale);
        std::thread::spawn(move || order.iter().find(|kind| engines.get(**kind, scale).is_ok()));
        let home = Open { page: Box::new(home::Home::new(&mut cx)), version: 0, scroll: 0.0 };
        Self {
            libraries: cx.load(|c| c.libraries()),
            me: cx.load(|c| c.me()),
            tab: Tab::Home,
            stack: vec![home],
            player: None,
            starting: None,
            reporter,
            cx,
        }
    }

    /// Some(reason) means: go to the sign-in page. The reason is None when the user chose to.
    fn show(&mut self, ui: &mut Ui) -> Option<Option<String>> {
        self.cx.images.sweep();
        if let Some(libraries) = self.libraries.get()
            && self.cx.libraries.len() != libraries.len()
        {
            self.cx.libraries = libraries.clone();
        }
        if self.libraries.error() == Some(&ApiError::SignedOut) {
            return Some(Some(ApiError::SignedOut.to_string()));
        }
        if let Some(user) = self.me.get()
            && let Some(server) = &mut self.cx.settings.server
        {
            server.avatar_tag = user.primary_image_tag.clone();
        }

        if let Some(player) = &mut self.player {
            match player.show(ui, &mut self.cx) {
                Some(Exit::Close) => {
                    self.cx.settings.volume = player.volume();
                    self.cx.settings.save();
                    self.player = None;
                }
                Some(Exit::Play(item)) => {
                    self.cx.settings.volume = player.volume();
                    let full = player.leave_fullscreen_to_next();
                    self.player = None;
                    let mut next = PlayerPage::new(&mut self.cx, self.reporter.clone(), item, 0);
                    next.keep_fullscreen(full);
                    self.player = Some(next);
                }
                None => {}
            }
            return None;
        }

        self.pages(ui);
        self.bar(ui);
        if self.starting.is_some() {
            self.start_show(ui);
        }
        self.keys(ui);

        for action in std::mem::take(&mut self.cx.actions) {
            match action {
                Action::SignOut => return Some(None),
                Action::SignedOut => return Some(Some(ApiError::SignedOut.to_string())),
                Action::Back => self.back(),
                Action::Open(item) => self.open(item),
                Action::Person { id, name } => {
                    let page = library::People::new(&mut self.cx, id, name);
                    self.push(Box::new(page));
                }
                Action::Play(item, start) => self.play(item, start),
            }
            ui.ctx().request_repaint();
        }
        None
    }

    fn pages(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let depth = self.stack.len();
        let Some(open) = self.stack.last_mut() else { return };
        let version = self.cx.version();
        if open.version != version {
            open.version = version;
            open.page.refresh(&mut self.cx);
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt(("page", depth, self.tab.name())));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        open.scroll = open.page.show(&mut child, &mut self.cx);
    }

    fn push(&mut self, page: Box<dyn Page>) {
        let version = self.cx.version();
        self.stack.push(Open { page, version, scroll: 0.0 });
    }

    fn back(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    fn open(&mut self, item: Item) {
        let page: Box<dyn Page> = match item.kind.as_str() {
            "CollectionFolder" | "UserView" | "Genre" | "Folder" | "BoxSet" | "MusicAlbum" | "Playlist" | "MusicArtist" | "PlaylistsFolder" => {
                Box::new(library::Library::new(&mut self.cx, item))
            }
            "Audio" => return self.play(item, None),
            _ => Box::new(details::Details::new(&mut self.cx, item)),
        };
        self.push(page);
    }

    fn select(&mut self, tab: Tab) {
        let page: Box<dyn Page> = match &tab {
            Tab::Home => Box::new(home::Home::new(&mut self.cx)),
            Tab::MyList => Box::new(library::MyList::new(&mut self.cx)),
            Tab::Search => Box::new(search::Search::new(&mut self.cx)),
            Tab::Settings => Box::new(settings::SettingsPage::new(&mut self.cx)),
            Tab::Library(id) => match self.cx.libraries.iter().find(|l| l.id == *id).cloned() {
                Some(library) => Box::new(library::Library::new(&mut self.cx, library)),
                None => return,
            },
        };
        self.stack.clear();
        self.push(page);
        self.tab = tab;
    }

    fn play(&mut self, item: Item, start: Option<i64>) {
        if item.is("Series") {
            self.starting = Some(self.cx.load(move |c| {
                if let Some(next) = c.series_next(&item.id)? {
                    return Ok(Some(next));
                }
                c.first_episode(&item.id, None)
            }));
        } else if item.is("Season") {
            self.starting = Some(self.cx.load(move |c| c.first_episode(item.series_id.as_deref().unwrap_or(&item.id), Some(&item.id))));
        } else if item.playable() {
            let start = start.unwrap_or_else(|| item.resume_ms());
            self.player = Some(PlayerPage::new(&mut self.cx, self.reporter.clone(), item, start));
        } else {
            self.open(item);
        }
    }

    /// "Play" on a show: wait for the server to say which episode.
    fn start_show(&mut self, ui: &mut Ui) {
        let Some(loader) = &mut self.starting else { return };
        match loader.take() {
            Some(Ok(Some(episode))) => {
                self.starting = None;
                self.play(episode, None);
            }
            Some(_) => self.starting = None,
            None => spinner(ui, ui.max_rect().center(), 22.0),
        }
    }

    fn keys(&mut self, ui: &mut Ui) {
        let typing = ui.ctx().text_edit_focused();
        let (back, search) = ui.input_mut(|i| {
            let back = i.pointer.button_clicked(egui::PointerButton::Extra1)
                || (!typing && (i.key_pressed(Key::Backspace) || i.key_pressed(Key::Escape)))
                || i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::ALT, Key::ArrowLeft))
                || i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::OpenBracket));
            let search = i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::F))
                || i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::K));
            (back, search)
        });
        if back && !egui::Popup::is_any_open(ui.ctx()) {
            self.back();
        }
        if search && self.tab != Tab::Search {
            self.select(Tab::Search);
        }
        if ui.input(|i| i.key_pressed(Key::F11)) {
            let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
    }

    /// The bar at the top: over the picture while a page is at its start, solid once it scrolls.
    fn bar(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let bar = Rect::from_min_size(area.min, vec2(area.width(), NAV_HEIGHT));
        let scroll = self.stack.last().map_or(0.0, |o| o.scroll);
        let solid = (scroll / 90.0).clamp(0.0, 1.0);
        ui.painter().rect_filled(bar, 0.0, BACKGROUND.gamma_multiply(solid));
        let below = Rect::from_min_size(bar.left_bottom(), vec2(bar.width(), 20.0));
        gradient(ui.painter(), below, BACKGROUND.gamma_multiply(solid), BACKGROUND.gamma_multiply(0.0), false);
        window_drag(ui, bar);

        let mut select = None;
        let side = margin(area.width());
        let left = if cfg!(target_os = "macos") && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) { side.max(88.0) } else { side };
        at(ui, Rect::from_min_max(pos2(bar.left() + left, bar.top()), pos2(bar.right() - side, bar.bottom())), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (rect, response) = ui.allocate_exact_size(vec2(wordmark_width(), 36.0), Sense::click());
                wordmark(ui, rect.left_center());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, "Lumen"));
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    select = Some(Tab::Home);
                }
                ui.add_space(24.0);

                let mut tabs = vec![(Tab::Home, "Home".to_owned())];
                tabs.extend(self.cx.libraries.iter().filter(|l| l.collection_type.as_deref() != Some("livetv")).map(|l| (Tab::Library(l.id.clone()), l.name.clone())));
                tabs.push((Tab::MyList, "My List".into()));
                let room = ui.available_width() - 110.0;
                let mut used = 0.0;
                let mut rest = Vec::new();
                for (tab, name) in tabs {
                    let galley = layout(ui, &name, Weight::Medium, 14.5, TEXT, 200.0, 1);
                    let width = galley.size().x + 24.0;
                    if used + width > room - 50.0 || !rest.is_empty() {
                        rest.push((tab, name));
                        continue;
                    }
                    used += width + 4.0;
                    let current = self.tab == tab;
                    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, current, &name));
                    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
                    if current {
                        ui.painter().rect_filled(rect, 17.0, white(0.16));
                    }
                    let color = if current { TEXT } else { white(0.72 + 0.28 * hover) };
                    ui.painter().galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, color);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        select = Some(tab);
                    }
                }
                if !rest.is_empty() {
                    let more = icon_button(ui, icon::DOTS_THREE, 34.0, "More", false, false);
                    egui::Popup::menu(&more).show(|ui| {
                        ui.set_width(210.0);
                        for (tab, name) in rest {
                            if choice(ui, &name, self.tab == tab) {
                                select = Some(tab);
                            }
                        }
                    });
                }
            });
        });

        let right = Rect::from_min_max(pos2(bar.right() - side - 100.0, bar.top()), pos2(bar.right() - side, bar.bottom()));
        at(ui, right, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (rect, avatar) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                let server = self.cx.settings.server.clone().unwrap_or_default();
                avatar_circle(ui, Some(&self.cx.images), &self.cx.client, &server.user_id, &server.user_name, server.avatar_tag.as_deref(), rect);
                avatar.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Account"));
                let avatar = avatar.on_hover_cursor(CursorIcon::PointingHand);
                egui::Popup::menu(&avatar).align(egui::RectAlign::BOTTOM_END).gap(8.0).show(|ui| {
                    ui.set_width(240.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        label(ui, &server.user_name, Weight::Semibold, 15.0, TEXT, 1);
                        label(ui, &server.name, Weight::Regular, 13.0, DIM, 1);
                    });
                    if menu_line(ui, icon::GEAR_SIX, "Settings") {
                        select = Some(Tab::Settings);
                    }
                    if menu_line(ui, icon::SIGN_OUT, "Sign out") {
                        self.cx.actions.push(Action::SignOut);
                    }
                });
                if icon_button(ui, icon::MAGNIFYING_GLASS, 38.0, "Search", false, false).clicked() {
                    select = Some(Tab::Search);
                }
            });
        });
        // The way back, in the margin of the page, where nothing gets under it.
        if self.stack.len() > 1 {
            let place = Rect::from_min_size(pos2(bar.left() + side / 2.0 - 18.0, bar.bottom() + 8.0), Vec2::splat(36.0));
            if at(ui, place, back_button).clicked() {
                self.cx.actions.push(Action::Back);
            }
        }
        if let Some(tab) = select {
            self.select(tab);
        }
    }
}

impl Tab {
    fn name(&self) -> &str {
        match self {
            Tab::Home => "home",
            Tab::Library(id) => id,
            Tab::MyList => "my list",
            Tab::Search => "search",
            Tab::Settings => "settings",
        }
    }
}

/// On the Mac the page reaches up behind the window's buttons, so the bar has to move the window.
pub fn window_drag(ui: &mut Ui, bar: Rect) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let drag = ui.interact(bar, ui.scope_id().with("window"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

pub fn avatar_circle(ui: &Ui, images: Option<&Images>, client: &Client, user: &str, name: &str, tag: Option<&str>, rect: Rect) {
    let radius = rect.width() / 2.0;
    ui.painter().circle_filled(rect.center(), radius, SURFACE_HIGH);
    if let Some(tag) = tag
        && let Some((texture, _)) = images.and_then(|i| i.get(&client.avatar_url(user, tag)))
    {
        let uv = images::cover(texture.resolution_vec2(), rect.size(), 0.5);
        ui.painter().add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
        return;
    }
    let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, Weight::Semibold.font(radius * 0.95), TEXT);
}

pub fn run() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default().with_title("Lumen").with_app_id("lumen").with_inner_size([1320.0, 840.0]).with_min_inner_size([760.0, 520.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon/lumen-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    if cfg!(target_os = "macos") {
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    let options = eframe::NativeOptions { viewport, persist_window: true, ..Default::default() };
    eframe::run_native("lumen", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// Ask for another frame soon, for things that change with time.
pub fn soon(ui: &Ui, ms: u64) {
    ui.ctx().request_repaint_after(Duration::from_millis(ms));
}

/// A picture that is part of the app, scaled once to exactly the size it is shown at.
pub fn art(ui: &Ui, name: &'static str, bytes: &'static [u8], corner: egui::Pos2, size: Vec2) {
    let pixels = size * ui.ctx().pixels_per_point();
    let (w, h) = ((pixels.x.round() as u32).max(1), (pixels.y.round() as u32).max(1));
    let id = egui::Id::unique(("art", name, w));
    let known: Option<egui::TextureHandle> = ui.data(|d| d.get_temp(id));
    let texture = known.or_else(|| {
        let full = image::load_from_memory(bytes).ok()?.into_rgba8();
        let fitted = image::imageops::resize(&full, w, h, image::imageops::FilterType::Lanczos3);
        let picture = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &fitted);
        let texture = ui.ctx().load_texture(name, picture, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, texture.clone()));
        Some(texture)
    });
    if let Some(texture) = texture {
        ui.painter().image(texture.id(), Rect::from_min_size(corner, size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

const WORDMARK: Vec2 = vec2(66.0, 20.0);

pub fn wordmark_width() -> f32 {
    WORDMARK.x
}

/// The name of the app, drawn for it.
pub fn wordmark(ui: &Ui, left_center: egui::Pos2) {
    // The letters without ascender carry the line, so they sit in the middle and not the whole word.
    art(ui, "wordmark", include_bytes!("../../assets/icon/wordmark.png"), left_center - vec2(1.2, WORDMARK.y / 2.0 + 1.0), WORDMARK);
}
