//! Экран VPN в стиле Happ Desktop / Hiddify: крупная кнопка подключения,
//! быстрый выбор режима, подписки с сеткой узлов и исключения программ.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::config::VpnMode;
use crate::core::runtime::{Command, ServerView, SubState};
use crate::theme;
use crate::util::{
    format_bytes, friendly_host, now_unix, plural, short_network_error, without_urls,
};

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    let subtitle = format!(
        "Целей: {}    Трафик: {}",
        s.stats.vpn_redirects,
        format_bytes(s.stats.vpn_traffic)
    );
    screen_header(ui, "", "VPN", &subtitle, |_ui| {});
    ui.add_space(14.0);

    let mut tab = ctx.inputs.vpn_tab.min(2);
    tabs(ui, &mut tab, &["Подключение", "Маршруты", "Параметры"]);
    ctx.inputs.vpn_tab = tab;

    ui.add_space(10.0);
    if s.vpn.state == SubState::Error {
        banner(ui, &s.vpn.detail, theme::danger());
        ui.add_space(8.0);
    }
    if s.vpn.state == SubState::NotInstalled {
        banner(
            ui,
            "sing-box не установлен - установите его в Настройках → Компоненты",
            theme::warn(),
        );
        ui.add_space(8.0);
    }
    if s.vpn.state == SubState::Paused {
        banner(ui, &s.vpn.detail, theme::warn());
        ui.add_space(8.0);
    }

    let tab_snap = tab;
    tab_transition(ui, "vpn_tabs", tab_snap, |ui| match tab_snap {
        1 => routes_tab(ui, ctx),
        2 => settings_tab(ui, ctx),
        _ => connection_tab(ui, ctx),
    });
}

