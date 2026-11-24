//! Главный экран: статус, три большие кнопки, сервисы и быстрые действия.

use eframe::egui;

use super::widgets::*;
use super::{Screen, UiCtx};
use crate::core::health::HealthLevel;
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    page_header(ui, "Обзор", &format!("Сеть · {}", s.network), |ui| {
        let auto_color = if s.auto { theme::AUTO } else { theme::TEXT_FAINT };
        let text = if s.auto { "Auto включено" } else { "Auto выключено" };
        if pill(ui, text, auto_color)
            .on_hover_text("Автоматически выбирает Zapret или VPN для проблемных сервисов")
            .clicked()
        {
            ctx.send(Command::SetAuto(!s.auto));
        }
        if !s.admin {
            pill(ui, "нужен админ", theme::WARN);
        }
    });

    ui.add_space(8.0);

    if let Some(action) = &s.auto_action {
        egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0_f32, theme::STROKE))
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
            .inner_margin(egui::Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("AUTO").size(10.5).strong().color(theme::AUTO));
                    ui.label(egui::RichText::new(action).size(12.5).color(theme::TEXT));
                });
            });
        ui.add_space(8.0);
    }

    hero(ui, ctx);

    ui.add_space(8.0);
    cards_row(ui, ctx);

    if let Some(install) = &s.install {
        ui.add_space(8.0);
        install_card(ui, ctx);
        let _ = install;
    }

    ui.add_space(8.0);
    services_card(ui, ctx);

    ui.add_space(8.0);
    ui.horizontal_top(|ui| {
        let width = ui.available_width();
        let right = 320.0_f32.min(width * 0.42);
        ui.allocate_ui_with_layout(
            egui::vec2(width - right - 12.0, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| quick_actions(ui, ctx),
        );
        ui.allocate_ui_with_layout(
            egui::vec2(right, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| server_card(ui, ctx),
        );
    });
}

fn hero(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let (headline, color) = if s.health == HealthLevel::Down {
        ("Часть сервисов недоступна", theme::DANGER)
    } else if !s.admin {
        ("Ограниченный режим", theme::WARN)
    } else if s.auto {
        ("Защита под управлением Auto", theme::AUTO)
    } else if s.want_vpn || s.want_dpi || s.want_tg {
        ("Ручной режим", theme::accent())
    } else {
        ("Всё выключено", theme::TEXT_DIM)
    };
    let first_probe = s.probing && s.last_probe_secs.is_none();
    let mut subtitle = if first_probe {
        "Проверяю доступность сервисов…".to_string()
    } else if !s.online {
        "Интернет не отвечает — проверьте подключение".to_string()
    } else if s.game_active {
        s.game_text.clone()
    } else if !s.admin {
        "TUN и обход DPI требуют прав администратора".to_string()
    } else if s.auto {
        "Auto проверяет сервисы и сам включает Zapret или VPN".to_string()
    } else {
        "Включите нужную подсистему или доверьте это Auto".to_string()
    };
    if !first_probe {
        let mut tail: Vec<String> = Vec::new();
        if s.probing {
            tail.push("проверяю…".into());
        } else if let Some(sec) = s.last_probe_secs {
            tail.push(format!("проверка {sec} с назад"));
        }
        if s.bench.running {
            tail.push(format!("подбор стратегии {}/{}", s.bench.done, s.bench.total));
        }
        if s.game_active {
            tail.push("пробы на паузе".into());
        }
        if !tail.is_empty() {
            subtitle.push_str(" · ");
            subtitle.push_str(&tail.join(" · "));
        }
    }

    card(ui, |ui| {
        ui.set_height(42.0);
        ui.horizontal(|ui| {
            icon_badge(ui, Icon::Shield, color, 42.0);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(headline)
                        .font(theme::semibold(17.0))
                        .color(theme::TEXT),
                );
                ui.label(egui::RichText::new(subtitle).size(12.0).color(theme::TEXT_DIM));
            });
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 32.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    let probe_label = if s.probing { "Проверяю…" } else { "Проверить сейчас" };
                    if action_button(ui, probe_label, theme::accent(), false) && !s.probing {
                        ctx.send(Command::ProbeNow);
                    }
                    let auto_label = if s.auto { "Auto включено" } else { "Включить Auto" };
                    if action_button(ui, auto_label, theme::accent(), s.auto) {
                        ctx.send(Command::SetAuto(!s.auto));
                    }
                },
            );
        });
    });
}

