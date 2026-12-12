//! Визуальные примитивы BLOKIROVKA: карточки, пилюли, иконки, навигация.
//!
//! Новые экраны собираются только из этих примитивов - так отступы,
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
    Copy,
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

/// Базовая карточка: форма, отступы и рамка - из общей геометрии.
///
/// Новый стиль: поверхность чуть светлее фона, волосяная рамка и большой
/// внутренний отступ. Тени отключены - глубину даёт только разница тонов.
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

/// Карточка на всю ширину колонки - одинаковая ширина у всех блоков экрана.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> egui::InnerResponse<()> {
    let result = card_frame().show(ui, |ui| {
        let w = ui.available_width();
        ui.set_min_width(w);
        ui.set_max_width(w);
        add(ui);
    });
    result
}

/// Карточка без обводки с цветной подложкой - для плашек внимания: цвет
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
            let w = ui.available_width();
            ui.set_min_width(w);
            ui.set_max_width(w);
            add(ui);
        });
    top_highlight(&painter, result.response.rect, theme::radius_card() as f32);
    result
}

/// Главная карточка «Подключено» для разделов VPN / Zapret / TgWsProxy:
/// спокойный монотонный фон (при работе - мягкий оттенок статуса) без градиента.
pub fn card_hero(
    ui: &mut Ui,
    accent: Color32,
    active: bool,
    add: impl FnOnce(&mut Ui),
) -> egui::InnerResponse<()> {
    let shape = theme::shape();
    let radius = shape.radius_card as f32;
    let fill = if active {
        theme::mix(
            theme::card(),
            accent,
            if theme::is_light() { 0.08 } else { 0.12 },
        )
    } else {
        theme::card()
    };
    let result = egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(shape.radius_card))
        .inner_margin(egui::Margin::symmetric(shape.pad_x, 16))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
    if active {
        top_highlight(ui.painter(), result.response.rect, radius);
    }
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

/// То же свечение с явной силой: 0…255. Больше 24 не нужно - на почти чёрном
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
    const SEGMENTS: usize = 20;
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
/// градусов дуги. По ней строится один меш с цветом в каждой вершине - так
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

/// Строит один сглаженный меш с внешней 0.85 px полупрозрачной AA-каймой,
/// чтобы скруглённые градиентные кнопки и карточки были гладкими без «лесенки».
fn build_gradient_mesh(
    rect: Rect,
    radius: f32,
    horizontal: bool,
    from: Color32,
    to: Color32,
) -> Option<egui::Mesh> {
    if rect.width() <= 1.5 || rect.height() <= 1.5 {
        return None;
    }
    let inner_rect = rect.shrink(0.4);
    let outer_rect = rect.expand(0.45);
    let inner_pts = rounded_outline(inner_rect, (radius - 0.4).max(0.0), 16);
    let outer_pts = rounded_outline(outer_rect, radius + 0.45, 16);
    if inner_pts.len() != outer_pts.len() || inner_pts.is_empty() {
        return None;
    }
    let color_at = |p: Pos2| {
        let t = if horizontal {
            if rect.width() <= 1.0 {
                0.0
            } else {
                ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
            }
        } else if rect.height() <= 1.0 {
            0.0
        } else {
            ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0)
        };
        theme::mix(from, to, t)
    };
    let mut mesh = egui::Mesh::default();
    let count = inner_pts.len() as u32;
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for p in &inner_pts {
        mesh.colored_vertex(*p, color_at(*p));
    }
    for p in &outer_pts {
        let c = color_at(*p);
        mesh.colored_vertex(*p, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 0));
    }
    let outer_base = 1 + count;
    for i in 0..count {
        let next = (i + 1) % count;
        mesh.add_triangle(0, 1 + i, 1 + next);
        mesh.add_triangle(1 + i, outer_base + i, outer_base + next);
        mesh.add_triangle(1 + i, outer_base + next, 1 + next);
    }
    Some(mesh)
}

/// Заливка скруглённого прямоугольника вертикальным сглаженным градиентом.
pub fn vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    if let Some(mesh) = build_gradient_mesh(rect, radius, false, top, bottom) {
        painter.add(Shape::mesh(mesh));
    }
}

/// Заливка скруглённого прямоугольника горизонтальным сглаженным градиентом
/// (например, тёмный слева → зелёный справа).
pub fn horizontal_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    left: Color32,
    right: Color32,
) {
    if let Some(mesh) = build_gradient_mesh(rect, radius, true, left, right) {
        painter.add(Shape::mesh(mesh));
    }
}

/// Кнопка-пилюля с гладким горизонтальным градиентом без обводки.
pub fn gradient_pill(painter: &egui::Painter, rect: Rect, from: Color32, to: Color32) {
    horizontal_gradient(painter, rect, rect.height() * 0.5, from, to);
}

/// Заголовок экрана: маленькая прописная строка, крупное имя раздела и
/// подпись. Высота фиксированная - экран не «дышит» при смене состояния.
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
                    egui::RichText::new(crate::i18n::tr_dyn(eyebrow).as_ref())
                        .font(theme::medium(10.5))
                        .color(theme::text_faint()),
                );
            }
            if !title.is_empty() {
                ui.label(
                    egui::RichText::new(crate::i18n::tr_dyn(title).as_ref())
                        .font(theme::display(32.0))
                        .color(theme::text()),
                );
            }
            if !subtitle.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(crate::i18n::tr_dyn(subtitle).as_ref())
                        .size(12.5)
                        .color(theme::text_faint()),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
}


/// Заголовок раздела внутри карточки.
pub fn section(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.label(
        egui::RichText::new(crate::i18n::tr_dyn(title).as_ref())
            .font(theme::semibold(theme::shape().section_size))
            .color(theme::text()),
    );
    if let Some(s) = subtitle {
        ui.label(
            egui::RichText::new(crate::i18n::tr_dyn(s).as_ref())
                .size(11.5)
                .color(theme::text_faint()),
        );
        ui.add_space(2.0);
    }
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    let text = text.into();
    ui.label(
        egui::RichText::new(crate::i18n::tr_dyn(&text).as_ref())
            .size(11.0)
            .color(theme::text_faint()),
    );
}

/// Пилюля без внешней обводки (для пинга и протокола в карточке VPN).
pub fn pill_plain(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    let text = text.into();
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tr_dyn(&text).into_owned(),
        theme::medium(11.0),
        color,
    );
    let size = egui::vec2(galley.size().x + 16.0, galley.size().y + 6.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            CornerRadius::same(theme::RADIUS_PILL),
            theme::overlay(5),
        );
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    response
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


/// То же, но умеет сворачиваться до одной иконки: подпись уходит в подсказку.
pub fn nav_item_state(
    ui: &mut Ui,
    selected: bool,
    icon: Icon,
    label: &str,
    collapsed: bool,
) -> bool {
    nav_item_animated(ui, selected, icon, label, if collapsed { 0.0 } else { 1.0 })
}

