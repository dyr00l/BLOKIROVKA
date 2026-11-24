//! TgWsProxy: управление официальным Windows-бинарником через его config.json.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::core::config::TgConfig;

#[derive(Debug, Clone)]
pub struct Install {
    pub exe: PathBuf,
    pub root: PathBuf,
}

pub fn resolve(override_path: Option<&str>, default_dir: &Path) -> Option<Install> {
    let base = match override_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => default_dir.to_path_buf(),
    };
    let exe = if base.is_file() {
        Some(base.clone())
    } else if base.is_dir() {
        ["TgWsProxy.exe", "TgWsProxy_windows.exe"]
            .iter()
            .map(|n| base.join(n))
            .find(|p| p.exists())
            .or_else(|| find_named(&base, ".exe", 3, &|n: &str| {
                n.to_ascii_lowercase().contains("tgwsproxy")
            }))
    } else {
        None
    }?;
    let root = exe.parent().unwrap_or(&base).to_path_buf();
    Some(Install { exe, root })
}

fn find_named(
    root: &Path,
    ext: &str,
    depth: usize,
    pred: &dyn Fn(&str) -> bool,
) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name.to_ascii_lowercase().ends_with(ext) && pred(name) {
                return Some(path);
            }
        } else if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.into_iter()
        .find_map(|d| find_named(&d, ext, depth - 1, &pred))
}

/// Путь к config.json: portable-режим TgWsProxy или %APPDATA%\TgWsProxy.
pub fn config_path(exe: &Path) -> PathBuf {
    let exe_dir = exe.parent().unwrap_or(Path::new("."));
    let portable_dir = exe_dir.join("TgWsProxy_data");
    if portable_dir.is_dir() {
        return portable_dir.join("config.json");
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("TgWsProxy")
        .join("config.json")
}

pub fn write_config(cfg: &TgConfig, exe: &Path) -> anyhow::Result<PathBuf> {
    let path = config_path(exe);
    let mut map: Map<String, Value> = if path.exists() {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        Map::new()
    };

    map.insert("host".into(), json!(cfg.host));
    map.insert("port".into(), json!(cfg.port));
    map.insert("secret".into(), json!(cfg.secret));
    map.insert("verbose".into(), json!(false));
    map.insert("check_updates".into(), json!(false));
    map.insert("autostart".into(), json!(false));
    map.insert("appearance".into(), json!(if crate::theme::is_light() { "light" } else { "dark" }));
    map.insert("language".into(), json!("ru"));
    map.insert("cfproxy".into(), json!(cfg.use_cfproxy));
    map.insert("h2".into(), json!(cfg.use_h2));
    map.insert("buf_kb".into(), json!(cfg.buffer_kb));
    map.insert("pool_size".into(), json!(cfg.pool_size));
    map.insert("no_secure".into(), json!(cfg.no_secure));
    map.insert("force_test_dc".into(), json!(cfg.force_test_dc));
    map.insert(
        "cfproxy_worker_enabled".into(),
        json!(cfg.worker_domain.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false)),
    );
    let workers: Vec<String> = cfg
        .worker_domain
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    map.insert("cfproxy_worker_domain".into(), json!(workers));

    let text = serde_json::to_string_pretty(&Value::Object(map))?;
    crate::util::atomic_write(&path, text.as_bytes())?;
    Ok(path)
}

pub async fn port_alive(host: &str, port: u16) -> bool {
    matches!(
        tokio::time::timeout(
            std::time::Duration::from_millis(800),
            tokio::net::TcpStream::connect((host, port))
        )
        .await,
        Ok(Ok(_))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_format() {
        let mut cfg = TgConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.port = 1443;
        cfg.secret = "aa".repeat(16);
        let link = cfg.link();
        assert!(link.starts_with("tg://proxy?server=127.0.0.1&port=1443&secret=ddaa"));
    }
}
