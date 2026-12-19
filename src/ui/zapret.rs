//! Zapret: экран в стиле Happ с крупной кнопкой подключения, профилями Flowseal
//! и категориями доменов без лишнего шума.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::components::dpi_native;
use crate::core::config::{GameFilter, IpsetMode};
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let subtitle = format!(
        "Ошибок: {}    Трафик: {}",
        s.stats.zapret_errors,
        crate::util::format_bytes(s.stats.zapret_traffic)
    );
    screen_header(ui, "", "Zapret", &subtitle, |_ui| {});
    ui.add_space(14.0);

    let mut tab = ctx.inputs.zapret_tab.min(2);
    tabs(ui, &mut tab, &["Обход", "Домены", "Настройки"]);
    ctx.inputs.zapret_tab = tab;

    ui.add_space(10.0);
    if s.dpi.state == SubState::Error {
        banner(ui, &s.dpi.detail, theme::danger());
        ui.add_space(8.0);
    }

    // Обновление пакета Flowseal: плашка с кнопкой «Обновить».
    if let Some(version) = s.zapret_update.clone() {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::tr_dyn(&format!("Доступно обновление Zapret (Flowseal) {version}")).into_owned())
                        .font(theme::semibold(14.0))
                        .color(theme::text()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if action_button(ui, "Обновить", theme::accent(), true) {
                        ctx.send(Command::UpdateZapret);
                        ctx.toast("Обновляю Zapret…");
                    }
                });
            });
        });
        ui.add_space(10.0);
    }

    let mut dirty = false;
    let mut bench_action: Option<bool> = None;
    let tab_snap = tab;
    tab_transition(ui, "zapret_tabs", tab_snap, |ui| match tab_snap {
        1 => domains_tab(ui, ctx, &mut dirty),
        2 => settings_tab(ui, ctx, &mut dirty),
        _ => bypass_tab(ui, ctx, &mut dirty, &mut bench_action),
    });

    match bench_action {
        Some(true) => {
            ctx.inputs.zapret_show_all_profiles = false;
            ctx.send(Command::Benchmark);
        }
        Some(false) => {
            ctx.send(Command::CancelBenchmark);
            ctx.toast("Отменяю подбор профиля…");
        }
        None => {}
    }
    if dirty {
        ctx.inputs.dpi_sync_hold_until =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        ctx.save();
        ctx.toast("Zapret: настройки сохранены");
    }
}

