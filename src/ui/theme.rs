//! Colours, type and spacing. Neutral black and white; the pictures bring the colour.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Galley, Stroke, Ui, Vec2,
    text::{LayoutJob, TextFormat, TextWrapping},
};

pub const BACKGROUND: Color32 = Color32::from_rgb(12, 12, 13);
/// Menus, fields, quiet buttons.
pub const SURFACE: Color32 = Color32::from_rgb(28, 28, 30);
pub const SURFACE_HIGH: Color32 = Color32::from_rgb(44, 44, 47);
pub const TEXT: Color32 = Color32::from_rgb(245, 245, 246);
pub const DIM: Color32 = Color32::from_rgb(168, 168, 173);
pub const FAINT: Color32 = Color32::from_rgb(112, 112, 118);
/// Lamp light. Only for how far something has been watched, and for what is switched on.
pub const GLOW: Color32 = Color32::from_rgb(255, 189, 89);
pub const RED: Color32 = Color32::from_rgb(255, 120, 108);

pub const CARD_RADIUS: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
    /// Outlined icons. The text font has symbols of its own under the same numbers, so icons need their own family.
    Line,
    /// Filled icons.
    Icon,
}

impl Weight {
    pub fn font(self, size: f32) -> FontId {
        let family = match self {
            // Drawn for large sizes: finer joints, tighter spacing.
            Weight::Semibold if size >= 20.0 => FontFamily::Name("display".into()),
            Weight::Regular => FontFamily::Proportional,
            Weight::Medium => FontFamily::Name("medium".into()),
            Weight::Semibold => FontFamily::Name("semibold".into()),
            Weight::Bold => FontFamily::Name("bold".into()),
            Weight::Line => FontFamily::Name("line".into()),
            Weight::Icon => FontFamily::Name("icon".into()),
        };
        FontId::new(size, family)
    }
}

/// White or black with some transparency.
pub fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Space left and right of the page.
pub fn margin(width: f32) -> f32 {
    (width * 0.04).clamp(24.0, 72.0)
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", include_bytes!("../../assets/fonts/Inter-Regular.otf"));
    add("inter-medium", include_bytes!("../../assets/fonts/Inter-Medium.otf"));
    add("inter-semibold", include_bytes!("../../assets/fonts/Inter-SemiBold.otf"));
    add("display-semibold", include_bytes!("../../assets/fonts/InterDisplay-SemiBold.ttf"));
    add("display-bold", include_bytes!("../../assets/fonts/InterDisplay-Bold.ttf"));
    fonts.font_data.insert("phosphor-fill".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Fill.font_bytes())));

    fonts.font_data.insert("phosphor-line".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Regular.font_bytes())));

    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, name) in [("medium", "inter-medium"), ("semibold", "inter-semibold"), ("display", "display-semibold"), ("bold", "display-bold"), ("line", "phosphor-line"), ("icon", "phosphor-fill")] {
        let mut list = vec![name.to_owned()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    fonts.families.get_mut(&FontFamily::Proportional).expect("always there").insert(0, "inter".into());
    let text = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(FontFamily::Monospace, text);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles = [
            (Small, Weight::Regular.font(12.0)),
            (Body, Weight::Regular.font(14.5)),
            (Button, Weight::Medium.font(14.0)),
            (Heading, Weight::Semibold.font(22.0)),
            (Monospace, FontId::monospace(12.5)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.scroll = egui::style::ScrollStyle { dormant_handle_opacity: 0.0, dormant_background_opacity: 0.0, ..egui::style::ScrollStyle::floating() };
        style.interaction.selectable_labels = false;
        let v = &mut style.visuals;
        v.panel_fill = BACKGROUND;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, white(0.08));
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(12);
        v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: black(0.55) };
        v.extreme_bg_color = SURFACE;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = white(0.24);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = TEXT;
        for widget in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            widget.corner_radius = CornerRadius::same(8);
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, white(0.08));
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.inactive.bg_fill = SURFACE_HIGH;
        v.widgets.hovered.weak_bg_fill = white(0.10);
        v.widgets.hovered.bg_fill = white(0.16);
        v.widgets.active.weak_bg_fill = white(0.16);
        v.widgets.active.bg_fill = white(0.22);
        v.widgets.open.weak_bg_fill = white(0.10);
    });
}

/// Lays text out in at most `rows` lines, with "…" when it does not fit.
pub fn layout(ui: &Ui, text: &str, weight: Weight, size: f32, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut format = TextFormat::simple(weight.font(size), color);
    // Large type looks better set tight; paragraphs need air.
    format.extra_letter_spacing = if size >= 26.0 { -size * 0.006 } else { 0.0 };
    format.line_height = Some(size * if size >= 26.0 { 1.12 } else { 1.45 });
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap = TextWrapping { max_width: width.max(10.0), max_rows: rows.max(1), break_anywhere: rows == 1, overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Like `layout`, with every line centred. Paint it at the middle of the column.
pub fn layout_centered(ui: &Ui, text: &str, weight: Weight, size: f32, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = (*layout(ui, text, weight, size, color, width, rows).job).clone();
    job.halign = egui::Align::Center;
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Adds text to the page as a normal widget.
pub fn label(ui: &mut Ui, text: &str, weight: Weight, size: f32, color: Color32, rows: usize) -> egui::Response {
    let galley = layout(ui, text, weight, size, color, ui.available_width(), rows);
    let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(rect.min, galley, color);
    response
}
