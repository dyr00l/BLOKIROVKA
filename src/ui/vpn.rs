//! Экран VPN: режим, серверы, добавление ссылки, домены раздельного туннеля.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::config::VpnMode;
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("VPN")
                    .font(theme::semibold(24.0))
                    .color(theme::TEXT),
            );
            ui.label(
                egui::RichText::new("VLESS · VMess · Trojan · Shadowsocks · Hysteria2 через sing-box")
                    .size(12.0)
                    .color(theme::TEXT_FAINT),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_dot(ui, subsystem_color(&s.vpn));
            ui.label(
                egui::RichText::new(s.vpn.state.label())
                    .size(12.0)
                    .color(subsystem_color(&s.vpn)),
            );
            ui.add_space(8.0);
            let (label, color) = if s.want_vpn {
                ("Выключить VPN", theme::DANGER)
            } else {
                ("Включить VPN", theme::VPN)
            };
            if action_button(ui, label, color, false) {
                ctx.send(Command::SetVpn(!s.want_vpn));
            }
        });
    });

    ui.add_space(12.0);

    if s.vpn.state == SubState::Error {
        banner(ui, &s.vpn.detail, theme::DANGER);
        ui.add_space(8.0);
    }
    if s.vpn.state == SubState::NotInstalled {
        banner(
            ui,
            "sing-box не установлен — установите его в Настройках → Компоненты",
            theme::WARN,
        );
        ui.add_space(8.0);
    }
    if !s.admin {
        banner(
            ui,
            "Без прав администратора VPN работает только как локальный прокси (без перехвата приложений)",
            theme::WARN,
        );
        ui.add_space(8.0);
    }

    let mut mode_changed = false;
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Режим")
                    .font(theme::semibold(15.0))
                    .color(theme::TEXT),
            );
            ui.add_space(12.0);
            mode_changed |= ui
                .selectable_value(&mut ctx.cfg.vpn.mode, VpnMode::Split, "Раздельный")
                .changed();
            mode_changed |= ui
                .selectable_value(&mut ctx.cfg.vpn.mode, VpnMode::Full, "Полный")
                .changed();
            mode_changed |= ui
                .selectable_value(&mut ctx.cfg.vpn.mode, VpnMode::ProxyOnly, "Только прокси")
                .changed();
        });
        small(
            ui,
            match ctx.cfg.vpn.mode {
                VpnMode::Split => "В VPN идут только выбранные сервисы и домены, остальное — напрямую",
                VpnMode::Full => "Весь трафик компьютера идёт через VPN",
                VpnMode::ProxyOnly => "VPN слушает локальный порт; приложения настраиваются вручную",
            },
        );
        if ctx.cfg.vpn.mode == VpnMode::Full {
            ui.label(
                egui::RichText::new("Полный туннель может замедлить игры — Auto его не включает")
                    .size(11.0)
                    .color(theme::WARN),
            );
        }
    });
    if mode_changed {
        ctx.save();
    }

    ui.add_space(12.0);
    servers_card(ui, ctx);

    ui.add_space(12.0);
    add_link_card(ui, ctx);

    ui.add_space(12.0);
    split_card(ui, ctx);
}

