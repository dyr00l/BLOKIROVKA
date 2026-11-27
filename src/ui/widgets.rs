//! Визуальные примитивы BLOKIROVKA: карточки, пилюли, иконки, навигация.
//!
//! Новые экраны собираются только из этих примитивов — так отступы,
//! скругления и цвета остаются едиными (см. `theme.rs`).
//!
//! Все иконки рисуются линиями (`ui::icons`), поэтому интерфейс не зависит
//! от того, какой шрифт иконок установлен в Windows.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use egui::epaint::Shape;

use crate::core::health::HealthLevel;
use crate::core::runtime::{SubState, Subsystem};
use crate::theme;

/// Иконки приложения. Рисуются линиями на сетке 24×24 (см. `ui::icons`),
/// поэтому стиль один на всех экранах.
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
    RadioOn,
    RadioOff,
    Done,
    Share,
    Paste,
    More,
    ExpandLess,
    AddCircle,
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

/// Базовая карточка: форма, отступы и рамка — из общей геометрии.
///
/// Новый стиль: поверхность чуть светлее фона, волосяная рамка и большой
/// внутренний отступ. Тени отключены — глубину даёт только разница тонов.
pub fn card_frame() -> egui::Frame {
    let shape = theme::shape();
    let stroke = if shape.border > 0.0 {
        Stroke::new(shape.border, theme::stroke())
    } else {
        Stroke::NONE
    };
    let mut frame = egui::Frame::new()
        .fill(theme::card())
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
    let painter = ui.painter().clone();
    let result = card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
    // Верхний блик в 1 px: поверхность выглядит стеклянной, а не крашеной.
    top_highlight(&painter, result.response.rect, theme::radius_card() as f32);
    result
}

/// Карточка без обводки с цветной подложкой — для плашек внимания: цвет
/// отделяет блок от холста, рамка только спорит с ним.
pub fn card_tinted(
    ui: &mut Ui,
    tint: Color32,
    amount: f32,
    add: impl FnOnce(&mut Ui),
) -> egui::InnerResponse<()> {
    let painter = ui.painter().clone();
    let shape = theme::shape();
    let result = egui::Frame::new()
        .fill(theme::mix(theme::card(), tint, amount))
        .corner_radius(CornerRadius::same(shape.radius_card))
        .inner_margin(egui::Margin::symmetric(shape.pad_x, shape.pad_y))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
    top_highlight(&painter, result.response.rect, theme::radius_card() as f32);
    result
}

/// Тонкая светлая линия по верхней кромке скруглённого прямоугольника.
pub fn top_highlight(painter: &egui::Painter, rect: Rect, radius: f32) {
    let inset = radius.min(rect.width() * 0.5);
    painter.line_segment(
        [
            Pos2::new(rect.left() + inset, rect.top() + 0.5),
            Pos2::new(rect.right() - inset, rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, theme::overlay(9)),
    );
}

/// Мягкое свечение под элементом (приём Raycast): радиальный градиент из
/// одного меша. Одна отрисовка, честное затухание к краю.
pub fn aura(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    aura_strength(painter, center, radius, color, 14);
}

/// То же свечение с явной силой: 0…255. Больше 24 не нужно — на почти чёрном
/// фоне даже слабое пятно читается как «покрашено».
pub fn aura_strength(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    color: Color32,
    alpha: u8,
) {
    // На светлой бумаге то же свечение читается как грязное пятно: гасим.
    let alpha = if theme::is_light() {
        (alpha as f32 * 0.4) as u8
    } else {
        alpha
    };
    const SEGMENTS: usize = 48;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(
        center,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
    );
    for i in 0..=SEGMENTS {
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin()),
            Color32::TRANSPARENT,
        );
    }
    for i in 0..SEGMENTS {
        mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
    }
    painter.add(Shape::mesh(mesh));
}

