//! Парсинг share-ссылок и подписок в outbound-конфиг sing-box.
//!
//! Поддержка: vless (включая REALITY), vmess, trojan, shadowsocks, hysteria2, tuic.
//! Возвращаем готовый JSON-объект outbound с тегом `proxy`, чтобы движок просто
//! подставлял выбранный сервер в конфиг.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use serde_json::{Map, Value, json};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Vless,
    Vmess,
    Trojan,
    Shadowsocks,
    Hysteria2,
    Tuic,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Vless => "vless",
            Protocol::Vmess => "vmess",
            Protocol::Trojan => "trojan",
            Protocol::Shadowsocks => "ss",
            Protocol::Hysteria2 => "hysteria2",
            Protocol::Tuic => "tuic",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedServer {
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    /// Готовый outbound для sing-box (tag = "proxy").
    pub outbound: Value,
    /// Исходная share-ссылка (для хранения и повторного разбора).
    pub raw_link: String,
}

impl ParsedServer {
    /// Рекламные заглушки из подписок («перейдите в бота», «скоро отключим»):
    /// у них фальшивый хост или нулевой UUID. Выбирать их нельзя.
    pub fn is_placeholder(&self) -> bool {
        let host = self.host.to_ascii_lowercase();
        if host.is_empty() || host == "app.deprecated" || host.ends_with(".deprecated") {
            return true;
        }
        let zero_id = self
            .outbound
            .get("uuid")
            .or_else(|| self.outbound.get("password"))
            .and_then(|v| v.as_str())
            .map(|id| {
                id.chars()
                    .all(|c| c == '0' || c == '-')
            })
            .unwrap_or(false);
        zero_id
    }
}

#[derive(Debug, Default)]
pub struct ParseOutcome {
    pub servers: Vec<ParsedServer>,
    pub errors: Vec<String>,
}

pub fn parse_link(link: &str) -> Result<ParsedServer, String> {
    let trimmed = link.trim();
    let mut parsed = parse_link_inner(trimmed)?;
    parsed.raw_link = trimmed.to_string();
    Ok(parsed)
}

