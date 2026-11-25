//! Визуальный слой BLOKIROVKA: четыре стиля оформления, тёмная и светлая сторона.
//!
//! Стиль выбирается в настройках (`ThemeStyle`), а светлая/тёмная сторона —
//! из Windows (`AppsUseLightTheme`). Все поверхности, текст и цвет состояния —
//! функции, а не константы: палитра выбирается один раз при старте и при смене.
//!
//! Правила для экранов:
//! * Поверхности нейтральные, без градиентов и свечений.
//! * Цвет кодирует состояние: акцент — действие/включено, зелёный — работает,
//!   жёлтый — внимание, красный — ошибка.
//! * Сетка отступов 4 px: 4 · 8 · 12 · 16 · 24.
//! * Скругления: карточка 12, контрол 8, пилюля 999.

use std::sync::{OnceLock, RwLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, TextStyle};

use crate::core::config::ThemeStyle;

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

/// Как выглядит выбранный пункт навигации.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavMark {
    /// Спокойная заливка без полоски (Стандартная).
    Tint,
    /// Спокойная заливка + акцентная полоска слева (Fluent).
    Bar,
    /// Заливка + короткий акцентный индикатор снизу (Fluent).
    Underline,
    /// Овальная акцентная подложка (Material).
    Pill,
    /// Сплошная акцентная заливка, текст цветом on_accent (Apple).
    Solid,
    /// Прозрачная стеклянная подложка с бликом (Liquid Glass).
    Glass,
}

/// Форма вкладок.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabsKind {
    /// Контейнер с «карточкой» активной вкладки.
    Segmented,
    /// Подчёркивание активной вкладки (Fluent).
    Underline,
    /// Овальная подложка активной вкладки (Material).
    Pill,
}

/// Форма переключателя.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SwitchKind {
    /// Дорожка 40×22, круглый бегунок (Windows).
    Windows,
    /// Дорожка 52×32, крупный бегунок (Material 3).
    Material,
    /// Дорожка 46×28, бегунок с тенью (iOS).
    Ios,
}

/// Геометрия стиля: не только цвет, но и форма, отступы, тени, вид навигации.
///
/// Именно это делает Fluent, Material и Apple разными приложениями, а не
/// перекрашенной копией: у Material овальные кнопки и крупные карточки, у
/// Apple сплошная акцентная навигация и компактные контролы, у Fluent —
/// подчёркнутые вкладки и строгие радиусы 4–8 px.
#[derive(Clone, Copy)]
pub struct Shape {
    pub radius_card: u8,
    pub radius_control: u8,
    /// Радиус кнопок: у Fluent 4, у Material и Apple — капсула.
    pub button_radius: u8,
    /// Стеклянные слои (Apple HIG Liquid Glass).
    pub glass: bool,
    pub pad_x: i8,
    pub pad_y: i8,
    /// Толщина рамки карточки; 0 — без рамки (Material/Apple).
    pub border: f32,
    pub shadow: egui::epaint::Shadow,
    pub nav: NavMark,
    pub tabs: TabsKind,
    pub switch: SwitchKind,
    pub control_h: f32,
    pub nav_h: f32,
    /// Поля рабочей области: у Material интерфейс просторнее, у Apple — плотнее.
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
    /// Заголовки разделов средним начертанием (Material/Fluent).
    pub section_medium: bool,
    /// Заголовок окна по центру (Apple).
    pub title_centered: bool,
}

const SHAPE_STANDARD: Shape = Shape {
    radius_card: 12,
    radius_control: 8,
    button_radius: 8,
    glass: false,
    pad_x: 16,
    pad_y: 14,
    border: 1.0,
    shadow: egui::epaint::Shadow {
        offset: [0, 0],
        blur: 0,
        spread: 0,
        color: Color32::TRANSPARENT,
    },
    nav: NavMark::Tint,
    tabs: TabsKind::Segmented,
    switch: SwitchKind::Windows,
    control_h: 32.0,
    nav_h: 42.0,
    content_pad_x: 24,
    content_pad_y: 12,
    nav_pad_x: 10,
    nav_pad_y: 12,
    title_h: 44.0,
    gap: 8.0,
    section_size: 15.0,
    section_medium: false,
    title_centered: false,
};

