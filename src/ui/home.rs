//! Главный экран: статус, три подсистемы, сервисы и быстрые действия.
//!
//! Раскладка сознательно стабильная: все блоки занимают ширину колонки,
//! фиксированные высоты, без «прыгающих» рядов. Полоса прокрутки всегда
//! видима (см. `app.rs`), поэтому контент не смещается по горизонтали.

use eframe::egui;

use super::widgets::*;
use super::{Screen, UiCtx};
use crate::core::health::{HealthLevel, ServiceHealth};
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    page_header(ui, "Обзор", &format!("Сеть · {}", s.network), |ui| {
        let auto_color = if s.auto { theme::ok() } else { theme::text_faint() };
        let text = if s.auto { "Auto включено" } else { "Auto выключено" };
        if pill_button(ui, text, auto_color)
            .on_hover_text("Автоматически выбирает Zapret или VPN для проблемных сервисов")
            .clicked()
        {
            ctx.send(Command::SetAuto(!s.auto));
        }
        if !s.admin {
            pill(ui, "нужен админ", theme::warn());
        }
    });

    ui.add_space(10.0);

    if s.auto && s.warp_connected {
        ui.label(
            egui::RichText::new(
                "Auto включён, но WARP подключён: проверки начнутся после его выключения.",
            )
            .size(11.5)
            .color(theme::warn()),
        );
        ui.add_space(8.0);
    }

    if !s.admin {
        admin_banner(ui, ctx);
        ui.add_space(10.0);
    }

    if let Some(action) = &s.auto_action {
        auto_banner(ui, action);
        ui.add_space(10.0);
    }

    hero(ui, ctx);

    ui.add_space(12.0);
    cards_row(ui, ctx);

    if s.install.is_some() {
        ui.add_space(12.0);
        install_card(ui, ctx);
    }

    ui.add_space(12.0);
    services_card(ui, ctx);

    ui.add_space(12.0);
    ui.horizontal_top(|ui| {
        let gap = 12.0;
        let width = ui.available_width();
        let right = 320.0_f32.min((width * 0.40).max(240.0));
        let left = (width - right - gap).max(320.0);
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            egui::vec2(left, 0.0),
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

/// Баннер «нет прав администратора» — с кнопкой перезапуска через UAC.
fn admin_banner(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            icon_badge(ui, Icon::Shield, theme::warn(), 32.0);
            ui.add_space(12.0);
            let actions = 200.0;
            let text_w = (ui.available_width() - actions - 8.0).max(120.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_w, 36.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        egui::RichText::new("Ограниченный режим")
                            .font(theme::semibold(14.0))
                            .color(theme::warn()),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Дайте права один раз — Auto включит Zapret, а UAC больше не появится.",
                            )
                            .size(12.0)
                            .color(theme::text_dim()),
                        )
                        .truncate(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 32.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if action_button(ui, "Перезапустить с правами", theme::warn(), false) {
                        match crate::platform::elevate::restart() {
                            Ok(()) => {
                                ctx.toast("Подтвердите запрос UAC — приложение перезапустится");
                                std::thread::sleep(std::time::Duration::from_millis(250));
                                std::process::exit(0);
                            }
                            Err(err) => {
                                ctx.toast(format!("Не удалось запросить права: {err}"));
                            }
                        }
                    }
                },
            );
        });
    });
}

fn auto_banner(ui: &mut egui::Ui, action: &str) {
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(1.0_f32, theme::ok().gamma_multiply(0.45)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("AUTO")
                        .size(10.5)
                        .strong()
                        .color(theme::ok()),
                );
                ui.label(egui::RichText::new(action).size(12.5).color(theme::text()));
            });
        });
}

