//! Мелкие визуальные примитивы: карточки, пилюли, иконки, навигация.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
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
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
    )
}

pub fn health_color(level: HealthLevel) -> Color32 {
    match level {
        HealthLevel::Ok => theme::AUTO,
        HealthLevel::Degraded => theme::WARN,
        HealthLevel::Down => theme::DANGER,
        HealthLevel::Unknown => theme::TEXT_FAINT,
    }
}

pub fn subsystem_color(sys: &Subsystem) -> Color32 {
    match sys.state {
        SubState::Running => theme::AUTO,
        SubState::Starting | SubState::Stopping => theme::WARN,
        SubState::Error => theme::DANGER,
        SubState::NotInstalled => theme::WARN,
        SubState::Off => theme::TEXT_FAINT,
    }
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0_f32, theme::STROKE))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(15, 12))
}

pub fn section(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.label(egui::RichText::new(title).font(theme::semibold(16.5)).color(theme::TEXT));
    if let Some(s) = subtitle {
        ui.label(egui::RichText::new(s).size(11.5).color(theme::TEXT_FAINT));
    }
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(11.5).color(theme::TEXT_FAINT));
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(13.0).color(theme::TEXT_DIM));
}

pub fn pill(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.14))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text.into()).size(11.5).color(color));
        })
        .response
}

pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn kv(ui: &mut Ui, key: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(key).size(12.5).color(theme::TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(value).size(12.5).color(color));
        });
    });
}

pub fn nav_item(ui: &mut Ui, selected: bool, label: &str) -> bool {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(11), theme::VPN.gamma_multiply(0.13));
        painter.rect_filled(
            Rect::from_min_size(rect.min + Vec2::new(0.0, 9.0), Vec2::new(3.0, 22.0)),
            CornerRadius::same(2),
            theme::VPN,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(11), theme::CARD_HOVER);
    }
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        if selected { theme::TEXT } else { theme::TEXT_DIM },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn action_button(ui: &mut Ui, text: &str, accent: Color32, filled: bool) -> bool {
    let button = if filled {
        egui::Button::new(egui::RichText::new(text).size(13.0).color(theme::BG))
            .fill(accent)
            .stroke(Stroke::NONE)
    } else {
        egui::Button::new(egui::RichText::new(text).size(13.0).color(accent)).fill(
            accent.gamma_multiply(0.10),
        ).stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.45)))
    };
    ui.add_sized([0.0, 34.0], button).clicked()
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

pub fn action_card(ui: &mut Ui, width: f32, data: &CardData<'_>) -> Response {
    let height = 170.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = CornerRadius::same(theme::RADIUS_CARD);

    if data.active {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(theme::RADIUS_CARD + 1),
            Stroke::new(6.0_f32, data.accent.gamma_multiply(0.10)),
            StrokeKind::Outside,
        );
    }
    let bg = if data.active {
        mix(theme::CARD, data.accent, 0.10)
    } else if hovered {
        theme::CARD_HOVER
    } else {
        theme::CARD
    };
    let border = if data.active {
        data.accent
    } else if hovered {
        theme::STROKE_STRONG
    } else {
        theme::STROKE
    };
    painter.rect(rect, radius, bg, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    let icon_rect = Rect::from_min_size(rect.min + Vec2::new(18.0, 18.0), Vec2::splat(46.0));
    painter.rect_filled(
        icon_rect,
        CornerRadius::same(14),
        data.accent.gamma_multiply(if data.active { 0.22 } else { 0.12 }),
    );
    draw_icon(
        &painter,
        icon_rect.shrink(11.0),
        data.icon,
        if data.active { data.accent } else { mix(data.accent, theme::TEXT_DIM, 0.25) },
    );

    if data.active {
        painter.circle_filled(
            Pos2::new(rect.right() - 20.0, rect.top() + 22.0),
            5.0,
            data.accent,
        );
    }

    painter.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 78.0),
        Align2::LEFT_TOP,
        data.title,
        theme::semibold(17.0),
        theme::TEXT,
    );
    painter.circle_filled(
        Pos2::new(rect.left() + 22.0, rect.top() + 112.0),
        3.5,
        data.state_color,
    );
    painter.text(
        Pos2::new(rect.left() + 32.0, rect.top() + 105.0),
        Align2::LEFT_TOP,
        data.state,
        FontId::proportional(12.0),
        theme::TEXT_DIM,
    );
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 133.0),
        Align2::LEFT_TOP,
        crate::util::clamp_text(data.detail, 30),
        FontId::proportional(11.0),
        theme::TEXT_FAINT,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(data.detail)
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let stroke = Stroke::new(1.8_f32, color);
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
                Shape::line(points, Stroke::new(1.3_f32, color))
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
                    Rect::from_min_size(pt(0.12, y), Vec2::new(rect.width() * 0.76, rect.height() * 0.16)),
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

/// Маленькая иконка в кружке (для списков и заголовков).
pub fn icon_badge(ui: &mut Ui, icon: Icon, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same((size * 0.30) as u8), color.gamma_multiply(0.14));
    draw_icon(&ui.painter().clone(), rect.shrink(size * 0.26), icon, color);
}

pub fn divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, theme::STROKE),
    );
}

pub fn ping_text(ping: Option<u64>) -> (String, Color32) {
    match ping {
        Some(ms) if ms < 80 => (format!("{ms} мс"), theme::AUTO),
        Some(ms) if ms < 200 => (format!("{ms} мс"), theme::WARN),
        Some(ms) => (format!("{ms} мс"), theme::DANGER),
        None => ("—".into(), theme::TEXT_FAINT),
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
