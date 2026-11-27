//! sing-box: поиск бинарника, генерация конфига, проверка, запуск.
//!
//! Схема конфига ориентирована на sing-box 1.11+ (проверяем `sing-box check` перед стартом).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::core::config::{AppConfig, VpnMode};

#[derive(Debug, Clone)]
pub struct Install {
    pub exe: PathBuf,
    pub root: PathBuf,
    pub wintun: Option<PathBuf>,
}

pub fn resolve(override_path: Option<&str>, default_dir: &Path) -> Option<Install> {
    let base = match override_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => default_dir.to_path_buf(),
    };
    let exe = if base.is_file() {
        Some(base.clone())
    } else if base.is_dir() {
        find_named(&base, "sing-box.exe", 4)
    } else {
        None
    }?;
    let root = exe.parent().unwrap_or(&base).to_path_buf();
    let wintun = ["wintun.dll", "WinTun.dll"]
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.exists());
    Some(Install { exe, root, wintun })
}

fn find_named(root: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|s| s.to_str()) == Some(name) {
            return Some(path);
        }
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.into_iter().find_map(|d| find_named(&d, name, depth - 1))
}

#[derive(Debug, Clone)]
pub struct ConfigParams {
    pub outbound: Option<Value>,
    /// Поднимать TUN (системный VPN).
    pub tunnel: bool,
    pub full_tunnel: bool,
    /// Локальный mixed-порт должен вести в proxy (режим «только прокси»).
    pub route_local_proxy: bool,
    pub split_domains: Vec<String>,
    pub local_port: u16,
    pub direct_port: u16,
    pub proxy_port: u16,
}

impl ConfigParams {
    pub fn from_config(cfg: &AppConfig, outbound: Option<Value>) -> Self {
        let tunnel = cfg.vpn.use_tun && cfg.vpn.mode != VpnMode::ProxyOnly;
        let full = cfg.vpn.full_tunnel || cfg.vpn.mode == VpnMode::Full;
        Self {
            outbound,
            tunnel,
            full_tunnel: full,
            route_local_proxy: cfg.vpn.mode == VpnMode::ProxyOnly,
            split_domains: cfg.vpn.split_domains.clone(),
            local_port: cfg.vpn.local_port,
            direct_port: cfg.vpn.socks_direct_port,
            proxy_port: cfg.vpn.socks_proxy_port,
        }
    }
}

pub fn build_config(p: &ConfigParams) -> Value {
    let has_proxy = p.outbound.is_some();
    let domains = normalize_domains(&p.split_domains);

    let mut inbounds = vec![
        json!({
            "type": "socks",
            "tag": "in-direct",
            "listen": "127.0.0.1",
            "listen_port": p.direct_port,
        }),
        json!({
            "type": "mixed",
            "tag": "in-local",
            "listen": "127.0.0.1",
            "listen_port": p.local_port,
        }),
    ];
    if has_proxy {
        inbounds.push(json!({
            "type": "socks",
            "tag": "in-proxy",
            "listen": "127.0.0.1",
            "listen_port": p.proxy_port,
        }));
    }
    if p.tunnel {
        inbounds.push(json!({
            "type": "tun",
            "tag": "tun-in",
            // IPv6 тоже заводим в TUN: иначе в полном режиме IPv6 уходит
            // мимо VPN, а в сплит-режиме домены резолвятся в AAAA и обходят
            // правило domain_suffix. ULA — стандартная практика sing-box.
            "address": ["172.19.0.1/30", "fdfe:dcba:9876::1/126"],
            "mtu": 1500,
            "auto_route": true,
            "strict_route": false,
            "stack": "mixed",
        }));
    }

    let mut outbounds = Vec::new();
    if let Some(mut proxy) = p.outbound.clone() {
        if let Value::Object(ref mut map) = proxy {
            map.insert("tag".into(), json!("proxy"));
        }
        outbounds.push(proxy);
    }
    outbounds.push(json!({"type": "direct", "tag": "direct"}));

    let mut rules: Vec<Value> = vec![
        // В sing-box 1.14 поля sniff у TUN больше нет: домен из SNI/TLS
        // определяется только действием маршрута. Без этого правила
        // domain_suffix не совпадает с трафиком TUN и сплит уходит напрямую.
        json!({"action": "sniff"}),
        json!({"protocol": "dns", "action": "hijack-dns"}),
        json!({"ip_is_private": true, "outbound": "direct"}),
        json!({"inbound": ["in-direct"], "outbound": "direct"}),
    ];
    if has_proxy {
        rules.push(json!({"inbound": ["in-proxy"], "outbound": "proxy"}));
        if !domains.is_empty() {
            rules.push(json!({"domain_suffix": domains.clone(), "outbound": "proxy"}));
        }
        // Telegram ходит на DC по IP, а не только по домену: без этих CIDR
        // клиент подключается напрямую и его блокирует DPI.
        if domains
            .iter()
            .any(|d| d.contains("telegram") || d == "t.me" || d.ends_with(".t.me") || d.contains("telesco.pe"))
        {
            rules.push(json!({
                "ip_cidr": [
                    "91.108.0.0/16",
                    "95.161.64.0/20",
                    "149.154.160.0/20",
                    "185.76.151.0/24"
                ],
                "outbound": "proxy"
            }));
        }
        if p.route_local_proxy {
            rules.push(json!({"inbound": ["in-local"], "outbound": "proxy"}));
        }
    }

    let final_out = if has_proxy && p.full_tunnel {
        "proxy"
    } else {
        "direct"
    };

    let dns = if has_proxy && !domains.is_empty() {
        json!({
            "servers": [
                {"type": "local", "tag": "local"},
                {"type": "https", "tag": "remote", "server": "1.1.1.1", "detour": "proxy"}
            ],
            "rules": [
                {"domain_suffix": domains.clone(), "server": "remote"}
            ],
            "final": "local",
            "strategy": "prefer_ipv4"
        })
    } else {
        json!({
            "servers": [{"type": "local", "tag": "local"}],
            "final": "local",
            "strategy": "prefer_ipv4"
        })
    };

    json!({
        "log": {"level": "warn", "timestamp": true},
        "dns": dns,
        "inbounds": inbounds,
        "outbounds": outbounds,
        "route": {
            "rules": rules,
            "final": final_out,
            "auto_detect_interface": true,
            // sing-box 1.14 требует явный резолвер для доменов в dial-полях.
            "default_domain_resolver": "local"
        }
    })
}