const SHAPE_FLUENT: Shape = Shape {
    radius_card: 8,
    radius_control: 4,
    button_radius: 4,
    glass: false,
    pad_x: 16,
    pad_y: 12,
    border: 1.0,
    // Microsoft Store: ровные слои Mica, тень вместо жёсткой рамки.
    shadow: egui::epaint::Shadow {
        offset: [0, 2],
        blur: 10,
        spread: 0,
        color: Color32::from_black_alpha(28),
    },
    nav: NavMark::Bar,
    tabs: TabsKind::Underline,
    switch: SwitchKind::Windows,
    control_h: 32.0,
    nav_h: 40.0,
    content_pad_x: 20,
    content_pad_y: 10,
    nav_pad_x: 8,
    nav_pad_y: 10,
    title_h: 44.0,
    gap: 8.0,
    section_size: 14.0,
    section_medium: true,
    title_centered: false,
};

const SHAPE_MATERIAL: Shape = Shape {
    radius_card: 16,
    radius_control: 20,
    button_radius: 255,
    glass: false,
    pad_x: 20,
    pad_y: 16,
    border: 0.0,
    // Material 3: тональная поверхность и заметная высота.
    shadow: egui::epaint::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(46),
    },
    nav: NavMark::Pill,
    tabs: TabsKind::Pill,
    switch: SwitchKind::Material,
    control_h: 40.0,
    nav_h: 44.0,
    content_pad_x: 24,
    content_pad_y: 16,
    nav_pad_x: 12,
    nav_pad_y: 14,
    title_h: 48.0,
    gap: 10.0,
    section_size: 15.0,
    section_medium: true,
    title_centered: false,
};

const SHAPE_APPLE: Shape = Shape {
    radius_card: 22,
    radius_control: 12,
    button_radius: 255,
    glass: true,
    pad_x: 18,
    pad_y: 14,
    border: 1.0,
    // Liquid Glass: мягкая тень и светлая кромка вместо рамки.
    shadow: egui::epaint::Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(40),
    },
    nav: NavMark::Glass,
    tabs: TabsKind::Pill,
    switch: SwitchKind::Ios,
    control_h: 32.0,
    nav_h: 40.0,
    content_pad_x: 22,
    content_pad_y: 14,
    nav_pad_x: 10,
    nav_pad_y: 12,
    title_h: 40.0,
    gap: 8.0,
    section_size: 14.5,
    section_medium: false,
    title_centered: true,
};

