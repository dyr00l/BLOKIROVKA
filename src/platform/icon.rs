//! Логотип и иконки приложения без внешних ассетов.
//!
//! Знак - разомкнутый замок на скруглённом квадрате: блокировки сняты.
//! Форма собрана из двух фигур (корпус и дужка с разрывом), поэтому читается
//! и на 16 px в трее, и на 128 px в интерфейсе. Тот же знак рисуется в
//! заголовке окна, поэтому иконка приложения, трей и интерфейс совпадают.

use eframe::egui;

fn accent_rgb() -> [u8; 3] {
    let c = crate::theme::accent();
    [c.r(), c.g(), c.b()]
}

const LOGO_3D_128: &[u8] = include_bytes!("../../assets/logo_128.rgba");

fn sample_3d(x: f32, y: f32, ch: usize) -> f32 {
    let x0 = (x.floor() as i32).clamp(0, 127) as usize;
    let y0 = (y.floor() as i32).clamp(0, 127) as usize;
    let x1 = (x0 + 1).min(127);
    let y1 = (y0 + 1).min(127);
    let fx = x - x.floor();
    let fy = y - y.floor();
    let p00 = LOGO_3D_128[(y0 * 128 + x0) * 4 + ch] as f32;
    let p10 = LOGO_3D_128[(y0 * 128 + x1) * 4 + ch] as f32;
    let p01 = LOGO_3D_128[(y1 * 128 + x0) * 4 + ch] as f32;
    let p11 = LOGO_3D_128[(y1 * 128 + x1) * 4 + ch] as f32;
    lerp(lerp(p00, p10, fx), lerp(p01, p11, fx), fy)
}

fn render_3d_logo(size: u32, status: Option<[u8; 3]>) -> Vec<u8> {
    let n = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let sx = ((x as f32 + 0.5) / n) * 128.0 - 0.5;
            let sy = ((y as f32 + 0.5) / n) * 128.0 - 0.5;
            let mut r = sample_3d(sx, sy, 0);
            let mut g = sample_3d(sx, sy, 1);
            let mut b = sample_3d(sx, sy, 2);
            let mut a = sample_3d(sx, sy, 3);
            if let Some(s) = status {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let cx = n * 0.84;
                let cy = n * 0.16;
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                let sa = smooth_alpha(n * 0.125 - d, 1.0);
                if sa > 0.0 {
                    r = lerp(r, s[0] as f32, sa);
                    g = lerp(g, s[1] as f32, sa);
                    b = lerp(b, s[2] as f32, sa);
                    a = a.max(sa * 255.0);
                }
            }
            out.push(r.round() as u8);
            out.push(g.round() as u8);
            out.push(b.round() as u8);
            out.push(a.round() as u8);
        }
    }
    out
}

/// RGBA-иконка приложения: 3D-замок BLOKIROVKA.
pub fn app_icon(size: u32) -> egui::IconData {
    let rgba = if size == 128 {
        LOGO_3D_128.to_vec()
    } else {
        render_3d_logo(size, None)
    };
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

/// Иконка трея; `status` - цвет точки статуса (None - без точки).
pub fn tray_icon(size: u32, status: Option<[u8; 3]>) -> tray_icon::Icon {
    let rgba = render_3d_logo(size, status);
    tray_icon::Icon::from_rgba(rgba, size, size).expect("valid tray icon")
}

/// Рисует 3D-логотип в левом верхнем углу окна.
pub fn draw_logo(ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) {
    let id = egui::Id::new("blokirovka_titlebar_logo_tex");
    let tex = if let Some(cached) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        cached
    } else {
        // Загружаем текстуру вне блокировки `ctx.data_mut`, иначе в egui
        // возникает взаимная блокировка (re-entrant RwLock) и чёрное окно.
        let size = 128u32;
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [size as usize, size as usize],
            LOGO_3D_128,
        );
        let handle = ctx.load_texture(
            "blokirovka_titlebar_logo",
            image,
            egui::TextureOptions::LINEAR,
        );
        ctx.data_mut(|d| {
            d.insert_temp(id, handle.clone());
        });
        handle
    };
    painter.image(
        tex.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
}

/// Нарисовать название приложения с небольшим межбуквенным просветом.
///
/// egui не умеет letter-spacing, поэтому каждая буква ставится вручную.
/// Возвращает ширину строки - по ней выравнивается остальная шапка.
pub fn draw_wordmark(
    painter: &egui::Painter,
    left: f32,
    center_y: f32,
    size: f32,
    color: egui::Color32,
) -> f32 {
    let font = crate::theme::semibold(size);
    let track = size * 0.055;
    let mut x = left;
    for ch in "BLOKIROVKA".chars() {
        let galley = painter.layout_no_wrap(ch.to_string(), font.clone(), color);
        painter.galley(
            egui::pos2(x, center_y - galley.size().y * 0.5),
            galley.clone(),
            color,
        );
        x += galley.size().x + track;
    }
    (x - track - left).max(0.0)
}

