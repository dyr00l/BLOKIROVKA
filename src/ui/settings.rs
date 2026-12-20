//! Настройки: запуск, авторежим, компоненты, журнал и диагностика.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::components::download::Component;
use crate::core::runtime::{AppUpdateState, Command};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    // Шапка на одном уровне с остальными экранами: без надписи-надзаголовка.
    screen_header(ui, "", "Настройки", "", |_ui| {});
    ui.add_space(19.0);
    ui.add_space(14.0);

    let mut tab = ctx.inputs.settings_tab.min(2);
    tabs(ui, &mut tab, &["Основное", "Горячие клавиши", "Журнал"]);
    ctx.inputs.settings_tab = tab;
    ui.add_space(10.0);

    let tab_snap = tab;
    tab_transition(ui, "settings_tabs", tab_snap, |ui| match tab_snap {
        1 => hotkeys_tab(ui, ctx),
        2 => crate::ui::logs::body(ui, ctx),
        _ => params_tab(ui, ctx),
    });
}

fn hotkeys_tab(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    use crate::core::config::{HotkeyBind, HotkeysConfig};

    let mut dirty = false;
    if let Some(slot) = ctx.inputs.hotkey_capture {
        let mut cancel = false;
        let mut captured: Option<HotkeyBind> = None;
        ui.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                cancel = true;
                return;
            }
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = ev
                {
                    if let Some((vk, name)) = egui_key_to_vk(*key) {
                        captured = Some(HotkeyBind {
                            ctrl: modifiers.ctrl,
                            alt: modifiers.alt,
                            shift: modifiers.shift,
                            win: false,
                            vk,
                            key_name: name.to_string(),
                        });
                        break;
                    }
                }
            }
        });
        if cancel {
            ctx.inputs.hotkey_capture = None;
        } else if let Some(bind) = captured {
            let hk = &mut ctx.cfg.ui.hotkeys;
            match slot {
                0 => hk.toggle_window = Some(bind),
                1 => hk.toggle_auto = Some(bind),
                2 => hk.toggle_vpn = Some(bind),
                3 => hk.toggle_dpi = Some(bind),
                4 => hk.toggle_tg = Some(bind),
                5 => hk.fix_internet = Some(bind),
                _ => {}
            }
            ctx.inputs.hotkey_capture = None;
            dirty = true;
        }
    }

    card(ui, |ui| {
        section(
            ui,
            "Глобальные горячие клавиши",
            Some("Работают в фоне, даже когда окно свёрнуто в трей или не в фокусе"),
        );

        let labels = [
            "Показать / скрыть окно",
            "Автоматический режим",
            "VPN",
            "Zapret (обход DPI)",
            "TgWsProxy",
            "Починить интернет",
        ];

        for (idx, label) in labels.iter().enumerate() {
            if idx > 0 {
                divider(ui);
            }
            let current = match idx {
                0 => ctx.cfg.ui.hotkeys.toggle_window.clone(),
                1 => ctx.cfg.ui.hotkeys.toggle_auto.clone(),
                2 => ctx.cfg.ui.hotkeys.toggle_vpn.clone(),
                3 => ctx.cfg.ui.hotkeys.toggle_dpi.clone(),
                4 => ctx.cfg.ui.hotkeys.toggle_tg.clone(),
                5 => ctx.cfg.ui.hotkeys.fix_internet.clone(),
                _ => None,
            };
            let recording = ctx.inputs.hotkey_capture == Some(idx);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(crate::i18n::tr(label)).color(theme::text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if current.is_some() && !recording {
                        if action_button(ui, "×", theme::text_dim(), false) {
                            let hk = &mut ctx.cfg.ui.hotkeys;
                            match idx {
                                0 => hk.toggle_window = None,
                                1 => hk.toggle_auto = None,
                                2 => hk.toggle_vpn = None,
                                3 => hk.toggle_dpi = None,
                                4 => hk.toggle_tg = None,
                                5 => hk.fix_internet = None,
                                _ => {}
                            }
                            dirty = true;
                        }
                    }
                    let btn_label = if recording {
                        crate::i18n::tr("Нажмите клавиши...").to_string()
                    } else if let Some(b) = &current {
                        b.format_label()
                    } else {
                        crate::i18n::tr("Не назначено").to_string()
                    };
                    let color = if recording {
                        theme::accent()
                    } else if current.is_some() {
                        theme::text()
                    } else {
                        theme::text_dim()
                    };
                    if action_button(ui, &btn_label, color, recording) {
                        ctx.inputs.hotkey_capture = if recording { None } else { Some(idx) };
                    }
                });
            });
        }

        let has_any = ctx.cfg.ui.hotkeys != HotkeysConfig::default();
        if has_any {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if action_button(ui, "Сбросить все", theme::text_dim(), false) {
                    ctx.cfg.ui.hotkeys = HotkeysConfig::default();
                    ctx.inputs.hotkey_capture = None;
                    dirty = true;
                }
            });
        }
    });

    if dirty {
        ctx.save();
    }
}

