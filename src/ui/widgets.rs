//! Визуальные примитивы Fluent: карточки, пилюли, иконки, навигация.
//!
//! Новые экраны собираются только из этих примитивов — так отступы,
//! скругления и цвета остаются едиными (см. `theme.rs`).

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use egui::epaint::Shape;

use crate::core::health::HealthLevel;
use crate::core::runtime::{SubState, Subsystem};
use crate::theme;

/// Иконки приложения. Все глифы — из Material Symbols Rounded
/// (см. `ui::icons`), поэтому стиль один на всех экранах.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Compass,
    Globe,
    Cloud,
    Bolt,
    Plane,
    Shield,
    Server,
    Spark,
    List,
    Grid,
    Gear,
    Wifi,
    WifiOff,
    Dns,
    Speed,
    Build,
    Sync,
    Key,
    Power,
    Add,
    Delete,
    Edit,
    Check,
    Close,
    ChevronRight,
    ChevronLeft,
    ExpandMore,
    Search,
    Tune,
    Rule,
    Terminal,
    Article,
    History,
    ArrowBack,
    ArrowForward,
    Download,
    Upload,
    Link,
    Lan,
    SwapVert,
    Filter,
    Play,
    Stop,
    Restart,
    Help,
    Verified,
    Location,
    Rocket,
    Language,
    Devices,
    DataUsage,
    Timer,
    Security,
    Bug,
    Construction,
    Healing,
    SmartToy,
    Folder,
    Description,
    Block,
    Person,
    Notifications,
    Schedule,
    CloudDownload,
    CloudOff,
    InstallDesktop,
    AdminPanel,
    ManageAccounts,
    Dashboard,
    Insights,
    Monitoring,
    Minimize,
    Maximize,
    Restore,
    CropSquare,
    RadioOn,
    RadioOff,
    Done,
    Share,
    Paste,
    More,
    ExpandLess,
    AddCircle,
}

impl Icon {
    fn glyph(self) -> char {
        use super::icons;
        match self {
            Icon::Home => icons::HOME,
            Icon::Compass => icons::TRAVEL_EXPLORE,
            Icon::Globe => icons::PUBLIC,
            Icon::Cloud => icons::CLOUD,
            Icon::Bolt => icons::BOLT,
            Icon::Plane => icons::SEND,
            Icon::Shield => icons::SHIELD,
            Icon::Server => icons::DNS,
            Icon::Spark => icons::AUTO_AWESOME,
            Icon::List => icons::LIST_ALT,
            Icon::Grid => icons::GRID_VIEW,
            Icon::Gear => icons::SETTINGS,
            Icon::Wifi => icons::WIFI,
            Icon::WifiOff => icons::WIFI_OFF,
            Icon::Dns => icons::DNS,
            Icon::Speed => icons::SPEED,
            Icon::Build => icons::BUILD,
            Icon::Sync => icons::SYNC,
            Icon::Key => icons::KEY,
            Icon::Power => icons::POWER_SETTINGS_NEW,
            Icon::Add => icons::ADD,
            Icon::Delete => icons::DELETE,
            Icon::Edit => icons::EDIT,
            Icon::Check => icons::CHECK_CIRCLE,
            Icon::Close => icons::CLOSE,
            Icon::ChevronRight => icons::CHEVRON_RIGHT,
            Icon::ChevronLeft => icons::CHEVRON_LEFT,
            Icon::ExpandMore => icons::EXPAND_MORE,
            Icon::Search => icons::SEARCH,
            Icon::Tune => icons::TUNE,
            Icon::Rule => icons::RULE,
            Icon::Terminal => icons::TERMINAL,
            Icon::Article => icons::ARTICLE,
            Icon::History => icons::HISTORY,
            Icon::ArrowBack => icons::ARROW_BACK,
            Icon::ArrowForward => icons::ARROW_FORWARD,
            Icon::Download => icons::DOWNLOAD,
            Icon::Upload => icons::UPLOAD,
            Icon::Link => icons::LINK,
            Icon::Lan => icons::LAN,
            Icon::SwapVert => icons::SWAP_VERT,
            Icon::Filter => icons::FILTER_ALT,
            Icon::Play => icons::PLAY_ARROW,
            Icon::Stop => icons::STOP_CIRCLE,
            Icon::Restart => icons::RESTART_ALT,
            Icon::Help => icons::HELP,
            Icon::Verified => icons::VERIFIED,
            Icon::Location => icons::LOCATION_ON,
            Icon::Rocket => icons::ROCKET_LAUNCH,
            Icon::Language => icons::LANGUAGE,
            Icon::Devices => icons::DEVICES,
            Icon::DataUsage => icons::DATA_USAGE,
            Icon::Timer => icons::TIMER,
            Icon::Security => icons::SECURITY,
            Icon::Bug => icons::BUG_REPORT,
            Icon::Construction => icons::CONSTRUCTION,
            Icon::Healing => icons::HEALING,
            Icon::SmartToy => icons::SMART_TOY,
            Icon::Folder => icons::FOLDER,
            Icon::Description => icons::DESCRIPTION,
            Icon::Block => icons::BLOCK,
            Icon::Person => icons::PERSON,
            Icon::Notifications => icons::NOTIFICATIONS,
            Icon::Schedule => icons::SCHEDULE,
            Icon::CloudDownload => icons::CLOUD_DOWNLOAD,
            Icon::CloudOff => icons::CLOUD_OFF,
            Icon::InstallDesktop => icons::INSTALL_DESKTOP,
            Icon::AdminPanel => icons::ADMIN_PANEL_SETTINGS,
            Icon::ManageAccounts => icons::MANAGE_ACCOUNTS,
            Icon::Dashboard => icons::DASHBOARD,
            Icon::Insights => icons::INSIGHTS,
            Icon::Monitoring => icons::MONITORING,
            Icon::Minimize => icons::MINIMIZE,
            Icon::Maximize => icons::MAXIMIZE,
            Icon::Restore => icons::FILTER_NONE,
            Icon::CropSquare => icons::CROP_SQUARE,
            Icon::RadioOn => icons::RADIO_CHECKED,
            Icon::RadioOff => icons::RADIO_UNCHECKED,
            Icon::Done => icons::CHECK,
            Icon::Share => icons::SHARE,
            Icon::Paste => icons::CONTENT_PASTE,
            Icon::More => icons::MORE_VERT,
            Icon::ExpandLess => icons::EXPAND_LESS,
            Icon::AddCircle => icons::ADD_CIRCLE,
        }
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    theme::mix(a, b, t)
}

pub fn health_color(level: HealthLevel) -> Color32 {
    match level {
        HealthLevel::Ok => theme::ok(),
        HealthLevel::Degraded => theme::warn(),
        HealthLevel::Down => theme::danger(),
        HealthLevel::Unknown => theme::text_faint(),
    }
}

pub fn subsystem_color(sys: &Subsystem) -> Color32 {
    state_color(sys.state)
}

/// Цвет состояния подсистемы без её подробностей.
pub fn state_color(state: SubState) -> Color32 {
    match state {
        SubState::Running => theme::ok(),
        SubState::Starting | SubState::Stopping => theme::warn(),
        SubState::Paused => theme::warn(),
        SubState::Error => theme::danger(),
        SubState::NotInstalled => theme::warn(),
        SubState::Off => theme::text_faint(),
    }
}

/// Базовая карточка: форма, отступы, рамка и тень зависят от стиля.
pub fn card_frame() -> egui::Frame {
    let shape = theme::shape();
    let fill = if shape.glass {
        theme::glass_fill()
    } else {
        theme::card()
    };
    let stroke = if shape.glass {
        Stroke::new(1.0_f32, theme::glass_stroke())
    } else if shape.border > 0.0 {
        Stroke::new(shape.border, theme::stroke())
    } else {
        Stroke::NONE
    };
    let mut frame = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(shape.radius_card))
        .inner_margin(egui::Margin::symmetric(shape.pad_x, shape.pad_y));
    if shape.shadow.color.a() > 0 {
        frame = frame.shadow(shape.shadow);
    }
    frame
}