fn bypass_tab(
    ui: &mut egui::Ui,
    ctx: &mut UiCtx,
    dirty: &mut bool,
    bench_action: &mut Option<bool>,
) {
    hero_stage(ui, ctx, bench_action);
    ui.add_space(12.0);

    let s = ctx.snap;
    let cfg = &mut *ctx.cfg;
    let all_profiles: Vec<(String, String)> = if !s.dpi_profiles.is_empty() {
        s.dpi_profiles.clone()
    } else {
        dpi_native::PROFILES
            .iter()
            .map(|p| (p.id.to_string(), p.name.to_string()))
            .collect()
    };
    let current_id = s
        .strategy
        .clone()
        .or_else(|| cfg.dpi.strategy.clone())
        .or_else(|| all_profiles.first().map(|(id, _)| id.clone()))
        .unwrap_or_else(|| dpi_native::default_profile_id().to_string());

    // Профили обхода ровной сеткой: первым идёт активный профиль, далее
    // рабочие в порядке рейтинга работоспособности, затем остальные.
    card(ui, |ui| {
        let working_ids = s.bench.working.as_ref().filter(|w| !w.is_empty());
        let mut ordered_profiles: Vec<(String, String)> = if let Some(working) = working_ids {
            if ctx.inputs.zapret_show_all_profiles {
                let mut list: Vec<(String, String)> = Vec::with_capacity(all_profiles.len());
                if let Some(cur) = all_profiles.iter().find(|(id, _)| *id == current_id) {
                    list.push(cur.clone());
                }
                for wid in working {
                    if let Some(p) = all_profiles.iter().find(|(id, _)| id == wid) {
                        if !list.iter().any(|(x, _)| x == &p.0) {
                            list.push(p.clone());
                        }
                    }
                }
                for p in &all_profiles {
                    if !list.iter().any(|(x, _)| x == &p.0) {
                        list.push(p.clone());
                    }
                }
                list
            } else {
                let mut list: Vec<(String, String)> = Vec::new();
                if let Some(cur) = all_profiles.iter().find(|(id, _)| *id == current_id) {
                    list.push(cur.clone());
                }
                for wid in working {
                    if let Some(p) = all_profiles.iter().find(|(id, _)| id == wid) {
                        if !list.iter().any(|(x, _)| x == &p.0) {
                            list.push(p.clone());
                        }
                    }
                }
                if list.is_empty() {
                    all_profiles.clone()
                } else {
                    list
                }
            }
        } else {
            let mut list: Vec<(String, String)> = Vec::with_capacity(all_profiles.len());
            if let Some(cur) = all_profiles.iter().find(|(id, _)| *id == current_id) {
                list.push(cur.clone());
            }
            for p in &all_profiles {
                if !list.iter().any(|(x, _)| x == &p.0) {
                    list.push(p.clone());
                }
            }
            list
        };
        let visible_profiles = std::mem::take(&mut ordered_profiles);
        let hidden_count = all_profiles
            .len()
            .saturating_sub(visible_profiles.len());

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::tr("Профили"))
                    .font(theme::semibold(15.0))
                    .color(theme::text()),
            );
            if working_ids.is_some() && !ctx.inputs.zapret_show_all_profiles && hidden_count > 0 {
                small(ui, format!("рабочих: {}", visible_profiles.len()));
            }
            if hidden_count > 0 || (working_ids.is_some() && ctx.inputs.zapret_show_all_profiles) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_label = if ctx.inputs.zapret_show_all_profiles {
                        "Показать рабочие".to_string()
                    } else {
                        "Показать все".to_string()
                    };
                    if dark_action_button(ui, &toggle_label) {
                        ctx.inputs.zapret_show_all_profiles = !ctx.inputs.zapret_show_all_profiles;
                    }
                });
            }
        });
        ui.add_space(8.0);
        let gap = 8.0;
        // Полные имена Flowseal («general (FAKE TLS AUTO ALT)») длинные -
        // тогда три колонки, чтобы имя влезало целиком.
        let longest = visible_profiles
            .iter()
            .map(|(_, n)| n.len())
            .max()
            .unwrap_or(0);
        let cols = if longest > 14 { 3usize } else { 4usize };
        let avail = ui.available_width();
        let btn_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).max(110.0);
        let btn_h = 38.0;

        let mut items: Vec<(String, Option<String>)> =
            Vec::with_capacity(visible_profiles.len() + 1);
        items.push(("Авто".to_string(), None));
        for (pid, pname) in visible_profiles {
            items.push((pname, Some(pid)));
        }

        for row in items.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (name, pid_opt) in row {
                    let selected = match pid_opt {
                        None => cfg.dpi.auto_strategy,
                        Some(pid) => current_id == *pid,
                    };
                    // Единое выделение: заливка при наведении, как у
                    // карточек в Обзоре, без собственной рамки egui-кнопки.
                    let fg = if selected { theme::ok() } else { theme::text_dim() };
                    let hovered_now;
                    let fill;
                    let galley = ui.painter().layout_no_wrap(
                        crate::i18n::tr_dyn(name.as_str()).into_owned(),
                        theme::medium(12.5),
                        fg,
                    );
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(btn_w, btn_h),
                        egui::Sense::click(),
                    );
                    {
                        let hovered = resp.hovered();
                        hovered_now = hovered;
                        fill = if selected {
                            theme::mix(theme::card(), theme::ok(), if hovered { 0.20 } else { 0.16 })
                        } else if hovered {
                            theme::card_hover()
                        } else {
                            theme::overlay(4)
                        };
                        let stroke = if selected {
                            egui::Stroke::new(1.0_f32, theme::ok().gamma_multiply(0.55))
                        } else {
                            egui::Stroke::NONE
                        };
                        ui.painter().rect(
                            rect,
                            egui::CornerRadius::same(theme::radius_control()),
                            fill,
                            stroke,
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().galley(
                            rect.center() - galley.size() * 0.5,
                            galley,
                            fg,
                        );
                    }
                    let _ = hovered_now;
                    if resp.clicked() {
                        match pid_opt {
                            None => {
                                if !cfg.dpi.auto_strategy {
                                    cfg.dpi.auto_strategy = true;
                                    *dirty = true;
                                }
                            }
                            Some(pid) => {
                                if cfg.dpi.auto_strategy || current_id != *pid {
                                    cfg.dpi.auto_strategy = false;
                                    cfg.dpi.strategy = Some(pid.clone());
                                    *dirty = true;
                                }
                            }
                        }
                    }
                }
            });
            ui.add_space(6.0);
        }
        if !s.bench.running {
            if let Some(best) = &s.bench.best {
                let name = all_profiles
                    .iter()
                    .find(|(id, _)| id == best)
                    .map(|(_, n)| n.as_str())
                    .unwrap_or(best.as_str());
                ui.add_space(4.0);
                small(ui, format!("Лучший: {name}"));
            }
        }
    });
}