// ── Стандартная: текущая спокойная тема ──────────────────────────────
const STANDARD_DARK: Palette = Palette {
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

const STANDARD_LIGHT: Palette = Palette {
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

// ── Fluent: Windows 11 / Microsoft Store ─────────────────────────────
const FLUENT_DARK: Palette = Palette {
    light: false,
    bg: Color32::from_rgb(0x20, 0x20, 0x20),
    bg_raised: Color32::from_rgb(0x27, 0x27, 0x27),
    card: Color32::from_rgb(0x2D, 0x2D, 0x2D),
    card_hover: Color32::from_rgb(0x35, 0x35, 0x35),
    field: Color32::from_rgb(0x1C, 0x1C, 0x1C),
    stroke: Color32::from_rgb(0x3A, 0x3A, 0x3A),
    stroke_strong: Color32::from_rgb(0x55, 0x55, 0x55),
    text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    text_dim: Color32::from_rgb(0xD6, 0xD6, 0xD6),
    text_faint: Color32::from_rgb(0xA6, 0xA6, 0xA6),
    ok: Color32::from_rgb(0x6C, 0xCB, 0x5F),
    warn: Color32::from_rgb(0xFC, 0xE1, 0x00),
    danger: Color32::from_rgb(0xFF, 0x99, 0xA4),
    hover: Color32::from_rgb(0x38, 0x38, 0x38),
};

const FLUENT_LIGHT: Palette = Palette {
    light: true,
    bg: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    bg_raised: Color32::from_rgb(0xEB, 0xEB, 0xEB),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF9, 0xF9, 0xF9),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    stroke: Color32::from_rgb(0xE5, 0xE5, 0xE5),
    stroke_strong: Color32::from_rgb(0xC8, 0xC8, 0xC8),
    text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    text_dim: Color32::from_rgb(0x5C, 0x5C, 0x5C),
    text_faint: Color32::from_rgb(0x67, 0x67, 0x67),
    ok: Color32::from_rgb(0x0F, 0x7B, 0x0F),
    warn: Color32::from_rgb(0x9D, 0x5D, 0x00),
    danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
    hover: Color32::from_rgb(0xEF, 0xEF, 0xEF),
};

// ── Material 3 ───────────────────────────────────────────────────────
const MATERIAL_DARK: Palette = Palette {
    light: false,
    bg: Color32::from_rgb(0x14, 0x12, 0x18),
    bg_raised: Color32::from_rgb(0x1D, 0x1B, 0x20),
    card: Color32::from_rgb(0x21, 0x1F, 0x26),
    card_hover: Color32::from_rgb(0x2B, 0x29, 0x30),
    field: Color32::from_rgb(0x14, 0x12, 0x18),
    stroke: Color32::from_rgb(0x36, 0x34, 0x3B),
    stroke_strong: Color32::from_rgb(0x49, 0x45, 0x4F),
    text: Color32::from_rgb(0xE6, 0xE0, 0xE9),
    text_dim: Color32::from_rgb(0xCA, 0xC4, 0xD0),
    text_faint: Color32::from_rgb(0x93, 0x8F, 0x99),
    ok: Color32::from_rgb(0x8B, 0xD4, 0x6B),
    warn: Color32::from_rgb(0xFF, 0xD2, 0x7A),
    danger: Color32::from_rgb(0xF2, 0xB8, 0xB5),
    hover: Color32::from_rgb(0x2B, 0x29, 0x30),
};

const MATERIAL_LIGHT: Palette = Palette {
    light: true,
    bg: Color32::from_rgb(0xFE, 0xF7, 0xFF),
    bg_raised: Color32::from_rgb(0xF3, 0xED, 0xF7),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF7, 0xF2, 0xFA),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    stroke: Color32::from_rgb(0xE7, 0xE0, 0xEC),
    stroke_strong: Color32::from_rgb(0xCA, 0xC4, 0xD0),
    text: Color32::from_rgb(0x1D, 0x1B, 0x20),
    text_dim: Color32::from_rgb(0x49, 0x45, 0x4F),
    text_faint: Color32::from_rgb(0x6F, 0x6A, 0x76),
    ok: Color32::from_rgb(0x2E, 0x6B, 0x1F),
    warn: Color32::from_rgb(0x7A, 0x59, 0x00),
    danger: Color32::from_rgb(0xB3, 0x26, 0x1E),
    hover: Color32::from_rgb(0xF1, 0xEB, 0xF4),
};

// ── Apple HIG ────────────────────────────────────────────────────────
const APPLE_DARK: Palette = Palette {
    light: false,
    bg: Color32::from_rgb(0x1C, 0x1C, 0x1E),
    bg_raised: Color32::from_rgb(0x24, 0x24, 0x26),
    card: Color32::from_rgb(0x2C, 0x2C, 0x2E),
    card_hover: Color32::from_rgb(0x3A, 0x3A, 0x3C),
    field: Color32::from_rgb(0x1C, 0x1C, 0x1E),
    stroke: Color32::from_rgb(0x38, 0x38, 0x3A),
    stroke_strong: Color32::from_rgb(0x54, 0x54, 0x56),
    text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    text_dim: Color32::from_rgb(0xD1, 0xD1, 0xD6),
    text_faint: Color32::from_rgb(0x98, 0x98, 0x9D),
    ok: Color32::from_rgb(0x34, 0xC7, 0x59),
    warn: Color32::from_rgb(0xFF, 0xD6, 0x0A),
    danger: Color32::from_rgb(0xFF, 0x69, 0x61),
    hover: Color32::from_rgb(0x3A, 0x3A, 0x3C),
};