/// Карточка на всю ширину колонки — одинаковая ширина у всех блоков экрана.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> egui::InnerResponse<()> {
    let resp = card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
    if theme::glass() {
        let rect = resp.response.rect;
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() + 18.0, rect.top() + 1.0),
                Pos2::new(rect.right() - 18.0, rect.top() + 1.0),
            ],
            Stroke::new(1.0_f32, theme::glass_highlight()),
        );
    }
    resp
}

/// Заголовок экрана: компактная строка вместо крупной надписи.
///
/// Раньше здесь был заголовок 24 px и подпись под ним — на каждом экране это
/// занимало четверть высоты. Теперь название, короткая подпись в той же строке
/// и действия справа.
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        if !title.is_empty() {
            ui.label(
                egui::RichText::new(title)
                    .font(theme::semibold(15.0))
                    .color(theme::text()),
            );
        }
        if !subtitle.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(subtitle)
                    .size(11.5)
                    .color(theme::text_faint()),
            );
        }
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 32.0),
            egui::Layout::right_to_left(egui::Align::Center),
            right,
        );
    });
}

/// Заголовок раздела внутри карточки: размер и начертание зависят от стиля.
pub fn section(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    let shape = theme::shape();
    let font = if shape.section_medium {
        theme::medium(shape.section_size)
    } else {
        theme::semibold(shape.section_size)
    };
    ui.label(egui::RichText::new(title).font(font).color(theme::text()));
    if let Some(s) = subtitle {
        ui.label(egui::RichText::new(s).size(12.0).color(theme::text_faint()));
    }
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(11.5).color(theme::text_faint()));
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(13.0).color(theme::text_dim()));
}

/// Нейтральная пилюля-чип: цвет только у текста и точки состояния.
pub fn pill(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    // Рисуем вручную: Frame внутри horizontal_wrapped не переносится и
    // растягивает карточку за край, поэтому размер считаем по галлее.
    let text = text.into();
    let galley = ui.painter().layout_no_wrap(
        text,
        egui::FontId::proportional(11.5),
        color,
    );
    let size = egui::vec2(galley.size().x + 18.0, galley.size().y + 7.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::RADIUS_PILL),
            theme::overlay(10),
            Stroke::new(1.0_f32, theme::stroke()),
            StrokeKind::Inside,
        );
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    response
}

/// Кликабельная пилюля: тот же вид, но с настоящей зоной клика.
///
/// `Frame::show` возвращает ответ с `Sense::hover`, поэтому `.clicked()`
/// у обычной `pill` никогда не срабатывал — кнопка «Auto» на «Обзоре»
/// выглядела рабочей, но не нажималась.
pub fn pill_button(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text.into()).size(11.5).color(color))
            .fill(theme::overlay(10))
            .stroke(Stroke::new(1.0_f32, theme::stroke()))
            .corner_radius(CornerRadius::same(theme::RADIUS_PILL))
            .min_size(Vec2::new(0.0, 22.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, color);
}

pub fn kv(ui: &mut Ui, key: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(key).size(12.5).color(theme::text_faint()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(value).size(12.5).color(color));
        });
    });
}

/// Пункт навигации: иконка + подпись, скругление 8, индикатор акцента.
pub fn nav_item(ui: &mut Ui, selected: bool, icon: Icon, label: &str) -> bool {
    nav_item_state(ui, selected, icon, label, false)
}