/// Карточка подключения Zapret: кнопка питания, «Подключено» с градиентом и активный профиль.
fn hero_stage(ui: &mut egui::Ui, ctx: &mut UiCtx, bench_action: &mut Option<bool>) {
    let s = ctx.snap;
    let verified = s.dpi_verified == Some(true);
    let running = s.dpi.state == SubState::Running && verified;
    let busy = matches!(s.dpi.state, SubState::Starting | SubState::Stopping)
        || (s.dpi.state == SubState::Running && s.dpi_verified.is_none());
    let orb_color = if running {
        theme::ok()
    } else if busy {
        theme::warn()
    } else if s.dpi.state == SubState::Error {
        theme::danger()
    } else {
        theme::text_faint()
    };

    let current_id = s
        .strategy
        .clone()
        .or_else(|| ctx.cfg.dpi.strategy.clone())
        .unwrap_or_else(|| dpi_native::default_profile_id().to_string());
    let current_name = s
        .dpi_profiles
        .iter()
        .find(|(id, _)| *id == current_id)
        .map(|(_, name)| name.clone())
        .or_else(|| dpi_native::profile(&current_id).map(|p| p.name.to_string()))
        .unwrap_or_else(|| "Alt11".to_string());

    card_hero(ui, orb_color, running || busy, |ui| {
        ui.horizontal(|ui| {
            if power_orb(
                ui,
                "zapret_power_orb",
                running,
                busy,
                orb_color,
                if s.want_dpi { "Отключить Zapret" } else { "Включить Zapret" },
            ) {
                ctx.send(Command::SetDpi(!s.want_dpi));
            }

            ui.add_space(14.0);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let title = if running {
                    "Подключено"
                } else if s.dpi.state == SubState::Running && s.dpi_verified == Some(false) {
                    "Цели не открываются"
                } else if s.dpi.state == SubState::Running {
                    "Проверяю…"
                } else if s.dpi.state == SubState::Starting {
                    "Подключаю…"
                } else if s.dpi.state == SubState::Stopping {
                    "Отключаю…"
                } else if s.dpi.state == SubState::Paused {
                    "На паузе"
                } else if s.dpi.state == SubState::Error {
                    "Ошибка запуска"
                } else {
                    "Отключено"
                };
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr(title))
                            .font(theme::semibold(20.0))
                            .color(theme::text()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let shown = if s.bench.running {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(50));
                            let anim = ui.ctx().animate_value_with_time(
                                ui.id().with("bench_counter"),
                                s.bench.done as f32,
                                0.45,
                            );
                            (anim.ceil() as usize).min(s.bench.done.max(1))
                        } else {
                            s.bench.done
                        };
                        let progress = if s.bench.total > 0 {
                            format!("Подбор {}/{}", shown, s.bench.total)
                        } else {
                            "Подбираю".to_string()
                        };
                        if dark_action_button_cancelable(
                            ui,
                            if s.bench.running {
                                &progress
                            } else {
                                "Подобрать лучший"
                            },
                            "Отменить",
                            s.bench.running,
                        ) {
                            *bench_action = Some(!s.bench.running);
                        }
                    });
                });

                // Активный профиль прямо под статусом «Подключено» (или прогресс подбора).
                ui.add_space(-2.0);
                // Щит и имя профиля: только когда Zapret жив (или идёт
                // подбор). Выключено - ни иконки, ни строки.
                let meta_a = ui.ctx().animate_bool_with_time(
                    ui.id().with("zapret_hero_profile"),
                    running || busy || s.bench.running,
                    0.30,
                );
                if meta_a > 0.01 {
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                    draw_icon(ui.painter(), icon_rect, Icon::Shield, orb_color);
                    let subtitle = if s.bench.running && !s.bench.message.is_empty() {
                        s.bench.message.clone()
                    } else {
                        current_name
                    };
                    ui.label(
                        egui::RichText::new(subtitle)
                            .font(theme::medium(13.5))
                            .color(theme::text_dim().linear_multiply(meta_a)),
                    );
                });
                }
            });
        });
    });
}