fn cards_row(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let spacing = 12.0;
    let width = ((ui.available_width() - spacing * 2.0) / 3.0).max(150.0);

    let vpn_state = if s.want_vpn {
        s.vpn.state.label()
    } else {
        "выключен"
    };
    let vpn_detail = if s.servers.is_empty() {
        "нет серверов"
    } else if s.want_vpn {
        s.vpn.detail.as_str()
    } else {
        "нажмите, чтобы включить"
    };
    let dpi_state = if s.want_dpi {
        s.dpi.state.label()
    } else {
        "выключен"
    };
    let dpi_detail = if s.want_dpi {
        s.dpi.detail.as_str()
    } else {
        "обход блокировок DPI"
    };
    let tg_state = if s.want_tg {
        s.tg.state.label()
    } else {
        "выключен"
    };
    let tg_detail = if s.want_tg {
        s.tg.detail.as_str()
    } else {
        "прокси для Telegram"
    };

    ui.spacing_mut().item_spacing.x = spacing;
    ui.horizontal(|ui| {
        let vpn_color = if s.want_vpn { subsystem_color(&s.vpn) } else { theme::TEXT_FAINT };
        let r = action_card(
            ui,
            width,
            &CardData {
                active: s.want_vpn,
                accent: theme::accent(),
                icon: Icon::Globe,
                title: "VPN",
                state: vpn_state,
                detail: vpn_detail,
                state_color: vpn_color,
            },
        );
        if r.clicked() {
            if s.servers.is_empty() {
                ctx.go(Screen::Subscriptions);
                ctx.toast("Сначала добавьте подписку или ссылку на сервер");
            } else {
                ctx.send(Command::SetVpn(!s.want_vpn));
            }
        }
        if r.hovered() {
            r.on_hover_text("VLESS/VMess/Trojan через sing-box");
        }

        let dpi_color = if s.want_dpi { subsystem_color(&s.dpi) } else { theme::TEXT_FAINT };
        let r = action_card(
            ui,
            width,
            &CardData {
                active: s.want_dpi,
                accent: theme::accent(),
                icon: Icon::Bolt,
                title: "Zapret",
                state: dpi_state,
                detail: dpi_detail,
                state_color: dpi_color,
            },
        );
        if r.clicked() {
            ctx.send(Command::SetDpi(!s.want_dpi));
        }

        let tg_color = if s.want_tg { subsystem_color(&s.tg) } else { theme::TEXT_FAINT };
        let r = action_card(
            ui,
            width,
            &CardData {
                active: s.want_tg,
                accent: theme::accent(),
                icon: Icon::Plane,
                title: "TgWsProxy",
                state: tg_state,
                detail: tg_detail,
                state_color: tg_color,
            },
        );
        if r.clicked() {
            ctx.send(Command::SetTg(!s.want_tg));
        }
    });
}

fn install_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let Some(install) = &ctx.snap.install else {
        return;
    };
    let color = if install.error.is_some() {
        theme::DANGER
    } else {
        theme::accent()
    };
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(egui::Stroke::new(1.0_f32, theme::STROKE))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(16, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Установка · {}", install.component))
                        .size(12.5)
                        .color(theme::TEXT),
                );
                ui.add(
                    egui::ProgressBar::new(install.percent)
                        .fill(color)
                        .desired_width(120.0)
                        .desired_height(4.0),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 18.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.label(
                            egui::RichText::new(&install.message)
                                .size(11.0)
                                .color(theme::TEXT_FAINT),
                        );
                    },
                );
            });
            if let Some(err) = &install.error {
                ui.label(egui::RichText::new(err).size(11.0).color(theme::DANGER));
            }
        });
}

