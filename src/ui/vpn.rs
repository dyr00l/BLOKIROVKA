//! Экран VPN: режим, серверы, добавление ссылки, домены раздельного туннеля.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::config::VpnMode;
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    page_header(
        ui,
        "VPN",
        "VLESS · VMess · Trojan · Shadowsocks · Hysteria2 через sing-box",
        |ui| {
            let (label, color) = if s.want_vpn {
                ("Выключить VPN", theme::danger())
            } else {
                ("Включить VPN", theme::accent())
            };
            if action_button(ui, label, color, false) {
                ctx.send(Command::SetVpn(!s.want_vpn));
            }
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(s.vpn.state.label())
                    .size(12.0)
                    .color(subsystem_color(&s.vpn)),
            );
            status_dot(ui, subsystem_color(&s.vpn));
        },
    );

    ui.add_space(10.0);

    if s.vpn.state == SubState::Error {
        banner(ui, &s.vpn.detail, theme::danger());
        ui.add_space(8.0);
    }
    if s.vpn.state == SubState::NotInstalled {
        banner(
            ui,
            "sing-box не установлен — установите его в Настройках → Компоненты",
            theme::warn(),
        );
        ui.add_space(8.0);
    }
    if !s.admin {
        banner(
            ui,
            "Без прав администратора VPN работает только как локальный прокси (без перехвата приложений)",
            theme::warn(),
        );
        ui.add_space(8.0);
    }

    tabs(
        ui,
        &mut ctx.inputs.vpn_tab,
        &["Серверы", "Подписки", "Маршрутизация"],
    );
    ui.add_space(10.0);

    match ctx.inputs.vpn_tab {
        1 => super::subs::body(ui, ctx),
        2 => {
            mode_card(ui, ctx);
            ui.add_space(10.0);
            split_card(ui, ctx);
        }
        _ => {
            mode_card(ui, ctx);
            ui.add_space(10.0);
            servers_card(ui, ctx);
            ui.add_space(10.0);
            add_link_card(ui, ctx);
        }
    }
}

fn mode_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let mut changed = false;
    card(ui, |ui| {
        section(ui, "Режим", Some("что именно отправлять через VPN"));
        ui.horizontal(|ui| {
            changed |= ui
                .selectable_value(&mut ctx.cfg.vpn.mode, VpnMode::Split, "Раздельный")
                .changed();
            changed |= ui
                .selectable_value(&mut ctx.cfg.vpn.mode, VpnMode::Full, "Полный")
                .changed();
            changed |= ui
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
                    .color(theme::warn()),
            );
        }
        divider(ui);
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.auto_select_best,
            "Выбирать сервер автоматически (с учётом белых списков)",
        )
        .changed();
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.use_tun,
            "Перехватывать трафик приложений (TUN, нужны права)",
        )
        .changed();
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.full_tunnel,
            "Полный туннель",
        )
        .changed();
    });
    if changed {
        ctx.save();
    }
}

fn servers_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("Серверы · {}", s.servers.len()))
                    .font(theme::semibold(15.0))
                    .color(theme::text()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Обновить пинг", theme::text_dim(), false) {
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
        for server in &s.servers {
            let row_bg = if server.active {
                theme::accent().gamma_multiply(0.10)
            } else {
                theme::bg_raised()
            };
            egui::Frame::new()
                .fill(row_bg)
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if server.active { theme::accent().gamma_multiply(0.6) } else { theme::stroke() },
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
                                if server.active { theme::accent() } else { theme::stroke_strong() },
                            ),
                        );
                        if server.active {
                            p.circle_filled(rect.center(), 3.2, theme::accent());
                        }
                        country_flag(ui, &server.name, 22.0, 14.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(crate::util::display_name(&server.name))
                                    .size(13.0)
                                    .color(theme::text()),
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
                                } else if ui.small_button("×").clicked() {
                                    ctx.inputs.confirm_delete_server =
                                        Some(server.id.clone());
                                }
                                ui.add_space(8.0);
                                let (ping, color) = ping_text(server.ping_ms);
                                ui.label(
                                    egui::RichText::new(ping)
                                        .size(12.0)
                                        .color(color),
                                );
                                ui.add_space(6.0);
                                if server.active {
                                    pill(ui, "активен", theme::accent());
                                } else if ui.small_button("выбрать").clicked() {
                                    ctx.send(Command::SelectServer(Some(
                                        server.id.clone(),
                                    )));
                                }
                                if let Some(sub) = &server.subscription {
                                    ui.label(
                                        egui::RichText::new(sub)
                                            .size(10.5)
                                            .color(theme::text_faint()),
                                    );
                                }
                            },
                        );
                    });
                });
            ui.add_space(4.0);
        }
    });
}

fn add_link_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Добавить сервер по ссылке")
                .font(theme::semibold(15.0))
                .color(theme::text()),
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
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Домены для VPN")
                    .font(theme::semibold(15.0))
                    .color(theme::text()),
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
                    .fill(theme::accent().gamma_multiply(0.10))
                    .stroke(egui::Stroke::new(1.0_f32, theme::accent().gamma_multiply(0.3)))
                    .corner_radius(egui::CornerRadius::same(255))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(domain)
                                    .size(11.5)
                                    .color(theme::text_dim()),
                            );
                            if ui.small_button("×").clicked() {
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