fn domains_tab(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let cfg = &mut *ctx.cfg;

    // 1. Добавление домена в Zapret.
    card(ui, |ui| {
        section(
            ui,
            "Добавить домен",
            Some("несколько через пробел или запятую"),
        );
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), theme::control_height()),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let ready = !ctx.inputs.zapret_domain.trim().is_empty();
                let add_clicked = action_button(ui, "Добавить", theme::accent(), ready);
                let width = ui.available_width().max(120.0);
                let edit = styled_text_edit(
                    ui,
                    &mut ctx.inputs.zapret_domain,
                    "",
                    width,
                    theme::control_height(),
                );
                let submitted = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (add_clicked || submitted) && ready {
                    let mut added_any = false;
                    for part in ctx.inputs.zapret_domain.split([',', ';', ' ']) {
                        let domain = part
                            .trim()
                            .trim_start_matches("*.")
                            .trim_start_matches('.')
                            .to_ascii_lowercase();
                        if domain.contains('.') && !cfg.dpi.hostlist_extra.contains(&domain) {
                            cfg.dpi.hostlist_exclude.retain(|d| d != &domain);
                            cfg.dpi.hostlist_extra.push(domain);
                            added_any = true;
                        }
                    }
                    if added_any {
                        ctx.inputs.zapret_domain.clear();
                        *dirty = true;
                    }
                }
            },
        );
    });
    ui.add_space(10.0);

    // 2. Единый блок «Домены»: общий список без разделения на «свои» и
    //    остальные; ниже категории (справа крестик удаления всей категории),
    //    под ними - домены без запятых с крестиком на каждый домен.
    let services = crate::core::targets::services();
    let categories = group_domains_by_category(
        &cfg.dpi.hostlist_extra,
        &cfg.dpi.hostlist_exclude,
        true,
    );
    let has_hidden = !cfg.dpi.hostlist_exclude.is_empty();
    let (remove_domains, restore_hidden) = categorized_domains_card(
        ui,
        "zapret",
        "Домены",
        &mut ctx.inputs.zapret_domain_search,
        &mut ctx.inputs.zapret_expanded_cats,
        categories,
        has_hidden.then_some("По умолчанию"),
        "Список доменов пуст - добавьте домен выше или восстановите стандартные.",
    );

    if restore_hidden {
        cfg.dpi.hostlist_exclude.clear();
        *dirty = true;
    }
    let mut removed = 0usize;
    for d in remove_domains {
        let had_extra = cfg.dpi.hostlist_extra.iter().any(|x| x == &d);
        if had_extra {
            cfg.dpi.hostlist_extra.retain(|x| x != &d);
            *dirty = true;
            removed += 1;
        }
        let in_catalog = services.iter().any(|s| s.domains.iter().any(|b| *b == d));
        if in_catalog && !cfg.dpi.hostlist_exclude.contains(&d) {
            cfg.dpi.hostlist_exclude.push(d);
            *dirty = true;
            if !had_extra {
                removed += 1;
            }
        }
    }
    if removed > 0 {
        ctx.toast(format!("Убрано из обхода: {removed}"));
    }
}