/// То же, но умеет сворачиваться до одной иконки: подпись уходит в подсказку.
pub fn nav_item_state(
    ui: &mut Ui,
    selected: bool,
    icon: Icon,
    label: &str,
    collapsed: bool,
) -> bool {
    let width = ui.available_width();
    let height = theme::nav_height();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter();
    let shape = theme::shape();
    let (fg, icon_color) = if selected {
        match shape.nav {
            theme::NavMark::Solid => (theme::on_accent(), theme::on_accent()),
            theme::NavMark::Pill => (theme::accent(), theme::accent()),
            _ => (theme::text(), theme::accent()),
        }
    } else {
        (theme::text_dim(), theme::text_faint())
    };
    if selected {
        match shape.nav {
            theme::NavMark::Tint => {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(theme::radius_control()),
                    theme::accent().gamma_multiply(0.14),
                );
            }
            theme::NavMark::Bar => {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(theme::radius_control()),
                    theme::accent().gamma_multiply(0.14),
                );
                if !collapsed {
                    let bar = Rect::from_min_size(
                        Pos2::new(rect.left() + 2.0, rect.center().y - 9.0),
                        Vec2::new(3.0, 18.0),
                    );
                    painter.rect_filled(bar, CornerRadius::same(2), theme::accent());
                }
            }
            theme::NavMark::Underline => {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(theme::radius_control()),
                    theme::card_hover(),
                );
                if !collapsed {
                    let bar = Rect::from_min_size(
                        Pos2::new(rect.left() + 14.0, rect.bottom() - 3.0),
                        Vec2::new(rect.width() - 28.0, 2.0),
                    );
                    painter.rect_filled(bar, CornerRadius::same(1), theme::accent());
                }
            }
            theme::NavMark::Pill => {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(255),
                    theme::accent().gamma_multiply(0.16),
                );
            }
            theme::NavMark::Solid => {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(theme::radius_control()),
                    theme::accent(),
                );
            }
            theme::NavMark::Glass => {
                // Liquid Glass: полупрозрачная капсула с бликом сверху.
                let pill = rect.shrink2(Vec2::new(2.0, 2.0));
                painter.rect(
                    pill,
                    CornerRadius::same(255),
                    theme::glass_highlight(),
                    Stroke::new(1.0_f32, theme::glass_stroke()),
                    StrokeKind::Inside,
                );
                let glint = Rect::from_min_size(
                    Pos2::new(pill.left() + 12.0, pill.top() + 2.0),
                    Vec2::new((pill.width() - 24.0).max(4.0), 1.0),
                );
                painter.rect_filled(glint, CornerRadius::same(1), theme::glass_highlight());
            }
        }
    } else if resp.hovered() {
        painter.rect(
            rect,
            CornerRadius::same(theme::radius_control()),
            theme::glass_fill(),
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let icon_x = if collapsed {
        rect.center().x
    } else {
        rect.left() + 25.0
    };
    let icon_rect = Rect::from_center_size(Pos2::new(icon_x, rect.center().y), Vec2::splat(19.0));
    draw_icon(painter, icon_rect, icon, icon_color);
    if !collapsed {
        painter.text(
            Pos2::new(rect.left() + 46.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(14.0),
            fg,
        );
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    // Подпись видна в открытой панели, поэтому подсказка нужна только у иконок.
    let resp = if collapsed {
        resp.on_hover_text(label)
    } else {
        resp
    };
    resp.clicked()
}

/// Красивый индикатор ожидания: дуга с закруглёнными концами и точкой,
/// вращающаяся по часовой стрелке. egui-шный Spinner — просто тонкая дуга,
/// на тёмном фоне он почти не читается.
pub fn spinner(ui: &mut Ui, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let time = ui.input(|i| i.time) as f32;
    draw_spinner(ui.painter(), rect, color, time);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
    resp
}

pub fn draw_spinner(painter: &egui::Painter, rect: Rect, color: Color32, time: f32) {
    let radius = (rect.width().min(rect.height()) * 0.5 - 2.0).max(2.0);
    let center = rect.center();
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(2.0_f32, color.gamma_multiply(0.16)),
    );
    let start = time * 3.4;
    let sweep = 4.3_f32;
    let segments = 32;
    let mut points = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let angle = start + sweep * (i as f32 / segments as f32);
        points.push(Pos2::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    painter.add(Shape::Path(egui::epaint::PathShape {
        points: points.clone(),
        closed: false,
        fill: Color32::TRANSPARENT,
        stroke: egui::epaint::PathStroke::new(2.4_f32, color),
    }));
    if let (Some(first), Some(last)) = (points.first(), points.last()) {
        painter.circle_filled(*first, 1.6, color);
        painter.circle_filled(*last, 1.6, color);
    }
}

/// Кнопка-иконка без фона: для сворачивания панели и заголовков.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            theme::card_hover(),
        );
    }
    draw_icon(
        ui.painter(),
        rect.shrink(size * 0.24),
        icon,
        if resp.hovered() { theme::text() } else { theme::text_dim() },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}

/// Круглая кнопка-иконка: обновление, «поделиться», удаление, шеврон.
/// В отличие от `icon_button` у неё есть фон и контур, поэтому она читается
/// как отдельное действие в строке заголовка карточки.
pub fn round_icon_button(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    round_icon_button_impl(ui, icon, size, tooltip, theme::text_dim())
}

/// То же, но с красным акцентом при наведении — для удаления.
pub fn round_icon_button_danger(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    round_icon_button_impl(ui, icon, size, tooltip, theme::danger())
}

fn round_icon_button_impl(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    tooltip: &str,
    hover_color: Color32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let fill = if hovered {
        hover_color.gamma_multiply(0.14)
    } else if theme::glass() {
        theme::glass_fill()
    } else {
        theme::field()
    };
    let stroke = if hovered {
        Stroke::new(1.0_f32, hover_color.gamma_multiply(0.55))
    } else if theme::glass() {
        Stroke::new(1.0_f32, theme::glass_stroke())
    } else {
        Stroke::new(1.0_f32, theme::stroke())
    };
    let painter = ui.painter();
    painter.circle(rect.center(), (size * 0.5 - 0.5).max(1.0), fill, stroke);
    draw_icon(
        painter,
        rect.shrink(size * 0.30),
        icon,
        if hovered { hover_color } else { theme::text_dim() },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}

/// Группа вкладок внутри раздела. Форма зависит от стиля: сегменты,
/// подчёркивание (Fluent) или овальные пилюли (Material).
pub fn tabs(ui: &mut Ui, current: &mut usize, labels: &[&str]) {
    match theme::shape().tabs {
        theme::TabsKind::Underline => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (index, label) in labels.iter().enumerate() {
                    let selected = *current == index;
                    let galley = ui.painter().layout_no_wrap(
                        (*label).to_owned(),
                        egui::FontId::proportional(13.0),
                        if selected { theme::text() } else { theme::text_dim() },
                    );
                    let size = Vec2::new(galley.size().x + 20.0, 34.0);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    if resp.hovered() && !selected {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(theme::radius_control()),
                            theme::card_hover(),
                        );
                    }
                    ui.painter().galley(
                        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.top() + 8.0),
                        galley,
                        if selected { theme::text() } else { theme::text_dim() },
                    );
                    if selected {
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                Pos2::new(rect.left() + 8.0, rect.bottom() - 3.0),
                                Vec2::new(rect.width() - 16.0, 2.0),
                            ),
                            CornerRadius::same(1),
                            theme::accent(),
                        );
                    }
                    if resp.clicked() {
                        *current = index;
                    }
                }
            });
            return;
        }
        theme::TabsKind::Pill => {
            let glass = theme::glass();
            egui::Frame::new()
                .fill(if glass {
                    theme::glass_fill()
                } else {
                    theme::field()
                })
                .stroke(if glass {
                    Stroke::new(1.0_f32, theme::glass_stroke())
                } else {
                    Stroke::NONE
                })
                .corner_radius(CornerRadius::same(255))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.horizontal(|ui| {
                        for (index, label) in labels.iter().enumerate() {
                            let selected = *current == index;
                            let button = egui::Button::new(
                                egui::RichText::new(*label).size(12.5).color(if selected {
                                    if glass { theme::text() } else { theme::accent() }
                                } else {
                                    theme::text_dim()
                                }),
                            )
                            .fill(if selected {
                                if glass {
                                    theme::glass_highlight()
                                } else {
                                    theme::accent().gamma_multiply(0.16)
                                }
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(255))
                            .min_size(Vec2::new(0.0, 30.0));
                            if ui.add(button).clicked() {
                                *current = index;
                            }
                        }
                    });
                });
            return;
        }
        theme::TabsKind::Segmented => {}
    }

    egui::Frame::new()
        .fill(theme::field())
        .stroke(Stroke::new(1.0_f32, theme::stroke()))
        .corner_radius(CornerRadius::same(theme::radius_control()))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (index, label) in labels.iter().enumerate() {
                    let selected = *current == index;
                    let button = egui::Button::new(
                        egui::RichText::new(*label)
                            .size(12.5)
                            .color(if selected { theme::text() } else { theme::text_dim() }),
                    )
                    .fill(if selected {
                        theme::card()
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        Stroke::new(1.0_f32, theme::stroke_strong())
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(theme::radius_control().saturating_sub(2)))
                    .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(button).clicked() {
                        *current = index;
                    }
                }
            });
        });
}