/// Обводка скруглённого прямоугольника: по точке на каждые несколько
/// градусов дуги. По ней строится один меш с цветом в каждой вершине — так
/// градиент остаётся гладким, без полос на стыках прямоугольников.
fn rounded_outline(rect: Rect, radius: f32, segments: usize) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let r = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    if r < 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let corners = [
        (Pos2::new(rect.left() + r, rect.top() + r), PI),
        (Pos2::new(rect.right() - r, rect.top() + r), PI + FRAC_PI_2),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), FRAC_PI_2),
    ];
    let mut points = Vec::with_capacity(corners.len() * (segments + 1));
    for (center, start) in corners {
        for i in 0..=segments {
            let angle = start + FRAC_PI_2 * (i as f32 / segments as f32);
            points.push(Pos2::new(
                center.x + r * angle.cos(),
                center.y + r * angle.sin(),
            ));
        }
    }
    points
}

/// Заливка скруглённого прямоугольника вертикальным градиентом. Один меш с
/// цветом на вершинах: нет полосок и швов, углы остаются гладкими.
pub fn vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let points = rounded_outline(rect, radius, 10);
    let color_at = |p: Pos2| {
        let t = if rect.height() <= 1.0 {
            0.0
        } else {
            ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0)
        };
        theme::mix(top, bottom, t)
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for p in &points {
        mesh.colored_vertex(*p, color_at(*p));
    }
    let count = points.len() as u32;
    for i in 0..count {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % count);
    }
    painter.add(Shape::mesh(mesh));
}

/// Кнопка-пилюля с акцентным градиентом: главное действие экрана. Обводки
/// нет — объём даёт только градиент и светлая кромка сверху.
pub fn gradient_pill(painter: &egui::Painter, rect: Rect, from: Color32, to: Color32) {
    vertical_gradient(painter, rect, rect.height() * 0.5, from, to);
    top_highlight(painter, rect, rect.height() * 0.5);
}

/// Заголовок экрана: маленькая прописная строка, крупное имя раздела и
/// подпись. Высота фиксированная — экран не «дышит» при смене состояния.
///
/// Раньше название было строкой 15 px в одну линию с подписью: разделы
/// выглядели как пункты списка. Теперь у каждого экрана есть собственная
/// шапка, а действия стоят справа от неё.
pub fn screen_header(
    ui: &mut Ui,
    eyebrow: &str,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if !eyebrow.is_empty() {
                ui.label(
                    egui::RichText::new(eyebrow)
                        .font(theme::medium(10.5))
                        .color(theme::text_faint()),
                );
            }
            if !title.is_empty() {
                ui.label(
                    egui::RichText::new(title)
                        .font(theme::display(32.0))
                        .color(theme::text()),
                );
            }
            if !subtitle.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(subtitle)
                        .size(12.5)
                        .color(theme::text_faint()),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
}

/// Компактный вариант шапки — для экранов без надзаголовка.
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    screen_header(ui, "", title, subtitle, right);
}

/// Заголовок раздела внутри карточки.
pub fn section(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    let shape = theme::shape();
    ui.label(
        egui::RichText::new(title)
            .font(theme::semibold(shape.section_size))
            .color(theme::text()),
    );
    if let Some(s) = subtitle {
        ui.label(egui::RichText::new(s).size(11.5).color(theme::text_faint()));
        ui.add_space(2.0);
    }
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(11.0).color(theme::text_faint()));
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(13.0).color(theme::text_dim()));
}

