//! Главный экран: состояние сети, три подсистемы, Auto и «Починить интернет».
//!
//! Композиция — как на студийном сайте: крупная строка состояния, под ней три
//! карточки и мягкое свечение вместо фона. Раскладка фиксированная,
//! поэтому экран не «дышит» при переключениях.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::health::HealthLevel;
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    if s.auto && s.warp_connected {
        ui.label(
            egui::RichText::new(
                "Auto включён, но WARP подключён: проверки начнутся после его выключения.",
            )
            .size(11.5)
            .color(theme::warn()),
        );
        ui.add_space(10.0);
    }

    if !s.admin {
        admin_banner(ui, ctx);
        ui.add_space(14.0);
    }

    hero(ui, ctx);
    ui.add_space(22.0);
    overview(ui, ctx);

    if s.install.is_some() {
        ui.add_space(14.0);
        install_card(ui, ctx);
    }

    // «Починить интернет» — у нижней кромки видимой области, а не сразу под
    // Auto. На высоком окне между ними остаётся воздух, на низком — минимум
    // 28 px и обычная прокрутка.
    let viewport_bottom = ui.clip_rect().bottom() - 24.0;
    let gap = (viewport_bottom - ui.cursor().top() - REPAIR_H).max(28.0);
    ui.add_space(gap);
    repair_footer(ui, ctx);
}

// ─────────────────────────────────────── заголовок

/// Названия сервисов, которые не отвечают: не больше трёх, чтобы подпись
/// оставалась строкой, а не списком. Благодаря им состояние «часть сайтов
/// не открывается» говорит, что именно сломалось.
fn failing_titles(s: &crate::core::runtime::Snapshot, max: usize) -> Option<String> {
    let names: Vec<&str> = s
        .services
        .iter()
        .filter(|x| x.level == HealthLevel::Down)
        .map(|x| x.title.as_str())
        .take(max)
        .collect();
    if names.is_empty() {
        None
    } else {
        Some(names.join(" · "))
    }
}

fn hero(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let width = ui.available_width();
    let height = 126.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.expand2(egui::vec2(0.0, 12.0)));

    // Свечение сцены уже нарисовано под содержимым (см. `app.rs`), здесь
    // только едва заметный тёплый акцент за заголовком.
    aura(
        &painter,
        egui::pos2(rect.right() - width * 0.18, rect.top() + 8.0),
        260.0,
        theme::accent(),
    );

    painter.text(
        egui::pos2(rect.left(), rect.top() + 1.0),
        egui::Align2::LEFT_TOP,
        "СОСТОЯНИЕ СЕТИ",
        theme::medium(10.5),
        theme::text_faint(),
    );

    // Режим живёт в кнопке Auto под карточками: отдельная пилюля справа
    // только дублировала состояние и спорила с заголовком.

    let danger = !s.online && s.cause.is_some();
    let any_on = s.want_vpn || s.want_dpi || s.want_tg;
    // «Проверяю сеть» показываем только на самой первой проверке, когда
    // результата ещё нет. Иначе заголовок мигал бы каждые полминуты между
    // «Интернет под контролем» и «Проверяю сеть».
    let first_probe = s.probing && s.health == HealthLevel::Unknown;
    // Если часть сервисов не отвечает, честнее сказать об этом, чем писать
    // «Интернет под контролем»: иначе непонятно, зачем нужна помощь.
    let broken = s.health == HealthLevel::Down && any_on;
    // Ошибка подсистемы — тоже часть состояния сети. Без этой ветки экран
    // писал «Работает вручную», хотя карточка горела красным.
    let failed = [
        ("VPN", &s.vpn),
        ("Zapret", &s.dpi),
        ("TgWsProxy", &s.tg),
    ]
    .into_iter()
    .find(|(_, sub)| sub.state == SubState::Error);
    let headline = if danger {
        "Нет доступа к сети".to_string()
    } else if first_probe {
        "Проверяю сеть".to_string()
    } else if broken {
        "Часть сайтов не открывается".to_string()
    } else if let Some((name, _)) = failed {
        format!("{name} не запустился")
    } else if s.auto {
        "Интернет под контролем".to_string()
    } else if !any_on {
        "Всё выключено".to_string()
    } else {
        "Работает вручную".to_string()
    };
    painter.text(
        egui::pos2(rect.left(), rect.top() + 24.0),
        egui::Align2::LEFT_TOP,
        headline,
        theme::display(40.0),
        theme::text(),
    );

    // «Включено» считаем по фактическому состоянию, а не по желанию: если
    // прокси не смог занять порт, писать «включено» нельзя.
    let active = [s.vpn.state, s.dpi.state, s.tg.state]
        .iter()
        .filter(|state| {
            !matches!(
                state,
                SubState::Off | SubState::Error | SubState::NotInstalled
            )
        })
        .count();
    let sub = if let Some(cause) = s.cause.filter(|_| !s.online) {
        cause.text().to_string()
    } else if let Some(action) = &s.auto_action {
        action.clone()
    } else if first_probe {
        "Смотрю, открываются ли сайты и отвечает ли DNS. Обычно пара секунд.".to_string()
    } else if broken {
        match failing_titles(s, 3) {
            Some(names) => format!(
                "Не отвечают: {names}. Нажмите «Починить интернет» — сброшу DNS и прокси."
            ),
            None => {
                "Сайты не отвечают. Нажмите «Починить интернет» — сброшу DNS и прокси."
                    .to_string()
            }
        }
    } else if failed.is_some() {
        // Текст ошибки приходит от движка и часто технический (английский
        // текст библиотеки), поэтому в заголовке не показываем его целиком.
        "Причина — в журнале: «Настройки» → «Журнал».".to_string()
    } else {
        let checked = match s.last_probe_secs {
            Some(secs) if secs < 60 => format!("проверено {secs} с назад"),
            Some(secs) => format!("проверено {} мин назад", secs / 60),
            None => "проверка ещё не проходила".to_string(),
        };
        let network = if s.network.is_empty() {
            "сеть неизвестна"
        } else {
            &s.network
        };
        format!("{network} · включено {active} из 3 · {checked}")
    };
    let sub_color = if danger {
        theme::danger()
    } else {
        theme::text_faint()
    };
    painter.text(
        egui::pos2(rect.left(), rect.top() + 82.0),
        egui::Align2::LEFT_TOP,
        crate::util::clamp_text(&sub, 110),
        egui::FontId::proportional(12.5),
        sub_color,
    );
}

