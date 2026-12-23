//! Finding the server and signing in.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{
    NAV_HEIGHT, avatar_circle,
    images::Images,
    loader::Loader,
    soon, window_drag,
};
use crate::config::{self, Settings};
use crate::jellyfin::nearby::{Nearby, nearby};
use crate::jellyfin::{self, ApiError, AuthResult, Client, PublicInfo, QuickConnect, User};

const COLUMN: f32 = 320.0;
/// Fields and lines of the server list.
const FIELD: f32 = 50.0;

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
        let behind = self.paint_art(ui, area);
        let bar = Rect::from_min_size(area.min, vec2(area.width(), NAV_HEIGHT));
        window_drag(ui, bar);
        let side = margin(area.width());
        let mac = cfg!(target_os = "macos") && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let corner = pos2(area.left() + if mac { side.max(88.0) } else { side }, bar.center().y);
        if self.step != Step::Server {
            let place = Rect::from_min_size(corner - vec2(0.0, 24.0), Vec2::splat(48.0));
            let images = self.images.as_ref().expect("made above");
            let back = at(ui, place, |ui| glass_button(ui, images, behind.as_ref(), icon::CARET_LEFT, 48.0, "Back", false));
            if back.clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.back();
            }
        }

        // Each step fades in, once it is known how tall it is.
        let shown = if self.height.is_some() { (self.since.elapsed().as_secs_f32() / 0.15).min(1.0) } else { 0.0 };
        if shown < 1.0 {
            ui.ctx().request_repaint();
        }
        let room = Rect::from_min_max(pos2(area.left() + side, bar.bottom()), area.max - vec2(side, 16.0));
        let height = self.height.unwrap_or(400.0);
        // The middle of the form is a little above the middle of the window.
        // Faces stand at the bottom when there is a picture to see above them.
        let middle = area.top() + area.height() * 0.46 - height / 2.0;
        let low = area.bottom() - area.height() * 0.06 - height;
        let top = if behind.is_some() && self.step == Step::Users { low } else { middle }.min(room.bottom() - height).max(room.top());
        let rect = Rect::from_min_max(pos2(room.left(), top), room.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Center)));
        let ui = &mut child;
        ui.set_opacity(shown);
        ui.spacing_mut().item_spacing.y = 0.0;
        let step = self.step;
        let end = match step {
            Step::Server => self.server_step(ui),
            Step::Users => self.users_step(ui, behind.as_ref()),
            Step::Password => self.password_step(ui),
            Step::Code => self.code_step(ui),
        };
        if self.step == step {
            // Another height, after resizing for example, takes another frame to settle.
            if self.height.replace(end - top).is_none_or(|h| (h - (end - top)).abs() > 0.5) {
                ui.ctx().request_repaint();
            }
        }
        None
    }

    /// Something from this server across the window: sharp behind the faces, out of focus behind the forms.
    fn paint_art(&self, ui: &Ui, area: Rect) -> Option<Behind> {
        let images = self.images.as_ref()?;
        let address = &self.found.as_ref()?.client.address;
        let last = self.settings.server.as_ref().filter(|s| s.address == *address).and_then(|s| s.picture.clone()).filter(|p| !images.failed(p));
        // The server's own collage is too busy to be seen sharp.
        let sharp = last.is_some() && self.step == Step::Users;
        let url = last.unwrap_or_else(|| format!("{address}/Branding/Splashscreen"));
        let _ = images.soft(&url)?;
        let focus = ui.ctx().animate_bool_with_time(ui.scope_id().with("focus"), sharp, 0.35);
        if focus > 0.0
            && let Some((texture, age)) = images.get(&url)
        {
            let uv = super::images::cover(texture.resolution_vec2(), area.size(), 0.2);
            if age < 0.25 {
                ui.ctx().request_repaint();
            }
            ui.painter().image(texture.id(), area, uv, Color32::WHITE.gamma_multiply((age / 0.25).min(1.0)));
        }
        soft_picture(ui, images, &url, area, area, 0.0, 1.0 - focus);
        ui.painter().rect_filled(area, 0.0, black(0.42 * (1.0 - focus)));
        let low = Rect::from_min_max(pos2(area.left(), area.top() + area.height() * if area.height() < 700.0 { 0.0 } else { 0.35 }), area.max);
        gradient(ui.painter(), low, black(0.0), black(0.66), false);
        Some(Behind::art(area, vec![(url, 1.0)]))
    }

    /// Something went wrong, right below where it did.
    fn notice(&self, ui: &mut Ui) {
        let Some(notice) = &self.notice else { return };
        ui.add_space(16.0);
        centered(ui, notice, Weight::Regular, 13.5, RED, COLUMN + 40.0, 6);
    }

    fn server_step(&mut self, ui: &mut Ui) -> f32 {
        centered(ui, "Connect to Jellyfin", Weight::Bold, 28.0, TEXT, COLUMN, 1);
        ui.add_space(26.0);
        let busy = self.finding.loading();
        let ready = !self.address.trim().is_empty();
        let field = entry(ui, &mut self.address, "Server address", None, Some(Go { name: "Connect", ready, busy }));
        if self.take_focus() {
            field.edit.request_focus();
        }
        let enter = field.edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (field.go || enter) && ready && !busy {
            self.notice = None;
            self.find(ui);
        }
        let end = ui.cursor().top();
        self.notice(ui);
        // Below the field, so that nothing moves when they answer while someone is typing.
        let mut picked = None;
        if let Some(servers) = self.nearby.get().filter(|s| !s.is_empty()) {
            ui.add_space(28.0);
            centered(ui, "On your network", Weight::Regular, 13.0, DIM, COLUMN, 1);
            ui.add_space(10.0);
            let (block, _) = ui.allocate_exact_size(vec2(COLUMN, servers.len() as f32 * 52.0), Sense::hover());
            ui.painter().rect_filled(block, 22.0, SURFACE);
            for (i, server) in servers.iter().enumerate() {
                let line = Rect::from_min_size(block.min + vec2(0.0, i as f32 * 52.0), vec2(COLUMN, 52.0));
                if i > 0 {
                    ui.painter().hline(line.left() + 16.0..=line.right(), line.top(), Stroke::new(1.0, white(0.08)));
                }
                if server_line(ui, line, server) && !busy {
                    picked = Some(server.address.clone());
                }
            }
        }
        if let Some(address) = picked {
            self.address = address;
            self.notice = None;
            self.find(ui);
        }
        end
    }

    fn users_step(&mut self, ui: &mut Ui, behind: Option<&Behind>) -> f32 {
        let Some(found) = &self.found else { return ui.cursor().top() };
        let (users, client) = (found.users.clone(), found.client.clone());
        let small = ui.ctx().content_rect().height() < 700.0;
        let start = ui.cursor().top();
        centered(ui, found.name(), Weight::Bold, 32.0, TEXT, 600.0, 1);
        ui.add_space(if small { 36.0 } else { 38.0 });
        let above = ui.cursor().top() - start;
        // Room for faces that grow and rings around them, which would be cut off at the edge.
        const RING: f32 = 12.0;
        let screen = ui.ctx().content_rect().height() - NAV_HEIGHT - 90.0 - above;
        // Even lines: six people are three and three, not five and one.
        let wide = ui.available_width();
        let arrange = |around: f32, gap: f32| {
            let tile = vec2(around + gap, around + 62.0);
            let fits = ((wide / tile.x) as usize).clamp(1, 6);
            let lines = users.len().div_ceil(fits).max(1);
            (around, tile, users.len().div_ceil(lines), lines as f32 * tile.y - 28.0 + RING * 2.0)
        };
        // As large as they can be with everybody in view.
        let sizes = [(104.0, 34.0), (80.0, 44.0), (64.0, 34.0), (52.0, 18.0)].map(|(around, gap)| arrange(around, gap));
        let (around, tile, columns, full) = *sizes.iter().skip(small as usize).find(|s| s.3 <= screen).unwrap_or(&sizes[3]);
        let height = full.min(screen.max(tile.y));
        let middle = ui.max_rect().center().x;
        let width = columns as f32 * tile.x;
        let place = Rect::from_min_size(pos2(middle - width / 2.0, ui.cursor().top() - RING), vec2(width, height));
        let mut picked = None;
        let busy = self.signing.loading();
        if let (Some(_), Some(images)) = (behind, &self.images) {
            glass(ui, images, behind, place.expand2(vec2(14.0, 8.0)), 44.0);
        }
        at(ui, place, |ui| {
            egui::ScrollArea::vertical().max_height(place.height()).auto_shrink(false).show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(width, full), Sense::hover());
                for (i, user) in users.iter().enumerate() {
                    let line = i / columns;
                    let in_line = (users.len() - line * columns).min(columns);
                    let left = all.center().x - in_line as f32 * tile.x / 2.0 + (tile.x - around) / 2.0;
                    let corner = pos2(left + (i % columns) as f32 * tile.x, all.top() + RING + line as f32 * tile.y);
                    let rect = Rect::from_min_size(corner, vec2(around, around + 34.0));
                    let response = ui.interact(rect, ui.scope_id().with(("face", i)), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &user.name));
                    if response.gained_focus() {
                        ui.scroll_to_rect(rect.expand(RING), None);
                    }
                    let lift = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.14);
                    let face = Rect::from_min_size(corner, Vec2::splat(around)).scale_from_center(1.0 + 0.06 * lift);
                    avatar_circle(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), face);
                    if busy && self.user.as_ref().is_some_and(|s| s.id == user.id) {
                        ui.painter().circle_filled(face.center(), face.width() / 2.0, black(0.55));
                        spinner(ui, face.center(), 14.0);
                    }
                    if response.has_focus() {
                        ui.painter().circle_stroke(face.center(), face.width() / 2.0 + 3.0, Stroke::new(2.0, TEXT));
                    }
                    let galley = layout(ui, &user.name, Weight::Medium, if around < 64.0 { 12.5 } else { 15.0 }, white(0.84 + 0.16 * lift), tile.x - 8.0, 1);
                    ui.painter().galley(pos2(face.center().x - galley.size().x / 2.0, corner.y + around + 14.0), galley, TEXT);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !busy {
                        picked = Some(Some(user.clone()));
                    }
                }
            });
        });
        ui.add_space(height - RING * 2.0 + 38.0);
        if link(ui, "Someone else", 14.5, white(0.82)).clicked() && !busy {
            picked = Some(None);
        }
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
        if let Some(user) = &self.user {
            let (face, _) = ui.allocate_exact_size(Vec2::splat(124.0), Sense::hover());
            avatar_circle(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), face);
            ui.add_space(16.0);
            centered(ui, &user.name, Weight::Bold, 28.0, TEXT, COLUMN, 1);
        } else {
            centered(ui, found.name(), Weight::Semibold, 28.0, TEXT, 600.0, 1);
        }
        ui.add_space(24.0);
        let name = self.user.is_none().then(|| {
            let name = entry(ui, &mut self.name, "User name", None, None).edit;
            ui.add_space(10.0);
            name
        });
        let busy = self.signing.loading();
        // An account without a password is fine too.
        let ready = !self.name.trim().is_empty() && (self.user.is_none() || !self.password.is_empty());
        let field = entry(ui, &mut self.password, "Password", Some(&mut self.reveal), Some(Go { name: "Sign in", ready, busy }));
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
            ui.add_space(20.0);
            if link(ui, "Use a code instead", 14.0, white(0.78)).clicked() && !self.quick.loading() {
                self.notice = None;
                self.quick = Loader::start(ui.ctx(), move || client.quick_connect_start());
            }
        }
        // Counted without the notice, so that the form stays where it is when one appears.
        field.edit.rect.bottom() + if codes { 45.0 } else { 0.0 }
    }

    fn code_step(&mut self, ui: &mut Ui) -> f32 {
        let code = self.code.as_ref().map(|c| c.code.clone()).unwrap_or_default();
        centered(ui, "Quick Connect", Weight::Semibold, 24.0, TEXT, COLUMN, 1);
        ui.add_space(30.0);
        // Only to be read, so just large and well apart.
        let digits: Vec<_> = code.chars().map(|c| layout(ui, &c.to_string(), Weight::Semibold, 48.0, TEXT, 100.0, 1)).collect();
        const STEP: f32 = 46.0;
        let (row, response) = ui.allocate_exact_size(vec2(digits.len() as f32 * STEP, 54.0), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &code));
        for (i, digit) in digits.into_iter().enumerate() {
            let x = row.left() + (i as f32 + 0.5) * STEP - digit.size().x / 2.0;
            ui.painter().galley(pos2(x, row.top()), digit, TEXT);
        }
        ui.add_space(26.0);
        centered(ui, "Open Jellyfin where you are signed in already, choose Quick Connect in the user menu and enter this code.", Weight::Regular, 14.5, DIM, 380.0, 4);
        ui.add_space(26.0);
        let (wait, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        spinner(ui, wait.center(), 8.0);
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

fn centered(ui: &mut Ui, text: &str, weight: Weight, size: f32, color: Color32, width: f32, rows: usize) {
    let width = width.min(ui.available_width());
    let galley = layout_centered(ui, text, weight, size, color, width, rows);
    let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(rect.center_top(), galley, color);
}

/// The arrow at the end of a field that does what the page is for.
struct Go {
    name: &'static str,
    ready: bool,
    busy: bool,
}

struct Entry {
    edit: egui::Response,
    go: bool,
}

/// A text field. With `reveal` it hides what is typed, unless told otherwise.
fn entry(ui: &mut Ui, text: &mut String, hint: &str, reveal: Option<&mut bool>, go: Option<Go>) -> Entry {
    // Clickable, but no stop for the Tab key: that is the field inside.
    let (rect, frame) = ui.allocate_exact_size(vec2(COLUMN, FIELD), Sense::CLICK);
    let hidden = reveal.as_ref().is_some_and(|r| !**r);
    let filled = !text.is_empty();
    let background = ui.painter().add(egui::Shape::Noop);
    let arrow = Rect::from_center_size(rect.right_center() - vec2(25.0, 0.0), Vec2::splat(38.0));
    let eye = arrow.translate(vec2(-40.0, 0.0));
    let mut inner = rect.shrink2(vec2(20.0, 0.0));
    if go.is_some() {
        inner.max.x = if reveal.is_some() { eye.left() } else { arrow.left() } - 6.0;
    }
    let font = Weight::Regular.font(15.0);
    let edit = egui::TextEdit::singleline(text)
        .hint_text(egui::RichText::new(hint).font(font.clone()).color(DIM))
        .password(hidden)
        .font(font)
        .desired_width(inner.width())
        .margin(egui::Margin::ZERO)
        .align(egui::Align2::LEFT_CENTER)
        .frame(egui::Frame::NONE);
    let response = ui.put(inner, edit);
    // After the field, so that Tab gets to the field first.
    if let Some(reveal) = reveal.filter(|_| filled) {
        let (glyph, name) = if *reveal { (icon::EYE_SLASH, "Hide password") } else { (icon::EYE, "Show password") };
        if at(ui, eye, |ui| icon_button(ui, glyph, eye.width(), name, false, false)).clicked() {
            *reveal = !*reveal;
            response.request_focus();
        }
    }
    let mut gone = false;
    if let Some(go) = go {
        if go.busy {
            spinner(ui, arrow.center(), 8.0);
        } else if go.ready {
            let button = ui.interact(arrow, response.id.with("go"), Sense::click());
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, go.name));
            let hover = ui.ctx().animate_bool_with_time(button.id, button.hovered(), 0.12);
            ui.painter().circle_filled(arrow.center(), 19.0, TEXT.lerp_to_gamma(Color32::from_gray(205), hover));
            ui.painter().text(arrow.center(), Align2::CENTER_CENTER, icon::ARROW_RIGHT, Weight::Line.font(19.0), Color32::BLACK);
            focus_ring(ui, &button, arrow, 19.0);
            gone = button.on_hover_cursor(CursorIcon::PointingHand).clicked();
        }
    }
    if frame.on_hover_cursor(CursorIcon::Text).clicked() {
        response.request_focus();
    }
    let lit = ui.ctx().animate_bool_with_time(response.id.with("lit"), response.has_focus(), 0.12);
    let border = Stroke::new(1.0, white(0.10 + 0.25 * lit));
    ui.painter().set(background, egui::epaint::RectShape::new(rect, FIELD / 2.0, Color32::from_rgba_unmultiplied(44, 44, 48, 190), border, StrokeKind::Inside));
    Entry { edit: response, go: gone }
}

/// A server that answered from the home network.
fn server_line(ui: &mut Ui, rect: Rect, server: &Nearby) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("server", &server.address)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &server.name));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
    ui.painter().rect_filled(rect, 22.0, white(0.06 * hover));
    let address = layout(ui, server.address.split("://").last().unwrap_or_default(), Weight::Regular, 13.0, DIM, 150.0, 1);
    let name = layout(ui, &server.name, Weight::Medium, 15.0, TEXT, rect.width() - address.size().x - 48.0, 1);
    ui.painter().galley(pos2(rect.right() - 16.0 - address.size().x, rect.center().y - address.size().y / 2.0), address, DIM);
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - name.size().y / 2.0), name, TEXT);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
