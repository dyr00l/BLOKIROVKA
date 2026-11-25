//! Главный экран: три подсистемы, режим Auto и «Починить интернет».
//!
//! Раскладка фиксированная: карточки, ветви Auto и кнопки занимают одно и то
//! же место при любом состоянии, поэтому экран не «дышит» при переключениях.

use eframe::egui;

use super::widgets::*;
use super::{Screen, UiCtx};
use crate::core::health::HealthLevel;
use crate::core::runtime::{Command, NetCause, SubState};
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
        ui.add_space(8.0);
    }

    if !s.admin {
        admin_banner(ui, ctx);
        ui.add_space(10.0);
    }

    if let Some(action) = &s.auto_action {
        auto_banner(ui, action);
        ui.add_space(10.0);
    }

    overview(ui, ctx);

    if s.install.is_some() {
        ui.add_space(12.0);
        install_card(ui, ctx);
    }

    // Ниже — подсказка, куда идти за деталями. Это единственный текст без
    // рамки: он не сдвигает основные блоки.
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        small(ui, "Подробности по подпискам, профилям и доменам — в разделах слева.");
        if action_link(ui, "Настройки", Icon::Gear) {
            ctx.go(Screen::Settings);
        }
    });
}

// ─────────────────────────────────────── основной блок

const CARD_H: f32 = 150.0;
const AUTO_H: f32 = 38.0;
const BRANCH_H: f32 = 30.0;

fn overview(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let width = ui.available_width();
    let total_h = CARD_H + BRANCH_H + AUTO_H + 10.0 + AUTO_H;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, total_h), egui::Sense::hover());

    let gap = 12.0;
    let card_w = ((width - gap * 2.0) / 3.0).max(140.0);
    let cards_top = area.top();
    let auto_top = cards_top + CARD_H + BRANCH_H;
    let auto_w = 168.0_f32.min(width * 0.5);
    let auto_rect = egui::Rect::from_center_size(
        egui::pos2(area.center().x, auto_top + AUTO_H * 0.5),
        egui::vec2(auto_w, AUTO_H),
    );
    let repair_rect = egui::Rect::from_center_size(
        egui::pos2(
            area.center().x,
            auto_rect.bottom() + 10.0 + AUTO_H * 0.5,
        ),
        egui::vec2(214.0_f32.min(width * 0.6), AUTO_H),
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
            icon: Icon::Bolt,
            title: "Zapret",
        },
        CardSpec {
            active: s.want_tg,
            state: if s.want_tg { s.tg.state } else { SubState::Off },
            icon: Icon::Plane,
            title: "TgWsProxy",
        },
    ];

    let mut rects = Vec::with_capacity(3);
    for (index, spec) in entries.iter().enumerate() {
        let left = area.left() + index as f32 * (card_w + gap);
        let rect = egui::Rect::from_min_size(
            egui::pos2(left, cards_top),
            egui::vec2(card_w, CARD_H),
        );
        rects.push(rect);
        draw_card(ui, rect, spec, auto);
    }

    // Ветви Auto: три плавные линии от кнопки к карточкам. Пока Auto включён,
    // по ним бегут точки — видно, что режим управляет всеми тремя.
    if auto {
        let time = ui.input(|i| i.time) as f32;
        let painter = ui.painter().with_clip_rect(area.expand(4.0));
        for (index, card) in rects.iter().enumerate() {
            let start = egui::pos2(auto_rect.center().x, auto_rect.top() + 3.0);
            let end = egui::pos2(card.center().x, card.bottom() - 2.0);
            let c1 = egui::pos2(start.x, start.y - BRANCH_H * 0.55);
            let c2 = egui::pos2(end.x, end.y + BRANCH_H * 0.75);
            let points = [start, c1, c2, end];
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                points,
                false,
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(1.4_f32, theme::accent().gamma_multiply(0.45)),
            ));
            let t = (time * 0.55 + index as f32 * 0.21) % 1.0;
            let dot = bezier(points, t);
            painter.circle_filled(dot, 2.4, theme::accent());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    // Кнопка Auto.
    let auto_resp = ui.interact(
        auto_rect,
        ui.id().with("auto_toggle"),
        egui::Sense::click(),
    );
    draw_auto_button(ui, auto_rect, auto, auto_resp.hovered());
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

    // «Починить интернет».
    let repair_resp = ui.interact(
        repair_rect,
        ui.id().with("repair_internet"),
        egui::Sense::click(),
    );
    draw_repair_button(ui, repair_rect, repair_resp.hovered(), s.online);
    if repair_resp.clicked() {
        repair_internet(ctx);
    }
    repair_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Проверит причину и включит всё, что нужно для доступа в сеть");
}

