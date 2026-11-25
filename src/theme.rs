//! Визуальный слой BLOKIROVKA — Fluent (Windows 11), тёмная и светлая темы.
//!
//! Тема берётся из Windows (`AppsUseLightTheme`). Все поверхности, текст и цвет
//! состояния — функции, а не константы: палитра выбирается один раз при старте.
//!
//! Правила для экранов:
//! * Поверхности нейтральные, без градиентов и свечений.
//! * Цвет кодирует состояние: акцент — действие/включено, зелёный — работает,
//!   жёлтый — внимание, красный — ошибка.
//! * Сетка отступов 4 px: 4 · 8 · 12 · 16 · 24.
//! * Скругления: карточка 12, контрол 8, пилюля 999.

use std::sync::{OnceLock, RwLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, TextStyle};

#[derive(Clone, Copy)]
pub struct Palette {
    pub light: bool,
    pub bg: Color32,
    pub bg_raised: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub field: Color32,
    pub stroke: Color32,
    pub stroke_strong: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub hover: Color32,
}

const DARK: Palette = Palette {
    light: false,
    bg: Color32::from_rgb(0x1A, 0x1A, 0x1E),
    bg_raised: Color32::from_rgb(0x20, 0x20, 0x24),
    card: Color32::from_rgb(0x27, 0x27, 0x2C),
    card_hover: Color32::from_rgb(0x2F, 0x2F, 0x35),
    field: Color32::from_rgb(0x1C, 0x1C, 0x20),
    stroke: Color32::from_rgb(0x36, 0x36, 0x3D),
    stroke_strong: Color32::from_rgb(0x4B, 0x4B, 0x54),
    text: Color32::from_rgb(0xF6, 0xF6, 0xF8),
    text_dim: Color32::from_rgb(0xC7, 0xC7, 0xCF),
    // Было 0x8E8E97 — на карточке это 4,4:1, для подписей 11 px мало.
    text_faint: Color32::from_rgb(0x9C, 0x9C, 0xA6),
    ok: Color32::from_rgb(0x62, 0xCA, 0x5B),
    warn: Color32::from_rgb(0xF0, 0xC0, 0x5C),
    danger: Color32::from_rgb(0xFF, 0x8E, 0x9B),
    hover: Color32::from_rgb(0x34, 0x34, 0x3B),
};

const LIGHT: Palette = Palette {
    light: true,
    bg: Color32::from_rgb(0xF3, 0xF3, 0xF6),
    bg_raised: Color32::from_rgb(0xEC, 0xEC, 0xF1),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF6, 0xF6, 0xFA),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    stroke: Color32::from_rgb(0xE2, 0xE2, 0xE8),
    stroke_strong: Color32::from_rgb(0xC9, 0xC9, 0xD2),
    text: Color32::from_rgb(0x1C, 0x1C, 0x20),
    text_dim: Color32::from_rgb(0x55, 0x55, 0x5E),
    // Было 0x868690 — 3,6:1 на белом. Теперь 5:1.
    text_faint: Color32::from_rgb(0x68, 0x68, 0x6F),
    ok: Color32::from_rgb(0x0E, 0x7A, 0x0E),
    warn: Color32::from_rgb(0x8F, 0x5A, 0x00),
    danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
    hover: Color32::from_rgb(0xEF, 0xEF, 0xF4),
};

static PALETTE: OnceLock<RwLock<Palette>> = OnceLock::new();

fn slot() -> &'static RwLock<Palette> {
    PALETTE.get_or_init(|| {
        let chosen = if system_uses_light() { LIGHT } else { DARK };
        RwLock::new(chosen)
    })
}

pub fn palette() -> Palette {
    *slot().read().unwrap_or_else(|e| e.into_inner())
}

/// Перечитать тему Windows. Возвращает `true`, если тема изменилась.
pub fn refresh_theme() -> bool {
    let light = system_uses_light();
    let mut guard = slot().write().unwrap_or_else(|e| e.into_inner());
    if guard.light == light {
        return false;
    }
    *guard = if light { LIGHT } else { DARK };
    drop(guard);
    // Акцент тоже зависит от темы: в светлой его нужно затемнить, в тёмной —
    // осветлить. Пересчитываем вместе с палитрой.
    *accent_slot().write().unwrap_or_else(|e| e.into_inner()) = compute_accent();
    true
}

pub fn is_light() -> bool {
    palette().light
}

