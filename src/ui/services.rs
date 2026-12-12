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

    screen_header(
        ui,
        "СИСТЕМА",
        "Сервисы",
        "Доступность сервисов и нагрузка на машину",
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
            if action_button_busy(ui, "Проверить все", theme::accent(), true, s.probing) {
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

/// Таблица сервисов без заголовка - используется во вкладке «Диагностика».
pub fn body(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        status_dot(ui, health_color(s.health));
        ui.label(
            egui::RichText::new(
                crate::i18n::tr_dyn(&format!("общий статус: {}", s.health.label())).into_owned(),
            )
                .size(12.5)
                .color(theme::text_dim()),
        );
        if let Some(sec) = s.last_probe_secs {
            ui.add_space(12.0);
            small(ui, format!("проверка {sec} с назад"));
        }
        if s.probing {
            ui.add_space(12.0);
            spinner(ui, 13.0, theme::accent());
            small(ui, "проверяю…");
        }
        if s.game_active {
            ui.add_space(12.0);
            pill(ui, "пауза (игра)", theme::warn());
        }
    });

    ui.add_space(10.0);
    metrics_card(ui, ctx);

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

    chronology_card(ui, ctx);

    ui.add_space(2.0);
    small(
        ui,
        "Проверки идут системным путём - так же, как видит браузер. «Исправить» включает Zapret, добавляет домены в VPN и при необходимости поднимает VPN.",
    );
}

/// Хронология решений Auto: что, когда и почему переключил автоматический
/// режим. Источник - журнал движка (последние 80 решений).
fn chronology_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let log = ctx.snap.auto_log.clone();
    ui.add_space(10.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::tr("Хронология Auto"))
                    .font(theme::semibold(13.5))
                    .color(theme::text()),
            );
            let hits = ctx.snap.stats.sensor_hits;
            if hits > 0 {
                ui.add_space(6.0);
                pill(
                    ui,
                    format!("блокировок за сеанс: {hits}"),
                    theme::accent(),
                );
            }
        });
        if log.is_empty() {
            ui.add_space(2.0);
            small(ui, "Решений пока не было - Auto ничего не менял.");
        } else {
            ui.add_space(2.0);
            egui::ScrollArea::vertical()
                .id_salt("auto_chronology")
                .max_height(170.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (at, text) in log.iter().rev() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(at)
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::text_faint()),
                            );
                            ui.label(
                                egui::RichText::new(text)
                                    .size(12.5)
                                    .color(theme::text_dim()),
                            );
                        });
                    }
                });
            small(ui, "Подробности каждого шага - в журнале с фильтром «только действия Авто».");
        }
    });
}

/// Нагрузка на систему: процессор, память, видеокарта и кто занимает память.
/// Значения приходят из движка раз в две секунды - UI ничего не измеряет сам.
fn metrics_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let m = &ctx.snap.metrics;
    card(ui, |ui| {
        section(
            ui,
            "Нагрузка на систему",
            Some("обновляется каждые две секунды"),
        );
        ui.horizontal(|ui| {
            metric_gauge(ui, "Процессор", m.cpu, format!("{:.0}%", m.cpu));
            metric_gauge(
                ui,
                "Память",
                if m.ram_total_mb > 0 {
                    m.ram_used_mb as f32 / m.ram_total_mb as f32 * 100.0
                } else {
                    0.0
                },
                format!("{} / {} ГБ", m.ram_used_mb / 1024, m.ram_total_mb / 1024),
            );
            if let Some(gpu) = m.gpu {
                let label = match m.gpu_mem_mb {
                    Some(mem) => format!("{gpu:.0}% · {} МБ", mem),
                    None => format!("{gpu:.0}%"),
                };
                metric_gauge(ui, "Видеокарта", gpu, label);
            }
        });

        if !m.app_processes.is_empty() {
            divider(ui);
            let total_mb: f32 = m.app_processes.iter().map(|p| p.mem_mb).sum();
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::tr("Процессы BLOKIROVKA"))
                        .font(theme::semibold(12.5))
                        .color(theme::text()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr_dyn(&format!("всего {total_mb:.0} МБ")).into_owned())
                            .size(11.5)
                            .color(theme::accent()),
                    );
                });
            });
            ui.add_space(2.0);
            for proc in &m.app_processes {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} (PID {})", proc.name, proc.pid))
                            .size(12.0)
                            .color(theme::text_dim()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::tr_dyn(&format!("{:.1} МБ", proc.mem_mb)).into_owned())
                                .size(11.5)
                                .color(theme::text_faint()),
                        );
                        if proc.cpu >= 0.5 {
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(crate::i18n::tr_dyn(&format!("{:.1}% ЦП", proc.cpu)).into_owned())
                                    .size(11.5)
                                    .color(theme::warn()),
                            );
                        }
                    });
                });
            }
        }

        if !m.processes.is_empty() {
            divider(ui);
            small(ui, format!("топ по памяти в системе (всего: {})", m.process_count));
            ui.add_space(2.0);
            // Без вложенной прокрутки: список короткий (топ-8), страница
            // прокручивается целиком - иначе последняя строка обрезается.
            for proc in &m.processes {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&proc.name)
                            .size(12.0)
                            .color(theme::text_dim()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::tr_dyn(&format!("{:.0} МБ", proc.mem_mb)).into_owned())
                                .size(11.5)
                                .color(theme::text_faint()),
                        );
                        if proc.cpu >= 1.0 {
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(crate::i18n::tr_dyn(&format!("{:.0}% ЦП", proc.cpu)).into_owned())
                                    .size(11.5)
                                    .color(theme::warn()),
                            );
                        }
                    });
                });
            }
        }
    });
    ui.add_space(8.0);
}

/// Компактный индикатор: подпись, значение и полоска.
fn metric_gauge(ui: &mut egui::Ui, title: &str, percent: f32, value: String) {
    let width = ((ui.available_width() - 24.0) / 3.0).max(120.0);
    ui.allocate_ui_with_layout(
        egui::vec2(width, 46.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(11.0)
                    .color(theme::text_faint()),
            );
            ui.label(
                egui::RichText::new(value)
                    .size(14.0)
                    .color(theme::text()),
            );
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().min(width), 3.0),
                egui::Sense::hover(),
            );
            let color = if percent > 85.0 {
                theme::danger()
            } else if percent > 60.0 {
                theme::warn()
            } else {
                theme::accent()
            };
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(2), theme::stroke());
            let filled = egui::Rect::from_min_size(
                rect.min,
                egui::vec2(rect.width() * (percent / 100.0).clamp(0.0, 1.0), rect.height()),
            );
            ui.painter()
                .rect_filled(filled, egui::CornerRadius::same(2), color);
        },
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
        "-".to_string()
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
                                egui::RichText::new(crate::i18n::tr("Исправить"))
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
