//! Тёмно-красная тема оформления RadApp.

use eframe::egui::{self, Color32, Stroke};

/// Красно-оранжевый акцент.
pub const ACCENT: Color32 = Color32::from_rgb(238, 84, 62);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(124, 40, 31);
pub const CARD: Color32 = Color32::from_rgb(31, 29, 36);
pub const TEXT_DIM: Color32 = Color32::from_rgb(162, 158, 168);
pub const OK_GREEN: Color32 = Color32::from_rgb(126, 200, 121);
pub const WARN: Color32 = Color32::from_rgb(242, 184, 66);
pub const ERR: Color32 = Color32::from_rgb(255, 100, 86);

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(21, 20, 25);
    v.extreme_bg_color = Color32::from_rgb(13, 12, 16);
    v.faint_bg_color = CARD;
    v.code_bg_color = Color32::from_rgb(13, 12, 16);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERR;
    v.selection.bg_fill = ACCENT_DIM;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    v.widgets.noninteractive.fg_stroke.color = TEXT_DIM;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(46, 44, 52));
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(38, 36, 45);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(54, 51, 61));
    v.widgets.inactive.fg_stroke.color = Color32::from_rgb(228, 226, 233);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(64, 37, 33);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.hovered.fg_stroke.color = Color32::WHITE;
    v.widgets.active.weak_bg_fill = ACCENT_DIM;
    v.widgets.active.bg_fill = ACCENT;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke.color = Color32::from_rgb(26, 20, 18);
    v.widgets.open.weak_bg_fill = ACCENT_DIM;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_DIM);

    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(24.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(14.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(13.0, egui::FontFamily::Monospace),
    );

    ctx.set_style(style);
}
