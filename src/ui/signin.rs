//! Finding the server and signing in: a dark screen in a darker hall, the same picture as the icon.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Key, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{NAV_HEIGHT, images::Images, loader::Loader, portrait, soon, window_drag};
use crate::config::{self, Settings};
use crate::jellyfin::nearby::{Nearby, nearby};
use crate::jellyfin::{self, ApiError, AuthResult, Client, PublicInfo, QuickConnect, User};

/// Fields, buttons and messages are at most this wide together.
const COLUMN: f32 = 600.0;
const FIELD: f32 = 52.0;
/// The screen before the film starts: the red of the hall, a little nearer to the light.
const SCREEN: Color32 = Color32::from_rgb(46, 13, 17);

struct Found {
    client: Client,
    info: PublicInfo,
    users: Vec<User>,
    codes: bool,
}

impl Found {
    fn name(&self) -> &str {
        self.info.server_name.as_deref().filter(|n| !n.is_empty()).unwrap_or("Jellyfin")
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Server,
    Users,
    Password,
    Code,
}

pub struct SignIn {
    pub settings: Settings,
    step: Step,
    /// Whether this step has been on screen yet.
    drawn: bool,
    address: String,
    name: String,
    /// The person picked from the list. None when they type their name.
    user: Option<User>,
    password: String,
    reveal: bool,
    notice: Option<String>,
    started: bool,
    looked: bool,
    nearby: Loader<Vec<Nearby>>,
    finding: Loader<Found>,
    found: Option<Found>,
    signing: Loader<AuthResult>,
    quick: Loader<QuickConnect>,
    code: Option<QuickConnect>,
    approval: Loader<bool>,
    asked: Instant,
    images: Option<Images>,
    focus: bool,
}

impl SignIn {
    pub fn new(settings: Settings, notice: Option<String>) -> Self {
        let address = settings.server.as_ref().map(|s| s.address.clone()).unwrap_or_default();
        Self {
            settings,
            step: Step::Server,
            drawn: false,
            address,
            name: String::new(),
            user: None,
            password: String::new(),
            reveal: false,
            notice,
            started: false,
            looked: false,
            nearby: Loader::default(),
            finding: Loader::default(),
            found: None,
            signing: Loader::default(),
            quick: Loader::default(),
            code: None,
            approval: Loader::default(),
            asked: Instant::now(),
            images: None,
            focus: true,
        }
    }

    fn find(&mut self, ui: &Ui) {
        let (address, device) = (self.address.clone(), self.settings.device_id.clone());
        self.finding = Loader::start(ui.ctx(), move || {
            let (client, info) = jellyfin::find_server(&address, &device)?;
            let (users, codes) = std::thread::scope(|s| {
                let users = s.spawn(|| client.public_users().unwrap_or_default());
                let codes = client.quick_connect_enabled();
                (users.join().unwrap_or_default(), codes)
            });
            Ok(Found { client, info, users, codes })
        });
    }

    fn sign_in(&mut self, ui: &Ui) {
        let Some(found) = &self.found else { return };
        self.notice = None;
        let (client, name, password) = (found.client.clone(), self.name.trim().to_owned(), self.password.clone());
        self.signing = Loader::start(ui.ctx(), move || client.sign_in(&name, &password));
    }

    /// Whether to put the cursor in the first field. Not in the frame of the click or key that led here, which would take it away again.
    fn take_focus(&mut self) -> bool {
        self.drawn && std::mem::take(&mut self.focus)
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.drawn = false;
        self.focus = true;
        self.notice = None;
    }

