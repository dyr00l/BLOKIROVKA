//! Подписки: добавление URL, статистика трафика, обновление и удаление.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::runtime::Command;
use crate::theme;
use crate::util::{format_bytes, format_eta_secs, now_unix};

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("Подписки")
                    .font(theme::semibold(24.0))
                    .color(theme::TEXT),
            );
            ui.label(
                egui::RichText::new("ссылки v2rayNG / v2rayTun / Happ — серверы обновляются автоматически")
                    .size(12.0)
                    .color(theme::TEXT_FAINT),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if action_button(ui, "Обновить все", theme::TG, false) {
                ctx.send(Command::RefreshSubscriptions);
                ctx.toast("Обновляю подписки…");
            }
        });
    });

    ui.add_space(12.0);

    card_frame().show(ui, |ui| {
        ui.label(
            egui::RichText::new("Новая подписка")
                .font(theme::semibold(15.0))
                .color(theme::TEXT),
        );
        small(ui, "Вставьте ссылку на подписку (http/https)");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 110.0).max(180.0);
            ui.add(
                egui::TextEdit::singleline(&mut ctx.inputs.sub_url)
                    .hint_text("https://example.com/sub/…")
                    .desired_width(width),
            );
            let ready = !ctx.inputs.sub_url.trim().is_empty();
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(egui::RichText::new("Добавить").size(13.0)),
                )
                .clicked()
            {
                ctx.send(Command::AddSubscription(ctx.inputs.sub_url.clone()));
                ctx.inputs.sub_url.clear();
                ctx.toast("Подписка добавлена, загружаю серверы");
            }
        });
    });

    ui.add_space(12.0);

    if s.subscriptions.is_empty() {
        card_frame().show(ui, |ui| {
            dim(ui, "Подписок пока нет");
            small(ui, "Можно также добавить один сервер вручную на вкладке VPN");
        });
        return;
    }

    for sub in &s.subscriptions {
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(&sub.name)
                            .font(theme::semibold(15.0))
                            .color(theme::TEXT),
                    );
                    ui.label(
                        egui::RichText::new(crate::util::clamp_text(&sub.url, 70))
                            .size(10.5)
                            .color(theme::TEXT_FAINT),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ctx.inputs.confirm_delete_sub.as_deref() == Some(sub.id.as_str()) {
                        if ui.small_button("удалить?").clicked() {
                            ctx.send(Command::RemoveSubscription(sub.id.clone()));
                            ctx.inputs.confirm_delete_sub = None;
                        }
                        if ui.small_button("нет").clicked() {
                            ctx.inputs.confirm_delete_sub = None;
                        }
                    } else if ui.small_button("✕").clicked() {
                        ctx.inputs.confirm_delete_sub = Some(sub.id.clone());
                    }
                    let mut enabled = sub.enabled;
                    if ui.checkbox(&mut enabled, "включена").changed() {
                        ctx.send(Command::SetSubscriptionEnabled {
                            id: sub.id.clone(),
                            enabled,
                        });
                    }
                    if ui.small_button("обновить").clicked() {
                        ctx.send(Command::RefreshSubscription(sub.id.clone()));
                    }
                    pill(
                        ui,
                        format!("{} серверов", sub.servers),
                        if sub.servers > 0 { theme::AUTO } else { theme::TEXT_FAINT },
                    );
                });
            });

            ui.add_space(6.0);

            let used = sub.upload.saturating_add(sub.download);
            if sub.total > 0 {
                let p = (used as f32 / sub.total as f32).clamp(0.0, 1.0);
                ui.add(
                    egui::ProgressBar::new(p)
                        .fill(if p > 0.9 { theme::DANGER } else { theme::VPN })
                        .desired_height(6.0),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} из {}",
                            format_bytes(used),
                            format_bytes(sub.total)
                        ))
                        .size(11.0)
                        .color(theme::TEXT_DIM),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if sub.expire_unix > 0 {
                            let left = sub.expire_unix - now_unix();
                            let text = if left <= 0 {
                                "истекла".to_string()
                            } else {
                                format!("осталось {}", format_eta_secs(left))
                            };
                            ui.label(
                                egui::RichText::new(text).size(11.0).color(if left <= 0 {
                                    theme::DANGER
                                } else {
                                    theme::TEXT_FAINT
                                }),
                            );
                        }
                    });
                });
            } else if used > 0 {
                small(ui, format!("использовано {}", format_bytes(used)));
            }

            if let Some(updated) = &sub.updated_at {
                small(ui, format!("обновлено {updated}"));
            }
            if let Some(err) = &sub.last_error {
                ui.label(
                    egui::RichText::new(format!("ошибка: {err}"))
                        .size(11.5)
                        .color(theme::DANGER),
                );
            }
        });
        ui.add_space(8.0);
    }
}
