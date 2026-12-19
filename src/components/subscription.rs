//! Парсинг share-ссылок и подписок в outbound-конфиг sing-box.
//!
//! Поддержка: vless (включая REALITY), vmess, trojan, shadowsocks, hysteria, hysteria2, tuic, anytls, ssh, wireguard, socks, http.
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
    Hysteria,
    Hysteria2,
    Tuic,
    WireGuard,
    Socks,
    Http,
    AnyTls,
    Ssh,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Vless => "vless",
            Protocol::Vmess => "vmess",
            Protocol::Trojan => "trojan",
            Protocol::Shadowsocks => "ss",
            Protocol::Hysteria => "hysteria",
            Protocol::Hysteria2 => "hysteria2",
            Protocol::Tuic => "tuic",
            Protocol::WireGuard => "wireguard",
            Protocol::Socks => "socks",
            Protocol::Http => "http",
            Protocol::AnyTls => "anytls",
            Protocol::Ssh => "ssh",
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
    if parsed.raw_link.is_empty() {
        parsed.raw_link = trimmed.to_string();
    }
    Ok(parsed)
}

fn parse_link_inner(link: &str) -> Result<ParsedServer, String> {
    if link.is_empty() {
        return Err("пустая ссылка".into());
    }
    if link.contains("[Interface]") && link.contains("[Peer]") {
        return parse_wireguard_conf(link);
    }
    if let Some(body) = link.strip_prefix("vmess://") {
        return parse_vmess(body);
    }
    if let Some(body) = link.strip_prefix("ss://") {
        return parse_ss(body);
    }
    let normalized = sanitize_port_hopping_url(link);
    let url = Url::parse(&normalized).map_err(|e| format!("неверная ссылка: {e}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| "нет хоста в ссылке".to_string())?
        .trim_matches(['[', ']'])
        .to_string();
    let port = url.port().unwrap_or_else(|| match url.scheme() {
        "https" | "anytls" => 443,
        "http" => 8080,
        "socks" | "socks5" => 1080,
        "wg" | "wireguard" => 51820,
        "ssh" => 22,
        _ => 0,
    });
    if port == 0 {
        return Err("нет порта в ссылке".to_string());
    }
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
        "hysteria" => parse_hysteria(&url, host, port, name),
        "hysteria2" | "hy2" => parse_hysteria2(&url, host, port, name),
        "tuic" => parse_tuic(&url, host, port, name),
        "wg" | "wireguard" => parse_wireguard_url(&url, host, port, name),
        "socks" | "socks5" => parse_socks(&url, host, port, name),
        "http" | "https" => parse_http(&url, host, port, name),
        "anytls" => parse_anytls(&url, host, port, name),
        "ssh" => parse_ssh(&url, host, port, name),
        other => Err(format!("протокол {other} пока не поддерживается")),
    }
}

fn parse_vless(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let uuid = percent_decode(url.username());
    if uuid.is_empty() {
        return Err("vless: нет UUID".into());
    }
    let q = query_map(url);
    if matches!(q.get("type").map(String::as_str), Some("xhttp" | "splithttp")) {
        let security = q.get("security").map(String::as_str).unwrap_or("none");
        if !matches!(security, "tls" | "none") {
            return Err("XHTTP: поддерживаются TLS и обычное соединение".into());
        }
        let mut stream = json!({
            "network": "xhttp", "security": security,
            "xhttpSettings": {
                "path": q.get("path").map(String::as_str).unwrap_or("/"),
                "host": q.get("host").map(String::as_str).unwrap_or(""),
                "mode": q.get("mode").map(String::as_str).unwrap_or("auto")
            }
        });
        if let Some(extra) = q.get("extra") {
            let value: Value = serde_json::from_str(extra).map_err(|_| "XHTTP: неверный extra")?;
            if !value.is_object() { return Err("XHTTP: extra должен быть объектом".into()); }
            stream["xhttpSettings"]["extra"] = value;
        }
        if security == "tls" {
            let sni = q.get("sni").or(q.get("host")).unwrap_or(&host);
            let mut tls = json!({"serverName": sni, "fingerprint": q.get("fp").map(String::as_str).unwrap_or("chrome")});
            if let Some(alpn) = q.get("alpn") {
                tls["alpn"] = json!(alpn.split(',').map(str::trim).collect::<Vec<_>>());
            }
            if let Some(pin) = q.get("pcs").or(q.get("pinnedPeerCertSha256")) {
                tls["pinnedPeerCertSha256"] = json!(pin);
            }
            stream["tlsSettings"] = tls;
        }
        return Ok(ParsedServer {
            name, protocol: Protocol::Vless, host: host.clone(), port,
            outbound: json!({"protocol":"vless", "settings": {
                "address": host, "port": port, "id": uuid,
                "encryption": q.get("encryption").map(String::as_str).unwrap_or("none")
            }, "streamSettings": stream}),
            raw_link: String::new(),
        });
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
        let host_port = host_port.split(['?', '/']).next().unwrap_or(host_port);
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

/// Нормализует port-hopping в share-ссылках (`host:443,2000-3000` -> `host:443`),
/// чтобы `Url::parse` принимал ссылки Hysteria/Hysteria2 с диапазонами портов.
fn sanitize_port_hopping_url(link: &str) -> String {
    let Some((scheme, rest)) = link.split_once("://") else {
        return link.to_string();
    };
    if !matches!(scheme, "hysteria" | "hysteria2" | "hy2") {
        return link.to_string();
    }
    let split_idx = rest.find(['?', '/', '#']).unwrap_or(rest.len());
    let (auth_host, tail) = rest.split_at(split_idx);
    let (userinfo, hostport) = match auth_host.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, auth_host),
    };
    let clean_hostport = if let Some(pos) = hostport.rfind(':') {
        let (h, p_raw) = hostport.split_at(pos);
        if h.contains(']') || !h.contains(':') {
            let p_digits: String = p_raw[1..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if p_digits.is_empty() {
                hostport.to_string()
            } else {
                format!("{h}:{p_digits}")
            }
        } else {
            hostport.to_string()
        }
    } else {
        hostport.to_string()
    };
    match userinfo {
        Some(u) => format!("{scheme}://{u}@{clean_hostport}{tail}"),
        None => format!("{scheme}://{clean_hostport}{tail}"),
    }
}

fn parse_mbps(raw: Option<&String>, default: u64) -> u64 {
    raw.and_then(|s| {
        let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<u64>().ok()
    })
    .filter(|&v| v > 0)
    .unwrap_or(default)
}

fn parse_hysteria(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let q = query_map(url);
    let up_mbps = parse_mbps(
        q.get("upmbps").or_else(|| q.get("up_mbps")).or_else(|| q.get("up")),
        100,
    );
    let down_mbps = parse_mbps(
        q.get("downmbps").or_else(|| q.get("down_mbps")).or_else(|| q.get("down")),
        100,
    );
    let auth = q
        .get("auth")
        .or_else(|| q.get("auth_str"))
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| percent_decode(url.username()));
    let mut ob = Map::new();
    ob.insert("type".into(), json!("hysteria"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("up_mbps".into(), json!(up_mbps));
    ob.insert("down_mbps".into(), json!(down_mbps));
    if !auth.is_empty() {
        ob.insert("auth_str".into(), json!(auth));
    }
    let obfs_param = q
        .get("obfsParam")
        .or_else(|| q.get("obfs_param"))
        .filter(|s| !s.is_empty())
        .cloned();
    if let Some(obfs) = obfs_param {
        ob.insert("obfs".into(), json!(obfs));
    }
    let mut tls = tls_block(&q, &host, false);
    if let Some(obj) = tls.as_object_mut() {
        if !obj.contains_key("alpn") {
            obj.insert("alpn".into(), json!(["h3"]));
        }
    }
    ob.insert("tls".into(), tls);
    Ok(ParsedServer {
        name,
        protocol: Protocol::Hysteria,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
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

fn parse_anytls(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let password = percent_decode(url.username());
    if password.is_empty() {
        return Err("anytls: отсутствует пароль".into());
    }
    let q = query_map(url);
    let mut ob = Map::new();
    ob.insert("type".into(), json!("anytls"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("password".into(), json!(password));
    ob.insert("tls".into(), tls_block(&q, &host, false));
    Ok(ParsedServer {
        name,
        protocol: Protocol::AnyTls,
        host,
        port,
        outbound: Value::Object(ob),
        raw_link: String::new(),
    })
}

fn parse_ssh(url: &Url, host: String, port: u16, name: String) -> Result<ParsedServer, String> {
    let user = percent_decode(url.username());
    if user.is_empty() {
        return Err("ssh: отсутствует имя пользователя".into());
    }
    let mut ob = Map::new();
    ob.insert("type".into(), json!("ssh"));
    ob.insert("tag".into(), json!("proxy"));
    ob.insert("server".into(), json!(host));
    ob.insert("server_port".into(), json!(port));
    ob.insert("user".into(), json!(user));
    if let Some(pw) = url.password() {
        let pass = percent_decode(pw);
        if !pass.is_empty() {
            ob.insert("password".into(), json!(pass));
        }
    }
    Ok(ParsedServer {
        name,
        protocol: Protocol::Ssh,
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
        let list: Vec<&str> = alpn
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !list.is_empty() {
            tls.insert("alpn".into(), json!(list));
        }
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

fn parse_wireguard_url(
    url: &Url,
    host: String,
    port: u16,
    name: String,
) -> Result<ParsedServer, String> {
    let q = query_map(url);
    let private_key = if !url.username().is_empty() {
        percent_decode(url.username())
    } else {
        q.get("private_key")
            .or_else(|| q.get("privkey"))
            .cloned()
            .unwrap_or_default()
    };
    let public_key = q
        .get("public_key")
        .or_else(|| q.get("pubkey"))
        .or_else(|| q.get("pk"))
        .cloned()
        .unwrap_or_default();
    if private_key.is_empty() || public_key.is_empty() {
        return Err("WireGuard: нужен PrivateKey и PublicKey".into());
    }
    let addrs: Vec<String> = q
        .get("address")
        .or_else(|| q.get("addr"))
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["10.0.0.2/32".into()]);
    let allowed: Vec<String> = q
        .get("allowed")
        .or_else(|| q.get("allowed_ips"))
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["0.0.0.0/0".into()]);
    let mut peer = Map::new();
    peer.insert("address".into(), json!(host));
    peer.insert("port".into(), json!(port));
    peer.insert("public_key".into(), json!(public_key));
    peer.insert("allowed_ips".into(), json!(allowed));
    if let Some(psk) = q.get("psk").or_else(|| q.get("preshared_key")).filter(|s| !s.is_empty()) {
        peer.insert("pre_shared_key".into(), json!(psk));
    }
    let mut out = Map::new();
    out.insert("type".into(), json!("wireguard"));
    out.insert("tag".into(), json!("proxy"));
    out.insert("address".into(), json!(addrs));
    out.insert("private_key".into(), json!(private_key));
    if let Some(mtu) = q.get("mtu").and_then(|m| m.parse::<u16>().ok()) {
        out.insert("mtu".into(), json!(mtu));
    }
    out.insert("peers".into(), json!([Value::Object(peer)]));
    Ok(ParsedServer {
        name,
        protocol: Protocol::WireGuard,
        host,
        port,
        outbound: Value::Object(out),
        raw_link: String::new(),
    })
}

fn parse_wireguard_conf(conf: &str) -> Result<ParsedServer, String> {
    let mut privkey = String::new();
    let mut address = String::new();
    let mut mtu: Option<u16> = None;
    let mut pubkey = String::new();
    let mut psk = String::new();
    let mut endpoint = String::new();
    let mut allowed = String::new();
    let mut amnezia = false;
    let mut section = "";
    for raw_line in conf.lines() {
        let line = raw_line.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line.trim_matches(['[', ']']).trim();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if matches!(
            key.as_str(),
            "jc" | "jmin" | "jmax" | "s1" | "s2" | "h1" | "h2" | "h3" | "h4"
        ) {
            amnezia = true;
            continue;
        }
        match (section.to_ascii_lowercase().as_str(), key.as_str()) {
            ("interface", "privatekey") => privkey = val.to_string(),
            ("interface", "address") => address = val.to_string(),
            ("interface", "mtu") => mtu = val.parse().ok(),
            ("peer", "publickey") => pubkey = val.to_string(),
            ("peer", "presharedkey") => psk = val.to_string(),
            ("peer", "endpoint") => endpoint = val.to_string(),
            ("peer", "allowedips") => allowed = val.to_string(),
            _ => {}
        }
    }
    if privkey.is_empty() || pubkey.is_empty() || endpoint.is_empty() {
        return Err("WireGuard-конфиг неполный: нужны PrivateKey, PublicKey и Endpoint".into());
    }
    let (host, port) = split_host_port(&endpoint)?;
    if address.is_empty() {
        address = "10.0.0.2/32".into();
    }
    if allowed.is_empty() {
        allowed = "0.0.0.0/0".into();
    }
    let enc = |s: &str| {
        percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
    };
    let label = if amnezia {
        format!("AmneziaWG ({host})")
    } else {
        format!("WireGuard ({host})")
    };
    let authority_host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let mut canonical = format!(
        "wg://{}@{authority_host}:{port}?pk={}&address={}&allowed={}",
        enc(&privkey),
        enc(&pubkey),
        enc(&address),
        enc(&allowed)
    );
    if !psk.is_empty() {
        canonical.push_str(&format!("&psk={}", enc(&psk)));
    }
    if let Some(m) = mtu {
        canonical.push_str(&format!("&mtu={m}"));
    }
    canonical.push_str(&format!("#{}", enc(&label)));
    let url = Url::parse(&canonical).map_err(|e| e.to_string())?;
    let mut parsed = parse_wireguard_url(&url, host, port, label)?;
    parsed.raw_link = canonical;
    Ok(parsed)
}

fn parse_socks(
    url: &Url,
    host: String,
    port: u16,
    name: String,
) -> Result<ParsedServer, String> {
    let mut out = Map::new();
    out.insert("type".into(), json!("socks"));
    out.insert("tag".into(), json!("proxy"));
    out.insert("server".into(), json!(host));
    out.insert("server_port".into(), json!(port));
    out.insert("version".into(), json!("5"));
    if !url.username().is_empty() {
        out.insert("username".into(), json!(percent_decode(url.username())));
    }
    if let Some(pass) = url.password() {
        out.insert("password".into(), json!(percent_decode(pass)));
    }
    Ok(ParsedServer {
        name,
        protocol: Protocol::Socks,
        host,
        port,
        outbound: Value::Object(out),
        raw_link: String::new(),
    })
}

fn parse_http(
    url: &Url,
    host: String,
    port: u16,
    name: String,
) -> Result<ParsedServer, String> {
    let mut out = Map::new();
    out.insert("type".into(), json!("http"));
    out.insert("tag".into(), json!("proxy"));
    out.insert("server".into(), json!(host));
    out.insert("server_port".into(), json!(port));
    if !url.username().is_empty() {
        out.insert("username".into(), json!(percent_decode(url.username())));
    }
    if let Some(pass) = url.password() {
        out.insert("password".into(), json!(percent_decode(pass)));
    }
    if url.scheme() == "https" {
        out.insert(
            "tls".into(),
            json!({"enabled": true, "server_name": host}),
        );
    }
    Ok(ParsedServer {
        name,
        protocol: Protocol::Http,
        host,
        port,
        outbound: Value::Object(out),
        raw_link: String::new(),
    })
}

/// Умный разбор вставки: отличает WireGuard `.conf`, подписки `http(s)://` и пачки ключей.
pub fn parse_batch(text: &str) -> (Vec<String>, ParseOutcome) {
    let trimmed = text.trim();
    if trimmed.contains("[Interface]") && trimmed.contains("[Peer]") {
        let mut outcome = ParseOutcome::default();
        match parse_wireguard_conf(trimmed) {
            Ok(s) => outcome.servers.push(s),
            Err(e) => outcome.errors.push(e),
        }
        return (Vec::new(), outcome);
    }
    let mut subs = Vec::new();
    let mut outcome = ParseOutcome::default();
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let is_http_sub = if line.starts_with("http://") || line.starts_with("https://") {
            Url::parse(line)
                .map(|u| {
                    u.username().is_empty()
                        && u.password().is_none()
                        && (u.fragment().is_none() || u.path().len() > 1 || u.query().is_some())
                })
                .unwrap_or(false)
        } else {
            false
        };
        if is_http_sub {
            subs.push(line.to_string());
        } else {
            match parse_link(line) {
                Ok(s) => outcome.servers.push(s),
                Err(e) => outcome.errors.push(e),
            }
        }
    }
    (subs, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_vless_xhttp_stream_up() {
        let parsed = parse_link("vless://11111111-2222-4333-8444-555555555555@192.0.2.1:443?type=xhttp&mode=stream-up&security=tls&sni=front.example&path=%2Fa#XHTTP").unwrap();
        assert_eq!(parsed.protocol, Protocol::Vless);
        assert!(super::super::xhttp::is_xhttp(&parsed.outbound));
        let stream = &parsed.outbound["streamSettings"];
        assert_eq!(stream["xhttpSettings"]["mode"], "stream-up");
        assert_eq!(stream["xhttpSettings"]["path"], "/a");
        assert_eq!(stream["tlsSettings"]["serverName"], "front.example");
    }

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

    #[test]
    fn wireguard_conf_and_socks5() {
        let conf = "[Interface]\nPrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\nAddress = 10.7.0.2/32\nMTU = 1420\n\n[Peer]\nPublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\nEndpoint = 1.2.3.4:51820\nAllowedIPs = 0.0.0.0/0\n";
        let wg = parse_link(conf).unwrap();
        assert_eq!(wg.protocol, Protocol::WireGuard);
        assert_eq!(wg.outbound["type"], "wireguard");
        assert_eq!(wg.outbound["peers"][0]["port"], 51820);
        assert!(wg.raw_link.starts_with("wg://"));
        assert_eq!(parse_link(&wg.raw_link).unwrap().port, 51820);

        let socks = parse_link("socks5://user:pass@127.0.0.1:1080#MySocks").unwrap();
        assert_eq!(socks.protocol, Protocol::Socks);
        assert_eq!(socks.outbound["type"], "socks");
        assert_eq!(socks.outbound["username"], "user");
    }

    #[test]
    fn hysteria_v1_and_port_hopping() {
        let link = "hysteria://auto.example.com:443,2000-3000?protocol=udp&auth=secret123&peer=sni.example.com&insecure=1&upmbps=150&downmbps=300&obfsParam=obfskey#Автовыбор";
        let hy = parse_link(link).unwrap();
        assert_eq!(hy.protocol, Protocol::Hysteria);
        assert_eq!(hy.port, 443);
        assert_eq!(hy.outbound["type"], "hysteria");
        assert_eq!(hy.outbound["auth_str"], "secret123");
        assert_eq!(hy.outbound["up_mbps"], 150);
        assert_eq!(hy.outbound["down_mbps"], 300);
        assert_eq!(hy.outbound["obfs"], "obfskey");
        assert_eq!(hy.outbound["tls"]["server_name"], "sni.example.com");
        assert_eq!(hy.outbound["tls"]["insecure"], true);
    }

    #[test]
    fn anytls_and_ssh_links() {
        let anytls = parse_link("anytls://secret-pass@node.example.com:8443?sni=cdn.example.com&insecure=1#AnyTLS").unwrap();
        assert_eq!(anytls.protocol, Protocol::AnyTls);
        assert_eq!(anytls.port, 8443);
        assert_eq!(anytls.outbound["type"], "anytls");
        assert_eq!(anytls.outbound["password"], "secret-pass");
        assert_eq!(anytls.outbound["tls"]["server_name"], "cdn.example.com");
        assert_eq!(anytls.outbound["tls"]["insecure"], true);

        let ssh = parse_link("ssh://tunnel:sshpass@1.2.3.4#MySSH").unwrap();
        assert_eq!(ssh.protocol, Protocol::Ssh);
        assert_eq!(ssh.port, 22);
        assert_eq!(ssh.outbound["type"], "ssh");
        assert_eq!(ssh.outbound["user"], "tunnel");
        assert_eq!(ssh.outbound["password"], "sshpass");
    }
}
