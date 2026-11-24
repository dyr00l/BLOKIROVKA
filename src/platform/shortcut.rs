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
const STAMP: &str = "shortcut.txt";

pub fn ensure_start_menu(runtime_dir: &Path) -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("не удалось определить путь приложения")?;
    let target = start_menu_dir()?.join(SHORTCUT_NAME);
    let stamp = runtime_dir.join(STAMP);
    let current = exe.to_string_lossy().to_string();
    if target.exists() && std::fs::read_to_string(&stamp).ok().as_deref() == Some(current.as_str())
    {
        return Ok(());
    }

    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');\
         $s.TargetPath='{}';\
         $s.WorkingDirectory='{}';\
         $s.IconLocation='{},0';\
         $s.Description='BLOKIROVKA';\
         $s.Save()",
        quote(&target.display().to_string()),
        quote(&current),
        quote(&exe.parent().unwrap_or(Path::new(".")).display().to_string()),
        quote(&current),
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
    let _ = std::fs::write(stamp, current);
    tracing::info!("ярлык в меню «Пуск» обновлён");
    Ok(())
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
