//! Zapret: встроенный обход DPI — профиль, свои домены и автоподбор.
//!
//! Отдельного `winws.exe` больше нет: движок работает внутри приложения,
//! поэтому здесь только профили и списки доменов.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::components::dpi_native;
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    page_header(
        ui,
        "Zapret",
        "встроенный обход DPI: профили, свои домены и автоподбор — без внешних программ",
        |ui| {
            let (label, color) = if s.want_dpi {
                ("Выключить", theme::danger())
            } else {
                ("Включить", theme::accent())
            };
            if action_button(ui, label, color, s.want_dpi) {
                ctx.send(Command::SetDpi(!s.want_dpi));
            }
            ui.add_space(8.0);
            pill(ui, s.dpi.state.label(), subsystem_color(&s.dpi));
            status_dot(ui, subsystem_color(&s.dpi));
        },
    );

    ui.add_space(10.0);
    if s.dpi.state == SubState::Error {
        banner(ui, &s.dpi.detail, theme::danger(), ctx);
    }
    if let Some(id) = &s.strategy {
        let name = dpi_native::profile(id)
            .map(|p| p.name)
            .unwrap_or(id.as_str());
        ui.horizontal(|ui| {
            small(ui, "сейчас:");
            pill(ui, name, theme::accent());
            if s.dpi.state.is_running() {
                small(ui, "работает");
            }
        });
        ui.add_space(6.0);
    }

    let mut dirty = false;
    let mut bench = false;
    let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(
            ui,
            "Профиль",
            Some("Auto меняет профиль сам, если сеть его не принимает"),
        );
        dirty |= switch(ui, &mut cfg.dpi.auto_strategy, "Подбирать профиль автоматически")
            .changed();
        ui.add_space(6.0);

        let current = cfg
            .dpi
            .strategy
            .clone()
            .unwrap_or_else(|| dpi_native::default_profile_id().to_string());
        let current_name = dpi_native::profile(&current)
            .map(|p| p.name)
            .unwrap_or("неизвестный профиль");

        ui.add_enabled_ui(!cfg.dpi.auto_strategy, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Профиль")
                        .size(12.5)
                        .color(theme::text_dim()),
                );
                egui::ComboBox::from_id_salt("dpi_profile")
                    .selected_text(current_name)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for profile in dpi_native::PROFILES {
                            if ui.selectable_label(current == profile.id, profile.name).clicked() {
                                cfg.dpi.strategy = Some(profile.id.to_string());
                                dirty = true;
                            }
                        }
                    });
            });
            if let Some(profile) = dpi_native::profile(&current) {
                small(ui, profile.hint);
            }
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if s.bench.running {
                let progress = if s.bench.total > 0 {
                    format!("подбор профиля: {}/{}", s.bench.done, s.bench.total)
                } else {
                    "подбор профиля…".to_string()
                };
                small(ui, progress);
            } else if action_button(ui, "Подобрать профиль", theme::accent(), false) {
                bench = true;
            }
            if !s.bench.running {
                if let Some(best) = &s.bench.best {
                    let name = dpi_native::profile(best)
                        .map(|p| p.name)
                        .unwrap_or(best.as_str());
                    small(ui, format!("лучший: {name}"));
                }
            }
        });
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Свои домены для обхода", Some("добавляются к авто-списку"));
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 110.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut ctx.inputs.zapret_domain)
                    .hint_text("example.com")
                    .desired_width(width),
            );
            let ready = !ctx.inputs.zapret_domain.trim().is_empty();
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(egui::RichText::new("Добавить").size(12.5)),
                )
                .clicked()
            {
                let domain = ctx
                    .inputs
                    .zapret_domain
                    .trim()
                    .trim_start_matches("*.")
                    .to_ascii_lowercase();
                if domain.contains('.') && !cfg.dpi.hostlist_extra.contains(&domain) {
                    cfg.dpi.hostlist_extra.push(domain);
                    ctx.inputs.zapret_domain.clear();
                    dirty = true;
                }
            }
        });
        ui.add_space(4.0);
        if cfg.dpi.hostlist_extra.is_empty() {
            dim(ui, "Пока только автоматические списки сервисов");
        } else {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                for domain in &cfg.dpi.hostlist_extra {
                    egui::Frame::new()
                        .fill(theme::accent_soft(22))
                        .stroke(egui::Stroke::new(1.0_f32, theme::accent_soft(70)))
                        .corner_radius(egui::CornerRadius::same(255))
                        .inner_margin(egui::Margin::symmetric(9, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(domain)
                                        .size(11.0)
                                        .color(theme::text_dim()),
                                );
                                if ui.small_button("×").clicked() {
                                    remove = Some(domain.clone());
                                }
                            });
                        });
                }
            });
            if let Some(domain) = remove {
                cfg.dpi.hostlist_extra.retain(|d| d != &domain);
                dirty = true;
            }
        }
    });

    if bench {
        ctx.send(Command::Benchmark);
    }
    if dirty {
        ctx.save();
        ctx.toast("Zapret: настройки сохранены");
    }
}

fn banner(ui: &mut egui::Ui, text: &str, color: egui::Color32, _ctx: &mut UiCtx) {
    egui::Frame::new()
        .fill(theme::tint(color, 24))
        .stroke(egui::Stroke::new(1.0_f32, theme::tint(color, 85)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).color(color));
        });
    ui.add_space(8.0);
}