// ─────────────────────────────────────── карточки подсистем

const CARD_H: f32 = 158.0;
const AUTO_H: f32 = 40.0;
/// Воздух между карточками и пилюлей Auto. Линии-ветви убраны: они читались
/// как схема и не нравились никому из смотревших.
const AUTO_GAP: f32 = 20.0;
const REPAIR_H: f32 = 56.0;
/// На широком окне три карточки не растягиваются на весь экран: группа
/// ограничена по ширине и центрируется.
const CARD_MAX_W: f32 = 318.0;

fn overview(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let width = ui.available_width();
    let total_h = CARD_H + AUTO_GAP + AUTO_H;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, total_h), egui::Sense::hover());

    let gap = 16.0;
    let card_w = ((width - gap * 2.0) / 3.0).clamp(180.0, CARD_MAX_W);
    let group_w = card_w * 3.0 + gap * 2.0;
    let cards_left = area.left() + ((width - group_w) * 0.5).max(0.0);
    let cards_top = area.top();
    let auto_top = cards_top + CARD_H + AUTO_GAP;
    let auto_w = 182.0_f32.min(width * 0.6);
    let auto_rect = egui::Rect::from_center_size(
        egui::pos2(area.center().x, auto_top + AUTO_H * 0.5),
        egui::vec2(auto_w, AUTO_H),
    );

    let s = ctx.snap;
    let auto = s.auto;
    let entries = [
        CardSpec {
            active: s.want_vpn,
            state: if s.want_vpn { s.vpn.state } else { SubState::Off },
            icon: Icon::Globe,
            title: "VPN",
        },
        CardSpec {
            active: s.want_dpi,
            state: if s.want_dpi { s.dpi.state } else { SubState::Off },
            icon: Icon::Shield,
            title: "Zapret",
        },
        CardSpec {
            active: s.want_tg,
            state: if s.want_tg { s.tg.state } else { SubState::Off },
            icon: Icon::Link,
            title: "TgWsProxy",
        },
    ];

    let mut rects = Vec::with_capacity(3);
    for (index, spec) in entries.iter().enumerate() {
        let left = cards_left + index as f32 * (card_w + gap);
        let rect = egui::Rect::from_min_size(
            egui::pos2(left, cards_top),
            egui::vec2(card_w, CARD_H),
        );
        rects.push(rect);
        let resp = draw_card(ui, rect, spec, auto);
        if resp.clicked() {
            // Клик по карточке — включить/выключить подсистему. Если сейчас
            // всем управляет Auto, клик означает «хочу вручную».
            if auto {
                ctx.send(Command::SetAuto(false));
            }
            match spec.title {
                "VPN" => ctx.send(Command::SetVpn(!spec.active)),
                "Zapret" => ctx.send(Command::SetDpi(!spec.active)),
                _ => ctx.send(Command::SetTg(!spec.active)),
            }
        }
    }

    // Линий от карточек к Auto больше нет: группа и так читается сверху
    // вниз, а «дерево» из отрезков выглядело чужеродной схемой.

    // Кнопка Auto.
    let auto_resp = ui.interact(
        auto_rect,
        ui.id().with("auto_toggle"),
        egui::Sense::click(),
    );
    draw_auto_button(
        ui,
        auto_rect,
        auto,
        auto_resp.hovered(),
        auto_resp.is_pointer_button_down_on(),
    );
    if auto_resp.clicked() {
        ctx.send(Command::SetAuto(!auto));
    }
    auto_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if auto {
            "Выключить Auto и вернуть ручное управление"
        } else {
            "Auto сам включит нужную защиту для проблемных сервисов"
        });
}

