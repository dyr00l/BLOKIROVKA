//! Повышение прав: одноразовый перезапуск через UAC и постоянный запуск
//! с правами администратора без запроса UAC.
//!
//! Сам процесс не может повысить свои права. Первый раз пользователь
//! подтверждает UAC (PowerShell `Start-Process -Verb RunAs`), а уже повышенный
//! экземпляр создаёт задачу Планировщика `Blokirovka\Launch` с RunLevel
//! `HighestAvailable` и без триггеров. Дальше обычный (неповышенный) запуск
//! просто просит Планировщик выполнить эту задачу - Windows поднимает процесс
//! с правами администратора, не показывая UAC.
//!
//! Задача запускается только по требованию: триггеров нет, автозапуск
//! по-прежнему делает отдельная задача `Blokirovka\Autostart`.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};

use base64::Engine;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Задача «запустить с правами по требованию» (без триггеров).
pub const LAUNCH_TASK: &str = r"Blokirovka\Launch";
/// Задача быстрого автозапуска при входе в Windows с высоким приоритетом.
pub const FAST_AUTOSTART_TASK: &str = r"Blokirovka\FastAutostart";
/// Файл-маркер: задача установлена. Нужен, чтобы не дёргать `schtasks`
/// на каждом обычном запуске и показывать состояние в интерфейсе.
const READY_MARKER: &str = "elevated.ready";
const FAST_READY_MARKER: &str = "fast_autostart.ready";
/// Версия шаблона задачи. Если шаблон поменялся, маркер перестаёт совпадать
/// и задача один раз пересоздаётся - без этого правки XML не доезжали бы.
const TASK_REV: &str = "v3";
const FAST_TASK_REV: &str = "fast-v1";

pub fn restart() -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let path = exe.display().to_string().replace('\'', "''");
    let script = format!(
        "Start-Sleep -Milliseconds 1400; Start-Process -FilePath '{path}' -Verb RunAs"
    );
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

/// Постоянная папка установки: на неё всегда смотрят задачи Планировщика
/// и ярлык в «Пуске», поэтому поиск Windows запускает последнюю сборку.
pub const INSTALL_DIR: &str = "Programs\\BLOKIROVKA";

/// Путь к exe, который прописывается в задачи Планировщика и автозапуск.
///
/// Какой бы exe ни запустили (из `%TEMP%`, из `target\release`, из папки
/// установки), он синхронизируется в `%LOCALAPPDATA%\{INSTALL_DIR}`, и
/// возвращается именно установленный путь. Без этого поиск Windows запускал
/// бы устаревшую копию: задачи один раз привязались к старому билду и жили
/// своей жизнью. Portable-режим (`portable.flag` рядом с exe) не трогаем -
/// там данные лежат рядом с exe, и копия сломала бы это поведение.
pub fn install_exe() -> anyhow::Result<PathBuf> {
    let current = std::env::current_exe().context("не удалось определить путь приложения")?;
    if current.to_string_lossy().to_lowercase().contains(&INSTALL_DIR.to_lowercase()) {
        return Ok(current);
    }
    if is_portable(&current) {
        return Ok(current);
    }
    let Some(target) = installed_target(&current) else {
        return Ok(current);
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("не удалось создать {}", parent.display()))?;
    }
    if target != current && exe_is_newer(&current, &target) {
        match copy_over(&current, &target) {
            Ok(()) => {
                tracing::info!(
                    "установленную копию обновил: {} → {}",
                    current.display(),
                    target.display()
                );
                sync_divert_files(current.parent(), target.parent());
            }
            Err(err) => tracing::warn!(
                "не удалось обновить установленную копию {}: {err}",
                target.display()
            ),
        }
    } else {
        // Драйвер и DLL могли появиться позже самой копии.
        sync_divert_files(current.parent(), target.parent());
    }
    Ok(target)
}

fn installed_target(current: &Path) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let name = current.file_name()?;
    Some(
        PathBuf::from(local)
            .join(INSTALL_DIR)
            .join(name),
    )
}