fn egui_key_to_vk(key: egui::Key) -> Option<(u32, &'static str)> {
    use egui::Key;
    Some(match key {
        Key::A => (0x41, "A"),
        Key::B => (0x42, "B"),
        Key::C => (0x43, "C"),
        Key::D => (0x44, "D"),
        Key::E => (0x45, "E"),
        Key::F => (0x46, "F"),
        Key::G => (0x47, "G"),
        Key::H => (0x48, "H"),
        Key::I => (0x49, "I"),
        Key::J => (0x4A, "J"),
        Key::K => (0x4B, "K"),
        Key::L => (0x4C, "L"),
        Key::M => (0x4D, "M"),
        Key::N => (0x4E, "N"),
        Key::O => (0x4F, "O"),
        Key::P => (0x50, "P"),
        Key::Q => (0x51, "Q"),
        Key::R => (0x52, "R"),
        Key::S => (0x53, "S"),
        Key::T => (0x54, "T"),
        Key::U => (0x55, "U"),
        Key::V => (0x56, "V"),
        Key::W => (0x57, "W"),
        Key::X => (0x58, "X"),
        Key::Y => (0x59, "Y"),
        Key::Z => (0x5A, "Z"),
        Key::Num0 => (0x30, "0"),
        Key::Num1 => (0x31, "1"),
        Key::Num2 => (0x32, "2"),
        Key::Num3 => (0x33, "3"),
        Key::Num4 => (0x34, "4"),
        Key::Num5 => (0x35, "5"),
        Key::Num6 => (0x36, "6"),
        Key::Num7 => (0x37, "7"),
        Key::Num8 => (0x38, "8"),
        Key::Num9 => (0x39, "9"),
        Key::F1 => (0x70, "F1"),
        Key::F2 => (0x71, "F2"),
        Key::F3 => (0x72, "F3"),
        Key::F4 => (0x73, "F4"),
        Key::F5 => (0x74, "F5"),
        Key::F6 => (0x75, "F6"),
        Key::F7 => (0x76, "F7"),
        Key::F8 => (0x77, "F8"),
        Key::F9 => (0x78, "F9"),
        Key::F10 => (0x79, "F10"),
        Key::F11 => (0x7A, "F11"),
        Key::F12 => (0x7B, "F12"),
        Key::Space => (0x20, "Space"),
        Key::Enter => (0x0D, "Enter"),
        Key::Tab => (0x09, "Tab"),
        Key::Backspace => (0x08, "Backspace"),
        Key::Insert => (0x2D, "Insert"),
        Key::Delete => (0x2E, "Delete"),
        Key::Home => (0x24, "Home"),
        Key::End => (0x23, "End"),
        Key::PageUp => (0x21, "PageUp"),
        Key::PageDown => (0x22, "PageDown"),
        Key::ArrowUp => (0x26, "Up"),
        Key::ArrowDown => (0x28, "Down"),
        Key::ArrowLeft => (0x25, "Left"),
        Key::ArrowRight => (0x27, "Right"),
        Key::Minus => (0xBD, "-"),
        Key::Equals => (0xBB, "="),
        Key::OpenBracket => (0xDB, "["),
        Key::CloseBracket => (0xDD, "]"),
        Key::Semicolon => (0xBA, ";"),
        Key::Quote => (0xDE, "'"),
        Key::Comma => (0xBC, ","),
        Key::Period => (0xBE, "."),
        Key::Slash => (0xBF, "/"),
        Key::Backslash => (0xDC, "\\"),
        Key::Backtick => (0xC0, "`"),
        _ => return None,
    })
}

