//! Автозапуск: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, чтобы
//! приложение было видно в «Диспетчере задач → Автозагрузка» и отключалось
//! там напрямую (повышение прав подхватывается через `silent.once` + Планировщик).

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use winreg::RegKey;
use winreg::RegValue;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE, REG_BINARY};

const LEGACY_TASK_NAME: &str = r"Blokirovka\Autostart";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const RUN_VALUE: &str = "BLOKIROVKA";
const LEGACY_RUN_VALUE: &str = "Blokirovka";

pub fn is_enabled() -> bool {
    (run_value(RUN_VALUE).is_some() || run_value(LEGACY_RUN_VALUE).is_some())
        && !is_task_manager_disabled()
}

/// Возвращает true, если пользователь отключил автозагрузку через Диспетчер задач
/// (`Explorer\StartupApproved\Run`: нечётный первый байт - 0x03/0x01/0x05).
pub fn is_task_manager_disabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey(APPROVED_KEY) else {
        return false;
    };
    for name in [RUN_VALUE, LEGACY_RUN_VALUE] {
        if let Ok(raw) = key.get_raw_value(name) {
            if let Some(&first) = raw.bytes.first() {
                if first & 1 == 1 {
                    return true;
                }
            }
        }
    }
    false
}

fn exe_path() -> anyhow::Result<std::path::PathBuf> {
    // Путь общий с задачей повышения прав: из `%TEMP%` автозапуск не ставим.
    crate::platform::elevate::install_exe()
}

/// Синхронизирует запись `HKCU\...\Run`, если автозапуск включён и не выключен
/// пользователем в Диспетчере задач. При включённом быстром автозапуске
/// (`Blokirovka\FastAutostart`) убирает медленную запись из `HKCU\Run`,
/// чтобы Explorer не запускал дубль по очереди после остальных программ.
pub fn ensure(fast_autostart: bool, runtime_dir: &Path) {
    if fast_autostart && crate::platform::elevate::is_fast_ready(runtime_dir) {
        let _ = remove_named_run_value(LEGACY_RUN_VALUE);
        let _ = remove_named_run_value(RUN_VALUE);
        let _ = std::fs::remove_file(runtime_dir.join("autostart.stamp"));
        return;
    }
    if is_task_manager_disabled() {
        delete_legacy_task();
        return;
    }
    let stamp = runtime_dir.join("autostart.stamp");
    let expected = match exe_path() {
        Ok(exe) => format!("run-v2\n{}", exe.display()),
        Err(_) => return,
    };
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(expected.as_str())
        && run_value(RUN_VALUE).is_some()
    {
        return;
    }

    if enable().is_ok() {
        let _ = std::fs::create_dir_all(runtime_dir);
        let _ = std::fs::write(stamp, expected);
    }
}

pub fn enable() -> anyhow::Result<()> {
    let exe = exe_path()?;
    let cmd = format!("\"{}\" --silent", exe.display());
    // Убираем скрытую задачу Планировщика: автозапуск через неё не виден и не
    // отключается в Диспетчере задач.
    delete_legacy_task();
    let _ = remove_named_run_value(LEGACY_RUN_VALUE);
    set_run_value(&cmd)?;
    set_startup_approved(true);
    Ok(())
}

pub fn disable() -> anyhow::Result<()> {
    delete_legacy_task();
    let _ = remove_named_run_value(LEGACY_RUN_VALUE);
    remove_named_run_value(RUN_VALUE)
}

fn delete_legacy_task() {
    let _ = Command::new("schtasks")
        .args(["/Delete", "/TN", LEGACY_TASK_NAME, "/F"])
        .creation_flags(0x0800_0000)
        .output();
}

fn set_run_value(cmd: &str) -> anyhow::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY)?;
    key.set_value(RUN_VALUE, &cmd)?;
    Ok(())
}

fn set_startup_approved(enabled: bool) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok((key, _)) = hkcu.create_subkey(APPROVED_KEY) else {
        return;
    };
    let flag = if enabled { 0x02u8 } else { 0x03u8 };
    let val = RegValue {
        bytes: vec![flag, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].into(),
        vtype: REG_BINARY,
    };
    let _ = key.set_raw_value(RUN_VALUE, &val);
}

fn remove_named_run_value(name: &str) -> anyhow::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = match hkcu.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
        Ok(k) => k,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    match key.delete_value(name) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn run_value(name: &str) -> Option<String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey(RUN_KEY).ok()?;
    key.get_value::<String, _>(name).ok()
}
