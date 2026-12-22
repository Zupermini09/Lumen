//! Finding the server and signing in.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{
    NAV_HEIGHT, avatar_circle,
    images::{self, Images},
    lamp,
    loader::Loader,
    soon, window_drag,
};
use crate::config::{self, Settings};
use crate::jellyfin::nearby::{Nearby, nearby};
use crate::jellyfin::{self, ApiError, AuthResult, Client, PublicInfo, QuickConnect, User};

const COLUMN: f32 = 400.0;
const FACE: f32 = 104.0;
const TILE: Vec2 = vec2(132.0, 168.0);

struct Found {
    client: Client,
    info: PublicInfo,
    users: Vec<User>,
    splash: Option<String>,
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
    /// When this step came on screen, and how tall it is, once known.
    since: Instant,
    height: Option<f32>,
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
            since: Instant::now(),
            height: None,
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
            let (users, splash, codes) = std::thread::scope(|s| {
                let users = s.spawn(|| client.public_users().unwrap_or_default());
                let splash = s.spawn(|| client.splash_url());
                let codes = client.quick_connect_enabled();
                (users.join().unwrap_or_default(), splash.join().unwrap_or_default(), codes)
            });
            Ok(Found { client, info, users, splash, codes })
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
        self.height.is_some() && std::mem::take(&mut self.focus)
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.since = Instant::now();
        self.height = None;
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
        self.scenery(ui, area);
        let bar = Rect::from_min_size(area.min, vec2(area.width(), NAV_HEIGHT));
        window_drag(ui, bar);
        let side = margin(area.width());
        let mac = cfg!(target_os = "macos") && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let corner = pos2(area.left() + if mac { side.max(88.0) } else { side }, bar.center().y);
        if self.step == Step::Server {
            let wordmark = layout(ui, "Lumen", Weight::Bold, 21.0, TEXT, 120.0, 1);
            ui.painter().galley(corner - vec2(0.0, wordmark.size().y / 2.0), wordmark, TEXT);
        } else {
            let place = Rect::from_min_size(corner - vec2(0.0, 18.0), Vec2::splat(36.0));
            let clicked = at(ui, place, |ui| icon_button(ui, icon::CARET_LEFT, 36.0, "Back", true, false)).clicked();
            if clicked || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.back();
            }
        }

        // Each step slides in a little, once it is known how tall it is.
        let shown = if self.height.is_some() { (self.since.elapsed().as_secs_f32() / 0.35).min(1.0) } else { 0.0 };
        let ease = 1.0 - (1.0 - shown).powi(3);
        if shown < 1.0 {
            ui.ctx().request_repaint();
        }
        let room = Rect::from_min_max(pos2(area.left() + side, bar.bottom()), area.max - vec2(side, 24.0));
        let height = self.height.unwrap_or(400.0);
        let top = room.top() + ((room.height() - height) * 0.46).max(8.0);
        let rect = Rect::from_min_max(pos2(room.left() + 18.0 * (1.0 - ease), top), room.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut child;
        ui.set_opacity(ease);
        ui.spacing_mut().item_spacing.y = 0.0;
        let step = self.step;
        let end = match step {
            Step::Server => self.server_step(ui),
            Step::Users => self.users_step(ui),
            Step::Password => self.password_step(ui),
            Step::Code => self.code_step(ui),
        };
        if self.step == step {
            self.height = Some(end - top);
        }
        None
    }

    /// The lamp until the server is known, then the server's own posters.
    fn scenery(&self, ui: &Ui, area: Rect) {
        let splash = self.found.as_ref().and_then(|f| f.splash.as_deref()).and_then(|url| self.images.as_ref()?.get(url));
        let age = splash.as_ref().map_or(0.0, |(_, age)| (age / 1.1).min(1.0));
        let shown = age * age * (3.0 - 2.0 * age);
        if shown < 1.0 {
            let level = ui.ctx().animate_bool_with_time(egui::Id::unique("lamp"), self.finding.loading(), 0.6);
            lamp::paint(ui, area, level);
        }
        if let Some((texture, _)) = splash {
            if shown < 1.0 {
                ui.ctx().request_repaint();
            }
            let uv = images::cover(texture.resolution_vec2(), area.size(), 0.5);
            // Settles into place while it appears.
            let uv = uv.scale_from_center(0.94 + 0.06 * shown);
            ui.painter().image(texture.id(), area, uv, Color32::WHITE.gamma_multiply(shown));
        }
        let clear = BACKGROUND.gamma_multiply(0.0);
        let shade = |alpha: f32| BACKGROUND.gamma_multiply(alpha * shown);
        let wide = if self.step == Step::Users { 700.0 } else { 560.0 };
        // Black where the text is, whatever the size of the window.
        let solid = (margin(area.width()) + wide * 0.62).min(area.width());
        ui.painter().rect_filled(area, 0.0, shade(0.30));
        ui.painter().rect_filled(Rect::from_min_size(area.min, vec2(solid, area.height())), 0.0, shade(0.94));
        let slope = Rect::from_min_max(pos2(area.left() + solid, area.top()), pos2((area.left() + solid + area.width() * 0.5).max(area.right() - 60.0).min(area.right()), area.bottom()));
        gradient(ui.painter(), slope, shade(0.94), clear, true);
        gradient(ui.painter(), Rect::from_min_max(pos2(area.left(), area.bottom() - area.height() * 0.3), area.max), clear, shade(0.8), false);
    }

    fn title(ui: &mut Ui, title: &str, text: &str) {
        label(ui, title, Weight::Bold, 42.0, TEXT, 2);
        ui.add_space(10.0);
        ui.scope(|ui| {
            ui.set_max_width(COLUMN + 40.0);
            label(ui, text, Weight::Regular, 16.0, DIM, 4);
        });
        ui.add_space(30.0);
    }

    /// Something went wrong, right below where it did.
    fn notice(&self, ui: &mut Ui) {
        let Some(notice) = &self.notice else { return };
        ui.add_space(18.0);
        let galley = layout(ui, notice, Weight::Regular, 14.5, RED, COLUMN - 28.0, 6);
        let (rect, response) = ui.allocate_exact_size(vec2(COLUMN, galley.size().y), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, notice));
        ui.painter().text(rect.min + vec2(0.0, 10.5), Align2::LEFT_CENTER, icon::WARNING_CIRCLE, Weight::Line.font(18.0), RED);
        ui.painter().galley(rect.min + vec2(28.0, 0.0), galley, RED);
    }

    fn server_step(&mut self, ui: &mut Ui) -> f32 {
        Self::title(ui, "Welcome to Lumen", "Your movies and shows, straight from your own Jellyfin server. Where can Lumen find it?");
        let width = COLUMN.min(ui.available_width());
        let edit = entry(ui, &mut self.address, "Server address, like jellyfin.example.com", None, width);
        if self.take_focus() {
            edit.request_focus();
        }
        ui.add_space(12.0);
        let busy = self.finding.loading();
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (confirm(ui, "Connect", busy, !self.address.trim().is_empty(), width) || (enter && !busy)) && !self.address.trim().is_empty() {
            self.notice = None;
            self.find(ui);
        }
        let end = ui.cursor().top();
        self.notice(ui);
        let mut picked = None;
        if let Some(servers) = self.nearby.get().filter(|s| !s.is_empty()) {
            ui.add_space(30.0);
            label(ui, "Found on your network", Weight::Semibold, 14.0, DIM, 1);
            ui.add_space(10.0);
            for server in servers.iter() {
                if server_line(ui, server, width) && !busy {
                    picked = Some(server.address.clone());
                }
                ui.add_space(8.0);
            }
        }
        if let Some(address) = picked {
            self.address = address;
            self.notice = None;
            self.find(ui);
        }
        end
    }

    fn users_step(&mut self, ui: &mut Ui) -> f32 {
        let Some(found) = &self.found else { return ui.cursor().top() };
        let (users, client) = (found.users.clone(), found.client.clone());
        let start = ui.cursor().top();
        Self::title(ui, "Who's watching?", &format!("Pick yourself to sign in to {}.", found.name()));
        let above = ui.cursor().top() - start;
        let count = users.len() + 1;
        let columns = ((ui.available_width().min(TILE.x * 5.0) / TILE.x) as usize).max(1);
        let lines = count.div_ceil(columns);
        // Room for the rings around the faces, which would be cut off at the edge.
        const RING: f32 = 8.0;
        let full = lines as f32 * TILE.y - 22.0 + RING;
        let screen = ui.ctx().content_rect().height() - NAV_HEIGHT - 32.0;
        let height = full.min((screen - above).max(TILE.y));
        let place = Rect::from_min_size(ui.cursor().min - vec2(RING, RING), vec2(columns as f32 * TILE.x + 2.0 * RING, height + RING));
        let mut picked = None;
        let busy = self.signing.loading();
        at(ui, place, |ui| {
            egui::ScrollArea::vertical().max_height(place.height()).auto_shrink(false).show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(columns as f32 * TILE.x, full), Sense::hover());
                for i in 0..count {
                    let user = users.get(i);
                    let corner = all.min + vec2(RING + (i % columns) as f32 * TILE.x, RING + (i / columns) as f32 * TILE.y);
                    let name = user.map_or("Someone else", |u| u.name.as_str());
                    let rect = Rect::from_min_size(corner, vec2(FACE, TILE.y - 22.0));
                    let response = ui.interact(rect, ui.scope_id().with(("face", i)), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                    if response.gained_focus() {
                        ui.scroll_to_rect(rect.expand(RING), None);
                    }
                    let lift = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.14);
                    let face = Rect::from_min_size(corner, Vec2::splat(FACE));
                    match user {
                        Some(user) => avatar_circle(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), face),
                        None => {
                            ui.painter().circle_filled(face.center(), FACE / 2.0, SURFACE.lerp_to_gamma(SURFACE_HIGH, lift));
                            ui.painter().text(face.center(), Align2::CENTER_CENTER, icon::PLUS, Weight::Line.font(32.0), white(0.6 + 0.4 * lift));
                        }
                    }
                    if busy && user.is_some_and(|u| self.user.as_ref().is_some_and(|s| s.id == u.id)) {
                        ui.painter().circle_filled(face.center(), FACE / 2.0, black(0.55));
                        spinner(ui, face.center(), 16.0);
                    }
                    if lift > 0.0 {
                        ui.painter().circle_stroke(face.center(), FACE / 2.0 + 4.0, Stroke::new(2.5, white(lift)));
                    }
                    let galley = layout(ui, name, Weight::Medium, 15.0, white(0.72 + 0.28 * lift), TILE.x - 8.0, 1);
                    ui.painter().galley(pos2(face.center().x - galley.size().x / 2.0, face.bottom() + 14.0), galley, TEXT);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !busy {
                        picked = Some(user.cloned());
                    }
                }
            });
        });
        ui.add_space(height - RING);
        let end = ui.cursor().top();
        self.notice(ui);
        if let Some(user) = picked {
            let open = user.as_ref().is_some_and(|u| u.has_password == Some(false));
            self.pick(user);
            if open {
                self.sign_in(ui);
            } else {
                self.go(Step::Password);
            }
        }
        end
    }

    fn pick(&mut self, user: Option<User>) {
        self.password.clear();
        self.reveal = false;
        self.name = user.as_ref().map(|u| u.name.clone()).unwrap_or_default();
        self.user = user;
    }

    fn password_step(&mut self, ui: &mut Ui) -> f32 {
        let Some(found) = &self.found else { return ui.cursor().top() };
        let (client, codes) = (found.client.clone(), found.codes);
        let place = format!("Sign in to {}.", found.name());
        let width = COLUMN.min(ui.available_width());
        if let Some(user) = &self.user {
            let (face, _) = ui.allocate_exact_size(Vec2::splat(88.0), Sense::hover());
            avatar_circle(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), face);
            ui.add_space(20.0);
            Self::title(ui, &format!("Hi, {}", user.name), &place);
        } else {
            Self::title(ui, "Sign in", &format!("With your account on {}.", found.name()));
        }
        let name = self.user.is_none().then(|| {
            let name = entry(ui, &mut self.name, "User name", None, width);
            ui.add_space(12.0);
            name
        });
        let password = entry(ui, &mut self.password, "Password", Some(&mut self.reveal), width);
        if self.take_focus() {
            name.as_ref().filter(|_| self.name.is_empty()).unwrap_or(&password).request_focus();
        }
        ui.add_space(12.0);
        let busy = self.signing.loading();
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let from_name = enter && name.as_ref().is_some_and(|n| n.lost_focus());
        let ready = !self.name.trim().is_empty();
        if from_name && self.password.is_empty() {
            password.request_focus();
        } else if (confirm(ui, "Sign in", busy, ready, width) || (enter && password.lost_focus()) || from_name) && ready && !busy {
            self.sign_in(ui);
        }
        let mut end = ui.cursor().top();
        self.notice(ui);
        if codes {
            ui.add_space(24.0);
            if link(ui, "Use a code from another device", 14.5, DIM).clicked() && !self.quick.loading() {
                self.notice = None;
                self.quick = Loader::start(ui.ctx(), move || client.quick_connect_start());
            }
            end += 45.0;
        }
        end
    }

    fn code_step(&mut self, ui: &mut Ui) -> f32 {
        Self::title(ui, "Enter this code", "On a device where you are signed in to Jellyfin already, open your user menu and choose Quick Connect.");
        let code = self.code.as_ref().map(|c| c.code.clone()).unwrap_or_default();
        let count = code.chars().count().max(1) as f32;
        let (gap, size) = (10.0, vec2(((ui.available_width().min(COLUMN) + 10.0) / count - 10.0).min(58.0), 72.0));
        let (row, response) = ui.allocate_exact_size(vec2(count * (size.x + gap) - gap, size.y), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &code));
        for (i, digit) in code.chars().enumerate() {
            let rect = Rect::from_min_size(row.min + vec2(i as f32 * (size.x + gap), 0.0), size);
            ui.painter().rect(rect, 12.0, white(0.09), Stroke::new(1.0, white(0.10)), StrokeKind::Inside);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, digit, Weight::Bold.font(34.0), TEXT);
        }
        ui.add_space(26.0);
        let (wait, _) = ui.allocate_exact_size(vec2(COLUMN, 22.0), Sense::hover());
        spinner(ui, wait.left_center() + vec2(9.0, 0.0), 8.0);
        ui.painter().text(wait.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, "Waiting for you to enter it", Weight::Regular.font(14.5), DIM);
        let end = ui.cursor().top();
        self.notice(ui);
        end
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