fn status_shade(c: [u8; 3], k: f32) -> [u8; 3] {    [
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
    let radius = n * 0.26;
    let center = n / 2.0;
    let rim_w = (n * 0.058).max(1.35);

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
            let bg_alpha = smooth_alpha(-outside, 1.0);

            let t = py / n;
            let mut color = [
                lerp(top[0] as f32, bottom[0] as f32, t),
                lerp(top[1] as f32, bottom[1] as f32, t),
                lerp(top[2] as f32, bottom[2] as f32, t),
            ];

            // Заметная светло-серая обводка по периметру, как в левом верхнем углу окна.
            let inside = -outside;
            let rim = smooth_alpha(inside, 0.8) * smooth_alpha(rim_w - inside, 0.8);
            if rim > 0.0 && rim_strength > 0.0 {
                color = [
                    lerp(color[0], 255.0, rim * rim_strength),
                    lerp(color[1], 255.0, rim * rim_strength),
                    lerp(color[2], 255.0, rim * rim_strength),
                ];
            }

            // Разомкнутый замок: корпус, скважина и дужка с разрывом.
            let glyph_dist = open_lock_sdf(px / n, py / n) * n;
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
                let cx = n * 0.84;
                let cy = n * 0.16;
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                let a = smooth_alpha(n * 0.125 - d, 1.0);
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

/// SDF разомкнутого замка в координатах [0, 1]: корпус со скважиной и
/// дужка-кольцо с разрывом справа сверху.
fn open_lock_sdf(x: f32, y: f32) -> f32 {
    // Корпус (точная геометрия draw_logo).
    let body = rounded_rect(x, y, 0.24, 0.76, 0.51, 0.82, 0.10);
    // Скважина.
    let hole = circle_sdf(x, y, 0.5, 0.655, 0.04);
    let body = body.max(-hole);

    // Дужка (точная дуга draw_logo: центр (0.5, 0.50), r=0.175, угол PI..1.72*PI).
    let dx = x - 0.5;
    let dy = y - 0.50;
    let mut ang = dy.atan2(dx);
    if ang > 0.0 {
        // Нижняя полуплоскость: притягиваем к левому краю PI (-PI).
        ang = -std::f32::consts::PI;
    }
    let min_a = -std::f32::consts::PI;
    let max_a = -std::f32::consts::PI * 0.28;
    let clamped = ang.clamp(min_a, max_a);
    let cx = 0.5 + 0.175 * clamped.cos();
    let cy = 0.50 + 0.175 * clamped.sin();
    let shackle = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - 0.0475;

    body.min(shackle)
}

/// SDF круга.
fn circle_sdf(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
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
    fn draw_logo_does_not_deadlock() {
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(20.0, 20.0));
                    draw_logo(ctx, ui.painter(), rect);
                });
            });
        }
    }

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

    #[test]
    #[ignore = "генератор assets/blokirovka.ico без обводки"]
    fn write_ico_assets() {
        let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
        let bg = [0x24, 0x25, 0x27];
        let glyph = [0xF6, 0xF7, 0xF9];
        let mut images: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
        for &n in &sizes {
            let rgba = render_logo(n, bg, bg, glyph, 0.0, None);
            let mask_stride = (n.div_ceil(32) * 4) as usize;
            let mask_len = mask_stride * n as usize;
            let pixel_len = (n * n * 4) as usize;
            let mut dib = Vec::with_capacity(40 + pixel_len + mask_len);
            dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
            dib.extend_from_slice(&(n as i32).to_le_bytes()); // biWidth
            dib.extend_from_slice(&((n * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
            dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
            dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
            dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
            dib.extend_from_slice(&((pixel_len + mask_len) as u32).to_le_bytes());
            dib.extend_from_slice(&0i32.to_le_bytes());
            dib.extend_from_slice(&0i32.to_le_bytes());
            dib.extend_from_slice(&0u32.to_le_bytes());
            dib.extend_from_slice(&0u32.to_le_bytes());
            for y in (0..n as usize).rev() {
                for x in 0..n as usize {
                    let i = (y * n as usize + x) * 4;
                    dib.push(rgba[i + 2]);
                    dib.push(rgba[i + 1]);
                    dib.push(rgba[i]);
                    dib.push(rgba[i + 3]);
                }
            }
            dib.resize(40 + pixel_len + mask_len, 0);
            images.push((n, dib));
        }
        let mut ico = Vec::new();
        ico.extend_from_slice(&0u16.to_le_bytes());
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
        let mut offset = 6u32 + (images.len() as u32) * 16;
        for (n, dib) in &images {
            let dim = if *n >= 256 { 0u8 } else { *n as u8 };
            ico.push(dim);
            ico.push(dim);
            ico.push(0);
            ico.push(0);
            ico.extend_from_slice(&1u16.to_le_bytes());
            ico.extend_from_slice(&32u16.to_le_bytes());
            ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
            ico.extend_from_slice(&offset.to_le_bytes());
            offset += dib.len() as u32;
        }
        for (_, dib) in images {
            ico.extend_from_slice(&dib);
        }
        std::fs::write("assets/blokirovka.ico", ico).unwrap();
    }
}

