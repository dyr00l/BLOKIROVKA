//! Иконки приложения - Lucide.
//!
//! Раньше здесь был собственный набор линий на сетке 24×24. Теперь рисунок
//! берётся из шрифта Lucide (ISC, `assets/fonts/Lucide.ttf`): он вшит в
//! бинарник, поэтому интерфейс одинаков на любой машине и не зависит от
//! системных шрифтов. В шрифт включены только используемые глифы (80 штук),
//! поэтому файл занимает ~30 КБ.
//!
//! Соответствие вариантов `Icon` именам Lucide зафиксировано в
//! `Icon::glyph()`; добавляя иконку, сверяйтесь с https://lucide.dev/icons.

use eframe::egui::{self, Color32, FontFamily, FontId, Rect};

use super::widgets::Icon;

/// Нарисовать иконку в квадрате `rect`.
pub fn draw(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    if matches!(icon, Icon::Copy) {
        let s = rect.width().min(rect.height()).max(1.0);
        let stroke = egui::Stroke::new((s * 0.11).clamp(1.2, 2.0), color);
        let box_s = s * 0.62;
        let back = Rect::from_min_size(
            egui::pos2(rect.left() + s * 0.10, rect.top() + s * 0.10),
            egui::vec2(box_s, box_s),
        );
        let front = Rect::from_min_size(
            egui::pos2(rect.right() - s * 0.10 - box_s, rect.bottom() - s * 0.10 - box_s),
            egui::vec2(box_s, box_s),
        );
        let r = egui::CornerRadius::same((s * 0.12).round().max(2.0) as u8);
        painter.line_segment(
            [egui::pos2(back.left(), back.bottom() - 2.0), back.left_top()],
            stroke,
        );
        painter.line_segment(
            [back.left_top(), egui::pos2(back.right() - 2.0, back.top())],
            stroke,
        );
        painter.rect_stroke(front, r, stroke, egui::StrokeKind::Inside);
        return;
    }
    let size = rect.width().min(rect.height()).max(1.0);
    // Lucide рисует в квадрате 24×24 с полем 2 px, а шрифт масштабируется по
    // em. Коэффициент 1.2 компенсирует это поле; выравнивание по mesh_bounds
    // ставит сам рисунок точно по центру кнопки без перекоса метрик шрифта.
    let font = FontId::new(size * 1.2, icon_family());
    let galley = painter.layout_no_wrap(icon.glyph().to_string(), font, color);
    let visual_center = if galley.mesh_bounds.width() > 0.0 && galley.mesh_bounds.height() > 0.0 {
        galley.mesh_bounds.center()
    } else {
        galley.rect.center()
    };
    painter.galley(rect.center() - visual_center.to_vec2(), galley, color);
}

fn icon_family() -> FontFamily {
    FontFamily::Name(std::sync::Arc::from("icons"))
}

fn cp(code: u32) -> char {
    char::from_u32(code).unwrap_or('\u{e000}')
}

