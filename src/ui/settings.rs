//! Настройки: общие, Auto, VPN, Zapret, Telegram, компоненты.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::components::download::Component;
use crate::core::config::{AppConfig, GameFilter, IpsetMode, ThemeStyle, VpnMode};
use crate::core::runtime::{Command, SubState};
use crate::theme;

pub struct SettingsDraft {
    pub theme: ThemeStyle,
    pub autostart: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub always_admin: bool,

    pub mode: VpnMode,
    pub local_port: String,
    pub direct_port: String,
    pub proxy_port: String,
    pub use_tun: bool,
    pub full_tunnel: bool,
    pub allow_lan: bool,
    pub auto_select_best: bool,

    pub auto_interval: String,
    pub prefer_zapret: bool,
    pub escalate: bool,
    pub learn: bool,

    pub dpi_auto: bool,
    pub custom_args: String,
    pub strategy: String,
    pub game_filter: GameFilter,
    pub ipset_mode: IpsetMode,

    pub game_enabled: bool,
    pub pause_probes: bool,
    pub detect_fullscreen: bool,
    pub relax_dpi: bool,

    pub tg_host: String,
    pub tg_port: String,
    pub tg_worker: String,
    pub tg_cfproxy: bool,
    pub tg_h2: bool,

    pub zapret_path: String,
    pub singbox_path: String,
    pub tgws_path: String,
    pub components_auto_update: bool,
}