/// Пункт навигации с плавным раскрытием: иконка всегда остаётся на одной
/// координате по X, а текст мягко появляется при разворачивании панели.
pub fn nav_item_animated(
    ui: &mut Ui,
    selected: bool,
    icon: Icon,
    label: &str,
    open_t: f32,
) -> bool {
    let collapsed = open_t < 0.08;
    let width = ui.available_width();
    let height = theme::nav_height();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter().with_clip_rect(rect);
    let (fg, icon_color) = if selected {
        (theme::accent(), theme::accent())
    } else {
        (theme::text_faint(), theme::text_faint())
    };
    if selected {
        painter.rect_filled(
            rect,
            CornerRadius::same(theme::radius_control()),
            theme::overlay(7),
        );
    } else if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(theme::radius_control()),
            theme::overlay(7),
        );
    }
    // Фиксированный X по центру свёрнутой колонки - иконки не «прыгают» при клике.
    // Все иконки левой панели заключены в мягкие квадраты без внешней обводки.
    let pad_x = theme::shape().nav_pad_x as f32;
    let icon_x = rect.left() + (theme::NAV_W_COLLAPSED - pad_x * 2.0) * 0.5;
    let box_rect = Rect::from_center_size(Pos2::new(icon_x, rect.center().y), Vec2::splat(30.0));
    let box_fill = if selected {
        theme::tint(theme::accent(), 32)
    } else if resp.hovered() {
        theme::overlay(22)
    } else {
        theme::overlay(15)
    };
    painter.rect_filled(box_rect, CornerRadius::same(8), box_fill);
    draw_icon(
        &painter,
        Rect::from_center_size(box_rect.center(), Vec2::splat(16.0)),
        icon,
        icon_color,
    );
    let text_alpha = ((open_t - 0.18) / 0.82).clamp(0.0, 1.0);
    if text_alpha > 0.01 {
        painter.text(
            Pos2::new(rect.left() + 40.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::medium(13.0),
            fg.gamma_multiply(text_alpha),
        );
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if collapsed && resp.hovered() {
        instant_tooltip(
            ui,
            box_rect,
            ("nav_instant_tip", label),
            label,
        );
    }
    resp.clicked()
}

/// Мгновенный тултип ровно сверху над элементом при наведении.
pub fn instant_tooltip(
    ui: &Ui,
    anchor: Rect,
    id_salt: impl std::hash::Hash,
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    let tip_pos = Pos2::new(anchor.center().x, (anchor.top() - 6.0).max(26.0));
    egui::Area::new(ui.id().with(id_salt))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(tip_pos)
        .constrain_to(ui.ctx().screen_rect().shrink(4.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme::bg_raised())
                .stroke(Stroke::new(1.0_f32, theme::stroke_strong()))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    // Без переноса: у края экрана подсказка сжималась и
                    // разваливалась на «Разверн/уть».
                    let galley = ui.painter().layout_no_wrap(
                        text.to_owned(),
                        theme::medium(12.0),
                        theme::text(),
                    );
                    ui.set_min_size(galley.size());
                    ui.painter().galley(ui.cursor().min, galley, theme::text());
                });
        });
}


/// Красивый индикатор ожидания: дуга с закруглёнными концами и точкой,
/// вращающаяся по часовой стрелке. egui-шный Spinner - просто тонкая дуга,
/// на тёмном фоне он почти не читается.
pub fn spinner(ui: &mut Ui, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let time = ui.input(|i| i.time) as f32;
    draw_spinner(ui.painter(), rect, color, time);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
    resp
}

pub fn draw_spinner(painter: &egui::Painter, rect: Rect, color: Color32, time: f32) {
    let radius = (rect.width().min(rect.height()) * 0.5 - 2.0).max(2.0);
    let center = rect.center();
    // Едва заметное кольцо-дорожка: голова кометы не висит в пустоте.
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.4_f32, color.gamma_multiply(0.10)),
    );

    // Комета: голова ярче, хвост плавно гаснет и сужается. Отрезки рисуются
    // по одному, поэтому нет «рывка» на стыке дуги, как у одной длинной линии.
    let head = time * 2.8;
    let tail = 2.4_f32;
    let steps = 40;
    let mut prev: Option<Pos2> = None;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = head - tail * (1.0 - t);
        let p = Pos2::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        );
        if let Some(q) = prev {
            let alpha = t.powf(1.6);
            painter.line_segment(
                [q, p],
                Stroke::new(1.0 + 1.4 * t, color.gamma_multiply(alpha)),
            );
        }
        prev = Some(p);
    }
    if let Some(p) = prev {
        painter.circle_filled(p, 1.8, color);
    }
}

