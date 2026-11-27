//! Иконки рисуются линиями, а не шрифтом.
//!
//! Раньше здесь были кодовые точки Segoe Fluent Icons: на Windows 10 половина
//! глифов превращалась в квадраты, а толщина штриха зависела от версии шрифта.
//! Теперь каждая иконка — набор отрезков и дуг на сетке 24×24. Она одинаково
//! выглядит на любой машине, масштабируется без потерь и подчиняется одному
//! правилу: один штрих, скруглённые концы, никаких заливок (кроме play/stop).

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use super::widgets::Icon;

/// Нарисовать иконку в квадрате `rect`.
pub fn draw(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let size = rect.width().min(rect.height()).max(1.0);
    // Оптический размер: иконка должна занимать примерно 20 из 24 клеток,
    // иначе в квадратной подложке она выглядит крупнее текста.
    let box_size = size * 20.0 / 24.0;
    let min = rect.center() - Vec2::splat(box_size * 0.5);
    let k = box_size / 24.0;
    let width = (k * 1.9).clamp(1.15, 2.0);
    let pen = Pen {
        painter,
        min,
        k,
        stroke: Stroke::new(width, color),
    };

    match icon {
        Icon::Home => {
            pen.path(&[(3.5, 10.8), (12.0, 3.6), (20.5, 10.8)]);
            pen.path(&[(5.8, 9.6), (5.8, 20.4), (18.2, 20.4), (18.2, 9.6)]);
            pen.path(&[(9.8, 20.4), (9.8, 14.2), (14.2, 14.2), (14.2, 20.4)]);
        }
        Icon::Compass => {
            pen.circle((12.0, 12.0), 8.4);
            pen.poly(&[(16.0, 8.0), (13.2, 13.2), (8.0, 16.0), (10.8, 10.8)]);
        }
        Icon::Globe | Icon::Language => {
            pen.circle((12.0, 12.0), 8.4);
            pen.ellipse((12.0, 12.0), 3.9, 8.4);
            pen.line((3.8, 12.0), (20.2, 12.0));
        }
        Icon::Cloud => {
            pen.cloud();
        }
        Icon::CloudDownload => {
            pen.cloud();
            pen.line((12.0, 12.2), (12.0, 18.4));
            pen.path(&[(9.2, 15.8), (12.0, 18.6), (14.8, 15.8)]);
        }
        Icon::CloudOff => {
            pen.cloud();
            pen.line((5.0, 4.5), (19.0, 20.0));
        }
        Icon::Bolt => {
            pen.poly(&[
                (13.6, 2.6),
                (5.6, 13.4),
                (11.4, 13.4),
                (10.4, 21.4),
                (18.4, 10.6),
                (12.6, 10.6),
            ]);
        }
        Icon::Plane => {
            pen.poly(&[(20.8, 3.2), (3.2, 10.4), (10.2, 13.6), (13.4, 20.8)]);
            pen.line((10.2, 13.6), (20.8, 3.2));
            pen.line((10.2, 13.6), (10.2, 19.4));
        }
        Icon::Shield | Icon::Security => {
            pen.shield();
        }
        Icon::Verified => {
            pen.shield();
            pen.path(&[(8.6, 12.2), (11.2, 14.8), (15.6, 9.8)]);
        }
        Icon::Server | Icon::Dns => {
            pen.round_rect((3.2, 4.2), (17.6, 6.0), 2.2);
            pen.round_rect((3.2, 13.8), (17.6, 6.0), 2.2);
            pen.dot((7.0, 7.2), 0.9);
            pen.dot((7.0, 16.8), 0.9);
            pen.line((11.0, 7.2), (17.2, 7.2));
            pen.line((11.0, 16.8), (17.2, 16.8));
        }
        Icon::Spark => {
            pen.star((12.0, 12.0), 9.2, 3.0);
            pen.star((18.4, 5.6), 3.2, 1.0);
        }
        Icon::List | Icon::Article | Icon::Description => {
            if icon == Icon::Article || icon == Icon::Description {
                pen.round_rect((4.4, 3.2), (15.2, 17.6), 2.4);
                pen.line((8.0, 8.4), (16.0, 8.4));
                pen.line((8.0, 12.0), (16.0, 12.0));
                pen.line((8.0, 15.6), (13.2, 15.6));
            } else {
                pen.line((8.4, 6.2), (20.4, 6.2));
                pen.line((8.4, 12.0), (20.4, 12.0));
                pen.line((8.4, 17.8), (20.4, 17.8));
                for y in [6.2, 12.0, 17.8] {
                    pen.dot((4.4, y), 1.0);
                }
            }
        }
        Icon::Grid | Icon::Dashboard => {
            pen.round_rect((3.4, 3.4), (7.0, 7.0), 2.0);
            pen.round_rect((13.6, 3.4), (7.0, 7.0), 2.0);
            pen.round_rect((3.4, 13.6), (7.0, 7.0), 2.0);
            pen.round_rect((13.6, 13.6), (7.0, 7.0), 2.0);
        }
        Icon::Gear | Icon::Tune => {
            if icon == Icon::Tune {
                for (y, x) in [(6.0, 9.0), (12.0, 15.0), (18.0, 7.0)] {
                    pen.line((3.4, y), (20.6, y));
                    pen.dot((x, y), 2.0);
                }
            } else {
                pen.circle((12.0, 12.0), 3.0);
                pen.circle((12.0, 12.0), 7.0);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    pen.line(
                        (12.0 + a.cos() * 7.6, 12.0 + a.sin() * 7.6),
                        (12.0 + a.cos() * 9.4, 12.0 + a.sin() * 9.4),
                    );
                }
            }
        }
        Icon::Wifi => {
            pen.wifi();
        }
        Icon::WifiOff => {
            pen.wifi();
            pen.line((4.4, 4.0), (19.6, 20.0));
        }
        Icon::Speed => {
            pen.arc(
                (12.0, 13.4),
                8.2,
                std::f32::consts::PI * 1.06,
                std::f32::consts::PI * 1.94,
                36,
            );
            pen.line((12.0, 13.4), (16.6, 8.8));
            pen.dot((12.0, 13.4), 1.2);
        }
        Icon::Build | Icon::Healing | Icon::Construction => {
            pen.circle((7.4, 7.4), 3.4);
            pen.line((9.9, 9.9), (20.0, 20.0));
            pen.line((16.4, 17.2), (18.0, 15.6));
            pen.line((18.4, 19.2), (20.0, 17.6));
        }
        Icon::Sync | Icon::Restart | Icon::History => {
            pen.arc(
                (12.0, 12.0),
                7.6,
                -0.55,
                3.45,
                40,
            );
            // Два шеврона на концах дуги читаются как вращение.
            pen.path(&[(15.6, 5.0), (18.4, 7.8), (15.4, 10.4)]);
            pen.path(&[(8.4, 18.8), (5.6, 16.0), (8.6, 13.4)]);
            if icon == Icon::History {
                pen.line((12.0, 8.4), (12.0, 12.4));
                pen.line((12.0, 12.4), (15.0, 14.2));
            }
        }
        Icon::Key => {
            pen.circle((7.6, 8.0), 3.4);
            pen.line((10.0, 10.4), (20.0, 20.4));
            pen.line((15.4, 15.8), (17.2, 14.0));
            pen.line((17.8, 18.2), (19.6, 16.4));
        }
        Icon::Power => {
            pen.arc(
                (12.0, 12.6),
                7.6,
                std::f32::consts::FRAC_PI_2 + 0.7,
                std::f32::consts::FRAC_PI_2 - 0.7 + std::f32::consts::TAU,
                44,
            );
            pen.line((12.0, 3.2), (12.0, 11.4));
        }
        Icon::Add | Icon::AddCircle => {
            if icon == Icon::AddCircle {
                pen.circle((12.0, 12.0), 8.4);
            }
            pen.line((12.0, 5.4), (12.0, 18.6));
            pen.line((5.4, 12.0), (18.6, 12.0));
        }
        Icon::Delete => {
            pen.line((4.0, 6.4), (20.0, 6.4));
            pen.path(&[(8.0, 6.4), (8.4, 3.8), (15.6, 3.8), (16.0, 6.4)]);
            pen.path(&[(6.2, 6.4), (7.4, 20.6), (16.6, 20.6), (17.8, 6.4)]);
            pen.line((10.4, 10.0), (10.9, 17.4));
            pen.line((13.6, 10.0), (13.1, 17.4));
        }
        Icon::Edit => {
            pen.path(&[(4.0, 20.0), (4.8, 15.6), (16.2, 4.2), (19.8, 7.8), (8.4, 19.2)]);
            pen.path(&[(4.0, 20.0), (8.4, 19.2)]);
            pen.line((14.0, 6.4), (17.6, 10.0));
        }
        Icon::Check | Icon::Done => {
            pen.path(&[(4.6, 12.4), (9.6, 17.4), (19.6, 6.4)]);
        }
        Icon::Close => {
            pen.line((5.2, 5.2), (18.8, 18.8));
            pen.line((18.8, 5.2), (5.2, 18.8));
        }
        Icon::ChevronRight | Icon::ChevronLeft | Icon::ExpandMore | Icon::ExpandLess => {
            let points = match icon {
                Icon::ChevronRight => [(9.0, 4.6), (16.4, 12.0), (9.0, 19.4)],
                Icon::ChevronLeft => [(15.0, 4.6), (7.6, 12.0), (15.0, 19.4)],
                Icon::ExpandMore => [(5.2, 9.0), (12.0, 16.0), (18.8, 9.0)],
                _ => [(5.2, 15.0), (12.0, 8.0), (18.8, 15.0)],
            };
            // Скруглённый излом: на 16–20 px прямой угол выглядит
            // «пиксельным», дуга читается как настоящая стрелка.
            pen.path_smooth(&points, 2.2);
        }
        Icon::Search => {
            pen.circle((10.6, 10.6), 6.2);
            pen.line((15.2, 15.2), (20.4, 20.4));
        }
        Icon::Rule => {
            pen.line((4.0, 6.4), (20.0, 6.4));
            pen.line((4.0, 17.6), (12.4, 17.6));
            pen.path(&[(13.6, 16.6), (16.0, 19.0), (20.4, 14.0)]);
            pen.line((4.0, 12.0), (15.0, 12.0));
        }
        Icon::Terminal => {
            pen.round_rect((2.8, 4.2), (18.4, 15.6), 2.6);
            pen.path(&[(6.2, 8.6), (9.4, 11.8), (6.2, 15.0)]);
            pen.line((11.4, 15.0), (15.6, 15.0));
        }
        Icon::ArrowBack | Icon::ArrowForward => {
            let left = icon == Icon::ArrowBack;
            let (x0, x1) = if left { (20.0, 4.0) } else { (4.0, 20.0) };
            pen.line((x0, 12.0), (x1, 12.0));
            let (a, b, c) = if left {
                ((9.0, 5.0), (4.0, 12.0), (9.0, 19.0))
            } else {
                ((15.0, 5.0), (20.0, 12.0), (15.0, 19.0))
            };
            pen.path_smooth(&[a, b, c], 2.0);
        }
        Icon::Download | Icon::Upload => {
            let down = icon != Icon::Upload;
            if down {
                pen.line((12.0, 3.6), (12.0, 15.2));
                pen.path(&[(7.4, 10.6), (12.0, 15.4), (16.6, 10.6)]);
                pen.path(&[(4.2, 17.6), (4.2, 20.4), (19.8, 20.4), (19.8, 17.6)]);
            } else {
                pen.line((12.0, 15.2), (12.0, 3.6));
                pen.path(&[(7.4, 8.2), (12.0, 3.4), (16.6, 8.2)]);
                pen.path(&[(4.2, 17.6), (4.2, 20.4), (19.8, 20.4), (19.8, 17.6)]);
            }
        }
        Icon::Link => {
            pen.path(&[(10.2, 13.8), (13.8, 10.2)]);
            pen.path(&[
                (8.4, 15.6),
                (6.2, 17.8),
                (6.2, 17.8),
                (4.4, 16.0),
                (4.4, 13.6),
                (9.4, 8.6),
                (11.8, 8.6),
                (13.4, 10.2),
            ]);
            pen.path(&[
                (15.6, 8.4),
                (17.8, 6.2),
                (19.6, 8.0),
                (19.6, 10.4),
                (14.6, 15.4),
                (12.2, 15.4),
                (10.6, 13.8),
            ]);
        }
        Icon::Lan => {
            pen.round_rect((9.2, 2.8), (5.6, 5.0), 1.4);
            pen.round_rect((9.2, 16.2), (5.6, 5.0), 1.4);
            pen.round_rect((2.8, 9.4), (5.6, 5.2), 1.4);
            pen.path(&[(7.0, 9.4), (7.0, 7.8), (12.0, 7.8), (12.0, 16.2)]);
            pen.line((12.0, 12.0), (18.4, 12.0));
        }
        Icon::SwapVert => {
            pen.line((8.0, 3.6), (8.0, 20.0));
            pen.path(&[(4.6, 7.0), (8.0, 3.4), (11.4, 7.0)]);
            pen.line((16.0, 20.4), (16.0, 4.0));
            pen.path(&[(12.6, 17.0), (16.0, 20.6), (19.4, 17.0)]);
        }
        Icon::Filter => {
            pen.poly(&[(3.6, 5.2), (20.4, 5.2), (14.0, 12.8), (14.0, 19.8), (10.0, 21.4), (10.0, 12.8)]);
        }
        Icon::Play => {
            pen.painter.add(Shape::convex_polygon(
                vec![pen.p(7.4, 4.2), pen.p(20.0, 12.0), pen.p(7.4, 19.8)],
                pen.stroke.color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            pen.painter.rect_filled(
                Rect::from_min_size(pen.p(5.4, 5.4), Vec2::splat(13.2 * pen.k)),
                CornerRadius::same((3.0 * pen.k) as u8),
                pen.stroke.color,
            );
        }
        Icon::Help => {
            pen.circle((12.0, 12.0), 8.4);
            pen.arc(
                (12.0, 9.4),
                3.1,
                std::f32::consts::PI * 1.05,
                std::f32::consts::PI * 2.5,
                22,
            );
            pen.line((12.0, 12.5), (12.0, 14.2));
            pen.dot((12.0, 17.0), 1.0);
        }
        Icon::Location => {
            pen.path(&[
                (12.0, 21.2),
                (5.6, 13.6),
                (5.6, 13.6),
                (4.2, 10.0),
                (5.6, 6.2),
                (9.0, 4.0),
                (12.0, 3.4),
                (15.0, 4.0),
                (18.4, 6.2),
                (19.8, 10.0),
                (18.4, 13.6),
                (12.0, 21.2),
            ]);
            pen.circle((12.0, 9.8), 2.6);
        }
        Icon::Rocket => {
            pen.path(&[(12.0, 2.8), (16.4, 8.0), (16.4, 14.4), (12.0, 18.4), (7.6, 14.4), (7.6, 8.0), (12.0, 2.8)]);
            pen.circle((12.0, 9.4), 2.2);
            pen.path(&[(7.6, 12.6), (4.2, 16.0), (6.0, 20.6), (9.0, 17.4)]);
            pen.path(&[(16.4, 12.6), (19.8, 16.0), (18.0, 20.6), (15.0, 17.4)]);
        }
        Icon::Devices => {
            pen.round_rect((2.6, 4.8), (13.0, 9.4), 1.8);
            pen.line((6.4, 19.4), (13.4, 19.4));
            pen.line((9.0, 14.2), (9.0, 19.4));
            pen.round_rect((15.0, 8.2), (6.4, 12.4), 1.8);
            pen.line((17.2, 17.4), (19.2, 17.4));
        }
        Icon::DataUsage => {
            pen.line((3.6, 20.4), (20.4, 20.4));
            for (x, h) in [(6.4, 6.4), (12.0, 11.0), (17.6, 15.6)] {
                pen.round_rect((x - 1.6, 20.4 - h), (3.2, h), 1.4);
            }
        }
        Icon::Timer | Icon::Schedule => {
            if icon == Icon::Schedule {
                pen.round_rect((3.4, 5.2), (17.2, 15.6), 2.4);
                pen.line((3.4, 9.6), (20.6, 9.6));
                pen.line((7.6, 3.2), (7.6, 6.2));
                pen.line((16.4, 3.2), (16.4, 6.2));
                pen.line((8.4, 13.2), (11.4, 13.2));
                pen.line((8.4, 17.0), (14.6, 17.0));
            } else {
                pen.circle((12.0, 13.4), 7.6);
                pen.line((9.6, 2.6), (14.4, 2.6));
                pen.line((12.0, 2.6), (12.0, 5.8));
                pen.line((12.0, 13.4), (12.0, 8.8));
                pen.line((12.0, 13.4), (15.6, 15.4));
            }
        }
        Icon::Bug => {
            pen.circle((12.0, 12.6), 5.0);
            pen.line((12.0, 7.6), (12.0, 4.6));
            pen.line((5.4, 8.0), (8.2, 10.0));
            pen.line((18.6, 8.0), (15.8, 10.0));
            pen.line((4.2, 13.0), (7.0, 13.0));
            pen.line((19.8, 13.0), (17.0, 13.0));
            pen.line((5.4, 18.0), (8.2, 16.0));
            pen.line((18.6, 18.0), (15.8, 16.0));
        }
        Icon::SmartToy => {
            pen.round_rect((3.6, 7.0), (16.8, 11.6), 3.0);
            pen.line((12.0, 7.0), (12.0, 3.6));
            pen.dot((12.0, 2.8), 1.1);
            pen.dot((8.8, 12.2), 1.1);
            pen.dot((15.2, 12.2), 1.1);
            pen.line((9.0, 16.2), (15.0, 16.2));
        }
        Icon::Folder => {
            pen.path(&[
                (3.4, 6.2),
                (9.6, 6.2),
                (11.4, 8.4),
                (20.6, 8.4),
                (20.6, 19.4),
                (3.4, 19.4),
                (3.4, 6.2),
            ]);
        }
        Icon::Block => {
            pen.circle((12.0, 12.0), 8.4);
            pen.line((6.2, 17.8), (17.8, 6.2));
        }
        Icon::Person => {
            pen.circle((12.0, 8.2), 3.8);
            pen.arc((12.0, 20.6), 6.4, std::f32::consts::PI, std::f32::consts::TAU, 30);
        }
        Icon::Notifications => {
            pen.path(&[
                (5.8, 17.0),
                (5.8, 10.6),
                (7.0, 6.6),
                (12.0, 4.4),
                (17.0, 6.6),
                (18.2, 10.6),
                (18.2, 17.0),
            ]);
            pen.line((4.0, 17.0), (20.0, 17.0));
            pen.arc((12.0, 17.4), 2.4, 0.0, std::f32::consts::PI, 16);
        }
        Icon::InstallDesktop | Icon::AdminPanel => {
            pen.round_rect((2.8, 3.8), (15.8, 11.4), 2.2);
            pen.line((6.0, 19.0), (14.4, 19.0));
            pen.line((9.6, 15.2), (9.6, 19.0));
            if icon == Icon::InstallDesktop {
                pen.line((16.6, 15.0), (16.6, 20.6));
                pen.path(&[(14.4, 18.4), (16.6, 20.8), (18.8, 18.4)]);
            } else {
                pen.circle((16.6, 16.6), 2.4);
            }
        }
        Icon::ManageAccounts => {
            pen.circle((10.0, 8.0), 3.6);
            pen.arc((10.0, 19.6), 5.8, std::f32::consts::PI, std::f32::consts::TAU, 26);
            pen.circle((18.4, 17.0), 2.6);
        }
        Icon::Insights => {
            pen.path(&[(3.4, 19.8), (3.4, 12.0)]);
            pen.path(&[(8.0, 19.8), (8.0, 8.6)]);
            pen.path(&[(12.6, 19.8), (12.6, 14.4)]);
            pen.path(&[(17.2, 19.8), (17.2, 4.6)]);
        }
        Icon::Monitoring => {
            pen.path(&[
                (2.8, 13.4),
                (6.8, 13.4),
                (9.2, 6.4),
                (12.8, 19.0),
                (15.4, 11.2),
                (17.2, 13.4),
                (21.2, 13.4),
            ]);
        }
        Icon::RadioOn | Icon::RadioOff => {
            pen.circle((12.0, 12.0), 8.4);
            if icon == Icon::RadioOn {
                pen.painter.circle_filled(pen.p(12.0, 12.0), 3.4 * pen.k, pen.stroke.color);
            }
        }
        Icon::Share => {
            pen.dot((6.2, 12.0), 1.6);
            pen.dot((17.4, 6.0), 1.6);
            pen.dot((17.4, 18.0), 1.6);
            pen.line((7.6, 11.2), (16.0, 6.8));
            pen.line((7.6, 12.8), (16.0, 17.2));
        }
        Icon::Paste => {
            pen.round_rect((4.6, 4.6), (14.8, 16.2), 2.2);
            pen.round_rect((8.4, 2.8), (7.2, 4.0), 1.4);
            pen.line((8.0, 10.0), (16.0, 10.0));
            pen.line((8.0, 14.0), (13.4, 14.0));
        }
        Icon::More => {
            pen.dot((12.0, 5.0), 1.4);
            pen.dot((12.0, 12.0), 1.4);
            pen.dot((12.0, 19.0), 1.4);
        }
    }
}

/// Мини-перо: координаты задаются на сетке 24×24, поэтому иконки рисуются
/// одинаково при любом размере.
/// Залитый щит: контур и внутренность одним цветом, поверх — знак галочки
/// цветом подложки. Нужен в плашках внимания, где контурный значок теряется.
pub fn draw_shield_filled(
    painter: &egui::Painter,
    rect: Rect,
    color: Color32,
    inner: Color32,
) {
    let size = rect.width().min(rect.height()).max(1.0);
    let box_size = size * 20.0 / 24.0;
    let min = rect.center() - Vec2::splat(box_size * 0.5);
    let k = box_size / 24.0;
    let p = |x: f32, y: f32| min + Vec2::new(x, y) * k;
    let outline = [
        (12.0, 3.0),
        (20.0, 6.2),
        (20.0, 11.4),
        (18.6, 15.2),
        (15.6, 18.8),
        (12.0, 21.2),
        (8.4, 18.8),
        (5.4, 15.2),
        (4.0, 11.4),
        (4.0, 6.2),
    ];
    let points: Vec<Pos2> = outline.iter().map(|(x, y)| p(*x, *y)).collect();
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    let check: Vec<Pos2> = [(8.3, 12.0), (10.9, 14.7), (15.8, 9.2)]
        .iter()
        .map(|(x, y)| p(*x, *y))
        .collect();
    painter.add(Shape::line(
        check,
        Stroke::new((k * 2.1).clamp(1.4, 2.2), inner),
    ));
}

struct Pen<'a> {
    painter: &'a egui::Painter,
    min: Pos2,
    k: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.min + Vec2::new(x, y) * self.k
    }

    fn line(&self, a: (f32, f32), b: (f32, f32)) {
        self.painter
            .line_segment([self.p(a.0, a.1), self.p(b.0, b.1)], self.stroke);
    }

    fn path(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter
            .add(Shape::line(points, self.stroke));
    }

    /// Ломаная со скруглёнными изломами: угол срезается дугой радиуса
    /// `radius` (в клетках сетки). На 16–20 px прямой стык выглядит
    /// пиксельным, скруглённый читается как настоящая стрелка.
    fn path_smooth(&self, points: &[(f32, f32)], radius: f32) {
        if points.len() < 3 {
            self.path(points);
            return;
        }
        let src: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        let mut out = Vec::with_capacity(src.len() * 7);
        out.push(src[0]);
        for w in src.windows(3) {
            let (a, b, c) = (w[0], w[1], w[2]);
            let r = (radius * self.k)
                .min(a.distance(b) * 0.5)
                .min(b.distance(c) * 0.5);
            if r <= 0.2 {
                out.push(b);
                continue;
            }
            let start = b + (a - b).normalized() * r;
            let end = b + (c - b).normalized() * r;
            const STEPS: usize = 6;
            for i in 0..=STEPS {
                let t = i as f32 / STEPS as f32;
                let mt = 1.0 - t;
                let point = start.to_vec2() * (mt * mt)
                    + b.to_vec2() * (2.0 * mt * t)
                    + end.to_vec2() * (t * t);
                out.push(Pos2::new(point.x, point.y));
            }
        }
        out.push(*src.last().unwrap());
        self.painter.add(Shape::line(out, self.stroke));
    }

    fn poly(&self, points: &[(f32, f32)]) {
        let mut points: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        if let Some(first) = points.first().copied() {
            points.push(first);
        }
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn circle(&self, center: (f32, f32), radius: f32) {
        self.painter
            .circle_stroke(self.p(center.0, center.1), radius * self.k, self.stroke);
    }

    fn dot(&self, center: (f32, f32), radius: f32) {
        self.painter
            .circle_filled(self.p(center.0, center.1), radius * self.k, self.stroke.color);
    }

    fn round_rect(&self, min: (f32, f32), size: (f32, f32), radius: f32) {
        let rect = Rect::from_min_size(
            self.p(min.0, min.1),
            Vec2::new(size.0 * self.k, size.1 * self.k),
        );
        self.painter.rect_stroke(
            rect,
            CornerRadius::same((radius * self.k).round().clamp(0.0, 255.0) as u8),
            self.stroke,
            StrokeKind::Inside,
        );
    }

    /// Дуга эллипса: `a0`…`a1` в радианах, 0 — вправо, дальше по часовой.
    fn arc(&self, center: (f32, f32), radius: f32, a0: f32, a1: f32, steps: usize) {
        self.ellipse_arc(center, (radius, radius), a0, a1, steps);
    }

    fn ellipse_arc(
        &self,
        center: (f32, f32),
        radii: (f32, f32),
        a0: f32,
        a1: f32,
        steps: usize,
    ) {
        let steps = steps.max(2);
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
                self.p(
                    center.0 + radii.0 * a.cos(),
                    center.1 + radii.1 * a.sin(),
                )
            })
            .collect();
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn ellipse(&self, center: (f32, f32), rx: f32, ry: f32) {
        self.ellipse_arc(
            center,
            (rx, ry),
            0.0,
            std::f32::consts::TAU,
            40,
        );
    }

    /// Стрелка: две короткие линии от кончика назад.
    fn arrow_head(&self, tip: (f32, f32), angle: f32, size: f32) {
        for delta in [-0.55_f32, 0.55] {
            let a = angle + delta;
            self.line(
                tip,
                (tip.0 - a.cos() * size * 2.0, tip.1 - a.sin() * size * 2.0),
            );
        }
    }

    fn star(&self, center: (f32, f32), outer: f32, inner: f32) {
        let mut points = Vec::with_capacity(8);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
            let r = if i % 2 == 0 { outer } else { inner };
            points.push((center.0 + a.cos() * r, center.1 + a.sin() * r));
        }
        self.poly(&points);
    }

    fn shield(&self) {
        self.path(&[
            (12.0, 3.0),
            (20.0, 6.2),
            (20.0, 11.4),
            (18.6, 15.2),
            (15.6, 18.8),
            (12.0, 21.2),
            (8.4, 18.8),
            (5.4, 15.2),
            (4.0, 11.4),
            (4.0, 6.2),
            (12.0, 3.0),
        ]);
    }

    fn cloud(&self) {
        self.path(&[
            (6.4, 18.2),
            (17.0, 18.2),
            (19.6, 17.0),
            (20.4, 14.4),
            (19.2, 12.0),
            (16.8, 11.0),
            (16.0, 8.4),
            (13.8, 6.6),
            (11.0, 6.6),
            (8.6, 8.4),
            (7.8, 11.2),
            (5.4, 12.0),
            (4.2, 14.2),
            (4.8, 16.8),
            (6.4, 18.2),
        ]);
    }

    fn wifi(&self) {
        self.arc(
            (12.0, 18.0),
            9.0,
            std::f32::consts::PI * 1.20,
            std::f32::consts::PI * 1.80,
            20,
        );
        self.arc(
            (12.0, 18.0),
            6.2,
            std::f32::consts::PI * 1.18,
            std::f32::consts::PI * 1.82,
            18,
        );
        self.arc(
            (12.0, 18.0),
            3.4,
            std::f32::consts::PI * 1.15,
            std::f32::consts::PI * 1.85,
            14,
        );
        self.dot((12.0, 18.0), 1.15);
    }
}
