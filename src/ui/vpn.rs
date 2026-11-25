//! Экран VPN: подписки главным списком, серверы и пинги — внутри карточки.
//!
//! Ручной режим остаётся: ссылку можно вставить без подписки, а серверы
//! из неё появятся отдельной карточкой.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::config::VpnMode;
use crate::core::runtime::{Command, ServerView, SubState};
use crate::theme;
use crate::util::{clamp_text, format_bytes, format_eta_secs, now_unix, plural};

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    page_header(ui, "", "", |ui| {
        let busy = matches!(s.vpn.state, SubState::Starting | SubState::Stopping);
        if power_button_state(ui, s.want_vpn, busy) {
            ctx.send(Command::SetVpn(!s.want_vpn));
        }
    });

    ui.add_space(8.0);
    if let Some(engine) = &s.vpn_engine {
        ui.horizontal(|ui| {
            small(ui, "ядро:");
            pill(ui, engine, theme::accent());
            if s.vpn.state == SubState::Running {
                small(ui, "соединение активно");
            }
        });
    }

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
    if s.vpn.state == SubState::Paused {
        banner(ui, &s.vpn.detail, theme::warn());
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
        &["Подключение", "Маршрутизация", "Настройка"],
    );
    ui.add_space(10.0);

    match ctx.inputs.vpn_tab {
        1 => {
            mode_card(ui, ctx);
            ui.add_space(10.0);
            split_card(ui, ctx);
        }
        2 => {
            engine_card(ui, ctx);
            ui.add_space(10.0);
            params_card(ui, ctx);
        }
        _ => connection(ui, ctx),
    }
}

fn connection(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    if s.subscriptions.is_empty() && s.servers.is_empty() {
        card(ui, |ui| {
            section(ui, "Пока ничего не добавлено", None);
            small(
                ui,
                "Вставьте ссылку на подписку — серверы и трафик появятся здесь автоматически.",
            );
        });
        ui.add_space(10.0);
    }

    for sub in &s.subscriptions {
        let expanded = ctx.inputs.vpn_expanded.as_deref() == Some(sub.id.as_str());
        let servers: Vec<&ServerView> = s
            .servers
            .iter()
            .filter(|server| server.subscription_id.as_deref() == Some(sub.id.as_str()))
            .collect();
        let has_active = servers.iter().any(|server| server.active);

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(&sub.name)
                            .font(theme::semibold(15.0))
                            .color(theme::text()),
                    );
                    // Ссылка подписки — секрет: показываем только срок и
                    // количество серверов, а саму ссылку отдаём кнопкой
                    // «поделиться» (в буфер обмена).
                    let servers_text = plural(sub.servers as u64, "сервер", "сервера", "серверов");
                    let expiry = expiry_text(sub.expire_unix);
                    let meta = if expiry.is_empty() {
                        servers_text
                    } else {
                        format!("{servers_text} · {expiry}")
                    };
                    ui.label(
                        egui::RichText::new(meta)
                            .size(10.5)
                            .color(theme::text_faint()),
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
                    } else if ui.small_button("×").clicked() {
                        ctx.inputs.confirm_delete_sub = Some(sub.id.clone());
                    }
                    if ui.small_button("обновить").clicked() {
                        ctx.send(Command::RefreshSubscription(sub.id.clone()));
                    }
                    if ui
                        .small_button("поделиться")
                        .on_hover_text("Скопировать ссылку подписки в буфер обмена")
                        .clicked()
                    {
                        ui.ctx().copy_text(sub.url.clone());
                        ctx.toast("Ссылка подписки скопирована");
                    }
                    if has_active {
                        pill(ui, "подключено", theme::ok());
                    }
                });
            });

            ui.add_space(6.0);

            let used = sub.upload.saturating_add(sub.download);
            if sub.total > 0 {
                let p = (used as f32 / sub.total as f32).clamp(0.0, 1.0);
                ui.add(
                    egui::ProgressBar::new(p)
                        .fill(if p > 0.9 { theme::danger() } else { theme::accent() })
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
                        .color(theme::text_dim()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if sub.expire_unix > 0 {
                            let left = sub.expire_unix - now_unix();
                            let text = if left <= 0 {
                                "истекла".to_string()
                            } else {
                                format!("осталось {}", format_eta_secs(left))
                            };
                            ui.label(egui::RichText::new(text).size(11.0).color(
                                if left <= 0 {
                                    theme::danger()
                                } else {
                                    theme::text_faint()
                                },
                            ));
                        }
                    });
                });
            } else if used > 0 {
                small(ui, format!("использовано {}", format_bytes(used)));
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let mut enabled = sub.enabled;
                if check(ui, &mut enabled, "включена").changed() {
                    ctx.send(Command::SetSubscriptionEnabled {
                        id: sub.id.clone(),
                        enabled,
                    });
                }
                if let Some(updated) = &sub.updated_at {
                    small(ui, format!("обновлено {updated}"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if expanded {
                        "Скрыть серверы".to_string()
                    } else {
                        format!("Серверы · {}", servers.len())
                    };
                    if ui
                        .add_enabled(
                            !servers.is_empty(),
                            egui::Button::new(egui::RichText::new(label).size(12.0))
                                .fill(theme::field())
                                .stroke(egui::Stroke::new(1.0_f32, theme::stroke()))
                                .corner_radius(egui::CornerRadius::same(theme::radius_control())),
                        )
                        .clicked()
                    {
                        ctx.inputs.vpn_expanded = if expanded {
                            None
                        } else {
                            Some(sub.id.clone())
                        };
                    }
                });
            });

            if let Some(err) = &sub.last_error {
                ui.label(
                    egui::RichText::new(format!("ошибка: {err}"))
                        .size(11.5)
                        .color(theme::danger()),
                );
            }

            if expanded && !servers.is_empty() {
                divider(ui);
                for server in servers {
                    server_row(ui, ctx, server);
                }
            }
        });
        ui.add_space(8.0);
    }

    let manual: Vec<&ServerView> = s
        .servers
        .iter()
        .filter(|server| server.subscription_id.is_none())
        .collect();
    if !manual.is_empty() {
        card(ui, |ui| {
            section(ui, "Добавленные вручную", Some("ссылки без подписки"));
            for server in manual {
                server_row(ui, ctx, server);
            }
        });
        ui.add_space(8.0);
    }

    add_card(ui, ctx);
}

