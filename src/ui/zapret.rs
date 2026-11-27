//! Zapret: встроенный обход DPI — профили, свои домены и служебные параметры.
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
    screen_header(
        ui,
        "ОБХОД DPI",
        "Zapret",
        "Профили обхода и списки доменов",
        |_ui| {},
    );
    ui.add_space(10.0);
    let mut tab = ctx.inputs.zapret_tab;
    ui.horizontal(|ui| {
        tabs(ui, &mut tab, &["Профили", "Домены", "ИИ", "Настройка"]);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let busy = matches!(s.dpi.state, SubState::Starting | SubState::Stopping);
            if power_button_state(ui, s.want_dpi, busy) {
                ctx.send(Command::SetDpi(!s.want_dpi));
            }
        });
    });
    ctx.inputs.zapret_tab = tab;

    ui.add_space(10.0);
    if s.dpi.state == SubState::Error {
        banner(ui, &s.dpi.detail, theme::danger());
        ui.add_space(8.0);
    }
    ui.add_space(2.0);

    let mut dirty = false;
    let mut bench = false;
    match tab {
        0 => profiles(ui, ctx, &mut dirty, &mut bench),
        1 => domains(ui, ctx, &mut dirty),
        2 => ai_card(ui, ctx, &mut dirty),
        _ => settings(ui, ctx),
    }

    if bench {
        ctx.send(Command::Benchmark);
    }
    if dirty {
        ctx.save();
        ctx.toast("Zapret: настройки сохранены");
    }
}

/// Профили: автоподбор, ручной выбор и бенчмарк.
fn profiles(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool, bench: &mut bool) {
    let s = ctx.snap;
    let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(
            ui,
            "Профиль обхода",
            Some("как в Zapret: Авто, Основная, Alt 1, Alt 2 и другие"),
        );

        let auto = cfg.dpi.auto_strategy;
        let current = cfg
            .dpi
            .strategy
            .clone()
            .unwrap_or_else(|| dpi_native::default_profile_id().to_string());
        let current_name = if auto {
            "Автоматически".to_string()
        } else {
            dpi_native::profile(&current)
                .map(|p| p.name)
                .unwrap_or("Основная")
                .to_string()
        };

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Профиль")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            egui::ComboBox::from_id_salt("dpi_profile")
                .selected_text(current_name)
                .width(280.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(auto, "Автоматически (подбирать самому)")
                        .clicked()
                    {
                        cfg.dpi.auto_strategy = true;
                        *dirty = true;
                    }
                    for profile in dpi_native::PROFILES {
                        if ui
                            .selectable_label(!auto && current == profile.id, profile.name)
                            .on_hover_text(profile.hint)
                            .clicked()
                        {
                            cfg.dpi.auto_strategy = false;
                            cfg.dpi.strategy = Some(profile.id.to_string());
                            *dirty = true;
                        }
                    }
                });
        });
        if auto {
            small(
                ui,
                "Auto перебирает профили на этой сети и запоминает рабочий.",
            );
        } else if let Some(profile) = dpi_native::profile(&current) {
            small(ui, profile.hint);
        }
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        section(
            ui,
            "Подбор профиля",
            Some("короткий бенчмарк перебирает профили на текущей сети"),
        );
        ui.horizontal(|ui| {
            if s.bench.running {
                let progress = if s.bench.total > 0 {
                    format!("подбор профиля: {}/{}", s.bench.done, s.bench.total)
                } else {
                    "подбор профиля…".to_string()
                };
                small(ui, progress);
            } else if action_button(ui, "Подобрать профиль", theme::accent(), false) {
                *bench = true;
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
        small(
            ui,
            "Пока идёт подбор, обход снимается на несколько секунд — это нормально.",
        );
    });
}