impl SettingsDraft {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            theme: cfg.ui.theme,
            autostart: cfg.ui.autostart,
            start_minimized: cfg.ui.start_minimized,
            close_to_tray: cfg.ui.close_to_tray,
            always_admin: cfg.ui.always_admin,
            mode: cfg.vpn.mode,
            local_port: cfg.vpn.local_port.to_string(),
            direct_port: cfg.vpn.socks_direct_port.to_string(),
            proxy_port: cfg.vpn.socks_proxy_port.to_string(),
            use_tun: cfg.vpn.use_tun,
            full_tunnel: cfg.vpn.full_tunnel,
            allow_lan: cfg.vpn.allow_lan,
            auto_select_best: cfg.vpn.auto_select_best,
            auto_interval: cfg.auto.interval_secs.to_string(),
            prefer_zapret: cfg.auto.prefer_zapret,
            escalate: cfg.auto.escalate_to_vpn,
            learn: cfg.auto.learn_domains,
            dpi_auto: cfg.dpi.auto_strategy,
            custom_args: cfg.dpi.custom_args.clone().unwrap_or_default(),
            strategy: cfg.dpi.strategy.clone().unwrap_or_default(),
            game_filter: cfg.dpi.game_filter,
            ipset_mode: cfg.dpi.ipset_mode,
            game_enabled: cfg.auto.game_mode.enabled,
            pause_probes: cfg.auto.game_mode.pause_probes,
            detect_fullscreen: cfg.auto.game_mode.detect_fullscreen,
            relax_dpi: cfg.auto.game_mode.relax_dpi,
            tg_host: cfg.tg.host.clone(),
            tg_port: cfg.tg.port.to_string(),
            tg_worker: cfg.tg.worker_domain.clone().unwrap_or_default(),
            tg_cfproxy: cfg.tg.use_cfproxy,
            tg_h2: cfg.tg.use_h2,
            zapret_path: cfg.components.zapret_path.clone().unwrap_or_default(),
            singbox_path: cfg.components.singbox_path.clone().unwrap_or_default(),
            tgws_path: cfg.components.tgws_path.clone().unwrap_or_default(),
            components_auto_update: cfg.components.auto_update,
        }
    }

    pub fn apply(&self, cfg: &mut AppConfig) -> Result<(), String> {
        let local_port = parse_port(&self.local_port, "локальный порт")?;
        let direct_port = parse_port(&self.direct_port, "порт прямого канала")?;
        let proxy_port = parse_port(&self.proxy_port, "порт VPN-канала")?;
        if local_port == direct_port || local_port == proxy_port || direct_port == proxy_port {
            return Err("порты не должны совпадать".into());
        }
        let interval: u64 = self
            .auto_interval
            .trim()
            .parse()
            .map_err(|_| "интервал проверок должен быть числом".to_string())?;
        let tg_port = parse_port(&self.tg_port, "порт Telegram")?;

        cfg.ui.autostart = self.autostart;
        cfg.ui.start_minimized = self.start_minimized;
        cfg.ui.close_to_tray = self.close_to_tray;
        cfg.ui.always_admin = self.always_admin;
        cfg.ui.theme = self.theme;

        cfg.vpn.mode = self.mode;
        cfg.vpn.local_port = local_port;
        cfg.vpn.socks_direct_port = direct_port;
        cfg.vpn.socks_proxy_port = proxy_port;
        cfg.vpn.use_tun = self.use_tun;
        cfg.vpn.full_tunnel = self.full_tunnel;
        cfg.vpn.allow_lan = self.allow_lan;
        cfg.vpn.auto_select_best = self.auto_select_best;

        cfg.auto.interval_secs = interval.clamp(5, 600);
        cfg.auto.prefer_zapret = self.prefer_zapret;
        cfg.auto.escalate_to_vpn = self.escalate;
        cfg.auto.learn_domains = self.learn;
        cfg.auto.game_mode.enabled = self.game_enabled;
        cfg.auto.game_mode.pause_probes = self.pause_probes;
        cfg.auto.game_mode.detect_fullscreen = self.detect_fullscreen;
        cfg.auto.game_mode.relax_dpi = self.relax_dpi;

        cfg.dpi.auto_strategy = self.dpi_auto;
        cfg.dpi.custom_args = {
            let t = self.custom_args.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        cfg.dpi.strategy = {
            let t = self.strategy.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        cfg.dpi.game_filter = self.game_filter;
        cfg.dpi.ipset_mode = self.ipset_mode;

        cfg.tg.host = {
            let h = self.tg_host.trim();
            if h.is_empty() {
                "127.0.0.1".to_string()
            } else {
                h.to_string()
            }
        };
        cfg.tg.port = tg_port;
        cfg.tg.worker_domain = {
            let w = self.tg_worker.trim();
            if w.is_empty() {
                None
            } else {
                Some(w.to_string())
            }
        };
        cfg.tg.use_cfproxy = self.tg_cfproxy;
        cfg.tg.use_h2 = self.tg_h2;

        cfg.components.zapret_path = empty_to_none(&self.zapret_path);
        cfg.components.singbox_path = empty_to_none(&self.singbox_path);
        cfg.components.tgws_path = empty_to_none(&self.tgws_path);
        cfg.components.auto_update = self.components_auto_update;
        Ok(())
    }

    pub fn tg_link(&self, cfg: &AppConfig) -> String {
        let host = if self.tg_host.trim().is_empty() {
            "127.0.0.1"
        } else {
            self.tg_host.trim()
        };
        let port = self.tg_port.trim();
        format!("tg://proxy?server={host}&port={port}&secret=dd{}", cfg.tg.secret)
    }
}

fn parse_port(value: &str, what: &str) -> Result<u16, String> {
    value
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| format!("{what}: нужно число 1..65535"))
}

