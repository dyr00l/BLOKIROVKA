//! Главный экран: три подсистемы, режим Auto и «Починить интернет».
//!
//! Раскладка фиксированная: карточки, ветви Auto и кнопки занимают одно и то
//! же место при любом состоянии, поэтому экран не «дышит» при переключениях.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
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

    // «Починить интернет» — внизу экрана: это последнее действие, когда
    // ничего не работает. Если содержимое выше не помещается, кнопка идёт
    // сразу за ним, а не уезжает за край.
    let reserve = REPAIR_H + 10.0;
    let gap = (ui.available_height() - reserve).max(14.0);
    ui.add_space(gap);
    repair_footer(ui, ctx);
}

// ─────────────────────────────────────── основной блок

const CARD_H: f32 = 150.0;
const AUTO_H: f32 = 38.0;
const BRANCH_H: f32 = 30.0;
const REPAIR_H: f32 = 38.0;
/// На широком окне три плитки не растягиваются на весь экран: группа
/// ограничена по ширине и центрируется. На узком окне предел не мешает —
/// карточки делят доступную ширину поровну.
const CARD_MAX_W: f32 = 320.0;

fn overview(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let width = ui.available_width();
    let total_h = CARD_H + BRANCH_H + AUTO_H;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, total_h), egui::Sense::hover());

    let gap = 12.0;
    let card_w = ((width - gap * 2.0) / 3.0).clamp(140.0, CARD_MAX_W);
    let group_w = card_w * 3.0 + gap * 2.0;
    let cards_left = area.left() + ((width - group_w) * 0.5).max(0.0);
    let cards_top = area.top();
    let auto_top = cards_top + CARD_H + BRANCH_H;
    let auto_w = 168.0_f32.min(width * 0.5);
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

    // Три статичные линии от Auto к карточкам: раньше по ним бегали точки,
    // но анимация каждые 33 мс тратила кадры и выглядела случайной.
    if auto {
        let painter = ui.painter().with_clip_rect(area.expand(4.0));
        for card in rects.iter() {
            let start = egui::pos2(auto_rect.center().x, auto_rect.top() + 3.0);
            let end = egui::pos2(card.center().x, card.bottom() - 2.0);
            let c1 = egui::pos2(start.x, start.y - BRANCH_H * 0.55);
            let c2 = egui::pos2(end.x, end.y + BRANCH_H * 0.75);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [start, c1, c2, end],
                false,
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(1.2_f32, theme::accent().gamma_multiply(0.35)),
            ));
        }
    }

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