fn settings_tab(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let cfg = &mut *ctx.cfg;
    // Названия и статусы повторяют меню service.bat Flowseal
    // (SETTINGS: Game Filter / IPSet Filter / YouTube WS).
    let flowseal_engine = ctx
        .snap
        .dpi_engine
        .as_deref()
        .map(|e| e.starts_with("Flowseal"))
        .unwrap_or(false);

    // 1. Game Filter (расширенные TCP/UDP порты для игр и лаунчеров).
    card(ui, |ui| {
        let status = match cfg.dpi.game_filter {
            GameFilter::Off => "выключен",
            GameFilter::Tcp => "включен (TCP)",
            GameFilter::Udp => "включен (UDP)",
            GameFilter::Both => "включен (TCP и UDP)",
        };
        section(ui, "Game Filter", Some(status));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for (mode, label) in [
                (GameFilter::Off, "Выкл"),
                (GameFilter::Tcp, "Только TCP"),
                (GameFilter::Udp, "Только UDP"),
                (GameFilter::Both, "TCP и UDP"),
            ] {
                let selected = cfg.dpi.game_filter == mode;
                if option_button(ui, selected, label, 108.0).clicked() && !selected {
                    cfg.dpi.game_filter = mode;
                    *dirty = true;
                }
            }
        });
        ui.add_space(6.0);
        let hint = match cfg.dpi.game_filter {
            GameFilter::Off => "Перехватываются только стандартные порты веб-трафика и голоса Discord.",
            GameFilter::Tcp => "Дополнительно обходятся игровые и лаунчерные TCP-порты 1024–65535.",
            GameFilter::Udp => "Дополнительно перехватываются игровые UDP-порты 1024–65535.",
            GameFilter::Both => "Полный игровой режим: расширенные TCP и UDP порты 1024–65535.",
        };
        small(ui, hint);
    });
    ui.add_space(10.0);

    // 2. IPSet Filter (какой трафик ловится по IP, без совпадения по SNI).
    card(ui, |ui| {
        section(ui, "IPSet Filter", None);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            // У Flowseal три режима (как IPSet Switch в service.bat 2.0.0):
            // none (список-заглушка), loaded (полный ipset-all) и any (пустой файл — все IP).
            // «Полный» — только у встроенного движка.
            let options: &[(IpsetMode, &str)] = if flowseal_engine {
                &[
                    (IpsetMode::Basic, "Нет"),
                    (IpsetMode::All, "По списку"),
                    (IpsetMode::Any, "Любой (any)"),
                ]
            } else {
                &[
                    (IpsetMode::Basic, "Базовый"),
                    (IpsetMode::Full, "Полный"),
                    (IpsetMode::All, "Весь трафик"),
                ]
            };
            for (mode, label) in options {
                let selected = cfg.dpi.ipset_mode == *mode;
                if option_button(ui, selected, label, 114.0).clicked() && !selected {
                    cfg.dpi.ipset_mode = *mode;
                    *dirty = true;
                }
            }
        });
        ui.add_space(6.0);
        let hint = if flowseal_engine {
            match cfg.dpi.ipset_mode {
                IpsetMode::All => "Обход применяется ко всем IP из полного списка ipset-all (как [loaded] у Flowseal).",
                IpsetMode::Any => "Обход применяется к любым IP без фильтрации (пустой ipset-all, как [any] у Flowseal — нужно для Fortnite).",
                _ => "Обход только по доменам из списка; IP-правила не активны (как [none] у Flowseal).",
            }
        } else {
            match cfg.dpi.ipset_mode {
                IpsetMode::Basic => "Только домены из списка и голосовые/медиа-порты Discord.",
                IpsetMode::Full => "Включает расширенные подсети Discord, Cloudflare, Google, Fastly и CloudFront.",
                IpsetMode::All | IpsetMode::Any => "Применяет обход ко всем внешним TCP-подключениям (кроме локальных сетей).",
            }
        };
        small(ui, hint);
    });
    ui.add_space(10.0);

    // 3. YouTube WS (режим GooglevideoWS из Flowseal 2.0.0) - только для движка Flowseal.
    if flowseal_engine {
        card(ui, |ui| {
            section(
                ui,
                "YouTube WS",
                Some(match cfg.dpi.youtube_ws.as_str() {
                    "ws-fake" => "ws-fake",
                    "ws-disorder" => "ws-disorder",
                    "ws-disorder2" => "ws-disorder2",
                    _ => "выключен",
                }),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                for (mode, label) in [
                    ("disabled", "Выкл"),
                    ("ws-fake", "WS-Fake"),
                    ("ws-disorder", "WS-Disorder"),
                    ("ws-disorder2", "WS-Disorder 2"),
                ] {
                    let selected = cfg.dpi.youtube_ws == mode;
                    if option_button(ui, selected, label, 118.0).clicked() && !selected {
                        cfg.dpi.youtube_ws = mode.to_string();
                        *dirty = true;
                    }
                }
            });
            ui.add_space(6.0);
            let hint = match cfg.dpi.youtube_ws.as_str() {
                "ws-fake" => "Для googlevideo.com: фейковый ClientHello и перестановка сегментов.",
                "ws-disorder" => "Для googlevideo.com: перестановка сегментов в ClientHello (по умолчанию у Flowseal).",
                "ws-disorder2" => "Расширенная перестановка: четыре точки разбиения вместо одной.",
                _ => "Отдельные правила для googlevideo.com отключены.",
            };
            small(ui, hint);
        });
        ui.add_space(10.0);
    }

    // 4. Дополнительные параметры Zapret.
    card(ui, |ui| {
        section(ui, "Дополнительно", None);
        *dirty |= switch(ui, &mut cfg.dpi.block_quic, "Блокировать QUIC (UDP 443)").changed();
        divider(ui);
        *dirty |= switch(ui, &mut cfg.dpi.ai_bypass, "Включать ИИ-сервисы в список Zapret").changed();
        ui.add_space(6.0);
        *dirty |= switch(ui, &mut cfg.dpi.ai_hosts, "Закреплять ИИ-домены в hosts").changed();
    });
}