/// A text field that lets the picture behind it through. With `reveal` it hides what is typed, unless told otherwise.
fn entry(ui: &mut Ui, text: &mut String, hint: &str, reveal: Option<&mut bool>, width: f32) -> egui::Response {
    // Clickable, but no stop for the Tab key: that is the field inside.
    let (rect, frame) = ui.allocate_exact_size(vec2(width, 52.0), Sense::CLICK);
    let hidden = reveal.as_ref().is_some_and(|r| !**r);
    let mut inner = rect.shrink2(vec2(18.0, 0.0));
    let background = ui.painter().add(egui::Shape::Noop);
    let eye = Rect::from_center_size(rect.right_center() - vec2(27.0, 0.0), Vec2::splat(38.0));
    if reveal.is_some() {
        inner.max.x = eye.left() - 6.0;
    }
    let edit = egui::TextEdit::singleline(text)
        .hint_text(egui::RichText::new(hint).color(white(0.42)))
        .password(hidden)
        .font(Weight::Regular.font(16.0))
        .desired_width(inner.width())
        .margin(egui::Margin::ZERO)
        .align(egui::Align2::LEFT_CENTER)
        .frame(egui::Frame::NONE);
    let response = ui.put(inner, edit);
    // After the field, so that Tab gets to the field first.
    if let Some(reveal) = reveal {
        let (glyph, name) = if *reveal { (icon::EYE_SLASH, "Hide password") } else { (icon::EYE, "Show password") };
        if at(ui, eye, |ui| icon_button(ui, glyph, 38.0, name, false, false)).clicked() {
            *reveal = !*reveal;
        }
    }
    if frame.on_hover_cursor(CursorIcon::Text).clicked() {
        response.request_focus();
    }
    let lit = ui.ctx().animate_bool_with_time(response.id.with("lit"), response.has_focus(), 0.14);
    let border = Stroke::new(1.0 + 0.5 * lit, white(0.12 + 0.48 * lit));
    ui.painter().set(background, egui::epaint::RectShape::new(rect, 12.0, white(0.09 + 0.03 * lit), border, StrokeKind::Inside));
    response
}