fn connection_tab(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    // 1. Happ / Hiddify-подобная главная карточка с круглой кнопкой питания,
    //    активной локацией и быстрым переключением режима Split / Full / Proxy.
    hero_stage(ui, ctx);
    ui.add_space(12.0);

    let s = ctx.snap;
    let has_any = !s.subscriptions.is_empty() || !s.servers.is_empty();
    if !has_any {
        add_card(ui, ctx, true);
        ui.add_space(10.0);
    }

    // 2. Подписки и сетка серверов.
    for sub in &s.subscriptions {
        let expanded = ctx.inputs.vpn_expanded.as_deref() == Some(sub.id.as_str())
            || s.subscriptions.len() == 1 && ctx.inputs.vpn_expanded.is_none();
        let all_servers: Vec<&ServerView> = s
            .servers
            .iter()
            .filter(|server| server.subscription_id.as_deref() == Some(sub.id.as_str()))
            .collect();
        let working_ids = s.vpn_bench.working.as_ref().filter(|w| !w.is_empty());
        let servers: Vec<&ServerView> = if let Some(working) = working_ids {
            let mut list: Vec<&ServerView> = Vec::with_capacity(all_servers.len());
            if let Some(cur) = all_servers.iter().find(|srv| srv.active) {
                list.push(*cur);
            }
            for wid in working {
                if let Some(srv) = all_servers.iter().find(|srv| &srv.id == wid) {
                    if !list.iter().any(|x| x.id == srv.id) {
                        list.push(*srv);
                    }
                }
            }
            if ctx.inputs.vpn_show_all_servers {
                for srv in &all_servers {
                    if !list.iter().any(|x| x.id == srv.id) {
                        list.push(*srv);
                    }
                }
            }
            if list.is_empty() { all_servers.clone() } else { list }
        } else {
            all_servers.clone()
        };
        let hidden_servers = all_servers.len().saturating_sub(servers.len());

        let title_text = friendly_host(&sub.name);
        card(ui, |ui| {
            let parent_clip = ui.clip_rect();
            ui.horizontal(|ui| {
                ui.add_space(0.0);
                ui.vertical(|ui| {
                    // Название и строка «N серверов · до даты» вплотную: низ
                    // карточки не должен провисать.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            egui::RichText::new(title_text)
                                .font(theme::semibold(15.0))
                                .color(theme::text()),
                        );
                        if sub.last_error.is_some() {
                            pill(ui, "ошибка", theme::danger());
                        }
                        if working_ids.is_some()
                            && !ctx.inputs.vpn_show_all_servers
                            && hidden_servers > 0
                        {
                            small(ui, format!("рабочих: {}", servers.len()));
                        }
                    });
                    let servers_text = plural(sub.servers as u64, "сервер", "сервера", "серверов");
                    let expiry = expiry_text(sub.expire_unix);
                    let used = sub.upload.saturating_add(sub.download);
                    let traffic = if sub.total > 0 {
                        format!("{} / {}", format_bytes(used), format_bytes(sub.total))
                    } else if used > 0 {
                        format_bytes(used)
                    } else {
                        String::new()
                    };
                    // Без точек-разделителей: просто расстояние между частями.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        small(ui, servers_text);
                        if !traffic.is_empty() {
                            small(ui, traffic);
                        }
                        if !expiry.is_empty() {
                            small(ui, expiry);
                        }
                    });
                });
                let mut more_btn_rect: Option<egui::Rect> = None;
                let mut more_clicked = false;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let chevron = if expanded {
                        Icon::ExpandLess
                    } else {
                        Icon::ExpandMore
                    };
                    if round_icon_button(ui, chevron, 34.0, if expanded { "Свернуть" } else { "Развернуть" }) {
                        ctx.inputs.vpn_expanded = if expanded {
                            Some(String::new())
                        } else {
                            Some(sub.id.clone())
                        };
                    }

                    let menu_open = ctx.inputs.vpn_sub_menu.as_deref() == Some(sub.id.as_str());
                    let more_resp = ui.scope(|ui| {
                        more_clicked = round_icon_button(
                            ui,
                            Icon::More,
                            34.0,
                            if menu_open { "" } else { "Ещё" },
                        );
                    });
                    more_btn_rect = Some(more_resp.response.rect);

                    if round_icon_button_spinning(
                        ui,
                        Icon::Sync,
                        34.0,
                        "Обновить подписку",
                        s.subs_busy,
                    ) {
                        ctx.send(Command::RefreshSubscription(sub.id.clone()));
                        ctx.toast("Обновляю подписку…");
                    }

                    if hidden_servers > 0
                        || (working_ids.is_some() && ctx.inputs.vpn_show_all_servers)
                    {
                        let toggle_label = if ctx.inputs.vpn_show_all_servers {
                            "Показать рабочие"
                        } else {
                            "Показать все"
                        };
                        if dark_action_button(ui, toggle_label) {
                            ctx.inputs.vpn_show_all_servers = !ctx.inputs.vpn_show_all_servers;
                        }
                    }
                });
                if more_clicked {
                    ctx.inputs.vpn_sub_menu = if ctx.inputs.vpn_sub_menu.as_deref() == Some(sub.id.as_str()) {
                        None
                    } else {
                        ctx.inputs.confirm_delete_sub = None;
                        Some(sub.id.clone())
                    };
                }
                let menu_open = ctx.inputs.vpn_sub_menu.as_deref() == Some(sub.id.as_str());
                if menu_open {
                    if let Some(anchor) = more_btn_rect {
                        if anchor.top() < parent_clip.top() + 4.0 || anchor.bottom() > parent_clip.bottom() {
                            ctx.inputs.vpn_sub_menu = None;
                            ctx.inputs.confirm_delete_sub = None;
                        }
                    }
                }
                let menu_open = ctx.inputs.vpn_sub_menu.as_deref() == Some(sub.id.as_str());
                let menu_t = ui.ctx().animate_bool_with_time(
                    ui.id().with(("vpn_sub_menu_anim", &sub.id)),
                    menu_open,
                    0.15,
                );
                if menu_t > 0.01 {
                    if let Some(anchor) = more_btn_rect {
                        let ease = menu_t * menu_t * (3.0 - 2.0 * menu_t);
                        let area_resp = egui::Area::new(ui.id().with(("vpn_sub_menu", &sub.id)))
                            .order(egui::Order::Foreground)
                            .constrain(false)
                            .pivot(egui::Align2::CENTER_BOTTOM)
                            .fixed_pos(egui::pos2(anchor.center().x, anchor.top() - 4.0 - 4.0 * ease))
                            .show(ui.ctx(), |ui| {
                                ui.multiply_opacity(ease);
                                egui::Frame::new()
                                    .fill(theme::bg_raised())
                                    .stroke(egui::Stroke::new(1.0_f32, theme::stroke_strong()))
                                    .corner_radius(egui::CornerRadius::same(18))
                                    .inner_margin(egui::Margin::symmetric(6, 5))
                                    .shadow(egui::epaint::Shadow {
                                        offset: [0, 6],
                                        blur: 18,
                                        spread: 0,
                                        color: egui::Color32::from_black_alpha(120),
                                    })
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            if round_icon_button(ui, Icon::Speed, 32.0, "Проверить пинг") {
                                                ctx.send(Command::PingNow);
                                                ctx.toast("Измеряю пинг до серверов…");
                                                ctx.inputs.vpn_sub_menu = None;
                                                ctx.inputs.confirm_delete_sub = None;
                                            }
                                            if round_icon_button(ui, Icon::Share, 32.0, "Поделиться") {
                                                let share_url = if sub.url.contains('#') {
                                                sub.url.clone()
                                            } else {
                                                format!("{}#BLOKIROVKA", sub.url)
                                            };
                                            ui.ctx().copy_text(share_url);
                                                ctx.toast("Ссылка подписки скопирована");
                                                ctx.inputs.vpn_sub_menu = None;
                                                ctx.inputs.confirm_delete_sub = None;
                                            }
                                            let confirming = ctx.inputs.confirm_delete_sub.as_deref()
                                                == Some(sub.id.as_str());
                                            if confirming {
                                                if round_icon_button_danger(
                                                    ui,
                                                    Icon::Delete,
                                                    32.0,
                                                    "Ещё раз - удалить",
                                                ) {
                                                    ctx.send(Command::RemoveSubscription(sub.id.clone()));
                                                    ctx.inputs.confirm_delete_sub = None;
                                                    ctx.inputs.vpn_sub_menu = None;
                                                }
                                            } else if round_icon_button(
                                                ui,
                                                Icon::Delete,
                                                32.0,
                                                "Удалить подписку",
                                            ) {
                                                ctx.inputs.confirm_delete_sub = Some(sub.id.clone());
                                            }
                                        });
                                    });
                            });
                        let pointer_pos = ui.input(|i| i.pointer.interact_pos().unwrap_or_default());
                        let over_more = anchor.expand(2.0).contains(pointer_pos);
                        if menu_open
                            && !more_clicked
                            && !over_more
                            && ui.input(|i| i.pointer.any_pressed())
                            && !area_resp.response.rect.contains(pointer_pos)
                        {
                            ctx.inputs.vpn_sub_menu = None;
                            ctx.inputs.confirm_delete_sub = None;
                        }
                    }
                }
            });

            if sub.total > 0 {
                let used = sub.upload.saturating_add(sub.download);
                let p = (used as f32 / sub.total as f32).clamp(0.0, 1.0);
                ui.add_space(6.0);
                ui.add(
                    egui::ProgressBar::new(p)
                        .fill(if p > 0.9 { theme::danger() } else { theme::accent() })
                        .desired_height(3.5),
                );
            }

            if let Some(err) = &sub.last_error {
                ui.add_space(4.0);
                let label = ui.label(
                    egui::RichText::new(short_network_error(err))
                        .size(11.5)
                        .color(theme::danger()),
                );
                let detail = without_urls(err);
                if !detail.is_empty() {
                    label.on_hover_text(detail);
                }
            }

            animated_reveal(
                ui,
                ("vpn_sub_reveal", &sub.id),
                expanded && !servers.is_empty(),
                |child| {
                    divider(child);
                    server_grid(child, ctx, &servers);
                },
            );
        });
        ui.add_space(10.0);
    }

    let all_manual: Vec<&ServerView> = s
        .servers
        .iter()
        .filter(|server| server.subscription_id.is_none())
        .collect();
    if !all_manual.is_empty() {
        let working_ids = s.vpn_bench.working.as_ref().filter(|w| !w.is_empty());
        let manual: Vec<&ServerView> = if let Some(working) = working_ids {
            let mut list: Vec<&ServerView> = Vec::with_capacity(all_manual.len());
            if let Some(cur) = all_manual.iter().find(|srv| srv.active) {
                list.push(*cur);
            }
            for wid in working {
                if let Some(srv) = all_manual.iter().find(|srv| &srv.id == wid) {
                    if !list.iter().any(|x| x.id == srv.id) {
                        list.push(*srv);
                    }
                }
            }
            if ctx.inputs.vpn_show_all_servers {
                for srv in &all_manual {
                    if !list.iter().any(|x| x.id == srv.id) {
                        list.push(*srv);
                    }
                }
            }
            if list.is_empty() { all_manual.clone() } else { list }
        } else {
            all_manual.clone()
        };
        let hidden_manual = all_manual.len().saturating_sub(manual.len());
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    section(ui, "Личные серверы", Some("добавлены вручную без подписки"));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if s.subscriptions.is_empty()
                        && round_icon_button(ui, Icon::Speed, 34.0, "Проверить пинг")
                    {
                        ctx.send(Command::PingNow);
                        ctx.toast("Измеряю пинг до серверов…");
                    }
                    if hidden_manual > 0
                        || (working_ids.is_some() && ctx.inputs.vpn_show_all_servers)
                    {
                        let toggle_label = if ctx.inputs.vpn_show_all_servers {
                            "Показать рабочие"
                        } else {
                            "Показать все"
                        };
                        if dark_action_button(ui, toggle_label) {
                            ctx.inputs.vpn_show_all_servers = !ctx.inputs.vpn_show_all_servers;
                        }
                    }
                });
            });
            server_grid(ui, ctx, &manual);
        });
        ui.add_space(8.0);
    }
}

