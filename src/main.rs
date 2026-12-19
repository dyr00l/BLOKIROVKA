#![windows_subsystem = "windows"]
// Внутренние модули держат полный набор операций подсистем (часть используется
// только тестами или будущими экранами), поэтому мёртвый код здесь ожидаем.
#![allow(dead_code)]

//! BLOKIROVKA - один трей-агент вместо VPN, Zapret и TgWsProxy.

mod app;
mod components;
mod core;
mod i18n;
mod platform;
mod theme;
mod ui;
mod util;

use std::sync::Arc;
use std::time::Duration;

use core::config::AppConfig;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = args.iter().any(|a| {
        a == "--check" || a == "--version" || a == "-V" || a == "--help" || a == "-h"
    });
    if cli {
        platform::winapi::attach_parent_console();
    }
    let silent = args
        .iter()
        .any(|a| a == "--silent" || a == "--minimized" || a == "-s");
    let verbose = args.iter().any(|a| a == "--verbose" || a == "-v");

    let paths = core::config::Paths::discover();
    if let Err(err) = paths.ensure() {
        eprintln!("не удалось создать каталоги данных: {err:#}");
        return Ok(());
    }
    if let Err(err) = platform::logging::init(&paths.logs, verbose) {
        eprintln!("журнал недоступен: {err:#}");
    }
    install_panic_hook();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("BLOKIROVKA {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("BLOKIROVKA {}", env!("CARGO_PKG_VERSION"));
        println!("  --silent      запуск свёрнутым в трей");
        println!("  --check       диагностика окружения без интерфейса");
        println!("  --multi       запуск рядом с другим экземпляром (отладка)");
        println!("  --page <id>   сразу открыть экран: home, vpn, zapret, tgws, settings, logs[:вкладка]");
        println!("  --verbose     подробный журнал");
        return Ok(());
    }

    tracing::info!(
        "BLOKIROVKA {} · {} · {}",
        env!("CARGO_PKG_VERSION"),
        paths.root.display(),
        if silent { "тихий запуск" } else { "обычный запуск" }
    );

    if args.iter().any(|a| a == "--check") {
        let code = self_check(&paths);
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }

    // Отладочный флаг: позволяет запустить сборку рядом с уже работающим
    // экземпляром (например, когда старый процесс запущен с правами и его
    // нельзя закрыть из обычной сессии).
    let multi = args.iter().any(|a| a == "--multi");
    let elevated = args.iter().any(|a| a == "--elevated");
    let silent_flag = paths.runtime.join("silent.once");
    let silent = silent
        || (elevated && std::fs::remove_file(&silent_flag).is_ok());

    // Постоянные права: после первого повышения создана задача Планировщика.
    // Обычный и тихий (`HKCU\...\Run --silent`) запуск лишь просит её выполнить -
    // Windows поднимает процесс с правами администратора, не показывая UAC.
    if !elevated && !multi {
        let _ = platform::elevate::install_exe();
    }
    if !elevated && !multi && !platform::winapi::is_admin() {
        if platform::elevate::is_ready(&paths.runtime) {
            if silent {
                let _ = std::fs::write(&silent_flag, b"1");
            } else {
                let _ = std::fs::remove_file(&silent_flag);
            }
            match platform::elevate::run_launch_task() {
                Ok(()) => {
                    tracing::info!(
                        "передаю запуск задаче Планировщика - приложение стартует с правами"
                    );
                    return Ok(());
                }
                Err(err) => {
                    let _ = std::fs::remove_file(&silent_flag);
                    tracing::warn!(
                        "не удалось запустить с правами ({err:#}) - продолжаю без прав"
                    );
                }
            }
        }
    }

    let instance_name = if multi {
        "Blokirovka.SingleInstance.multi"
    } else {
        "Blokirovka.SingleInstance"
    };
    let instance = if multi {
        platform::single_instance::SingleInstance::acquire(instance_name)
    } else {
        // Повышенный экземпляр может стартовать раньше, чем завершится
        // процесс, который его запустил: коротко ждём освобождения мьютекса.
        platform::single_instance::SingleInstance::acquire_wait(
            instance_name,
            Duration::from_millis(1500),
        )
    };
    let _instance = match instance {
        Some(instance) => instance,
        None => {
            tracing::info!("приложение уже запущено - показываю окно первого экземпляра");
            if !platform::winapi::show_window_by_title("BLOKIROVKA") {
                tracing::warn!("не удалось найти окно первого экземпляра");
            }
            return Ok(());
        }
    };

    let cfg = match AppConfig::load_or_create(&paths) {
        Ok(cfg) => cfg,
        Err(err) => {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            tracing::error!("конфиг не загружен: {err:#}");
            let message: Vec<u16> = format!(
                "Не удалось загрузить настройки.\n{err:#}\n\nПроверьте файл {} и запустите приложение снова.\0",
                paths.config.display()
            ).encode_utf16().collect();
            let title: Vec<u16> = "BLOKIROVKA\0".encode_utf16().collect();
            // Окно приложения ещё не создано. Обе строки живут до закрытия диалога.
            unsafe {
                MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_ICONERROR | MB_OK);
            }
            return Ok(());
        }
    };

    if !platform::winapi::is_admin() {
        tracing::warn!("нет прав администратора: TUN и обход DPI недоступны");
    } else if elevated {
        tracing::info!("запуск из задачи Планировщика: права администратора без UAC");
    }

    // Тему Windows читаем до окна: от неё зависят палитра и акцент.
    theme::refresh_theme();

    let start_hidden = silent;
    // Отладочный флаг: сразу открыть нужный экран (--page zapret, --page tgws:2).
    let start_page = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .and_then(|value| {
            let (id, tab) = match value.split_once(':') {
                Some((id, tab)) => (id, tab.parse::<usize>().ok()),
                None => (value.as_str(), None),
            };
            ui::Screen::from_id(id).map(|screen| (screen, tab))
        });
    let width = cfg.ui.window_width.clamp(940.0, 3840.0);
    let height = cfg.ui.window_height.clamp(660.0, 2160.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([width, height])
            .with_min_inner_size([940.0, 660.0])
            .with_decorations(false)
            .with_transparent(false)
            .with_maximized(cfg.ui.window_maximized)
            .with_visible(!start_hidden)
            .with_title("BLOKIROVKA")
            .with_icon(Arc::new(platform::icon::app_icon(128))),
        renderer: eframe::Renderer::Glow,
        vsync: true,
        run_and_return: true,
        ..Default::default()
    };

    let result = eframe::run_native(
        "BLOKIROVKA",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                paths,
                cfg,
                start_hidden,
                start_page,
            )))
        }),
    );

    // Даём движку время дописать состояние и остановить процессы.
    std::thread::sleep(Duration::from_millis(1000));
    platform::sysproxy::clear();
    platform::sysproxy::clear_split_dns();
    tracing::info!("приложение завершено");
    result
}

fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        platform::sysproxy::clear();
        platform::sysproxy::clear_split_dns();
        tracing::error!("паника: {info}");
        default(info);
    }));
}

/// Диагностика окружения без запуска интерфейса: `blokirovka --check`.
fn self_check(paths: &core::config::Paths) -> i32 {
    let mut lines: Vec<String> = Vec::new();
    let mut ok = true;
    macro_rules! say {
        ($($arg:tt)*) => {{
            let line = format!($($arg)*);
            println!("{line}");
            lines.push(line);
        }};
    }

    let cfg = AppConfig::load_or_create(paths).unwrap_or_else(|err| {
        ok = false;
        say!("конфиг не загружен: {err:#}");
        AppConfig::default()
    });

    say!("BLOKIROVKA {}", env!("CARGO_PKG_VERSION"));
    say!("данные: {}", paths.root.display());
    say!(
        "сеть: {}",
        core::network::friendly_name(&core::network::current_id())
    );
    say!(
        "права администратора: {}",
        if platform::winapi::is_admin() {
            "да"
        } else {
            "нет (TUN и обход DPI не смогут работать)"
        }
    );
    say!(
        "постоянный запуск с правами: {}",
        if platform::elevate::is_ready(&paths.runtime) {
            "настроен (без UAC)"
        } else {
            "не настроен"
        }
    );

    // Обход DPI встроен в процесс: проверяем драйвер WinDivert и профиль,
    // а не внешний winws.exe.
    {
        let driver = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("WinDivert64.sys")));
        match driver {
            Some(path) if path.exists() => {
                say!(
                    "Zapret: встроен · профилей {}",
                    components::dpi_native::PROFILES.len()
                );
            }
            Some(path) => {
                ok = false;
                say!("Zapret: нет {} (встроенный обход не запустится)", path.display());
            }
            None => {
                ok = false;
                say!("Zapret: не удалось определить каталог приложения");
            }
        }
        let id = cfg
            .dpi
            .strategy
            .as_deref()
            .unwrap_or(components::dpi_native::default_profile_id());
        // С Flowseal профили - это батники пакета, а не встроенный набор:
        // проверяем по пакету, если он есть.
        let flowseal = components::flowseal::find_pack(None);
        let flowseal_ok = flowseal
            .as_ref()
            .map(|pack| components::flowseal::profiles(pack).iter().any(|p| p == id))
            .unwrap_or(false);
        if flowseal_ok {
            say!(
                "  профиль: {} (Flowseal)",
                components::flowseal::display_name(id)
            );
        } else {
            match components::dpi_native::profile(id) {
                Some(profile) => say!("  профиль: {} ({})", profile.name, profile.id),
                None => {
                    ok = false;
                    say!("  ошибка: профиль «{id}» неизвестен");
                }
            }
        }
    }

    let outbound = cfg
        .vpn
        .selected_server
        .as_ref()
        .and_then(|id| cfg.servers.iter().find(|s| &s.id == id))
        .and_then(|s| components::subscription::parse_link(&s.raw_link).ok())
        .map(|p| p.outbound)
        .or_else(|| {
            say!("VPN: сервер не выбран, проверяю конфиг на тестовом outbound");
            Some(serde_json::json!({
                "type": "vless",
                "server": "example.com",
                "server_port": 443,
                "uuid": "11111111-2222-3333-4444-555555555555",
            }))
        });

    match components::singbox::resolve(
        cfg.components.singbox_path.as_deref(),
        &paths.singbox_dir(),
    ) {
        Some(install) => {
            say!("sing-box: {}", install.exe.display());
            let mut params = components::singbox::ConfigParams::from_config(&cfg, outbound);
            if params.tunnel && install.wintun.is_none() {
                say!("  внимание: wintun.dll не найден - TUN отключён, останется локальный прокси");
                params.tunnel = false;
            }
            let dir = paths.runtime.join("singbox");
            let _ = std::fs::create_dir_all(&dir);
            let config_path = dir.join(format!("check-{}.json", std::process::id()));
            let value = components::singbox::build_config(&params);
            match components::singbox::write_config(&config_path, &value) {
                Ok(()) => {
                    say!("  конфиг: {}", config_path.display());
                    let check = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string())
                        .and_then(|rt| {
                            rt.block_on(components::singbox::validate(&install.exe, &config_path))
                        });
                    if std::fs::remove_file(&config_path).is_err() {
                        ok = false;
                        say!("  не удалось удалить временный конфиг проверки");
                    }
                    match check {
                        Ok(()) => say!("  проверка схемы: ок"),
                        Err(err) => {
                            ok = false;
                            say!("  ошибка схемы: {err}");
                        }
                    }
                }
                Err(err) => {
                    ok = false;
                    say!("  не удалось записать конфиг: {err:#}");
                }
            }
        }
        None => {
            ok = false;
            say!("sing-box: не найден (установите в Настройках)");
        }
    }

    say!("TgWsProxy: встроен в BLOKIROVKA (нативный Rust, отдельного процесса нет)");

    let report_path = paths.root.join("check-report.txt");
    say!("итог: {}", if ok { "всё готово" } else { "есть проблемы" });
    if let Err(err) = std::fs::write(&report_path, lines.join("\r\n") + "\r\n") {
        eprintln!("не удалось записать отчёт: {err}");
        return 2;
    }
    say!("отчёт: {}", report_path.display());
    if ok { 0 } else { 2 }
}