fn hero(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let (headline, color) = if s.health == HealthLevel::Down {
        ("Часть сервисов недоступна", theme::danger())
    } else if s.auto {
        ("Защита под управлением Auto", theme::ok())
    } else if s.want_vpn || s.want_dpi || s.want_tg {
        ("Ручной режим", theme::accent())
    } else {
        ("Всё выключено", theme::text_dim())
    };
    let first_probe = s.probing && s.last_probe_secs.is_none();
    let mut subtitle = if first_probe {
        "Проверяю доступность сервисов…".to_string()
    } else if !s.online && s.last_probe_secs.is_some() {
        "Интернет не отвечает — проверьте подключение".to_string()
    } else if s.game_active {
        s.game_text.clone()
    } else if s.auto {
        "Auto проверяет сервисы и сам включает Zapret или VPN".to_string()
    } else if !s.admin {
        "Для Zapret нужны права администратора".to_string()
    } else {
        "Включите нужную подсистему или доверьте это Auto".to_string()
    };
    if !first_probe {
        let mut tail: Vec<String> = Vec::new();
        if s.probing {
            tail.push("проверяю…".into());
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
        ui.horizontal(|ui| {
            icon_badge(ui, Icon::Shield, color, 44.0);
            ui.add_space(12.0);
            let actions = 148.0;
            let text_w = (ui.available_width() - actions - 8.0).max(120.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_w, 44.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(headline)
                            .font(theme::semibold(16.5))
                            .color(theme::text()),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(subtitle).size(12.0).color(theme::text_dim()),
                        )
                        .truncate(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 34.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    let probe_label = if s.probing { "Проверяю…" } else { "Проверить сейчас" };
                    if action_button(ui, probe_label, theme::accent(), false) && !s.probing {
                        ctx.send(Command::ProbeNow);
                    }
                },
            );
        });
    });
}

fn cards_row(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let spacing = 12.0;
    let width = ui.available_width();
    let card_width = ((width - spacing * 2.0) / 3.0).max(150.0);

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
        "Telegram внутри приложения"
    };

    ui.spacing_mut().item_spacing.x = spacing;
    ui.horizontal(|ui| {
        let vpn_color = if s.want_vpn { subsystem_color(&s.vpn) } else { theme::text_faint() };
        let r = action_card(
            ui,
            card_width,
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
                ctx.go(Screen::Vpn);
                ctx.inputs.vpn_tab = 1;
                ctx.toast("Сначала добавьте подписку или ссылку на сервер");
            } else {
                ctx.send(Command::SetVpn(!s.want_vpn));
            }
        }
        if r.hovered() {
            r.on_hover_text("VLESS/VMess/Trojan через sing-box");
        }

        let dpi_color = if s.want_dpi { subsystem_color(&s.dpi) } else { theme::text_faint() };
        let r = action_card(
            ui,
            card_width,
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

        let tg_color = if s.want_tg { subsystem_color(&s.tg) } else { theme::text_faint() };
        let r = action_card(
            ui,
            card_width,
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
        theme::danger()
    } else {
        theme::accent()
    };
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(1.0_f32, theme::stroke()))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(16, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Установка · {}", install.component))
                        .size(12.5)
                        .color(theme::text()),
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
                                .color(theme::text_faint()),
                        );
                    },
                );
            });
            if let Some(err) = &install.error {
                ui.label(egui::RichText::new(err).size(11.0).color(theme::danger()));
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
                    .color(theme::text()),
            );
            pill(ui, s.health.label(), health_color(s.health));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button(ui, "Все сервисы", theme::text_dim(), false) {
                    ctx.go(Screen::Services);
                }
            });
        });
        ui.add_space(8.0);

        if s.services.is_empty() {
            small(ui, "Сервисы ещё не проверены — нажмите «Проверить сейчас».");
            return;
        }

        let gap = 8.0;
        let cols = 5;
        let width = ui.available_width();
        let cell = ((width - gap * (cols - 1) as f32) / cols as f32).max(92.0);
        let shown: Vec<&ServiceHealth> = s.services.iter().take(cols * 2).collect();
        let mut clicked = false;
        for chunk in shown.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for svc in chunk {
                    clicked |= service_chip(ui, cell, svc);
                }
            });
            ui.add_space(gap);
        }
        if clicked {
            ctx.go(Screen::Services);
        }
    });
}