fn hero_stage(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let active = s.servers.iter().find(|srv| srv.active);
    let running = s.vpn.state == SubState::Running;
    let busy = matches!(s.vpn.state, SubState::Starting | SubState::Stopping);
    // Авто перебирает узлы: красный цвет только когда пробовать больше нечего.
    let switching = s.vpn_switching || s.vpn_searching;
    let reconnecting = s.vpn_reconnecting && !switching;
    // Узел жив, но часть сайтов через него не открывается - не «зелёный».
    let partial = running && s.vpn_partial && !switching;
    let dead = running && !switching && s.proxy_ok == Some(false);
    // Зелёный - только когда пробы подтвердили работу. Пока sing-box жив,
    // но трафик не проверён - жёлтый «Проверяю…».
    let confirmed = running && !switching && s.proxy_ok == Some(true);
    let orb_color = if dead {
        theme::danger()
    } else if confirmed && !partial {
        theme::ok()
    } else if running || busy || switching || reconnecting {
        theme::warn()
    } else {
        theme::text_faint()
    };

    let mut mode_changed = false;
    let mut add_btn_rect: Option<egui::Rect> = None;
    let mut add_clicked = false;
    let mut clipboard_requested = false;
    let hero_parent_clip = ui.clip_rect();
    card_hero(ui, orb_color, running || busy || dead, |ui| {
        let _ = switching;
        ui.horizontal(|ui| {
            if power_orb(
                ui,
                "vpn_power_orb",
                running,
                busy,
                orb_color,
                if s.want_vpn { "Отключить VPN" } else { "Подключить VPN" },
            ) {
                ctx.send(Command::SetVpn(!s.want_vpn));
            }

            ui.add_space(14.0);

            // Зелёный - только когда через VPN открывается всё, что через
            // него ходит. Иначе жёлтый: узел жив, но подходит не полностью.
            let partial = running && s.vpn_partial && !switching;
            let title = if s.servers.is_empty() && !running {
                if s.vpn.detail.contains("Добавьте") || s.vpn.detail.contains("нет серверов") {
                    "Добавьте VPN"
                } else {
                    "Отключено"
                }
            } else if s.vpn_searching {
                "Проверяю серверы…"
            } else if s.vpn_switching {
                "Переключаю сервер…"
            } else if reconnecting {
                "Переподключаю…"
            } else if dead {
                "Не отвечает"
            } else if partial {
                "Открывается не всё"
            } else if confirmed {
                "Подключено"
            } else if running {
                "Проверяю…"
            } else if s.vpn.state == SubState::Stopping {
                "Отключаю…"
            } else if busy {
                // «Запуск…» - только для самого первого старта соединения
                // в этой сессии; переключения и перезапуски - «Переключаю/Переподключаю…».
                if s.vpn_switching {
                    "Переключаю сервер…"
                } else if s.vpn_first_start {
                    "Запуск…"
                } else {
                    "Переподключаю…"
                }
            } else if s.vpn.state == SubState::Paused {
                "На паузе"
            } else {
                "Отключено"
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr_dyn(title).as_ref())
                            .font(theme::semibold(20.0))
                            // Процесс - жёлтым: пересадка на другой узел, запуск.
                            // Надписи цвет не меняют: жёлтым и красным горят
                            // орб, фон и спиннер.
                            .color(theme::text()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !s.subscriptions.is_empty() || !s.servers.is_empty() {
                            let tip = if ctx.inputs.vpn_add_open {
                                ""
                            } else {
                                "Добавить подписку"
                            };
                            let btn_resp = ui.scope(|ui| {
                                add_clicked = round_icon_button_dark(
                                    ui,
                                    Icon::Add,
                                    theme::control_height(),
                                    tip,
                                );
                            });
                            add_btn_rect = Some(btn_resp.response.rect);
                        }
                        if !s.servers.is_empty() {
                            let b = &s.vpn_bench;
                            let shown = if b.total > 0 {
                                (b.done + 1).min(b.total)
                            } else {
                                b.done
                            };
                            let progress = if b.total > 0 {
                                format!("Подбор {}/{}", shown, b.total)
                            } else {
                                "Подбираю".to_string()
                            };
                            if dark_action_button_cancelable(
                                ui,
                                if b.running {
                                    &progress
                                } else {
                                    "Подобрать лучший"
                                },
                                "Отменить",
                                b.running,
                            ) {
                                if b.running {
                                    ctx.send(Command::CancelVpnBenchmark);
                                    ctx.toast("Отменяю подбор сервера…");
                                } else {
                                    ctx.inputs.vpn_show_all_servers = false;
                                    ctx.send(Command::VpnBenchmark);
                                }
                            }
                        }
                    });
                });
                // Сервер, пинг и протокол: показываем только при работающем VPN
                // (когда открываются все нужные сайты) или во время переключения.
                let show_srv_meta = active.is_some()
                    && (switching || reconnecting || (confirmed && !partial));
                let meta_a = ui.ctx().animate_bool_with_time(
                    ui.id().with("vpn_hero_srv"),
                    show_srv_meta,
                    0.30,
                );
                if show_srv_meta && meta_a > 0.01 {
                    let meta_dim = theme::text_dim().linear_multiply(meta_a);
                    let meta_faint = theme::text_faint().linear_multiply(meta_a);
                    let ping_txt = active.and_then(|srv| ping_text_opt(srv.ping_ms));
                    // Две строки компактной высоты: их низ совпадает с низом
                    // заголовка, «подбородка» снизу карточки не остаётся.
                    ui.add_space(0.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.spacing_mut().interact_size.y = 14.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if let Some((pt, pc)) = ping_txt {
                                ui.label(
                                    egui::RichText::new(pt)
                                        .font(theme::medium(12.0))
                                        .color(pc.linear_multiply(meta_a)),
                                );
                            }
                            if let Some(srv) = active {
                                ui.label(
                                    egui::RichText::new(srv.protocol.to_ascii_uppercase())
                                        .font(theme::medium(12.0))
                                        .color(meta_faint),
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if let Some(srv) = active {
                                let (flag_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(20.0, 13.0),
                                    egui::Sense::hover(),
                                );
                                draw_flag_for_name(ui.painter(), flag_rect, &srv.name);
                                ui_server_name(ui, theme::medium(12.0), meta_dim, &srv.name, 24);
                            }
                        });
                    });
                }
            });
        });
    });

    if add_clicked {
        ctx.inputs.vpn_add_open = !ctx.inputs.vpn_add_open;
    }
    if ctx.inputs.vpn_add_open {
        if let Some(anchor) = add_btn_rect {
            if anchor.top() < hero_parent_clip.top() + 4.0
                || anchor.bottom() > hero_parent_clip.bottom()
            {
                ctx.inputs.vpn_add_open = false;
            }
        }
    }

    // Компактное всплывающее окно прямо НАД кнопкой «+» (большая плитка с иконкой сверху
    // и кнопка «Из буфера обмена» под ней).
    let popup_t = ui.ctx().animate_bool_with_time(
        ui.id().with("vpn_add_popup_anim"),
        ctx.inputs.vpn_add_open,
        0.16,
    );
    if popup_t > 0.01 {
        let ease = popup_t * popup_t * (3.0 - 2.0 * popup_t);
        if let Some(anchor) = add_btn_rect {
            let area_resp = egui::Area::new(ui.id().with("vpn_add_popup"))
                .order(egui::Order::Foreground)
                .constrain(false)
                .pivot(egui::Align2::RIGHT_BOTTOM)
                .fixed_pos(egui::pos2(anchor.right(), anchor.top() - 2.0 - 6.0 * ease))
                .show(ui.ctx(), |ui| {
                    ui.multiply_opacity(ease);
                    egui::Frame::new()
                        .fill(theme::bg_raised())
                        .stroke(egui::Stroke::new(1.0_f32, theme::stroke_strong()))
                        .corner_radius(egui::CornerRadius::same(18))
                        .inner_margin(egui::Margin::same(6))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 6],
                            blur: 18,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(120),
                        })
                        .show(ui, |ui| {
                            let (btn_rect, btn_resp) = ui.allocate_exact_size(
                                egui::vec2(164.0, 96.0),
                                egui::Sense::click(),
                            );
                            let hov = btn_resp.hovered();
                            let prs = btn_resp.is_pointer_button_down_on();
                            let (fill, _stroke, fg) = dark_button_colors(hov, prs);
                            ui.painter().rect_filled(
                                btn_rect,
                                egui::CornerRadius::same(14),
                                fill,
                            );
                            draw_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    egui::pos2(btn_rect.center().x, btn_rect.center().y - 14.0),
                                    egui::vec2(28.0, 28.0),
                                ),
                                Icon::Paste,
                                fg,
                            );
                            ui.painter().text(
                                egui::pos2(btn_rect.center().x, btn_rect.center().y + 21.0),
                                egui::Align2::CENTER_CENTER,
                                "Из буфера обмена",
                                theme::medium(12.5),
                                fg,
                            );
                            if btn_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                clipboard_requested = true;
                            }
                        });
                });
            if ctx.inputs.vpn_add_open
                && !add_clicked
                && ui.input(|i| i.pointer.any_pressed())
                && !area_resp.response.rect.contains(
                    ui.input(|i| i.pointer.interact_pos().unwrap_or_default()),
                )
            {
                ctx.inputs.vpn_add_open = false;
            }
        }
    }

    if clipboard_requested {
        import_clipboard(ctx);
        ctx.inputs.vpn_add_open = false;
    }

    ui.add_space(12.0);
    // Три карточки выбора режима - точный дизайн карточек «Обзора».
    let width = ui.available_width();
    let gap = 14.0;
    let card_h = 104.0;
    let card_w = ((width - gap * 2.0) / 3.0).max(160.0);
    let (row_area, _) = ui.allocate_exact_size(egui::vec2(width, card_h), egui::Sense::hover());
    for (idx, (mode, title, detail, icon)) in [
        (
            VpnMode::Split,
            "Раздельный",
            "Только нужные сайты",
            Icon::Bolt,
        ),
        (
            VpnMode::Full,
            "Весь трафик",
            "Весь компьютер через VPN",
            Icon::Globe,
        ),
        (
            VpnMode::ProxyOnly,
            "Локальный прокси",
            "Только настроенные программы",
            Icon::Shield,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = ctx.cfg.vpn.mode == mode;
        let rect = egui::Rect::from_min_size(
            egui::pos2(row_area.left() + idx as f32 * (card_w + gap), row_area.top()),
            egui::vec2(card_w, card_h),
        );
        let spec = OverviewCardSpec {
            id_salt: "vpn_mode",
            active: selected,
            busy: false,
            error: false,
            warn: false,
            state_color: theme::ok(),
            badge_icon: selected.then_some(Icon::Check),
            icon,
            title,
            detail,
            detail_active: selected,
        };
        if draw_overview_card(ui, rect, &spec).clicked() && !selected {
            ctx.cfg.vpn.mode = mode;
            mode_changed = true;
        }
    }

    if mode_changed {
        ctx.save();
        ctx.toast("Режим VPN обновлён");
    }

}