/// Кнопка-иконка без фона: для сворачивания панели и заголовков.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hov_t = ui.ctx().animate_bool_with_time(
        resp.id.with("icon_btn_hov"),
        resp.hovered(),
        0.15,
    );
    if hov_t > 0.01 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            theme::card_hover().linear_multiply(hov_t),
        );
    }
    draw_icon(
        ui.painter(),
        rect.shrink(size * 0.24),
        icon,
        theme::mix(theme::text_dim(), theme::text(), hov_t),
    );
    if resp.hovered() && !tooltip.is_empty() {
        instant_tooltip(ui, rect, (resp.id, "icon_tip"), tooltip);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Крупная круглая кнопка подключения в стиле Happ / Hiddify (`86 px`):
/// мягкий ореол, анимация заливки, спиннер при запуске/остановке и иконка питания.
pub fn power_orb(
    ui: &mut Ui,
    id_salt: &str,
    active: bool,
    busy: bool,
    orb_color: Color32,
    _tooltip: &str,
) -> bool {
    let orb_size = 76.0;
    let (orb_rect, orb_resp) =
        ui.allocate_exact_size(Vec2::splat(orb_size), Sense::click());
    let anim_t = ui.ctx().animate_bool_with_time(
        ui.id().with(id_salt),
        active,
        0.22,
    );
    let busy_t = ui.ctx().animate_bool_with_time(
        ui.id().with((id_salt, "busy")),
        busy,
        0.22,
    );
    let hov_t = ui.ctx().animate_bool_with_time(
        ui.id().with((id_salt, "hov")),
        orb_resp.hovered(),
        0.16,
    );
    let p = ui.painter();
    let center = orb_rect.center();
    let halo_col = orb_color.gamma_multiply(0.10 + 0.08 * anim_t);
    p.circle_filled(center, orb_size * 0.5, halo_col);
    let rest_bg = theme::mix(theme::card(), orb_color, 0.14 * anim_t);
    let hov_bg = theme::mix(theme::card(), orb_color, 0.22);
    let inner_bg = if orb_resp.is_pointer_button_down_on() {
        theme::mix(theme::card(), orb_color, 0.28)
    } else {
        theme::mix(rest_bg, hov_bg, hov_t)
    };
    p.circle_filled(center, orb_size * 0.43, inner_bg);
    p.circle_stroke(
        center,
        orb_size * 0.43,
        Stroke::new(
            2.0_f32,
            theme::mix(theme::stroke_strong(), orb_color, anim_t.max(0.25)),
        ),
    );
    if busy_t > 0.01 {
        let ease = busy_t * busy_t * (3.0 - 2.0 * busy_t);
        draw_spinner(
            p,
            orb_rect.shrink(6.0),
            orb_color.linear_multiply(ease),
            ui.input(|i| i.time) as f32,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    draw_icon(
        p,
        Rect::from_center_size(center, Vec2::splat(28.0)),
        Icon::Power,
        if active { orb_color } else { theme::text_dim() },
    );
    orb_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Круглая кнопка-иконка: обновление, «поделиться», удаление, шеврон.
/// В отличие от `icon_button` у неё есть фон и контур, поэтому она читается
/// как отдельное действие в строке заголовка карточки.
pub fn round_icon_button(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    round_icon_button_impl(ui, icon, size, tooltip, theme::text_dim(), false, false)
}

/// Круглая кнопка, которая крутит спиннер пока `spinning == true`.
pub fn round_icon_button_spinning(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    tooltip: &str,
    spinning: bool,
) -> bool {
    round_icon_button_impl(ui, icon, size, tooltip, theme::text_dim(), false, spinning)
}

/// То же, но с красным акцентом при наведении - для удаления.
pub fn round_icon_button_danger(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    round_icon_button_impl(ui, icon, size, tooltip, theme::danger(), false, false)
}

/// Круглая кнопка с чёрным фоном без рамки (для верхней панели героя VPN).
pub fn round_icon_button_dark(ui: &mut Ui, icon: Icon, size: f32, tooltip: &str) -> bool {
    round_icon_button_impl(ui, icon, size, tooltip, Color32::WHITE, true, false)
}

pub(super) fn dark_button_colors(hovered: bool, pressed: bool) -> (Color32, Stroke, Color32) {
    let fill = if theme::is_light() {
        if pressed {
            theme::mix(theme::field(), Color32::BLACK, 0.14)
        } else if hovered {
            theme::card_hover()
        } else {
            theme::field()
        }
    } else if pressed {
        Color32::from_rgb(0x10, 0x12, 0x17)
    } else if hovered {
        Color32::from_rgb(0x1E, 0x22, 0x2B)
    } else {
        Color32::from_rgb(0x15, 0x18, 0x1F)
    };
    let stroke = Stroke::new(
        1.0_f32,
        if theme::is_light() {
            if hovered {
                theme::stroke_strong()
            } else {
                theme::stroke()
            }
        } else if hovered {
            Color32::from_rgb(0x3D, 0x43, 0x52)
        } else {
            Color32::from_rgb(0x28, 0x2D, 0x38)
        },
    );
    let fg = if hovered {
        theme::text()
    } else {
        theme::text_dim()
    };
    (fill, stroke, fg)
}

fn round_icon_button_impl(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    tooltip: &str,
    hover_color: Color32,
    black_bg: bool,
    spinning: bool,
) -> bool {
    let size = size.max(34.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let hov_t = ui.ctx().animate_bool_with_time(
        resp.id.with("rib_hov"),
        hovered,
        0.16,
    );
    let (fill, stroke, icon_col) = if black_bg {
        let (f0, st0, fg0) = dark_button_colors(false, false);
        let (f1, st1, fg1) = dark_button_colors(true, pressed);
        (
            theme::mix(f0, f1, hov_t),
            Stroke::new(1.0_f32, theme::mix(st0.color, st1.color, hov_t)),
            theme::mix(fg0, fg1, hov_t),
        )
    } else {
        let f = theme::mix(theme::card_hover(), hover_color.gamma_multiply(0.14), hov_t);
        let st = Stroke::new(
            1.0_f32,
            theme::mix(theme::stroke(), hover_color.gamma_multiply(0.55), hov_t),
        );
        (f, st, theme::mix(theme::text_dim(), hover_color, hov_t))
    };
    let painter = ui.painter();
    painter.circle(rect.center(), (size * 0.5 - 0.5).max(1.0), fill, stroke);
    let inner = rect.shrink(size * 0.25);
    if spinning {
        let t = ui.input(|i| i.time) as f32;
        draw_spinner(painter, inner, theme::accent(), t);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    } else {
        draw_icon(painter, inner, icon, icon_col);
    }
    if hovered && !tooltip.is_empty() {
        instant_tooltip(
            ui,
            rect,
            (resp.id, "rib_tip"),
            tooltip,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Группа вкладок внутри раздела: текстовые кнопки с акцентной чертой под
/// выбранной. Никаких сегментированных «капсул» - они спорят с карточками.
pub fn tabs(ui: &mut Ui, current: &mut usize, labels: &[&str]) {
    let underline_id = ui.id().with("tabs_underline");
    let mut rects: Vec<Rect> = Vec::new();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (index, label) in labels.iter().enumerate() {
            let selected = *current == index;
            let color = if selected {
                theme::accent()
            } else {
                theme::text_faint()
            };
            let button = egui::Button::new(
                egui::RichText::new(crate::i18n::tr_dyn(label).as_ref())
                    .font(theme::medium(13.0))
                    .color(color),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(0))
            .min_size(Vec2::new(0.0, 34.0));
            let resp = ui.add(button);
            rects.push(resp.rect);
            if resp.hovered() && !selected {
                ui.painter().rect_filled(
                    resp.rect,
                    CornerRadius::same(8),
                    theme::overlay(4),
                );
            }
            if resp.clicked() {
                *current = index;
            }
        }
    });
    // Черта выбранной вкладки плавно скользит к ней, а не телепортируется.
    let selected = (*current).min(labels.len().saturating_sub(1));
    if let Some(rect) = rects.get(selected) {
        let target_x = rect.left() + 10.0;
        let target_w = (rect.width() - 20.0).max(0.0);
        let x = ui.ctx().animate_value_with_time(underline_id.with("x"), target_x, 0.18);
        let w = ui.ctx().animate_value_with_time(underline_id.with("w"), target_w, 0.18);
        ui.painter().line_segment(
            [
                Pos2::new(x, rect.bottom() - 2.0),
                Pos2::new(x + w, rect.bottom() - 2.0),
            ],
            Stroke::new(1.6_f32, theme::accent()),
        );
    }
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
                egui::RichText::new(crate::i18n::tr_dyn(label).as_ref())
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


/// То же, но пока подсистема запускается/останавливается - спиннер и никаких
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
        .clicked()
}

pub(super) fn accent_button_colors(
    accent: Color32,
    hovered: bool,
    pressed: bool,
) -> (Color32, Stroke, Color32) {
    if theme::is_light() {
        let fill = if pressed {
            theme::mix(accent, Color32::BLACK, 0.14)
        } else if hovered {
            theme::mix(accent, Color32::BLACK, 0.06)
        } else {
            accent
        };
        return (fill, Stroke::NONE, Color32::WHITE);
    }
    let mix_amt = if pressed {
        0.18
    } else if hovered {
        0.30
    } else {
        0.24
    };
    let fill = theme::mix(Color32::from_rgb(0x11, 0x13, 0x18), accent, mix_amt);
    let stroke = Stroke::new(
        1.0_f32,
        accent.gamma_multiply(if hovered { 0.72 } else { 0.52 }),
    );
    (fill, stroke, theme::text())
}

/// Кнопка: пилюля высотой 38. `filled` - акцентная (primary), иначе -
/// тёмная поверхность с волосяной рамкой в единой палитре экрана.
pub fn action_button(ui: &mut Ui, text: &str, accent: Color32, filled: bool) -> bool {
    let hovered_tmp = false;
    let _ = hovered_tmp;
    let measure_fg = if filled {
        if theme::is_light() {
            Color32::WHITE
        } else {
            theme::text()
        }
    } else if accent == theme::danger() || accent == theme::warn() {
        accent
    } else {
        theme::text()
    };
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tr_dyn(text).into_owned(),
        theme::medium(12.5),
        measure_fg,
    );
    let size = Vec2::new(galley.size().x + 34.0, theme::control_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let hov_t = ui.ctx().animate_bool_with_time(
        resp.id.with("act_btn_hov"),
        hovered,
        0.16,
    );

    let radius = theme::radius_control();
    let (fill, stroke, fg) = if filled {
        let (f0, st0, fg0) = accent_button_colors(accent, false, false);
        let (f1, st1, fg1) = accent_button_colors(accent, true, pressed);
        (
            theme::mix(f0, f1, hov_t),
            Stroke::new(1.0_f32, theme::mix(st0.color, st1.color, hov_t)),
            theme::mix(fg0, fg1, hov_t),
        )
    } else {
        let (f0, st0, bfg0) = dark_button_colors(false, false);
        let (f1, st1, bfg1) = dark_button_colors(true, pressed);
        let fg = if accent == theme::danger() || accent == theme::warn() {
            accent
        } else {
            theme::mix(bfg0, bfg1, hov_t)
        };
        (
            theme::mix(f0, f1, hov_t),
            Stroke::new(1.0_f32, theme::mix(st0.color, st1.color, hov_t)),
            fg,
        )
    };
    ui.painter()
        .rect(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside);
    let shift = if pressed { 1.0 } else { 0.0 };
    ui.painter().galley(
        rect.center() - galley.size() / 2.0 + Vec2::new(0.0, shift),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Смена вкладки внутри экрана без лагающей по-кадровой перерисовки прозрачности.
pub fn tab_transition(_ui: &mut Ui, _id_salt: &str, _tab: usize, add: impl FnOnce(&mut Ui)) {
    add(_ui);
}

/// Тёмная кнопка в точном стиле круглой кнопки копирования (`field` + тонкая рамка).
/// Контейнер с плавным раскрытием: высота меняется анимацией, контент
/// обрезается клипом. Высота кешируется с прошлого кадра, поэтому в кадр
/// открытия контент рисуется с нулевой высотой, а дальше едет плавно.
pub fn animated_reveal(ui: &mut Ui, id_salt: impl std::hash::Hash, open: bool, add: impl FnOnce(&mut Ui)) {
    let reveal_id = ui.id().with(id_salt);
    let anim = ui.ctx().animate_bool_with_time(reveal_id, open, 0.22);
    if anim <= 0.01 {
        return;
    }
    let cache_id = reveal_id.with("h");
    if anim >= 0.999 {
        let start_y = ui.cursor().top();
        add(ui);
        let used = (ui.cursor().top() - start_y).max(0.0);
        if used > 0.0 {
            ui.ctx().data_mut(|d| d.insert_temp(cache_id, used));
        }
        return;
    }
    let ease = anim * anim * (3.0 - 2.0 * anim);
    let full_h: f32 = ui.ctx().data(|d| d.get_temp(cache_id).unwrap_or(0.0));
    let full = ui.available_width();
    let top = ui.cursor().top();
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(full, 20000.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let reveal_clip = egui::Rect::from_min_max(
        egui::pos2(ui.cursor().min.x, top),
        egui::pos2(ui.cursor().min.x + full, top + full_h * ease),
    );
    child.set_clip_rect(reveal_clip.intersect(ui.clip_rect()));
    child.multiply_opacity(ease);
    add(&mut child);
    let used = child.min_rect().height();
    ui.ctx().data_mut(|d| d.insert_temp(cache_id, used));
    ui.allocate_exact_size(egui::vec2(full, full_h * ease), Sense::hover());
}

/// Плоская кнопка без градиента (однотонная поверхность + мягкая рамка).
pub fn flat_action_button(ui: &mut Ui, text: &str, accent: Color32, active: bool) -> bool {
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tr_dyn(text).into_owned(),
        theme::medium(12.5),
        theme::text(),
    );
    let size = Vec2::new(galley.size().x + 34.0, theme::control_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke, fg) = if active {
        accent_button_colors(accent, hovered, pressed)
    } else {
        dark_button_colors(hovered, pressed)
    };
    let radius = CornerRadius::same((rect.height() * 0.5).floor() as u8);
    ui.painter()
        .rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let shift = if pressed { 1.0 } else { 0.0 };
    ui.painter().galley(
        rect.center() - galley.size() / 2.0 + Vec2::new(0.0, shift),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn dark_action_button(ui: &mut Ui, text: &str) -> bool {
    let hovered_tmp = false;
    let _ = hovered_tmp;
    let text_tr = crate::i18n::tr_dyn(text).into_owned();
    let galley_measure = ui.painter().layout_no_wrap(
        text_tr.clone(),
        theme::medium(12.5),
        theme::text(),
    );
    let size = Vec2::new(galley_measure.size().x + 34.0, theme::control_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let hov_t = ui.ctx().animate_bool_with_time(
        resp.id.with("dark_btn_hov"),
        hovered,
        0.16,
    );
    let (f0, st0, _) = dark_button_colors(false, false);
    let (f1, st1, _) = dark_button_colors(true, pressed);
    let fill = theme::mix(f0, f1, hov_t);
    let stroke = Stroke::new(1.0_f32, theme::mix(st0.color, st1.color, hov_t));
    let fg = theme::text();
    let galley = ui.painter().layout_no_wrap(
        text_tr,
        theme::medium(12.5),
        fg,
    );
    let radius = CornerRadius::same((rect.height() * 0.5).floor() as u8);
    let painter = ui.painter();
    painter.rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let shift = if pressed { 1.0 } else { 0.0 };
    painter.galley(
        rect.center() - galley.size() / 2.0 + Vec2::new(0.0, shift),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Тёмная кнопка со спиннером (в пару к `dark_action_button`).
pub fn dark_action_button_busy(ui: &mut Ui, text: &str, busy: bool) -> bool {
    if !busy {
        return dark_action_button(ui, text);
    }
    let fg = theme::text_dim();
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tr_dyn(text).into_owned(),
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
    let (fill, stroke, _) = dark_button_colors(false, false);
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same((rect.height() * 0.5).floor() as u8),
        fill,
        stroke,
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

/// Кнопка подбора, которая во время работы при наведении превращается в «Отменить».
pub fn dark_action_button_cancelable(
    ui: &mut Ui,
    text: &str,
    cancel_text: &str,
    busy: bool,
) -> bool {
    if !busy {
        return dark_action_button(ui, text);
    }
    let fg_dim = theme::text_dim();
    let fg_cancel = theme::danger();
    let text_tr = crate::i18n::tr_dyn(text).into_owned();
    let cancel_tr = crate::i18n::tr_dyn(cancel_text).into_owned();
    let w_idle = ui
        .painter()
        .layout_no_wrap(text_tr.clone(), theme::medium(12.5), fg_dim)
        .size()
        .x;
    let w_cancel = ui
        .painter()
        .layout_no_wrap(cancel_tr.clone(), theme::medium(12.5), fg_cancel)
        .size()
        .x;
    let size = Vec2::new(w_idle.max(w_cancel) + 56.0, theme::control_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with("cancel_btn_hov"), hovered, 0.16);
    let ease = hov_t * hov_t * (3.0 - 2.0 * hov_t);
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Vec2::splat(14.0),
    );
    let time = ui.input(|i| i.time) as f32;
    let (f0, st0, _) = dark_button_colors(false, false);
    let (f1, st1, _) = dark_button_colors(true, pressed);
    let base_fill = theme::mix(f0, f1, ease);
    let fill = theme::mix(base_fill, theme::mix(base_fill, fg_cancel, 0.14), ease);
    let stroke = Stroke::new(1.0_f32, theme::mix(st0.color, st1.color, ease));
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same((rect.height() * 0.5).floor() as u8),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    if ease < 0.99 {
        draw_spinner(painter, icon_rect, fg_dim.gamma_multiply(1.0 - ease), time);
    }
    if ease > 0.01 {
        draw_icon(painter, icon_rect, Icon::Close, fg_cancel.gamma_multiply(ease));
    }
    if ease < 0.99 {
        let col = fg_dim.gamma_multiply(1.0 - ease);
        let galley = painter.layout_no_wrap(text_tr, theme::medium(12.5), col);
        painter.galley(
            Pos2::new(rect.left() + 34.0, rect.center().y - galley.size().y / 2.0),
            galley,
            col,
        );
    }
    if ease > 0.01 {
        let col = fg_cancel.gamma_multiply(ease);
        let galley = painter.layout_no_wrap(cancel_tr, theme::medium(12.5), col);
        painter.galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            col,
        );
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Однострочное поле ввода высотой в кнопку (34–38 px), без узкой полоски.
pub fn styled_text_edit(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
) -> Response {
    let hint_text = egui::RichText::new(crate::i18n::tr_dyn(hint).as_ref())
        .color(theme::text_faint().gamma_multiply(0.55));
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint_text)
            .desired_width(width)
            .min_size(Vec2::new(width, height))
            .margin(egui::Margin::symmetric(12, ((height - 18.0) * 0.5).round().max(4.0) as i8))
            .vertical_align(egui::Align::Center),
    )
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
        crate::i18n::tr_dyn(text).into_owned(),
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

    // Стрелка появляется по наведению - карточка читается как переход.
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
        crate::i18n::tr_dyn(data.title).as_ref(),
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
        crate::i18n::tr_dyn(data.state).as_ref(),
        FontId::proportional(12.0),
        theme::text_dim(),
    );
    let detail_tr = crate::i18n::tr_dyn(data.detail);
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 130.0),
        Align2::LEFT_TOP,
        crate::util::clamp_text(detail_tr.as_ref(), detail_limit(width)),
        FontId::proportional(11.0),
        theme::text_faint(),
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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

/// Рисует флаг страны по имени сервера в указанном прямоугольнике (без эмодзи).
pub fn draw_flag_for_name(painter: &egui::Painter, rect: Rect, name: &str) {
    draw_flag(painter, rect, crate::util::country_code(name));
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

    let r_all = CornerRadius::same(4);
    let horizontal = |colors: &[Color32]| {
        let h = rect.height() / colors.len() as f32;
        for (i, color) in colors.iter().enumerate() {
            let cr = if colors.len() == 1 {
                r_all
            } else if i == 0 {
                CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }
            } else if i + 1 == colors.len() {
                CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }
            } else {
                CornerRadius::ZERO
            };
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.top() + i as f32 * h),
                    Vec2::new(rect.width(), h + 0.4),
                ),
                cr,
                *color,
            );
        }
    };
    let vertical = |colors: &[Color32]| {
        let w = rect.width() / colors.len() as f32;
        for (i, color) in colors.iter().enumerate() {
            let cr = if colors.len() == 1 {
                r_all
            } else if i == 0 {
                CornerRadius { nw: 4, ne: 0, sw: 4, se: 0 }
            } else if i + 1 == colors.len() {
                CornerRadius { nw: 0, ne: 4, sw: 0, se: 4 }
            } else {
                CornerRadius::ZERO
            };
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + i as f32 * w, rect.top()),
                    Vec2::new(w + 0.4, rect.height()),
                ),
                cr,
                *color,
            );
        }
    };
    let nordic = |bg: Color32, inner: Color32, outer: Color32| {
        painter.rect_filled(rect, r_all, bg);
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
            painter.rect_filled(rect, CornerRadius::same(4), RED);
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
            painter.rect_filled(rect, CornerRadius::same(4), BLUE);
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
                let cr = if i == 0 {
                    CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }
                } else if i + 1 == stripes {
                    CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }
                } else {
                    CornerRadius::ZERO
                };
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left(), rect.top() + i as f32 * h),
                        Vec2::new(rect.width(), h + 0.3),
                    ),
                    cr,
                    if i % 2 == 0 { RED } else { WHITE },
                );
            }
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * 0.42, rect.height() * 0.55)),
                CornerRadius { nw: 4, ne: 0, sw: 0, se: 0 },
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
            painter.rect_filled(rect, CornerRadius::same(4), WHITE);
            painter.circle_filled(rect.center(), rect.height() * 0.30, RED);
        }
        "KR" => {
            painter.rect_filled(rect, CornerRadius::same(4), WHITE);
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
            painter.rect_filled(rect, CornerRadius::same(4), RED);
            painter.circle_filled(
                Pos2::new(rect.left() + rect.width() * 0.24, rect.top() + rect.height() * 0.30),
                rect.height() * 0.12,
                YELLOW,
            );
        }
        "TR" => {
            painter.rect_filled(rect, CornerRadius::same(4), RED);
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
                CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 },
                RED,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.top() + rect.height() * 0.5),
                    Vec2::new(rect.width(), rect.height() * 0.5),
                ),
                CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 },
                WHITE,
            );
            painter.circle_filled(
                Pos2::new(rect.left() + rect.width() * 0.24, rect.top() + rect.height() * 0.26),
                rect.height() * 0.15,
                WHITE,
            );
        }
        "HK" => {
            painter.rect_filled(rect, CornerRadius::same(4), RED);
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
            painter.rect_filled(rect, CornerRadius::same(4), GREEN);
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
            painter.rect_filled(rect, CornerRadius::same(4), BLUE);
            painter.circle_filled(
                Pos2::new(rect.right() - rect.width() * 0.22, rect.center().y),
                rect.height() * 0.10,
                WHITE,
            );
        }
        "GE" => {
            painter.rect_filled(rect, CornerRadius::same(4), WHITE);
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
            painter.rect_filled(rect, CornerRadius::same(4), SKY);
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
            painter.rect_filled(rect, CornerRadius::same(4), WHITE);
            painter.circle_filled(
                Pos2::new(rect.center().x, rect.center().y + rect.height() * 0.05),
                rect.height() * 0.11,
                ORANGE,
            );
        }
        _ => {
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() * 0.5)),
                CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 },
                BLUE,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.top() + rect.height() * 0.5),
                    Vec2::new(rect.width(), rect.height() * 0.5),
                ),
                CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 },
                theme::accent(),
            );
        }
    }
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

