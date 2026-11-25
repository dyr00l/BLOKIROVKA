//! Сервисы: компактная группированная таблица и одно действие «исправить».

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::health::HealthLevel;
use crate::core::runtime::Command;
use crate::core::targets::Group;
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let down = s
        .services
        .iter()
        .filter(|s| s.level == HealthLevel::Down)
        .count();
    let ok = s
        .services
        .iter()
        .filter(|s| s.level == HealthLevel::Ok)
        .count();

    page_header(
        ui,
        "Сервисы",
        "реальные endpoint'ы: видно, что именно не открывается",
        |ui| {
            if down > 0
                && action_button(
                    ui,
                    &format!("Исправить всё ({down})"),
                    theme::accent(),
                    false,
                )
            {
                for svc in s
                    .services
                    .iter()
                    .filter(|svc| svc.level == HealthLevel::Down)
                {
                    ctx.send(Command::FixService(svc.id.clone()));
                }
                ctx.toast("Чиню сервисы: включаю обход и VPN");
            }
            if action_button(ui, "Проверить все", theme::accent(), true) {
                ctx.send(Command::ProbeNow);
            }
            ui.add_space(8.0);
            pill(
                ui,
                format!("работает {ok}"),
                if ok > 0 { theme::ok() } else { theme::text_faint() },
            );
            if down > 0 {
                pill(ui, format!("сбоит {down}"), theme::danger());
            }
        },
    );

    body(ui, ctx);
}

/// Таблица сервисов без заголовка — используется во вкладке «Диагностика».
pub fn body(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        status_dot(ui, health_color(s.health));
        ui.label(
            egui::RichText::new(format!("общий статус: {}", s.health.label()))
                .size(12.5)
                .color(theme::text_dim()),
        );
        if let Some(sec) = s.last_probe_secs {
            ui.add_space(12.0);
            small(ui, format!("проверка {sec} с назад"));
        }
        if s.probing {
            ui.add_space(12.0);
            ui.add(egui::Spinner::new().size(12.0));
            small(ui, "проверяю…");
        }
        if s.game_active {
            ui.add_space(12.0);
            pill(ui, "пауза (игра)", theme::warn());
        }
    });

    ui.add_space(10.0);

    for group in [
        Group::Core,
        Group::Media,
        Group::Social,
        Group::Ai,
        Group::Telegram,
        Group::Games,
    ] {
        let items: Vec<_> = s
            .services
            .iter()
            .filter(|svc| {
                crate::core::targets::by_id(&svc.id)
                    .map(|t| t.group == group)
                    .unwrap_or(false)
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(group.title())
                        .font(theme::semibold(13.5))
                        .color(theme::text()),
                );
                let group_down = items.iter().filter(|svc| svc.level == HealthLevel::Down).count();
                if group_down > 0 {
                    ui.add_space(6.0);
                    pill(ui, format!("{group_down} сбоит"), theme::danger());
                }
            });
            ui.add_space(2.0);
            for service in items {
                service_row(ui, ctx, service);
            }
        });
        ui.add_space(8.0);
    }

    ui.add_space(2.0);
    small(
        ui,
        "Проверки идут системным путём — так же, как видит браузер. «Исправить» включает Zapret, добавляет домены в VPN и при необходимости поднимает VPN.",
    );
}

fn service_row(
    ui: &mut egui::Ui,
    ctx: &mut UiCtx,
    service: &crate::core::health::ServiceHealth,
) {
    let color = health_color(service.level);
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 34.0),
        egui::Sense::hover(),
    );
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(7), theme::card_hover());
    }
    let p = ui.painter();
    p.circle_filled(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        3.5,
        color,
    );
    p.text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &service.title,
        egui::FontId::proportional(13.0),
        theme::text(),
    );

    let latency = if service.level == HealthLevel::Unknown || service.avg_latency_ms == 0 {
        "—".to_string()
    } else {
        format!("{} мс", service.avg_latency_ms)
    };
    let latency_color = if service.avg_latency_ms == 0 {
        theme::text_faint()
    } else {
        latency_color(service.avg_latency_ms)
    };

    let right_rect = egui::Rect::from_min_max(
        egui::pos2(rect.center().x + 40.0, rect.top()),
        egui::pos2(rect.right(), rect.bottom()),
    );
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(right_rect),
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if service.level == HealthLevel::Down
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Исправить")
                                    .size(11.5)
                                    .color(theme::on_accent()),
                            )
                            .fill(theme::accent())
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(egui::CornerRadius::same(6))
                            .min_size(egui::vec2(0.0, 24.0)),
                        )
                        .clicked()
                {
                    ctx.send(Command::FixService(service.id.clone()));
                    ctx.toast(format!("Чиню {}: включаю обход и VPN", service.title));
                }
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(latency)
                        .size(11.5)
                        .color(latency_color),
                );
                ui.add_space(10.0);
                let label = match service.level {
                    HealthLevel::Ok => "работает",
                    HealthLevel::Unknown => "не проверено",
                    other => other.label(),
                };
                ui.label(egui::RichText::new(label).size(11.5).color(color));
                if service.level == HealthLevel::Down {
                    if let Some(err) = &service.last_error {
                        ui.label(
                            egui::RichText::new(crate::util::clamp_text(err, 34))
                                .size(10.5)
                                .color(theme::text_faint()),
                        );
                    }
                }
            });
        },
    );
}
