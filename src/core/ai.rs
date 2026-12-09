//! Обход ИИ-сервисов по образцу RUnlock, но на ПК.
//!
//! RUnlock на Android закрепляет IP сервисов в hosts и обходит DPI. Здесь то же
//! самое: домены ИИ-сервисов уже попадают в hostlist Zapret, а по желанию мы
//! резолвим их через DoH и пишем в системный hosts. Это помогает, когда
//! провайдер подменяет DNS, и не требует VPN.
//!
//! Важно: hosts меняется только между своими маркерами, исходный файл один раз
//! копируется в `hosts.blokirovka.bak`. Без прав администратора запись не
//! выполняется - вызывающий код обязан это проверить.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

use futures_util::future::join_all;
use serde_json::Value;

use crate::core::targets::{self, Group};

const MARK_BEGIN: &str = "# BLOKIROVKA AI BEGIN";
const MARK_END: &str = "# BLOKIROVKA AI END";
const MAX_IPS_PER_DOMAIN: usize = 2;

/// Домены всех сервисов группы AI - из общего каталога, чтобы Auto и пробы
/// видели ровно то же, что и обход.
pub fn domains() -> Vec<String> {
    targets::services()
        .into_iter()
        .filter(|s| s.group == Group::Ai)
        .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
        .filter(|d| d.parse::<IpAddr>().is_err())
        .collect()
}

pub fn is_ai(id: &str) -> bool {
    targets::by_id(id).map(|s| s.group == Group::Ai).unwrap_or(false)
}

fn hosts_path() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
        .join("System32")
        .join("drivers")
        .join("etc")
        .join("hosts")
}

/// Сколько доменов сейчас закреплено нашим блоком в hosts.
pub fn pinned_count() -> usize {
    let Ok(text) = std::fs::read_to_string(hosts_path()) else {
        return 0;
    };
    let mut inside = false;
    let mut domains = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line == MARK_BEGIN {
            inside = true;
        } else if line == MARK_END {
            inside = false;
        } else if inside && !line.is_empty() && !line.starts_with('#') {
            if let Some(domain) = line.split_whitespace().nth(1) {
                domains.insert(domain.to_string());
            }
        }
    }
    domains.len()
}

/// Резолвит домены через DoH (Cloudflare, затем Google) и пишет hosts.
/// Возвращает число закреплённых доменов.
pub async fn refresh() -> Result<usize, String> {
    let domains = domains();
    if domains.is_empty() {
        return Err("в каталоге нет доменов ИИ-сервисов".into());
    }
    let client = reqwest::Client::builder()
        // DoH должен идти напрямую: мёртвый системный прокси не повод
        // остаться без резолва.
        .no_proxy()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|err| format!("HTTP-клиент для DoH: {err}"))?;

    let resolved = join_all(domains.iter().map(|domain| resolve(&client, domain))).await;
    let entries: Vec<(String, Vec<IpAddr>)> = resolved.into_iter().flatten().collect();
    if entries.is_empty() {
        return Err("не удалось получить IP ни для одного домена - DNS недоступен".into());
    }

    write_hosts(&entries).await?;
    flush_dns();
    Ok(entries.len())
}

/// Убирает наш блок из hosts. `Ok(true)` - блок был и удалён.
pub async fn clear() -> Result<bool, String> {
    let path = hosts_path();
    let text = match tokio::fs::read(&path).await {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(err) => return Err(format!("не прочитать hosts: {err}")),
    };
    let (cleaned, removed) = strip_block(&text);
    if !removed {
        return Ok(false);
    }
    tokio::fs::write(&path, cleaned)
        .await
        .map_err(|err| format!("не записать hosts: {err}"))?;
    flush_dns();
    Ok(true)
}

