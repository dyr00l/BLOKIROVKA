//! Cloudflare WARP: определение состояния и безопасное подключение/отключение.
//!
//! WARP умеет работать двумя способами:
//!  - туннель (packet tunnel) - забирает маршруты и WFP-фильтры, с нашим TUN
//!    он конфликтует;
//!  - локальный HTTP-прокси (`WarpProxy on port 40000`) - просто слушает порт
//!    и никому не мешает.
//!
//! Поэтому одного «connected» мало: режим тоже важен. Статус и режим
//! спрашиваем у `warp-cli` и кэшируем на 20 секунд, чтобы не запускать
//! процесс на каждый кадр интерфейса.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpState {
    Connected,
    Disconnected,
    NotInstalled,
}

struct Cached {
    at: Instant,
    state: WarpState,
    /// Порт локального прокси, если WARP работает в режиме WarpProxy.
    proxy: Option<u16>,
    proxy_checked: bool,
}

static CACHE: OnceLock<Mutex<Cached>> = OnceLock::new();

fn cache() -> &'static Mutex<Cached> {
    CACHE.get_or_init(|| {
        Mutex::new(Cached {
            at: Instant::now() - Duration::from_secs(60),
            state: WarpState::NotInstalled,
            proxy: None,
            proxy_checked: false,
        })
    })
}

fn cli() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(
            PathBuf::from(pf)
                .join("Cloudflare")
                .join("Cloudflare WARP")
                .join("warp-cli.exe"),
        );
    }
    if let Ok(pf) = std::env::var("ProgramFiles(x86)") {
        candidates.push(
            PathBuf::from(pf)
                .join("Cloudflare")
                .join("Cloudflare WARP")
                .join("warp-cli.exe"),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn installed() -> bool {
    cli().is_some()
}

fn refresh(guard: &mut Cached) {
    if guard.at.elapsed() < Duration::from_secs(20) {
        return;
    }
    let Some(cli) = cli() else {
        guard.state = WarpState::NotInstalled;
        guard.proxy = None;
        guard.proxy_checked = true;
        guard.at = Instant::now();
        return;
    };
    guard.state = query_status(&cli);
    // Режим спрашиваем только у установленного клиента: в остальных случаях
    // это лишний запуск процесса.
    if guard.state != WarpState::NotInstalled {
        guard.proxy = query_proxy(&cli);
    } else {
        guard.proxy = None;
    }
    guard.proxy_checked = true;
    guard.at = Instant::now();
}

pub fn status() -> WarpState {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    refresh(&mut guard);
    guard.state
}

/// Порт локального прокси WARP, если он запущен именно в этом режиме.
/// `None` - либо WARP выключен, либо это полноценный туннель (с нашим TUN
/// он конфликтует).
pub fn proxy_mode() -> Option<u16> {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    refresh(&mut guard);
    guard.proxy
}

fn run_cli(cli: &PathBuf, args: &[&str]) -> Option<(bool, String)> {
    let output = Command::new(cli)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Some((output.status.success(), text))
}

fn query_status(cli: &PathBuf) -> WarpState {
    let Some((ok, text)) = run_cli(cli, &["--accept-tos", "status"]) else {
        return WarpState::NotInstalled;
    };
    parse_status(ok, &text)
}

fn parse_status(ok: bool, raw: &str) -> WarpState {
    let text = raw.to_lowercase();
    if !ok
        || text.contains("unable to connect")
        || text.contains("not running")
        || text.contains("daemon is not running")
        || text.contains("disconnected")
        || text.contains("not connected")
    {
        return WarpState::Disconnected;
    }
    // Ищем именно статус подключения, а не случайную подстроку в сообщении.
    let connected = text.lines().any(|line| {
        let l = line.trim();
        l == "connected"
            || l.ends_with(": connected")
            || l.contains("status update: connected")
    });
    if connected {
        WarpState::Connected
    } else {
        WarpState::Disconnected
    }
}

/// Разбирает строку вида `(user set) Mode: WarpProxy on port 40000`.
fn query_proxy(cli: &PathBuf) -> Option<u16> {
    let (ok, text) = run_cli(cli, &["--accept-tos", "settings"])?;
    if !ok {
        return None;
    }
    for line in text.lines() {
        let lower = line.to_lowercase();
        let Some(pos) = lower.find("warpproxy on port") else {
            continue;
        };
        let tail = &line[pos + "warpproxy on port".len()..];
        let port: String = tail
            .trim_start_matches(|c: char| c == ':' || c.is_whitespace())
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(port) = port.parse::<u16>() {
            return Some(port);
        }
    }
    None
}

fn run(arg: &str) -> Result<(), String> {
    let Some(cli) = cli() else {
        return Err("warp-cli не найден".into());
    };
    let output = Command::new(cli)
        .args(["--accept-tos", arg])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        guard.at = Instant::now() - Duration::from_secs(60);
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

pub fn disconnect() -> Result<(), String> {
    run("disconnect")
}

pub fn connect() -> Result<(), String> {
    run("connect")
}

#[cfg(test)]
mod tests {
    use super::{WarpState, parse_status};

    #[test]
    fn daemon_down_is_never_reported_as_connected() {
        assert_eq!(
            parse_status(
                false,
                "Unable to connect to the CloudflareWARP daemon.\nMaybe the daemon is not running?"
            ),
            WarpState::Disconnected
        );
        assert_eq!(
            parse_status(true, "Status update: Disconnected"),
            WarpState::Disconnected
        );
        assert_eq!(
            parse_status(true, "Status update: Connected"),
            WarpState::Connected
        );
    }

    #[test]
    fn parses_proxy_mode_line() {
        // Проверяем сам разбор строки без запуска warp-cli.
        let line = "(user set)\tMode: WarpProxy on port 40000";
        let lower = line.to_lowercase();
        let pos = lower.find("warpproxy on port").expect("маркер режима");
        let tail = &line[pos + "warpproxy on port".len()..];
        let port: String = tail
            .trim_start_matches(|c: char| c == ':' || c.is_whitespace())
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        assert_eq!(port.parse::<u16>().ok(), Some(40000));
    }
}
