//! Логи: файл с ротацией + консоль в debug-сборке.

use std::path::Path;

use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

pub fn init(logs_dir: &Path, verbose: bool) -> anyhow::Result<()> {
    std::fs::create_dir_all(logs_dir)?;
    let file_appender = tracing_appender::rolling::daily(logs_dir, "blokirovka.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    // Гард живёт до конца процесса — утечка намеренная.
    std::mem::forget(guard);

    let level = if verbose { "debug" } else { "info" };
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("blokirovka={level},warn")));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(false);

    let registry = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer);
    // В release консоли нет (windows_subsystem = "windows"), слой не нужен.
    #[cfg(debug_assertions)]
    let registry = registry.with(
        tracing_subscriber::fmt::layer()
            .with_ansi(true)
            .with_target(false),
    );
    registry.try_init()?;
    Ok(())
}

/// Строка последнего лог-файла для кнопки «Открыть журнал».
pub fn latest_log(logs_dir: &Path) -> Option<std::path::PathBuf> {
    let mut best: Option<(String, std::path::PathBuf)> = None;
    for entry in std::fs::read_dir(logs_dir).ok()?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("blokirovka.log") {
            continue;
        }
        if best.as_ref().map(|(n, _)| name > *n).unwrap_or(true) {
            best = Some((name, path));
        }
    }
    best.map(|(_, p)| p)
}