    fn back(&mut self) {
        // Whatever is still on its way belongs to the step being left.
        self.signing = Loader::default();
        self.quick = Loader::default();
        self.approval = Loader::default();
        self.code = None;
        match self.step {
            Step::Server => {}
            Step::Code => self.go(Step::Password),
            Step::Password if self.found.as_ref().is_some_and(|f| !f.users.is_empty()) => self.go(Step::Users),
            Step::Password | Step::Users => {
                self.found = None;
                self.looked = false;
                self.go(Step::Server);
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<(Client, AuthResult, String)> {
        self.images.get_or_insert_with(|| Images::new(ui.ctx(), config::cache_dir())).sweep();
        if !std::mem::replace(&mut self.started, true) && !self.address.is_empty() {
            // The server is known; no need to ask for it again.
            self.find(ui);
        }
        if self.step == Step::Server && !self.finding.loading() && !self.looked {
            self.looked = true;
            self.nearby.reload(ui.ctx(), || Ok(nearby()));
        }
        match self.finding.take() {
            Some(Ok(found)) => {
                self.address = found.client.address.clone();
                let users = !found.users.is_empty();
                self.found = Some(found);
                let notice = self.notice.take();
                self.pick(None);
                self.go(if users { Step::Users } else { Step::Password });
                self.notice = notice;
            }
            Some(Err(error)) => {
                self.notice = Some(error.to_string());
                self.focus = true;
            }
            None => {}
        }
        match self.signing.take() {
            Some(Ok(auth)) => {
                let found = self.found.take()?;
                let name = found.name().to_owned();
                return Some((found.client, auth, name));
            }
            Some(Err(error)) => {
                if self.step == Step::Code || (self.step == Step::Users && error == ApiError::WrongPassword) {
                    self.go(Step::Password);
                }
                self.notice = Some(error.to_string());
                self.focus = true;
            }
            None => {}
        }
        self.quick_connect(ui);

        let area = ui.max_rect();
        window_drag(ui, Rect::from_min_size(area.min, vec2(area.width(), NAV_HEIGHT)));
        // The dark that is left around the screen is an L.
        let stem = if area.width() < 560.0 { 48.0 } else { (area.width() * 0.22).clamp(96.0, 360.0) };
        // A low window has room for the question only.
        let foot = if area.height() < 440.0 { 0.0 } else { (area.height() * 0.23).clamp(104.0, 240.0) };
        let screen = Rect::from_min_max(pos2(area.left() + stem, area.top()), pos2(area.right(), area.bottom() - foot));
        ui.painter().rect_filled(screen, 0.0, SCREEN);
        let edge = (screen.width() * 0.055).clamp(18.0, 72.0);
        if foot > 0.0 {
            let name = layout(ui, "Lumen", Weight::Bold, foot * 0.62, TEXT, screen.width(), 1);
            // Set by the feet of the letters, not by the box around them.
            let below = Rect::from_min_max(pos2(screen.left(), screen.bottom()), area.max);
            ui.painter().galley(pos2(below.left() - foot * 0.02, below.center().y - name.size().y * 0.5), name, TEXT);
        }
        if self.step != Step::Server {
            if let Some(found) = self.found.as_ref().filter(|_| foot > 0.0) {
                let server = layout(ui, found.name(), Weight::Semibold, 20.0, DIM, screen.width() * 0.4, 1);
                let corner = area.right_bottom() - vec2(edge, foot * 0.5) - vec2(server.size().x, server.size().y / 2.0);
                ui.painter().galley(corner, server, DIM);
            }
            // Below where the Mac has its buttons.
            let place = Rect::from_min_size(pos2(screen.left() - if stem < 60.0 { 42.0 } else { 52.0 }, area.top() + if foot > 0.0 { 36.0 } else { 14.0 }), Vec2::splat(36.0));
            if at(ui, place, back_button).clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.back();
            }
        }

        let mut child = ui.new_child(UiBuilder::new().max_rect(screen.shrink2(vec2(edge, edge * 0.8))));
        let ui = &mut child;
        ui.set_clip_rect(screen);
        ui.spacing_mut().item_spacing.y = 0.0;
        let step = self.step;
        let mut steps = |ui: &mut Ui| match step {
            Step::Server => self.server_step(ui),
            Step::Users => self.users_step(ui),
            Step::Password => self.password_step(ui),
            Step::Code => self.code_step(ui),
        };
        // Room for the longest step. In a narrow window the button has a line of its own.
        let needed = if ui.available_width() < 340.0 { 440.0 } else { 340.0 };
        egui::ScrollArea::vertical().id_salt(step as u8).auto_shrink(false).show(ui, |ui| {
            let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(needed)), Sense::hover());
            at(ui, whole, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                steps(ui);
            });
        });
        if self.step == step {
            if !self.drawn {
                ui.ctx().request_repaint();
            }
            self.drawn = true;
        }
        None
    }