fn normalize_domains(domains: &[String]) -> Vec<String> {
    let mut out: Vec<String> = domains
        .iter()
        .map(|d| {
            d.trim()
                .trim_start_matches("*.")
                .trim_start_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|d| !d.is_empty() && d.contains('.'))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn write_config(path: &Path, value: &Value) -> anyhow::Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    crate::util::atomic_write(path, text.as_bytes())
}

/// `sing-box check -c <file>`; возвращает текст ошибки при неудаче.
pub async fn validate(exe: &Path, config: &Path) -> Result<(), String> {
    let out = tokio::process::Command::new(exe)
        .args(["check", "-c"])
        .arg(config)
        .creation_flags(0x0800_0000)
        .output()
        .await
        .map_err(|e| format!("не удалось запустить sing-box check: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        Err(format!(
            "sing-box check: {}",
            crate::util::clamp_text(&format!("{stderr} {stdout}").trim(), 400)
        ))
    }
}

pub fn runtime_paths(root: &Path) -> (PathBuf, PathBuf) {
    (root.join("config.json"), root.join("singbox.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outbound() -> Value {
        json!({
            "type": "vless", "tag": "proxy", "server": "example.com", "server_port": 443,
            "uuid": "11111111-2222-3333-4444-555555555555"
        })
    }

    #[test]
    fn build_router_only_config() {
        let p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: false,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec!["youtube.com".into(), "*.googlevideo.com".into()],
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
        };
        let cfg = build_config(&p);
        assert_eq!(cfg["inbounds"].as_array().unwrap().len(), 3);
        assert_eq!(cfg["route"]["rules"][0]["action"], "sniff");
        assert!(cfg["route"]["rules"].as_array().unwrap().iter().any(|r| {
            r.get("domain_suffix").is_some()
        }));
        assert_eq!(cfg["route"]["final"], "direct");
        assert_eq!(cfg["outbounds"][0]["tag"], "proxy");
    }

    #[test]
    fn full_tunnel_has_tun_and_final_proxy() {
        let p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: true,
            full_tunnel: true,
            route_local_proxy: false,
            split_domains: vec![],
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
        };
        let cfg = build_config(&p);
        assert_eq!(cfg["route"]["final"], "proxy");
        let tun = cfg["inbounds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["type"] == "tun")
            .expect("tun inbound");
        assert!(
            tun["address"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a.as_str().unwrap_or_default().contains(':')),
            "TUN должен забирать и IPv6"
        );
    }

    #[test]
    fn no_server_supported() {
        let p = ConfigParams {
            outbound: None,
            tunnel: false,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec![],
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
        };
        let cfg = build_config(&p);
        assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 1);
        assert!(!cfg["inbounds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["tag"] == "in-proxy"));
    }
}