/// Логотип приложения в нейтральном квадрате (как на карточке подписки:
/// у v2raytun там лого, а не значок «планеты»).
pub fn logo_badge(ui: &mut Ui, size: f32) {
    let ctx = ui.ctx().clone();
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        theme::overlay(4),
        Stroke::new(1.0_f32, theme::stroke()),
        StrokeKind::Inside,
    );
    crate::platform::icon::draw_logo(&ctx, &ui.painter().clone(), rect.shrink(size * 0.16));
}

/// Значок на залитой подложке: плашка внимания, где иконка должна читаться
/// сразу. Глиф Lucide рисуется цветом холста поверх сплошного квадрата.
pub fn icon_badge_filled(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, CornerRadius::same(10), color);
    draw_icon(
        &painter,
        rect.shrink(size * 0.22),
        Icon::Security,
        theme::bg(),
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
            egui::Label::new(
                egui::RichText::new(crate::i18n::tr_dyn(label).as_ref())
                    .size(13.0)
                    .color(text_color),
            )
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
                rect.shrink(3.5),
                Icon::Check,
                theme::on_accent(),
            );
        }
        resp
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn ping_text_opt(ping: Option<u64>) -> Option<(String, Color32)> {
    ping.map(|ms| {
        let color = if ms < 80 {
            theme::ok()
        } else if ms < 200 {
            theme::warn()
        } else {
            theme::danger()
        };
        if crate::i18n::is_en() {
            (format!("{ms} ms"), color)
        } else {
            (format!("{ms} мс"), color)
        }
    })
}

