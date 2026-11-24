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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Globe,
    Bolt,
    Plane,
    Shield,
    Server,
    Spark,
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    theme::mix(a, b, t)
}

pub fn health_color(level: HealthLevel) -> Color32 {
    match level {
        HealthLevel::Ok => theme::OK,
        HealthLevel::Degraded => theme::WARN,
        HealthLevel::Down => theme::DANGER,
        HealthLevel::Unknown => theme::TEXT_FAINT,
    }
}

pub fn subsystem_color(sys: &Subsystem) -> Color32 {
    match sys.state {
        SubState::Running => theme::OK,
        SubState::Starting | SubState::Stopping => theme::WARN,
        SubState::Error => theme::DANGER,
        SubState::NotInstalled => theme::WARN,
        SubState::Off => theme::TEXT_FAINT,
    }
}

/// Базовая карточка Fluent: слой `CARD`, рамка 1 px, радиус 8.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0_f32, theme::STROKE))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(
            theme::CARD_PAD_X,
            theme::CARD_PAD_Y,
        ))
}

/// Карточка на всю ширину колонки — одинаковая ширина у всех блоков экрана.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> egui::InnerResponse<()> {
    card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    })
}

/// Заголовок экрана: 24 semibold, подпись 12, действия справа по центру.
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(theme::semibold(24.0))
                    .color(theme::TEXT),
            );
            ui.label(
                egui::RichText::new(subtitle)
                    .size(12.0)
                    .color(theme::TEXT_FAINT),
            );
        });
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 44.0),
            egui::Layout::right_to_left(egui::Align::Center),
            right,
        );
    });
}

/// Заголовок раздела внутри карточки.
pub fn section(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.label(
        egui::RichText::new(title)
            .font(theme::semibold(15.0))
            .color(theme::TEXT),
    );
    if let Some(s) = subtitle {
        ui.label(egui::RichText::new(s).size(12.0).color(theme::TEXT_FAINT));
    }
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(11.5).color(theme::TEXT_FAINT));
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(13.0).color(theme::TEXT_DIM));
}

/// Нейтральная пилюля-чип: цвет только у текста и точки состояния.
pub fn pill(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 10))
        .stroke(Stroke::new(1.0_f32, theme::STROKE))
        .corner_radius(CornerRadius::same(theme::RADIUS_PILL))
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text.into()).size(11.5).color(color));
        })
        .response
}

pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, color);
}

pub fn kv(ui: &mut Ui, key: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(key).size(12.5).color(theme::TEXT_FAINT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(value).size(12.5).color(color));
        });
    });
}

