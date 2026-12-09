//! Проверка «как в браузере»: настоящий браузер в фоновом режиме открывает
//! страницу, и мы смотрим, загрузилась ли она за отведённое время.
//!
//! Зачем: рукопожатие из нашей программы и реальный браузер - разные вещи
//! (другой ClientHello, QUIC, объём данных). Профиль обхода, «прошедший» нашу
//! техническую пробу, в браузере мог не открывать YouTube и Discord. Здесь
//! критерий тот же, что у человека: страница открылась в настоящем браузере.
//!
//! Браузер - системный Edge (есть на каждой Windows 10/11), запасной - Chrome.
//! Запускается один раз на проверку, без окна, с одноразовым профилем,
//! в Job Object - при выходе приложения он гарантированно завершается.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Читаем не больше: DOM YouTube занимает 1–2 МБ.
const MAX_DOM: u64 = 6 * 1024 * 1024;

fn browser_exe() -> Option<PathBuf> {
    let candidates = [
        (r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", "msedge.exe"),
        (r"C:\Program Files\Microsoft\Edge\Application\msedge.exe", "msedge.exe"),
        (r"C:\Program Files\Google\Chrome\Application\chrome.exe", "chrome.exe"),
    ];
    for (fixed, name) in candidates {
        let path = PathBuf::from(fixed);
        if path.exists() {
            return Some(path);
        }
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            let sub = if name == "msedge.exe" {
                "Microsoft\\Edge\\Application\\msedge.exe"
            } else {
                "Google\\Chrome\\Application\\chrome.exe"
            };
            let path = PathBuf::from(&base).join(sub);
            if path.exists() {
                return Some(path);
            }
        }
    }
    None
}

/// Ошибка «браузера нет» - не приговор профилю: в этом случае вызывающий
/// переключается на запасную HTTP-проверку.
pub fn is_unavailable(err: &str) -> bool {
    err.starts_with("браузер")
}

/// Открывает `url` в фоновом браузере и ждёт загрузки.
/// `Ok(мс)` - DOM содержит одну из `needles` и уложился в `budget`.
pub async fn page_loads(url: &str, needles: &[&str], budget: Duration) -> Result<u64, String> {
    let exe = browser_exe().ok_or_else(|| "браузер не найден".to_string())?;
    let profile = std::env::temp_dir().join(format!(
        "blokirovka-check-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&profile);
    let started = Instant::now();
    let mut cmd = tokio::process::Command::new(&exe);
    cmd.args([
        "--headless=new",
        "--disable-gpu",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-sync",
        "--disable-background-networking",
        "--mute-audio",
        "--hide-scrollbars",
        "--window-size=1280,800",
    ])
    .arg(format!("--user-data-dir={}", profile.display()))
    .arg("--dump-dom")
    .arg(url)
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .creation_flags(CREATE_NO_WINDOW)
    .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("браузер не запустился: {e}"))?;
    // Job Object: браузер умирает вместе с приложением, даже если проверка
    // была прервана. Держим до конца чтения.
    let job = crate::platform::job::JobObject::new("Blokirovka.BrowserCheck").ok();
    if let (Some(job), Some(raw)) = (&job, child.raw_handle()) {
        let _ = job.assign_raw(raw as *mut std::ffi::c_void);
    }
    struct ProfileGuard(PathBuf);
    impl Drop for ProfileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _profile_guard = ProfileGuard(profile);

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        return Err("браузер не отдал вывод".into());
    };
    let mut out = Vec::new();
    let read = async {
        let mut limited = (&mut stdout).take(MAX_DOM);
        limited.read_to_end(&mut out).await
    };
    if tokio::time::timeout(budget, read).await.is_err() {
        drop(stdout);
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        return Err("таймаут загрузки".into());
    }
    drop(stdout);
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    drop(job);
    drop(_profile_guard);
    let text = String::from_utf8_lossy(&out);
    if needles.iter().any(|n| text.contains(n)) {
        Ok(started.elapsed().as_millis() as u64)
    } else {
        Err("страница не загрузилась".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_is_distinguished() {
        assert!(is_unavailable("браузер не найден"));
        assert!(is_unavailable("браузер не запустился: отказано"));
        assert!(!is_unavailable("таймаут загрузки"));
        assert!(!is_unavailable("страница не загрузилась"));
    }
}
