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
    /// IP/подсети для точечного VPN: цели без SNI (дата-центры Telegram).
    pub split_ips: Vec<String>,
    /// Процессы (`Telegram.exe`), чей трафик целиком идёт в VPN. Работает
    /// только под TUN: sing-box сопоставляет соединение с процессом.
    pub split_processes: Vec<String>,
    /// Процессы (`Antigravity.exe`), которые всегда идут напрямую мимо VPN.
    pub bypass_processes: Vec<String>,
    pub local_port: u16,
    pub direct_port: u16,
    pub proxy_port: u16,
    /// Локальный SOCKS5-порт Cloudflare WARP (режим WarpProxy, обычно 40000).
    /// Используется для точечных `split_ips` (игровые серверы вроде Minecraft),
    /// которые режутся анти-DDoS зарубежных VPN-датацентров.
    pub warp_proxy_port: Option<u16>,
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
            split_ips: cfg.vpn.split_ips.clone(),
            split_processes: cfg.vpn.split_processes.clone(),
            bypass_processes: cfg.vpn.bypass_processes.clone(),
            local_port: cfg.vpn.local_port,
            direct_port: cfg.vpn.socks_direct_port,
            proxy_port: cfg.vpn.socks_proxy_port,
            warp_proxy_port: None,
        }
    }
}

/// Готовит бинарник в папке `runtime/singbox` под именем `BLOKIROVKA-VPN.exe`
/// (копия со встроенными иконкой и `FileDescription = BLOKIROVKA-VPN`),
/// чтобы в Диспетчере задач процесс отображался с нашей иконкой и именем.
pub fn prepare_vpn_binary(install: &Install, runtime_dir: &Path) -> PathBuf {
    let legacy = runtime_dir.join("blokirovka-vpn.exe");
    if legacy.exists() {
        let _ = std::fs::remove_file(&legacy);
    }
    let target_exe = runtime_dir.join("BLOKIROVKA-VPN.exe");
    let marker = runtime_dir.join("BLOKIROVKA-VPN.branded");
    let src_len = std::fs::metadata(&install.exe).map(|m| m.len()).ok();
    let expected_tag = format!("v2:{}", src_len.unwrap_or(0));
    let branded = std::fs::read_to_string(&marker).ok().as_deref() == Some(expected_tag.as_str());
    let ok = if branded && target_exe.exists() {
        true
    } else {
        let _ = std::fs::remove_file(&target_exe);
        if std::fs::copy(&install.exe, &target_exe).is_ok() {
            if apply_vpn_resources(&target_exe) {
                let _ = std::fs::write(&marker, &expected_tag);
            }
            true
        } else {
            false
        }
    };
    if let Some(ref wintun) = install.wintun {
        let dst_dll = runtime_dir.join("wintun.dll");
        if !dst_dll.exists() {
            let _ = std::fs::hard_link(wintun, &dst_dll)
                .or_else(|_| std::fs::copy(wintun, &dst_dll).map(|_| ()));
        }
    }
    if ok {
        target_exe
    } else {
        install.exe.clone()
    }
}

const VPN_RESOURCES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vpn.res"));

