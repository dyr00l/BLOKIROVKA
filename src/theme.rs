//! Визуальный слой BLOKIROVKA: почти чёрная сцена, крупная типографика и
//! один мягкий акцент.
//!
//! Ориентир - студийные сайты (mowa.studio, Cheese AI): тонкие линии, много
//! воздуха, большие числа, спокойный лавандово-синий акцент.
//!
//! Правила для экранов:
//! * Поверхности почти чёрные (в светлой теме - бумажные), без градиентов.
//! * Линии - волосяные: 1 px и почти прозрачные. Рамка не должна «кричать».
//! * Акцент один: лавандово-синий. Он означает действие или включённое
//!   состояние, и больше ничего.
//! * Цвет состояния: зелёный - работает, жёлтый - внимание, красный - ошибка.
//! * Сетка отступов 4 px: 4 · 8 · 12 · 16 · 24 · 32.
//! * Скругления: карточка 20, контрол 12, кнопка и пилюля - 999.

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
    pub accent: Color32,
}

/// Геометрия приложения. Одна на все экраны - чтобы карточки, поля и кнопки
/// не «прыгали» при переходе между разделами.
#[derive(Clone, Copy)]
pub struct Shape {
    pub radius_card: u8,
    pub radius_control: u8,
    pub button_radius: u8,
    pub pad_x: i8,
    pub pad_y: i8,
    /// Толщина рамки карточки; 0 - без рамки.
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
    radius_card: 20,
    radius_control: 12,
    button_radius: 255,
    pad_x: 20,
    pad_y: 18,
    border: 0.0,
    shadow: egui::epaint::Shadow {
        offset: [0, 0],
        blur: 0,
        spread: 0,
        color: Color32::TRANSPARENT,
    },
    control_h: 38.0,
    nav_h: 42.0,
    content_pad_x: 32,
    content_pad_y: 24,
    nav_pad_x: 9,
    nav_pad_y: 16,
    title_h: 38.0,
    gap: 10.0,
    section_size: 16.0,
};

const DARK: Palette = Palette {
    light: false,
    bg: Color32::from_rgb(0x08, 0x09, 0x0C),
    bg_raised: Color32::from_rgb(0x0C, 0x0E, 0x12),
    card: Color32::from_rgb(0x10, 0x12, 0x17),
    card_hover: Color32::from_rgb(0x16, 0x19, 0x20),
    field: Color32::from_rgb(0x0B, 0x0D, 0x11),
    // Волосяные линии: на почти чёрном они читаются как свет, а не как рамка.
    stroke: Color32::from_rgb(0x1D, 0x21, 0x28),
    stroke_strong: Color32::from_rgb(0x2E, 0x34, 0x3F),
    text: Color32::from_rgb(0xF2, 0xF4, 0xF8),
    text_dim: Color32::from_rgb(0xC6, 0xCC, 0xD8),
    text_faint: Color32::from_rgb(0x8C, 0x93, 0xA2),
    ok: Color32::from_rgb(0x74, 0xD6, 0x96),
    warn: Color32::from_rgb(0xEC, 0xC5, 0x66),
    danger: Color32::from_rgb(0xFF, 0x92, 0x9F),
    hover: Color32::from_rgb(0x1A, 0x1E, 0x25),
    accent: Color32::from_rgb(0x74, 0xD6, 0x96),
};

const LIGHT: Palette = Palette {
    light: true,
    bg: Color32::from_rgb(0xF3, 0xF4, 0xF7),
    bg_raised: Color32::from_rgb(0xEC, 0xEE, 0xF3),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF7, 0xF8, 0xFB),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    stroke: Color32::from_rgb(0xE3, 0xE6, 0xED),
    stroke_strong: Color32::from_rgb(0xC9, 0xCE, 0xD9),
    text: Color32::from_rgb(0x14, 0x16, 0x1B),
    text_dim: Color32::from_rgb(0x46, 0x4C, 0x57),
    text_faint: Color32::from_rgb(0x63, 0x6A, 0x78),
    ok: Color32::from_rgb(0x14, 0x74, 0x3B),
    warn: Color32::from_rgb(0x86, 0x57, 0x00),
    danger: Color32::from_rgb(0xC0, 0x28, 0x38),
    hover: Color32::from_rgb(0xEE, 0xF0, 0xF5),
    accent: Color32::from_rgb(0x14, 0x74, 0x3B),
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