fn server_row(ui: &mut egui::Ui, ctx: &mut UiCtx, server: &ServerView) {
    let row_bg = if server.active {
        theme::accent().gamma_multiply(0.10)
    } else {
        theme::bg_raised()
    };
    egui::Frame::new()
        .fill(row_bg)
        .stroke(egui::Stroke::new(
            1.0_f32,
            if server.active {
                theme::accent().gamma_multiply(0.6)
            } else {
                theme::stroke()
            },
        ))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.circle_stroke(
                    rect.center(),
                    6.0,
                    egui::Stroke::new(
                        1.5_f32,
                        if server.active {
                            theme::accent()
                        } else {
                            theme::stroke_strong()
                        },
                    ),
                );
                if server.active {
                    painter.circle_filled(rect.center(), 3.2, theme::accent());
                }
                country_flag(ui, &server.name, 20.0, 13.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(crate::util::display_name(&server.name))
                            .size(12.5)
                            .color(theme::text()),
                    );
                    small(
                        ui,
                        format!(
                            "{} · {}:{}",
                            server.protocol.to_uppercase(),
                            clamp_text(&server.host, 34),
                            server.port
                        ),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Серверы подписки вернутся при обновлении — удалять
                    // имеет смысл только добавленные вручную.
                    if server.subscription_id.is_none() {
                        if ctx.inputs.confirm_delete_server.as_deref() == Some(server.id.as_str()) {
                            if ui.small_button("удалить?").clicked() {
                                ctx.send(Command::RemoveServer(server.id.clone()));
                                ctx.inputs.confirm_delete_server = None;
                            }
                        } else if ui.small_button("×").clicked() {
                            ctx.inputs.confirm_delete_server = Some(server.id.clone());
                        }
                    }
                    ui.add_space(6.0);
                    let (ping, color) = ping_text(server.ping_ms);
                    let label = if server.ping_ms.is_some() {
                        format!("TCP {ping}")
                    } else {
                        "—".to_string()
                    };
                    ui.label(egui::RichText::new(label).size(11.5).color(color))
                        .on_hover_text(
                            "Замер TCP-соединения до сервера, без VPN-туннеля. \
                             Под TUN пинг не меряется: числа были бы одинаковыми",
                        );
                    ui.add_space(6.0);
                    if server.active {
                        pill(ui, "активен", theme::accent());
                    } else if ui.small_button("выбрать").clicked() {
                        ctx.send(Command::SelectServer(Some(server.id.clone())));
                    }
                });
            });
        });
    ui.add_space(3.0);
}

fn add_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card(ui, |ui| {
        section(
            ui,
            "Добавить",
            Some("подписка обновляет серверы сама, ссылка — один сервер"),
        );
        ui.add_space(2.0);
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
                    egui::Button::new(egui::RichText::new("Подписка").size(12.5)),
                )
                .clicked()
            {
                ctx.send(Command::AddSubscription(ctx.inputs.sub_url.clone()));
                ctx.inputs.sub_url.clear();
                ctx.toast("Подписка добавлена, загружаю серверы");
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 110.0).max(180.0);
            ui.add(
                egui::TextEdit::singleline(&mut ctx.inputs.server_link)
                    .hint_text("vless://… · vmess:// · trojan:// · ss:// · hysteria2://")
                    .desired_width(width),
            );
            let ready = !ctx.inputs.server_link.trim().is_empty();
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(egui::RichText::new("Сервер").size(12.5)),
                )
                .clicked()
            {
                ctx.send(Command::AddLink(ctx.inputs.server_link.clone()));
                ctx.inputs.server_link.clear();
                ctx.toast("Сервер добавлен");
            }
        });
        ui.add_space(2.0);
        if action_button(ui, "Обновить все подписки", theme::text_dim(), false) {
            ctx.send(Command::RefreshSubscriptions);
            ctx.toast("Обновляю подписки…");
        }
    });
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
    });
    if changed {
        ctx.save();
    }
}