/// Вшивает скомпилированные `.res`-ресурсы (иконку + `VERSIONINFO`) в копию `sing-box.exe`.
fn apply_vpn_resources(exe_path: &Path) -> bool {
    if VPN_RESOURCES.len() < 32 {
        return false;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn BeginUpdateResourceW(pFileName: *const u16, bDeleteExistingResources: i32) -> *mut core::ffi::c_void;
        fn UpdateResourceW(
            hUpdate: *mut core::ffi::c_void,
            lpType: *const u16,
            lpName: *const u16,
            wLanguage: u16,
            lpData: *const u8,
            cb: u32,
        ) -> i32;
        fn EndUpdateResourceW(hUpdate: *mut core::ffi::c_void, fDiscard: i32) -> i32;
    }

    fn parse_res_id_or_str(buf: &[u8], off: &mut usize) -> Option<(*const u16, Vec<u16>)> {
        if *off + 2 > buf.len() {
            return None;
        }
        let first = u16::from_le_bytes([buf[*off], buf[*off + 1]]);
        if first == 0xFFFF {
            if *off + 4 > buf.len() {
                return None;
            }
            let id = u16::from_le_bytes([buf[*off + 2], buf[*off + 3]]);
            *off += 4;
            Some((id as usize as *const u16, Vec::new()))
        } else {
            let mut wide = Vec::new();
            while *off + 2 <= buf.len() {
                let ch = u16::from_le_bytes([buf[*off], buf[*off + 1]]);
                *off += 2;
                wide.push(ch);
                if ch == 0 {
                    break;
                }
            }
            let ptr = wide.as_ptr();
            Some((ptr, wide))
        }
    }

    use std::os::windows::ffi::OsStrExt;
    let wide_path: Vec<u16> = exe_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe { BeginUpdateResourceW(wide_path.as_ptr(), 0) };
    if handle.is_null() {
        return false;
    }

    let mut pos = 0usize;
    let mut updated_any = false;
    while pos + 32 <= VPN_RESOURCES.len() {
        let data_size = u32::from_le_bytes(VPN_RESOURCES[pos..pos + 4].try_into().unwrap_or([0; 4])) as usize;
        let header_size = u32::from_le_bytes(VPN_RESOURCES[pos + 4..pos + 8].try_into().unwrap_or([0; 4])) as usize;
        if header_size < 28 || pos + header_size > VPN_RESOURCES.len() {
            break;
        }
        let mut cursor = pos + 8;
        let Some((type_ptr, _type_buf)) = parse_res_id_or_str(VPN_RESOURCES, &mut cursor) else {
            break;
        };
        let Some((name_ptr, _name_buf)) = parse_res_id_or_str(VPN_RESOURCES, &mut cursor) else {
            break;
        };
        while cursor % 4 != 0 {
            cursor += 1;
        }
        // DataVersion (4) + MemoryFlags (2) + LanguageId (2)
        if cursor + 8 > pos + header_size {
            break;
        }
        let lang = u16::from_le_bytes([VPN_RESOURCES[cursor + 6], VPN_RESOURCES[cursor + 7]]);
        let data_start = pos + header_size;
        let data_end = data_start + data_size;
        if data_end > VPN_RESOURCES.len() {
            break;
        }
        if data_size > 0 {
            let res = unsafe {
                UpdateResourceW(
                    handle,
                    type_ptr,
                    name_ptr,
                    lang,
                    VPN_RESOURCES[data_start..data_end].as_ptr(),
                    data_size as u32,
                )
            };
            if res != 0 {
                updated_any = true;
            }
        }
        pos = (data_end + 3) & !3;
    }
    let commit = unsafe { EndUpdateResourceW(handle, if updated_any { 0 } else { 1 }) };
    updated_any && commit != 0
}

const FAKEIP_V4: &str = "198.19.0.0/16";
const FAKEIP_V6: &str = "fc00::/18";
const TELEGRAM_CIDRS: &[&str] = &[
    "91.105.192.0/23",
    "91.108.0.0/16",
    "95.161.64.0/20",
    "149.154.160.0/20",
    "185.76.151.0/24",
];

/// В обычном сплит-режиме (без точечного списка `split_processes`) TUN забирает
/// только подсеть FakeIP (`198.19.0.0/16`) и нужные IP-диапазоны - игры и остальной
/// трафик никогда не заходят в `tun0` и идут напрямую через физическую сеть.
pub fn is_selective_split(p: &ConfigParams) -> bool {
    (p.outbound.is_some() || p.warp_proxy_port.is_some())
        && p.tunnel
        && !p.full_tunnel
        && p.split_processes.is_empty()
}