fn services_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Сервисы")
                    .font(theme::semibold(15.5))
                    .color(theme::TEXT),
            );
            let color = health_color(s.health);
            pill(ui, format!("{}", s.health.label()), color);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Все сервисы", theme::TEXT_DIM, false) {
                    ctx.go(Screen::Services);
                }
            });
        });
        ui.add_space(6.0);
        let shown: Vec<_> = s.services.iter().take(5).collect();
        let hidden = s.services.len().saturating_sub(shown.len());
        ui.horizontal_wrapped(|ui| {
            for service in shown {
                let color = health_color(service.level);
                let text = match service.level {
                    HealthLevel::Ok => format!("{} · {} мс", service.title, service.avg_latency_ms),
                    HealthLevel::Unknown => service.title.clone(),
                    _ => format!("{} · {}", service.title, service.level.label()),
                };
                let resp = egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 10))
                    .stroke(egui::Stroke::new(1.0_f32, theme::STROKE))
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_PILL))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            status_dot(ui, color);
                            ui.label(egui::RichText::new(text).size(11.5).color(theme::TEXT_DIM));
                        });
                    })
                    .response;
                if resp.clicked() {
                    ctx.go(Screen::Services);
                }
            }
            if hidden > 0 {
                pill(ui, format!("+{hidden}"), theme::TEXT_FAINT);
            }
        });
    });
}

fn quick_actions(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Быстрые действия")
                .font(theme::semibold(15.5))
                .color(theme::TEXT),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let probe_label = if s.probing { "Проверяю…" } else { "Проверить сейчас" };
            if action_button(ui, probe_label, theme::accent(), false) && !s.probing {
                ctx.send(Command::ProbeNow);
            }
            if action_button(ui, "Обновить подписки", theme::accent(), false) {
                ctx.send(Command::RefreshSubscriptions);
                ctx.toast("Обновляю подписки…");
            }
            if action_button(
                ui,
                if s.bench.running { "Идёт подбор…" } else { "Подобрать стратегию" },
                theme::accent(),
                false,
            ) && !s.bench.running
            {
                ctx.send(Command::Benchmark);
            }
        });
        if s.bench.running {
            ui.add_space(6.0);
            let p = if s.bench.total > 0 {
                s.bench.done as f32 / s.bench.total as f32
            } else {
                0.0
            };
            ui.add(egui::ProgressBar::new(p).fill(theme::accent()).desired_height(6.0));
            if let Some(current) = &s.bench.current {
                small(ui, format!("проверяю {current}"));
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            status_dot(ui, if s.online { theme::AUTO } else { theme::DANGER });
            ui.label(
                egui::RichText::new(if s.online {
                    "интернет доступен"
                } else {
                    "интернет недоступен"
                })
                .size(11.5)
                .color(theme::TEXT_DIM),
            );
            if s.game_active {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("игровой режим")
                        .size(11.0)
                        .color(theme::WARN),
                );
            }
        });
    });
}

fn server_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("VPN-сервер")
                .font(theme::semibold(15.5))
                .color(theme::TEXT),
        );
        ui.add_space(4.0);
        let active = s
            .servers
            .iter()
            .find(|x| x.active)
            .or_else(|| s.servers.first());
        match active {
            Some(server) => {
                ui.label(
                    egui::RichText::new(crate::util::display_name(&server.name))
                        .size(13.0)
                        .color(theme::TEXT),
                );
                small(
                    ui,
                    format!("{} · {}:{}", server.protocol.to_uppercase(), server.host, server.port),
                );
                let (ping, color) = ping_text(server.ping_ms);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("пинг").size(12.5).color(theme::TEXT_FAINT));
                    ui.label(egui::RichText::new(ping).size(12.5).color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("всего {}", s.servers.len()))
                                .size(12.5)
                                .color(theme::TEXT_FAINT),
                        );
                    });
                });
            }
            None => {
                dim(ui, "Серверы не добавлены");
                small(ui, "Добавьте подписку — серверы появятся автоматически");
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, "Управление серверами", theme::accent(), false) {
                ctx.go(Screen::Vpn);
            }
            if s.subscriptions.is_empty() && action_button(ui, "Добавить подписку", theme::accent(), false) {
                ctx.go(Screen::Subscriptions);
            }
        });
        if let Some(sp) = &s.strategy {
            ui.add_space(4.0);
            small(ui, format!("стратегия: {sp}"));
        }
        if s.vpn.state == SubState::Running {
            let (label, color) = match s.proxy_ok {
                Some(true) => ("VPN-канал отвечает", theme::AUTO),
                Some(false) => ("VPN-канал не отвечает", theme::DANGER),
                None => ("VPN запущен", theme::accent()),
            };
            kv(ui, "канал", label, color);
        }
    });
}