fn empty_to_none(value: &str) -> Option<String> {
    let t = value.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    // Журнал и диагностика — вкладки внутри настроек, а не отдельные разделы.
    if ctx.inputs.settings_tab != 0 {
        let tab = ctx.inputs.settings_tab;
        let mut current = tab;
        tabs(
            ui,
            &mut current,
            &["Параметры", "Журнал", "Диагностика"],
        );
        ctx.inputs.settings_tab = current;
        ui.add_space(8.0);
        if current == 1 {
            crate::ui::logs::body(ui, ctx);
        } else if current == 2 {
            crate::ui::services::body(ui, ctx);
        }
        return;
    }

    let s = ctx.snap;
    let handle = ctx.handle.clone();
    let paths = ctx.paths.clone();
    let cfg = &mut *ctx.cfg;
    let inputs = &mut *ctx.inputs;
    let toast = &mut *ctx.toast;

    if inputs.settings.is_none() {
        inputs.settings = Some(SettingsDraft::from_config(cfg));
    }

    let mut save_clicked = false;
    let mut cancel_clicked = false;

    page_header(
        ui,
        "",
        "",
        |ui| {
            if action_button(ui, "Сохранить", theme::ok(), true) {
                save_clicked = true;
            }
            if action_button(ui, "Отмена", theme::text_dim(), false) {
                cancel_clicked = true;
            }
        },
    );

    ui.add_space(12.0);
    if let Some(err) = &inputs.settings_error {
        egui::Frame::new()
            .fill(theme::danger().gamma_multiply(0.10))
            .stroke(egui::Stroke::new(1.0_f32, theme::danger().gamma_multiply(0.4)))
            .corner_radius(egui::CornerRadius::same(theme::radius_card()))
            .inner_margin(egui::Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(err).size(12.0).color(theme::danger()));
            });
        ui.add_space(8.0);
    }

    let mut tab = inputs.settings_tab;
    tabs(ui, &mut tab, &["Параметры", "Журнал", "Диагностика"]);
    inputs.settings_tab = tab;
    ui.add_space(10.0);

    {
            let draft = inputs.settings.as_mut().expect("draft");

            card(ui, |ui| {
                section(
                    ui,
                    "Оформление",
                    Some("как выглядит приложение; светлая или тёмная сторона — из Windows"),
                );
                let mut chosen = draft.theme;
                ui.horizontal_wrapped(|ui| {
                    for style in ThemeStyle::ALL {
                        let selected = chosen == style;
                        let fill = if selected {
                            theme::accent().gamma_multiply(0.16)
                        } else {
                            theme::field()
                        };
                        let stroke = if selected {
                            theme::accent()
                        } else {
                            theme::stroke()
                        };
                        let button = egui::Button::new(
                            egui::RichText::new(style.label())
                                .size(12.5)
                                .color(if selected {
                                    theme::text()
                                } else {
                                    theme::text_dim()
                                }),
                        )
                        .fill(fill)
                        .stroke(egui::Stroke::new(1.0_f32, stroke))
                        .corner_radius(egui::CornerRadius::same(theme::radius_control()))
                        .min_size(egui::vec2(124.0, 34.0));
                        if ui.add(button).clicked() {
                            chosen = style;
                        }
                    }
                });
                if chosen != draft.theme {
                    draft.theme = chosen;
                    cfg.ui.theme = chosen;
                    crate::theme::set_style(chosen);
                    crate::theme::reapply(ui.ctx());
                    handle.send(Command::SaveConfig(Box::new(cfg.clone())));
                    *toast = Some((
                        format!("Тема: {}", chosen.label()),
                        std::time::Instant::now(),
                    ));
                }
                small(ui, draft.theme.hint());
            });
            ui.add_space(12.0);

            card(ui, |ui| {
                section(
                    ui,
                    "Права администратора",
                    Some("TUN и встроенный обход DPI требуют повышенных прав"),
                );
                if s.admin {
                    ui.label(
                        egui::RichText::new("Права есть — TUN и обход DPI доступны")
                            .size(12.5)
                            .color(theme::ok()),
                    );
                    ui.add_space(4.0);
                    check(
                        ui,
                        &mut draft.always_admin,
                        "Запускать с правами администратора без запроса UAC",
                    );
                    if draft.always_admin {
                        if s.elevated {
                            small(
                                ui,
                                "Готово: запуск из меню «Пуск» сразу откроет приложение с правами.",
                            );
                        } else {
                            small(ui, "Применится после сохранения настроек.");
                        }
                    } else {
                        small(
                            ui,
                            "При запуске без прав Zapret и TUN будут недоступны.",
                        );
                    }
                } else {
                    ui.label(
                        egui::RichText::new(
                            "Сейчас приложение работает без прав: VPN — только локальный прокси, Zapret недоступен.",
                        )
                        .size(12.5)
                        .color(theme::warn()),
                    );
                    ui.add_space(4.0);
                    if action_button(ui, "Перезапустить от администратора", theme::warn(), false) {
                        match crate::platform::elevate::restart() {
                            Ok(()) => {
                                *toast = Some((
                                    "Подтвердите запрос UAC — приложение перезапустится".into(),
                                    std::time::Instant::now(),
                                ));
                                std::thread::sleep(std::time::Duration::from_millis(250));
                                std::process::exit(0);
                            }
                            Err(err) => {
                                *toast = Some((
                                    format!("Не удалось запросить права: {err}"),
                                    std::time::Instant::now(),
                                ));
                            }
                        }
                    }
                    small(
                        ui,
                        "Дайте права один раз — приложение запомнит их и больше не спросит UAC.",
                    );
                }
            });
            ui.add_space(12.0);

            card(ui, |ui| {
                section(ui, "Общие", None);
                check(ui, &mut draft.autostart, "Запускать при входе в Windows (в трее)");
                check(ui, &mut draft.start_minimized, "При запуске сразу сворачиваться в трей");
                check(ui, &mut draft.close_to_tray, "Кнопка закрытия прячет в трей");
                if draft.autostart {
                    small(ui, "Создаётся задача Планировщика с правами администратора");
                }
            });
            ui.add_space(12.0);

            card(ui, |ui| {
                section(
                    ui,
                    "Auto",
                    Some("проверяет сервисы и сам выбирает Zapret или VPN"),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Интервал проверок, сек")
                            .size(12.5)
                            .color(theme::text_dim()),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.auto_interval)
                            .desired_width(64.0),
                    );
                    small(ui, "5–600");
                });
                check(ui, &mut draft.prefer_zapret, "Сначала пробовать Zapret (быстрее VPN)");
                check(ui, &mut draft.escalate, "Если Zapret не помог — направлять в VPN");
                check(ui, &mut draft.learn, "Запоминать рабочие решения для каждой сети");
                divider(ui);
                ui.label(
                    egui::RichText::new("Игровой режим")
                        .size(13.0)
                        .color(theme::text()),
                );
                check(ui, &mut draft.game_enabled, "Замечать игры и не мешать им");
                ui.add_enabled_ui(draft.game_enabled, |ui| {
                    check(ui, &mut draft.pause_probes, "Останавливать проверки во время игры");
                    check(
                        ui,
                        &mut draft.detect_fullscreen,
                        "Считать игрой любое полноэкранное приложение",
                    );
                    check(
                        ui,
                        &mut draft.relax_dpi,
                        "Не перезапускать Zapret во время игры",
                    );
                });
                if draft.game_enabled {
                    small(
                        ui,
                        format!("известных игр: {}", cfg.auto.game_mode.processes.len()),
                    );
                }
            });
            ui.add_space(12.0);

            card(ui, |ui| {
                section(ui, "VPN", Some("sing-box: режим и порты"));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Режим").size(12.5).color(theme::text_dim()));
                    egui::ComboBox::from_id_salt("settings_vpn_mode")
                        .selected_text(mode_label(draft.mode))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.mode, VpnMode::Split, "Раздельный");
                            ui.selectable_value(&mut draft.mode, VpnMode::Full, "Полный");
                            ui.selectable_value(
                                &mut draft.mode,
                                VpnMode::ProxyOnly,
                                "Только прокси",
                            );
                        });
                });
                egui::Grid::new("ports_grid")
                    .num_columns(2)
                    .spacing([18.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("Локальный mixed-порт").size(12.0).color(theme::text_dim()));
                        ui.add(egui::TextEdit::singleline(&mut draft.local_port).desired_width(80.0));
                        ui.end_row();
                        ui.label(egui::RichText::new("Порт прямого канала").size(12.0).color(theme::text_dim()));
                        ui.add(egui::TextEdit::singleline(&mut draft.direct_port).desired_width(80.0));
                        ui.end_row();
                        ui.label(egui::RichText::new("Порт VPN-канала").size(12.0).color(theme::text_dim()));
                        ui.add(egui::TextEdit::singleline(&mut draft.proxy_port).desired_width(80.0));
                        ui.end_row();
                    });
                check(ui, &mut draft.use_tun, "Перехватывать трафик приложений (TUN, нужен админ)");
                ui.add_enabled_ui(draft.mode == VpnMode::Full, |ui| {
                    check(ui, &mut draft.full_tunnel, "Полный туннель (весь трафик через VPN)");
                });
                check(ui, &mut draft.allow_lan, "Разрешать подключения из локальной сети");
                check(ui, &mut draft.auto_select_best, "Автоматически выбирать сервер с лучшим пингом");
            });
            ui.add_space(12.0);

            card(ui, |ui| {
                section(
                    ui,
                    "Компоненты",
                    Some("скачивается с GitHub Releases, SHA-256 проверяется"),
                );
                let installing = s.install.as_ref().map(|i| i.active).unwrap_or(false);
                if let Some(install) = &s.install {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{} · {}", install.component, install.message))
                                .size(11.5)
                                .color(if install.error.is_some() {
                                    theme::danger()
                                } else {
                                    theme::text_dim()
                                }),
                        );
                        let _ = install;
                    });
                    ui.add(
                        egui::ProgressBar::new(install.percent)
                            .fill(if install.error.is_some() { theme::danger() } else { theme::accent() })
                            .desired_height(6.0),
                    );
                    ui.add_space(4.0);
                }

                component_row(
                    ui,
                    "sing-box",
                    s.vpn.state,
                    &mut draft.singbox_path,
                    &paths.singbox_dir(),
                    Component::SingBox,
                    installing,
                    &handle,
                );
                ui.add_space(4.0);
                small(
                    ui,
                    "Обход DPI и Telegram-прокси встроены в приложение: winws.exe и TgWsProxy не нужны.",
                );
                ui.add_space(4.0);
                check(
                    ui,
                    &mut draft.components_auto_update,
                    "Проверять обновления компонентов при запуске",
                );
            });
            ui.add_space(12.0);

            card(ui, |ui| {
                section(ui, "Данные", None);
                ui.horizontal(|ui| {
                    if action_button(ui, "Открыть папку данных", theme::text_dim(), false) {
                        let _ = open::that(&paths.root);
                    }
                    if action_button(ui, "Открыть журналы", theme::text_dim(), false) {
                        if let Some(log) = crate::platform::logging::latest_log(&paths.logs) {
                            let _ = open::that(log);
                        } else {
                            let _ = open::that(&paths.logs);
                        }
                    }
                });
                small(ui, format!("конфиг: {}", paths.config.display()));
                small(ui, format!("состояние: {}", paths.state.display()));
                let _ = toast;
            });
            ui.add_space(14.0);
    }

    if cancel_clicked {
        inputs.settings = None;
        inputs.settings_error = None;
    }
    if save_clicked {
        if let Some(draft) = inputs.settings.take() {
            match draft.apply(cfg) {
                Ok(()) => {
                    inputs.settings_error = None;
                    handle.send(Command::SaveConfig(Box::new(cfg.clone())));
                    *toast = Some(("Настройки сохранены".into(), std::time::Instant::now()));
                }
                Err(err) => {
                    inputs.settings = Some(draft);
                    inputs.settings_error = Some(err);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn component_row(
    ui: &mut egui::Ui,
    title: &str,
    state: SubState,
    path: &mut String,
    default_dir: &std::path::Path,
    component: Component,
    installing: bool,
    handle: &crate::core::runtime::Handle,
) {
    let color = match state {
        SubState::Running => theme::ok(),
        SubState::Error => theme::danger(),
        SubState::NotInstalled => theme::warn(),
        SubState::Paused => theme::warn(),
        _ => theme::text_faint(),
    };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(13.0)
                    .color(theme::text()),
            );
            ui.label(
                egui::RichText::new(state.label())
                    .size(11.0)
                    .color(color),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(
                    !installing,
                    egui::Button::new(egui::RichText::new("Установить").size(12.0)),
                )
                .clicked()
            {
                handle.send(Command::Install(component));
            }
            if ui.small_button("папка").clicked() {
                let dir = if path.trim().is_empty() {
                    default_dir.to_path_buf()
                } else {
                    std::path::PathBuf::from(path.trim())
                };
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that(dir);
            }
        });
    });
    ui.add(
        egui::TextEdit::singleline(path)
            .hint_text(default_dir.display().to_string())
            .desired_width(f32::INFINITY),
    );
    ui.add_space(2.0);
}
