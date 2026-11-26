//! Логотип и иконки приложения без внешних ассетов.
//!
//! Знак — разомкнутый замок на скруглённом квадрате: блокировки сняты.
//! Тот же знак рисуется в заголовке окна, поэтому иконка приложения, трей и
//! интерфейс выглядят одинаково.

use eframe::egui;

fn accent_rgb() -> [u8; 3] {
    let c = crate::theme::accent();
    [c.r(), c.g(), c.b()]
}

/// RGBA-иконка приложения.
pub fn app_icon(size: u32) -> egui::IconData {
    let accent = accent_rgb();
    let rgba = render_logo(
        size,
        accent,
        status_shade(accent, 0.62),
        [255, 255, 255],
        0.18,
        None,
    );
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

/// Иконка трея; `status` — цвет точки статуса (None — без точки).
///
/// Трей монохромный и следует теме панели задач: на тёмной панели светлый
/// знак, на светлой — тёмный. Иначе фирменный синий квадрат сливается с
/// фоном и иконку не найти.
pub fn tray_icon(size: u32, status: Option<[u8; 3]>) -> tray_icon::Icon {
    let (top, glyph) = if crate::theme::is_light() {
        ([0x1B, 0x1B, 0x1F], [0xF3, 0xF3, 0xF6])
    } else {
        ([0xF0, 0xF0, 0xF4], [0x19, 0x19, 0x1C])
    };
    let rgba = render_logo(size, top, top, glyph, 0.0, status);
    tray_icon::Icon::from_rgba(rgba, size, size).expect("valid tray icon")
}

/// Рисует логотип в интерфейсе: скруглённый квадрат и разомкнутый замок.
///
/// Знак собран из примитивов, а не из глифа: одинаково выглядит и на Windows 10,
/// где нет Segoe Fluent Icons, и совпадает с `.ico` и иконкой трея.
pub fn draw_logo(painter: &egui::Painter, rect: egui::Rect) {
    let radius = (rect.width() * 0.26).round() as u8;
    painter.rect_filled(rect, egui::CornerRadius::same(radius), crate::theme::accent());

    let w = rect.width().min(rect.height());
    let at = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        )
    };
    // Белый знак на акценте — как в .ico и трее. Логотип декоративный:
    // название приложения написано рядом, поэтому важен силуэт, а не контраст
    // мелкого глифа; на 18 px белый читается заметно лучше тёмного.
    let fg = egui::Color32::WHITE;
    let accent = crate::theme::accent();

    // Дужка: дуга над корпусом с разрывом справа — замок разомкнут.
    let center = at(0.5, 0.46);
    let r = w * 0.17;
    let steps = 18;
    let mut arc = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = std::f32::consts::PI + std::f32::consts::PI * 0.86 * i as f32 / steps as f32;
        arc.push(egui::pos2(center.x + r * t.cos(), center.y + r * t.sin()));
    }
    painter.add(egui::Shape::line(
        arc,
        egui::Stroke::new((w * 0.11).max(1.2), fg),
    ));

    // Корпус.
    let body = egui::Rect::from_min_max(at(0.27, 0.46), at(0.73, 0.79));
    painter.rect_filled(
        body,
        egui::CornerRadius::same((w * 0.07).round().max(1.0) as u8),
        fg,
    );

    // Замочная скважина.
    let key = at(0.5, 0.58);
    painter.circle_filled(key, (w * 0.055).max(0.9), accent);
    painter.line_segment(
        [key, at(0.5, 0.70)],
        egui::Stroke::new((w * 0.04).max(0.8), accent),
    );

    // Трещина — вторая половина знака «блокировки сняты».
    painter.line_segment(
        [at(0.63, 0.46), at(0.52, 0.79)],
        egui::Stroke::new((w * 0.045).max(0.8), accent),
    );
}

fn status_shade(c: [u8; 3], k: f32) -> [u8; 3] {
    [
        (c[0] as f32 * k) as u8,
        (c[1] as f32 * k) as u8,
        (c[2] as f32 * k) as u8,
    ]
}

