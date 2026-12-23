//! Colours, type and spacing. One red, one white, one type family in three widths.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Galley, Stroke, Ui, Vec2,
    text::{LayoutJob, TextFormat, TextWrapping},
};

/// The colour of the hall. Everything is printed on it.
pub const BACKGROUND: Color32 = Color32::from_rgb(58, 13, 18);
/// Menus, panels and places where a picture is still missing: the same red with the light off.
pub const SURFACE: Color32 = Color32::from_rgb(34, 7, 10);
/// One step up from the hall, for what lies under the pointer.
pub const SURFACE_HIGH: Color32 = Color32::from_rgb(88, 27, 33);
/// White as paper is. Words, main buttons, whatever is switched on, how far something was watched.
pub const TEXT: Color32 = Color32::from_rgb(255, 246, 238);
pub const DIM: Color32 = Color32::from_rgb(219, 184, 177);
pub const FAINT: Color32 = Color32::from_rgb(178, 134, 129);
/// Words on paper.
pub const INK: Color32 = Color32::from_rgb(44, 8, 12);
pub const INK_DIM: Color32 = Color32::from_rgb(118, 74, 74);
/// There is no accent colour: switched on is paper.
pub const GLOW: Color32 = TEXT;
/// Nor one for trouble, which says so in words.
#[allow(dead_code)]
pub const RED: Color32 = TEXT;

/// Pictures have the corners they were shot with, and so has everything else.
pub const CARD_RADIUS: f32 = 0.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    /// Reading: Sofia Sans.
    Regular,
    /// The same, stronger: small labels.
    Medium,
    /// Naming: Sofia Sans Condensed. Navigation, buttons, headings, names of things.
    Semibold,
    /// Titles: Sofia Sans Extra Condensed. The one big thing on a page, from 34 points.
    Bold,
    /// Outlined icons. The text font has symbols of its own under the same numbers, so icons need their own family.
    Line,
    /// Filled icons.
    Icon,
}

impl Weight {
    pub fn font(self, size: f32) -> FontId {
        let family = match self {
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
    (width * 0.04).clamp(40.0, 80.0)
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("text", include_bytes!("../../assets/fonts/SofiaSans-Regular.ttf"));
    add("text-strong", include_bytes!("../../assets/fonts/SofiaSans-Medium.ttf"));
    add("condensed", include_bytes!("../../assets/fonts/SofiaSansCondensed-Bold.ttf"));
    add("poster", include_bytes!("../../assets/fonts/SofiaSansExtraCondensed-Black.ttf"));
    fonts.font_data.insert("phosphor-fill".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Fill.font_bytes())));

    fonts.font_data.insert("phosphor-line".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Bold.font_bytes())));

    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, name) in [("medium", "text-strong"), ("semibold", "condensed"), ("bold", "poster"), ("line", "phosphor-line"), ("icon", "phosphor-fill")] {
        let mut list = vec![name.to_owned()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    fonts.families.get_mut(&FontFamily::Proportional).expect("always there").insert(0, "text".into());
    let text = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(FontFamily::Monospace, text);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles = [
            (Small, Weight::Regular.font(14.0)),
            (Body, Weight::Regular.font(16.0)),
            (Button, Weight::Semibold.font(18.0)),
            (Heading, Weight::Semibold.font(26.0)),
            (Monospace, FontId::monospace(14.0)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
        style.spacing.menu_margin = egui::Margin::same(0);
        style.spacing.scroll = egui::style::ScrollStyle { dormant_handle_opacity: 0.0, dormant_background_opacity: 0.0, ..egui::style::ScrollStyle::floating() };
        style.interaction.selectable_labels = false;
        let v = &mut style.visuals;
        v.panel_fill = BACKGROUND;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::NONE;
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.popup_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = SURFACE;
        v.override_text_color = Some(TEXT);
        v.weak_text_color = Some(FAINT);
        v.selection.bg_fill = white(0.24);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = TEXT;
        for widget in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            widget.corner_radius = CornerRadius::ZERO;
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
    // Titles are stacked tight, paragraphs need air.
    format.line_height = Some(size * match weight {
        Weight::Bold => 0.92,
        Weight::Semibold => 1.16,
        _ => 1.42,
    });
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap = TextWrapping { max_width: width.max(10.0), max_rows: rows.max(1), break_anywhere: rows == 1, overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// A title as large as it can be in this width, in at most three lines, and never with a word cut in two.
pub fn headline(ui: &Ui, text: &str, color: Color32, width: f32, height: f32) -> Arc<Galley> {
    const SIZES: [f32; 9] = [112.0, 100.0, 88.0, 76.0, 66.0, 56.0, 48.0, 40.0, 34.0];
    for size in SIZES {
        let galley = layout(ui, text, Weight::Bold, size, color, width, 3);
        if !galley.elided && galley.size().x <= width && galley.size().y <= height {
            return galley;
        }
    }
    layout(ui, text, Weight::Bold, 34.0, color, width, 3)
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