/// Переключатель: форма и размеры зависят от стиля (Windows, Material, iOS).
pub fn switch(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let enabled = ui.is_enabled();
    let (track_w, track_h, knob_r, travel) = match theme::shape().switch {
        theme::SwitchKind::Windows => (40.0, 22.0, 7.5, 11.0),
        theme::SwitchKind::Material => (52.0, 32.0, 11.0, 16.0),
        theme::SwitchKind::Ios => (46.0, 28.0, 10.0, 14.0),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, track_resp) =
            ui.allocate_exact_size(Vec2::new(track_w, track_h), Sense::click());
        let text_resp = ui.add(
            egui::Label::new(
                egui::RichText::new(label)
                    .size(13.0)
                    .color(if enabled { theme::text() } else { theme::text_faint() }),
            )
            .sense(Sense::click()),
        );
        let mut resp = track_resp.union(text_resp);
        if enabled && resp.clicked() {
            *value = !*value;
            resp.mark_changed();
        }
        let t = if *value { 1.0 } else { 0.0 };
        let bg = theme::mix(
            if resp.hovered() && enabled {
                theme::field().gamma_multiply(1.2)
            } else {
                theme::field()
            },
            theme::accent(),
            t,
        );
        let p = ui.painter();
        match theme::shape().switch {
            theme::SwitchKind::Material => {
                // Material 3: выключен — контур, включён — заливка.
                let border = if *value {
                    Stroke::NONE
                } else {
                    Stroke::new(2.0_f32, theme::stroke_strong())
                };
                p.rect(
                    rect,
                    CornerRadius::same(255),
                    bg,
                    border,
                    StrokeKind::Inside,
                );
                let r = if *value { 11.0 } else { 8.0 };
                let x = if *value {
                    rect.right() - travel
                } else {
                    rect.left() + travel
                };
                p.circle_filled(
                    Pos2::new(x, rect.center().y),
                    r,
                    if *value { theme::on_accent() } else { theme::text_faint() },
                );
            }
            theme::SwitchKind::Ios => {
                // iOS: белая «таблетка» с мягкой тенью.
                p.rect(
                    rect,
                    CornerRadius::same(255),
                    bg,
                    Stroke::NONE,
                    StrokeKind::Inside,
                );
                let x = if *value {
                    rect.right() - travel
                } else {
                    rect.left() + travel
                };
                let knob = Rect::from_center_size(
                    Pos2::new(x, rect.center().y),
                    Vec2::splat(knob_r * 2.0),
                );
                p.circle_filled(
                    knob.center(),
                    knob_r,
                    if *value { Color32::WHITE } else { theme::text_faint() },
                );
            }
            theme::SwitchKind::Windows => {
                let border = if *value { theme::accent() } else { theme::stroke_strong() };
                p.rect(
                    rect,
                    CornerRadius::same(255),
                    bg,
                    Stroke::new(1.0_f32, border),
                    StrokeKind::Inside,
                );
                let x = if *value {
                    rect.right() - travel
                } else {
                    rect.left() + travel
                };
                p.circle_filled(
                    Pos2::new(x, rect.center().y),
                    knob_r,
                    if *value { theme::on_accent() } else { theme::text_faint() },
                );
            }
        }
        resp
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Кнопка питания в заголовке: иконка вместо длинной подписи.
pub fn power_button(ui: &mut Ui, on: bool) -> bool {
    power_button_state(ui, on, false)
}

/// То же, но пока подсистема запускается/останавливается — спиннер и никаких
/// повторных кликов. Так нажатие видно сразу, а не через тик движка.
pub fn power_button_state(ui: &mut Ui, on: bool, busy: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    if busy {
        let time = ui.input(|i| i.time) as f32;
        draw_spinner(
            ui.painter(),
            rect.shrink(8.0),
            theme::accent(),
            time,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
        return false;
    }
    let color = if on { theme::danger() } else { theme::accent() };
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), color.gamma_multiply(0.16));
    }
    draw_icon(ui.painter(), rect.shrink(7.0), Icon::Power, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if on { "Выключить" } else { "Включить" })
        .clicked()
}

