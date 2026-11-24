//! Cloudflare WARP: определение состояния и безопасное подключение/отключение.
//!
//! WARP умеет забирать DNS и маршруты, и при сбое «интернета нет» именно он
//! чаще всего виноват. Статус спрашиваем у `warp-cli` и кэшируем на 20 секунд,
//! чтобы не запускать процесс на каждый кадр интерфейса.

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
}

static CACHE: OnceLock<Mutex<Cached>> = OnceLock::new();

fn cache() -> &'static Mutex<Cached> {
    CACHE.get_or_init(|| {
        Mutex::new(Cached {
            at: Instant::now() - Duration::from_secs(60),
            state: WarpState::NotInstalled,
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

pub fn status() -> WarpState {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    if guard.at.elapsed() < Duration::from_secs(20) {
        return guard.state;
    }
    guard.state = query();
    guard.at = Instant::now();
    guard.state
}

fn query() -> WarpState {
    let Some(cli) = cli() else {
        return WarpState::NotInstalled;
    };
    let output = Command::new(cli)
        .args(["--accept-tos", "status"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(output) = output else {
        return WarpState::NotInstalled;
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .to_lowercase();
    if text.contains("connected") && !text.contains("disconnected") {
        WarpState::Connected
    } else if text.contains("disconnected") {
        WarpState::Disconnected
    } else {
        WarpState::NotInstalled
    }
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
