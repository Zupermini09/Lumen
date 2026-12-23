//! The few things worth choosing.

use eframe::egui::{self, OpenUrl, ScrollArea, Sense, Ui, pos2, vec2};

use super::player::{KEYS, key_table};
use super::theme::*;
use super::widgets::*;
use super::{Action, Cx, Page, loader::Loader};
use crate::config::{self, SkipMode, SubtitleMode};
use crate::player::{EngineChoice, EngineKind};

pub struct SettingsPage {
    engines: Loader<Vec<(EngineKind, Result<String, String>)>>,
}

const LANGUAGES: &[(&str, &str)] = &[
    ("eng", "English"),
    ("nor", "Norwegian"),
    ("swe", "Swedish"),
    ("dan", "Danish"),
    ("fin", "Finnish"),
    ("ice", "Icelandic"),
    ("ger", "German"),
    ("fre", "French"),
    ("spa", "Spanish"),
    ("ita", "Italian"),
    ("por", "Portuguese"),
    ("dut", "Dutch"),
    ("pol", "Polish"),
    ("cze", "Czech"),
    ("rus", "Russian"),
    ("jpn", "Japanese"),
    ("kor", "Korean"),
    ("chi", "Chinese"),
];

pub const QUALITIES: &[(Option<i64>, &str)] = &[
    (None, "Original"),
    (Some(40_000_000), "Very high, 40 Mbit/s"),
    (Some(20_000_000), "High, 20 Mbit/s"),
    (Some(10_000_000), "Good, 10 Mbit/s"),
    (Some(5_000_000), "Medium, 5 Mbit/s"),
    (Some(2_000_000), "Low, 2 Mbit/s"),
];

pub const SUBTITLE_SIZES: &[(f32, &str)] = &[(0.75, "Small"), (1.0, "Normal"), (1.3, "Large"), (1.6, "Very large")];

impl SettingsPage {
    pub fn new(cx: &mut Cx) -> Self {
        let mut page = Self { engines: Loader::default() };
        page.refresh(cx);
        page
    }
}

impl Page for SettingsPage {
    fn refresh(&mut self, cx: &mut Cx) {
        let (engines, scale) = (cx.engines.clone(), cx.settings.subtitle_scale);
        cx.reload(&mut self.engines, move |_| {
            Ok([EngineKind::Vlc, EngineKind::Mpv]
                .map(|kind| (kind, engines.get(kind, scale).map(|e| e.version()).map_err(|p| format!("{} {}", p.summary(kind), p.advice(kind)))))
                .into())
        });
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> f32 {
        let before = cx.settings.clone();
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(NAV_HEIGHT + 28.0);
            let side = margin(ui.available_width());
            let width = (ui.available_width() - side * 2.0).min(1080.0);
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    label(ui, "Settings", Weight::Bold, 66.0, TEXT, 1);
                    self.contents(ui, cx);
                });
            });
            ui.add_space(72.0);
        });
        if cx.settings != before {
            if cx.settings.subtitle_scale != before.subtitle_scale {
                cx.engines.reload();
            }
            cx.settings.save();
        }
        output.state.clamped_offset().y
    }
}

impl SettingsPage {
    fn contents(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let s = &mut cx.settings;
        group(ui, "Watching", |ui| {
            let yes = [(true, "On"), (false, "Off")];
            words(ui, "Next episode by itself", "", &yes, &mut s.autoplay_next);
            let skips = [(SkipMode::Ask, "Show a button"), (SkipMode::Always, "Skip by itself"), (SkipMode::Never, "Let it run")];
            words(ui, "Intros and recaps", "", &skips, &mut s.skip_intros);
            words(ui, "Credits", "", &skips, &mut s.skip_credits);
            words(ui, "Arrow keys skip", "", &[(5, "5 s"), (10, "10 s"), (15, "15 s"), (30, "30 s")], &mut s.skip_seconds);
        });

        group(ui, "Sound and subtitles", |ui| {
            language(ui, "Spoken language", &mut s.audio_language);
            language(ui, "Subtitle language", &mut s.subtitle_language);
            let modes = [
                (SubtitleMode::Automatic, "As on the server"),
                (SubtitleMode::Always, "Always"),
                (SubtitleMode::OnlyForced, "Only foreign parts"),
                (SubtitleMode::Off, "Off"),
            ];
            words(ui, "Show subtitles", "", &modes, &mut s.subtitle_mode);
            words(ui, "Subtitle size", "From the next video on.", SUBTITLE_SIZES, &mut s.subtitle_scale);
        });

        group(ui, "Picture", |ui| {
            let short: Vec<(Option<i64>, String)> = QUALITIES.iter().map(|(v, name)| (*v, v.map_or((*name).to_owned(), |v| (v / 1_000_000).to_string()))).collect();
            let short: Vec<(Option<i64>, &str)> = short.iter().map(|(v, name)| (*v, name.as_str())).collect();
            words(ui, "Quality", "Original is the file as it is. The numbers are Mbit/s, for slow connections: the server converts the video.", &short, &mut s.max_bitrate);
            words(ui, "Use the graphics card", "Turn it off if the picture looks wrong.", &[(true, "On"), (false, "Off")], &mut s.hardware_decoding);
            let players = [(EngineChoice::Automatic, "VLC, then mpv"), (EngineChoice::VlcOnly, "Only VLC"), (EngineChoice::MpvOnly, "Only mpv")];
            words(ui, "Video player", "mpv takes over when VLC does not work.", &players, &mut s.engine);
        });

        let mut again = false;
        group(ui, "On this computer", |ui| match self.engines.get() {
            Some(engines) => {
                for (kind, state) in engines.iter() {
                    match state {
                        Ok(version) => line(ui, kind.name(), "", |ui| fact(ui, &format!("Works, version {version}"))),
                        Err(problem) => line(ui, kind.name(), problem, |ui| {
                            if link(ui, "Website", 16.0, TEXT).on_hover_text(kind.website()).clicked() {
                                ui.ctx().open_url(OpenUrl::new_tab(kind.website()));
                            }
                            again |= link(ui, "Look again", 16.0, TEXT).clicked();
                        }),
                    }
                }
            }
            None => line(ui, "VLC and mpv", "", |ui| fact(ui, "Looking for them")),
        });
        if again {
            self.refresh(cx);
        }

        group(ui, "Keys in the player", |ui| {
            let columns = if ui.available_width() > 640.0 { 2 } else { 1 };
            // The table keeps a small margin of its own.
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), KEYS.len().div_ceil(columns) as f32 * 28.0), Sense::hover());
            at(ui, rect.translate(vec2(-16.0, 0.0)), |ui| key_table(ui, columns, 1.0));
        });

        let server = cx.settings.server.clone().unwrap_or_default();
        group(ui, "Account", |ui| {
            line(ui, "Signed in as", "", |ui| {
                fact(ui, &server.user_name);
                if link(ui, "Sign out", 16.0, TEXT).clicked() {
                    cx.actions.push(Action::SignOut);
                }
            });
            line(ui, "Server", "", |ui| {
                fact(ui, &server.name);
                fact(ui, cx.client.host());
            });
            line(ui, "Lumen", "", |ui| {
                fact(ui, concat!("Version ", env!("CARGO_PKG_VERSION")));
                if link(ui, "Open the log", 16.0, TEXT).clicked() {
                    let path = config::log_file().display().to_string().replace('\\', "/");
                    ui.ctx().open_url(OpenUrl::new_tab(format!("file:///{}", path.trim_start_matches('/'))));
                }
            });
        });
    }
}