/// Кнопка Fluent: высота 32, радиус 8. `filled` — акцентная (primary).
///
/// Рисуем вручную, чтобы нажатие было видно: фон темнеет, текст смещается на
/// 1 px. Со стандартной кнопкой egui на тёмной теме это почти незаметно.
pub fn action_button(ui: &mut Ui, text: &str, accent: Color32, filled: bool) -> bool {
    let fg = if filled {
        if theme::luminance(accent) > 140.0 {
            Color32::from_rgb(0x11, 0x11, 0x11)
        } else {
            Color32::WHITE
        }
    } else if accent == theme::danger() || accent == theme::warn() {
        accent
    } else {
        theme::text()
    };
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(13.0),
        fg,
    );
    let size = Vec2::new(galley.size().x + 24.0, theme::control_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();

    let base = if filled {
        accent
    } else if hovered {
        theme::card_hover()
    } else if theme::glass() {
        theme::glass_fill()
    } else {
        theme::card()
    };
    let fill = if pressed {
        theme::mix(base, Color32::BLACK, 0.20)
    } else if hovered && filled {
        theme::mix(base, Color32::WHITE, 0.10)
    } else {
        base
    };
    let glass = theme::glass();
    let stroke = if filled {
        Stroke::NONE
    } else if glass {
        Stroke::new(1.0_f32, theme::glass_stroke())
    } else if hovered {
        Stroke::new(1.0_f32, theme::stroke_strong())
    } else {
        Stroke::new(1.0_f32, theme::stroke())
    };
    let radius = theme::button_radius();
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside);
    if glass && !filled {
        // Блик по верхней кромке капсулы — главная примета Liquid Glass.
        let glint = Rect::from_min_size(
            Pos2::new(rect.left() + radius.min(18) as f32, rect.top() + 1.5),
            Vec2::new((rect.width() - 2.0 * radius.min(18) as f32).max(6.0), 1.0),
        );
        painter.rect_filled(glint, CornerRadius::same(1), theme::glass_highlight());
    }
    let shift = if pressed { 1.0 } else { 0.0 };
    painter.galley(
        rect.center() - galley.size() / 2.0 + Vec2::new(0.0, shift),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Кнопка с индикатором операции: пока `busy`, клики игнорируются, а слева
/// крутится спиннер. Нужна там, где действие длится секунды (установка,
/// обновление IP, проверка сервисов), чтобы нажатие не выглядело «мёртвым».
pub fn action_button_busy(ui: &mut Ui, text: &str, accent: Color32, filled: bool, busy: bool) -> bool {
    if !busy {
        return action_button(ui, text, accent, filled);
    }
    let fg = if filled { theme::on_accent() } else { theme::text_dim() };
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(13.0),
        fg,
    );
    let size = Vec2::new(galley.size().x + 44.0, theme::control_height());
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let spinner_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Vec2::splat(14.0),
    );
    let time = ui.input(|i| i.time) as f32;
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(theme::button_radius()),
        if filled { accent.gamma_multiply(0.75) } else if theme::glass() {
            theme::glass_fill()
        } else {
            theme::card()
        },
        Stroke::new(1.0_f32, if theme::glass() { theme::glass_stroke() } else { theme::stroke() }),
        StrokeKind::Inside,
    );
    draw_spinner(painter, spinner_rect, fg, time);
    painter.galley(
        Pos2::new(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
    false
}

pub struct CardData<'a> {
    pub active: bool,
    pub accent: Color32,
    pub icon: Icon,
    pub title: &'a str,
    pub state: &'a str,
    pub detail: &'a str,
    pub state_color: Color32,
}

/// Сколько символов подписи влезает в карточку при её ширине (11.5 px,
/// средняя кириллическая ширина ~6 px).
fn detail_limit(width: f32) -> usize {
    (((width - 34.0) / 6.1).floor() as usize).clamp(8, 40)
}