fn server_grid(ui: &mut egui::Ui, ctx: &mut UiCtx, servers: &[&ServerView]) {
    let gap = 8.0;
    let avail = ui.available_width();
    let cols = if avail >= 620.0 { 2 } else { 1 };
    let card_w = if cols == 2 {
        ((avail - gap) * 0.5).max(200.0)
    } else {
        avail
    };

    for row in servers.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for srv in row {
                server_node_card(ui, ctx, srv, card_w);
            }
        });
        ui.add_space(6.0);
    }
}

fn server_node_card(ui: &mut egui::Ui, ctx: &mut UiCtx, server: &ServerView, width: f32) {
    let row_h = 54.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::click());
    let hovered = resp.hovered();

    let bg = if server.active {
        theme::mix(theme::card(), theme::ok(), 0.16)
    } else if hovered {
        theme::overlay(5)
    } else {
        theme::bg_raised()
    };
    let border = if server.active {
        theme::tint(theme::ok(), 165)
    } else if hovered {
        theme::stroke_strong()
    } else {
        theme::stroke()
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(theme::radius_control()),
        bg,
        egui::Stroke::new(if server.active { 1.4_f32 } else { 1.0_f32 }, border),
        egui::StrokeKind::Inside,
    );

    let p = ui.painter();
    let flag_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        egui::vec2(24.0, 16.0),
    );
    draw_flag_for_name(p, flag_rect, &server.name);

    draw_server_name(
        p,
        egui::pos2(rect.left() + 46.0, rect.top() + 11.0),
        theme::medium(13.0),
        if server.active { theme::ok() } else { theme::text_dim() },
        &server.name,
        26,
    );
    let sub_line = match server.bench_note.as_deref() {
        Some(note) => crate::util::clamp_text(&format!("{} · {}", server.host, note), 36),
        None => crate::util::clamp_text(&server.host, 30),
    };
    p.text(
        egui::pos2(rect.left() + 46.0, rect.top() + 30.0),
        egui::Align2::LEFT_TOP,
        sub_line,
        egui::FontId::proportional(10.5),
        theme::text_faint(),
    );

    // Пинг (сверху) и протокол VLESS (строго под пингом) появляются одновременно с анимацией,
    // как только готов пинг или завершён замер; пока идёт обновление/замер - сверху крутится спиннер.
    let ping_loading = (ctx.snap.vpn_ping_busy || ctx.snap.subs_busy) && server.ping_ms.is_none();
    let meta_ready = !ping_loading;
    let meta_t = ui.ctx().animate_bool_with_time(
        ui.id().with(("srv_meta_anim", &server.id)),
        meta_ready,
        0.22,
    );
    let ease = meta_t * meta_t * (3.0 - 2.0 * meta_t);
    let right_x = rect.right() - 14.0;
    let proto = server.protocol.to_ascii_uppercase();
    if ping_loading {
        let spin_rect = egui::Rect::from_center_size(
            egui::pos2(right_x - 6.0, rect.top() + 18.0),
            egui::vec2(12.0, 12.0),
        );
        draw_spinner(p, spin_rect, theme::text_faint(), ui.input(|i| i.time) as f32);
        let proto_galley =
            p.layout_no_wrap(proto.clone(), egui::FontId::proportional(10.5), theme::text_faint());
        p.galley(
            egui::pos2(right_x - proto_galley.size().x, rect.top() + 30.0),
            proto_galley,
            theme::text_faint(),
        );
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    } else if ease > 0.01 {
        let slide_y = (1.0 - ease) * 4.0;
        let proto_col = theme::text_faint().linear_multiply(ease);
        let proto_galley =
            p.layout_no_wrap(proto, egui::FontId::proportional(10.5), proto_col);
        if let Some((ping, ping_col)) = ping_text_opt(server.ping_ms) {
            let col = ping_col.linear_multiply(ease);
            let ping_galley = p.layout_no_wrap(ping, theme::medium(11.5), col);
            p.galley(
                egui::pos2(right_x - ping_galley.size().x, rect.top() + 11.0 + slide_y),
                ping_galley,
                col,
            );
        }
        p.galley(
            egui::pos2(right_x - proto_galley.size().x, rect.top() + 30.0 + slide_y),
            proto_galley,
            proto_col,
        );
    }
    let mut delete_clicked = false;
    if server.subscription_id.is_none() {
        let del_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 78.0, rect.center().y),
            egui::vec2(26.0, 26.0),
        );
        let del_resp = ui.interact(
            del_rect,
            ui.id().with(("del_srv", &server.id)),
            egui::Sense::click(),
        );
        if del_resp.hovered() {
            p.circle_filled(del_rect.center(), 12.0, theme::danger().gamma_multiply(0.15));
        }
        draw_icon(
            p,
            del_rect.shrink(6.0),
            Icon::Delete,
            if del_resp.hovered() { theme::danger() } else { theme::text_faint() },
        );
        if del_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::tr("Удалить сервер"))
            .clicked()
        {
            delete_clicked = true;
            ctx.send(Command::RemoveServer(server.id.clone()));
        }
    }

    let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Some(note) = &server.bench_note {
        resp = resp.on_hover_text(crate::i18n::tr_dyn(&format!("Проверка сервера: {note}")).into_owned());
    }
    if resp.clicked()
        && !delete_clicked
        && !server.active
    {
        ctx.send(Command::SelectServer(Some(server.id.clone())));
    }
}