async fn resolve(client: &reqwest::Client, domain: &str) -> Option<(String, Vec<IpAddr>)> {
    for base in [
        "https://cloudflare-dns.com/dns-query",
        "https://dns.google/resolve",
    ] {
        let url = format!("{base}?name={domain}&type=A");
        let Ok(resp) = client
            .get(url)
            .header("accept", "application/dns-json")
            .send()
            .await
        else {
            continue;
        };
        let Ok(json) = resp.json::<Value>().await else {
            continue;
        };
        let mut ips: Vec<IpAddr> = Vec::new();
        if let Some(answers) = json.get("Answer").and_then(|a| a.as_array()) {
            for answer in answers {
                if answer.get("type").and_then(|t| t.as_u64()) != Some(1) {
                    continue;
                }
                if let Some(ip) = answer
                    .get("data")
                    .and_then(|d| d.as_str())
                    .and_then(|d| d.parse::<IpAddr>().ok())
                {
                    if !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
        }
        if !ips.is_empty() {
            ips.truncate(MAX_IPS_PER_DOMAIN);
            return Some((domain.to_string(), ips));
        }
    }

    // Последний шанс - системный резолвер (может быть и подменён, но лучше,
    // чем ничего: запись в hosts всё равно переживёт перезапуск).
    let addr = format!("{domain}:443");
    if let Ok(mut addrs) = tokio::net::lookup_host(addr).await {
        let mut ips: Vec<IpAddr> = Vec::new();
        for sock in addrs.by_ref() {
            let ip = sock.ip();
            if !ips.contains(&ip) {
                ips.push(ip);
            }
            if ips.len() >= MAX_IPS_PER_DOMAIN {
                break;
            }
        }
        if !ips.is_empty() {
            return Some((domain.to_string(), ips));
        }
    }
    None
}

fn strip_block(text: &str) -> (String, bool) {
    let mut cleaned = String::with_capacity(text.len());
    let mut inside = false;
    let mut removed = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == MARK_BEGIN {
            inside = true;
            removed = true;
            continue;
        }
        if trimmed == MARK_END {
            inside = false;
            continue;
        }
        if !inside {
            cleaned.push_str(line);
            cleaned.push_str("\r\n");
        }
    }
    (cleaned, removed)
}

async fn write_hosts(entries: &[(String, Vec<IpAddr>)]) -> Result<(), String> {
    let path = hosts_path();
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|err| format!("не прочитать hosts: {err}"))?;
    let text = String::from_utf8_lossy(&bytes);
    let (mut cleaned, _) = strip_block(&text);

    // Один раз сохраняем исходный файл, чтобы человек мог вернуть всё руками.
    let backup = path.with_extension("blokirovka.bak");
    if !backup.exists() {
        tokio::fs::write(&backup, &bytes)
            .await
            .map_err(|err| format!("не создать резервную копию hosts: {err}"))?;
    }

    let mut block = String::new();
    block.push_str(MARK_BEGIN);
    block.push_str("\r\n# BLOKIROVKA: pinned AI service addresses (auto-generated)\r\n");
    for (domain, ips) in entries {
        for ip in ips.iter().take(MAX_IPS_PER_DOMAIN) {
            block.push_str(&format!("{ip} {domain}\r\n"));
        }
    }
    block.push_str(MARK_END);
    block.push_str("\r\n");
    cleaned.push_str(&block);

    tokio::fs::write(&path, cleaned)
        .await
        .map_err(|err| format!("не записать hosts: {err}"))
}

/// Сбрасывает кэш DNS. Публичная, потому что нужна и «Починить интернет».
pub fn flush_dns() {
    #[cfg(windows)]
    {
        // windows-sys не даёт функцию сброса кэша DNS, поэтому объявляем сами.
        #[link(name = "dnsapi")]
        unsafe extern "system" {
            fn DnsFlushResolverCache() -> i32;
        }
        unsafe {
            DnsFlushResolverCache();
        }
    }
}

/// Снимает системный прокси, который могли оставить другие программы.
/// «Починить интернет» вызывает это до проверки: иначе мёртвый прокси
/// выглядит как отсутствие сети.
pub fn reset_proxy() {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    if let Ok(key) = winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        KEY_SET_VALUE,
    ) {
        let _ = key.set_value("ProxyEnable", &0u32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("netsh")
            .args(["winhttp", "reset", "proxy"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_is_replaced_and_removed() {
        let original = "127.0.0.1 localhost\r\n\r\n# comment\r\n";
        let (cleaned, removed) = strip_block(original);
        assert!(!removed);
        assert!(cleaned.contains("localhost"));

        let with_block = format!(
            "{original}{MARK_BEGIN}\r\n1.2.3.4 chatgpt.com\r\n{MARK_END}\r\n"
        );
        let (cleaned, removed) = strip_block(&with_block);
        assert!(removed);
        assert!(!cleaned.contains("chatgpt.com"));
        assert!(cleaned.contains("localhost"));
    }

    #[test]
    fn ai_domains_are_present() {
        let domains = domains();
        assert!(domains.iter().any(|d| d == "chatgpt.com"));
        assert!(domains.iter().any(|d| d == "gemini.google.com"));
        assert!(domains.iter().any(|d| d == "grok.com"));
        assert!(domains.iter().any(|d| d == "claude.ai"));
        assert!(is_ai("chatgpt"));
        assert!(!is_ai("youtube"));
    }

    #[tokio::test]
    #[ignore = "требует сеть и DoH"]
    async fn doh_resolves_chatgpt() {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap();
        let resolved = resolve(&client, "chatgpt.com").await;
        assert!(
            resolved.map(|(_, ips)| !ips.is_empty()).unwrap_or(false),
            "DoH должен вернуть хотя бы один IP"
        );
    }
}