struct CardSpec {
    active: bool,
    state: SubState,
    icon: Icon,
    title: &'static str,
}

fn draw_card(ui: &mut egui::Ui, rect: egui::Rect, spec: &CardSpec, auto: bool) {
    let sense = if auto {
        egui::Sense::hover()
    } else {
        egui::Sense::click()
    };
    let resp = ui.interact(rect, ui.id().with(("sub_card", spec.title)), sense);
    let hovered = resp.hovered() && !auto;
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = egui::CornerRadius::same(theme::RADIUS_CARD);

    let color = if spec.active {
        state_color(spec.state)
    } else {
        theme::text_faint()
    };
    let loading = matches!(spec.state, SubState::Starting | SubState::Stopping);
    let error = matches!(spec.state, SubState::Error | SubState::NotInstalled);

    let border = if auto {
        theme::stroke()
    } else if error {
        theme::danger()
    } else if loading {
        theme::warn()
    } else if spec.active {
        theme::accent()
    } else if hovered {
        theme::stroke_strong()
    } else {
        theme::stroke()
    };
    let bg = if auto {
        theme::bg_raised()
    } else if hovered {
        theme::card_hover()
    } else if spec.active {
        theme::mix(theme::card(), theme::accent(), 0.06)
    } else {
        theme::card()
    };
    painter.rect(
        rect,
        radius,
        bg,
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    // Загрузка идёт по периметру карточки, а не мигает внутри.
    if loading {
        let time = ui.input(|i| i.time) as f32;
        draw_perimeter_progress(&painter, rect, radius, time, theme::warn());
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    let icon_color = if auto {
        theme::text_faint()
    } else if spec.active {
        theme::accent()
    } else {
        theme::text_dim()
    };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 42.0),
        egui::vec2(36.0, 36.0),
    );
    if !auto {
        painter.rect_filled(
            icon_rect.expand(8.0),
            egui::CornerRadius::same(10),
            if spec.active {
                theme::accent().gamma_multiply(0.13)
            } else {
                theme::overlay(12)
            },
        );
    }
    draw_icon(&painter, icon_rect, spec.icon, icon_color);

    painter.text(
        egui::pos2(rect.center().x, rect.top() + 82.0),
        egui::Align2::CENTER_CENTER,
        spec.title,
        theme::semibold(14.5),
        if auto { theme::text_faint() } else { theme::text() },
    );

    // Состояние: точка и подпись по центру карточки.
    let (label, label_color) = if auto {
        ("управляет Auto", theme::text_faint())
    } else if !spec.active {
        ("выключен", theme::text_faint())
    } else {
        (spec.state.label(), color)
    };
    let font = egui::FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(label.to_owned(), font, label_color);
    let group_w = 7.0 + 7.0 + galley.size().x;
    let start_x = rect.center().x - group_w * 0.5;
    let y = rect.top() + 110.0;
    painter.circle_filled(egui::pos2(start_x + 3.5, y), 3.5, label_color);
    painter.galley(
        egui::pos2(start_x + 14.0, y - galley.size().y * 0.5),
        galley,
        label_color,
    );

    if !auto {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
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

fn draw_auto_button(ui: &mut egui::Ui, rect: egui::Rect, on: bool, hovered: bool) {
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = egui::CornerRadius::same(theme::RADIUS_PILL);
    let border = if on {
        theme::accent()
    } else if hovered {
        theme::stroke_strong()
    } else {
        theme::stroke()
    };
    painter.rect(
        rect,
        radius,
        if on {
            theme::accent()
        } else if hovered {
            theme::card_hover()
        } else {
            theme::card()
        },
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let fg = if on { theme::on_accent() } else { theme::text() };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        egui::vec2(18.0, 18.0),
    );
    draw_icon(&painter, icon_rect, Icon::Spark, fg);
    painter.text(
        egui::pos2(rect.left() + 46.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if on { "Авто включено" } else { "Авто" },
        theme::semibold(13.5),
        fg,
    );
    if on {
        painter.circle_filled(
            egui::pos2(rect.right() - 18.0, rect.center().y),
            4.0,
            fg,
        );
    }
}

fn draw_repair_button(ui: &mut egui::Ui, rect: egui::Rect, hovered: bool, online: bool) {
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let color = if online { theme::text() } else { theme::warn() };
    painter.rect(
        rect,
        egui::CornerRadius::same(theme::RADIUS_CONTROL),
        if hovered { theme::card_hover() } else { theme::card() },
        egui::Stroke::new(
            1.0_f32,
            if hovered { theme::stroke_strong() } else { theme::stroke() },
        ),
        egui::StrokeKind::Inside,
    );
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        egui::vec2(18.0, 18.0),
    );
    draw_icon(&painter, icon_rect, Icon::Healing, color);
    painter.text(
        egui::pos2(rect.left() + 44.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Починить интернет",
        egui::FontId::proportional(13.0),
        color,
    );
}

fn bezier(points: [egui::Pos2; 4], t: f32) -> egui::Pos2 {
    let u = 1.0 - t;
    let x = u * u * u * points[0].x
        + 3.0 * u * u * t * points[1].x
        + 3.0 * u * t * t * points[2].x
        + t * t * t * points[3].x;
    let y = u * u * u * points[0].y
        + 3.0 * u * u * t * points[1].y
        + 3.0 * u * t * t * points[2].y
        + t * t * t * points[3].y;
    egui::pos2(x, y)
}

// ─────────────────────────────────────── действия

/// «Починить интернет»: убирает известную причину и запускает защиту.
fn repair_internet(ctx: &mut UiCtx) {
    let s = ctx.snap;
    if !s.admin {
        match crate::platform::elevate::restart() {
            Ok(()) => {
                ctx.toast("Подтвердите UAC — приложение перезапустится с правами");
                std::thread::sleep(std::time::Duration::from_millis(250));
                std::process::exit(0);
            }
            Err(err) => ctx.toast(format!("Не удалось запросить права: {err}")),
        }
        return;
    }

    let mut steps: Vec<&str> = Vec::new();
    if matches!(s.cause, Some(NetCause::Warp)) || (s.warp_connected && !s.online) {
        ctx.send(Command::SetWarp(false));
        steps.push("выключаю WARP");
    }
    if s.want_vpn && matches!(s.cause, Some(NetCause::Vpn)) {
        ctx.send(Command::SetVpn(false));
        steps.push("выключаю VPN");
    }

    let failing: Vec<String> = s
        .services
        .iter()
        .filter(|x| x.level != HealthLevel::Ok)
        .map(|x| x.id.clone())
        .collect();
    if !failing.is_empty() {
        for id in &failing {
            ctx.send(Command::FixService(id.clone()));
        }
        steps.push("включаю Zapret и добавляю домены");
    } else if !s.want_dpi {
        ctx.send(Command::SetDpi(true));
        steps.push("включаю Zapret");
    }

    let needs_tg = s
        .services
        .iter()
        .any(|x| x.id == "telegram" && x.level != HealthLevel::Ok);
    if needs_tg && !s.want_tg {
        ctx.send(Command::SetTg(true));
        steps.push("включаю прокси Telegram");
    }

    ctx.send(Command::ProbeNow);
    let text = if steps.is_empty() {
        "Проверяю сеть заново".to_string()
    } else {
        format!("Чиню интернет: {}", steps.join(", "))
    };
    ctx.toast(text);
}

fn action_link(ui: &mut egui::Ui, text: &str, icon: Icon) -> bool {
    let resp = ui.add(
        egui::Button::new(egui::RichText::new(text).size(12.0).color(theme::accent()))
            .fill(egui::Color32::TRANSPARENT)
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(0.0, 24.0)),
    );
    draw_icon(
        ui.painter(),
        egui::Rect::from_min_size(
            egui::pos2(resp.rect.right() - 16.0, resp.rect.center().y - 7.0),
            egui::vec2(14.0, 14.0),
        ),
        icon,
        theme::text_faint(),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

// ─────────────────────────────────────── баннеры

/// Баннер «нет прав администратора» — с кнопкой перезапуска через UAC.
fn admin_banner(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            icon_badge(ui, Icon::Shield, theme::warn(), 32.0);
            ui.add_space(12.0);
            let actions = 200.0;
            let text_w = (ui.available_width() - actions - 8.0).max(120.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_w, 36.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        egui::RichText::new("Ограниченный режим")
                            .font(theme::semibold(14.0))
                            .color(theme::warn()),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Дайте права один раз — Auto включит Zapret, а UAC больше не появится.",
                            )
                            .size(12.0)
                            .color(theme::text_dim()),
                        )
                        .truncate(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 32.0),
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

fn auto_banner(ui: &mut egui::Ui, action: &str) {
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(1.0_f32, theme::ok().gamma_multiply(0.45)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("AUTO")
                        .size(10.5)
                        .strong()
                        .color(theme::ok()),
                );
                ui.label(egui::RichText::new(action).size(12.5).color(theme::text()));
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
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(1.0_f32, theme::stroke()))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(16, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Установка · {}", install.component))
                        .size(12.5)
                        .color(theme::text()),
                );
                ui.add(
                    egui::ProgressBar::new(install.percent)
                        .fill(color)
                        .desired_width(120.0)
                        .desired_height(4.0),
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