fn servers_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("Серверы · {}", s.servers.len()))
                    .font(theme::semibold(15.0))
                    .color(theme::TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Обновить пинг", theme::TEXT_DIM, false) {
                    ctx.send(Command::ProbeNow);
                }
            });
        });
        if s.servers.is_empty() {
            ui.add_space(6.0);
            dim(ui, "Список пуст");
            small(ui, "Добавьте подписку на вкладке «Подписки» или вставьте ссылку ниже");
            return;
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("vpn_servers")
            .max_height(300.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for server in &s.servers {
                    let row_bg = if server.active {
                        theme::VPN.gamma_multiply(0.10)
                    } else {
                        theme::BG_RAISED
                    };
                    egui::Frame::new()
                        .fill(row_bg)
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if server.active { theme::VPN.gamma_multiply(0.6) } else { theme::STROKE },
                        ))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                let p = ui.painter();
                                p.circle_stroke(
                                    rect.center(),
                                    6.0,
                                    egui::Stroke::new(
                                        1.5_f32,
                                        if server.active { theme::VPN } else { theme::STROKE_STRONG },
                                    ),
                                );
                                if server.active {
                                    p.circle_filled(rect.center(), 3.2, theme::VPN);
                                }
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(&server.name)
                                            .size(13.0)
                                            .color(theme::TEXT),
                                    );
                                    small(
                                        ui,
                                        format!(
                                            "{} · {}:{}",
                                            server.protocol.to_uppercase(),
                                            server.host,
                                            server.port
                                        ),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ctx.inputs.confirm_delete_server.as_deref()
                                            == Some(server.id.as_str())
                                        {
                                            if ui.small_button("удалить?").clicked() {
                                                ctx.send(Command::RemoveServer(server.id.clone()));
                                                ctx.inputs.confirm_delete_server = None;
                                            }
                                        } else if ui.small_button("✕").clicked() {
                                            ctx.inputs.confirm_delete_server =
                                                Some(server.id.clone());
                                        }
                                        let (ping, color) = ping_text(server.ping_ms);
                                        ui.label(
                                            egui::RichText::new(ping)
                                                .size(12.0)
                                                .color(color),
                                        );
                                        ui.add_space(6.0);
                                        if server.active {
                                            pill(ui, "активен", theme::VPN);
                                        } else if ui.small_button("выбрать").clicked() {
                                            ctx.send(Command::SelectServer(Some(
                                                server.id.clone(),
                                            )));
                                        }
                                        if let Some(sub) = &server.subscription {
                                            ui.label(
                                                egui::RichText::new(sub)
                                                    .size(10.5)
                                                    .color(theme::TEXT_FAINT),
                                            );
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(4.0);
                }
            });
    });
}

fn add_link_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card_frame().show(ui, |ui| {
        ui.label(
            egui::RichText::new("Добавить сервер по ссылке")
                .font(theme::semibold(15.0))
                .color(theme::TEXT),
        );
        small(ui, "vless://, vmess://, trojan://, ss://, hysteria2://, tuic://");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 110.0).max(180.0);
            ui.add(
                egui::TextEdit::singleline(&mut ctx.inputs.server_link)
                    .hint_text("vless://…")
                    .desired_width(width),
            );
            let ready = !ctx.inputs.server_link.trim().is_empty();
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(egui::RichText::new("Добавить").size(13.0)),
                )
                .clicked()
            {
                ctx.send(Command::AddLink(ctx.inputs.server_link.clone()));
                ctx.inputs.server_link.clear();
                ctx.toast("Сервер добавлен");
            }
        });
    });
}

fn split_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Домены для VPN")
                    .font(theme::semibold(15.0))
                    .color(theme::TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !s.split_domains.is_empty() && ui.small_button("очистить").clicked() {
                    ctx.send(Command::ClearSplitDomains);
                }
            });
        });
        small(
            ui,
            "Auto добавляет сюда сервисы, которые не удалось открыть через Zapret",
        );
        ui.add_space(4.0);
        if s.split_domains.is_empty() {
            dim(ui, "Пока пусто — VPN используется только если Auto решит, что иначе нельзя");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for domain in &s.split_domains {
                let resp = egui::Frame::new()
                    .fill(theme::VPN.gamma_multiply(0.10))
                    .stroke(egui::Stroke::new(1.0_f32, theme::VPN.gamma_multiply(0.3)))
                    .corner_radius(egui::CornerRadius::same(255))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(domain)
                                    .size(11.5)
                                    .color(theme::TEXT_DIM),
                            );
                            if ui.small_button("✕").clicked() {
                                ctx.send(Command::RemoveSplitDomain(domain.clone()));
                            }
                        });
                    })
                    .response;
                let _ = resp;
            }
        });
    });
}

fn banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.09))
        .stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(0.35)))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).color(color));
        });
}