/// Домены: свои исключения плюс понятный список того, что обходится само.
/// Обход ИИ-сервисов: DPI-домены и закрепление IP в hosts, как в RUnlock.
fn ai_card(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let s = ctx.snap;
    let admin = s.admin;
    let busy = s.ai_busy;
    let pinned = s.ai_pinned;
    let error = s.ai_error.clone();
    let updated = s
        .ai_updated
        .as_deref()
        .and_then(|t| t.get(11..16))
        .map(|t| t.to_string());
    let services: Vec<(&'static str, crate::core::health::HealthLevel)> =
        crate::core::targets::services()
            .into_iter()
            .filter(|svc| svc.group == crate::core::targets::Group::Ai)
            .map(|svc| {
                let level = s
                    .services
                    .iter()
                    .find(|h| h.id == svc.id)
                    .map(|h| h.level)
                    .unwrap_or(crate::core::health::HealthLevel::Unknown);
                (svc.title, level)
            })
            .collect();

    let servers_empty = s.servers.is_empty();
    let want_vpn = s.want_vpn;
    let mut set_hosts: Option<bool> = None;
    let mut refresh = false;
    let mut admin_needed = false;
    let mut enable_dpi = false;
    let mut enable_vpn = false;
    {
        let cfg = &mut *ctx.cfg;
        card(ui, |ui| {
            section(
                ui,
                "Обход ИИ-сервисов",
                Some("ChatGPT, Gemini, Grok, Claude, Copilot — как в RUnlock, но на ПК"),
            );
            let mut bypass = cfg.dpi.ai_bypass;
            if switch(ui, &mut bypass, "Обходить через Zapret (DPI)").changed() {
                cfg.dpi.ai_bypass = bypass;
                *dirty = true;
                // Обход ИИ — это тот же Zapret: если он выключен, включаем,
                // иначе галочка ничего не делает.
                if bypass {
                    if !ctx.snap.want_dpi {
                        enable_dpi = true;
                    }
                    // Провайдер подменяет DNS сильнее, чем режет TLS: без
                    // закрепления адресов обход бесполезен, поэтому включаем
                    // его вместе с основной галочкой.
                    if admin && !cfg.dpi.ai_hosts {
                        cfg.dpi.ai_hosts = true;
                        set_hosts = Some(true);
                    }
                }
            }
            small(
                ui,
                "Домены ИИ входят в hostlist Zapret. Если провайдер подменяет DNS, \
                 включите закрепление IP: адреса берутся через DoH, а не у провайдера. \
                 При включённом VPN эти же домены идут через него.",
            );
            ui.add_space(6.0);
            let mut hosts = cfg.dpi.ai_hosts;
            if switch(ui, &mut hosts, "Закрепить IP в системном hosts").changed() {
                if hosts && !admin {
                    admin_needed = true;
                } else {
                    cfg.dpi.ai_hosts = hosts;
                    set_hosts = Some(hosts);
                }
            }
            small(
                ui,
                "Исходный hosts один раз сохраняется в hosts.blokirovka.bak. \
                 Наш блок помечен комментариями и удаляется выключением.",
            );

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if busy {
                    small(ui, "обновляю IP через DoH…");
                } else if let Some(err) = &error {
                    ui.label(
                        egui::RichText::new(format!("hosts: {err}"))
                            .size(11.5)
                            .color(theme::danger()),
                    );
                } else if pinned > 0 {
                    let when = updated
                        .as_deref()
                        .map(|t| format!(" · обновлено {t}"))
                        .unwrap_or_default();
                    small(ui, format!("закреплено {} доменов{when}", pinned));
                } else {
                    small(ui, "IP не закреплены — используется обычный DNS");
                }
                if cfg.dpi.ai_hosts && admin {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, "Обновить IP", theme::accent(), false) {
                            refresh = true;
                        }
                    });
                }
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (title, level) in &services {
                    pill(ui, *title, health_color(*level));
                }
            });

            // ChatGPT и Gemini часто блокируют по IP, а не по SNI: обход DPI
            // тут бессилен, помогает только VPN. Говорим это прямо, чтобы
            // человек не искал причину в галочках.
            let failing = services
                .iter()
                .any(|(_, level)| *level == crate::core::health::HealthLevel::Down);
            if failing {
                ui.add_space(6.0);
                if servers_empty {
                    ui.label(
                        egui::RichText::new(
                            "Сервис не открывается: похоже на блокировку по IP. \
                             Добавьте VPN-подписку — без неё обойти не получится.",
                        )
                        .size(11.5)
                        .color(theme::warn()),
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(
                                "Обход DPI не помог — надёжнее направить эти домены через VPN.",
                            )
                            .size(11.5)
                            .color(theme::warn()),
                        );
                        if !want_vpn && action_button(ui, "Включить VPN", theme::accent(), false) {
                            enable_vpn = true;
                        }
                    });
                }
            }
        });
    }
    if let Some(enabled) = set_hosts {
        ctx.send(Command::SetAiHosts(enabled));
    }
    if enable_dpi {
        ctx.send(Command::SetDpi(true));
        ctx.toast("Включаю Zapret для доменов ИИ");
    }
    if enable_vpn {
        ctx.send(Command::SetVpn(true));
        ctx.toast("Включаю VPN для доменов ИИ");
    }
    if refresh {
        ctx.send(Command::RefreshAiHosts);
    }
    if admin_needed {
        ctx.toast("Нужны права администратора — перезапустите приложение с правами");
    }
}

