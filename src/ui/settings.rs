//! The few things worth choosing.

use eframe::egui::{self, OpenUrl, ScrollArea, Sense, Ui, pos2, vec2};

use super::player::key_table;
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

fn name_of<T: PartialEq + Copy>(list: &[(T, &'static str)], value: T) -> &'static str {
    list.iter().find(|(v, _)| *v == value).map_or("Custom", |(_, n)| n)
}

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
        glow(ui, cx);
        let output = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(NAV_HEIGHT + 20.0);
            let page = ui.available_width();
            let width = (page - margin(page) * 2.0).min(680.0);
            ui.horizontal_top(|ui| {
                ui.add_space((page - width) / 2.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    label(ui, "Settings", Weight::Bold, 34.0, TEXT, 1);
                    self.contents(ui, cx);
                });
            });
            ui.add_space(60.0);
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
        group(ui, "Playback", |ui| {
            let players = [(EngineChoice::Automatic, "VLC, then mpv"), (EngineChoice::VlcOnly, "Only VLC"), (EngineChoice::MpvOnly, "Only mpv")];
            line(ui, "Video player", "mpv takes over when VLC does not work.", |ui| {
                text_dropdown(ui, name_of(&players, s.engine), |ui| {
                    for (value, name) in players {
                        if choice(ui, name, s.engine == value) {
                            s.engine = value;
                        }
                    }
                });
            });
            line(ui, "Quality", "", |ui| {
                text_dropdown(ui, name_of(QUALITIES, s.max_bitrate), |ui| {
                    for (value, name) in QUALITIES {
                        if choice(ui, name, s.max_bitrate == *value) {
                            s.max_bitrate = *value;
                        }
                    }
                });
            });
            line(ui, "Use the graphics card", "Turn this off if the picture looks wrong.", |ui| {
                switch(ui, &mut s.hardware_decoding, "Use the graphics card");
            });
            line(ui, "Play the next episode", "", |ui| {
                switch(ui, &mut s.autoplay_next, "Play the next episode");
            });
            let skips = [(SkipMode::Ask, "Show a button"), (SkipMode::Always, "Skip by itself"), (SkipMode::Never, "Do nothing")];
            for (title, value) in [("Intros", &mut s.skip_intros), ("Credits", &mut s.skip_credits)] {
                line(ui, title, "", |ui| {
                    text_dropdown(ui, name_of(&skips, *value), |ui| {
                        for (mode, name) in skips {
                            if choice(ui, name, *value == mode) {
                                *value = mode;
                            }
                        }
                    });
                });
            }
            line(ui, "Skip back and forward by", "", |ui| {
                text_dropdown(ui, &format!("{} seconds", s.skip_seconds), |ui| {
                    for seconds in [5, 10, 15, 30] {
                        if choice(ui, &format!("{seconds} seconds"), s.skip_seconds == seconds) {
                            s.skip_seconds = seconds;
                        }
                    }
                });
            });
        });

        group(ui, "Sound and subtitles", |ui| {
            for (title, value) in [
                ("Spoken language", &mut s.audio_language),
                ("Subtitle language", &mut s.subtitle_language),
            ] {
                line(ui, title, "", |ui| {
                    let current = LANGUAGES.iter().find(|(code, _)| value.as_deref() == Some(*code)).map_or("As on the server", |(_, n)| n);
                    text_dropdown(ui, current, |ui| {
                        if choice(ui, "As on the server", value.is_none()) {
                            *value = None;
                        }
                        for (code, name) in LANGUAGES {
                            if choice(ui, name, value.as_deref() == Some(*code)) {
                                *value = Some((*code).into());
                            }
                        }
                    });
                });
            }
            let modes = [
                (SubtitleMode::Automatic, "When needed"),
                (SubtitleMode::Always, "Always"),
                (SubtitleMode::OnlyForced, "Only foreign parts"),
                (SubtitleMode::Off, "Off"),
            ];
            line(ui, "Show subtitles", "", |ui| {
                text_dropdown(ui, name_of(&modes, s.subtitle_mode), |ui| {
                    for (value, name) in modes {
                        if choice(ui, name, s.subtitle_mode == value) {
                            s.subtitle_mode = value;
                        }
                    }
                });
            });
            line(ui, "Subtitle size", "", |ui| {
                text_dropdown(ui, name_of(SUBTITLE_SIZES, s.subtitle_scale), |ui| {
                    for (value, name) in SUBTITLE_SIZES {
                        if choice(ui, name, s.subtitle_scale == *value) {
                            s.subtitle_scale = *value;
                        }
                    }
                });
            });
        });

        let mut check = false;
        group(ui, "Players on this computer", |ui| {
            match self.engines.get() {
                Some(engines) => {
                    for (kind, state) in engines.iter() {
                        let text = match state {
                            Ok(version) => format!("Ready, version {version}"),
                            Err(problem) => problem.clone(),
                        };
                        line(ui, kind.name(), &text, |ui| {
                            if state.is_err() && link(ui, "Download", 14.5, TEXT).clicked() {
                                ui.ctx().open_url(OpenUrl::new_tab(kind.website()));
                            }
                        });
                    }
                    check = engines.iter().any(|(_, s)| s.is_err());
                }
                None => line(ui, "Looking…", "", |_| {}),
            }
        });
        if check {
            ui.add_space(8.0);
            if link(ui, "Look again", 14.5, DIM).clicked() {
                self.refresh(cx);
            }
        }

        group(ui, "Keys while watching", |ui| {
            ui.add_space(14.0);
            let columns = if ui.available_width() > 560.0 { 2 } else { 1 };
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| key_table(ui, columns));
            ui.add_space(14.0);
        });

        let server = cx.settings.server.clone().unwrap_or_default();
        group(ui, "Account", |ui| {
            line(ui, &server.user_name, &format!("{}, {}", server.name, cx.client.host()), |ui| {
                if link(ui, "Sign out", 14.5, RED).clicked() {
                    cx.actions.push(Action::SignOut);
                }
            });
            line(ui, "Lumen", concat!("Version ", env!("CARGO_PKG_VERSION")), |ui| {
                if link(ui, "Open the log", 14.5, DIM).clicked() {
                    let path = config::log_file().display().to_string().replace('\\', "/");
                    ui.ctx().open_url(OpenUrl::new_tab(format!("file:///{}", path.trim_start_matches('/'))));
                }
            });
        });

    }
}

