//! Визуальный слой BLOKIROVKA — Fluent (Windows 11), тёмная тема.
//!
//! Правила, обязательные для всех новых экранов:
//! * Поверхности нейтральные, без цветных градиентов и «неоновых» свечений.
//! * Цвет кодирует **состояние**, а не подсистему: акцент — действие/включено,
//!   зелёный — работает, жёлтый — внимание, красный — ошибка.
//! * Акцент один — системный цвет Windows из персонализации.
//! * Сетка отступов 4 px: 4 · 8 · 12 · 16 · 24.
//! * Скругления: карточка 8, контрол 4, пилюля 999.

use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, TextStyle};

// ─────────────────────────────────────────── поверхности

pub const BG: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1B);
pub const BG_RAISED: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const CARD: Color32 = Color32::from_rgb(0x27, 0x27, 0x27);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x2E);
pub const FIELD: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x1F);
pub const STROKE: Color32 = Color32::from_rgb(0x35, 0x35, 0x35);
pub const STROKE_STRONG: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x4A);

// ─────────────────────────────────────────── текст

pub const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF5);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xC6, 0xC6, 0xC6);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x94, 0x94, 0x94);

// ─────────────────────────────────────────── состояние

pub const OK: Color32 = Color32::from_rgb(0x6C, 0xCB, 0x5F);
pub const AUTO: Color32 = OK;
pub const WARN: Color32 = Color32::from_rgb(0xF0, 0xC1, 0x5C);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x9A, 0xA4);

// ─────────────────────────────────────────── метрики

pub const RADIUS_CARD: u8 = 8;
pub const RADIUS_CONTROL: u8 = 4;
pub const RADIUS_PILL: u8 = 255;

pub const GAP_XS: f32 = 4.0;
pub const GAP_S: f32 = 8.0;
pub const GAP_M: f32 = 12.0;
pub const GAP_L: f32 = 16.0;
pub const GAP_XL: f32 = 24.0;

pub const TITLEBAR_H: f32 = 48.0;
pub const NAV_W: f32 = 212.0;
pub const CARD_PAD_X: i8 = 16;
pub const CARD_PAD_Y: i8 = 14;

static ACCENT: OnceLock<Color32> = OnceLock::new();

/// Единственный акцент приложения. Берём цвет Windows, но только если он
/// действительно цветной: у нейтральной темы Windows акцент почти серый,
/// и интерфейс становится безликим. Иначе — спокойный «пыльный» синий Fluent.
pub fn accent() -> Color32 {
    *ACCENT.get_or_init(|| {
        let fallback = Color32::from_rgb(0x3F, 0x86, 0xC9);
        match read_system_accent() {
            Some(raw) if saturation(raw) >= 0.25 => for_dark(raw),
            _ => fallback,
        }
    })
}

/// Цвет текста/иконок поверх акцентной заливки.
pub fn on_accent() -> Color32 {
    if luminance(accent()) > 140.0 {
        Color32::from_rgb(0x11, 0x11, 0x11)
    } else {
        Color32::WHITE
    }
}

pub fn luminance(c: Color32) -> f32 {
    0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32
}

pub fn saturation(c: Color32) -> f32 {
    let max = c.r().max(c.g()).max(c.b()) as f32;
    let min = c.r().min(c.g()).min(c.b()) as f32;
    if max <= 1.0 { 0.0 } else { (max - min) / max }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn for_dark(c: Color32) -> Color32 {
    if luminance(c) >= 140.0 {
        c
    } else {
        mix(c, Color32::WHITE, 0.45)
    }
}

fn read_system_accent() -> Option<Color32> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let dwm = hkcu
        .open_subkey(r"Software\Microsoft\Windows\DWM")
        .ok()?;
    let value: u32 = dwm.get_value("ColorizationColor").ok()?;
    let r = ((value >> 16) & 0xFF) as u8;
    let g = ((value >> 8) & 0xFF) as u8;
    let b = (value & 0xFF) as u8;
    if r == 0 && g == 0 && b == 0 {
        None
    } else {
        Some(Color32::from_rgb(r, g, b))
    }
}

// ─────────────────────────────────────────── шрифты и стиль

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("semibold")))
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    install_style(ctx);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // Segoe UI Variable — системный шрифт Windows 11, полная кириллица.
    let regular = ["SegUIVar.ttf", "segoeui.ttf"];
    for name in regular {
        let path = format!(r"C:\Windows\Fonts\{name}");
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        fonts
            .font_data
            .insert("segoe".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
        break;
    }

    let bold = ["seguisb.ttf", "segoeuib.ttf"];
    for name in bold {
        let path = format!(r"C:\Windows\Fonts\{name}");
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        fonts
            .font_data
            .insert("semibold".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Name(Arc::from("semibold")))
            .or_default()
            .insert(0, "semibold".to_owned());
        break;
    }

    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.spacing.item_spacing = egui::vec2(GAP_S, GAP_S);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(24.0, 32.0);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.indent = 16.0;
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.foreground_color = false;

    style.text_styles = [
        (TextStyle::Heading, semibold(24.0)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
    ]
    .into();

    let accent = accent();
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = FIELD;
    visuals.faint_bg_color = CARD_HOVER;
    visuals.window_stroke = Stroke::new(1.0_f32, STROKE);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.selection.bg_fill = accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);
    visuals.hyperlink_color = accent;
    visuals.weak_text_color = Some(TEXT_FAINT);
    visuals.error_fg_color = DANGER;
    visuals.warn_fg_color = WARN;

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = CARD;
    w.noninteractive.weak_bg_fill = CARD;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    w.noninteractive.corner_radius = CornerRadius::same(RADIUS_CARD);

    w.inactive.bg_fill = CARD_HOVER;
    w.inactive.weak_bg_fill = CARD_HOVER;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.hovered.bg_fill = Color32::from_rgb(0x33, 0x33, 0x33);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x33, 0x33, 0x33);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, STROKE_STRONG);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.active.bg_fill = accent.gamma_multiply(0.22);
    w.active.weak_bg_fill = accent.gamma_multiply(0.22);
    w.active.bg_stroke = Stroke::new(1.0_f32, accent);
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