fn add_card(ui: &mut egui::Ui, ctx: &mut UiCtx, intro: bool) {
    card(ui, |ui| {
        section(
            ui,
            if intro { "Добавить подключение" } else { "Новый сервер или подписка" },
            Some("вставьте ссылку подписки, ключ (vless, hy2, wg, socks5) или .conf"),
        );
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), theme::control_height()),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let width = (ui.available_width() - 108.0).max(160.0);
                let edit = styled_text_edit(
                    ui,
                    &mut ctx.inputs.sub_url,
                    "https://… · vless:// · hy2:// · wg://",
                    width,
                    theme::control_height(),
                );
                let submitted =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ready = !ctx.inputs.sub_url.trim().is_empty();
                if flat_action_button(ui, "Импорт", theme::accent(), ready)
                    || (submitted && ready)
                {
                    import_subscription(ctx);
                }
            },
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if dark_action_button(ui, "Из буфера") {
                import_clipboard(ctx);
            }
            if dark_action_button(ui, "Списком / .conf") {
                ctx.inputs.vpn_link_open = !ctx.inputs.vpn_link_open;
            }
            if !ctx.snap.subscriptions.is_empty() && dark_action_button(ui, "Обновить все") {
                ctx.send(Command::RefreshSubscriptions);
                ctx.toast("Обновляю подписки…");
            }
        });
        if ctx.inputs.vpn_link_open {
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::multiline(&mut ctx.inputs.server_link)
                    .hint_text("Ключи построчно или конфиг WireGuard / AmneziaWG (.conf)")
                    .desired_rows(4)
                    .desired_width(ui.available_width()),
            );
            ui.add_space(4.0);
            let ready = !ctx.inputs.server_link.trim().is_empty();
            ui.horizontal(|ui| {
                if action_button(ui, "Добавить все", theme::accent(), ready) && ready {
                    let batch = std::mem::take(&mut ctx.inputs.server_link);
                    ctx.send(Command::AddBatch(batch));
                    ctx.inputs.vpn_link_open = false;
                    ctx.inputs.vpn_add_open = false;
                    ctx.toast("Импортирую серверы…");
                }
                if ready && action_button(ui, "Очистить", theme::text_dim(), false) {
                    ctx.inputs.server_link.clear();
                }
            });
        }
    });
}

