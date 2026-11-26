//! Визуальный слой BLOKIROVKA: одна спокойная палитра и одна геометрия.
//!
//! Светлая и тёмная сторона выбираются из Windows (`AppsUseLightTheme`),
//! отдельных «тем» больше нет: приложение выглядит одинаково на всех экранах.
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

/// Геометрия приложения. Одна на все экраны — чтобы карточки, поля и кнопки
/// не «прыгали» при переходе между разделами.
#[derive(Clone, Copy)]
pub struct Shape {
    pub radius_card: u8,
    pub radius_control: u8,
    pub button_radius: u8,
    pub pad_x: i8,
    pub pad_y: i8,
    /// Толщина рамки карточки; 0 — без рамки.
    pub border: f32,
    pub shadow: egui::epaint::Shadow,
    pub control_h: f32,
    pub nav_h: f32,
    /// Поля рабочей области.
    pub content_pad_x: i8,
    pub content_pad_y: i8,
    /// Поля боковой панели.
    pub nav_pad_x: i8,
    pub nav_pad_y: i8,
    /// Высота строки заголовка окна.
    pub title_h: f32,
    /// Базовый шаг сетки между элементами.
    pub gap: f32,
    pub section_size: f32,
}

const SHAPE: Shape = Shape {
    radius_card: 12,
    radius_control: 8,
    button_radius: 8,
    pad_x: 16,
    pad_y: 14,
    border: 1.0,
    shadow: egui::epaint::Shadow {
        offset: [0, 0],
        blur: 0,
        spread: 0,
        color: Color32::TRANSPARENT,
    },
    control_h: 32.0,
    nav_h: 42.0,
    content_pad_x: 24,
    content_pad_y: 12,
    nav_pad_x: 10,
    nav_pad_y: 12,
    title_h: 44.0,
    gap: 8.0,
    section_size: 15.0,
};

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
    // 0x8E8E97 давал 4,4:1 на карточке — для подписей 11 px мало.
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
    // 0x868690 давал 3,6:1 на белом. Теперь 5:1.
    text_faint: Color32::from_rgb(0x68, 0x68, 0x6F),
    ok: Color32::from_rgb(0x0E, 0x7A, 0x0E),
    warn: Color32::from_rgb(0x8F, 0x5A, 0x00),
    danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
    hover: Color32::from_rgb(0xEF, 0xEF, 0xF4),
};

const ALL_PALETTES: [Palette; 2] = [DARK, LIGHT];

fn palette_for(light: bool) -> Palette {
    if light { LIGHT } else { DARK }
}

static PALETTE: OnceLock<RwLock<Palette>> = OnceLock::new();

fn palette_slot() -> &'static RwLock<Palette> {
    PALETTE.get_or_init(|| RwLock::new(palette_for(system_uses_light())))
}

pub fn palette() -> Palette {
    *palette_slot().read().unwrap_or_else(|e| e.into_inner())
}

