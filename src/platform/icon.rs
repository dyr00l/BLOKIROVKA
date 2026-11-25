//! Логотип и иконки приложения без внешних ассетов.
//!
//! Знак — монограмма «B» на скруглённом квадрате с фирменным градиентом.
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

/// Рисует логотип в интерфейсе: скруглённый квадрат и белая «B».
pub fn draw_logo(painter: &egui::Painter, rect: egui::Rect) {
    let radius = (rect.width() * 0.26).round() as u8;
    painter.rect_filled(
        rect,
        egui::CornerRadius::same(radius),
        crate::theme::accent(),
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "B",
        crate::theme::semibold(rect.height() * 0.72),
        egui::Color32::WHITE,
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

            // Монограмма B.
            let glyph_dist = b_sdf(px / n, py / n) * n;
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

/// SDF монограммы B в координатах [0, 1].
fn b_sdf(x: f32, y: f32) -> f32 {
    // Стойка.
    let stem = rounded_rect(x, y, 0.37, 0.46, 0.25, 0.75, 0.035);
    // Две «чаши»: правая половина кольца, примыкающая к стойке.
    let top = bowl(x, y, 0.385, 0.135, 0.055);
    let bottom = bowl(x, y, 0.615, 0.135, 0.055);
    stem.min(top).min(bottom)
}

/// Правая половина кольца: левая часть обрезана и спрятана в стойке.
fn bowl(x: f32, y: f32, cy: f32, outer: f32, inner: f32) -> f32 {
    const STEM_RIGHT: f32 = 0.455;
    if x < STEM_RIGHT {
        return 1.0e9;
    }
    ring(x, y, STEM_RIGHT, cy, outer, inner)
}

/// SDF кольца: отрицательно внутри полосы.
fn ring(x: f32, y: f32, cx: f32, cy: f32, outer: f32, inner: f32) -> f32 {
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (d - outer).max(inner - d)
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

