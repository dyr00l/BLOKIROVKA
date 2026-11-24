//! Журнал: события движка и вывод компонентов.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::runtime::LogLevel;
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let total = s.logs.len();
    let errors = s
        .logs
        .iter()
        .filter(|l| matches!(l.level, LogLevel::Warn | LogLevel::Error))
        .count();

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("Журнал")
                    .font(theme::semibold(24.0))
                    .color(theme::TEXT),
            );
            ui.label(
                egui::RichText::new(format!("{total} строк · предупреждений и ошибок: {errors}"))
                    .size(12.0)
                    .color(theme::TEXT_FAINT),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if action_button(ui, "Открыть папку", theme::TEXT_DIM, false) {
                let _ = open::that(&ctx.paths.logs);
            }
            if action_button(ui, "Копировать", theme::TEXT_DIM, false) {
                let text = s
                    .logs
                    .iter()
                    .map(|l| format!("{} [{}] {}", l.at, l.source, l.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.ctx().copy_text(text);
                ctx.toast("Журнал скопирован");
            }
            if action_button(ui, "Очистить", theme::TEXT_DIM, false) {
                ctx.send(crate::core::runtime::Command::ProbeNow);
                ctx.toast("Журнал обновится после следующей проверки");
            }
            ui.checkbox(&mut ctx.inputs.errors_only, "только проблемы");
            ui.checkbox(&mut ctx.inputs.autoscroll, "прокрутка");
        });
    });

    ui.add_space(10.0);

    egui::Frame::new()
        .fill(theme::BG_RAISED)
        .stroke(egui::Stroke::new(1.0_f32, theme::STROKE))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("logs_scroll")
                .auto_shrink([false, false])
                .stick_to_bottom(ctx.inputs.autoscroll)
                .show(ui, |ui| {
                    for line in &s.logs {
                        if ctx.inputs.errors_only
                            && !matches!(line.level, LogLevel::Warn | LogLevel::Error)
                        {
                            continue;
                        }
                        let color = match line.level {
                            LogLevel::Info => theme::TEXT_DIM,
                            LogLevel::Warn => theme::WARN,
                            LogLevel::Error => theme::DANGER,
                        };
                        let source_color = match line.source.as_str() {
                            "vpn" => theme::VPN,
                            "zapret" => theme::DPI,
                            "tgws" => theme::TG,
                            "auto" => theme::AUTO,
                            _ => theme::TEXT_FAINT,
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(&line.at)
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_FAINT),
                            );
                            ui.label(
                                egui::RichText::new(format!("{:<7}", line.source))
                                    .monospace()
                                    .size(10.5)
                                    .color(source_color),
                            );
                            ui.label(
                                egui::RichText::new(&line.text)
                                    .monospace()
                                    .size(11.5)
                                    .color(color),
                            );
                        });
                    }
                });
        });

    ui.add_space(6.0);
    small(
        ui,
        "Секреты (UUID, ключи, пароли) маскируются при записи. Полный журнал — в папке logs.",
    );
}