fn domains(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let cfg = &mut *ctx.cfg;
    let excluded = cfg.dpi.hostlist_exclude.clone();
    let is_excluded = |domain: &str| excluded.iter().any(|d| d == domain);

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
                    cfg.dpi.hostlist_exclude.retain(|d| d != &domain);
                    cfg.dpi.hostlist_extra.push(domain);
                    ctx.inputs.zapret_domain.clear();
                    *dirty = true;
                }
            }
        });
        ui.add_space(4.0);
        if cfg.dpi.hostlist_extra.is_empty() {
            dim(ui, "Список пуст — добавьте домен выше");
        } else {
            let mut remove = None;
            egui::ScrollArea::vertical()
                .id_salt("zapret_domains")
                .max_height(180.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for domain in &cfg.dpi.hostlist_extra {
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
                                        remove = Some(domain.clone());
                                    }
                                },
                            );
                        });
                    }
                });
            if let Some(domain) = remove {
                cfg.dpi.hostlist_extra.retain(|d| d != &domain);
                *dirty = true;
            }
        }
    });
    ui.add_space(10.0);

    let services = crate::core::targets::services();
    let ai_on = cfg.dpi.ai_bypass;
    let mut hide = None;

    card(ui, |ui| {
        section(
            ui,
            "Автоматически",
            Some("уберите лишнее — домен не попадёт в обход"),
        );
        let mut visible_total = 0usize;
        let mut visible_services = 0usize;
        egui::ScrollArea::vertical()
            .id_salt("zapret_auto_domains")
            .max_height(260.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for service in &services {
                    if !ai_on && service.group == crate::core::targets::Group::Ai {
                        continue;
                    }
                    let visible: Vec<&str> = service
                        .domains
                        .iter()
                        .copied()
                        .filter(|d| !is_excluded(d))
                        .filter(|d| d.parse::<std::net::IpAddr>().is_err())
                        .collect();
                    if visible.is_empty() {
                        continue;
                    }
                    visible_services += 1;
                    visible_total += visible.len();
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(service.title)
                            .font(theme::semibold(12.5))
                            .color(theme::text()),
                    );
                    for domain in visible {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(domain)
                                    .size(12.0)
                                    .color(theme::text_dim()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(ui, Icon::Delete, 24.0, "Убрать из обхода") {
                                        hide = Some(domain.to_string());
                                    }
                                },
                            );
                        });
                    }
                }
            });
        if visible_total == 0 {
            dim(ui, "Все авто-домены скрыты — верните нужные ниже");
        } else {
            small(
                ui,
                format!(
                    "{visible_services} сервисов, {visible_total} доменов — профиль применяет обход к ним сразу."
                ),
            );
        }
    });
    if let Some(domain) = hide {
        if !cfg.dpi.hostlist_exclude.contains(&domain) {
            cfg.dpi.hostlist_exclude.push(domain);
            *dirty = true;
        }
    }

    if !cfg.dpi.hostlist_exclude.is_empty() {
        ui.add_space(10.0);
        let mut restore = None;
        let mut restore_all = false;
        card(ui, |ui| {
            section(ui, "Скрытые домены", Some("не попадают в обход"));
            for domain in &cfg.dpi.hostlist_exclude {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(domain)
                            .size(12.0)
                            .color(theme::text_faint()),
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if icon_button(ui, Icon::Add, 24.0, "Вернуть в обход") {
                                restore = Some(domain.clone());
                            }
                        },
                    );
                });
            }
            ui.add_space(4.0);
            if action_button(ui, "Вернуть все", theme::accent(), false) {
                restore_all = true;
            }
        });
        if let Some(domain) = restore {
            cfg.dpi.hostlist_exclude.retain(|d| d != &domain);
            *dirty = true;
        }
        if restore_all {
            cfg.dpi.hostlist_exclude.clear();
            *dirty = true;
        }
    }
}