/// «Починить интернет» внизу экрана — отдельно от плиток, чтобы не путалась
/// с переключателями подсистем.
fn repair_footer(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, REPAIR_H), egui::Sense::hover());
    let rect = egui::Rect::from_center_size(
        area.center(),
        egui::vec2(214.0_f32.min(width * 0.6), REPAIR_H),
    );
    let resp = ui.interact(
        rect,
        ui.id().with("repair_internet"),
        egui::Sense::click(),
    );
    draw_repair_button(
        ui,
        rect,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
        s.online,
        s.repairing,
    );
    if resp.clicked() && !s.repairing {
        repair_internet(ctx);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Проверит причину и включит всё, что нужно для доступа в сеть");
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
    let pressed = resp.is_pointer_button_down_on();

    // Рамка сначала реагирует на курсор и нажатие и только потом кодирует
    // состояние: целиком красная рамка — слишком громко для карточки.
    let glass = theme::glass();
    let border = if hovered {
        theme::stroke_strong()
    } else if auto {
        theme::stroke()
    } else if error {
        theme::tint(theme::danger(), 130)
    } else if loading {
        theme::tint(theme::warn(), 140)
    } else if missing {
        theme::tint(theme::warn(), 100)
    } else if spec.active {
        theme::tint(theme::accent(), 80)
    } else if glass {
        theme::glass_stroke()
    } else {
        theme::stroke()
    };
    let bg = if pressed {
        theme::mix(theme::card(), theme::text(), 0.05)
    } else if hovered {
        theme::card_hover()
    } else if auto {
        theme::bg_raised()
    } else if spec.active {
        theme::mix(theme::card(), theme::accent(), 0.04)
    } else if glass {
        theme::glass_fill()
    } else {
        theme::card()
    };
    let border_width = theme::card_border();
    let stroke = if border_width > 0.0 {
        egui::Stroke::new(border_width, border)
    } else {
        egui::Stroke::NONE
    };
    painter.rect(rect, radius, bg, stroke, egui::StrokeKind::Inside);

    // Загрузка идёт по периметру карточки, а не мигает внутри.
    if loading {
        let time = ui.input(|i| i.time) as f32;
        draw_perimeter_progress(&painter, rect, radius, time, theme::warn());
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    // Подложка иконки — мягкий тон состояния, а глиф остаётся ярким: карточку
    // видно по цвету, но она не превращается в светофор.
    let icon_color = if spec.active {
        color
    } else {
        theme::text_dim()
    };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 42.0),
        egui::vec2(36.0, 36.0),
    );
    painter.rect_filled(
        icon_rect.expand(8.0),
        egui::CornerRadius::same(10),
        if spec.active {
            theme::tint(color, 24)
        } else {
            theme::overlay(12)
        },
    );
    draw_icon(&painter, icon_rect, spec.icon, icon_color);

    painter.text(
        egui::pos2(rect.center().x, rect.top() + 82.0),
        egui::Align2::CENTER_CENTER,
        spec.title,
        theme::semibold(14.5),
        theme::text(),
    );

    // Состояние: точка и подпись по центру карточки. В Auto показываем
    // настоящее состояние — «работает» на ошибке было бы неправдой.
    let (label, label_color) = if !spec.active {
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
    let radius = egui::CornerRadius::same(theme::RADIUS_PILL);
    let border = if on {
        theme::accent()
    } else if hovered {
        theme::stroke_strong()
    } else {
        theme::stroke()
    };
    let bg = if on && pressed {
        theme::mix(theme::accent(), egui::Color32::BLACK, 0.12)
    } else if on {
        theme::accent()
    } else if pressed {
        theme::mix(theme::card(), theme::text(), 0.06)
    } else if hovered {
        theme::card_hover()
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

fn draw_repair_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    hovered: bool,
    pressed: bool,
    online: bool,
    repairing: bool,
) {
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let color = if repairing {
        theme::accent()
    } else if online {
        theme::text()
    } else {
        theme::warn()
    };
    let bg = if pressed {
        theme::mix(theme::card(), theme::text(), 0.06)
    } else if hovered {
        theme::card_hover()
    } else {
        theme::card()
    };
    painter.rect(
        rect,
        egui::CornerRadius::same(theme::radius_control()),
        bg,
        egui::Stroke::new(
            1.0_f32,
            if repairing {
                theme::accent()
            } else if hovered {
                theme::stroke_strong()
            } else {
                theme::stroke()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        egui::vec2(18.0, 18.0),
    );
    draw_icon(
        &painter,
        icon_rect,
        if repairing { Icon::Sync } else { Icon::Healing },
        color,
    );
    painter.text(
        egui::pos2(rect.left() + 44.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if repairing {
            "Чиню интернет…"
        } else {
            "Починить интернет"
        },
        egui::FontId::proportional(13.0),
        color,
    );
}

// ─────────────────────────────────────── действия

/// «Починить интернет»: полностью сбрасывает сеть, снимает прокси и DNS-кэш,
/// затем проверяет доступ. Движок делает это по шагам, UI не блокируется.
fn repair_internet(ctx: &mut UiCtx) {
    ctx.send(Command::RepairInternet);
    ctx.toast("Чиню интернет: выключаю всё, сбрасываю DNS и прокси");
}

fn action_link(ui: &mut egui::Ui, text: &str, icon: Icon) -> bool {
    // Иконка слева, текст справа: иначе глиф наезжает на последние буквы.
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        theme::accent(),
    );
    let size = egui::vec2(14.0 + 6.0 + galley.size().x + 4.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let color = if resp.hovered() {
        theme::accent()
    } else {
        theme::text_dim()
    };
    draw_icon(
        ui.painter(),
        egui::Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.center().y - 7.0),
            egui::vec2(14.0, 14.0),
        ),
        icon,
        color,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme::accent(),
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
        .corner_radius(egui::CornerRadius::same(theme::radius_card()))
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
        .corner_radius(egui::CornerRadius::same(theme::radius_card()))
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