/// Lines that belong together, on one block.
fn group(ui: &mut Ui, title: &str, lines: impl FnOnce(&mut Ui)) {
    ui.add_space(28.0);
    ui.horizontal(|ui| {
        ui.add_space(INSET);
        label(ui, title, Weight::Semibold, 14.0, white(0.66), 1);
    });
    ui.add_space(8.0);
    egui::Frame::new().fill(white(0.08)).corner_radius(24.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        lines(ui);
    });
}

const INSET: f32 = 20.0;

fn line(ui: &mut Ui, title: &str, text: &str, control: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    let title = layout(ui, title, Weight::Regular, 15.0, TEXT, width - 250.0, 1);
    let bare = text.is_empty();
    let text = layout(ui, text, Weight::Regular, 13.0, DIM, width - 220.0, 4);
    let text_height = if bare { 0.0 } else { text.size().y };
    let height = (title.size().y + text_height + 24.0).max(54.0);
    let first = ui.cursor().top() <= ui.max_rect().top() + 1.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let rect = rect.shrink2(vec2(INSET, 0.0));
    if !first {
        ui.painter().hline(rect.left()..=rect.right() + INSET, rect.top(), egui::Stroke::new(1.0, white(0.07)));
    }
    let y = rect.center().y - (title.size().y + text_height) / 2.0;
    ui.painter().galley(pos2(rect.left(), y + title.size().y), text, DIM);
    ui.painter().galley(pos2(rect.left(), y), title, TEXT);
    at(ui, rect, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}