pub fn bg() -> Color32 {
    palette().bg
}
pub fn bg_raised() -> Color32 {
    palette().bg_raised
}
pub fn card() -> Color32 {
    palette().card
}
pub fn card_hover() -> Color32 {
    palette().card_hover
}
pub fn field() -> Color32 {
    palette().field
}
pub fn stroke() -> Color32 {
    palette().stroke
}
pub fn stroke_strong() -> Color32 {
    palette().stroke_strong
}
pub fn text() -> Color32 {
    palette().text
}
pub fn text_dim() -> Color32 {
    palette().text_dim
}
pub fn text_faint() -> Color32 {
    palette().text_faint
}
pub fn ok() -> Color32 {
    palette().ok
}
pub fn warn() -> Color32 {
    palette().warn
}
pub fn danger() -> Color32 {
    palette().danger
}

/// Полупрозрачный слой поверх карточки: белый в тёмной теме, чёрный в светлой.
pub fn overlay(alpha: u8) -> Color32 {
    if is_light() {
        Color32::from_rgba_unmultiplied(0, 0, 0, alpha)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
    }
}

/// Мягкая акцентная подложка: одинаково читается в обеих темах.
pub fn accent_soft(alpha: u8) -> Color32 {
    accent().gamma_multiply(alpha as f32 / 255.0)
}

/// Мягкая подложка цвета состояния (для бейджей и баннеров).
pub fn tint(color: Color32, alpha: u8) -> Color32 {
    color.gamma_multiply(alpha as f32 / 255.0)
}

/// Переустановить стиль после смены системной темы.
pub fn reapply(ctx: &egui::Context) {
    install_style(ctx);
}

// ─────────────────────────────────────────── акцент

static ACCENT: OnceLock<RwLock<Color32>> = OnceLock::new();

fn accent_slot() -> &'static RwLock<Color32> {
    ACCENT.get_or_init(|| RwLock::new(compute_accent()))
}

/// Единственный акцент приложения. Берём цвет Windows, но только если он
/// действительно цветной: у нейтральной темы Windows акцент почти серый.
pub fn accent() -> Color32 {
    *accent_slot().read().unwrap_or_else(|e| e.into_inner())
}

fn compute_accent() -> Color32 {
    let fallback = if is_light() {
        Color32::from_rgb(0x1F, 0x6F, 0xB2)
    } else {
        Color32::from_rgb(0x4C, 0x9A, 0xE0)
    };
    match read_system_accent() {
        Some(raw) if saturation(raw) >= 0.25 => {
            if is_light() {
                for_light(raw)
            } else {
                for_dark(raw)
            }
        }
        _ => fallback,
    }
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

fn for_light(c: Color32) -> Color32 {
    if luminance(c) <= 150.0 {
        c
    } else {
        mix(c, Color32::BLACK, 0.35)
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

fn system_uses_light() -> bool {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok();
    key.and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme").ok())
        .map(|v| v != 0)
        .unwrap_or(false)
}

// ─────────────────────────────────────────── шрифты и стиль

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(std::sync::Arc::from("semibold")))
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    install_style(ctx);
}

/// Иконки Material Symbols Rounded (Apache 2.0).
///
/// В `assets/fonts/icons.ttf` лежит подмножество шрифта только с нужными
/// глифами — 19 КБ вместо 15 МБ полного набора. Кодовые точки — в `ui::icons`.
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(std::sync::Arc::from("icons")))
}

fn read_system_font(names: &[&str]) -> Option<Vec<u8>> {
    for name in names {
        let path = format!(r"C:\Windows\Fonts\{name}");
        if let Ok(bytes) = std::fs::read(&path) {
            return Some(bytes);
        }
    }
    None
}

fn install_fonts(ctx: &egui::Context) {
    // Встроенные шрифты egui (Hack, Ubuntu, NotoEmoji) не нужны: интерфейс
    // собирается на Segoe UI. Если системный шрифт почему-то не найден —
    // откатываемся на комплект egui, чтобы текст вообще был.
    let Some(regular) = read_system_font(&["SegUIVar.ttf", "segoeui.ttf"]) else {
        ctx.set_fonts(egui::FontDefinitions::default());
        return;
    };

    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.clear();
    fonts.families.clear();

    let regular_name = "segoe".to_owned();
    fonts
        .font_data
        .insert(regular_name.clone(), std::sync::Arc::new(FontData::from_owned(regular)));
    // Моноширинного шрифта в интерфейсе нет — тем же Segoe закрываем и его.
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push(regular_name.clone());
    }

    let semibold_family = FontFamily::Name(std::sync::Arc::from("semibold"));
    if let Some(bold) = read_system_font(&["seguisb.ttf", "segoeuib.ttf"]) {
        fonts.font_data.insert(
            "semibold".to_owned(),
            std::sync::Arc::new(FontData::from_owned(bold)),
        );
        fonts
            .families
            .entry(semibold_family)
            .or_default()
            .insert(0, "semibold".to_owned());
    } else {
        // Жирного начертания нет — пусть «полужирный» рисуется обычным.
        fonts
            .families
            .entry(semibold_family)
            .or_default()
            .push(regular_name.clone());
    }

    // Иконки: отдельное семейство, чтобы буквы и глифы не смешивались.
    fonts.font_data.insert(
        "icons".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/icons.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Name(std::sync::Arc::from("icons")))
        .or_default()
        .insert(0, "icons".to_owned());

    ctx.set_fonts(fonts);
}

