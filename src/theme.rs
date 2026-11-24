//! Тема BLOKIROVKA: тёмная, спокойная, с акцентами по подсистемам.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x07, 0x09, 0x0D);
pub const BG_RAISED: Color32 = Color32::from_rgb(0x0C, 0x10, 0x17);
pub const CARD: Color32 = Color32::from_rgb(0x10, 0x15, 0x1E);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x14, 0x1B, 0x26);
pub const STROKE: Color32 = Color32::from_rgb(0x1A, 0x23, 0x30);
pub const STROKE_STRONG: Color32 = Color32::from_rgb(0x2A, 0x36, 0x48);
pub const TEXT: Color32 = Color32::from_rgb(0xE9, 0xEF, 0xF8);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8A, 0x98, 0xAC);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x5B, 0x68, 0x79);
pub const VPN: Color32 = Color32::from_rgb(0x4C, 0x8D, 0xFF);
pub const DPI: Color32 = Color32::from_rgb(0xA0, 0x6B, 0xFF);
pub const TG: Color32 = Color32::from_rgb(0x2B, 0xC4, 0xE8);
pub const AUTO: Color32 = Color32::from_rgb(0x47, 0xE0, 0xA0);
pub const WARN: Color32 = Color32::from_rgb(0xF5, 0xB5, 0x44);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);

pub const RADIUS_CARD: u8 = 18;
pub const RADIUS_CONTROL: u8 = 12;

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("semibold")))
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    install_style(ctx);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let candidates: [(&str, &str); 3] = [
        ("segoe", r"C:\Windows\Fonts\segoeui.ttf"),
        ("segoe-semibold", r"C:\Windows\Fonts\seguisb.ttf"),
        ("segoe-semibold-alt", r"C:\Windows\Fonts\segoeuib.ttf"),
    ];
    let mut loaded_semibold = false;
    for (name, path) in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
        let family = if name == "segoe" {
            FontFamily::Proportional
        } else {
            if loaded_semibold {
                continue;
            }
            loaded_semibold = true;
            FontFamily::Name(Arc::from("semibold"))
        };
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, name.to_owned());
    }

    if !loaded_semibold {
        fonts
            .families
            .entry(FontFamily::Name(Arc::from("semibold")))
            .or_default()
            .insert(0, "Ubuntu-Light".to_owned());
    }

    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size = egui::vec2(24.0, 34.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.foreground_color = false;

    style.text_styles = [
        (TextStyle::Heading, semibold(26.0)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
    ]
    .into();

    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(0x08, 0x0B, 0x11);
    visuals.faint_bg_color = CARD_HOVER;
    visuals.window_stroke = Stroke::new(1.0_f32, STROKE);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.selection.bg_fill = VPN.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, VPN);
    visuals.hyperlink_color = VPN;
    visuals.weak_text_color = Some(TEXT_FAINT);

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = CARD;
    w.noninteractive.weak_bg_fill = CARD;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    w.noninteractive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.inactive.bg_fill = CARD_HOVER;
    w.inactive.weak_bg_fill = CARD_HOVER;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.hovered.bg_fill = Color32::from_rgb(0x1A, 0x23, 0x30);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x1A, 0x23, 0x30);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, STROKE_STRONG);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.active.bg_fill = VPN.gamma_multiply(0.25);
    w.active.weak_bg_fill = VPN.gamma_multiply(0.25);
    w.active.bg_stroke = Stroke::new(1.0_f32, VPN);
    w.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.open.bg_fill = CARD_HOVER;
    w.open.weak_bg_fill = CARD_HOVER;
    w.open.bg_stroke = Stroke::new(1.0_f32, STROKE_STRONG);
    w.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.open.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    style.visuals = visuals;
    ctx.set_style(style);
}
