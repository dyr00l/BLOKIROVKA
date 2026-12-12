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

    screen_header(
        ui,
        "ДИАГНОСТИКА",
        "Журнал",
        &format!("{total} строк · предупреждений и ошибок: {errors}"),
        |ui| {
            if action_button(ui, "Открыть папку", theme::text_dim(), false) {
                let _ = open::that(&ctx.paths.logs);
            }
            if action_button(ui, "Копировать", theme::text_dim(), false) {
                let text = s
                    .logs
                    .iter()
                    .map(|l| format!("{} [{}] {}", l.at, l.source, l.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.ctx().copy_text(text);
                ctx.toast("Журнал скопирован");
            }
            if action_button(ui, "Очистить", theme::text_dim(), false) {
                ctx.send(crate::core::runtime::Command::ClearLogs);
                ctx.toast("Журнал очищен");
            }
        },
    );
    body(ui, ctx);
}

/// Список журнала без заголовка - для вкладки в настройках.
pub fn body(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        check(ui, &mut ctx.inputs.auto_only, "только действия Авто");
        check(ui, &mut ctx.inputs.errors_only, "только проблемы");
        check(ui, &mut ctx.inputs.logs_verbose, "подробный лог");
        check(ui, &mut ctx.inputs.autoscroll, "прокручивать автоматически");
    });
    ui.add_space(6.0);

    egui::Frame::new()
        .fill(theme::bg_raised())
        .stroke(egui::Stroke::NONE)
        .corner_radius(egui::CornerRadius::same(theme::radius_card()))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            // Своя высота, а не «сколько дадут»: журнал живёт внутри общей
            // прокрутки страницы, и без ограничения она бы растягивалась на
            // весь список, а не прокручивалась.
            let max_h = (ui.ctx().screen_rect().height() - 230.0).max(220.0);
            egui::ScrollArea::vertical()
                .id_salt("logs_scroll")
                .max_height(max_h)
                .auto_shrink([false, false])
                .stick_to_bottom(ctx.inputs.autoscroll)
                .show(ui, |ui| {
                    // Журнал переносит длинные строки по ширине окна, чтобы ничего
                    // не обрезалось и не уезжало за правый край.
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for line in s.logs.iter() {
                        // Решения Auto - с источником «auto» или «sensor» (сенсор
                        // только сообщает, решение принимает Auto).
                        let is_auto = matches!(line.source.as_str(), "auto" | "sensor");
                        if ctx.inputs.auto_only && !is_auto {
                            continue;
                        }
                        if ctx.inputs.errors_only
                            && !matches!(line.level, LogLevel::Warn | LogLevel::Error)
                        {
                            continue;
                        }
                        if !ctx.inputs.logs_verbose
                            && matches!(line.level, LogLevel::Info)
                            && (line.source == "probe"
                                || line.text.starts_with("проба ")
                                || line.text.starts_with("пинг серверов"))
                        {
                            continue;
                        }
                        let color = match line.level {
                            LogLevel::Info => theme::text_dim(),
                            LogLevel::Warn => theme::warn(),
                            LogLevel::Error => theme::danger(),
                        };
                        let source_color = match line.source.as_str() {
                            "vpn" => theme::accent(),
                            "zapret" => theme::accent(),
                            "tgws" => theme::accent(),
                            "auto" | "sensor" => theme::ok(),
                            _ => theme::text_faint(),
                        };
                        // Бейдж «АВТО» выделяем закруглённой плашкой, чтобы решения
                        // автоматического режима сразу читались в журнале.
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(&line.at)
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::text_faint()),
                            );
                            if is_auto {
                                auto_log_badge(ui);
                                ui.add_space(6.0);
                            } else {
                                ui.label(
                                    egui::RichText::new(format!("{:<7}", line.source))
                                        .monospace()
                                        .size(10.5)
                                        .color(source_color),
                                );
                            }
                            let clean = crate::util::strip_emoji(&line.text)
                                .replace(['\r', '\n'], " ");
                            let clean = crate::i18n::tr_log(&clean);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(clean)
                                        .monospace()
                                        .size(11.5)
                                        .color(color),
                                )
                                .wrap_mode(egui::TextWrapMode::Wrap)
                                .sense(egui::Sense::hover()),
                            );
                        });
                    }
                });
        });
}