/// Раскладывает домены по категориям сервисов и сортирует категории
/// от самой крупной к самой маленькой.
pub(super) fn group_domains_by_category(
    extra_domains: &[String],
    excluded: &[String],
    include_catalog: bool,
) -> Vec<(&'static str, Vec<String>)> {
    let services = crate::core::targets::services();
    let is_excluded = |d: &str| excluded.iter().any(|e| e == d);

    let mut categories: Vec<(&'static str, Vec<String>)> = Vec::new();
    if include_catalog {
        for service in &services {
            // ИИ-сервисы работают через VPN, не загромождаем ими список Zapret.
            if service.group == crate::core::targets::Group::Ai {
                continue;
            }
            let visible: Vec<String> = service
                .domains
                .iter()
                .copied()
                .filter(|d| !is_excluded(d))
                .filter(|d| d.parse::<std::net::IpAddr>().is_err())
                .map(str::to_string)
                .collect();
            if !visible.is_empty() {
                categories.push((service.title, visible));
            }
        }
    }

    let mut other_extra: Vec<String> = Vec::new();
    for extra in extra_domains {
        let low = extra.as_str();
        let mut placed = false;
        for service in &services {
            let belongs = service.domains.iter().any(|base| {
                low == *base
                    || (low.len() > base.len()
                        && low.ends_with(base)
                        && low.as_bytes()[low.len() - base.len() - 1] == b'.')
            });
            if belongs {
                if let Some((_, list)) = categories
                    .iter_mut()
                    .find(|(title, _)| *title == service.title)
                {
                    if !list.iter().any(|d| d == low) {
                        list.push(extra.clone());
                    }
                } else {
                    categories.push((service.title, vec![extra.clone()]));
                }
                placed = true;
                break;
            }
        }
        if !placed {
            let fallback_cat = fallback_domain_category(low);
            if let Some(cat) = fallback_cat {
                if let Some((_, list)) = categories.iter_mut().find(|(t, _)| *t == cat) {
                    if !list.iter().any(|d| d == low) {
                        list.push(extra.clone());
                    }
                } else {
                    categories.push((cat, vec![extra.clone()]));
                }
            } else if !other_extra.iter().any(|d| d == extra) {
                other_extra.push(extra.clone());
            }
        }
    }
    if !other_extra.is_empty() {
        categories.push(("Прочие", other_extra));
    }

    categories.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(b.0)));
    categories
}

fn fallback_domain_category(low: &str) -> Option<&'static str> {
    let is_sub = |base: &str| {
        low == base
            || (low.len() > base.len()
                && low.ends_with(base)
                && low.as_bytes()[low.len() - base.len() - 1] == b'.')
    };
    if low.contains("midjourney") {
        Some("Midjourney")
    } else if low.contains("chatgpt")
        || low.contains("openai")
        || low.contains("oaistatic")
        || low.contains("oaiusercontent")
    {
        Some("ChatGPT")
    } else if low.contains("deepseek") {
        Some("DeepSeek")
    } else if low.contains("claude") || low.contains("anthropic") {
        Some("Claude")
    } else if low.contains("gemini") || low.contains("aistudio") {
        Some("Gemini")
    } else if low.contains("grok") || is_sub("x.com") || is_sub("twitter.com") {
        Some("Grok / X")
    } else if is_sub("spotify.com") || is_sub("scdn.co") || is_sub("spotifycdn.com") {
        Some("Spotify")
    } else if low.contains("chatglm") || is_sub("z.ai") || low.contains("bigmodel") {
        Some("Z.ai / ChatGLM")
    } else if low.contains("exteragram") || low.contains("telegram") || low.contains("tdesktop") {
        Some("Telegram")
    } else if low.contains("speedtest") || low.contains("ookla") {
        Some("Speedtest")
    } else if low.contains("musixmatch") || low.contains("lrclib") {
        Some("Тексты песен")
    } else if low.contains("soundcloud")
        || low.contains("sndcdn")
        || low.contains("music.apple")
        || low.contains("deezer")
        || low.contains("dzcdn")
        || low.contains("kittytune")
    {
        Some("SoundCloud")
    } else if is_sub("cloudfront.net") {
        Some("CloudFront")
    } else if is_sub("apple.com") || is_sub("icloud.com") || is_sub("mzstatic.com") {
        Some("Apple")
    } else if is_sub("aliyuncs.com") || is_sub("aliyun.com") || is_sub("alibaba.com") {
        Some("Alibaba Cloud")
    } else if is_sub("mozilla.org") || is_sub("mozilla.net") || is_sub("firefox.com") {
        Some("Firefox")
    } else if is_sub("vk.com")
        || is_sub("vk.ru")
        || is_sub("vkvideo.ru")
        || is_sub("userapi.com")
        || is_sub("mvk.com")
    {
        Some("VK")
    } else if low.contains("discord") {
        Some("Discord")
    } else if low.contains("googlevideo") || low.contains("youtube") || low.contains("ggpht") {
        Some("YouTube")
    } else if low.contains("google") || low.contains("gstatic") || is_sub("gvt2.com") {
        Some("Google")
    } else if is_sub("pages.dev")
        || is_sub("workers.dev")
        || low.contains("cloudflare")
    {
        Some("Cloudflare")
    } else if is_sub("fastly.net")
        || is_sub("akamaihd.net")
        || is_sub("akamaized.net")
        || is_sub("edgecastcdn.net")
        || is_sub("cdngslb.com")
    {
        Some("CDN")
    } else if low.starts_with("dns.") {
        Some("DNS")
    } else {
        None
    }
}