pub fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.spacing.item_spacing = egui::vec2(gap_s(), gap_s());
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
    let mut visuals = if is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.override_text_color = Some(text());
    visuals.panel_fill = bg();
    visuals.window_fill = card();
    visuals.extreme_bg_color = field();
    visuals.faint_bg_color = card_hover();
    visuals.window_stroke = Stroke::new(1.0_f32, stroke());
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.selection.bg_fill = accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);
    visuals.hyperlink_color = accent;
    visuals.weak_text_color = Some(text_faint());
    visuals.error_fg_color = danger();
    visuals.warn_fg_color = warn();

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = card();
    w.noninteractive.weak_bg_fill = card();
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, stroke());
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, text_dim());
    w.noninteractive.corner_radius = CornerRadius::same(RADIUS_CARD);

    w.inactive.bg_fill = card_hover();
    w.inactive.weak_bg_fill = card_hover();
    w.inactive.bg_stroke = Stroke::new(1.0_f32, stroke());
    w.inactive.fg_stroke = Stroke::new(1.0_f32, text());
    w.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.hovered.bg_fill = palette().hover;
    w.hovered.weak_bg_fill = palette().hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, stroke_strong());
    w.hovered.fg_stroke = Stroke::new(1.0_f32, text());
    w.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.active.bg_fill = accent.gamma_multiply(0.22);
    w.active.weak_bg_fill = accent.gamma_multiply(0.22);
    w.active.bg_stroke = Stroke::new(1.0_f32, accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, text());
    w.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    w.open.bg_fill = card_hover();
    w.open.weak_bg_fill = card_hover();
    w.open.bg_stroke = Stroke::new(1.0_f32, stroke_strong());
    w.open.fg_stroke = Stroke::new(1.0_f32, text());
    w.open.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    style.visuals = visuals;
    ctx.set_style(style);
}

// ─────────────────────────────────────────── метрики

pub const RADIUS_CARD: u8 = 12;
pub const RADIUS_CONTROL: u8 = 8;
pub const RADIUS_PILL: u8 = 255;

pub const GAP_XS: f32 = 4.0;
pub const GAP_S: f32 = 8.0;
pub const GAP_M: f32 = 12.0;
pub const GAP_L: f32 = 16.0;
pub const GAP_XL: f32 = 24.0;

pub const TITLEBAR_H: f32 = 44.0;
pub const NAV_W: f32 = 220.0;
pub const NAV_W_COLLAPSED: f32 = 64.0;
pub const CARD_PAD_X: i8 = 16;
pub const CARD_PAD_Y: i8 = 14;

pub fn gap_s() -> f32 {
    GAP_S
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(value: u8) -> f32 {
        let v = value as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative(c: Color32) -> f32 {
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (relative(a), relative(b));
        let (hi, lo) = if x > y { (x, y) } else { (y, x) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Текст на поверхностях должен читаться в обеих темах: 4,5:1 — минимум
    /// WCAG AA для мелких подписей. Тест ловит случайное «затемнение» токена.
    #[test]
    fn text_contrast_is_readable_in_both_themes() {
        for palette in [DARK, LIGHT] {
            for surface in [palette.bg, palette.bg_raised, palette.card] {
                for text in [palette.text, palette.text_dim, palette.text_faint] {
                    let ratio = contrast(text, surface);
                    assert!(
                        ratio >= 4.5,
                        "{} на поверхности {:?}: {ratio:.2}:1",
                        if palette.light { "светлая" } else { "тёмная" },
                        surface
                    );
                }
            }
        }
    }

    /// Цвета состояния тоже используются как текст («ошибка», «работает»).
    #[test]
    fn state_colors_are_readable_on_cards() {
        for palette in [DARK, LIGHT] {
            for color in [palette.ok, palette.warn, palette.danger] {
                let ratio = contrast(color, palette.card);
                assert!(ratio >= 4.5, "{color:?} на карточке: {ratio:.2}:1");
            }
        }
    }
}