/// Пункт навигации: скругление 6, индикатор-полоска акцента, высота 38.
pub fn nav_item(ui: &mut Ui, selected: bool, label: &str) -> bool {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(
            rect,
            CornerRadius::same(6),
            theme::accent().gamma_multiply(0.13),
        );
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 2.0, rect.center().y - 8.0),
            Vec2::new(3.0, 16.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), theme::accent());
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(6), theme::CARD_HOVER);
    }
    painter.text(
        Pos2::new(rect.left() + 16.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        if selected {
            theme::TEXT
        } else {
            theme::TEXT_DIM
        },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Кнопка Fluent: высота 32, радиус 4. `filled` — акцентная (primary).
pub fn action_button(ui: &mut Ui, text: &str, accent: Color32, filled: bool) -> bool {
    let button = if filled {
        egui::Button::new(
            egui::RichText::new(text)
                .size(13.0)
                .color(theme::on_accent()),
        )
        .fill(theme::accent())
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
    } else {
        let text_color = if accent == theme::DANGER || accent == theme::WARN {
            accent
        } else {
            theme::TEXT
        };
        egui::Button::new(egui::RichText::new(text).size(13.0).color(text_color))
            .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 12))
            .stroke(Stroke::new(1.0_f32, theme::STROKE_STRONG))
            .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
    };
    let button = button.min_size(egui::vec2(0.0, 32.0));
    ui.add(button).clicked()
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
    let radius = CornerRadius::same(theme::RADIUS_CARD);

    let border = if data.active {
        if data.state_color == theme::DANGER {
            theme::DANGER
        } else if data.state_color == theme::WARN {
            theme::WARN
        } else {
            data.accent
        }
    } else if hovered {
        theme::STROKE_STRONG
    } else {
        theme::STROKE
    };
    let bg = if data.active {
        theme::mix(theme::CARD, border, 0.07)
    } else if hovered {
        theme::CARD_HOVER
    } else {
        theme::CARD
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
            Color32::from_rgba_unmultiplied(255, 255, 255, 10)
        },
    );
    draw_icon(
        &painter,
        icon_rect.shrink(10.0),
        data.icon,
        if data.active {
            data.accent
        } else {
            theme::TEXT_DIM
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
        theme::TEXT,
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
        theme::TEXT_DIM,
    );
    painter.text(
        Pos2::new(rect.left() + 16.0, rect.top() + 108.0),
        Align2::LEFT_TOP,
        crate::util::clamp_text(data.detail, detail_limit(width)),
        FontId::proportional(11.5),
        theme::TEXT_FAINT,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(data.detail)
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let stroke = Stroke::new(1.7_f32, color);
    let pt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    match icon {
        Icon::Globe => {
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([pt(0.02, 0.5), pt(0.98, 0.5)], stroke);
            let ellipse = |rx: f32| {
                let mut points = Vec::new();
                for i in 0..=32 {
                    let a = i as f32 / 32.0 * std::f32::consts::TAU;
                    points.push(Pos2::new(c.x + rx * a.cos(), c.y + r * a.sin()));
                }
                Shape::line(points, Stroke::new(1.2_f32, color))
            };
            painter.add(ellipse(r * 0.48));
        }
        Icon::Bolt => {
            let points = vec![
                pt(0.60, 0.06),
                pt(0.22, 0.56),
                pt(0.46, 0.56),
                pt(0.38, 0.94),
                pt(0.78, 0.42),
                pt(0.53, 0.42),
            ];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Plane => {
            let points = vec![pt(0.08, 0.62), pt(0.94, 0.16), pt(0.62, 0.90), pt(0.46, 0.58)];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
            painter.line_segment([pt(0.46, 0.58), pt(0.94, 0.16)], Stroke::new(1.0_f32, color));
        }
        Icon::Shield => {
            let points = vec![
                pt(0.5, 0.06),
                pt(0.88, 0.20),
                pt(0.85, 0.58),
                pt(0.5, 0.94),
                pt(0.15, 0.58),
                pt(0.12, 0.20),
            ];
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Server => {
            for i in 0..3 {
                let y = 0.18 + i as f32 * 0.24;
                painter.rect_stroke(
                    Rect::from_min_size(
                        pt(0.12, y),
                        Vec2::new(rect.width() * 0.76, rect.height() * 0.16),
                    ),
                    CornerRadius::same(3),
                    stroke,
                    StrokeKind::Inside,
                );
            }
        }
        Icon::Spark => {
            painter.line_segment([pt(0.5, 0.08), pt(0.5, 0.92)], stroke);
            painter.line_segment([pt(0.08, 0.5), pt(0.92, 0.5)], stroke);
            painter.line_segment([pt(0.22, 0.22), pt(0.78, 0.78)], Stroke::new(1.2_f32, color));
            painter.line_segment([pt(0.78, 0.22), pt(0.22, 0.78)], Stroke::new(1.2_f32, color));
        }
    }
}

/// Маленькая иконка в нейтральном квадрате со скруглением.
pub fn icon_badge(ui: &mut Ui, icon: Icon, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(255, 255, 255, 10),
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
        Stroke::new(1.0_f32, theme::STROKE),
    );
}

/// Флажок Fluent: квадрат 18×18, скругление 4, акцентная заливка при выборе.
/// Кликабельна вся строка с подписью.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let enabled = ui.is_enabled();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, box_resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
        let text_color = if enabled { theme::TEXT } else { theme::TEXT_FAINT };
        let text_resp = ui.add(
            egui::Label::new(egui::RichText::new(label).size(13.0).color(text_color))
                .sense(Sense::click()),
        );
        let resp = box_resp.union(text_resp);
        if enabled && resp.clicked() {
            *value = !*value;
        }
        if enabled && resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Space)) {
            *value = !*value;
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
            theme::CARD_HOVER
        } else {
            theme::FIELD
        };
        let border = if *value {
            theme::accent()
        } else if hovered || focused {
            theme::STROKE_STRONG
        } else {
            theme::STROKE
        };
        let border = if focused { theme::accent() } else { border };
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(theme::RADIUS_CONTROL),
            fill,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        if *value {
            let c = rect.center();
            p.add(Shape::line(
                vec![
                    Pos2::new(c.x - 4.0, c.y),
                    Pos2::new(c.x - 1.0, c.y + 3.5),
                    Pos2::new(c.x + 4.5, c.y - 3.5),
                ],
                Stroke::new(1.6_f32, theme::on_accent()),
            ));
        }
        resp
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn ping_text(ping: Option<u64>) -> (String, Color32) {
    match ping {
        Some(ms) if ms < 80 => (format!("{ms} мс"), theme::OK),
        Some(ms) if ms < 200 => (format!("{ms} мс"), theme::WARN),
        Some(ms) => (format!("{ms} мс"), theme::DANGER),
        None => ("—".into(), theme::TEXT_FAINT),
    }
}

/// Цвет задержки сервиса: до 300 мс — норма, до 1000 — внимание, дальше — плохо.
pub fn latency_color(ms: u64) -> Color32 {
    if ms < 300 {
        theme::OK
    } else if ms < 1000 {
        theme::WARN
    } else {
        theme::DANGER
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