/// Общая карточка категорий доменов с поиском, раскрытием и удалением -
/// используется и в Zapret, и в разделе маршрутов VPN.
#[allow(clippy::too_many_arguments)]
pub(super) fn categorized_domains_card(
    ui: &mut egui::Ui,
    id_prefix: &str,
    title: &str,
    search: &mut String,
    expanded_cats: &mut std::collections::BTreeSet<String>,
    categories: Vec<(&'static str, Vec<String>)>,
    right_button: Option<&str>,
    empty_text: &str,
) -> (Vec<String>, bool) {
    let mut remove_domains: Vec<String> = Vec::new();
    let mut right_clicked = false;
    let total_count: usize = categories.iter().map(|(_, list)| list.len()).sum();
    let query = search.trim().to_ascii_lowercase();
    let filtered_categories: Vec<(&'static str, Vec<String>)> = if query.is_empty() {
        categories
    } else {
        categories
            .into_iter()
            .filter_map(|(cat_title, domains)| {
                let title_match = cat_title.to_ascii_lowercase().contains(&query);
                if title_match {
                    Some((cat_title, domains))
                } else {
                    let matched: Vec<String> = domains
                        .into_iter()
                        .filter(|d| d.to_ascii_lowercase().contains(&query))
                        .collect();
                    (!matched.is_empty()).then_some((cat_title, matched))
                }
            })
            .collect()
    };

    card(ui, |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), theme::control_height()),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(title)
                        .font(theme::semibold(15.0))
                        .color(theme::text()),
                );
                small(ui, format!("{total_count}"));
                ui.add_space(10.0);
                let right_reserve = if right_button.is_some() { 136.0 } else { 0.0 };
                let clear_reserve = theme::control_height() + 6.0;
                let search_w = (ui.available_width() - clear_reserve - right_reserve).max(120.0);
                let search_edit = ui.add(
                    egui::TextEdit::singleline(search)
                        .id(ui.id().with((id_prefix, "domain_search_input")))
                        .hint_text(
                            egui::RichText::new(crate::i18n::tr("Поиск"))
                                .color(theme::text_faint().gamma_multiply(0.55)),
                        )
                        .desired_width(search_w)
                        .min_size(egui::vec2(search_w, theme::control_height()))
                        .margin(egui::Margin::symmetric(
                            12,
                            ((theme::control_height() - 18.0) * 0.5).round().max(4.0) as i8,
                        ))
                        .vertical_align(egui::Align::Center),
                );
                if search_edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    search.clear();
                    search_edit.surrender_focus();
                }
                if !search.is_empty() {
                    if round_icon_button(
                        ui,
                        Icon::Close,
                        theme::control_height(),
                        "Очистить поиск",
                    ) {
                        search.clear();
                    }
                } else {
                    ui.add_space(clear_reserve);
                }
                if let Some(btn_label) = right_button {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, btn_label, theme::text_dim(), false) {
                            right_clicked = true;
                        }
                    });
                }
            },
        );

        if filtered_categories.is_empty() {
            ui.add_space(6.0);
            small(
                ui,
                if query.is_empty() {
                    empty_text
                } else {
                    "Ничего не найдено по вашему запросу."
                },
            );
        } else {
            let searching = !query.is_empty();
            for (idx, (cat_title, domains)) in filtered_categories.iter().enumerate() {
                if idx == 0 {
                    ui.add_space(6.0);
                } else {
                    divider(ui);
                }
                let mut open = searching || expanded_cats.contains(*cat_title);
                let (rem, del_cat, toggled) =
                    domain_category_block(ui, id_prefix, cat_title, domains, open);
                if toggled && !searching {
                    open = !open;
                    if open {
                        expanded_cats.insert((*cat_title).to_string());
                    } else {
                        expanded_cats.remove(*cat_title);
                    }
                }
                if let Some(d) = rem {
                    remove_domains.push(d);
                }
                if del_cat {
                    for d in domains {
                        remove_domains.push(d.clone());
                    }
                }
            }
        }
    });

    (remove_domains, right_clicked)
}