struct CardSpec {
    active: bool,
    state: SubState,
    icon: Icon,
    title: &'static str,
}

fn draw_card(ui: &mut egui::Ui, rect: egui::Rect, spec: &CardSpec, auto: bool) -> egui::Response {
    // Карточка кликабельна всегда: в ручном режиме переключает подсистему,
    // в Auto — выключает Auto и переключает вручную.
    let resp = ui.interact(rect, ui.id().with(("sub_card", spec.title)), egui::Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = egui::CornerRadius::same(theme::radius_card());

    let color = if spec.active {
        state_color(spec.state)
    } else {
        theme::text_faint()
    };
    let loading = matches!(spec.state, SubState::Starting | SubState::Stopping);
    let error = matches!(spec.state, SubState::Error);
    let missing = matches!(spec.state, SubState::NotInstalled);

    let top = if pressed {
        theme::mix(theme::card(), theme::text(), 0.06)
    } else if hovered {
        theme::card_hover()
    } else if spec.active {
        theme::mix(theme::card_hover(), color, 0.05)
    } else {
        theme::card()
    };
    // Обводки нет: карточка отделяется от холста только заливкой и
    // градиентом. Ошибку и «не установлено» показывает не рамка, а тон
    // подложки — состояние всё равно подписано текстом с точкой.
    let fill = if error {
        theme::mix(theme::card(), theme::danger(), 0.07)
    } else if missing {
        theme::mix(theme::card(), theme::warn(), 0.06)
    } else {
        top
    };
    painter.rect_filled(rect, radius, fill);
    if hovered || spec.active {
        vertical_gradient(&painter, rect, radius.nw as f32, top, theme::card());
        top_highlight(&painter, rect, radius.nw as f32);
    }

    // Загрузка идёт по периметру карточки, а не мигает внутри.
    if loading {
        let time = ui.input(|i| i.time) as f32;
        draw_perimeter_progress(&painter, rect, radius, time, theme::warn());
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    // Иконка в мягком квадрате без рамки — единственный акцент поверхности.
    let icon_box = egui::Rect::from_min_size(rect.min + egui::vec2(18.0, 16.0), egui::vec2(44.0, 44.0));
    painter.rect_filled(
        icon_box,
        egui::CornerRadius::same(14),
        if spec.active {
            color.gamma_multiply(0.10)
        } else {
            theme::overlay(4)
        },
    );
    draw_icon(
        &painter,
        icon_box.shrink(12.0),
        spec.icon,
        if spec.active { color } else { theme::text_dim() },
    );

    painter.text(
        egui::pos2(rect.left() + 18.0, rect.top() + 78.0),
        egui::Align2::LEFT_TOP,
        spec.title,
        theme::semibold(17.0),
        theme::text(),
    );

    let (label, label_color) = if !spec.active {
        ("выключен", theme::text_faint())
    } else {
        (spec.state.label(), color)
    };
    // Точку и подпись ставим по одной оси: центр галереи текста = центр
    // кружка. Иначе точка висит выше строки и карточка выглядит кривой.
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(12.0),
        label_color,
    );
    let text_left = rect.left() + 34.0;
    let text_top = rect.top() + 104.0;
    let center_y = text_top + galley.size().y * 0.5;
    painter.circle_filled(
        egui::pos2(rect.left() + 22.0, center_y),
        3.2,
        label_color,
    );
    painter.galley(egui::pos2(text_left, text_top), galley, label_color);

    if spec.active {
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 18.0, rect.bottom() - 18.0),
                egui::vec2(26.0, 2.0),
            ),
            egui::CornerRadius::same(2),
            color,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if auto {
            "Выключить Auto и переключить вручную"
        } else if spec.active {
            "Выключить"
        } else {
            "Включить"
        })
}