const APPLE_LIGHT: Palette = Palette {
    light: true,
    bg: Color32::from_rgb(0xF2, 0xF2, 0xF7),
    bg_raised: Color32::from_rgb(0xE9, 0xE9, 0xEE),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF7, 0xF7, 0xFA),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    stroke: Color32::from_rgb(0xE3, 0xE3, 0xE8),
    stroke_strong: Color32::from_rgb(0xC7, 0xC7, 0xCC),
    text: Color32::from_rgb(0x00, 0x00, 0x00),
    text_dim: Color32::from_rgb(0x3C, 0x3C, 0x43),
    text_faint: Color32::from_rgb(0x65, 0x65, 0x6A),
    ok: Color32::from_rgb(0x1E, 0x7A, 0x34),
    warn: Color32::from_rgb(0x8A, 0x61, 0x00),
    danger: Color32::from_rgb(0xC4, 0x27, 0x1E),
    hover: Color32::from_rgb(0xEF, 0xEF, 0xF4),
};

/// Все палитры: тест контраста прогоняет каждую.
const ALL_PALETTES: [Palette; 8] = [
    STANDARD_DARK,
    STANDARD_LIGHT,
    FLUENT_DARK,
    FLUENT_LIGHT,
    MATERIAL_DARK,
    MATERIAL_LIGHT,
    APPLE_DARK,
    APPLE_LIGHT,
];

fn palette_for(style: ThemeStyle, light: bool) -> Palette {
    match (style, light) {
        (ThemeStyle::Standard, false) => STANDARD_DARK,
        (ThemeStyle::Standard, true) => STANDARD_LIGHT,
        (ThemeStyle::Fluent, false) => FLUENT_DARK,
        (ThemeStyle::Fluent, true) => FLUENT_LIGHT,
        (ThemeStyle::Material, false) => MATERIAL_DARK,
        (ThemeStyle::Material, true) => MATERIAL_LIGHT,
        (ThemeStyle::Apple, false) => APPLE_DARK,
        (ThemeStyle::Apple, true) => APPLE_LIGHT,
    }
}

static PALETTE: OnceLock<RwLock<Palette>> = OnceLock::new();
static STYLE: OnceLock<RwLock<ThemeStyle>> = OnceLock::new();

fn palette_slot() -> &'static RwLock<Palette> {
    PALETTE.get_or_init(|| RwLock::new(palette_for(style(), system_uses_light())))
}

fn style_slot() -> &'static RwLock<ThemeStyle> {
    STYLE.get_or_init(|| RwLock::new(ThemeStyle::Standard))
}

pub fn palette() -> Palette {
    *palette_slot().read().unwrap_or_else(|e| e.into_inner())
}

/// Выбранный стиль оформления.
pub fn style() -> ThemeStyle {
    *style_slot().read().unwrap_or_else(|e| e.into_inner())
}

/// Сменить стиль оформления. Возвращает `true`, если стиль действительно новый.
pub fn set_style(style: ThemeStyle) -> bool {
    {
        let mut guard = style_slot().write().unwrap_or_else(|e| e.into_inner());
        if *guard == style {
            return false;
        }
        *guard = style;
    }
    *palette_slot().write().unwrap_or_else(|e| e.into_inner()) =
        palette_for(style, system_uses_light());
    *accent_slot().write().unwrap_or_else(|e| e.into_inner()) = compute_accent();
    true
}