fn is_portable(exe: &Path) -> bool {
    exe.parent()
        .map(|dir| dir.join("portable.flag").exists())
        .unwrap_or(false)
}

/// Установленную копию нужно обновить? Сравниваем размер и время: stat -
/// дешёвый, а содержимое одной и той же сборки совпадает.
fn exe_is_newer(current: &Path, target: &Path) -> bool {
    match (std::fs::metadata(current), std::fs::metadata(target)) {
        (Ok(src), Ok(dst)) => {
            src.len() != dst.len() || src.modified().ok() > dst.modified().ok()
        }
        (Ok(_), _) => true,
        _ => false,
    }
}

/// Копирует exe поверх установленной копии. Пока старый экземпляр работает,
/// Windows запрещает перезапись, но разрешает переименование: сдвигаем
/// работающий файл в `*.prev.exe` и кладём новый на его место.
fn copy_over(src: &Path, dst: &Path) -> std::io::Result<()> {
    if std::fs::copy(src, dst).is_ok() {
        return Ok(());
    }
    // Прямая перезапись не прошла (скорее всего, копия запущена): сдвигаем
    // работающий файл в `*.prev.exe` и кладём новый на его место.
    let prev = dst.with_extension("prev.exe");
    let _ = std::fs::remove_file(&prev);
    std::fs::rename(dst, &prev)?;
    match std::fs::copy(src, dst) {
        Ok(_) => Ok(()),
        Err(err) => {
            // Возвращаем старую копию на место: без неё задачи запустят
            // несуществующий файл.
            let _ = std::fs::rename(&prev, dst);
            Err(err)
        }
    }
}