const COLUMN: f32 = 236.0;
const INSET: f32 = 12.0;

/// Lines that belong together: their name on the left, or above them when there is no room.
fn group(ui: &mut Ui, title: &str, lines: impl FnOnce(&mut Ui)) {
    ui.add_space(44.0);
    let width = ui.available_width();
    if width < 860.0 {
        label(ui, title, Weight::Semibold, 26.0, TEXT, 1);
        ui.add_space(8.0);
        lines(ui);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui(vec2(COLUMN, 36.0), |ui| {
            ui.set_width(COLUMN);
            label(ui, title, Weight::Semibold, 26.0, TEXT, 1);
        });
        ui.vertical(|ui| {
            ui.set_width(width - COLUMN);
            lines(ui);
        });
    });
}

/// What is set, its choices beside it, and what one has to know below them.
fn line(ui: &mut Ui, title: &str, text: &str, choices: impl FnOnce(&mut Ui)) {
    const HEIGHT: f32 = 34.0;
    let width = ui.available_width();
    let beside = width > 560.0;
    let name = |ui: &mut Ui| {
        let galley = layout(ui, title, Weight::Medium, 16.0, TEXT, COLUMN - 16.0, 1);
        let (rect, response) = ui.allocate_exact_size(vec2(if beside { COLUMN - 16.0 } else { width }, HEIGHT), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
        ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, TEXT);
    };
    let body = |ui: &mut Ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            ui.spacing_mut().interact_size.y = HEIGHT;
            choices(ui);
        });
        if !text.is_empty() {
            // In line with the words above, which have some ground around them.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(INSET);
                label(ui, text, Weight::Regular, 14.5, DIM, 4);
            });
        }
    };
    if beside {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            name(ui);
            ui.vertical(|ui| {
                ui.set_width(width - COLUMN + 16.0);
                body(ui);
            });
        });
    } else {
        name(ui);
        body(ui);
    }
    ui.add_space(8.0);
}

/// All choices in sight, the current one on paper.
fn words<T: PartialEq + Copy>(ui: &mut Ui, title: &str, text: &str, choices: &[(T, &str)], value: &mut T) {
    line(ui, title, text, |ui| {
        for (choice, name) in choices {
            if toggle_word(ui, name, *value == *choice).clicked() {
                *value = *choice;
            }
        }
    });
}

fn language(ui: &mut Ui, title: &str, value: &mut Option<String>) {
    line(ui, title, "", |ui| {
        if toggle_word(ui, "As on the server", value.is_none()).clicked() {
            *value = None;
        }
        let current = LANGUAGES.iter().find(|(code, _)| value.as_deref() == Some(*code)).map(|(_, name)| *name);
        if let Some(name) = current {
            toggle_word(ui, name, true);
        }
        ui.add_space(12.0);
        text_dropdown(ui, if current.is_some() { "Another" } else { "Choose" }, |ui| {
            for (code, name) in LANGUAGES {
                if choice(ui, name, value.as_deref() == Some(*code)) {
                    *value = Some((*code).into());
                }
            }
        });
    });
}

/// Something to read, in line with the choices.
fn fact(ui: &mut Ui, text: &str) {
    let galley = layout(ui, text, Weight::Regular, 16.0, TEXT, 420.0, 1);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + INSET * 2.0, 34.0), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(pos2(rect.left() + INSET, rect.center().y - galley.size().y / 2.0), galley, TEXT);
}