/// Крупная карточка подсистемы: плоско, без свечения; включённая — рамка акцента.
pub fn action_card(ui: &mut Ui, width: f32, data: &CardData<'_>) -> Response {
    let height = 132.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter().with_clip_rect(rect.expand(1.0));
    let radius = CornerRadius::same(theme::radius_card());

    let border = if data.active {
        if data.state_color == theme::danger() {
            theme::danger()
        } else if data.state_color == theme::warn() {
            theme::warn()
        } else {
            data.accent
        }
    } else if hovered {
        theme::stroke_strong()
    } else {
        theme::stroke()
    };
    let bg = if data.active {
        theme::mix(theme::card(), border, 0.07)
    } else if hovered {
        theme::card_hover()
    } else {
        theme::card()
    };
    painter.rect(
        rect,
        radius,
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let icon_rect = Rect::from_min_size(rect.min + Vec2::new(16.0, 14.0), Vec2::splat(40.0));
    painter.rect_filled(
        icon_rect,
        CornerRadius::same(8),
        if data.active {
            data.accent.gamma_multiply(0.18)
        } else {
            theme::overlay(10)
        },
    );
    draw_icon(
        &painter,
        icon_rect.shrink(10.0),
        data.icon,
        if data.active {
            data.accent
        } else {
            theme::text_dim()
        },
    );

    if data.active {
        painter.circle_filled(
            Pos2::new(rect.right() - 20.0, rect.top() + 20.0),
            4.0,
            data.accent,
        );
    }

    painter.text(
        Pos2::new(rect.left() + 16.0, rect.top() + 60.0),
        Align2::LEFT_TOP,
        data.title,
        theme::semibold(15.0),
        theme::text(),
    );
    painter.circle_filled(
        Pos2::new(rect.left() + 19.5, rect.top() + 91.0),
        3.0,
        data.state_color,
    );
    painter.text(
        Pos2::new(rect.left() + 30.0, rect.top() + 84.0),
        Align2::LEFT_TOP,
        data.state,
        FontId::proportional(12.5),
        theme::text_dim(),
    );
    painter.text(
        Pos2::new(rect.left() + 16.0, rect.top() + 108.0),
        Align2::LEFT_TOP,
        crate::util::clamp_text(data.detail, detail_limit(width)),
        FontId::proportional(11.5),
        theme::text_faint(),
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(data.detail)
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let size = rect.width().min(rect.height()).max(1.0);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon.glyph(),
        theme::icon_font(size),
        color,
    );
}

/// Маленький настоящий флаг вместо эмодзи: в Segoe UI нет цветных флагов,
/// поэтому рисуем упрощённые полосы и кресты по ISO-коду страны.
pub fn country_flag(ui: &mut Ui, name: &str, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    draw_flag(ui.painter(), rect, crate::util::country_code(name));
    ui.add_space(2.0);
}

fn draw_flag(painter: &egui::Painter, rect: Rect, code: Option<&str>) {
    let radius = CornerRadius::same(3);
    let Some(code) = code else {
        painter.rect_filled(rect, radius, theme::field());
        draw_icon(
            painter,
            rect.shrink(rect.width() * 0.26),
            Icon::Globe,
            theme::text_faint(),
        );
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, theme::stroke_strong()),
            StrokeKind::Inside,
        );
        return;
    };

    const BLUE: Color32 = Color32::from_rgb(0x2A, 0x5F, 0xA8);
    const RED: Color32 = Color32::from_rgb(0xC8, 0x1E, 0x2E);
    const WHITE: Color32 = Color32::from_rgb(0xF7, 0xF7, 0xF7);
    const GREEN: Color32 = Color32::from_rgb(0x1F, 0x7A, 0x3C);
    const YELLOW: Color32 = Color32::from_rgb(0xF2, 0xC8, 0x1B);
    const BLACK: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
    const ORANGE: Color32 = Color32::from_rgb(0xE8, 0x7A, 0x1E);
    const SKY: Color32 = Color32::from_rgb(0x5B, 0xA8, 0xD8);

    let horizontal = |colors: &[Color32]| {
        let h = rect.height() / colors.len() as f32;
        for (i, color) in colors.iter().enumerate() {
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.top() + i as f32 * h),
                    Vec2::new(rect.width(), h + 0.4),
                ),
                CornerRadius::ZERO,
                *color,
            );
        }
    };
    let vertical = |colors: &[Color32]| {
        let w = rect.width() / colors.len() as f32;
        for (i, color) in colors.iter().enumerate() {
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + i as f32 * w, rect.top()),
                    Vec2::new(w + 0.4, rect.height()),
                ),
                CornerRadius::ZERO,
                *color,
            );
        }
    };
    let nordic = |bg: Color32, inner: Color32, outer: Color32| {
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
        let w = rect.width();
        let h = rect.height();
        let bw = (h * 0.26).max(2.0);
        let outer_w = bw + 1.6;
        let cx = rect.left() + w * 0.38;
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(cx, rect.center().y), Vec2::new(outer_w, h)),
            CornerRadius::ZERO,
            outer,
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(rect.center().x, rect.center().y), Vec2::new(w, outer_w)),
            CornerRadius::ZERO,
            outer,
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(cx, rect.center().y), Vec2::new(bw, h)),
            CornerRadius::ZERO,
            inner,
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(rect.center().x, rect.center().y), Vec2::new(w, bw)),
            CornerRadius::ZERO,
            inner,
        );
    };

    match code {
        "FR" => vertical(&[BLUE, WHITE, RED]),
        "IT" => vertical(&[GREEN, WHITE, RED]),
        "IE" => vertical(&[GREEN, WHITE, ORANGE]),
        "BE" => vertical(&[BLACK, YELLOW, RED]),
        "RO" | "MD" => vertical(&[BLUE, YELLOW, RED]),
        "DE" => horizontal(&[BLACK, RED, YELLOW]),
        "NL" => horizontal(&[RED, WHITE, BLUE]),
        "RU" => horizontal(&[WHITE, BLUE, RED]),
        "AT" | "LV" => horizontal(&[RED, WHITE, RED]),
        "HU" => horizontal(&[RED, WHITE, GREEN]),
        "BG" => horizontal(&[WHITE, GREEN, RED]),
        "LT" => horizontal(&[YELLOW, GREEN, RED]),
        "EE" => horizontal(&[BLUE, BLACK, WHITE]),
        "AM" => horizontal(&[RED, BLUE, ORANGE]),
        "RS" | "SI" | "SK" => horizontal(&[WHITE, BLUE, RED]),
        "HR" => horizontal(&[RED, WHITE, BLUE]),
        "PL" => horizontal(&[WHITE, RED]),
        "UA" => horizontal(&[BLUE, YELLOW]),
        "CZ" => {
            horizontal(&[WHITE, RED]);
            painter.add(Shape::convex_polygon(
                vec![
                    rect.left_top(),
                    Pos2::new(rect.left() + rect.width() * 0.55, rect.center().y),
                    rect.left_bottom(),
                ],
                BLUE,
                Stroke::NONE,
            ));
        }
        "SE" => nordic(BLUE, YELLOW, YELLOW),
        "NO" => nordic(RED, WHITE, BLUE),
        "DK" => nordic(RED, WHITE, WHITE),
        "FI" => nordic(WHITE, BLUE, BLUE),
        "IS" => nordic(BLUE, WHITE, RED),
        "CH" => {
            painter.rect_filled(rect, CornerRadius::ZERO, RED);
            let w = rect.width();
            let h = rect.height();
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(w * 0.20, h * 0.62)),
                CornerRadius::ZERO,
                WHITE,
            );
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(w * 0.52, h * 0.24)),
                CornerRadius::ZERO,
                WHITE,
            );
        }
        "GB" => {
            painter.rect_filled(rect, CornerRadius::ZERO, BLUE);
            let w = rect.width();
            let h = rect.height();
            let white = Stroke::new(2.6_f32, WHITE);
            let red = Stroke::new(1.2_f32, RED);
            for stroke in [white, red] {
                painter.line_segment([rect.left_top(), rect.right_bottom()], stroke);
                painter.line_segment([rect.right_top(), rect.left_bottom()], stroke);
            }
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(w * 0.16, h)),
                CornerRadius::ZERO,
                WHITE,
            );
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(w, h * 0.24)),
                CornerRadius::ZERO,
                WHITE,
            );
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(w * 0.08, h)),
                CornerRadius::ZERO,
                RED,
            );
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(w, h * 0.12)),
                CornerRadius::ZERO,
                RED,
            );
        }
        "US" => {
            let stripes = 7;
            let h = rect.height() / stripes as f32;
            for i in 0..stripes {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left(), rect.top() + i as f32 * h),
                        Vec2::new(rect.width(), h + 0.3),
                    ),
                    CornerRadius::ZERO,
                    if i % 2 == 0 { RED } else { WHITE },
                );
            }
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * 0.42, rect.height() * 0.55)),
                CornerRadius::ZERO,
                BLUE,
            );
        }
        "CA" => {
            vertical(&[RED, WHITE, RED]);
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(rect.center().x, rect.top() + rect.height() * 0.22),
                    Pos2::new(rect.center().x + rect.width() * 0.10, rect.center().y),
                    Pos2::new(rect.center().x, rect.bottom() - rect.height() * 0.22),
                    Pos2::new(rect.center().x - rect.width() * 0.10, rect.center().y),
                ],
                RED,
                Stroke::NONE,
            ));
        }
        "JP" => {
            painter.rect_filled(rect, CornerRadius::ZERO, WHITE);
            painter.circle_filled(rect.center(), rect.height() * 0.30, RED);
        }
        "KR" => {
            painter.rect_filled(rect, CornerRadius::ZERO, WHITE);
            let r = rect.height() * 0.30;
            painter.circle_filled(
                Pos2::new(rect.center().x, rect.center().y - r * 0.0),
                r,
                RED,
            );
            painter.circle_filled(
                Pos2::new(rect.center().x, rect.center().y + r * 0.55),
                r * 0.55,
                BLUE,
            );
        }
        "CN" => {
            painter.rect_filled(rect, CornerRadius::ZERO, RED);
            painter.circle_filled(
                Pos2::new(rect.left() + rect.width() * 0.24, rect.top() + rect.height() * 0.30),
                rect.height() * 0.12,
                YELLOW,
            );
        }
        "TR" => {
            painter.rect_filled(rect, CornerRadius::ZERO, RED);
            let c = Pos2::new(rect.center().x - rect.width() * 0.10, rect.center().y);
            painter.circle_filled(c, rect.height() * 0.26, WHITE);
            painter.circle_filled(
                Pos2::new(c.x + rect.width() * 0.07, c.y),
                rect.height() * 0.21,
                RED,
            );
            painter.circle_filled(
                Pos2::new(rect.center().x + rect.width() * 0.16, rect.center().y),
                rect.height() * 0.08,
                WHITE,
            );
        }
        "IL" => {
            painter.rect_filled(rect, CornerRadius::ZERO, WHITE);
            let h = rect.height() * 0.16;
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width(), h)),
                CornerRadius::ZERO,
                BLUE,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.bottom() - h),
                    Vec2::new(rect.width(), h),
                ),
                CornerRadius::ZERO,
                BLUE,
            );
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(rect.center().x, rect.center().y - rect.height() * 0.16),
                    Pos2::new(rect.center().x + rect.width() * 0.10, rect.center().y + rect.height() * 0.14),
                    Pos2::new(rect.center().x - rect.width() * 0.10, rect.center().y + rect.height() * 0.14),
                ],
                BLUE,
                Stroke::NONE,
            ));
        }
        "AE" => {
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + rect.width() * 0.26, rect.top()),
                    Vec2::new(rect.width() * 0.74, rect.height() / 3.0 + 0.4),
                ),
                CornerRadius::ZERO,
                GREEN,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + rect.width() * 0.26, rect.top() + rect.height() / 3.0),
                    Vec2::new(rect.width() * 0.74, rect.height() / 3.0 + 0.4),
                ),
                CornerRadius::ZERO,
                WHITE,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + rect.width() * 0.26, rect.top() + rect.height() * 2.0 / 3.0),
                    Vec2::new(rect.width() * 0.74, rect.height() / 3.0 + 0.4),
                ),
                CornerRadius::ZERO,
                BLACK,
            );
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * 0.26, rect.height())),
                CornerRadius::ZERO,
                RED,
            );
        }
        "SG" => {
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() * 0.5)),
                CornerRadius::ZERO,
                RED,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.top() + rect.height() * 0.5),
                    Vec2::new(rect.width(), rect.height() * 0.5),
                ),
                CornerRadius::ZERO,
                WHITE,
            );
            painter.circle_filled(
                Pos2::new(rect.left() + rect.width() * 0.24, rect.top() + rect.height() * 0.26),
                rect.height() * 0.15,
                WHITE,
            );
        }
        "HK" => {
            painter.rect_filled(rect, CornerRadius::ZERO, RED);
            painter.circle_filled(rect.center(), rect.height() * 0.20, WHITE);
        }
        "IN" => {
            horizontal(&[
                Color32::from_rgb(0xE8, 0x8A, 0x1E),
                WHITE,
                Color32::from_rgb(0x1F, 0x7A, 0x3C),
            ]);
            painter.circle_stroke(rect.center(), rect.height() * 0.13, Stroke::new(1.0_f32, BLUE));
        }
        "BR" => {
            painter.rect_filled(rect, CornerRadius::ZERO, GREEN);
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(rect.center().x, rect.top() + rect.height() * 0.16),
                    Pos2::new(rect.right() - rect.width() * 0.10, rect.center().y),
                    Pos2::new(rect.center().x, rect.bottom() - rect.height() * 0.16),
                    Pos2::new(rect.left() + rect.width() * 0.10, rect.center().y),
                ],
                YELLOW,
                Stroke::NONE,
            ));
            painter.circle_filled(rect.center(), rect.height() * 0.15, BLUE);
        }
        "AU" => {
            painter.rect_filled(rect, CornerRadius::ZERO, BLUE);
            painter.circle_filled(
                Pos2::new(rect.right() - rect.width() * 0.22, rect.center().y),
                rect.height() * 0.10,
                WHITE,
            );
        }
        "GE" => {
            painter.rect_filled(rect, CornerRadius::ZERO, WHITE);
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(rect.width(), rect.height() * 0.24)),
                CornerRadius::ZERO,
                RED,
            );
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::new(rect.width() * 0.16, rect.height())),
                CornerRadius::ZERO,
                RED,
            );
        }
        "KZ" => {
            painter.rect_filled(rect, CornerRadius::ZERO, SKY);
            painter.circle_filled(rect.center(), rect.height() * 0.16, YELLOW);
        }
        "GR" => {
            painter.rect_filled(rect, CornerRadius::ZERO, BLUE);
            let stripes = 5;
            let h = rect.height() / stripes as f32;
            for i in (0..stripes).step_by(2) {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left(), rect.top() + i as f32 * h),
                        Vec2::new(rect.width(), h + 0.3),
                    ),
                    CornerRadius::ZERO,
                    WHITE,
                );
            }
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * 0.36, rect.height() * 0.52)),
                CornerRadius::ZERO,
                BLUE,
            );
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(rect.left() + rect.width() * 0.18, rect.top() + rect.height() * 0.26),
                    Vec2::new(rect.width() * 0.10, rect.height() * 0.52),
                ),
                CornerRadius::ZERO,
                WHITE,
            );
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(rect.left() + rect.width() * 0.18, rect.top() + rect.height() * 0.26),
                    Vec2::new(rect.width() * 0.36, rect.height() * 0.12),
                ),
                CornerRadius::ZERO,
                WHITE,
            );
        }
        "ES" => horizontal(&[RED, YELLOW, RED]),
        "PT" => {
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * 0.40, rect.height())),
                CornerRadius::ZERO,
                GREEN,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + rect.width() * 0.40, rect.top()),
                    Vec2::new(rect.width() * 0.60, rect.height()),
                ),
                CornerRadius::ZERO,
                RED,
            );
            painter.circle_filled(
                Pos2::new(rect.left() + rect.width() * 0.40, rect.center().y),
                rect.height() * 0.17,
                YELLOW,
            );
        }
        "CY" => {
            painter.rect_filled(rect, CornerRadius::ZERO, WHITE);
            painter.circle_filled(
                Pos2::new(rect.center().x, rect.center().y + rect.height() * 0.05),
                rect.height() * 0.11,
                ORANGE,
            );
        }
        _ => {
            painter.rect_filled(rect, CornerRadius::ZERO, BLUE);
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.top() + rect.height() * 0.5),
                    Vec2::new(rect.width(), rect.height() * 0.5),
                ),
                CornerRadius::ZERO,
                theme::accent(),
            );
        }
    }

    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, theme::overlay(48)),
        StrokeKind::Inside,
    );
}