fn parse_link_inner(link: &str) -> Result<ParsedServer, String> {
    if link.is_empty() {
        return Err("пустая ссылка".into());
    }
    if let Some(body) = link.strip_prefix("vmess://") {
        return parse_vmess(body);
    }
    if let Some(body) = link.strip_prefix("ss://") {
        return parse_ss(body);
    }
    let url = Url::parse(link).map_err(|e| format!("неверная ссылка: {e}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| "нет хоста в ссылке".to_string())?
        .trim_matches(['[', ']'])
        .to_string();
    let port = url
        .port()
        .ok_or_else(|| "нет порта в ссылке".to_string())?;
    let name = if url.fragment().unwrap_or("").is_empty() {
        format!(
            "{} {}:{}",
            url.scheme().to_uppercase(),
            host,
            port
        )
    } else {
        percent_decode(url.fragment().unwrap_or(""))
    };

    match url.scheme() {
        "vless" => parse_vless(&url, host, port, name),
        "trojan" => parse_trojan(&url, host, port, name),
        "hysteria2" | "hy2" => parse_hysteria2(&url, host, port, name),
        "tuic" => parse_tuic(&url, host, port, name),
        other => Err(format!("протокол {other} пока не поддерживается")),
    }
}

fn parse_vless(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let uuid = percent_decode(url.username());
    if uuid.is_empty() {
        return Err("vless: нет UUID".into());
    }
    let q = query_map(url);
    if q.get("type").map(String::as_str) == Some("xhttp") {
        // sing-box 1.14 знает только http/ws/quic/grpc/httpupgrade.
        return Err("XHTTP пока не поддерживается sing-box — выберите другой сервер".into());
    }
    let security = q.get("security").map(String::as_str).unwrap_or("none");
    let flow = q.get("flow").filter(|s| !s.is_empty()).cloned();

    let mut ob = Map::new();
    ob.insert("type".into(), json!("vless"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("uuid".into(), json!(uuid));
    if let Some(flow) = flow {
        ob.insert("flow".into(), json!(flow));
    }
    if matches!(security, "tls" | "reality" | "xtls") {
        let tls = tls_block(
            &q,
            &host,
            matches!(security, "reality"),
        );
        ob.insert("tls".into(), tls);
    }
    if let Some(tr) = transport_block(&q) {
        ob.insert("transport".into(), tr);
    }
    Ok(ParsedServer {
        name,
        protocol: Protocol::Vless,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
}

fn parse_vmess(body: &str) -> Result<ParsedServer, String> {
    let decoded = decode_b64(body.trim()).ok_or_else(|| "vmess: не удалось декодировать base64".to_string())?;
    let v: Value = serde_json::from_str(&decoded).map_err(|e| format!("vmess: неверный JSON: {e}"))?;
    let get = |k: &str| -> Option<String> {
        match v.get(k) {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => None,
        }
    };
    let host = get("add").ok_or_else(|| "vmess: нет add".to_string())?;
    let port: u16 = get("port")
        .ok_or_else(|| "vmess: нет port".to_string())?
        .parse()
        .map_err(|_| "vmess: порт не число".to_string())?;
    let uuid = get("id").ok_or_else(|| "vmess: нет id".to_string())?;
    let name = get("ps").unwrap_or_else(|| format!("VMESS {host}:{port}"));
    let net = get("net").unwrap_or_else(|| "tcp".into());
    let tls = get("tls").unwrap_or_default();
    let aid: u64 = get("aid").unwrap_or_else(|| "0".into()).parse().unwrap_or(0);
    let scy = get("scy").unwrap_or_else(|| "auto".into());

    let mut ob = Map::new();
    ob.insert("type".into(), json!("vmess"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("uuid".into(), json!(uuid));
    ob.insert("security".into(), json!(scy));
    ob.insert("alter_id".into(), json!(aid));

    if tls == "tls" || tls == "reality" {
        let mut tls_map = Map::new();
        tls_map.insert("enabled".into(), json!(true));
        let sni = get("sni").or_else(|| get("host"));
        if let Some(sni) = sni {
            tls_map.insert("server_name".into(), json!(sni));
        }
        if let Some(fp) = get("fp") {
            tls_map.insert("utls".into(), json!({"enabled": true, "fingerprint": fp}));
        }
        ob.insert("tls".into(), Value::Object(tls_map));
    }

    match net.as_str() {
        "ws" => {
            let mut tr = Map::new();
            tr.insert("type".into(), json!("ws"));
            tr.insert("path".into(), json!(get("path").unwrap_or_else(|| "/".into())));
            if let Some(h) = get("host") {
                tr.insert("headers".into(), json!({"Host": h}));
            }
            ob.insert("transport".into(), Value::Object(tr));
        }
        "grpc" => {
            ob.insert(
                "transport".into(),
                json!({"type": "grpc", "service_name": get("path").unwrap_or_default()}),
            );
        }
        _ => {}
    }

    Ok(ParsedServer {
        name,
        protocol: Protocol::Vmess,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
}

fn parse_trojan(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let password = percent_decode(url.username());
    if password.is_empty() {
        return Err("trojan: нет пароля".into());
    }
    let q = query_map(url);
    let mut ob = Map::new();
    ob.insert("type".into(), json!("trojan"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("password".into(), json!(password));
    ob.insert("tls".into(), tls_block(&q, &host, false));
    if let Some(tr) = transport_block(&q) {
        ob.insert("transport".into(), tr);
    }
    Ok(ParsedServer {
        name,
        protocol: Protocol::Trojan,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
}

fn parse_ss(body: &str) -> Result<ParsedServer, String> {
    let (main, fragment) = split_fragment(body);
    let name_from_frag = fragment.map(percent_decode).filter(|s| !s.is_empty());

    // SIP002: ss://base64(method:pass)@host:port
    if let Some((cred_b64, host_port)) = main.rsplit_once('@') {
        let creds = decode_b64(cred_b64)
            .or_else(|| Some(percent_decode(cred_b64)))
            .ok_or_else(|| "ss: не удалось декодировать credentials".to_string())?;
        let (method, password) = creds
            .split_once(':')
            .ok_or_else(|| "ss: ожидался method:password".to_string())?;
        let host_port = host_port.split('/').next().unwrap_or(host_port);
        let (host, port) = split_host_port(host_port)?;
        return Ok(make_ss(
            name_from_frag.unwrap_or_else(|| format!("SS {host}:{port}")),
            host,
            port,
            method,
            password,
        ));
    }

    // Легаси: ss://base64(method:pass@host:port)
    let decoded = decode_b64(main).ok_or_else(|| "ss: неверный base64".to_string())?;
    let (creds, host_port) = decoded
        .rsplit_once('@')
        .ok_or_else(|| "ss: неверный формат".to_string())?;
    let (method, password) = creds
        .split_once(':')
        .ok_or_else(|| "ss: ожидался method:password".to_string())?;
    let (host, port) = split_host_port(host_port)?;
    Ok(make_ss(
        name_from_frag.unwrap_or_else(|| format!("SS {host}:{port}")),
        host,
        port,
        method,
        password,
    ))
}

fn make_ss(name: String, host: String, port: u16, method: &str, password: &str) -> ParsedServer {
    let outbound = json!({
        "type": "shadowsocks",
        "tag": "proxy",
        "server": host,
        "server_port": port,
        "method": method,
        "password": password,
    });
    ParsedServer {
        name,
        protocol: Protocol::Shadowsocks,
        host,
        port,
        outbound,
        raw_link: String::new(),
    }
}

fn parse_hysteria2(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let mut password = percent_decode(url.username());
    if let Some(p) = url.password() {
        password.push(':');
        password.push_str(&percent_decode(p));
    }
    if password.is_empty() {
        return Err("hysteria2: нет пароля".into());
    }
    let q = query_map(url);
    let mut ob = Map::new();
    ob.insert("type".into(), json!("hysteria2"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("password".into(), json!(password));
    ob.insert("tls".into(), tls_block(&q, &host, false));
    if let Some(obfs) = q.get("obfs") {
        if obfs != "none" {
            if let Some(pw) = q.get("obfs-password") {
                ob.insert("obfs".into(), json!({"type": "salamander", "password": pw}));
            }
        }
    }
    Ok(ParsedServer {
        name,
        protocol: Protocol::Hysteria2,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
}

fn parse_tuic(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let uuid = percent_decode(url.username());
    let password = url.password().map(percent_decode).unwrap_or_default();
    if uuid.is_empty() || password.is_empty() {
        return Err("tuic: нужны uuid и пароль".into());
    }
    let q = query_map(url);
    let mut ob = Map::new();
    ob.insert("type".into(), json!("tuic"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("uuid".into(), json!(uuid));
    ob.insert("password".into(), json!(password));
    ob.insert("tls".into(), tls_block(&q, &host, false));
    ob.insert(
        "congestion_control".into(),
        json!(q.get("congestion_control").cloned().unwrap_or_else(|| "bbr".into())),
    );
    Ok(ParsedServer {
        name,
        protocol: Protocol::Tuic,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
}

fn tls_block(q: &std::collections::HashMap<String, String>, host: &str, reality: bool) -> Value {
    let mut tls = Map::new();
    tls.insert("enabled".into(), json!(true));
    let sni = q
        .get("sni")
        .or_else(|| q.get("peer"))
        .or_else(|| q.get("host"))
        .cloned()
        .unwrap_or_else(|| host.to_string());
    tls.insert("server_name".into(), json!(sni));
    let insecure = q
        .get("allowInsecure")
        .or_else(|| q.get("insecure"))
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if insecure {
        tls.insert("insecure".into(), json!(true));
    }
    if let Some(alpn) = q.get("alpn") {
        tls.insert(
            "alpn".into(),
            json!(alpn.split(',').map(|s| s.trim()).collect::<Vec<_>>()),
        );
    }
    let fp = q.get("fp").cloned().unwrap_or_else(|| "chrome".into());
    tls.insert("utls".into(), json!({"enabled": true, "fingerprint": fp}));
    if reality {
        if let Some(pbk) = q.get("pbk") {
            let mut r = Map::new();
            r.insert("enabled".into(), json!(true));
            r.insert("public_key".into(), json!(pbk));
            r.insert(
                "short_id".into(),
                json!(q.get("sid").cloned().unwrap_or_default()),
            );
            tls.insert("reality".into(), Value::Object(r));
        }
    }
    Value::Object(tls)
}

fn transport_block(q: &std::collections::HashMap<String, String>) -> Option<Value> {
    let kind = q.get("type").map(String::as_str).unwrap_or("tcp");
    match kind {
        "ws" | "httpupgrade" => {
            let mut tr = Map::new();
            tr.insert("type".into(), json!(kind));
            tr.insert(
                "path".into(),
                json!(q.get("path").cloned().unwrap_or_else(|| "/".into())),
            );
            if let Some(h) = q.get("host") {
                tr.insert("headers".into(), json!({"Host": h}));
            }
            Some(Value::Object(tr))
        }
        "grpc" => Some(json!({
            "type": "grpc",
            "service_name": q.get("serviceName").cloned().unwrap_or_default()
        })),
        "http" => Some(json!({
            "type": "http",
            "host": [q.get("host").cloned().unwrap_or_default()],
            "path": q.get("path").cloned().unwrap_or_else(|| "/".into())
        })),
        _ => None,
    }
}

fn query_map(url: &Url) -> std::collections::HashMap<String, String> {
    url.query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

pub fn percent_decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}

fn split_fragment(s: &str) -> (&str, Option<&str>) {
    match s.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    }
}

fn split_host_port(s: &str) -> Result<(String, u16), String> {
    let s = s.trim_end_matches('/');
    if let Some(rest) = s.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .ok_or_else(|| "неверный IPv6".to_string())?;
        let port = tail
            .strip_prefix(':')
            .ok_or_else(|| "нет порта".to_string())?
            .parse()
            .map_err(|_| "порт не число".to_string())?;
        return Ok((host.to_string(), port));
    }
    let (host, port) = s
        .rsplit_once(':')
        .ok_or_else(|| "нет порта".to_string())?;
    let port = port.parse().map_err(|_| "порт не число".to_string())?;
    Ok((host.to_string(), port))
}

pub fn decode_b64(s: &str) -> Option<String> {
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let variants = [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD];
    for eng in variants {
        if let Ok(bytes) = eng.decode(cleaned.as_bytes()) {
            if let Ok(text) = String::from_utf8(bytes) {
                if text.contains("://") || text.contains(':') || text.trim_start().starts_with('{') {
                    return Some(text);
                }
            }
        }
    }
    None
}

/// Разбирает тело подписки: base64 или plain-список ссылок.
pub fn parse_subscription(body: &str) -> ParseOutcome {
    let mut outcome = ParseOutcome::default();
    let text = if body.contains("://") {
        body.to_string()
    } else {
        decode_b64(body).unwrap_or_else(|| body.to_string())
    };
    if text.trim_start().starts_with('<') {
        outcome.errors.push("подписка вернула HTML вместо ссылок".into());
        return outcome;
    }
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        match parse_link(line) {
            Ok(s) => outcome.servers.push(s),
            Err(e) => outcome.errors.push(e),
        }
    }
    if outcome.servers.is_empty() && outcome.errors.is_empty() {
        outcome.errors.push("в подписке не найдено серверов".into());
    }
    outcome
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubscriptionUserInfo {
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire_unix: i64,
}

pub fn parse_userinfo(header: &str) -> SubscriptionUserInfo {
    let mut info = SubscriptionUserInfo::default();
    for part in header.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let n: u64 = v.trim().parse().unwrap_or(0);
        match k.trim() {
            "upload" => info.upload = n,
            "download" => info.download = n,
            "total" => info.total = n,
            "expire" => info.expire_unix = n as i64,
            _ => {}
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vless_reality() {
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=tcp&security=reality&pbk=PUBKEY&sid=ab12&fp=chrome&sni=www.microsoft.com&flow=xtls-rprx-vision#My%20Node";
        let s = parse_link(link).unwrap();
        assert_eq!(s.protocol, Protocol::Vless);
        assert_eq!(s.name, "My Node");
        assert_eq!(s.port, 443);
        assert_eq!(s.outbound["type"], "vless");
        assert_eq!(s.outbound["tls"]["reality"]["public_key"], "PUBKEY");
        assert_eq!(s.outbound["flow"], "xtls-rprx-vision");
    }

    #[test]
    fn vmess_ws() {
        let json = r#"{"v":"2","ps":"VM","add":"vm.example.com","port":"8443","id":"11111111-2222-3333-4444-555555555555","aid":"0","scy":"auto","net":"ws","host":"cdn.example.com","path":"/ws","tls":"tls","sni":"cdn.example.com"}"#;
        let link = format!("vmess://{}", STANDARD.encode(json));
        let s = parse_link(&link).unwrap();
        assert_eq!(s.protocol, Protocol::Vmess);
        assert_eq!(s.name, "VM");
        assert_eq!(s.outbound["transport"]["path"], "/ws");
        assert_eq!(s.outbound["tls"]["server_name"], "cdn.example.com");
    }

    #[test]
    fn ss_sip002() {
        let creds = STANDARD.encode("aes-128-gcm:secretpass");
        let link = format!("ss://{creds}@1.2.3.4:8388#SS%20Node");
        let s = parse_link(&link).unwrap();
        assert_eq!(s.protocol, Protocol::Shadowsocks);
        assert_eq!(s.outbound["method"], "aes-128-gcm");
        assert_eq!(s.outbound["password"], "secretpass");
        assert_eq!(s.name, "SS Node");
    }

    #[test]
    fn hysteria2_link() {
        let s = parse_link("hysteria2://pass@example.com:443?sni=example.com&insecure=1#Hy2").unwrap();
        assert_eq!(s.protocol, Protocol::Hysteria2);
        assert_eq!(s.outbound["tls"]["insecure"], true);
    }

    #[test]
    fn subscription_base64() {
        let body = STANDARD.encode("vless://11111111-2222-3333-4444-555555555555@a.com:443?security=tls#A\n");
        let out = parse_subscription(&body);
        assert_eq!(out.servers.len(), 1);
        assert!(out.errors.is_empty());
    }

    #[test]
    fn userinfo() {
        let info = parse_userinfo("upload=10; download=20; total=100; expire=1700000000");
        assert_eq!(info.upload, 10);
        assert_eq!(info.download, 20);
        assert_eq!(info.total, 100);
        assert_eq!(info.expire_unix, 1700000000);
    }
}