/// Единственный акцент приложения - лавандово-синий. Он не зависит от темы
/// Windows: случайный системный цвет (оранжевый, зелёный) разрушал бы
/// композицию, а бренд должен узнаваться на любой машине.
pub fn accent() -> Color32 {
    palette().accent
}

/// Цвет текста/иконок поверх акцентной заливки: берём тот, что даёт больший
/// контраст, а не «светлый/тёмный по ощущению».
pub fn on_accent() -> Color32 {
    let accent = accent();
    if contrast(accent, Color32::BLACK) >= contrast(accent, Color32::WHITE) {
        Color32::from_rgb(0x0A, 0x0B, 0x10)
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

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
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

/// Крупный заголовок. Отдельная функция, чтобы все экраны брали один кегль
/// и не изобретали свой: 34 px - заголовок экрана, 52 px - герой «Обзора».
pub fn display(size: f32) -> FontId {
    semibold(size)
}

/// Подпись над заголовком: мелкие прописные с разрядкой вручную.
pub fn eyebrow(size: f32) -> FontId {
    medium(size)
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    install_style(ctx);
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
    // Интерфейс - Inter (OFL, в assets/fonts): нейтральный шрифт в духе
    // Google Sans с кириллицей. Системный Segoe остаётся запасным, чтобы
    // редкие символы не рисовались квадратами.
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

    // Цветные смайлики в названиях серверов рисуются векторно (egui не умеет COLR/CPAL
    // из seguiemj.ttf и рендерит их монохромными контурами).
    let emoji: Option<String> = None;

    let body = fonts.families.entry(FontFamily::Proportional).or_default();
    body.push(regular.to_owned());
    body.push(medium.to_owned());
    if let Some(fallback) = &fallback {
        body.push(fallback.clone());
    }
    if let Some(emoji) = &emoji {
        body.push(emoji.clone());
    }

    // Журнал: моноширинный системный шрифт (consola меньше CascadiaMono по ОЗУ), иначе - Inter.
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    let mono_name = read_system_font(&["consola.ttf", "lucon.ttf"]).map(|bytes| {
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
    if let Some(emoji) = &emoji {
        mono.push(emoji.clone());
    }

    // Отдельные семейства начертаний: `semibold()` и `medium()` в виджетах.
    // Запасные шрифты нужны и в medium/semibold: имена серверов набраны ими,
    // иначе эмодзи в них рисовались квадратами и знаками вопроса.
    let extra: Vec<String> = [fallback, emoji].into_iter().flatten().collect();
    let medium_family = FontFamily::Name(std::sync::Arc::from("medium"));
    let medium_list = fonts.families.entry(medium_family).or_default();
    medium_list.push(medium.to_owned());
    medium_list.push(regular.to_owned());
    medium_list.extend(extra.iter().cloned());

    let semibold_family = FontFamily::Name(std::sync::Arc::from("semibold"));
    let semibold_list = fonts.families.entry(semibold_family).or_default();
    semibold_list.push(semibold.to_owned());
    semibold_list.push(medium.to_owned());
    semibold_list.push(regular.to_owned());
    semibold_list.extend(extra.iter().cloned());

    // Иконки - Lucide (ISC, assets/fonts). Шрифт вшит в бинарник, поэтому
    // рисунок не зависит от установленных в Windows иконочных шрифтов.
    fonts.font_data.insert(
        "lucide".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Lucide.ttf"
        ))),
    );
    let icons_family = FontFamily::Name(std::sync::Arc::from("icons"));
    let icons = fonts.families.entry(icons_family).or_default();
    icons.push("lucide".to_owned());
    // Запасной Inter нужен для двух вещей: egui ищет в каждом семействе
    // символ-заменитель (в Lucide его нет), а неизвестный код иконки иначе
    // рисовался бы пустым прямоугольником.
    icons.push(regular.to_owned());

    ctx.set_fonts(fonts);
}

pub fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let shape = shape();

    style.spacing.item_spacing = egui::vec2(shape.gap, shape.gap);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size = egui::vec2(24.0, shape.control_h);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.indent = 16.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.handle_min_length = 28.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.foreground_color = false;
    style.spacing.scroll.dormant_background_opacity = 0.0;
    style.spacing.scroll.active_background_opacity = 0.08;
    style.spacing.scroll.dormant_handle_opacity = 0.22;
    style.spacing.scroll.active_handle_opacity = 0.48;

    style.text_styles = [
        (TextStyle::Heading, semibold(34.0)),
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
    visuals.selection.bg_fill = accent.gamma_multiply(0.30);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);
    visuals.hyperlink_color = accent;
    // Подсказки полей (hint) заметно бледнее основного текста: иначе
    // «Поиск» и плейсхолдеры читались ярче введённого текста.
    visuals.weak_text_color = Some(text_faint().gamma_multiply(0.72));
    visuals.error_fg_color = danger();
    visuals.warn_fg_color = warn();
    visuals.slider_trailing_fill = true;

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

    w.active.bg_fill = accent.gamma_multiply(0.20);
    w.active.weak_bg_fill = accent.gamma_multiply(0.20);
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

pub const RADIUS_CARD: u8 = 20;
pub const RADIUS_CONTROL: u8 = 12;
pub const RADIUS_PILL: u8 = 255;

pub const GAP_XS: f32 = 4.0;
pub const GAP_S: f32 = 8.0;
pub const GAP_M: f32 = 12.0;
pub const GAP_L: f32 = 16.0;
pub const GAP_XL: f32 = 24.0;
pub const GAP_XXL: f32 = 32.0;

pub const TITLEBAR_H: f32 = 52.0;
pub const NAV_W: f32 = 144.0;
pub const NAV_W_COLLAPSED: f32 = 56.0;
pub const CARD_PAD_X: i8 = 20;
pub const CARD_PAD_Y: i8 = 18;

pub fn gap_s() -> f32 {
    GAP_S
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Текст на поверхностях должен читаться в обеих сторонах: 4,5:1 -
    /// минимум WCAG AA для мелких подписей. Тест ловит случайное «затемнение».
    #[test]
    fn text_contrast_is_readable() {
        for palette in ALL_PALETTES {
            for surface in [palette.bg, palette.bg_raised, palette.card] {
                for text in [palette.text, palette.text_dim, palette.text_faint] {
                    let ratio = contrast(text, surface);
                    assert!(
                        ratio >= 4.5,
                        "{}: текст {text:?} на поверхности {surface:?} - {ratio:.2}:1",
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
                    "{}: {color:?} на карточке - {ratio:.2}:1",
                    if palette.light { "светлая" } else { "тёмная" }
                );
            }
        }
    }

    /// Акцент - это текст на кнопках и активных пунктах: он обязан читаться
    /// на фоне, а подпись на заливке - на самом акценте.
    #[test]
    fn accent_is_readable() {
        for palette in ALL_PALETTES {
            let ratio = contrast(palette.accent, palette.bg);
            assert!(
                ratio >= 4.5,
                "{}: акцент на фоне - {ratio:.2}:1",
                if palette.light { "светлая" } else { "тёмная" }
            );
            let on = if contrast(palette.accent, Color32::BLACK)
                >= contrast(palette.accent, Color32::WHITE)
            {
                Color32::from_rgb(0x0A, 0x0B, 0x10)
            } else {
                Color32::WHITE
            };
            let ratio = contrast(on, palette.accent);
            assert!(
                ratio >= 4.5,
                "{}: подпись на акценте - {ratio:.2}:1",
                if palette.light { "светлая" } else { "тёмная" }
            );
        }
    }
}
