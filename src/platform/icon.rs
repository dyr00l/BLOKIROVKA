//! Генерация иконок приложения и трея без внешних ассетов.
//! Щит на акцентной подложке; цветовая точка статуса рисуется отдельно.

use eframe::egui;

fn accent_rgb() -> [u8; 3] {
    let c = crate::theme::accent();
    [c.r(), c.g(), c.b()]
}

/// RGBA-иконка приложения (щит на скруглённом квадрате).
pub fn app_icon(size: u32) -> egui::IconData {
    let accent = accent_rgb();
    let rgba = render_shield(size, accent, accent, None);
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

/// Иконка трея; `status` — цвет точки статуса (None — без точки).
pub fn tray_icon(size: u32, status: Option<[u8; 3]>) -> tray_icon::Icon {
    let accent = accent_rgb();
    let rgba = render_shield(size, accent, accent, status);
    tray_icon::Icon::from_rgba(rgba, size, size).expect("valid tray icon")
}

fn render_shield(
    size: u32,
    top: [u8; 3],
    bottom: [u8; 3],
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
            let base = [
                lerp(top[0] as f32, bottom[0] as f32, t),
                lerp(top[1] as f32, bottom[1] as f32, t),
                lerp(top[2] as f32, bottom[2] as f32, t),
            ];

            // Щит (полигон: верхняя перекладина, скруглённые бока, острие внизу).
            let sh = shield_sdf(px, py, n);
            let shield_alpha = smooth_alpha(-sh, 1.0);

            // Внутренняя галочка.
            let check = check_sdf(px, py, n);

            let mut color = base;
            let mut alpha = bg_alpha;
            if shield_alpha > 0.0 {
                let w = [244.0, 248.0, 255.0];
                color = [
                    lerp(base[0], w[0], shield_alpha),
                    lerp(base[1], w[1], shield_alpha),
                    lerp(base[2], w[2], shield_alpha),
                ];
            }
            if check > 0.0 {
                color = [12.0, 18.0, 28.0];
                alpha = alpha.max(check * shield_alpha.max(0.0));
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

/// Signed distance до контура щита (в пикселях, отрицательно внутри).
fn shield_sdf(px: f32, py: f32, n: f32) -> f32 {
    // Нормализуем в координаты [-1, 1].
    let x = (px / n) * 2.0 - 1.0;
    let y = (py / n) * 2.0 - 1.0;

    let half_w = 0.46;
    let top = -0.52;
    let bottom = 0.62;

    // Прямоугольник со скруглением сверху + сужение к низу.
    let taper = ((y - top) / (bottom - top)).clamp(0.0, 1.0);
    let w = half_w * (1.0 - 0.55 * taper * taper);
    let dx = x.abs() - w;

    let dy_top = top - y;
    let dy_bottom = y - bottom;
    let dy = dy_top.max(dy_bottom);

    // Смешиваем прямоугольник и острие.
    let point = ((x / 0.30).powi(2) + ((y - bottom) / 0.30).powi(2)).sqrt() - 1.0;
    let body = dx.max(dy);
    body.min(point * 0.45 + 0.02).max(dy_bottom) * n * 0.5
}

/// Галочка внутри щита: > 0 внутри штриха.
fn check_sdf(px: f32, py: f32, n: f32) -> f32 {
    let x = px / n;
    let y = py / n;
    let a = segment_dist(x, y, 0.38, 0.52, 0.47, 0.62);
    let b = segment_dist(x, y, 0.47, 0.62, 0.64, 0.40);
    let d = a.min(b);
    (0.045 - d) / 0.02
}

fn segment_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let apx = px - ax;
    let apy = py - ay;
    let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
    let dx = apx - abx * t;
    let dy = apy - aby * t;
    (dx * dx + dy * dy).sqrt()
}