/// The button that moves on. Keeps its place while it is busy.
fn confirm(ui: &mut Ui, text: &str, busy: bool, ready: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 50.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready && !busy, text));
    let active = ui.ctx().animate_bool_with_time(response.id.with("ready"), ready && !busy, 0.16);
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() && ready && !busy, 0.12);
    let press = if response.is_pointer_button_down_on() && ready && !busy { 0.12 } else { 0.0 };
    let fill = white(0.14).lerp_to_gamma(TEXT.lerp_to_gamma(Color32::from_gray(205), hover * 0.8 + press), active);
    ui.painter().rect_filled(rect, 12.0, fill);
    if busy {
        spinner(ui, rect.center(), 11.0);
    } else {
        let color = white(0.45).lerp_to_gamma(Color32::BLACK, active);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, Weight::Semibold.font(16.0), color);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), 15.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
    }
    if ready && !busy { response.on_hover_cursor(CursorIcon::PointingHand).clicked() } else { false }
}

/// A server that answered from the home network.
fn server_line(ui: &mut Ui, server: &Nearby, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 60.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &server.name));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
    ui.painter().rect_filled(rect, 12.0, white(0.06 + 0.07 * hover));
    ui.painter().text(rect.left_center() + vec2(31.0, 0.0), Align2::CENTER_CENTER, icon::HARD_DRIVES, Weight::Line.font(22.0), TEXT);
    let name = layout(ui, &server.name, Weight::Semibold, 15.0, TEXT, width - 110.0, 1);
    let address = layout(ui, server.address.split("://").last().unwrap_or_default(), Weight::Regular, 13.0, DIM, width - 110.0, 1);
    ui.painter().galley(rect.min + vec2(60.0, 10.0), name, TEXT);
    ui.painter().galley(rect.min + vec2(60.0, 31.0), address, DIM);
    ui.painter().text(rect.right_center() - vec2(20.0, 0.0), Align2::CENTER_CENTER, icon::CARET_RIGHT, Weight::Line.font(15.0), white(0.4 + 0.5 * hover));
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