fn routes_tab(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    if ctx.snap.game_active {
        if let Some(exe) = extract_game_exe(&ctx.snap.game_text) {
            let already = ctx
                .snap
                .bypass_processes
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&exe));
            if !already {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::tr_dyn(&format!("Обнаружена игра: {exe}")).into_owned())
                                .font(theme::medium(13.0))
                                .color(theme::warn()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if dark_action_button(ui, "Исключить из VPN") {
                                ctx.send(Command::AddBypassProcess(exe.clone()));
                                ctx.toast(format!("{exe} добавлен в исключения VPN"));
                            }
                        });
                    });
                });
                ui.add_space(10.0);
            }
        }
    }
    split_processes_card(ui, ctx);
    ui.add_space(10.0);
    bypass_processes_card(ui, ctx);
    ui.add_space(10.0);
    split_ips_card(ui, ctx);
    ui.add_space(10.0);
    split_domains_card(ui, ctx);
    ui.add_space(10.0);
    rules_backup_card(ui, ctx);
}

fn extract_game_exe(text: &str) -> Option<String> {
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ':')) {
        if token.to_ascii_lowercase().ends_with(".exe") && token.len() > 4 {
            return Some(token.to_string());
        }
    }
    None
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct RulesExport {
    #[serde(default)]
    split_domains: Vec<String>,
    #[serde(default)]
    split_ips: Vec<String>,
    #[serde(default)]
    split_processes: Vec<String>,
    #[serde(default)]
    bypass_processes: Vec<String>,
    #[serde(default)]
    hostlist_extra: Vec<String>,
    #[serde(default)]
    hostlist_exclude: Vec<String>,
}