/// Перечитать тему Windows. Возвращает `true`, если светлая/тёмная сторона
/// изменилась.
pub fn refresh_theme() -> bool {
    let light = system_uses_light();
    if palette().light == light {
        return false;
    }
    *palette_slot().write().unwrap_or_else(|e| e.into_inner()) = palette_for(light);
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

// ─────────────────────────────────────────── геометрия

pub fn shape() -> Shape {
    SHAPE
}

pub fn radius_card() -> u8 {
    shape().radius_card
}
pub fn radius_control() -> u8 {
    shape().radius_control
}
pub fn button_radius() -> u8 {
    shape().button_radius
}
pub fn control_height() -> f32 {
    shape().control_h
}
pub fn nav_height() -> f32 {
    shape().nav_h
}
pub fn card_border() -> f32 {
    shape().border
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
    let light = is_light();
    let fallback = if light {
        Color32::from_rgb(0x1F, 0x6F, 0xB2)
    } else {
        Color32::from_rgb(0x4C, 0x9A, 0xE0)
    };
    match read_system_accent() {
        Some(raw) if saturation(raw) >= 0.25 => {
            if light {
                for_light(raw)
            } else {
                for_dark(raw)
            }
        }
        _ => fallback,
    }
}

/// Цвет текста/иконок поверх акцентной заливки: берём тот, что даёт больший
/// контраст, а не «светлый/тёмный по ощущению».
pub fn on_accent() -> Color32 {
    let accent = accent();
    if contrast(accent, Color32::BLACK) >= contrast(accent, Color32::WHITE) {
        Color32::from_rgb(0x11, 0x11, 0x11)
    } else {
        Color32::WHITE
    }
}

/// Относительная яркость по WCAG.
pub fn relative_luminance(c: Color32) -> f32 {
    fn channel(value: u8) -> f32 {
        let v = value as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// Контраст двух цветов по WCAG (1…21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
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

/// Среднее начертание (500): подписи, которые должны быть чуть плотнее обычных.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(std::sync::Arc::from("medium")))
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    install_style(ctx);
}

/// Иконки: системный Segoe Fluent Icons (Windows 11) или Segoe MDL2 Assets
/// (Windows 10), а если их нет — встроенное подмножество Material Symbols.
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
    // Интерфейс — Inter (OFL, в assets/fonts): нейтральный шрифт в духе
    // Google Sans с кириллицей. Системный Segoe остаётся запасным, чтобы
    // редкие символы не рисовались квадратами. Иконки — отдельным шрифтом.
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.clear();
    fonts.families.clear();

    let regular = "inter";
    let medium = "inter-medium";
    let semibold = "inter-semibold";
    fonts.font_data.insert(
        regular.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        medium.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        semibold.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );

    // Запасной системный шрифт: Inter покрывает латиницу и кириллицу, но не
    // все служебные символы Windows.
    let fallback = read_system_font(&["segoeui.ttf"]).map(|bytes| {
        fonts.font_data.insert(
            "segoe".to_owned(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        "segoe".to_owned()
    });

    let body = fonts.families.entry(FontFamily::Proportional).or_default();
    body.push(regular.to_owned());
    body.push(medium.to_owned());
    if let Some(fallback) = &fallback {
        body.push(fallback.clone());
    }

    // Журнал: моноширинный системный шрифт, иначе — Inter.
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    let mono_name = read_system_font(&["CascadiaMono.ttf", "consola.ttf"]).map(|bytes| {
        fonts.font_data.insert(
            "mono".to_owned(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        "mono".to_owned()
    });
    if let Some(mono_name) = mono_name {
        mono.push(mono_name);
    }
    mono.push(regular.to_owned());

    // Отдельные семейства начертаний: `semibold()` и `medium()` в виджетах.
    let medium_family = FontFamily::Name(std::sync::Arc::from("medium"));
    let medium_list = fonts.families.entry(medium_family).or_default();
    medium_list.push(medium.to_owned());
    medium_list.push(regular.to_owned());

    let semibold_family = FontFamily::Name(std::sync::Arc::from("semibold"));
    let semibold_list = fonts.families.entry(semibold_family).or_default();
    semibold_list.push(semibold.to_owned());
    semibold_list.push(medium.to_owned());
    semibold_list.push(regular.to_owned());
    if let Some(fallback) = &fallback {
        semibold_list.push(fallback.clone());
    }

    // Иконки: отдельное семейство, чтобы буквы и глифы не смешивались.
    // Segoe Fluent Icons есть только в Windows 11; в Windows 10 её кодовые
    // точки неполные, поэтому там честно берём встроенный Material.
    let system_icons = read_system_font(&["SegoeIcons.ttf"]);
    let segoe = system_icons.is_some();
    let icon_bytes = system_icons.unwrap_or_else(|| include_bytes!("../assets/fonts/icons.ttf").to_vec());
    fonts.font_data.insert(
        "icons".to_owned(),
        std::sync::Arc::new(FontData::from_owned(icon_bytes)),
    );
    crate::ui::icons::set_segoe(segoe);
    fonts
        .families
        .entry(FontFamily::Name(std::sync::Arc::from("icons")))
        .or_default()
        .insert(0, "icons".to_owned());

    ctx.set_fonts(fonts);
}

pub fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let shape = shape();

    style.spacing.item_spacing = egui::vec2(shape.gap, shape.gap);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(24.0, shape.control_h);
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
    visuals.window_corner_radius = CornerRadius::same(radius_card());
    visuals.menu_corner_radius = CornerRadius::same(radius_card());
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
    w.noninteractive.corner_radius = CornerRadius::same(radius_card());

    w.inactive.bg_fill = card_hover();
    w.inactive.weak_bg_fill = card_hover();
    w.inactive.bg_stroke = Stroke::new(1.0_f32, stroke());
    w.inactive.fg_stroke = Stroke::new(1.0_f32, text());
    w.inactive.corner_radius = CornerRadius::same(radius_control());

    w.hovered.bg_fill = palette().hover;
    w.hovered.weak_bg_fill = palette().hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, stroke_strong());
    w.hovered.fg_stroke = Stroke::new(1.0_f32, text());
    w.hovered.corner_radius = CornerRadius::same(radius_control());

    w.active.bg_fill = accent.gamma_multiply(0.22);
    w.active.weak_bg_fill = accent.gamma_multiply(0.22);
    w.active.bg_stroke = Stroke::new(1.0_f32, accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, text());
    w.active.corner_radius = CornerRadius::same(radius_control());

    w.open.bg_fill = card_hover();
    w.open.weak_bg_fill = card_hover();
    w.open.bg_stroke = Stroke::new(1.0_f32, stroke_strong());
    w.open.fg_stroke = Stroke::new(1.0_f32, text());
    w.open.corner_radius = CornerRadius::same(radius_control());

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

    /// Текст на поверхностях должен читаться в обеих сторонах: 4,5:1 —
    /// минимум WCAG AA для мелких подписей. Тест ловит случайное «затемнение».
    #[test]
    fn text_contrast_is_readable() {
        for palette in ALL_PALETTES {
            for surface in [palette.bg, palette.bg_raised, palette.card] {
                for text in [palette.text, palette.text_dim, palette.text_faint] {
                    let ratio = contrast(text, surface);
                    assert!(
                        ratio >= 4.5,
                        "{}: текст {text:?} на поверхности {surface:?} — {ratio:.2}:1",
                        if palette.light { "светлая" } else { "тёмная" },
                    );
                }
            }
        }
    }

    /// Цвета состояния тоже используются как текст («ошибка», «работает»).
    #[test]
    fn state_colors_are_readable_on_cards() {
        for palette in ALL_PALETTES {
            for color in [palette.ok, palette.warn, palette.danger] {
                let ratio = contrast(color, palette.card);
                assert!(
                    ratio >= 4.5,
                    "{}: {color:?} на карточке — {ratio:.2}:1",
                    if palette.light { "светлая" } else { "тёмная" }
                );
            }
        }
    }
}