/// Маленькая иконка в нейтральном квадрате со скруглением.
pub fn icon_badge(ui: &mut Ui, icon: Icon, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(8),
        theme::overlay(10),
    );
    draw_icon(&ui.painter().clone(), rect.shrink(size * 0.26), icon, color);
}

pub fn divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 13.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, theme::stroke()),
    );
}

/// Флажок Fluent: квадрат 18×18, скругление 4, акцентная заливка при выборе.
/// Кликабельна вся строка с подписью.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let enabled = ui.is_enabled();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, box_resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
        let text_color = if enabled { theme::text() } else { theme::text_faint() };
        let text_resp = ui.add(
            egui::Label::new(egui::RichText::new(label).size(13.0).color(text_color))
                .sense(Sense::click()),
        );
        let mut resp = box_resp.union(text_resp);
        if enabled && resp.clicked() {
            *value = !*value;
            resp.mark_changed();
        }
        if enabled && resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Space)) {
            *value = !*value;
            resp.mark_changed();
        }
        let hovered = enabled && resp.hovered();
        let focused = resp.has_focus();
        let fill = if *value {
            if hovered {
                theme::mix(theme::accent(), Color32::WHITE, 0.14)
            } else {
                theme::accent()
            }
        } else if hovered {
            theme::card_hover()
        } else {
            theme::field()
        };
        let border = if *value {
            theme::accent()
        } else if hovered || focused {
            theme::stroke_strong()
        } else {
            theme::stroke()
        };
        let border = if focused { theme::accent() } else { border };
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(theme::radius_control()),
            fill,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        if *value {
            draw_icon(
                p,
                rect.shrink(3.0),
                Icon::Done,
                theme::on_accent(),
            );
        }
        resp
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn ping_text(ping: Option<u64>) -> (String, Color32) {
    match ping {
        Some(ms) if ms < 80 => (format!("{ms} мс"), theme::ok()),
        Some(ms) if ms < 200 => (format!("{ms} мс"), theme::warn()),
        Some(ms) => (format!("{ms} мс"), theme::danger()),
        None => ("—".into(), theme::text_faint()),
    }
}

/// Цвет задержки сервиса: до 300 мс — норма, до 1000 — внимание, дальше — плохо.
pub fn latency_color(ms: u64) -> Color32 {
    if ms < 300 {
        theme::ok()
    } else if ms < 1000 {
        theme::warn()
    } else {
        theme::danger()
    }
}

pub fn mode_label(mode: crate::core::config::VpnMode) -> &'static str {
    use crate::core::config::VpnMode;
    match mode {
        VpnMode::Split => "раздельный",
        VpnMode::Full => "полный",
        VpnMode::ProxyOnly => "только прокси",
    }
}
