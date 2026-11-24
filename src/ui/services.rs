//! Подробная таблица состояния сервисов.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::health::HealthLevel;
use crate::core::runtime::Command;
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("Сервисы")
                    .font(theme::semibold(24.0))
                    .color(theme::TEXT),
            );
            ui.label(
                egui::RichText::new("проверка реальных endpoint'ов, а не только DNS")
                    .size(12.0)
                    .color(theme::TEXT_FAINT),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if action_button(ui, "Проверить все", theme::VPN, true) {
                ctx.send(Command::ProbeNow);
            }
            if let Some(p) = s.proxy_ok {
                pill(
                    ui,
                    if p { "VPN-канал ок" } else { "VPN-канал сбоит" },
                    if p { theme::AUTO } else { theme::DANGER },
                );
            }
        });
    });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        status_dot(ui, health_color(s.health));
        ui.label(
            egui::RichText::new(format!("общий статус: {}", s.health.label()))
                .size(12.5)
                .color(theme::TEXT_DIM),
        );
        if let Some(sec) = s.last_probe_secs {
            ui.add_space(10.0);
            small(ui, format!("последняя проверка {sec} с назад"));
        }
        if s.game_active {
            ui.add_space(10.0);
            pill(ui, "пробы на паузе (игра)", theme::WARN);
        }
    });

    ui.add_space(10.0);

    card_frame().show(ui, |ui| {
        egui::Grid::new("services_grid")
            .num_columns(4)
            .spacing([16.0, 9.0])
            .striped(false)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Сервис").size(11.0).color(theme::TEXT_FAINT));
                ui.label(egui::RichText::new("Группа").size(11.0).color(theme::TEXT_FAINT));
                ui.label(egui::RichText::new("Состояние").size(11.0).color(theme::TEXT_FAINT));
                ui.label(egui::RichText::new("Задержка").size(11.0).color(theme::TEXT_FAINT));
                ui.end_row();

                for service in &s.services {
                    let color = health_color(service.level);
                    ui.horizontal(|ui| {
                        status_dot(ui, color);
                        ui.label(
                            egui::RichText::new(&service.title)
                                .size(13.0)
                                .color(theme::TEXT),
                        );
                    });
                    let group = crate::core::targets::by_id(&service.id)
                        .map(|s| s.group.title())
                        .unwrap_or("—");
                    ui.label(egui::RichText::new(group).size(11.5).color(theme::TEXT_FAINT));
                    let label = match service.level {
                        HealthLevel::Ok => "работает".to_string(),
                        HealthLevel::Unknown => "не проверено".to_string(),
                        other => other.label().to_string(),
                    };
                    ui.label(egui::RichText::new(label).size(12.0).color(color));
                    let latency = if service.level == HealthLevel::Unknown || service.avg_latency_ms == 0 {
                        "—".to_string()
                    } else {
                        format!("{} мс", service.avg_latency_ms)
                    };
                    ui.label(egui::RichText::new(latency).size(12.0).color(theme::TEXT_DIM));
                    ui.end_row();

                    if let Some(err) = &service.last_error {
                        ui.label("");
                        ui.label("");
                        ui.label(
                            egui::RichText::new(err)
                                .size(10.5)
                                .color(theme::DANGER),
                        );
                        ui.label("");
                        ui.end_row();
                    }
                }
            });
    });

    ui.add_space(10.0);
    small(
        ui,
        "Проверки идут через системный путь (как видит браузер). Для VPN дополнительно проверяется proxy-канал.",
    );
}