/// Нейтральная пилюля-чип: тонкая рамка, цвет только у текста.
pub fn pill(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    // Рисуем вручную: Frame внутри horizontal_wrapped не переносится и
    // растягивает карточку за край, поэтому размер считаем по галлее.
    let text = text.into();
    let galley = ui.painter().layout_no_wrap(
        text,
        theme::medium(11.0),
        color,
    );
    let size = egui::vec2(galley.size().x + 20.0, galley.size().y + 8.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::RADIUS_PILL),
            theme::overlay(4),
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
            .fill(theme::overlay(4))
            .stroke(Stroke::new(1.0_f32, theme::stroke()))
            .corner_radius(CornerRadius::same(theme::RADIUS_PILL))
            .min_size(Vec2::new(0.0, 26.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
    // Ореол делает точку заметной на почти чёрном фоне, не увеличивая её.
    ui.painter()
        .circle_filled(rect.center(), 4.5, color.gamma_multiply(0.22));
    ui.painter().circle_filled(rect.center(), 2.8, color);
}

pub fn kv(ui: &mut Ui, key: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(key).size(12.0).color(theme::text_faint()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(value)
                    .font(theme::medium(12.0))
                    .color(color),
            );
        });
    });
}

/// Пункт навигации: иконка + подпись, мягкая подложка и акцентная черта
/// слева у выбранного раздела.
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
    let (fg, icon_color) = if selected {
        (theme::text(), theme::accent())
    } else {
        (theme::text_faint(), theme::text_faint())
    };
    if selected {
        painter.rect_filled(
            rect,
            CornerRadius::same(theme::radius_control()),
            theme::overlay(7),
        );
        // Акцентная черта: 2×16 px у левого края. Она и есть «выбран» —
        // заливка на весь пункт выглядела бы слишком громко. В свёрнутой
        // панели черта не нужна: там пункт узкий и акцент даёт сама иконка.
        if !collapsed {
            let bar = Rect::from_center_size(
                Pos2::new(rect.left() + 4.0, rect.center().y),
                Vec2::new(2.0, 16.0),
            );
            painter.rect_filled(bar, CornerRadius::same(2), theme::accent());
        }
    } else if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(theme::radius_control()),
            theme::overlay(4),
        );
    }
    let icon_x = if collapsed {
        rect.center().x
    } else {
        rect.left() + 28.0
    };
    let icon_rect = Rect::from_center_size(Pos2::new(icon_x, rect.center().y), Vec2::splat(19.0));
    draw_icon(painter, icon_rect, icon, icon_color);
    if !collapsed {
        painter.text(
            Pos2::new(rect.left() + 50.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            if selected {
                theme::medium(13.5)
            } else {
                FontId::proportional(13.5)
            },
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

/// Мелкий прописной заголовок группы пунктов в боковой панели.
pub fn nav_section(ui: &mut Ui, label: &str) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(label)
            .font(theme::medium(10.0))
            .color(theme::text_faint().gamma_multiply(0.85)),
    );
    ui.add_space(2.0);
}

/// Красивый индикатор ожидания: дуга с закруглёнными концами и точкой,
/// вращающаяся по часовой стрелке. egui-шный Spinner — просто тонкая дуга,
/// на тёмном фоне он почти не читается.
pub fn spinner(ui: &mut Ui, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let time = ui.input(|i| i.time) as f32;
    draw_spinner(ui.painter(), rect, color, time);
    // 30 кадров в секунду: для вращающейся дуги этого достаточно, а лишние
    // перерисовки всего окна на слабых GPU и в удалённом сеансе заметны.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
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
    // Круглые кнопки — заметные: 34 px минимум, иначе на VPN-экране они
    // теряются рядом с крупными карточками.
    let size = size.max(34.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let fill = if hovered {
        hover_color.gamma_multiply(0.14)
    } else {
        theme::field()
    };
    let stroke = if hovered {
        Stroke::new(1.0_f32, hover_color.gamma_multiply(0.55))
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

/// Группа вкладок внутри раздела: текстовые кнопки с акцентной чертой под
/// выбранной. Никаких сегментированных «капсул» — они спорят с карточками.
pub fn tabs(ui: &mut Ui, current: &mut usize, labels: &[&str]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (index, label) in labels.iter().enumerate() {
            let selected = *current == index;
            let color = if selected {
                theme::text()
            } else {
                theme::text_faint()
            };
            let button = egui::Button::new(
                egui::RichText::new(*label)
                    .font(if selected {
                        theme::medium(13.0)
                    } else {
                        egui::FontId::proportional(13.0)
                    })
                    .color(color),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(0))
            .min_size(Vec2::new(0.0, 34.0));
            let resp = ui.add(button);
            if resp.hovered() && !selected {
                ui.painter().rect_filled(
                    resp.rect,
                    CornerRadius::same(8),
                    theme::overlay(4),
                );
            }
            if selected {
                ui.painter().line_segment(
                    [
                        Pos2::new(resp.rect.left() + 10.0, resp.rect.bottom() - 2.0),
                        Pos2::new(resp.rect.right() - 10.0, resp.rect.bottom() - 2.0),
                    ],
                    Stroke::new(1.6_f32, theme::accent()),
                );
            }
            if resp.clicked() {
                *current = index;
            }
        }
    });
}

/// Переключатель: дорожка-пилюля 42×24, бегунок цвета фона.
pub fn switch(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let enabled = ui.is_enabled();
    let (track_w, track_h, knob_r, travel) = (42.0, 24.0, 8.0, 12.0);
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
        let p = ui.painter();
        let bg = if *value {
            theme::accent()
        } else if resp.hovered() && enabled {
            theme::card_hover()
        } else {
            theme::field()
        };
        let border = if *value {
            theme::accent()
        } else if resp.hovered() && enabled {
            theme::stroke_strong()
        } else {
            theme::stroke()
        };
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
    if busy {
        let time = ui.input(|i| i.time) as f32;
        draw_spinner(
            ui.painter(),
            rect.shrink(12.0),
            theme::accent(),
            time,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        return false;
    }
    let color = if on { theme::danger() } else { theme::accent() };
    let hovered = resp.hovered();
    let painter = ui.painter();
    // Круглая кнопка без обводки: объём даёт только мягкая заливка.
    painter.circle_filled(
        rect.center(),
        22.5,
        if on {
            color.gamma_multiply(0.12)
        } else if hovered {
            theme::overlay(8)
        } else {
            theme::overlay(4)
        },
    );
    draw_icon(painter, rect.shrink(13.0), Icon::Power, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if on { "Выключить" } else { "Включить" })
        .clicked()
}

/// Кнопка: пилюля высотой 38. `filled` — акцентная (primary), иначе —
/// прозрачная с волосяной рамкой.
///
/// Рисуем вручную, чтобы нажатие было видно: фон темнеет, текст смещается на
/// 1 px. Со стандартной кнопкой egui на тёмной теме это почти незаметно.
pub fn action_button(ui: &mut Ui, text: &str, accent: Color32, filled: bool) -> bool {
    let fg = if filled {
        theme::on_accent()
    } else if accent == theme::danger() || accent == theme::warn() {
        accent
    } else {
        theme::text()
    };
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        theme::medium(12.5),
        fg,
    );
    let size = Vec2::new(galley.size().x + 34.0, theme::control_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();

    let base = if filled {
        accent
    } else if hovered {
        theme::overlay(7)
    } else {
        Color32::TRANSPARENT
    };
    let fill = if pressed {
        theme::mix(base, Color32::BLACK, 0.16)
    } else if hovered && filled {
        theme::mix(base, Color32::WHITE, 0.10)
    } else {
        base
    };
    let stroke = if filled {
        Stroke::NONE
    } else if hovered {
        Stroke::new(1.0_f32, theme::stroke_strong())
    } else {
        Stroke::new(1.0_f32, theme::stroke())
    };
    let radius = theme::button_radius();
    let painter = ui.painter();
    if filled {
        let top = if hovered {
            theme::mix(accent, Color32::WHITE, 0.10)
        } else {
            accent
        };
        gradient_pill(painter, rect, top, theme::mix(top, Color32::BLACK, 0.16));
    } else {
        painter.rect(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside);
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
        theme::medium(12.5),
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
        if filled { accent.gamma_multiply(0.75) } else { theme::card() },
        Stroke::new(1.0_f32, theme::stroke()),
        StrokeKind::Inside,
    );
    draw_spinner(painter, spinner_rect, fg, time);
    painter.galley(
        Pos2::new(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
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

/// Крупная карточка подсистемы: поверхность, волосяная рамка, иконка в
/// квадрате. Включённая получает мягкую акцентную подложку, но не «светофор».
pub fn action_card(ui: &mut Ui, width: f32, data: &CardData<'_>) -> Response {
    let height = 158.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter().with_clip_rect(rect.expand(1.0));
    let radius = CornerRadius::same(theme::radius_card());

    let border = if data.active {
        if data.state_color == theme::danger() {
            theme::tint(theme::danger(), 150)
        } else if data.state_color == theme::warn() {
            theme::tint(theme::warn(), 150)
        } else {
            theme::tint(data.accent, 110)
        }
    } else if hovered {
        theme::stroke_strong()
    } else {
        theme::stroke()
    };
    let bg = if data.active {
        theme::mix(theme::card_hover(), data.accent, 0.06)
    } else if hovered {
        theme::card_hover()
    } else {
        theme::card()
    };
    if data.active {
        vertical_gradient(&painter, rect, radius.nw as f32, bg, theme::card());
    } else {
        painter.rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
    if data.active {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        top_highlight(&painter, rect, radius.nw as f32);
    }

    // Иконка в собственном квадрате: без заливки, только тонкая рамка.
    let icon_box = Rect::from_min_size(rect.min + Vec2::new(18.0, 16.0), Vec2::splat(44.0));
    painter.rect(
        icon_box,
        CornerRadius::same(14),
        if data.active {
            data.accent.gamma_multiply(0.10)
        } else {
            Color32::TRANSPARENT
        },
        Stroke::new(
            1.0_f32,
            if data.active {
                theme::tint(data.accent, 70)
            } else {
                theme::stroke()
            },
        ),
        StrokeKind::Inside,
    );
    draw_icon(
        &painter,
        icon_box.shrink(12.0),
        data.icon,
        if data.active {
            data.accent
        } else {
            theme::text_dim()
        },
    );

    // Стрелка появляется по наведению — карточка читается как переход.
    if hovered {
        draw_icon(
            &painter,
            Rect::from_center_size(
                Pos2::new(rect.right() - 26.0, rect.top() + 26.0),
                Vec2::splat(16.0),
            ),
            Icon::ChevronRight,
            theme::text_dim(),
        );
    }

    painter.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 78.0),
        Align2::LEFT_TOP,
        data.title,
        theme::semibold(17.0),
        theme::text(),
    );
    painter.circle_filled(
        Pos2::new(rect.left() + 22.0, rect.top() + 112.0),
        3.2,
        data.state_color,
    );
    painter.text(
        Pos2::new(rect.left() + 34.0, rect.top() + 104.0),
        Align2::LEFT_TOP,
        data.state,
        FontId::proportional(12.0),
        theme::text_dim(),
    );
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 130.0),
        Align2::LEFT_TOP,
        crate::util::clamp_text(data.detail, detail_limit(width)),
        FontId::proportional(11.0),
        theme::text_faint(),
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(data.detail)
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    super::icons::draw(painter, rect, icon, color);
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
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        theme::overlay(4),
        Stroke::new(1.0_f32, theme::stroke()),
        StrokeKind::Inside,
    );
    draw_icon(&ui.painter().clone(), rect.shrink(size * 0.28), icon, color);
}

/// Значок на мягкой подложке без рамки, сам щит залит цветом. Для плашек
/// внимания: такой знак виден сразу, а не читается как ещё одна строка.
pub fn icon_badge_filled(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        CornerRadius::same(10),
        theme::tint(color, 26),
    );
    super::icons::draw_shield_filled(
        &painter,
        rect.shrink(size * 0.26),
        color,
        theme::card(),
    );
}

pub fn divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 17.0), Sense::hover());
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
            CornerRadius::same(6),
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