impl Icon {
    /// Кодовая точка глифа Lucide. Имена - как на lucide.dev/icons.
    pub fn glyph(self) -> char {
        match self {
            Icon::Home => cp(0xE0F5),           // house
            Icon::Compass => cp(0xE09B),        // compass
            Icon::Globe => cp(0xE0E8),          // globe
            Icon::Cloud => cp(0xE088),          // cloud
            Icon::Bolt => cp(0xE1B4),           // zap
            Icon::Plane => cp(0xE1DE),          // plane
            Icon::Shield => cp(0xE158),         // shield
            Icon::Server => cp(0xE153),         // server
            Icon::Spark => cp(0xE412),          // sparkles
            Icon::List => cp(0xE106),           // list
            Icon::Grid => cp(0xE0FF),           // layout-grid
            Icon::Gear => cp(0xE154),           // settings
            Icon::Wifi => cp(0xE1AE),           // wifi
            Icon::WifiOff => cp(0xE1AF),        // wifi-off
            Icon::Dns => cp(0xE3BF),            // router
            Icon::Speed => cp(0xE1BF),          // gauge
            Icon::Build => cp(0xE0EC),          // hammer
            Icon::Sync => cp(0xE145),           // refresh-cw
            Icon::Key => cp(0xE0FD),            // key
            Icon::Power => cp(0xE140),          // power
            Icon::Add => cp(0xE13D),            // plus
            Icon::Delete => cp(0xE18E),         // trash-2
            Icon::Edit => cp(0xE1F9),           // pencil
            Icon::Check => cp(0xE06C),          // check
            Icon::Close => cp(0xE1B2),          // x
            Icon::ChevronRight => cp(0xE06F),   // chevron-right
            Icon::ChevronLeft => cp(0xE06E),    // chevron-left
            Icon::ExpandMore => cp(0xE06D),     // chevron-down
            Icon::Search => cp(0xE151),         // search
            Icon::Tune => cp(0xE29A),           // sliders-horizontal
            Icon::Rule => cp(0xE1D0),           // list-checks
            Icon::Terminal => cp(0xE181),       // terminal
            Icon::Article => cp(0xE348),        // newspaper
            Icon::History => cp(0xE1F5),        // history
            Icon::ArrowBack => cp(0xE048),      // arrow-left
            Icon::ArrowForward => cp(0xE049),   // arrow-right
            Icon::Download => cp(0xE0B2),       // download
            Icon::Upload => cp(0xE19E),         // upload
            Icon::Link => cp(0xE102),           // link
            Icon::Lan => cp(0xE4E3),            // cable
            Icon::SwapVert => cp(0xE37D),       // arrow-up-down
            Icon::Filter => cp(0xE0DC),         // filter
            Icon::Play => cp(0xE13C),           // play
            Icon::Stop => cp(0xE167),           // square
            Icon::Restart => cp(0xE149),        // rotate-cw
            Icon::Help => cp(0xE082),           // circle-help
            Icon::Verified => cp(0xE241),       // badge-check
            Icon::Location => cp(0xE111),       // map-pin
            Icon::Rocket => cp(0xE286),         // rocket
            Icon::Language => cp(0xE0FE),       // languages
            Icon::Devices => cp(0xE3A2),        // monitor-smartphone
            Icon::DataUsage => cp(0xE068),      // chart-no-axes-column
            Icon::Timer => cp(0xE1E0),          // timer
            Icon::Security => cp(0xE1FF),       // shield-check
            Icon::Bug => cp(0xE20C),            // bug
            Icon::Construction => cp(0xE3B4),   // construction
            Icon::Healing => cp(0xE1B1),        // wrench
            Icon::SmartToy => cp(0xE1BB),       // bot
            Icon::Folder => cp(0xE0D7),         // folder
            Icon::Description => cp(0xE0CC),    // file-text
            Icon::Block => cp(0xE051),          // ban
            Icon::Person => cp(0xE19F),         // user
            Icon::Notifications => cp(0xE059),  // bell
            Icon::Schedule => cp(0xE304),       // calendar-clock
            Icon::CloudDownload => cp(0xE089),  // cloud-download
            Icon::CloudOff => cp(0xE08D),       // cloud-off
            Icon::InstallDesktop => cp(0xE421), // monitor-down
            Icon::AdminPanel => cp(0xE342),     // user-cog
            Icon::ManageAccounts => cp(0xE1A4), // users
            Icon::Dashboard => cp(0xE1C1),      // layout-dashboard
            Icon::Insights => cp(0xE2A5),       // chart-line
            Icon::Monitoring => cp(0xE038),     // activity
            Icon::RadioOn => cp(0xE142),        // radio
            Icon::RadioOff => cp(0xE6DD),       // radio-off
            Icon::Done => cp(0xE226),           // circle-check
            Icon::Share => cp(0xE156),          // share-2
            Icon::Paste => cp(0xE085),          // clipboard
            Icon::Copy => cp(0xE085),           // drawn directly in icons::draw
            Icon::More => cp(0xE0B6),           // ellipsis
            Icon::ExpandLess => cp(0xE070),     // chevron-up
            Icon::AddCircle => cp(0xE081),      // circle-plus
        }
    }
}