/// Настройка: профиль обхода, автоподбор и проверка. Всё здесь реально
/// влияет на движок — декоративных переключателей нет.
fn settings(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let mut dirty = false;
    let mut bench = false;

    {
        let cfg = &mut *ctx.cfg;
        card(ui, |ui| {
            section(
                ui,
                "Профиль обхода",
                Some("какой набор техник применяется к трафику"),
            );
            if switch(ui, &mut cfg.dpi.auto_strategy, "Подбирать автоматически").changed() {
                dirty = true;
            }
            if !cfg.dpi.auto_strategy {
                let current = cfg
                    .dpi
                    .strategy
                    .clone()
                    .unwrap_or_else(|| dpi_native::default_profile_id().to_string());
                let mut selected = current.clone();
                egui::ComboBox::from_id_salt("dpi_profile")
                    .selected_text(
                        dpi_native::profile(&current)
                            .map(|p| p.name)
                            .unwrap_or(current.as_str()),
                    )
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for p in dpi_native::PROFILES {
                            if ui
                                .selectable_label(selected == p.id, format!("{} — {}", p.name, p.hint))
                                .clicked()
                            {
                                selected = p.id.to_string();
                            }
                        }
                    });
                if selected != current {
                    cfg.dpi.strategy = Some(selected);
                    dirty = true;
                }
                small(ui, "Смена профиля перезапускает обход.");
            }
            ui.add_space(6.0);
            if action_button(ui, "Подобрать профиль", theme::accent(), false) {
                bench = true;
            }
            if s.bench.running {
                spinner(ui, 14.0, theme::accent());
            }
        });
    }
    if dirty {
        ctx.save();
        ctx.toast("Zapret: профиль сохранён");
    }
    if bench {
        ctx.send(Command::Benchmark);
    }
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Движок", Some("работает внутри приложения"));
        kv(ui, "Драйвер", "WinDivert (встроен)", theme::text());
        kv(ui, "Профилей", "3", theme::text());
        kv(ui, "Сеть", &s.network, theme::text());
        kv(ui, "Состояние", s.dpi.state.label(), subsystem_color(&s.dpi));
        if let Some(id) = &s.strategy {
            let name = dpi_native::profile(id).map(|p| p.name).unwrap_or(id.as_str());
            kv(ui, "Профиль", name, theme::text_dim());
        }
        if !s.dpi.detail.is_empty() && s.dpi.detail != s.dpi.state.label() {
            ui.add_space(4.0);
            small(ui, &s.dpi.detail);
        }
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Проверка", Some("пробы сервисов идут в фоне, интерфейс не блокируется"));
        ui.horizontal(|ui| {
            if action_button_busy(ui, "Проверить сейчас", theme::accent(), false, s.probing) {
                ctx.send(Command::ProbeNow);
            }
            if !s.probing {
                if let Some(secs) = s.last_probe_secs {
                    small(ui, format!("последняя проверка: {secs} с назад"));
                }
            }
        });
        small(
            ui,
            "Если сервис не открывается, Auto сначала пробует другой профиль, потом VPN.",
        );
    });
}

fn banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::new()
        .fill(theme::tint(color, 24))
        .stroke(egui::Stroke::new(1.0_f32, theme::tint(color, 85)))
        .corner_radius(egui::CornerRadius::same(theme::radius_card()))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).color(color));
        });
    ui.add_space(8.0);
}
