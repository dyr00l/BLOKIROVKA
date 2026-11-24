#![windows_subsystem = "windows"]
// Внутренние модули держат полный набор операций подсистем (часть используется
// только тестами или будущими экранами), поэтому мёртвый код здесь ожидаем.
#![allow(dead_code)]

//! BLOKIROVKA — один трей-агент вместо VPN, Zapret и TgWsProxy.

mod app;
mod components;
mod core;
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

    // Постоянные права: после первого повышения создана задача Планировщика.
    // Обычный запуск лишь просит её выполнить — Windows поднимает процесс
    // с правами администратора без запроса UAC.
    if !elevated && !silent && !multi && !platform::winapi::is_admin() {
        if platform::elevate::is_ready(&paths.runtime) {
            match platform::elevate::run_launch_task() {
                Ok(()) => {
                    tracing::info!(
                        "передаю запуск задаче Планировщика — приложение стартует с правами"
                    );
                    return Ok(());
                }
                Err(err) => tracing::warn!(
                    "не удалось запустить с правами ({err:#}) — продолжаю без прав"
                ),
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
            tracing::info!("приложение уже запущено — показываю окно первого экземпляра");
            if !platform::winapi::show_window_by_title("BLOKIROVKA") {
                tracing::warn!("не удалось найти окно первого экземпляра");
            }
            return Ok(());
        }
    };

    let cfg = match AppConfig::load_or_create(&paths) {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::error!("конфиг не загружен, беру значения по умолчанию: {err:#}");
            AppConfig::default()
        }
    };

    if !platform::winapi::is_admin() {
        tracing::warn!("нет прав администратора: TUN и winws недоступны");
    } else if elevated {
        tracing::info!("запуск из задачи Планировщика: права администратора без UAC");
    }

    let start_hidden = silent || cfg.ui.start_minimized;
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
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, paths, cfg, start_hidden)))),
    );

    // Даём движку мгновение дописать состояние и остановить процессы.
    std::thread::sleep(Duration::from_millis(350));
    tracing::info!("приложение завершено");
    result
}

fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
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
            "нет (TUN и winws не смогут работать)"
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

    match components::zapret::resolve(
        cfg.components.zapret_path.as_deref(),
        &paths.zapret_dir(),
    ) {
        Some(install) => {
            say!(
                "Zapret: {} · стратегий {}",
                install.winws.display(),
                install.strategies.len()
            );
            if install.strategies.is_empty() {
                ok = false;
                say!("  ошибка: в сборке нет .bat стратегий");
            }
            if !install.skipped.is_empty() {
                say!("  пропущено .bat: {}", install.skipped.len());
                for note in install.skipped.iter().take(3) {
                    say!("    {note}");
                }
            }
            if let Some(id) = cfg.dpi.strategy.as_deref() {
                if install.find_strategy(id).is_none() {
                    ok = false;
                    say!("  ошибка: стратегия «{id}» не найдена в сборке");
                } else {
                    say!("  выбранная стратегия: {id}");
                }
            }
        }
        None => {
            ok = false;
            say!("Zapret: winws.exe не найден (установите в Настройках)");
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
                say!("  внимание: wintun.dll не найден — TUN отключён, останется локальный прокси");
                params.tunnel = false;
            }
            let dir = paths.runtime.join("singbox");
            let _ = std::fs::create_dir_all(&dir);
            let config_path = dir.join("check-config.json");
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

    match components::tgws::resolve(cfg.components.tgws_path.as_deref(), &paths.tgws_dir()) {
        Some(install) => {
            say!("TgWsProxy: {}", install.exe.display());
            let path = components::tgws::config_path(&install.exe);
            say!(
                "  конфиг Telegram: {} ({})",
                path.display(),
                if path.exists() { "есть" } else { "будет создан" }
            );
        }
        None => {
            say!("TgWsProxy: не найден (Telegram-прокси будет недоступен)");
        }
    }

    let report_path = paths.root.join("check-report.txt");
    let _ = std::fs::write(&report_path, lines.join("\r\n") + "\r\n");
    say!("итог: {}", if ok { "всё готово" } else { "есть проблемы" });
    say!("отчёт: {}", report_path.display());
    if ok { 0 } else { 2 }
}