pub fn ping_text(ping: Option<u64>) -> (String, Color32) {
    ping_text_opt(ping).unwrap_or_else(|| (String::new(), theme::text_faint()))
}

/// Цвет задержки сервиса: до 300 мс - норма, до 1000 - внимание, дальше - плохо.
pub fn latency_color(ms: u64) -> Color32 {
    if ms < 300 {
        theme::ok()
    } else if ms < 1000 {
        theme::warn()
    } else {
        theme::danger()
    }
}


/// Компактная кликабельная пилюля выбора (альтернатива громоздким ComboBox).
pub fn choice_pill(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let anim = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("choice_pill", text)), selected, 0.15);
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tr_dyn(text).into_owned(),
        theme::medium(12.0),
        theme::text(),
    );
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 28.0, 30.0),
        Sense::click(),
    );
    let fill = theme::mix(
        theme::overlay(4),
        theme::mix(theme::card(), theme::accent(), 0.14),
        anim,
    );
    let border = theme::mix(theme::stroke(), theme::tint(theme::accent(), 140), anim);
    let fg = theme::mix(theme::text_dim(), theme::accent(), anim);
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(15),
        fill,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    // Текст: по центру кнопки, на пиктору-полторы ниже геометрической середины.
    painter.galley(
        rect.center() - galley.size() * 0.5 + Vec2::new(0.0, 1.5),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Закруглённая кнопка выбора для настроек (чистка списков, интервал Auto).
pub fn option_button(ui: &mut Ui, selected: bool, text: &str, min_width: f32) -> Response {
    let anim = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("option_btn", text)), selected, 0.14);
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tr_dyn(text).into_owned(),
        theme::medium(12.5),
        theme::text(),
    );
    let width = (galley.size().x + 26.0).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (off_fill, off_stroke, off_fg) = dark_button_colors(hovered, pressed);
    let (on_fill, on_stroke, on_fg) = accent_button_colors(theme::accent(), hovered, pressed);
    let fill = theme::mix(off_fill, on_fill, anim);
    let border_col = theme::mix(off_stroke.color, on_stroke.color, anim);
    let fg = theme::mix(off_fg, on_fg, anim);
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(theme::radius_control()),
        fill,
        Stroke::new(1.0_f32, border_col),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Выделенный закруглённый бейдж «АВТО» для журнала событий.