/// Категория доменов (свёрнута по умолчанию): `[>] Название  кол-во  [×]`,
/// при раскрытии ниже - закруглённые домены с переносом на новые строки.
fn domain_category_block(
    ui: &mut egui::Ui,
    id_prefix: &str,
    title: &str,
    domains: &[String],
    expanded: bool,
) -> (Option<String>, bool, bool) {
    let mut remove_one = None;
    let remove_category = false;
    let mut toggled = false;

    let del_cat_id = ui.id().with((id_prefix, "cat_del_at", title));
    let del_cat_at: Option<f64> = ui.ctx().data(|d| d.get_temp(del_cat_id));
    let now = ui.input(|i| i.time);
    let mut cat_scale = 1.0_f32;
    if let Some(t0) = del_cat_at {
        let p = ((now - t0) / 0.18).clamp(0.0, 1.0) as f32;
        if p >= 1.0 {
            ui.ctx().data_mut(|d| d.remove::<f64>(del_cat_id));
            return (None, true, false);
        }
        cat_scale = 1.0 - p * p * (3.0 - 2.0 * p);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }

    let row_w = ui.available_width();
    let full_cat_h_id = ui.id().with((id_prefix, "cat_full_h", title));
    let cached_h: f32 = ui.ctx().data(|d| d.get_temp(full_cat_h_id).unwrap_or(0.0));
    let top_y = ui.cursor().top();

    let mut cat_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(row_w, 20000.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    if cat_scale < 0.999 && cached_h > 0.0 {
        cat_ui.set_clip_rect(egui::Rect::from_min_max(
            egui::pos2(ui.cursor().min.x, top_y),
            egui::pos2(ui.cursor().min.x + row_w, top_y + cached_h * cat_scale),
        ));
        cat_ui.multiply_opacity(cat_scale);
    }

    cat_ui.horizontal(|ui| {
        ui.set_min_width(row_w);
        ui.set_max_width(row_w);
        ui.spacing_mut().item_spacing.x = 6.0;
        let chevron = if expanded {
            Icon::ExpandMore
        } else {
            Icon::ChevronRight
        };
        if icon_button(
            ui,
            chevron,
            24.0,
            if expanded { "Свернуть категорию" } else { "Раскрыть категорию" },
        ) {
            toggled = true;
        }
        let title_resp = ui
            .add(
                egui::Label::new(
                    egui::RichText::new(crate::i18n::tr_dyn(title).as_ref())
                        .font(theme::semibold(14.5))
                        .color(theme::text()),
                )
                .selectable(false)
                .sense(egui::Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if title_resp.clicked() {
            toggled = true;
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("{}", domains.len()))
                    .size(11.5)
                    .color(theme::text_faint()),
            )
            .selectable(false),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if round_icon_button_danger(
                ui,
                Icon::Close,
                26.0,
                &format!("Удалить категорию «{title}»"),
            ) && del_cat_at.is_none()
            {
                ui.ctx().data_mut(|d| d.insert_temp(del_cat_id, now));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(33));
            }
        });
    });

    // Плавное раскрытие: высота и прозрачность меняются анимацией, контент обрезается клипом.
    animated_reveal(&mut cat_ui, (id_prefix, "cat_reveal", title), expanded, |child| {
        child.add_space(4.0);
        if let Some(removed) = wrap_tag_chips_close(child, row_w, domains, "Удалить домен") {
            remove_one = Some(removed);
        }
    });

    let used_h = cat_ui.min_rect().height();
    if del_cat_at.is_none() {
        ui.ctx().data_mut(|d| d.insert_temp(full_cat_h_id, used_h));
    }
    let alloc_h = if del_cat_at.is_some() && cached_h > 0.0 {
        cached_h * cat_scale
    } else {
        used_h
    };
    ui.allocate_exact_size(egui::vec2(row_w, alloc_h), egui::Sense::hover());

    (remove_one, remove_category, toggled)
}

fn banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    card_tinted(ui, color, 0.08, |ui| {
        ui.label(egui::RichText::new(text).size(12.5).color(color));
    });
}