    /// Something went wrong, right below where it did.
    fn notice(&self, ui: &mut Ui) {
        let shown = Id::unique("notice shown");
        let Some(notice) = &self.notice else {
            ui.data_mut(|d| d.remove::<bool>(shown));
            return;
        };
        ui.add_space(16.0);
        let words = layout(ui, notice, Weight::Medium, 16.0, TEXT, ui.available_width().min(COLUMN) - 32.0, 6);
        let (rect, response) = ui.allocate_exact_size(words.size() + vec2(32.0, 20.0), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, notice));
        // In a small window it can be below the edge.
        if !ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(shown), true)) {
            response.scroll_to_me(None);
        }
        ui.painter().rect_filled(rect, 0.0, BACKGROUND);
        ui.painter().galley(rect.min + vec2(16.0, 10.0), words, TEXT);
    }

    fn server_step(&mut self, ui: &mut Ui) {
        title(ui, "Jellyfin server", (ui.available_height() * 0.36).min(220.0));
        let busy = self.finding.loading();
        let ready = !self.address.trim().is_empty();
        let field = entry(ui, "Address", &mut self.address, "192.168.1.20 or jellyfin.example.com", None, Some(Go { name: "Connect", ready, busy }));
        if self.take_focus() {
            field.edit.request_focus();
        }
        let enter = field.edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (field.go || enter) && ready && !busy {
            self.notice = None;
            self.find(ui);
        }
        self.notice(ui);
        // Below the field, so that nothing moves when they answer while someone is typing.
        let mut picked = None;
        if let Some(servers) = self.nearby.get().filter(|s| !s.is_empty()) {
            ui.add_space(32.0);
            label(ui, "On your network", Weight::Medium, 15.0, DIM, 1);
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                for server in servers {
                    if server_line(ui, server) && !busy {
                        picked = Some(server.address.clone());
                    }
                }
            });
        } else if self.nearby.loading() {
            ui.add_space(32.0);
            label(ui, "Looking on your network", Weight::Medium, 15.0, DIM, 1);
            ui.add_space(8.0);
            wait_here(ui);
        }
        if let Some(address) = picked {
            self.address = address;
            self.notice = None;
            self.find(ui);
        }
    }

    fn users_step(&mut self, ui: &mut Ui) {
        const GAP: f32 = 20.0;
        const NAME: f32 = 44.0;
        const RING: f32 = 6.0;
        const BELOW: f32 = 70.0;
        let Some(found) = &self.found else { return };
        let (users, client) = (found.users.clone(), found.client.clone());
        title(ui, "Who is watching?", (ui.available_height() * 0.19).clamp(52.0, 120.0));
        self.notice(ui);
        if self.notice.is_some() {
            ui.add_space(20.0);
        }
        // As large as they can be and still all be seen.
        let room = ui.available_size() - vec2(0.0, BELOW);
        let largest = |columns: usize| {
            let lines = users.len().div_ceil(columns) as f32;
            ((room.x + GAP) / columns as f32 - GAP).min(room.y / lines - NAME).min(232.0)
        };
        // Whole lines look better than one person left over, even if a little smaller.
        let worth = |columns: usize| largest(columns) * (1.0 + 0.02 * columns as f32) * if users.len().is_multiple_of(columns) { 1.0 } else { 0.8 };
        let columns = (1..=users.len().clamp(1, 12)).max_by(|a, b| worth(*a).total_cmp(&worth(*b))).unwrap_or(1);
        // With very many people the list scrolls.
        let (columns, face) = match largest(columns) {
            face if face >= 72.0 => (columns, face.floor()),
            _ => (((room.x + GAP) / (96.0 + GAP)) as usize, 96.0),
        };
        let full = users.len().div_ceil(columns) as f32 * (face + NAME);
        let busy = self.signing.loading();
        let mut picked = None;
        // A little larger than the faces, or the line around them would be cut off.
        let place = Rect::from_min_size(ui.cursor().min - Vec2::splat(RING), vec2(room.x + RING * 2.0, full.min(room.y) + RING));
        at(ui, place, |ui| {
            egui::ScrollArea::vertical().max_height(place.height()).auto_shrink(false).show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(room.x, full + RING), Sense::hover());
                for (i, user) in users.iter().enumerate() {
                    let corner = all.min + Vec2::splat(RING) + vec2((i % columns) as f32 * (face + GAP), (i / columns) as f32 * (face + NAME));
                    let picture = Rect::from_min_size(corner, Vec2::splat(face));
                    let whole = Rect::from_min_size(corner, vec2(face, face + NAME - 8.0));
                    let response = ui.interact(whole, ui.scope_id().with(("face", i)), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &user.name));
                    if response.gained_focus() {
                        ui.scroll_to_rect(whole.expand(RING), None);
                    }
                    portrait(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), picture);
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_stroke(picture, 0.0, Stroke::new(5.0, TEXT), StrokeKind::Outside);
                    }
                    if busy && self.user.as_ref().is_some_and(|s| s.id == user.id) {
                        waiting(ui, Rect::from_min_size(picture.left_bottom() - vec2(0.0, 6.0), vec2(face, 6.0)), SURFACE_HIGH, TEXT);
                    }
                    let name = layout(ui, &user.name, Weight::Semibold, if face < 100.0 { 16.0 } else { 20.0 }, TEXT, face, 1);
                    ui.painter().galley(picture.left_bottom() + vec2(0.0, 9.0), name, TEXT);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !busy {
                        picked = Some(Some(user.clone()));
                    }
                }
            });
        });
        let other = Rect::from_min_size(pos2(ui.cursor().left(), place.bottom() + 14.0), vec2(room.x, FIELD));
        if at(ui, other, |ui| word_button(ui, "Someone else", false)).clicked() && !busy {
            picked = Some(None);
        }
        if let Some(user) = picked {
            let open = user.as_ref().is_some_and(|u| u.has_password == Some(false));
            self.pick(user);
            if open {
                self.sign_in(ui);
            } else {
                self.go(Step::Password);
            }
        }
    }

    fn pick(&mut self, user: Option<User>) {
        self.password.clear();
        self.reveal = false;
        self.name = user.as_ref().map(|u| u.name.clone()).unwrap_or_default();
        self.user = user;
    }

    fn password_step(&mut self, ui: &mut Ui) {
        let Some(found) = &self.found else { return };
        let (client, codes) = (found.client.clone(), found.codes);
        let mut form = ui.available_rect_before_wrap();
        if let Some(user) = self.user.as_ref().filter(|_| form.width() >= 420.0) {
            let side = (form.width() * 0.3).min(form.height()).clamp(110.0, 320.0);
            let face = Rect::from_min_size(form.min, Vec2::splat(side));
            portrait(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), face);
            form.min.x = face.right() + (form.width() * 0.045).max(24.0);
        }
        at(ui, form, |ui| {
            title(ui, self.user.as_ref().map_or("Sign in", |u| &u.name), if self.user.is_some() { (form.height() * 0.24).clamp(60.0, 130.0) } else { (form.height() * 0.2).clamp(52.0, 120.0) });
            let name = self.user.is_none().then(|| {
                let name = entry(ui, "User name", &mut self.name, "", None, None).edit;
                ui.add_space(16.0);
                name
            });
            let busy = self.signing.loading();
            // An account without a password is fine too.
            let ready = !self.name.trim().is_empty() && (self.user.is_none() || !self.password.is_empty());
            let field = entry(ui, "Password", &mut self.password, "", Some(&mut self.reveal), Some(Go { name: "Sign in", ready, busy }));
            if self.take_focus() {
                name.as_ref().filter(|_| self.name.is_empty()).unwrap_or(&field.edit).request_focus();
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            if enter && name.as_ref().is_some_and(|n| n.lost_focus()) {
                field.edit.request_focus();
            } else if (field.go || (enter && field.edit.lost_focus())) && !self.name.trim().is_empty() && !busy {
                self.sign_in(ui);
            }
            self.notice(ui);
            if codes {
                ui.add_space(24.0);
                if link(ui, "Use a code instead", 16.0, TEXT).clicked() && !self.quick.loading() {
                    self.notice = None;
                    self.quick = Loader::start(ui.ctx(), move || client.quick_connect_start());
                }
                if self.quick.loading() {
                    ui.add_space(8.0);
                    wait_here(ui);
                }
            }
        });
    }

    fn code_step(&mut self, ui: &mut Ui) {
        let code = self.code.as_ref().map(|c| c.code.clone()).unwrap_or_default();
        let room = ui.available_size();
        label(ui, "Quick Connect", Weight::Semibold, 26.0, TEXT, 1);
        ui.add_space(4.0);
        // To be read from across the room, so as large as it goes.
        let one = layout(ui, &code, Weight::Bold, 100.0, TEXT, f32::INFINITY, 1).size().x.max(1.0);
        let size = (room.x / one * 100.0).min((room.y - 170.0).max(80.0));
        // Digits this large would glare in full white.
        let digits = layout(ui, &code, Weight::Bold, size, DIM, f32::INFINITY, 1);
        let (rect, response) = ui.allocate_exact_size(vec2(digits.size().x, size * 0.78), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &code));
        ui.painter().galley(rect.min - vec2(size * 0.03, size * 0.04), digits, DIM);
        ui.add_space(16.0);
        ui.scope(|ui| {
            ui.set_max_width(room.x.min(COLUMN));
            label(ui, "Open Jellyfin where you are signed in already, choose Quick Connect in the user menu and enter this code.", Weight::Regular, 17.0, TEXT, 4);
        });
        ui.add_space(20.0);
        wait_here(ui);
        self.notice(ui);
    }

    fn quick_connect(&mut self, ui: &Ui) {
        match self.quick.take() {
            Some(Ok(code)) => {
                self.code = Some(code);
                self.asked = Instant::now();
                self.go(Step::Code);
            }
            Some(Err(ApiError::SignedOut | ApiError::Forbidden | ApiError::Missing)) => {
                self.notice = Some("Codes (Quick Connect) are switched off on this server. Use your password instead.".into());
            }
            Some(Err(error)) => self.notice = Some(error.to_string()),
            None => {}
        }
        let (Some(code), Some(found)) = (&self.code, &self.found) else { return };
        let (client, secret) = (found.client.clone(), code.secret.clone());
        match self.approval.take() {
            Some(Ok(true)) => {
                self.code = None;
                self.signing = Loader::start(ui.ctx(), move || client.quick_connect_finish(&secret));
                return;
            }
            Some(Err(ApiError::Missing)) => {
                self.code = None;
                self.go(Step::Password);
                self.notice = Some("The code has expired. Ask for a new one.".into());
                return;
            }
            _ => {}
        }
        if !self.approval.loading() && self.asked.elapsed() > Duration::from_secs(2) {
            self.asked = Instant::now();
            self.approval = Loader::start(ui.ctx(), move || client.quick_connect_approved(&secret));
        }
        soon(ui, 1000);
    }
}