pub fn build_config(p: &ConfigParams) -> Value {
    let has_proxy = p.outbound.is_some();
    let has_warp = p.warp_proxy_port.is_some();
    let domains = normalize_domains(&p.split_domains);
    let ips = normalize_ips(&p.split_ips);
    let procs = if p.tunnel && !p.split_processes.is_empty() {
        normalize_processes(&p.split_processes)
    } else {
        Vec::new()
    };
    let selective = is_selective_split(p);
    let wants_tg = domains
        .iter()
        .any(|d| d.contains("telegram") || d == "t.me" || d.ends_with(".t.me") || d.contains("telesco.pe"))
        || procs
            .iter()
            .any(|pr| pr.to_ascii_lowercase().contains("telegram") || pr.to_ascii_lowercase().contains("ayugram"));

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
        let mut tun = json!({
            "type": "tun",
            "tag": "tun-in",
            // IPv6 тоже заводим в TUN: иначе в полном режиме IPv6 уходит
            // мимо VPN, а в сплит-режиме домены резолвятся в AAAA и обходят
            // правило domain_suffix. ULA - стандартная практика sing-box.
            "address": ["198.18.0.1/30", "fd00:198:18::1/126"],
            "mtu": 1400,
            "auto_route": true,
            "strict_route": false,
            "stack": "system",
        });
        if selective {
            let mut route_addr: Vec<String> = vec![FAKEIP_V4.into(), FAKEIP_V6.into()];
            for ip in &ips {
                if !route_addr.contains(ip) {
                    route_addr.push(ip.clone());
                }
            }
            if wants_tg {
                for cidr in TELEGRAM_CIDRS {
                    route_addr.push((*cidr).to_string());
                }
            }
            tun["route_address"] = json!(route_addr);
        } else {
            // Локальные сети и loopback никогда не заворачиваем в TUN (198.18.0.0/30 остаётся на TUN).
            tun["route_exclude_address"] = json!([
                "127.0.0.0/8",
                "10.0.0.0/8",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "169.254.0.0/16",
                "::1/128",
                "fe80::/10"
            ]);
        }
        inbounds.push(tun);
    }

    let mut outbounds = Vec::new();
    let mut endpoints = Vec::new();
    if let Some(mut proxy) = p.outbound.clone() {
        let is_endpoint = proxy.get("type").and_then(|v| v.as_str()) == Some("wireguard");
        if let Value::Object(ref mut map) = proxy {
            map.insert("tag".into(), json!("proxy"));
        }
        if is_endpoint {
            endpoints.push(proxy);
        } else {
            outbounds.push(proxy);
        }
    }
    if let Some(wport) = p.warp_proxy_port {
        outbounds.push(json!({
            "type": "socks",
            "tag": "warp",
            "server": "127.0.0.1",
            "server_port": wport,
            "version": "5",
        }));
    }
    outbounds.push(json!({"type": "direct", "tag": "direct"}));

    let mut rules: Vec<Value> = vec![
        // Для DNS (порт 53) определяем протокол сразу под hijack-dns, а полный
        // SNI/TLS-сниффер включаем только ПОСЛЕ bypass_processes, чтобы sing-box
        // не задерживал игровые UDP/TLS-потоки таймаутом сниффинга до переброса в direct.
        json!({"port": 53, "action": "sniff"}),
        json!({"protocol": "dns", "action": "hijack-dns"}),
        json!({"ip_is_private": true, "outbound": "direct"}),
        json!({"inbound": ["in-direct"], "outbound": "direct"}),
    ];
    let bypass = if (has_proxy || has_warp) && p.tunnel && !p.bypass_processes.is_empty() {
        normalize_processes(&p.bypass_processes)
    } else {
        Vec::new()
    };
    let mut own_bypass: Vec<String> = Vec::new();
    if (has_proxy || has_warp) && p.tunnel {
        for own in [
            "blokirovka.exe",
            "BLOKIROVKA.exe",
            "BLOKIROVKA-VPN.exe",
            "blokirovka-vpn.exe",
            "sing-box.exe",
            "xray.exe",
            "warp-svc.exe",
        ] {
            own_bypass.push(own.to_string());
        }
    }
    let split_ip_outbound = if has_warp { "warp" } else { "proxy" };
    if selective {
        if has_proxy {
            rules.push(json!({"inbound": ["in-proxy"], "outbound": "proxy"}));
        }
        if !own_bypass.is_empty() {
            rules.push(json!({
                "process_name": own_bypass,
                "outbound": "direct",
            }));
        }
        // Точечные IP (`split_ips`, например заблокированный Minecraft-сервер)
        // должны идти в туннель ДАЖЕ если процесс игры (`javaw.exe`) в `bypass_processes`.
        // Остальные игровые серверы в selective-режиме вообще не попадают в TUN (родной пинг).
        if !ips.is_empty() && (has_proxy || has_warp) {
            rules.push(json!({"ip_cidr": ips, "outbound": split_ip_outbound}));
        }
        if !bypass.is_empty() {
            rules.push(json!({
                "process_name": bypass,
                "outbound": "direct",
            }));
        }
        if has_proxy {
            rules.push(json!({
                "inbound": ["tun-in"],
                "network": "udp",
                "port": 443,
                "ip_cidr": [FAKEIP_V4, FAKEIP_V6],
                "action": "reject",
            }));
            rules.push(json!({
                "ip_cidr": [FAKEIP_V4, FAKEIP_V6],
                "outbound": "proxy",
            }));
        }
        if wants_tg && has_proxy {
            rules.push(json!({
                "ip_cidr": TELEGRAM_CIDRS,
                "outbound": "proxy",
            }));
        }
        if !domains.is_empty() && has_proxy {
            rules.push(json!({"inbound": ["in-local"], "action": "sniff"}));
            rules.push(json!({
                "inbound": ["in-local"],
                "domain_suffix": domains.clone(),
                "outbound": "proxy",
            }));
        }
        if p.route_local_proxy && has_proxy {
            rules.push(json!({"inbound": ["in-local"], "outbound": "proxy"}));
        }
    } else {
        if !own_bypass.is_empty() {
            rules.push(json!({
                "process_name": own_bypass,
                "outbound": "direct",
            }));
        }
        if !ips.is_empty() && (has_proxy || has_warp) {
            rules.push(json!({"ip_cidr": ips, "outbound": split_ip_outbound}));
        }
        if !bypass.is_empty() {
            rules.push(json!({
                "process_name": bypass,
                "outbound": "direct",
            }));
        }
        rules.push(json!({"action": "sniff"}));
        if has_proxy {
            if !p.full_tunnel {
                rules.push(json!({
                    "domain_suffix": ["discord.media"],
                    "network": "udp",
                    "outbound": "direct",
                }));
                if domains.iter().any(|d| {
                    d == "discord.com"
                        || d.ends_with(".discord.com")
                        || d == "discord.gg"
                        || d.ends_with(".discord.gg")
                }) {
                    rules.push(json!({
                        "domain_suffix": ["discord.media", "discord.gg"],
                        "network": "tcp",
                        "outbound": "proxy",
                    }));
                } else {
                    rules.push(json!({
                        "domain_suffix": ["discord.media"],
                        "outbound": "direct",
                    }));
                }
                if p.tunnel {
                    rules.push(json!({
                        "inbound": ["tun-in"],
                        "network": "udp",
                        "process_name": [
                            "Discord.exe",
                            "discord.exe",
                            "DiscordPTB.exe",
                            "discordptb.exe",
                            "DiscordCanary.exe",
                            "discordcanary.exe",
                        ],
                        "outbound": "direct",
                    }));
                }
            }
            rules.push(json!({"inbound": ["in-proxy"], "outbound": "proxy"}));
            if !domains.is_empty() {
                if p.tunnel && !p.full_tunnel {
                    rules.push(json!({
                        "inbound": ["tun-in"],
                        "network": "udp",
                        "port": 443,
                        "domain_suffix": domains.clone(),
                        "action": "reject",
                    }));
                }
                rules.push(json!({"domain_suffix": domains.clone(), "outbound": "proxy"}));
            }
            if !ips.is_empty() {
                rules.push(json!({"ip_cidr": ips, "outbound": "proxy"}));
            }
            if !procs.is_empty() {
                rules.push(json!({"process_name": procs.clone(), "outbound": "proxy"}));
            }
            if wants_tg {
                rules.push(json!({
                    "ip_cidr": TELEGRAM_CIDRS,
                    "outbound": "proxy",
                }));
            }
            if p.route_local_proxy {
                rules.push(json!({"inbound": ["in-local"], "outbound": "proxy"}));
            }
        }
    }

    let final_out = if has_proxy && p.full_tunnel {
        "proxy"
    } else {
        "direct"
    };

    let dns = if selective {
        let mut dns_rules = Vec::new();
        if !bypass.is_empty() {
            dns_rules.push(json!({"process_name": bypass, "server": "local"}));
        }
        dns_rules.push(json!({"domain_suffix": ["discord.media"], "server": "local"}));
        let fake_domains: Vec<String> = domains
            .iter()
            .filter(|d| d.as_str() != "discord.media" && !d.ends_with(".discord.media"))
            .cloned()
            .collect();
        if !fake_domains.is_empty() {
            dns_rules.push(json!({"domain_suffix": fake_domains, "server": "fakeip"}));
        }
        json!({
            "servers": [
                {"type": "local", "tag": "local"},
                {"type": "fakeip", "tag": "fakeip", "inet4_range": FAKEIP_V4, "inet6_range": FAKEIP_V6}
            ],
            "rules": dns_rules,
            "final": "local",
            "strategy": "ipv4_only"
        })
    } else if has_proxy && p.full_tunnel {
        let mut dns_rules = Vec::new();
        if !bypass.is_empty() {
            dns_rules.push(json!({"process_name": bypass, "server": "local"}));
            if bypass.iter().any(|p| p.to_ascii_lowercase().contains("antigravity") || p.to_ascii_lowercase().contains("language_server")) {
                dns_rules.push(json!({
                    "domain_suffix": [
                        "antigravity.google.com",
                        "aisandbox-pa.googleapis.com",
                        "daily-cloudcode-pa.googleapis.com",
                        "cloudcode-pa.googleapis.com",
                        "aicode.googleapis.com"
                    ],
                    "server": "local"
                }));
            }
        }
        let mut obj = json!({
            "servers": [
                {"type": "local", "tag": "local"},
                {"type": "tcp", "tag": "remote", "server": "1.1.1.1", "detour": "proxy"}
            ],
            "final": "remote",
            "strategy": "prefer_ipv4"
        });
        if !dns_rules.is_empty() {
            obj["rules"] = json!(dns_rules);
        }
        obj
    } else if has_proxy && !domains.is_empty() {
        let mut dns_rules = Vec::new();
        if !bypass.is_empty() {
            dns_rules.push(json!({"process_name": bypass, "server": "local"}));
            if bypass.iter().any(|p| p.to_ascii_lowercase().contains("antigravity") || p.to_ascii_lowercase().contains("language_server")) {
                dns_rules.push(json!({
                    "domain_suffix": [
                        "antigravity.google.com",
                        "aisandbox-pa.googleapis.com",
                        "daily-cloudcode-pa.googleapis.com",
                        "cloudcode-pa.googleapis.com",
                        "aicode.googleapis.com"
                    ],
                    "server": "local"
                }));
            }
        }
        dns_rules.push(json!({"domain_suffix": ["discord.media"], "server": "local"}));
        dns_rules.push(json!({"domain_suffix": domains.clone(), "server": "remote"}));
        json!({
            "servers": [
                {"type": "local", "tag": "local"},
                {"type": "tcp", "tag": "remote", "server": "1.1.1.1", "detour": "proxy"}
            ],
            "rules": dns_rules,
            "final": "local",
            "strategy": "ipv4_only"
        })
    } else {
        json!({
            "servers": [{"type": "local", "tag": "local"}],
            "final": "local",
            "strategy": "ipv4_only"
        })
    };

    let mut root = json!({
        "log": {"level": "error", "timestamp": false},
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
    });
    if !endpoints.is_empty() {
        if let Value::Object(ref mut map) = root {
            map.insert("endpoints".into(), json!(endpoints));
        }
    }
    root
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