/// Дуга по периметру скруглённого прямоугольника.
fn draw_perimeter_progress(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: egui::CornerRadius,
    time: f32,
    color: egui::Color32,
) {
    let path = rounded_path(rect.shrink(1.5), radius.nw as f32, 220);
    if path.len() < 4 {
        return;
    }
    let total = path.len();
    let head = ((time * 0.55) % 1.0) * total as f32;
    let tail_len = (total as f32 * 0.24) as usize;
    let mut points = Vec::with_capacity(tail_len + 1);
    for offset in 0..=tail_len {
        let index = (head as usize + offset) % total;
        points.push(path[index]);
    }
    painter.add(egui::epaint::Shape::line(
        points,
        egui::Stroke::new(2.0_f32, color),
    ));
}

/// Точки скруглённого прямоугольника по часовой стрелке.
fn rounded_path(rect: egui::Rect, radius: f32, steps: usize) -> Vec<egui::Pos2> {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut out = Vec::with_capacity(steps);
    let corners = [
        (egui::pos2(rect.right() - r, rect.top() + r), -std::f32::consts::FRAC_PI_2),
        (egui::pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (egui::pos2(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2),
        (egui::pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
    ];
    let per = steps / 4;
    for (center, start) in corners {
        for i in 0..per {
            let a = start + (i as f32 / per as f32) * std::f32::consts::FRAC_PI_2;
            out.push(egui::pos2(center.x + r * a.cos(), center.y + r * a.sin()));
        }
    }
    out
}

fn draw_auto_button(ui: &mut egui::Ui, rect: egui::Rect, on: bool, hovered: bool, pressed: bool) {
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    if on {
        let top = if pressed {
            theme::mix(theme::accent(), egui::Color32::BLACK, 0.10)
        } else if hovered {
            theme::mix(theme::accent(), egui::Color32::WHITE, 0.08)
        } else {
            theme::accent()
        };
        gradient_pill(
            &painter,
            rect,
            top,
            theme::mix(top, egui::Color32::BLACK, 0.18),
        );
    } else {
        // Выключенная кнопка — та же пилюля, но без обводки: мягкая
        // заливка и ховер-тон.
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS_PILL),
            if pressed {
                theme::overlay(10)
            } else if hovered {
                theme::overlay(8)
            } else {
                theme::overlay(4)
            },
        );
    }
    let fg = if on { theme::on_accent() } else { theme::text() };
    draw_icon(
        &painter,
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 30.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        ),
        Icon::Spark,
        fg,
    );
    painter.text(
        egui::pos2(rect.left() + 46.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if on { "Авто включено" } else { "Включить авто" },
        theme::medium(12.5),
        fg,
    );
    if on {
        painter.circle_filled(
            egui::pos2(rect.right() - 20.0, rect.center().y),
            3.5,
            fg,
        );
    }
}

/// «Починить интернет» — широкая строка внизу, последнее действие.
fn repair_footer(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, REPAIR_H), egui::Sense::hover());
    let rect = egui::Rect::from_center_size(
        area.center(),
        egui::vec2(360.0_f32.min(width), REPAIR_H),
    );
    let resp = ui.interact(
        rect,
        ui.id().with("repair_internet"),
        egui::Sense::click(),
    );
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let color = if s.repairing {
        theme::accent()
    } else if s.online {
        theme::text()
    } else {
        theme::warn()
    };
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = egui::CornerRadius::same(16);
    painter.rect_filled(
        rect,
        radius,
        if pressed {
            theme::overlay(9)
        } else if hovered || s.repairing {
            theme::overlay(6)
        } else {
            theme::overlay(3)
        },
    );
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        egui::vec2(20.0, 20.0),
    );
    if s.repairing {
        spiner_at(&painter, icon_rect, ui.input(|i| i.time) as f32, color);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    } else {
        draw_icon(&painter, icon_rect, Icon::Healing, color);
    }
    painter.text(
        egui::pos2(rect.left() + 50.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if s.repairing {
            "Чиню интернет…"
        } else {
            "Починить интернет"
        },
        theme::medium(13.0),
        color,
    );
    draw_icon(
        &painter,
        egui::Rect::from_center_size(
            egui::pos2(rect.right() - 28.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        ),
        Icon::ArrowForward,
        if hovered { color } else { theme::text_faint() },
    );
    if resp.clicked() && !s.repairing {
        ctx.send(Command::RepairInternet);
        ctx.toast("Чиню интернет: выключаю всё, сбрасываю DNS и прокси");
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Проверит причину и включит всё, что нужно для доступа в сеть");
}

/// Спиннер внутри уже выделенного прямоугольника.
fn spiner_at(
    painter: &egui::Painter,
    rect: egui::Rect,
    time: f32,
    color: egui::Color32,
) {
    let radius = (rect.width().min(rect.height()) * 0.5 - 1.0).max(2.0);
    let center = rect.center();
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(1.6_f32, color.gamma_multiply(0.18)),
    );
    let start = time * 3.4;
    let sweep = 4.3_f32;
    let segments = 24;
    let points: Vec<egui::Pos2> = (0..=segments)
        .map(|i| {
            let angle = start + sweep * (i as f32 / segments as f32);
            egui::pos2(center.x + radius * angle.cos(), center.y + radius * angle.sin())
        })
        .collect();
    painter.add(egui::epaint::Shape::line(
        points,
        egui::Stroke::new(1.8_f32, color),
    ));
}

// ─────────────────────────────────────── баннеры

/// Баннер «нет прав администратора» — с кнопкой перезапуска через UAC.
fn admin_banner(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    // Без обводки: блок отделяет только тёплая подложка.
    card_tinted(ui, theme::warn(), 0.06, |ui| {
        ui.horizontal(|ui| {
            icon_badge_filled(ui, theme::warn(), 36.0);
            ui.add_space(12.0);
            let actions = 210.0;
            let text_w = (ui.available_width() - actions - 8.0).max(120.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_w, 38.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new("Ограниченный режим")
                            .font(theme::medium(13.5))
                            .color(theme::warn()),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Разрешите один раз — и приложение всегда запускается с правами администратора.",
                            )
                            .size(11.5)
                            .color(theme::text_dim()),
                        )
                        .truncate(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 34.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if action_button(ui, "Перезапустить с правами", theme::warn(), false) {
                        match crate::platform::elevate::restart() {
                            Ok(()) => {
                                ctx.toast("Подтвердите запрос UAC — приложение перезапустится");
                                std::thread::sleep(std::time::Duration::from_millis(250));
                                std::process::exit(0);
                            }
                            Err(err) => {
                                ctx.toast(format!("Не удалось запросить права: {err}"));
                            }
                        }
                    }
                },
            );
        });
    });
}

fn install_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let Some(install) = &ctx.snap.install else {
        return;
    };
    let color = if install.error.is_some() {
        theme::danger()
    } else {
        theme::accent()
    };
    card(ui, |ui| {
        ui.horizontal(|ui| {
            spiner_at(
                ui.painter(),
                egui::Rect::from_min_size(ui.cursor().min, egui::vec2(18.0, 18.0)),
                ui.input(|i| i.time) as f32,
                color,
            );
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(format!("Установка · {}", install.component))
                    .font(theme::medium(13.0))
                    .color(theme::text()),
            );
            ui.add(
                egui::ProgressBar::new(install.percent)
                    .fill(color)
                    .desired_width(140.0)
                    .desired_height(3.0),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 18.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.label(
                        egui::RichText::new(&install.message)
                            .size(11.0)
                            .color(theme::text_faint()),
                    );
                },
            );
        });
        if let Some(err) = &install.error {
            ui.label(egui::RichText::new(err).size(11.0).color(theme::danger()));
        }
    });
}