/// What this step is about, in the largest type that fits.
fn title(ui: &mut Ui, text: &str, height: f32) {
    let width = ui.available_width();
    let large = layout(ui, text, Weight::Bold, height, TEXT, f32::INFINITY, 1);
    // One line right across, unless that would make it small.
    let size = (height * width / large.size().x.max(1.0)).min(height);
    let words = if size >= 48.0 { layout(ui, text, Weight::Bold, size, TEXT, f32::INFINITY, 1) } else { headline(ui, text, TEXT, width, (height * 1.5).min(160.0)) };
    let (rect, response) = ui.allocate_exact_size(words.size(), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, text));
    ui.painter().galley(rect.min, words, TEXT);
    ui.add_space(24.0);
}

/// Something is on its way.
fn wait_here(ui: &mut Ui) {
    let (line, _) = ui.allocate_exact_size(vec2(160.0, 5.0), Sense::hover());
    waiting(ui, line, SURFACE_HIGH, TEXT);
}

/// A block of paper for what the page is for, an outline for anything else.
fn word_button(ui: &mut Ui, text: &str, strong: bool) -> Response {
    let words = layout(ui, text, Weight::Semibold, 20.0, TEXT, 300.0, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + 44.0, FIELD), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let pointed = response.hovered() && ui.is_enabled();
    let fill = match (strong, pointed) {
        (true, _) => TEXT,
        (false, true) => SURFACE_HIGH,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect(rect, 0.0, fill, Stroke::new(2.0, if strong { fill } else { TEXT }), StrokeKind::Inside);
    ui.painter().galley_with_override_text_color(rect.center() - words.size() / 2.0, words, if strong { INK } else { TEXT });
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), 0.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The button at the end of a field that does what the page is for.
struct Go {
    name: &'static str,
    ready: bool,
    busy: bool,
}

struct Entry {
    edit: Response,
    go: bool,
}

/// A line to write on, with what belongs there above it. With `reveal` it hides what is typed, unless told otherwise.
fn entry(ui: &mut Ui, name: &str, text: &mut String, example: &str, reveal: Option<&mut bool>, go: Option<Go>) -> Entry {
    let width = ui.available_width().min(COLUMN);
    let above = label(ui, name, Weight::Medium, 15.0, DIM, 1);
    // Clickable, but no stop for the Tab key: that is the field inside.
    // Where there is no room for both, the button goes below.
    let stacked = go.is_some() && width < 340.0;
    let (all, frame) = ui.allocate_exact_size(vec2(width, if stacked { FIELD * 2.0 + 12.0 } else { FIELD }), Sense::CLICK);
    let button = go.as_ref().map(|go| layout(ui, go.name, Weight::Semibold, 20.0, TEXT, 300.0, 1).size().x + 44.0);
    let taken = if stacked { 0.0 } else { button.map_or(0.0, |b| b + 16.0) };
    let rect = Rect::from_min_size(all.min, vec2(width - taken, FIELD));
    let hidden = reveal.as_ref().is_some_and(|r| !**r);
    let filled = !text.is_empty();
    let eye = Rect::from_center_size(rect.right_center() - vec2(18.0, 0.0), Vec2::splat(36.0));
    let mut inner = rect;
    if reveal.is_some() {
        inner.max.x = eye.left() - 6.0;
    }
    let edit = egui::TextEdit::singleline(text)
        .hint_text(egui::RichText::new(example).font(Weight::Regular.font(18.0)).color(FAINT))
        .password(hidden)
        .font(Weight::Semibold.font(27.0))
        .text_color(TEXT)
        .desired_width(inner.width())
        .margin(egui::Margin::ZERO)
        .align(Align2::LEFT_CENTER)
        .frame(egui::Frame::NONE);
    let response = ui.put(inner, edit).labelled_by(above.id);
    // After the field, so that Tab gets to the field first.
    if let Some(reveal) = reveal.filter(|_| filled) {
        let (glyph, name) = if *reveal { (icon::EYE_SLASH, "Hide password") } else { (icon::EYE, "Show password") };
        let look = ui.interact(eye, response.id.with("eye"), Sense::click());
        look.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let on = look.hovered() || look.has_focus();
        if on {
            ui.painter().rect_filled(eye, 0.0, SURFACE_HIGH);
        }
        ui.painter().text(eye.center(), Align2::CENTER_CENTER, glyph, Weight::Line.font(20.0), TEXT);
        if explained(look.on_hover_cursor(CursorIcon::PointingHand), name).clicked() {
            *reveal = !*reveal;
            response.request_focus();
        }
    }
    let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - if response.has_focus() { 4.0 } else { 2.0 }), rect.max);
    ui.painter().rect_filled(line, 0.0, TEXT);
    let mut gone = false;
    if let (Some(go), Some(button)) = (go, button) {
        let place = if stacked { Rect::from_min_max(pos2(all.left(), all.bottom() - FIELD), all.max) } else { Rect::from_min_max(pos2(all.right() - button, all.top()), all.max) };
        gone = at(ui, place, |ui| ui.add_enabled_ui(go.ready && !go.busy, |ui| word_button(ui, go.name, go.ready || go.busy)).inner).clicked();
        if go.busy {
            // The line written on is the line that waits.
            waiting(ui, Rect::from_min_max(pos2(rect.left(), rect.bottom() - 4.0), rect.max), SURFACE_HIGH, TEXT);
        }
    }
    if frame.on_hover_cursor(CursorIcon::Text).clicked() {
        response.request_focus();
    }
    ui.advance_cursor_after_rect(all);
    Entry { edit: response, go: gone }
}

/// A server that answered from the home network.
fn server_line(ui: &mut Ui, server: &Nearby) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width().min(COLUMN), 48.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &server.name));
    let on = response.hovered() || response.has_focus();
    let (color, second, inset) = (TEXT, DIM, if on { 12.0 } else { 0.0 });
    if on {
        ui.painter().rect_filled(rect, 0.0, SURFACE_HIGH);
    }
    let address = layout(ui, server.address.split("://").last().unwrap_or_default(), Weight::Regular, 16.0, second, 240.0, 1);
    let name = layout(ui, &server.name, Weight::Semibold, 24.0, color, rect.width() - address.size().x - 48.0, 1);
    ui.painter().galley(pos2(rect.right() - inset - address.size().x, rect.center().y - address.size().y / 2.0), address, second);
    ui.painter().galley(pos2(rect.left() + inset, rect.center().y - name.size().y / 2.0), name, color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
