//! Finding the server and signing in.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, CursorIcon, Key, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::widgets::*;
use super::{avatar_circle, images::Images, loader::Loader, soon, window_drag};
use crate::config::{self, Settings};
use crate::jellyfin::{self, ApiError, AuthResult, Client, PublicInfo, QuickConnect, User};

struct Found {
    client: Client,
    info: PublicInfo,
    users: Vec<User>,
}

enum Step {
    Server,
    Users,
    Password,
    Code,
}

pub struct SignIn {
    pub settings: Settings,
    step: Step,
    address: String,
    name: String,
    password: String,
    notice: Option<String>,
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
        let name = settings.server.as_ref().map(|s| s.user_name.clone()).unwrap_or_default();
        Self {
            settings,
            step: Step::Server,
            address,
            name,
            password: String::new(),
            notice,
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
        self.notice = None;
        let (address, device) = (self.address.clone(), self.settings.device_id.clone());
        self.finding = Loader::start(ui.ctx(), move || {
            let (client, info) = jellyfin::find_server(&address, &device)?;
            let users = client.public_users().unwrap_or_default();
            Ok(Found { client, info, users })
        });
    }

    fn sign_in(&mut self, ui: &Ui) {
        let Some(found) = &self.found else { return };
        self.notice = None;
        let (client, name, password) = (found.client.clone(), self.name.trim().to_owned(), self.password.clone());
        self.signing = Loader::start(ui.ctx(), move || client.sign_in(&name, &password));
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.focus = true;
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<(Client, AuthResult, String)> {
        self.images.get_or_insert_with(|| Images::new(ui.ctx(), config::cache_dir())).sweep();
        match self.finding.take() {
            Some(Ok(found)) => {
                self.address = found.client.address.clone();
                let users = !found.users.is_empty();
                self.found = Some(found);
                self.go(if users { Step::Users } else { Step::Password });
            }
            Some(Err(error)) => self.notice = Some(error.to_string()),
            None => {}
        }
        match self.signing.take() {
            Some(Ok(auth)) => {
                let found = self.found.take()?;
                return Some((found.client, auth, found.info.server_name.unwrap_or_else(|| "Jellyfin".into())));
            }
            Some(Err(error)) => {
                self.notice = Some(error.to_string());
                self.focus = true;
                if error != ApiError::WrongPassword {
                    self.code = None;
                }
            }
            None => {}
        }
        self.quick_connect(ui);

        let area = ui.max_rect();
        window_drag(ui, Rect::from_min_size(area.min, vec2(area.width(), 40.0)));
        let height = 540.0;
        let width = if matches!(self.step, Step::Users) { 760.0_f32.min(area.width() - 40.0) } else { 380.0 };
        let top = (area.height() - height).max(0.0) * 0.42;
        let rect = Rect::from_min_size(pos2(area.center().x - width / 2.0, area.top() + top), vec2(width, height));
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.y = 0.0;
        match self.step {
            Step::Server => self.server_step(ui, width),
            Step::Users => self.users_step(ui, width),
            Step::Password => self.password_step(ui, width),
            Step::Code => self.code_step(ui),
        }
        if let Some(notice) = &self.notice {
            ui.add_space(20.0);
            ui.set_max_width(420.0);
            ui.label(egui::RichText::new(notice).size(14.5).color(RED));
        }
        None
    }

    fn title(ui: &mut Ui, title: &str, text: &str) {
        let mark = ui.data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::unique("mark"))).unwrap_or_else(|| {
            let image = super::images::decode(include_bytes!("../../assets/icon/lumen-256.png")).expect("our own icon");
            let mark = ui.ctx().load_texture("mark", image, egui::TextureOptions::LINEAR);
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("mark"), mark.clone()));
            mark
        });
        ui.image((mark.id(), Vec2::splat(92.0)));
        ui.add_space(14.0);
        ui.label(egui::RichText::new(title).font(Weight::Bold.font(34.0)));
        ui.add_space(8.0);
        ui.label(egui::RichText::new(text).size(15.5).color(DIM));
        ui.add_space(30.0);
    }

    fn server_step(&mut self, ui: &mut Ui, width: f32) {
        Self::title(ui, "Welcome to Lumen", "Where is your Jellyfin server?");
        let edit = field(ui, &mut self.address, "jellyfin.example.com", false, width);
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        ui.add_space(14.0);
        if self.finding.loading() {
            spinner(ui, pos2(ui.max_rect().center().x, ui.cursor().top() + 22.0), 14.0);
            ui.add_space(44.0);
            return;
        }
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (wide_button(ui, "Continue", width) || enter) && !self.address.trim().is_empty() {
            self.find(ui);
        }
    }

    fn users_step(&mut self, ui: &mut Ui, width: f32) {
        let Some(found) = &self.found else { return };
        let users = found.users.clone();
        let client = found.client.clone();
        let server = found.info.server_name.clone().unwrap_or_default();
        Self::title(ui, "Who's watching?", &server);
        let count = users.len() + 1;
        let columns = ((width + 20.0) / 150.0).floor().max(1.0) as usize;
        let mut picked = None;
        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
            for line in 0..count.div_ceil(columns) {
                let here = (count - line * columns).min(columns);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    ui.add_space(((width - here as f32 * 150.0 + 20.0) / 2.0 - 20.0).max(0.0));
                    for i in line * columns..line * columns + here {
                        let user = users.get(i);
                        let name = user.map_or("Someone else", |u| u.name.as_str());
                        let (rect, response) = ui.allocate_exact_size(vec2(130.0, 160.0), Sense::click());
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                        let lift = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.14);
                        let face = Rect::from_center_size(rect.center_top() + vec2(0.0, 58.0), Vec2::splat(104.0 + 6.0 * lift));
                        match user {
                            Some(user) => avatar_circle(ui, self.images.as_ref(), &client, &user.id, &user.name, user.primary_image_tag.as_deref(), face),
                            None => {
                                ui.painter().circle_filled(face.center(), face.width() / 2.0, SURFACE);
                                ui.painter().text(face.center(), Align2::CENTER_CENTER, icon::PLUS, Weight::Line.font(34.0), DIM);
                            }
                        }
                        if lift > 0.0 {
                            ui.painter().circle_stroke(face.center(), face.width() / 2.0 + 3.0, egui::Stroke::new(2.0, white(lift)));
                        }
                        let galley = layout(ui, name, Weight::Medium, 15.0, white(0.7 + 0.3 * lift), 130.0, 1);
                        ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 124.0), galley, TEXT);
                        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            picked = Some(user.cloned());
                        }
                    }
                });
                ui.add_space(12.0);
            }
        });
        if self.signing.loading() {
            spinner(ui, pos2(ui.max_rect().center().x, ui.cursor().top() + 10.0), 14.0);
        }
        if let Some(user) = picked {
            self.password.clear();
            self.name = user.as_ref().map(|u| u.name.clone()).unwrap_or_default();
            if user.is_some_and(|u| u.has_password == Some(false)) {
                self.sign_in(ui);
            } else {
                self.notice = None;
                self.go(Step::Password);
            }
        }
    }

    fn password_step(&mut self, ui: &mut Ui, width: f32) {
        let server = self.found.as_ref().and_then(|f| f.info.server_name.clone()).unwrap_or_default();
        Self::title(ui, "Sign in", &server);
        let name = field(ui, &mut self.name, "User name", false, width);
        ui.add_space(10.0);
        let password = field(ui, &mut self.password, "Password", true, width);
        if std::mem::take(&mut self.focus) {
            if self.name.is_empty() { name.request_focus() } else { password.request_focus() }
        }
        ui.add_space(16.0);
        if self.signing.loading() {
            spinner(ui, pos2(ui.max_rect().center().x, ui.cursor().top() + 22.0), 14.0);
            ui.add_space(44.0);
            return;
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        if enter && name.lost_focus() && self.password.is_empty() {
            password.request_focus();
        } else if wide_button(ui, "Sign in", width) || (enter && (password.lost_focus() || name.lost_focus())) {
            self.sign_in(ui);
        }
        ui.add_space(24.0);
        if link(ui, "Use a code from another device", 14.5, DIM).clicked()
            && let Some(found) = &self.found
        {
            let client = found.client.clone();
            self.notice = None;
            self.quick = Loader::start(ui.ctx(), move || client.quick_connect_start());
        }
        ui.add_space(14.0);
        if link(ui, "Back", 14.5, DIM).clicked() {
            self.notice = None;
            let users = self.found.as_ref().is_some_and(|f| !f.users.is_empty());
            self.go(if users { Step::Users } else { Step::Server });
        }
    }

    fn code_step(&mut self, ui: &mut Ui) {
        Self::title(ui, "Enter this code", "In Jellyfin, where you are signed in already, open your user menu and choose Quick Connect.");
        let code = self.code.as_ref().map(|c| c.code.clone()).unwrap_or_default();
        let galley = layout(ui, &code, Weight::Bold, 60.0, TEXT, 420.0, 1);
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, TEXT);
        ui.add_space(34.0);
        if link(ui, "Use a password instead", 14.5, DIM).clicked() {
            self.code = None;
            self.go(Step::Password);
        }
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
                self.notice = Some("The code has expired. Ask for a new one.".into());
                self.go(Step::Password);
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

fn wide_button(ui: &mut Ui, text: &str, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 46.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() || response.has_focus(), 0.12);
    ui.painter().rect_filled(rect, 10.0, TEXT.gamma_multiply(1.0 - 0.14 * hover));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, Weight::Semibold.font(15.5), egui::Color32::BLACK);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