fn rules_backup_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card(ui, |ui| {
        section(
            ui,
            "Правила и списки",
            Some("резервная копия доменов, IP и исключений через буфер обмена"),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if dark_action_button(ui, "Экспорт в буфер") {
                let bundle = RulesExport {
                    split_domains: ctx.snap.split_domains.clone(),
                    split_ips: ctx.snap.split_ips.clone(),
                    split_processes: ctx.snap.split_processes.clone(),
                    bypass_processes: ctx.snap.bypass_processes.clone(),
                    hostlist_extra: ctx.snap.hostlist_extra.clone(),
                    hostlist_exclude: ctx.snap.hostlist_exclude.clone(),
                };
                if let Ok(json) = serde_json::to_string_pretty(&bundle) {
                    ui.ctx().copy_text(json);
                    ctx.toast("Правила скопированы в буфер обмена");
                }
            }
            if dark_action_button(ui, "Импорт из буфера") {
                match crate::platform::winapi::clipboard_text() {
                    Some(text) => match serde_json::from_str::<RulesExport>(&text) {
                        Ok(bundle) => {
                            let mut added = 0usize;
                            for d in bundle.split_domains {
                                if !d.trim().is_empty() {
                                    ctx.send(Command::AddSplitDomain(d));
                                    added += 1;
                                }
                            }
                            for ip in bundle.split_ips {
                                if !ip.trim().is_empty() {
                                    ctx.send(Command::AddSplitIp(ip));
                                    added += 1;
                                }
                            }
                            for p in bundle.split_processes {
                                if !p.trim().is_empty() {
                                    ctx.send(Command::AddSplitProcess(p));
                                    added += 1;
                                }
                            }
                            for p in bundle.bypass_processes {
                                if !p.trim().is_empty() {
                                    ctx.send(Command::AddBypassProcess(p));
                                    added += 1;
                                }
                            }
                            let mut dpi_changed = false;
                            for d in bundle.hostlist_extra {
                                if !d.trim().is_empty()
                                    && !ctx.cfg.dpi.hostlist_extra.iter().any(|x| x == &d)
                                {
                                    ctx.cfg.dpi.hostlist_extra.push(d);
                                    dpi_changed = true;
                                    added += 1;
                                }
                            }
                            for d in bundle.hostlist_exclude {
                                if !d.trim().is_empty()
                                    && !ctx.cfg.dpi.hostlist_exclude.iter().any(|x| x == &d)
                                {
                                    ctx.cfg.dpi.hostlist_exclude.push(d);
                                    dpi_changed = true;
                                    added += 1;
                                }
                            }
                            if dpi_changed {
                                ctx.save();
                            }
                            ctx.toast(format!("Импортировано правил: {added}"));
                        }
                        Err(_) => ctx.toast("В буфере не найдена резервная копия правил"),
                    },
                    None => ctx.toast("Буфер обмена пуст или недоступен"),
                }
            }
        });
    });
}

fn settings_tab(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let mut changed = false;

    card(ui, |ui| {
        let tun_label = if s.admin {
            "Системный туннель TUN"
        } else {
            "Системный туннель TUN (нужны права администратора)"
        };
        changed |= switch(ui, &mut ctx.cfg.vpn.use_tun, tun_label).changed();
        ui.add_space(6.0);
        changed |= switch(
            ui,
            &mut ctx.cfg.vpn.auto_ping_on_open,
            "Автоматически проверять пинг при открытии VPN",
        )
        .changed();
        divider(ui);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::tr("Локальный порт прокси"))
                    .size(13.0)
                    .color(theme::text()),
            );
            ui.add_space(10.0);
            // При перетаскивании DragValue меняет значение каждый кадр: сохраняем и
            // перезапускаем sing-box только один раз после отпускания мыши/ввода.
            let port_dirty_id = ui.id().with("vpn_local_port_dirty");
            let mut port_dirty = ui
                .ctx()
                .data_mut(|d| d.get_temp::<bool>(port_dirty_id).unwrap_or(false));
            let resp =
                ui.add(egui::DragValue::new(&mut ctx.cfg.vpn.local_port).range(1024..=65535));
            if resp.changed() {
                if resp.dragged() {
                    port_dirty = true;
                } else {
                    changed = true;
                    port_dirty = false;
                }
            }
            if port_dirty && (resp.drag_stopped() || (!resp.dragged() && !resp.has_focus())) {
                changed = true;
                port_dirty = false;
            }
            ui.ctx().data_mut(|d| d.insert_temp(port_dirty_id, port_dirty));
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (dot_col, status_text) = match s.proxy_ok {
                Some(true) => (theme::ok(), "Туннель работает"),
                Some(false) => (theme::warn(), "Туннель не отвечает"),
                None if s.want_vpn => (theme::text_faint(), "Туннель запускается"),
                None => (theme::text_faint(), "VPN выключен"),
            };
            ui.label(
                egui::RichText::new(crate::i18n::tr("Проверка туннеля"))
                    .size(12.5)
                    .color(theme::text_faint()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(status_text)
                        .font(theme::medium(12.5))
                        .color(dot_col),
                );
                status_dot(ui, dot_col);
            });
        });
    });

    if changed {
        ctx.save();
    }
}

fn bypass_processes_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let items = ctx.snap.bypass_processes.clone();
    if !items.is_empty() && (!ctx.cfg.vpn.use_tun || !ctx.snap.admin) {
        banner(
            ui,
            "Исключения программ работают только в режиме TUN с правами администратора",
            theme::warn(),
        );
        ui.add_space(6.0);
    }
    match split_list_card(
        ui,
        "vpn_bypass_processes",
        "Исключения программ",
        Some("Идут напрямую"),
        "",
        "Список пуст",
        "Убрать исключение",
        &mut ctx.inputs.vpn_bypass_process,
        &items,
    ) {
        SplitListAction::Add(v) => ctx.send(Command::AddBypassProcess(v)),
        SplitListAction::Remove(v) => ctx.send(Command::RemoveBypassProcess(v)),
        SplitListAction::Clear => ctx.send(Command::ClearBypassProcesses),
        SplitListAction::None => {}
    }
}

fn split_domains_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    card(ui, |ui| {
        ui.label(
            egui::RichText::new(crate::i18n::tr("Добавить домен"))
                .font(theme::semibold(15.0))
                .color(theme::text()),
        );
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), theme::control_height()),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let ready = !ctx.inputs.vpn_domain.trim().is_empty();
                let add_clicked = action_button(ui, "Добавить", theme::accent(), ready);
                let input_w = ui.available_width().max(120.0);
                let edit = styled_text_edit(
                    ui,
                    &mut ctx.inputs.vpn_domain,
                    "",
                    input_w,
                    theme::control_height(),
                );
                let submitted =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (add_clicked || submitted) && ready {
                    ctx.send(Command::AddSplitDomain(ctx.inputs.vpn_domain.clone()));
                    ctx.inputs.vpn_domain.clear();
                }
            },
        );
    });
    ui.add_space(10.0);

    let items = ctx.snap.split_domains.clone();
    let categories = super::zapret::group_domains_by_category(&items, &[], false);
    let (remove_domains, clear_clicked) = super::zapret::categorized_domains_card(
        ui,
        "vpn_split",
        "Домены в VPN",
        &mut ctx.inputs.vpn_domain_search,
        &mut ctx.inputs.vpn_expanded_cats,
        categories,
        (!items.is_empty()).then_some("Очистить"),
        "Пока пусто - добавьте домен выше или включите Auto",
    );
    if clear_clicked {
        ctx.inputs.vpn_sync_hold_until =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        ctx.send(Command::ClearSplitDomains);
    } else if !remove_domains.is_empty() {
        ctx.inputs.vpn_sync_hold_until =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        for d in remove_domains {
            ctx.send(Command::RemoveSplitDomain(d));
        }
    }
}