fn render_logo(
    size: u32,
    top: [u8; 3],
    bottom: [u8; 3],
    glyph: [u8; 3],
    rim_strength: f32,
    status: Option<[u8; 3]>,
) -> Vec<u8> {
    let n = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let radius = n * 0.24;
    let center = n / 2.0;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // Скруглённый квадрат-подложка.
            let qx = (px - center).abs() - (n / 2.0 - radius);
            let qy = (py - center).abs() - (n / 2.0 - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                + qx.max(qy).min(0.0)
                - radius;
            let bg_alpha = smooth_alpha(-outside, 1.2);

            // Вертикальный градиент.
            let t = py / n;
            let mut color = [
                lerp(top[0] as f32, bottom[0] as f32, t),
                lerp(top[1] as f32, bottom[1] as f32, t),
                lerp(top[2] as f32, bottom[2] as f32, t),
            ];

            // Тонкий светлый кант по краю — читается на тёмном трее.
            let rim = smooth_alpha(-(outside + n * 0.035), 1.0)
                * smooth_alpha(outside + n * 0.09, 1.0);
            if rim > 0.0 && rim_strength > 0.0 {
                color = [
                    lerp(color[0], 255.0, rim * rim_strength),
                    lerp(color[1], 255.0, rim * rim_strength),
                    lerp(color[2], 255.0, rim * rim_strength),
                ];
            }

            // Разомкнутый замок: корпус, скважина и трещина.
            let glyph_dist = lock_sdf(px / n, py / n) * n;
            let glyph_alpha = smooth_alpha(-glyph_dist, 1.0);
            let mut alpha = bg_alpha;
            if glyph_alpha > 0.0 {
                color = [
                    lerp(color[0], glyph[0] as f32, glyph_alpha),
                    lerp(color[1], glyph[1] as f32, glyph_alpha),
                    lerp(color[2], glyph[2] as f32, glyph_alpha),
                ];
                alpha = alpha.max(glyph_alpha * bg_alpha);
            }

            if let Some(s) = status {
                let cx = n * 0.80;
                let cy = n * 0.20;
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                let a = smooth_alpha(n * 0.16 - d, 1.0);
                if a > 0.0 {
                    color = [
                        lerp(color[0], s[0] as f32, a),
                        lerp(color[1], s[1] as f32, a),
                        lerp(color[2], s[2] as f32, a),
                    ];
                    alpha = alpha.max(a);
                }
            }

            out.push(color[0] as u8);
            out.push(color[1] as u8);
            out.push(color[2] as u8);
            out.push((alpha * 255.0) as u8);
        }
    }
    out
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn smooth_alpha(d: f32, soft: f32) -> f32 {
    (d / soft).clamp(0.0, 1.0)
}

/// SDF разомкнутого замка в координатах [0, 1]: корпус с трещиной,
/// скважина и дуга, разорванная справа сверху.
fn lock_sdf(x: f32, y: f32) -> f32 {
    // Корпус.
    let body = rounded_rect(x, y, 0.255, 0.745, 0.525, 0.845, 0.075);
    // Скважина: круг + короткий книзу.
    let hole = circle_sdf(x, y, 0.5, 0.635, 0.052)
        .min(rounded_rect(x, y, 0.482, 0.518, 0.635, 0.745, 0.012));
    let body = body.max(-hole);
    // Трещина от верхнего края к правому нижнему углу: замок расколот.
    let crack = segment_sdf(x, y, 0.552, 0.525, 0.617, 0.845);
    let body = body.max(0.011 - crack);

    // Дуга: верхняя половина и левая ножка, которая держится за корпус.
    let d = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt();
    let ring = (d - 0.205).max(0.140 - d);
    let upper = ring.max(y - 0.5);
    let left_leg = ring.max(y - 0.56).max(x - 0.43);
    let shackle = upper.min(left_leg);
    // Разрыв справа сверху — вторая половина дужки «отломалась».
    let gap = circle_sdf(x, y, 0.648, 0.328, 0.05);
    let shackle = shackle.max(-gap);

    body.min(shackle)
}

/// SDF круга.
fn circle_sdf(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
}

/// SDF отрезка.
fn segment_sdf(x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (px, py) = (x - ax, y - ay);
    let (dx, dy) = (bx - ax, by - ay);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt()
}

/// SDF скруглённого прямоугольника.
fn rounded_rect(x: f32, y: f32, x0: f32, x1: f32, y0: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) / 2.0;
    let cy = (y0 + y1) / 2.0;
    let hx = (x1 - x0) / 2.0 - r;
    let hy = (y1 - y0) / 2.0 - r;
    let dx = (x - cx).abs() - hx;
    let dy = (y - cy).abs() - hy;
    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    outside + dx.max(dy).min(0.0) - r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "диагностика: сохраняет RGBA логотипа для визуальной проверки"]
    fn dump_logo() {
        let size = 128;
        let rgba = render_logo(
            size,
            accent_rgb(),
            status_shade(accent_rgb(), 0.62),
            [255, 255, 255],
            0.18,
            None,
        );
        std::fs::write(std::env::temp_dir().join("blok-logo.raw"), rgba).unwrap();
    }
}