pub fn auto_log_badge(ui: &mut Ui) {
    let text = if crate::i18n::is_en() { "AUTO" } else { "АВТО" };
    let fg = theme::accent();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::semibold(9.5), fg);
    let size = Vec2::new(46.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(theme::RADIUS_PILL),
            theme::tint(theme::accent(), 26),
            Stroke::new(1.0_f32, theme::tint(theme::accent(), 90)),
            StrokeKind::Inside,
        );
        p.galley(rect.center() - galley.size() * 0.5 + Vec2::new(0.0, 0.5), galley, fg);
    }
}

/// Единая студийная карточка выбора/статуса в точном стиле «Обзора»:
/// без грубых рамок, с плавным вертикальным градиентом, верхней кромкой,
/// крупной Lucide-иконкой и значком состояния (галочка / спиннер) справа сверху.
pub struct OverviewCardSpec<'a> {
    pub id_salt: &'a str,
    pub active: bool,
    pub busy: bool,
    pub error: bool,
    pub warn: bool,
    pub state_color: Color32,
    pub badge_icon: Option<Icon>,
    pub icon: Icon,
    pub title: &'a str,
    pub detail: &'a str,
    pub detail_active: bool,
}

pub fn draw_overview_card(ui: &mut Ui, rect: Rect, spec: &OverviewCardSpec<'_>) -> Response {
    let resp = ui.interact(
        rect,
        ui.id().with(("overview_card", spec.id_salt, spec.title)),
        Sense::click(),
    );
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = CornerRadius::same(theme::radius_card());

    // Жёлтый/красный цвет несёт и сама иконка, пока карточка занята или в
    // ошибке: серая иконка при жёлтой карточке читалась как «не работает».
    let lit = spec.active || spec.busy || spec.error || spec.warn;
    let color = if lit {
        spec.state_color
    } else {
        theme::text_faint()
    };
    let active_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("ov_card_active", spec.id_salt, spec.title)), spec.active, 0.22);
    let busy_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("ov_card_busy", spec.id_salt, spec.title)), spec.busy, 0.22);
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("ov_card_hov", spec.id_salt, spec.title)), hovered, 0.16);
    let lit_t = active_t
        .max(busy_t)
        .max(if spec.error || spec.warn { 1.0 } else { 0.0 });

    let idle_card = if theme::is_light() {
        theme::card()
    } else {
        Color32::from_rgb(0x0D, 0x0F, 0x14)
    };
    let hover_card = if theme::is_light() {
        theme::card_hover()
    } else {
        Color32::from_rgb(0x13, 0x16, 0x1D)
    };
    let active_top = if theme::is_light() {
        theme::mix(theme::card_hover(), color, 0.11)
    } else {
        theme::mix(Color32::from_rgb(0x0E, 0x12, 0x17), color, 0.13)
    };
    let base_top = theme::mix(idle_card, active_top, lit_t);
    let hov_target = theme::mix(hover_card, active_top, lit_t.max(0.25));
    let top = if pressed {
        theme::mix(base_top, theme::text(), 0.04)
    } else {
        theme::mix(base_top, hov_target, hov_t)
    };
    let fill = if spec.error {
        theme::mix(idle_card, theme::danger(), 0.12)
    } else if spec.warn {
        theme::mix(idle_card, theme::warn(), 0.11)
    } else {
        top
    };
    painter.rect_filled(rect, radius, fill);


    let cy = rect.center().y - 1.0;
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 35.0, cy),
        Vec2::splat(34.0),
    );
    if busy_t > 0.01 {
        let t = ui.input(|i| i.time) as f32;
        let pulse = (t * 3.0).sin() * 0.5 + 0.5;
        let ease = busy_t * busy_t * (3.0 - 2.0 * busy_t);
        painter.circle_filled(
            icon_rect.center(),
            17.0 + pulse * 4.0,
            color.gamma_multiply((0.05 + 0.05 * pulse) * ease),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    draw_icon(
        &painter,
        icon_rect,
        spec.icon,
        theme::mix(theme::text_dim(), color, lit_t),
    );

    if spec.active || busy_t > 0.01 {
        let badge_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 24.0, rect.top() + 26.0),
            Vec2::new(18.0, 18.0),
        );
        if busy_t > 0.01 {
            let ease = busy_t * busy_t * (3.0 - 2.0 * busy_t);
            draw_spinner(
                &painter,
                badge_rect,
                color.linear_multiply(ease),
                ui.input(|i| i.time) as f32,
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        if let Some(bicon) = spec.badge_icon {
            let check_alpha = (1.0 - busy_t) * active_t;
            if check_alpha > 0.01 && spec.active {
                painter.circle_filled(
                    badge_rect.center(),
                    11.0,
                    color.gamma_multiply(0.14 * check_alpha),
                );
                let glyph_rect = Rect::from_center_size(badge_rect.center(), Vec2::new(13.0, 13.0));
                draw_icon(&painter, glyph_rect, bicon, color.linear_multiply(check_alpha));
            }
        }
    }

    // Надписи цвет не меняют: состояние показывают иконка, фон и бейдж.
    // Подпись - чуть темнее заголовка, как строка профиля у Zapret.
    let title_col = theme::text();
    let detail_col = if spec.detail_active || spec.busy || spec.error {
        theme::text_dim()
    } else {
        theme::text_faint()
    };
    painter.text(
        Pos2::new(rect.left() + 64.0, cy - 11.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr_dyn(spec.title).as_ref(),
        theme::semibold(16.5),
        title_col,
    );
    let ov_detail = crate::i18n::tr_dyn(spec.detail);
    painter.text(
        Pos2::new(rect.left() + 64.0, cy + 12.0),
        Align2::LEFT_CENTER,
        crate::util::clamp_text(ov_detail.as_ref(), 34),
        FontId::proportional(12.0),
        detail_col,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Раскладывает чипы по строкам в пределах `max_width` (единый расчёт для
/// подсчёта высоты и отрисовки).
fn pack_tag_chip_rows<'a>(ui: &Ui, max_width: f32, items: &'a [String]) -> Vec<Vec<&'a String>> {
    let limit = max_width.max(120.0);
    let gap = 6.0_f32;
    let icon = 16.0_f32;
    let mut rows: Vec<Vec<&'a String>> = vec![Vec::new()];
    let mut row_w = 0.0_f32;
    for item in items {
        let g = ui.painter().layout_no_wrap(
            item.clone(),
            FontId::proportional(12.5),
            theme::text_dim(),
        );
        let chip_w = g.size().x + 12.0 + icon + 14.0;
        let next_w = if rows.last().is_some_and(|r| r.is_empty()) {
            chip_w
        } else {
            row_w + gap + chip_w
        };
        if !rows.last().is_some_and(|r| r.is_empty()) && next_w > limit {
            rows.push(vec![item]);
            row_w = chip_w;
        } else {
            if let Some(r) = rows.last_mut() {
                r.push(item);
            }
            row_w = next_w;
        }
    }
    rows
}

/// Число строк, которое займут чипы при заданной ширине `max_width`.
pub fn count_tag_chip_rows(ui: &Ui, max_width: f32, items: &[String]) -> usize {
    if items.is_empty() {
        0
    } else {
        pack_tag_chip_rows(ui, max_width, items).len()
    }
}

/// Упаковывает чипы `tag_chip_close` строго по строкам в пределах `max_width`,
/// с плавным исчезновением удаляемого чипа перед фактическим удалением.
/// Цвет значка для эмодзи из имени сервера. Движок интерфейса не умеет
/// цветные эмодзи-шрифты (монохромные силуэты выглядят плохо), поэтому
/// эмодзи из текста убираются, а рядом с флагом рисуются цветные точки.
/// Аккуратный цветной значок в стиле Lucide для эмодзи из имён серверов.
pub fn draw_inline_emoji(painter: &egui::Painter, center: Pos2, size: f32, ch: char) {
    let icon_rect = Rect::from_center_size(center, Vec2::splat(size.max(11.0)));
    match ch {
        '⚪' | '◯' => {
            painter.circle_filled(center, size * 0.30, Color32::from_rgb(0xE8, 0xEC, 0xF5));
        }
        '⚫' => {
            painter.circle_filled(center, size * 0.30, theme::text_faint());
        }
        '🔴' => {
            painter.circle_filled(center, size * 0.30, theme::danger());
        }
        '🟢' => {
            painter.circle_filled(center, size * 0.30, theme::ok());
        }
        '🟡' | '🟠' => {
            painter.circle_filled(center, size * 0.30, Color32::from_rgb(0xFF, 0x9F, 0x2E));
        }
        '🔵' => {
            painter.circle_filled(center, size * 0.30, Color32::from_rgb(0x4C, 0xB6, 0xFF));
        }
        '⚡' => draw_icon(painter, icon_rect, Icon::Bolt, Color32::from_rgb(0xFF, 0xC8, 0x2E)),
        '🔥' => draw_icon(painter, icon_rect, Icon::Spark, Color32::from_rgb(0xFF, 0x7A, 0x2E)),
        '💎' | '💧' => draw_icon(painter, icon_rect, Icon::Spark, Color32::from_rgb(0x52, 0xC8, 0xFF)),
        '✅' | '✔' => draw_icon(painter, icon_rect, Icon::Done, theme::ok()),
        '🚀' | '✈' => draw_icon(painter, icon_rect, Icon::Rocket, Color32::from_rgb(0x88, 0xD4, 0xFF)),
        '🛡' => draw_icon(painter, icon_rect, Icon::Security, Color32::from_rgb(0x5B, 0xD6, 0xB4)),
        '🔒' | '🔐' | '🔑' => draw_icon(painter, icon_rect, Icon::Key, Color32::from_rgb(0xFF, 0xC8, 0x45)),
        '🌐' => draw_icon(painter, icon_rect, Icon::Globe, Color32::from_rgb(0x4D, 0xA6, 0xFF)),
        _ => {
            let col = emoji_tint(ch).unwrap_or_else(|| Color32::from_rgb(0xFF, 0xC8, 0x45));
            draw_icon(painter, icon_rect, Icon::Spark, col);
        }
    }
}

pub fn emoji_tint(ch: char) -> Option<Color32> {
    match ch {
        '🔥' => Some(Color32::from_rgb(0xFF, 0x7A, 0x2E)),
        '⚡' => Some(Color32::from_rgb(0xFF, 0xC7, 0x2E)),
        '💧' => Some(Color32::from_rgb(0x4C, 0xB6, 0xFF)),
        '🧶' | '🧣' => Some(Color32::from_rgb(0x5B, 0xD6, 0xB4)),
        '💎' => Some(Color32::from_rgb(0x7F, 0xD4, 0xFF)),
        '✨' | '⭐' | '✅' => Some(theme::accent()),
        '❤' | '♥' | '💖' => Some(Color32::from_rgb(0xF2, 0x4E, 0x66)),
        _ => None,
    }
}

/// Рисует имя сервера в заданной точке с векторными цветными смайликами справа.
pub fn draw_server_name(
    painter: &egui::Painter,
    pos: Pos2,
    font: FontId,
    color: Color32,
    raw_name: &str,
    max_chars: usize,
) {
    let (clean, emojis) = crate::util::split_name_emojis(raw_name);
    let shown = if clean.is_empty() {
        crate::util::clamp_text(&crate::util::display_name(raw_name), max_chars)
    } else {
        crate::util::clamp_text(&clean, max_chars)
    };
    let galley = painter.layout_no_wrap(shown, font.clone(), color);
    let text_w = galley.size().x;
    let text_h = galley.size().y;
    painter.galley(pos, galley, color);
    let icon_sz = (font.size * 0.92).clamp(10.0, 14.0);
    let cy = pos.y + text_h * 0.5;
    for (i, ch) in emojis.iter().enumerate() {
        let cx = pos.x + text_w + 6.0 + icon_sz * 0.5 + (i as f32) * (icon_sz + 3.0);
        draw_inline_emoji(painter, Pos2::new(cx, cy), icon_sz, *ch);
    }
}

/// Строка с именем сервера и цветными векторными смайликами для horizontal-лейаута.
pub fn ui_server_name(
    ui: &mut Ui,
    font: FontId,
    color: Color32,
    raw_name: &str,
    max_chars: usize,
) {
    let (clean, emojis) = crate::util::split_name_emojis(raw_name);
    let shown = if clean.is_empty() {
        crate::util::clamp_text(&crate::util::display_name(raw_name), max_chars)
    } else {
        crate::util::clamp_text(&clean, max_chars)
    };
    let icon_sz = (font.size * 0.92).clamp(10.0, 14.0);
    ui.add(egui::Label::new(egui::RichText::new(shown).font(font).color(color)).selectable(false));
    for ch in emojis {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(icon_sz), Sense::hover());
        draw_inline_emoji(ui.painter(), rect.center(), icon_sz, ch);
    }
}

pub fn wrap_tag_chips_close(
    ui: &mut Ui,
    max_width: f32,
    items: &[String],
    _remove_tip: &str,
) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let gap = 6.0_f32;
    let rows = pack_tag_chip_rows(ui, max_width, items);
    let mut removed = None;
    let now = ui.input(|i| i.time);
    let base_id = ui.id();
    for (idx, row) in rows.into_iter().enumerate() {
        if idx > 0 {
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in row {
                let del_id = base_id.with(("chip_del_at", item));
                let del_at: Option<f64> = ui.ctx().data(|d| d.get_temp(del_id));
                let scale = if let Some(t0) = del_at {
                    let p = ((now - t0) / 0.15).clamp(0.0, 1.0) as f32;
                    let ease = 1.0 - p * p * (3.0 - 2.0 * p);
                    if p >= 1.0 {
                        ui.ctx().data_mut(|d| d.remove::<f64>(del_id));
                        removed = Some(item.clone());
                        continue;
                    }
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(33));
                    ease
                } else {
                    1.0
                };
                if tag_chip_close_scaled(ui, base_id, item, scale) && del_at.is_none() {
                    ui.ctx().data_mut(|d| d.insert_temp(del_id, now));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(33));
                }
            }
        });
    }
    removed
}