fn split_ips_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let items = ctx.snap.split_ips.clone();
    match split_list_card(
        ui,
        "vpn_split_ips",
        "IP-адреса для VPN",
        None,
        "",
        "Список пуст",
        "Убрать подсеть",
        &mut ctx.inputs.vpn_ip,
        &items,
    ) {
        SplitListAction::Add(v) => ctx.send(Command::AddSplitIp(v)),
        SplitListAction::Remove(v) => ctx.send(Command::RemoveSplitIp(v)),
        SplitListAction::Clear => ctx.send(Command::ClearSplitIps),
        SplitListAction::None => {}
    }
}

fn split_processes_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let items = ctx.snap.split_processes.clone();
    match split_list_card(
        ui,
        "vpn_split_processes",
        "Приложения в VPN",
        None,
        "",
        "Список пуст",
        "Убрать приложение",
        &mut ctx.inputs.vpn_process,
        &items,
    ) {
        SplitListAction::Add(v) => ctx.send(Command::AddSplitProcess(v)),
        SplitListAction::Remove(v) => ctx.send(Command::RemoveSplitProcess(v)),
        SplitListAction::Clear => ctx.send(Command::ClearSplitProcesses),
        SplitListAction::None => {}
    }
}

enum SplitListAction {
    None,
    Add(String),
    Remove(String),
    Clear,
}

#[allow(clippy::too_many_arguments)]
fn split_list_card(
    ui: &mut egui::Ui,
    scroll_id: &str,
    title: &str,
    subtitle: Option<&str>,
    hint: &str,
    empty_text: &str,
    remove_tip: &str,
    input: &mut String,
    items: &[String],
) -> SplitListAction {
    let mut action = SplitListAction::None;
    card(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr_dyn(title).as_ref())
                            .font(theme::semibold(15.0))
                            .color(theme::text()),
                    );
                    if !items.is_empty() {
                        small(ui, format!("{}", items.len()));
                    }
                });
                if let Some(sub) = subtitle {
                    ui.label(
                        egui::RichText::new(sub)
                            .size(12.0)
                            .color(theme::text_faint()),
                    );
                }
            });
            if !items.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    if round_icon_button_danger(ui, Icon::Close, 28.0, "Очистить весь список") {
                        action = SplitListAction::Clear;
                    }
                });
            }
        });
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), theme::control_height()),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let ready = !input.trim().is_empty();
                let add_clicked = action_button(ui, "Добавить", theme::accent(), ready);
                let input_w = ui.available_width().max(120.0);
                let edit = styled_text_edit(ui, input, hint, input_w, theme::control_height());
                let submitted =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (add_clicked || submitted) && ready {
                    action = SplitListAction::Add(input.clone());
                    input.clear();
                }
            },
        );
        ui.add_space(8.0);
        if items.is_empty() {
            small(ui, empty_text);
        } else {
            let full_w = ui.available_width();
            let list_w = (full_w - 18.0).max(160.0);
            let rows = count_tag_chip_rows(ui, list_w, items);
            if rows <= 3 {
                if let Some(removed) = wrap_tag_chips_close(ui, full_w, items, remove_tip) {
                    action = SplitListAction::Remove(removed);
                }
            } else {
                // Минимум 3 полные строки и видимый скроллбар справа без выхода за пределы карточки.
                egui::ScrollArea::vertical()
                    .id_salt(scroll_id)
                    .min_scrolled_height(114.0)
                    .max_height(160.0)
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                    )
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(list_w);
                        if let Some(removed) = wrap_tag_chips_close(ui, list_w, items, remove_tip) {
                            action = SplitListAction::Remove(removed);
                        }
                    });
            }
        }
    });
    action
}

fn looks_like_batch(text: &str) -> bool {
    (text.contains("[Interface]") && text.contains("[Peer]")) || text.contains("://")
}

fn import_subscription(ctx: &mut UiCtx) {
    let raw = ctx.inputs.sub_url.trim().to_string();
    if raw.is_empty() {
        ctx.toast("Вставьте ссылку подписки или ключ");
        return;
    }
    if looks_like_batch(&raw) {
        ctx.send(Command::AddBatch(raw));
        ctx.inputs.sub_url.clear();
        ctx.inputs.vpn_add_open = false;
        ctx.toast("Импортирую подключение…");
    } else {
        ctx.toast("Нужна ссылка подписки, ключ (vless://, hy2://, wg://, socks5://) или .conf");
    }
}

fn import_clipboard(ctx: &mut UiCtx) {
    let Some(text) = crate::platform::winapi::clipboard_text() else {
        ctx.toast("Буфер обмена пуст или недоступен");
        return;
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        ctx.toast("Буфер обмена пуст");
        return;
    }
    if looks_like_batch(&text) {
        ctx.send(Command::AddBatch(text));
        ctx.inputs.vpn_add_open = false;
        ctx.toast("Импортирую данные из буфера…");
    } else {
        ctx.inputs.sub_url = text;
        ctx.toast("В буфере не ссылка - текст вставлен в поле");
    }
}

fn banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    card_tinted(ui, color, 0.08, |ui| {
        ui.label(egui::RichText::new(text).size(12.5).color(color));
    });
}

fn expiry_text(unix: i64) -> String {
    if unix <= 0 {
        return String::new();
    }
    let date = chrono::DateTime::from_timestamp(unix, 0)
        .map(|t| t.with_timezone(&chrono::Local).format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "-".to_string());
    if unix <= now_unix() {
        format!("истекла {date}")
    } else {
        format!("до {date}")
    }
}