/// WinDivert.dll и драйвер нужны рядом с установленной копией: без них
/// встроенный обход не стартует (см. HANDOFF). Копируем при отличии.
fn sync_divert_files(from: Option<&Path>, to: Option<&Path>) {
    let (Some(from), Some(to)) = (from, to) else {
        return;
    };
    if from == to {
        return;
    }
    for name in ["WinDivert.dll", "WinDivert64.sys"] {
        let src = from.join(name);
        let dst = to.join(name);
        if !src.exists() {
            continue;
        }
        let needs = match (std::fs::metadata(&src), std::fs::metadata(&dst)) {
            (Ok(s), Ok(d)) => s.len() != d.len(),
            (Ok(_), _) => true,
            _ => false,
        };
        if needs {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_has_no_triggers_and_requests_highest() {
        let xml = task_xml(Path::new(r"C:\Program Files\BLOKIROVKA\blokirovka.exe"), "S-1-5-21-1");
        assert!(xml.contains("<Triggers />"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains(r"C:\Program Files\BLOKIROVKA\blokirovka.exe"));
        assert!(xml.contains("--elevated"));
        assert!(xml.contains("InteractiveToken"));
    }

    #[test]
    fn fast_xml_has_logon_trigger_high_priority_and_silent() {
        let xml = fast_task_xml(Path::new(r"C:\Program Files\BLOKIROVKA\blokirovka.exe"), "S-1-5-21-1");
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains("<Priority>4</Priority>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("--elevated --silent"));
    }

    #[test]
    fn xml_escapes_special_characters() {
        let xml = task_xml(Path::new(r"C:\A&B\app.exe"), "S-1-5-21-1");
        assert!(xml.contains(r"C:\A&amp;B\app.exe"));
    }

    /// Обновление поверх работающего exe: старый файл переезжает в
    /// `*.prev.exe`, новый встаёт на его место - а не «отказано в доступе».
    #[test]
    fn copy_over_replaces_running_style_target() {
        let dir = std::env::temp_dir().join(format!("blokirovka-test-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("new.exe");
        let dst = dir.join("app.exe");
        std::fs::write(&src, b"new build").unwrap();
        std::fs::write(&dst, b"old build").unwrap();
        // «Занятый» файл имитировать нечем, поэтому просто проверяем
        // happy-path и результат замещения.
        copy_over(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"new build");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn newer_copy_is_detected() {
        let dir = std::env::temp_dir().join(format!("blokirovka-test-newer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.exe");
        let dst = dir.join("b.exe");
        std::fs::write(&src, b"12345").unwrap();
        std::fs::write(&dst, b"1").unwrap();
        assert!(exe_is_newer(&src, &dst), "размер отличается - надо обновить");
        std::fs::write(&dst, b"12345").unwrap();
        assert!(!exe_is_newer(&src, &dst), "совпадает - обновление не нужно");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Задача постоянного запуска уже настроена?
pub fn is_ready(runtime_dir: &Path) -> bool {
    runtime_dir.join(READY_MARKER).exists()
}

/// Настроен ли быстрый автозапуск с высоким приоритетом.
pub fn is_fast_ready(runtime_dir: &Path) -> bool {
    runtime_dir.join(FAST_READY_MARKER).exists()
}

fn marker_path(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join(READY_MARKER)
}

fn fast_marker_path(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join(FAST_READY_MARKER)
}

/// Задача уже указывает на этот exe и собрана по текущему шаблону? В маркере
/// храним ревизию и путь, а не «1», чтобы не пересоздавать задачу (`schtasks`)
/// на каждом запуске с правами.
pub fn task_is_current(runtime_dir: &Path) -> bool {
    let Ok(exe) = install_exe() else {
        return false;
    };
    marker_matches(runtime_dir, &exe)
}

/// Задача быстрого автозапуска актуальна?
pub fn fast_task_is_current(runtime_dir: &Path) -> bool {
    let Ok(exe) = install_exe() else {
        return false;
    };
    std::fs::read_to_string(fast_marker_path(runtime_dir))
        .ok()
        .as_deref()
        == Some(format!("{FAST_TASK_REV}\n{}", exe.to_string_lossy()).as_str())
}

fn marker_text(exe: &Path) -> String {
    format!("{TASK_REV}\n{}", exe.to_string_lossy())
}

fn marker_matches(runtime_dir: &Path, exe: &Path) -> bool {
    std::fs::read_to_string(marker_path(runtime_dir))
        .ok()
        .as_deref()
        == Some(marker_text(exe).as_str())
}

fn set_ready(runtime_dir: &Path, ready: bool, exe: Option<&Path>) {
    let path = marker_path(runtime_dir);
    if ready {
        let _ = std::fs::create_dir_all(runtime_dir);
        let text = match exe {
            Some(exe) => marker_text(exe),
            None => "1".into(),
        };
        let _ = std::fs::write(path, text);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

fn set_fast_ready(runtime_dir: &Path, ready: bool, exe: Option<&Path>) {
    let path = fast_marker_path(runtime_dir);
    if ready {
        let _ = std::fs::create_dir_all(runtime_dir);
        let text = match exe {
            Some(exe) => format!("{FAST_TASK_REV}\n{}", exe.to_string_lossy()),
            None => "1".into(),
        };
        let _ = std::fs::write(path, text);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

/// Создать (или обновить) задачу запуска с правами. Требует прав администратора.
pub fn install_launch_task(runtime_dir: &Path) -> anyhow::Result<()> {
    let exe = install_exe()?;
    if marker_matches(runtime_dir, &exe) {
        return Ok(());
    }
    let sid = current_sid().context("не удалось определить SID пользователя")?;
    let xml = task_xml(&exe, &sid);
    register_task(LAUNCH_TASK, &xml)?;
    set_ready(runtime_dir, true, Some(&exe));
    tracing::info!("постоянный запуск с правами администратора настроен");
    Ok(())
}

/// Создать задачу быстрого автозапуска при входе в Windows с высоким приоритетом.
pub fn install_fast_autostart_task(runtime_dir: &Path) -> anyhow::Result<()> {
    let exe = install_exe()?;
    if fast_task_is_current(runtime_dir) {
        return Ok(());
    }
    let sid = current_sid().context("не удалось определить SID пользователя")?;
    let xml = fast_task_xml(&exe, &sid);
    register_task(FAST_AUTOSTART_TASK, &xml)?;
    set_fast_ready(runtime_dir, true, Some(&exe));
    tracing::info!("быстрый автозапуск (высокий приоритет) настроен");
    Ok(())
}

/// Удалить задачу постоянного запуска (пользователь выключил опцию).
pub fn remove_launch_task(runtime_dir: &Path) -> anyhow::Result<()> {
    delete_task(LAUNCH_TASK)?;
    set_ready(runtime_dir, false, None);
    tracing::info!("постоянный запуск с правами администратора выключен");
    Ok(())
}

/// Удалить задачу быстрого автозапуска.
pub fn remove_fast_autostart_task(runtime_dir: &Path) -> anyhow::Result<()> {
    delete_task(FAST_AUTOSTART_TASK)?;
    set_fast_ready(runtime_dir, false, None);
    tracing::info!("быстрый автозапуск выключен");
    Ok(())
}

fn register_task(task_name: &str, xml: &str) -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(format!("blokirovka-task-{}.xml", std::process::id()));
    write_utf16(&path, xml)?;
    let result = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            task_name,
            "/XML",
            &path.display().to_string(),
            "/F",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = std::fs::remove_file(&path);
    let output = result.context("не удалось запустить schtasks")?;
    if !output.status.success() {
        bail!("schtasks /Create: {}", error_text(&output));
    }
    Ok(())
}

fn delete_task(task_name: &str) -> anyhow::Result<()> {
    let output = Command::new("schtasks")
        .args(["/Delete", "/TN", task_name, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("не удалось запустить schtasks")?;
    if output.status.success() {
        return Ok(());
    }
    // schtasks на русской Windows пишет в CP866 - проверяем существование задачи по коду возврата.
    let still_exists = Command::new("schtasks")
        .args(["/Query", "/TN", task_name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|q| q.status.success())
        .unwrap_or(false);
    if still_exists {
        bail!("schtasks /Delete: {}", error_text(&output));
    }
    Ok(())
}

/// Попросить Планировщик запустить задачу с правами. Без UAC.
pub fn run_launch_task() -> anyhow::Result<()> {
    let output = Command::new("schtasks")
        .args(["/Run", "/TN", LAUNCH_TASK])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("не удалось запустить schtasks")?;
    if !output.status.success() {
        bail!("schtasks /Run: {}", error_text(&output));
    }
    Ok(())
}

fn error_text(output: &std::process::Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if text.is_empty() {
        text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    }
    crate::util::strip_ansi(&text)
}

fn current_sid() -> Option<String> {
    let output = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next()?.trim().trim_end_matches(',');
    let sid = line.rsplit(',').next()?.trim().trim_matches('"');
    if sid.starts_with("S-1-") {
        Some(sid.to_string())
    } else {
        None
    }
}

fn task_xml(exe: &Path, sid: &str) -> String {
    build_task_xml(
        exe,
        sid,
        "BLOKIROVKA: запуск с правами администратора без запроса UAC",
        "<Triggers />",
        "Parallel",
        "--elevated",
    )
}

fn fast_task_xml(exe: &Path, sid: &str) -> String {
    let triggers = format!(
        "<Triggers>\n    <LogonTrigger>\n      <Enabled>true</Enabled>\n      <UserId>{sid}</UserId>\n    </LogonTrigger>\n  </Triggers>"
    );
    build_task_xml(
        exe,
        sid,
        "BLOKIROVKA: быстрый автозапуск при входе с высоким приоритетом",
        &triggers,
        "IgnoreNew",
        "--elevated --silent",
    )
}

fn build_task_xml(
    exe: &Path,
    sid: &str,
    description: &str,
    triggers: &str,
    instances_policy: &str,
    arguments: &str,
) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{description}</Description>
  </RegistrationInfo>
  {triggers}
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>{instances_policy}</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{}"</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        escape_xml(&exe.display().to_string())
    )
}

fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// `schtasks /XML` требует файл в UTF-16 LE с BOM.
fn write_utf16(path: &Path, text: &str) -> anyhow::Result<()> {
    let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(path, bytes).with_context(|| format!("запись {}", path.display()))
}