/// IP и подсети: оставляет только то, что sing-box примет в `ip_cidr`.
/// Голый IP превращается в `/32` (или `/128` для IPv6).
fn normalize_ips(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in list {
        let item = entry.trim();
        let normalized = match item.split_once('/') {
            Some((ip, prefix)) => match (ip.parse::<std::net::IpAddr>(), prefix.parse::<u8>()) {
                (Ok(addr), Ok(p)) => {
                    let max = match addr {
                        std::net::IpAddr::V4(_) => 32,
                        std::net::IpAddr::V6(_) => 128,
                    };
                    (p > 0 && p <= max).then(|| format!("{addr}/{p}"))
                }
                _ => None,
            },
            None => item.parse::<std::net::IpAddr>().ok().map(|addr| match addr {
                std::net::IpAddr::V4(_) => format!("{addr}/32"),
                std::net::IpAddr::V6(_) => format!("{addr}/128"),
            }),
        };
        if let Some(cidr) = normalized {
            out.push(cidr);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Имена процессов: без пробелов и путей, не пустые.
/// Для Windows-процессов добавляем также lowercase/CamelCase варианты и
/// связанные дочерние процессы (например `language_server_windows_x64.exe` для Antigravity).
fn normalize_processes(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let s = raw.trim().trim_start_matches(['\\', '/']);
        if s.is_empty() || s.len() > 64 || s.chars().any(|c| c.is_whitespace() || c == '/') {
            continue;
        }
        let low = s.to_ascii_lowercase();
        out.push(s.to_string());
        if low != s {
            out.push(low.clone());
        }
        if low.contains("antigravity") || low.contains("language_server") || low.contains("ag_dns") {
            for rel in [
                "Antigravity.exe",
                "ag_dns.exe",
                "antigravity.exe",
                "language_server_windows_x64.exe",
                "language_server.exe",
                "Antigravity Helper.exe",
            ] {
                if !rel.contains(' ') {
                    out.push(rel.to_string());
                }
            }
        }
    }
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
            split_ips: Vec::new(),
            split_processes: Vec::new(),
            bypass_processes: Vec::new(),
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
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

    /// Точечный VPN: подсети и процессы должны попадать в правила. Правило
    /// `process_name` без TUN бесполезно - sing-box не поймёт, чей это сокет.
    #[test]
    fn split_by_ip_and_process() {
        let mut p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: true,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec![],
            split_ips: vec![
                "149.154.167.51".into(),
                "10.0.0.0/24".into(),
                "мусор".into(),
                "149.154.167.51/32".into(),
            ],
            split_processes: vec!["Telegram.exe".into(), "  ".into()],
            bypass_processes: vec!["Antigravity.exe".into()],
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
        };
        let cfg = build_config(&p);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        let ips_rule = rules
            .iter()
            .find(|r| r.get("ip_cidr").is_some())
            .expect("правило ip_cidr");
        let ips = ips_rule["ip_cidr"].as_array().unwrap();
        assert_eq!(ips.len(), 2, "дубль и мусор отфильтрованы: {ips:?}");
        // Первое process_name правило - исключение bypass_processes (Antigravity.exe -> direct).
        // Второе - прокси для split_processes (Telegram.exe и т.д.).
        let direct_proc_idx = rules
            .iter()
            .position(|r| {
                r.get("outbound").and_then(|v| v.as_str()) == Some("direct")
                    && r.get("process_name")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.contains(&json!("Antigravity.exe")))
            })
            .expect("правило bypass_processes -> direct при TUN");
        let direct_proc_rule = &rules[direct_proc_idx];
        assert_eq!(direct_proc_rule["process_name"][0], "Antigravity.exe");
        let global_sniff_idx = rules
            .iter()
            .position(|r| r.get("action").and_then(|v| v.as_str()) == Some("sniff") && r.get("port").is_none())
            .expect("глобальное правило action: sniff");
        assert!(
            direct_proc_idx < global_sniff_idx,
            "bypass_processes ({direct_proc_idx}) должен идти до общего sniff ({global_sniff_idx})"
        );
        let proxy_proc_rule = rules
            .iter()
            .find(|r| {
                r.get("process_name").is_some()
                    && r.get("outbound").and_then(|v| v.as_str()) == Some("proxy")
            })
            .expect("правило process_name -> proxy при TUN");
        assert_eq!(proxy_proc_rule["process_name"][0], "Telegram.exe");

        // Без туннеля процессное правило не выдаём.
        p.tunnel = false;
        let cfg = build_config(&p);
        assert!(!cfg["route"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.get("process_name").is_some()));
    }

    #[test]
    fn normalize_ips_keeps_valid_only() {
        let out = normalize_ips(&[
            "1.2.3.4".into(),
            "1.2.3.4/40".into(), // префикс шире 32 - нет
            "10.0.0.0/8".into(),
            "::1".into(),
            "abc".into(),
            "10.0.0.0/".into(),
        ]);
        assert_eq!(out, vec!["1.2.3.4/32", "10.0.0.0/8", "::1/128"]);
    }

    #[test]
    fn full_tunnel_has_tun_and_final_proxy() {
        let p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: true,
            full_tunnel: true,
            route_local_proxy: false,
            split_domains: vec![],
            split_ips: Vec::new(),
            split_processes: Vec::new(),
            bypass_processes: Vec::new(),
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
        };
        let cfg = build_config(&p);
        assert_eq!(cfg["route"]["final"], "proxy");
        assert_eq!(cfg["dns"]["final"], "remote");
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
            split_ips: Vec::new(),
            split_processes: Vec::new(),
            bypass_processes: Vec::new(),
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
        };
        let cfg = build_config(&p);
        assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 1);
        assert!(!cfg["inbounds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["tag"] == "in-proxy"));
    }

    #[test]
    fn wireguard_uses_endpoints_not_outbounds() {
        let p = ConfigParams {
            outbound: Some(json!({
                "type": "wireguard",
                "tag": "proxy",
                "address": ["10.8.0.2/32"],
                "private_key": "priv",
                "peers": [{
                    "address": "1.2.3.4",
                    "port": 51820,
                    "public_key": "pub",
                    "allowed_ips": ["0.0.0.0/0"],
                }],
            })),
            tunnel: true,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec!["example.com".into()],
            split_ips: Vec::new(),
            split_processes: Vec::new(),
            bypass_processes: Vec::new(),
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
        };
        let cfg = build_config(&p);
        assert!(cfg["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["type"] == "wireguard" && e["tag"] == "proxy"));
    }

    #[test]
    fn selective_split_never_hijacks_default_route() {
        let p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: true,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec!["chatgpt.com".into(), "discord.com".into()],
            split_ips: vec!["149.154.167.51".into()],
            split_processes: Vec::new(),
            bypass_processes: vec!["FortniteClient-Win64-Shipping.exe".into()],
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
        };
        assert!(is_selective_split(&p));
        let cfg = build_config(&p);
        let tun = cfg["inbounds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["type"] == "tun")
            .expect("tun inbound");
        let routes = tun["route_address"].as_array().expect("route_address");
        assert!(routes.contains(&json!(FAKEIP_V4)));
        assert!(routes.contains(&json!("149.154.167.51/32")));
        assert!(!routes.contains(&json!("0.0.0.0/0")));
        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        assert!(dns_rules.iter().any(|r| {
            r["server"] == "fakeip"
                && r["domain_suffix"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!("chatgpt.com")))
        }));
        assert!(dns_rules.iter().any(|r| {
            r["server"] == "local"
                && r["domain_suffix"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!("discord.media")))
        }));
    }

    #[test]
    fn discord_voice_udp_direct_while_signaling_tcp_follows_discord_split() {
        let p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: true,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec!["discord.com".into()],
            split_ips: Vec::new(),
            split_processes: vec!["Discord.exe".into()],
            bypass_processes: Vec::new(),
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: None,
        };
        let cfg = build_config(&p);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(rules.iter().any(|r| {
            r["network"] == "udp"
                && r["outbound"] == "direct"
                && r["domain_suffix"].as_array().is_some_and(|a| a.contains(&json!("discord.media")))
        }));
        assert!(rules.iter().any(|r| {
            r["network"] == "tcp"
                && r["outbound"] == "proxy"
                && r["domain_suffix"].as_array().is_some_and(|a| a.contains(&json!("discord.media")))
        }));
    }

    #[test]
    fn split_ips_precede_user_bypass_and_use_warp_when_available() {
        let p = ConfigParams {
            outbound: Some(outbound()),
            tunnel: true,
            full_tunnel: false,
            route_local_proxy: false,
            split_domains: vec!["chatgpt.com".into()],
            split_ips: vec!["185.9.145.103/32".into()],
            split_processes: Vec::new(),
            bypass_processes: vec!["javaw.exe".into(), "Minecraft.exe".into()],
            local_port: 2080,
            direct_port: 21081,
            proxy_port: 21082,
            warp_proxy_port: Some(40000),
        };
        let cfg = build_config(&p);
        let outbounds = cfg["outbounds"].as_array().unwrap();
        assert!(outbounds.iter().any(|o| o["tag"] == "warp" && o["server_port"] == 40000));
        let rules = cfg["route"]["rules"].as_array().unwrap();
        let own_idx = rules
            .iter()
            .position(|r| {
                r["outbound"] == "direct"
                    && r["process_name"]
                        .as_array()
                        .is_some_and(|a| a.contains(&json!("warp-svc.exe")))
            })
            .unwrap();
        let ip_idx = rules
            .iter()
            .position(|r| {
                r["outbound"] == "warp"
                    && r["ip_cidr"]
                        .as_array()
                        .is_some_and(|a| a.contains(&json!("185.9.145.103/32")))
            })
            .unwrap();
        let user_bypass_idx = rules
            .iter()
            .position(|r| {
                r["outbound"] == "direct"
                    && r["process_name"]
                        .as_array()
                        .is_some_and(|a| a.contains(&json!("javaw.exe")))
            })
            .unwrap();
        assert!(own_idx < ip_idx);
        assert!(ip_idx < user_bypass_idx);
    }
}