fn params_tab(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let admin = s.admin;
    let install = s.install.clone();
    let vpn_state = s.vpn.state;
    let paths = ctx.paths.clone();
    let mut dirty = false;
    let mut do_restart = false;
    let mut fast_toast = false;

    // 0. Язык интерфейса.
    card(ui, |ui| {
        section(ui, "Язык интерфейса", None);
        let cfg = &mut *ctx.cfg;
        let sys_name = if crate::i18n::system_is_russian() {
            "Системный (Русский)"
        } else {
            "Системный (English)"
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (lang, label) in [
                (crate::core::config::Language::System, sys_name),
                (crate::core::config::Language::Ru, "Русский"),
                (crate::core::config::Language::En, "English"),
            ] {
                if choice_pill(ui, cfg.ui.language == lang, label).clicked() {
                    cfg.ui.language = lang;
                    crate::i18n::set(lang);
                    dirty = true;
                }
            }
        });
    });
    ui.add_space(12.0);

    // 1. Запуск и права.
    card(ui, |ui| {
        section(ui, "Запуск и права", None);
        {
            let cfg = &mut *ctx.cfg;
            let mut admin_enabled = admin && cfg.ui.always_admin;
            if switch(ui, &mut admin_enabled, "Выдать права администратора").changed() {
                if admin_enabled && !admin {
                    do_restart = true;
                } else {
                    cfg.ui.always_admin = admin_enabled;
                    dirty = true;
                }
            }
            if !admin {
                small(
                    ui,
                    "Сейчас права не выданы - нажмите, чтобы выдать для работы DPI и TUN",
                );
            }
            divider(ui);
            if switch(ui, &mut cfg.ui.autostart, "Запускать вместе с Windows").changed() {
                if !cfg.ui.autostart {
                    cfg.ui.fast_autostart = false;
                }
                dirty = true;
            }
            // Что включать при старте: подпись сверху, кнопки под ней.
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(crate::i18n::tr("Запускать сервисы:"))
                    .font(theme::medium(13.5))
                    .color(theme::text_dim()),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (mode, label) in [
                    (crate::core::config::StartMode::Last, "Последние включённые"),
                    (crate::core::config::StartMode::All, "Включать всё"),
                    (crate::core::config::StartMode::Nothing, "Ничего"),
                ] {
                    if choice_pill(ui, cfg.ui.start_mode == mode, label).clicked() {
                        cfg.ui.start_mode = mode;
                        dirty = true;
                    }
                }
            });
            ui.add_space(6.0);
            let fast_ready = s.fast_autostart_ready && cfg.ui.fast_autostart;
            ui.horizontal(|ui| {
                status_dot(
                    ui,
                    if fast_ready {
                        theme::ok()
                    } else if cfg.ui.fast_autostart && !admin {
                        theme::warn()
                    } else {
                        theme::text_faint()
                    },
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(crate::i18n::tr("Высокий приоритет автозапуска"))
                            .font(theme::medium(13.0))
                            .color(theme::text()),
                    );
                    small(
                        ui,
                        if fast_ready {
                            "Включён: старт до остальных программ сразу при входе с правами"
                        } else if cfg.ui.fast_autostart && !admin {
                            "Нужно подтвердить права администратора (UAC)"
                        } else {
                            "Как в Wallpaper Engine: старт при входе до очереди Windows"
                        },
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if fast_ready {
                        if action_button(ui, "Отключить", theme::text_dim(), false) {
                            cfg.ui.fast_autostart = false;
                            dirty = true;
                        }
                    } else if cfg.ui.fast_autostart && !admin {
                        if action_button(ui, "Дать разрешение", theme::warn(), false) {
                            cfg.ui.autostart = true;
                            cfg.ui.always_admin = true;
                            do_restart = true;
                        }
                    } else if action_button(ui, "Высокий приоритет", theme::accent(), false) {
                        cfg.ui.autostart = true;
                        cfg.ui.always_admin = true;
                        cfg.ui.fast_autostart = true;
                        if admin {
                            dirty = true;
                            fast_toast = true;
                        } else {
                            do_restart = true;
                        }
                    }
                });
            });
        }
    });
    ui.add_space(10.0);

    // 2. Чистка списков.
    let mut cleanup_changed = false;
    {
        let cfg = &mut *ctx.cfg;
        card(ui, |ui| {
            section(ui, "Чистка списков", Some("Не пользовались"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                if option_button(ui, cfg.auto.auto_cleanup, "Авто", 78.0).clicked()
                    && !cfg.auto.auto_cleanup
                {
                    cfg.auto.auto_cleanup = true;
                    cleanup_changed = true;
                }
                for (value, label) in [
                    (1, "1 день"),
                    (3, "3 дня"),
                    (7, "7 дней"),
                    (14, "14 дней"),
                    (0, "Никогда"),
                ] {
                    let selected = !cfg.auto.auto_cleanup && cfg.auto.cleanup_days == value;
                    if option_button(ui, selected, label, 82.0).clicked() && !selected {
                        cfg.auto.auto_cleanup = false;
                        cfg.auto.cleanup_days = value;
                        cleanup_changed = true;
                    }
                }
            });
        });
        ui.add_space(10.0);
        if cleanup_changed {
            ctx.save();
        }
    }

    // 3. Режим Автоматически.
    {
        let cfg = &mut *ctx.cfg;
        card(ui, |ui| {
            section(ui, "Режим Автоматически", Some("Интервал проверок"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                for (secs, label) in [
                    (0, "Авто"),
                    (15, "15 сек"),
                    (30, "30 сек"),
                    (60, "1 мин"),
                    (120, "2 мин"),
                ] {
                    let selected = cfg.auto.interval_secs == secs;
                    if option_button(ui, selected, label, 84.0).clicked() && !selected {
                        cfg.auto.interval_secs = secs;
                        dirty = true;
                    }
                }
            });

            divider(ui);
            dirty |= switch(ui, &mut cfg.auto.game_mode.enabled, "Игровой режим").changed();
            ui.label(
                egui::RichText::new(crate::i18n::tr("Не тревожит во время игры"))
                    .size(12.0)
                    .color(theme::text_faint()),
            );
            if cfg.auto.game_mode.enabled {
                ui.add_space(4.0);
                dirty |= switch(
                    ui,
                    &mut cfg.auto.game_mode.pause_vpn_in_game,
                    "Отключать VPN во время игры (только Zapret)",
                )
                .changed();
                ui.add_space(4.0);
                dirty |= switch(
                    ui,
                    &mut cfg.auto.game_mode.relax_dpi,
                    "Отключать WinDivert во время игры",
                )
                .changed();
                ui.label(
                    egui::RichText::new(crate::i18n::tr("Защита от вылетов античита (EAC/BattlEye) и скачков пинга"))
                        .size(12.0)
                        .color(theme::text_faint()),
                );
            }
        });
    }
    ui.add_space(10.0);

    // 4. Компоненты и файлы.
    let installing = install.as_ref().map(|i| i.active).unwrap_or(false);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            status_dot(ui, state_color(vpn_state));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(crate::i18n::tr("sing-box (ядро VPN)"))
                        .font(theme::semibold(14.5))
                        .color(theme::text()),
                );
                small(ui, format!("состояние: {}", vpn_state.label()));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_button_busy(ui, "Установить / обновить", theme::accent(), false, installing)
                {
                    ctx.send(Command::Install(Component::SingBox));
                }
            });
        });

        if let Some(inst) = &install {
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new(inst.percent)
                    .fill(if inst.error.is_some() {
                        theme::danger()
                    } else {
                        theme::accent()
                    })
                    .desired_height(4.0),
            );
            small(ui, format!("{} · {}", inst.component, inst.message));
        }

        divider(ui);
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, "Папка данных", theme::text_dim(), false) {
                let _ = open::that(&paths.root);
            }
            if action_button(ui, "Открыть журнал", theme::text_dim(), false) {
                if let Some(log) = crate::platform::logging::latest_log(&paths.logs) {
                    let _ = open::that(log);
                } else {
                    let _ = open::that(&paths.logs);
                }
            }
            if action_button(ui, "Включить DoH (Quad9 9.9.9.9)", theme::text_dim(), false) {
                ctx.send(Command::EnableDoH);
            }
            let adv = &mut ctx.inputs.settings_advanced_open;
            if action_button(
                ui,
                if *adv { "Скрыть пути" } else { "Дополнительно" },
                theme::text_dim(),
                false,
            ) {
                *adv = !*adv;
            }
        });

        if ctx.inputs.settings_advanced_open {
            ui.add_space(8.0);
            let cfg = &mut *ctx.cfg;
            dirty |= switch(
                ui,
                &mut cfg.components.auto_update,
                "Проверять обновления sing-box при запуске",
            )
            .changed();
            ui.add_space(6.0);
            let resp = ui.add(
                egui::TextEdit::singleline(
                    cfg.components.singbox_path.get_or_insert_with(String::new),
                )
                .hint_text(paths.singbox_dir().display().to_string())
                .desired_width(f32::INFINITY),
            );
            if resp.lost_focus() {
                if cfg.components.singbox_path.as_deref() == Some("") {
                    cfg.components.singbox_path = None;
                }
                dirty = true;
            }
            small(ui, format!("конфиг: {}", paths.config.display()));
        }
    });
    ui.add_space(10.0);

    // 5. О приложении и версия.
    let app_upd = s.app_update.clone();
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let dot_col = match &app_upd {
                Some(AppUpdateState::Available { .. })
                | Some(AppUpdateState::Downloading { .. }) => theme::warn(),
                Some(AppUpdateState::ReadyToRestart { .. }) => theme::accent(),
                Some(AppUpdateState::Failed { .. }) => theme::danger(),
                None => theme::ok(),
            };
            status_dot(ui, dot_col);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(format!("BLOKIROVKA v{}", env!("CARGO_PKG_VERSION")))
                        .font(theme::semibold(14.5))
                        .color(theme::text()),
                );
                match &app_upd {
                    Some(AppUpdateState::Available { version, .. }) => {
                        small(ui, format!("доступна новая версия v{version}"));
                    }
                    Some(AppUpdateState::Downloading { version, pct }) => {
                        small(ui, format!("загружаю обновление v{version}… {pct}%"));
                    }
                    Some(AppUpdateState::ReadyToRestart { version, .. }) => {
                        small(ui, format!("обновление v{version} готово к установке"));
                    }
                    Some(AppUpdateState::Failed { version, error, .. }) => {
                        small(ui, format!("ошибка загрузки v{version}: {error}"));
                    }
                    None => {
                        small(ui, "текущая установленная версия");
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &app_upd {
                    Some(AppUpdateState::Available { .. }) => {
                        if action_button(ui, "Загрузить", theme::accent(), true) {
                            ctx.send(Command::DownloadAppUpdate);
                            ctx.toast("Загружаю обновление…");
                        }
                    }
                    Some(AppUpdateState::Downloading { pct, .. }) => {
                        let bar = egui::ProgressBar::new(*pct as f32 / 100.0)
                            .desired_width(110.0)
                            .fill(theme::accent());
                        ui.add(bar);
                    }
                    Some(AppUpdateState::ReadyToRestart { .. }) => {
                        if action_button(ui, "Перезагрузить", theme::accent(), true) {
                            ctx.send(Command::RestartForAppUpdate);
                        }
                    }
                    Some(AppUpdateState::Failed { .. }) => {
                        if action_button(ui, "Повторить", theme::warn(), true) {
                            ctx.send(Command::DownloadAppUpdate);
                        }
                    }
                    None => {
                        if action_button(ui, "Проверить обновления", theme::text_dim(), false) {
                            ctx.send(Command::CheckAppUpdate { manual: true });
                            ctx.toast("Проверяю наличие обновлений…");
                        }
                    }
                }
            });
        });
    });

    if do_restart {
        ctx.cfg.ui.always_admin = true;
        let _ = ctx.cfg.save(&paths);
        ctx.save();
        match crate::platform::elevate::restart() {
            Ok(()) => {
                ctx.toast("Подтвердите запрос UAC - права запомнятся");
                std::thread::sleep(std::time::Duration::from_millis(250));
                crate::platform::sysproxy::clear();
                crate::platform::sysproxy::clear_split_dns();
                std::process::exit(0);
            }
            Err(err) => {
                ctx.toast(format!("Не удалось запросить права: {err}"));
            }
        }
    } else if dirty {
        ctx.save();
        if fast_toast {
            ctx.toast("Высокий приоритет автозапуска установлен");
        }
    }
}