/// Перечитать тему Windows. Возвращает `true`, если светлая/тёмная сторона
/// изменилась.
pub fn refresh_theme() -> bool {
    let light = system_uses_light();
    if palette().light == light {
        return false;
    }
    *palette_slot().write().unwrap_or_else(|e| e.into_inner()) =
        palette_for(style(), light);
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

// ─────────────────────────────────────────── геометрия стиля

pub fn shape() -> Shape {
    match style() {
        ThemeStyle::Standard => SHAPE_STANDARD,
        ThemeStyle::Fluent => SHAPE_FLUENT,
        ThemeStyle::Material => SHAPE_MATERIAL,
        ThemeStyle::Apple => SHAPE_APPLE,
    }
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
pub fn glass() -> bool {
    shape().glass
}

/// Поверхность стеклянного слоя: не прозрачная насквозь (под окном ничего не
/// просвечивает), но светлее фона — читается как отдельное стекло.
pub fn glass_fill() -> Color32 {
    if is_light() {
        mix(bg(), Color32::WHITE, 0.62)
    } else {
        mix(bg(), Color32::WHITE, 0.075)
    }
}

/// Кромка стекла: сверху блик, по кругу едва заметная граница.
pub fn glass_stroke() -> Color32 {
    if is_light() {
        Color32::from_black_alpha(20)
    } else {
        Color32::from_white_alpha(34)
    }
}

pub fn glass_highlight() -> Color32 {
    if is_light() {
        Color32::from_white_alpha(180)
    } else {
        Color32::from_white_alpha(28)
    }
}

/// Фон рабочей области: сзади стекла должен быть градиент, иначе слой не
/// читается как стекло. Рисуем вертикальный переход акцента к фону.
pub fn paint_window_backdrop(ctx: &egui::Context) {
    if !glass() {
        return;
    }
    let rect = ctx.screen_rect();
    let top = mix(bg(), accent(), if is_light() { 0.14 } else { 0.24 });
    let bottom = mix(bg(), Color32::BLACK, if is_light() { 0.05 } else { 0.16 });
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ctx.layer_painter(egui::LayerId::background())
        .add(egui::Shape::mesh(mesh));
}

/// Прежняя точка входа для центральной панели.
pub fn paint_backdrop(_ui: &egui::Ui) {}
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
    match style() {
        ThemeStyle::Standard => {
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
        ThemeStyle::Fluent => {
            if light {
                Color32::from_rgb(0x00, 0x67, 0xC0)
            } else {
                Color32::from_rgb(0x4C, 0xC2, 0xFF)
            }
        }
        ThemeStyle::Material => {
            if light {
                Color32::from_rgb(0x67, 0x50, 0xA4)
            } else {
                Color32::from_rgb(0xD0, 0xBC, 0xFF)
            }
        }
        ThemeStyle::Apple => {
            if light {
                Color32::from_rgb(0x00, 0x66, 0xD6)
            } else {
                Color32::from_rgb(0x0A, 0x84, 0xFF)
            }
        }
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
    let shape = shape();
    let (body_size, button_size, pad_x, pad_y) = match crate::theme::style() {
        ThemeStyle::Standard => (14.0, 14.0, 12.0, 6.0),
        ThemeStyle::Fluent => (13.5, 13.5, 12.0, 5.0),
        ThemeStyle::Material => (14.5, 14.5, 20.0, 9.0),
        ThemeStyle::Apple => (13.5, 13.5, 12.0, 4.0),
    };

    style.spacing.item_spacing = egui::vec2(shape.gap, shape.gap);
    style.spacing.button_padding = egui::vec2(pad_x, pad_y);
    style.spacing.interact_size = egui::vec2(24.0, shape.control_h);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.indent = 16.0;
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.foreground_color = false;

    style.text_styles = [
        (TextStyle::Heading, semibold(24.0)),
        (TextStyle::Body, FontId::new(body_size, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(button_size, FontFamily::Proportional)),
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

    /// Текст на поверхностях должен читаться во всех темах: 4,5:1 — минимум
    /// WCAG AA для мелких подписей. Тест ловит случайное «затемнение» токена.
    #[test]
    fn text_contrast_is_readable_in_all_themes() {
        for palette in ALL_PALETTES {
            for surface in [palette.bg, palette.bg_raised, palette.card] {
                for text in [palette.text, palette.text_dim, palette.text_faint] {
                    let ratio = contrast(text, surface);
                    assert!(
                        ratio >= 4.5,
                        "{} {:?}: текст {text:?} на поверхности {surface:?} — {ratio:.2}:1",
                        if palette.light { "светлая" } else { "тёмная" },
                        style_of(palette),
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
                    "{:?} {:?}: {color:?} на карточке — {ratio:.2}:1",
                    style_of(palette),
                    if palette.light { "светлая" } else { "тёмная" }
                );
            }
        }
    }

    fn style_of(palette: Palette) -> ThemeStyle {
        for style in ThemeStyle::ALL {
            for light in [false, true] {
                let p = palette_for(style, light);
                if p.bg == palette.bg && p.card == palette.card {
                    return style;
                }
            }
        }
        ThemeStyle::Standard
    }
}