fn service_chip(ui: &mut egui::Ui, width: f32, svc: &ServiceHealth) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 40.0), egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect);
    let hovered = resp.hovered();
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        if hovered { theme::card_hover() } else { theme::field() },
        egui::Stroke::new(1.0_f32, if hovered { theme::stroke_strong() } else { theme::stroke() }),
        egui::StrokeKind::Inside,
    );

    let color = health_color(svc.level);
    painter.circle_filled(
        egui::pos2(rect.left() + 12.0, rect.top() + 14.0),
        3.0,
        color,
    );
    painter.text(
        egui::pos2(rect.left() + 22.0, rect.top() + 14.0),
        egui::Align2::LEFT_CENTER,
        crate::util::clamp_text(&svc.title, 18),
        egui::FontId::proportional(12.0),
        theme::text(),
    );

    let status = match svc.level {
        HealthLevel::Ok => format!("{} мс", svc.avg_latency_ms),
        HealthLevel::Unknown => "нет данных".to_string(),
        other => other.label().to_string(),
    };
    let status_color = if svc.level == HealthLevel::Ok && svc.avg_latency_ms > 0 {
        latency_color(svc.avg_latency_ms)
    } else {
        color
    };
    painter.text(
        egui::pos2(rect.left() + 12.0, rect.top() + 29.0),
        egui::Align2::LEFT_CENTER,
        status,
        egui::FontId::proportional(11.0),
        status_color,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(match &svc.last_error {
            Some(err) => format!("{}: {err}", svc.title),
            None => format!("{} · {}", svc.title, svc.level.label()),
        })
        .clicked()
}

fn quick_actions(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Быстрые действия")
                .font(theme::semibold(15.5))
                .color(theme::text()),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, "Обновить подписки", theme::accent(), false) {
                ctx.send(Command::RefreshSubscriptions);
                ctx.toast("Обновляю подписки…");
            }
            if action_button(
                ui,
                if s.bench.running { "Идёт подбор…" } else { "Подобрать профиль" },
                theme::accent(),
                false,
            ) && !s.bench.running
            {
                ctx.send(Command::Benchmark);
            }
            if action_button(ui, "Открыть журнал", theme::text_dim(), false) {
                ctx.go(Screen::Logs);
            }
        });
        if s.bench.running {
            ui.add_space(8.0);
            let p = if s.bench.total > 0 {
                s.bench.done as f32 / s.bench.total as f32
            } else {
                0.0
            };
            ui.add(egui::ProgressBar::new(p).fill(theme::accent()).desired_height(6.0));
            small(ui, "подбор профиля может кратко прерывать обход — это нормально");
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            status_dot(ui, if s.online { theme::ok() } else { theme::danger() });
            ui.label(
                egui::RichText::new(if s.online {
                    "интернет доступен"
                } else {
                    "интернет недоступен"
                })
                .size(11.5)
                .color(theme::text_dim()),
            );
            if s.game_active {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("игровой режим")
                        .size(11.0)
                        .color(theme::warn()),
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
                .color(theme::text()),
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
                        .color(theme::text()),
                );
                small(
                    ui,
                    format!("{} · {}:{}", server.protocol.to_uppercase(), server.host, server.port),
                );
                let (ping, color) = ping_text(server.ping_ms);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("пинг").size(12.5).color(theme::text_faint()));
                    ui.label(egui::RichText::new(ping).size(12.5).color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("всего {}", s.servers.len()))
                                .size(12.5)
                                .color(theme::text_faint()),
                        );
                    });
                });
            }
            None => {
                dim(ui, "Серверы не добавлены");
                small(ui, "Добавьте подписку — серверы появятся автоматически");
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, "Управление серверами", theme::accent(), false) {
                ctx.go(Screen::Vpn);
            }
            if s.subscriptions.is_empty() && action_button(ui, "Добавить подписку", theme::accent(), false) {
                ctx.go(Screen::Vpn);
                ctx.inputs.vpn_tab = 1;
            }
        });
        if let Some(sp) = &s.strategy {
            ui.add_space(6.0);
            let name = crate::components::dpi_native::profile(sp)
                .map(|p| p.name)
                .unwrap_or(sp.as_str());
            small(ui, format!("профиль: {name}"));
        }
        if s.vpn.state == SubState::Running {
            let (label, color) = match s.proxy_ok {
                Some(true) => ("VPN-канал отвечает", theme::ok()),
                Some(false) => ("VPN-канал не отвечает", theme::danger()),
                None => ("VPN запущен", theme::accent()),
            };
            ui.add_space(4.0);
            kv(ui, "канал", label, color);
        }
    });
}