/// Чип значения без запятых со встроенной кнопкой удаления (`×`).
/// Круг под крестиком убран; при наведении краснеет и крестик, и сам домен.
pub fn tag_chip_close(ui: &mut Ui, label: &str, _remove_tip: &str) -> bool {
    tag_chip_close_scaled(ui, ui.id(), label, 1.0)
}

fn tag_chip_close_scaled(ui: &mut Ui, base_id: egui::Id, label: &str, scale: f32) -> bool {
    let text_galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(12.5),
        theme::text_dim(),
    );
    let height = 30.0_f32;
    let icon = 14.0_f32;
    let full_width = text_galley.size().x + 12.0 + icon + 14.0;
    let width = (full_width * scale).max(1.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = resp.hovered();
    let hov_t = ui.ctx().animate_bool_with_time(
        base_id.with(("chip_hov", label)),
        hovered,
        0.14,
    );
    let alpha = scale;
    // Наведение нейтральное, как у кнопок во всей программе: красным
    // подсвечивается только крестик удаления при нажатии.
    let (hov_fill, _hov_stroke, hov_fg) = dark_button_colors(hovered, false);
    let fg_col = theme::mix(theme::text_dim(), hov_fg, hov_t).linear_multiply(alpha);
    let icon_col = theme::mix(theme::text_faint(), theme::danger(), hov_t * 0.6)
        .linear_multiply(alpha);
    let border_col = theme::mix(theme::stroke(), theme::stroke(), hov_t).linear_multiply(alpha);
    let bg_col = theme::mix(theme::bg_raised(), hov_fill, hov_t).linear_multiply(alpha);
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        CornerRadius::same((height * 0.5).floor() as u8),
        bg_col,
        Stroke::new(1.0_f32, border_col),
        StrokeKind::Inside,
    );
    let text_galley_colored = painter.layout_no_wrap(
        label.to_owned(),
        FontId::proportional(12.5),
        fg_col,
    );
    painter.galley(
        Pos2::new(
            rect.left() + 12.0,
            rect.center().y - text_galley_colored.size().y * 0.5,
        ),
        text_galley_colored,
        fg_col,
    );
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 10.0 - icon * 0.5, rect.center().y),
        Vec2::splat(icon),
    );
    draw_icon(&painter, icon_rect.shrink(1.5), Icon::Close, icon_col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
