//! Zapret: стратегия, списки доменов и игровые настройки — без CLI.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::components::download::Component;
use crate::core::config::{GameFilter, IpsetMode};
use crate::core::runtime::Command;
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    page_header(
        ui,
        "Zapret",
        "обход DPI для браузера и приложений: домены, стратегия, игровой фильтр",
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
            pill(
                ui,
                s.dpi.state.label(),
                subsystem_color(&s.dpi),
            );
            status_dot(ui, subsystem_color(&s.dpi));
        },
    );

    ui.add_space(10.0);
    if s.dpi.state == crate::core::runtime::SubState::NotInstalled {
        banner(
            ui,
            "winws не установлен. Установите Zapret — это займёт несколько секунд.",
            theme::warn(),
            Some(("Установить", Component::Zapret)),
            ctx,
        );
    } else if s.dpi.state == crate::core::runtime::SubState::Error {
        banner(ui, &s.dpi.detail, theme::danger(), None, ctx);
    }
    if let Some(strategy) = &s.strategy {
        ui.horizontal(|ui| {
            small(ui, "сейчас:");
            pill(ui, strategy.clone(), theme::accent());
            if s.dpi.state.is_running() {
                small(ui, "работает");
            }
        });
        ui.add_space(6.0);
    }

    let mut dirty = false;
    let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(ui, "Стратегия", Some("Auto подбирает её под вашу сеть и провайдера"));
        dirty |= switch(ui, &mut cfg.dpi.auto_strategy, "Подбирать стратегию автоматически").changed();
        ui.add_space(4.0);
        ui.add_enabled_ui(!cfg.dpi.auto_strategy, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Стратегия")
                        .size(12.5)
                        .color(theme::text_dim()),
                );
                dirty |= ui
                    .add(
                        egui::TextEdit::singleline(
                            cfg.dpi.strategy.get_or_insert_with(String::new),
                        )
                        .hint_text("general")
                        .desired_width(200.0),
                    )
                    .lost_focus();
            });
            small(ui, "id стратегии из папки Zapret (general, discord, youtube…)");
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
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Списки и игры", Some("точнее, чем параметры командной строки"));
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("IP-сеты")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            egui::ComboBox::from_id_salt("zapret_ipset")
                .selected_text(match cfg.dpi.ipset_mode {
                    IpsetMode::Basic => "базовые списки",
                    IpsetMode::Full => "полные списки",
                    IpsetMode::All => "весь трафик",
                })
                .show_ui(ui, |ui| {
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.ipset_mode, IpsetMode::Basic, "базовые списки")
                        .changed();
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.ipset_mode, IpsetMode::Full, "полные списки")
                        .changed();
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.ipset_mode, IpsetMode::All, "весь трафик")
                        .changed();
                });
            ui.add_space(12.0);
            ui.label(
                egui::RichText::new("Игры")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            egui::ComboBox::from_id_salt("zapret_game")
                .selected_text(match cfg.dpi.game_filter {
                    GameFilter::Off => "не трогать",
                    GameFilter::Tcp => "TCP",
                    GameFilter::Udp => "UDP",
                    GameFilter::Both => "TCP+UDP",
                })
                .show_ui(ui, |ui| {
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.game_filter, GameFilter::Off, "не трогать")
                        .changed();
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.game_filter, GameFilter::Tcp, "TCP")
                        .changed();
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.game_filter, GameFilter::Udp, "UDP")
                        .changed();
                    dirty |= ui
                        .selectable_value(&mut cfg.dpi.game_filter, GameFilter::Both, "TCP+UDP")
                        .changed();
                });
        });
        small(
            ui,
            "«Весь трафик» помогает при жёстком DPI, но нагружает процессор. Игровой фильтр не даёт ломать UDP-игры.",
        );
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Дополнительно", Some("только если понимаете, что делаете"));
        ui.label(
            egui::RichText::new("Аргументы winws (заменяют стратегию)")
                .size(12.0)
                .color(theme::text_dim()),
        );
        let resp = ui.add(
            egui::TextEdit::multiline(cfg.dpi.custom_args.get_or_insert_with(String::new))
                .hint_text("--wf-tcp=80,443 --filter-tcp=443 --dpi-desync=fake,split2")
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        if resp.lost_focus() {
            dirty = true;
            if cfg.dpi.custom_args.as_deref() == Some("") {
                cfg.dpi.custom_args = None;
            }
        }
        small(ui, "Пустое поле — использовать выбранную стратегию.");
    });

    if dirty {
        ctx.save();
        ctx.toast("Zapret: настройки сохранены");
    }
}

fn banner(
    ui: &mut egui::Ui,
    text: &str,
    color: egui::Color32,
    install: Option<(&str, Component)>,
    ctx: &mut UiCtx,
) {
    egui::Frame::new()
        .fill(theme::tint(color, 24))
        .stroke(egui::Stroke::new(1.0_f32, theme::tint(color, 85)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(text).size(12.0).color(color));
                if let Some((label, component)) = install {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, label, color, true) {
                            ctx.send(Command::Install(component));
                        }
                    });
                }
            });
        });
    ui.add_space(8.0);
}
