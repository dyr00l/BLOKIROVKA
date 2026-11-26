//! Повышение прав: одноразовый перезапуск через UAC и постоянный запуск
//! с правами администратора без запроса UAC.
//!
//! Сам процесс не может повысить свои права. Первый раз пользователь
//! подтверждает UAC (PowerShell `Start-Process -Verb RunAs`), а уже повышенный
//! экземпляр создаёт задачу Планировщика `Blokirovka\Launch` с RunLevel
//! `HighestAvailable` и без триггеров. Дальше обычный (неповышенный) запуск
//! просто просит Планировщик выполнить эту задачу — Windows поднимает процесс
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
/// Файл-маркер: задача установлена. Нужен, чтобы не дёргать `schtasks`
/// на каждом обычном запуске и показывать состояние в интерфейсе.
const READY_MARKER: &str = "elevated.ready";
/// Версия шаблона задачи. Если шаблон поменялся, маркер перестаёт совпадать
/// и задача один раз пересоздаётся — без этого правки XML не доезжали бы.
const TASK_REV: &str = "v2";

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

/// Путь к exe, который прописывается в задачи Планировщика и автозапуск.
///
/// Из `%TEMP%` задачи ставить нельзя: Windows чистит временные файлы, и
/// автозапуск начинает указывать на удалённую или устаревшую сборку. Именно
/// так и вышло: задача `Blokirovka\Launch` держала копию из Temp, ярлык в
/// «Пуске» — новую сборку, и поиск Windows запускал старый билд. Если exe
/// запущен из временной папки, берём постоянную `%LOCALAPPDATA%\Programs\BLOKIROVKA`
/// и при необходимости кладём туда копию.
pub fn install_exe() -> anyhow::Result<PathBuf> {
    let current = std::env::current_exe().context("не удалось определить путь приложения")?;
    if !is_temp_path(&current) {
        return Ok(current);
    }
    let local = std::env::var_os("LOCALAPPDATA").context("нет переменной LOCALAPPDATA")?;
    let dir = PathBuf::from(local).join("Programs").join("BLOKIROVKA");
    std::fs::create_dir_all(&dir).context("не удалось создать папку установки")?;
    let name = current.file_name().context("у пути нет имени файла")?;
    let target = dir.join(name);
    // Копию обновляем только если она старше запущенной, иначе старая
    // сборка из Temp затрёт новую установленную.
    let newer = match (std::fs::metadata(&current), std::fs::metadata(&target)) {
        (Ok(src), Ok(dst)) => src.modified().ok() > dst.modified().ok(),
        _ => true,
    };
    if newer {
        let _ = std::fs::copy(&current, &target);
    }
    if target.exists() {
        tracing::info!(
            "запуск из временной папки: задачи настраиваю на {}",
            target.display()
        );
        Ok(target)
    } else {
        Ok(current)
    }
}

fn is_temp_path(path: &Path) -> bool {
    path.components().any(|part| {
        part.as_os_str()
            .to_str()
            .is_some_and(|text| text.eq_ignore_ascii_case("temp"))
    })
}

/// Задача постоянного запуска уже настроена?
pub fn is_ready(runtime_dir: &Path) -> bool {
    runtime_dir.join(READY_MARKER).exists()
}

fn marker_path(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join(READY_MARKER)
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

/// Создать (или обновить) задачу запуска с правами. Требует прав администратора.
pub fn install_launch_task(runtime_dir: &Path) -> anyhow::Result<()> {
    let exe = install_exe()?;
    if marker_matches(runtime_dir, &exe) {
        return Ok(());
    }
    let sid = current_sid().context("не удалось определить SID пользователя")?;
    let xml = task_xml(&exe, &sid);
    let path = std::env::temp_dir().join(format!("blokirovka-launch-{}.xml", std::process::id()));
    write_utf16(&path, &xml)?;
    let result = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            LAUNCH_TASK,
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
    set_ready(runtime_dir, true, Some(&exe));
    tracing::info!("постоянный запуск с правами администратора настроен");
    Ok(())
}

/// Удалить задачу постоянного запуска (пользователь выключил опцию).
pub fn remove_launch_task(runtime_dir: &Path) -> anyhow::Result<()> {
    let output = Command::new("schtasks")
        .args(["/Delete", "/TN", LAUNCH_TASK, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("не удалось запустить schtasks")?;
    // «Задача не найдена» — это нормально, просто снимаем маркер.
    if output.status.success() {
        set_ready(runtime_dir, false, None);
        tracing::info!("постоянный запуск с правами администратора выключен");
        return Ok(());
    }
    let text = error_text(&output);
    let lower = text.to_lowercase();
    if lower.contains("отказано") || lower.contains("доступ") || lower.contains("denied") {
        bail!("schtasks /Delete: {text}");
    }
    set_ready(runtime_dir, false, None);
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
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>BLOKIROVKA: запуск с правами администратора без запроса UAC</Description>
  </RegistrationInfo>
  <Triggers />
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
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
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{}"</Command>
      <Arguments>--elevated</Arguments>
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
    fn xml_escapes_special_characters() {
        let xml = task_xml(Path::new(r"C:\A&B\app.exe"), "S-1-5-21-1");
        assert!(xml.contains(r"C:\A&amp;B\app.exe"));
    }
}
