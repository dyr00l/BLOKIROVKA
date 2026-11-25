//! Автозапуск: Планировщик задач (без UAC) с fallback на HKCU\Run.

use std::os::windows::process::CommandExt;
use std::process::Command;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const TASK_NAME: &str = r"Blokirovka\Autostart";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Blokirovka";

pub fn is_enabled() -> bool {
    task_exists() || run_value().is_some()
}

fn exe_path() -> anyhow::Result<std::path::PathBuf> {
    // Путь общий с задачей повышения прав: из `%TEMP%` автозапуск не ставим.
    crate::platform::elevate::install_exe()
}

pub fn ensure(admin: bool) {
    // Без прав задача с HIGHEST не создастся — остаётся HKCU\Run.
    // С правами пересоздаём задачу каждый раз: так обновляется путь к exe,
    // если пользователь перенёс или переустановил приложение.
    if admin {
        let _ = enable();
    } else if !is_enabled() {
        let _ = enable();
    }
}

pub fn enable() -> anyhow::Result<()> {
    let exe = exe_path()?;
    let tr = format!("\"{}\" --silent", exe.display());
    let status = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            TASK_NAME,
            "/TR",
            &tr,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])
        .creation_flags(0x0800_0000)
        .status()?;
    if status.success() && task_exists() {
        // Задача создана — реестровую запись убираем, чтобы не было двух запусков.
        let _ = remove_run_value();
        return Ok(());
    }
    set_run_value(&tr)
}

pub fn disable() -> anyhow::Result<()> {
    let _ = Command::new("schtasks")
        .args(["/Delete", "/TN", TASK_NAME, "/F"])
        .creation_flags(0x0800_0000)
        .status();
    remove_run_value()
}

fn task_exists() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn set_run_value(cmd: &str) -> anyhow::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY)?;
    key.set_value(RUN_VALUE, &cmd)?;
    Ok(())
}

fn remove_run_value() -> anyhow::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE)?;
    match key.delete_value(RUN_VALUE) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn run_value() -> Option<String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey(RUN_KEY).ok()?;
    key.get_value::<String, _>(RUN_VALUE).ok()
}
