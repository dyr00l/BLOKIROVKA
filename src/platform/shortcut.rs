//! Ярлык в меню «Пуск»: без него Windows Search не находит приложение,
//! и пользователь не может запустить его из поиска.
//!
//! Ярлык указывает на обычный (неповышенный) exe. Если постоянные права
//! настроены, такой запуск сам передаёт управление задаче Планировщика
//! (`platform::elevate`), поэтому ярлык не требует «Запуск от имени
//! администратора».

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;
use base64::Engine;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SHORTCUT_NAME: &str = "BLOKIROVKA.lnk";
const STAMP: &str = "shortcut_v2.txt";

pub fn ensure_start_menu(runtime_dir: &Path) -> anyhow::Result<()> {
    // Ярлык всегда указывает на установленную копию: `install_exe` синхронизирует
    // туда запущенный exe, поэтому поиск Windows открывает последнюю сборку,
    // а не тот путь, откуда приложение запустили прямо сейчас.
    let exe = crate::platform::elevate::install_exe()
        .context("не удалось определить путь установленного приложения")?;
    let target = start_menu_dir()?.join(SHORTCUT_NAME);
    let stamp = runtime_dir.join(STAMP);
    let current = exe.to_string_lossy().to_string();
    let fp = exe_fingerprint(&exe, &current);
    if target.exists() && std::fs::read_to_string(&stamp).ok().as_deref() == Some(fp.as_str()) {
        return Ok(());
    }

    let script = format!(
        "$d='{dir}';$t='{target}';\
         $w=New-Object -ComObject WScript.Shell;\
         Get-ChildItem $d -Filter '*.lnk' | ForEach-Object {{ \
             if ($_.FullName -ne $t) {{ \
                 $x=$w.CreateShortcut($_.FullName); \
                 if ($x.TargetPath -like '*blokirovka.exe') {{ Remove-Item $_.FullName -Force }} \
             }} \
         }};\
         $s=$w.CreateShortcut($t);\
         $s.TargetPath='{exe}';\
         $s.WorkingDirectory='{dir_exe}';\
         $s.IconLocation='{exe},0';\
         $s.Description='BLOKIROVKA';\
         $s.Save()",
        dir = quote(&start_menu_dir()?.display().to_string()),
        target = quote(&target.display().to_string()),
        exe = quote(&current),
        dir_exe = quote(&exe.parent().unwrap_or(Path::new(".")).display().to_string()),
    );
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("не удалось запустить powershell")?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("ярлык не создан: {}", crate::util::strip_ansi(text.trim()));
    }
    let _ = std::fs::create_dir_all(runtime_dir);
    let _ = std::fs::write(stamp, fp);
    // Освежаем кэш иконок Windows, чтобы новая иконка ярлыка/поиска/панели задач показалась сразу.
    let _ = Command::new("ie4uinit.exe")
        .arg("-ClearIconCache")
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("ie4uinit.exe")
        .arg("-show")
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    tracing::info!("ярлык в меню «Пуск» обновлён");
    Ok(())
}

fn exe_fingerprint(exe: &Path, path_str: &str) -> String {
    let meta = std::fs::metadata(exe).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{path_str}|{len}|{mtime}")
}

fn start_menu_dir() -> anyhow::Result<PathBuf> {
    let appdata = std::env::var_os("APPDATA").context("APPDATA не задан")?;
    Ok(PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs"))
}

fn quote(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(quote(r"C:\O'Brien\app.exe"), r"C:\O''Brien\app.exe");
    }
}