fn split_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let mut add = false;
    card(ui, |ui| {
        section(
            ui,
            "Домены для VPN",
            Some("Auto добавляет сюда сервисы, которые не удалось открыть через Zapret"),
        );
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut ctx.inputs.vpn_domain)
                    .hint_text("example.com")
                    .desired_width(240.0),
            );
            if action_button(ui, "Добавить", theme::accent(), false) {
                add = true;
            }
            if !s.split_domains.is_empty() && action_button(ui, "Очистить", theme::text_dim(), false) {
                ctx.send(Command::ClearSplitDomains);
            }
        });
        ui.add_space(4.0);
        if s.split_domains.is_empty() {
            small(ui, "Пока пусто — VPN используется только если Auto решит, что иначе нельзя");
        } else {
            // Список строками, а не «пилюлями» в одну линию: длинные домены
            // больше не уезжают за край и у каждого есть своё удаление.
            egui::ScrollArea::vertical()
                .id_salt("vpn_split_domains")
                .max_height(170.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for domain in &s.split_domains {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(domain)
                                    .size(12.5)
                                    .color(theme::text_dim()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(ui, Icon::Delete, 24.0, "Убрать домен") {
                                        ctx.send(Command::RemoveSplitDomain(domain.clone()));
                                    }
                                },
                            );
                        });
                    }
                });
        }
    });
    if add {
        let value = ctx.inputs.vpn_domain.clone();
        ctx.inputs.vpn_domain.clear();
        ctx.send(Command::AddSplitDomain(value));
    }
}

fn engine_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let mut changed = false;
    card(ui, |ui| {
        section(
            ui,
            "Движок",
            Some("Rust-ядро поднимает локальный прокси без внешнего процесса"),
        );
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.native_core,
            "Своё ядро на Rust (VLESS, Trojan, Shadowsocks)",
        )
        .changed();
        small(
            ui,
            "Работает в режиме «только прокси» и без прав администратора. \
             Для TUN, REALITY, WebSocket и остальных протоколов остаётся sing-box.",
        );
        let tun_mode = ctx.cfg.vpn.use_tun && ctx.cfg.vpn.mode != VpnMode::ProxyOnly;
        if ctx.cfg.vpn.native_core && tun_mode {
            ui.label(
                egui::RichText::new(
                    "Сейчас включён TUN — приложения перехватывает sing-box. \
                     Чтобы поднять Rust-ядро, выберите режим «Только прокси» \
                     или выключите TUN ниже.",
                )
                .size(11.0)
                .color(theme::warn()),
            );
        }
        divider(ui);
        kv(
            ui,
            "Сейчас",
            s.vpn_engine.as_deref().unwrap_or("не подключено"),
            theme::text(),
        );
        kv(ui, "Rust-ядро", "VLESS · Trojan · Shadowsocks", theme::text_dim());
        kv(ui, "sing-box", "TUN · REALITY · WebSocket · Hysteria2 · TUIC", theme::text_dim());
        if let Some(proxy_ok) = s.proxy_ok {
            kv(
                ui,
                "Проверка через прокси",
                if proxy_ok { "проходит" } else { "не проходит" },
                if proxy_ok { theme::ok() } else { theme::warn() },
            );
        }
    });
    if changed {
        ctx.save();
    }
}

fn params_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let mut changed = false;
    card(ui, |ui| {
        section(ui, "Параметры", Some("влияют на то, как поднимается VPN"));
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.use_tun,
            "Перехватывать трафик приложений (TUN, нужны права)",
        )
        .changed();
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.auto_select_best,
            "Выбирать сервер автоматически (с учётом белых списков)",
        )
        .changed();
        divider(ui);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Локальный SOCKS5-порт")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            changed |= ui
                .add(egui::DragValue::new(&mut ctx.cfg.vpn.local_port).range(1024..=65535))
                .changed();
        });
        small(
            ui,
            "Этот порт слушает Rust-ядро и sing-box в режиме «только прокси».",
        );
    });
    if changed {
        ctx.save();
    }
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

/// Срок подписки: «до 12.03.2027» или «истекла 01.02.2026».
fn expiry_text(unix: i64) -> String {
    if unix <= 0 {
        return String::new();
    }
    let date = chrono::DateTime::from_timestamp(unix, 0)
        .map(|t| t.with_timezone(&chrono::Local).format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "—".to_string());
    if unix <= now_unix() {
        format!("истекла {date}")
    } else {
        format!("до {date}")
    }
}
