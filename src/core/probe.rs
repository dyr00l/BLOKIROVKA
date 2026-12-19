//! Движок проб: HTTP/TCP через разные пути (system / direct SOCKS / proxy SOCKS).
//! Все пробы асинхронные, с таймаутами и без паник.

use std::time::{Duration, Instant};

use futures_util::future::join_all;
use reqwest::Client;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::core::targets::{Expect, Service, Target, TargetKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProbePath {
    /// Обычный системный путь (TUN/без TUN - как настроено).
    System,
    /// Через SOCKS sing-box с outbound=direct (Zapret его видит).
    Direct,
    /// Через SOCKS sing-box с выбранным VPN-сервером.
    Proxy,
}

impl ProbePath {
    pub fn label(self) -> &'static str {
        match self {
            ProbePath::System => "system",
            ProbePath::Direct => "direct",
            ProbePath::Proxy => "proxy",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub service_id: String,
    pub service_title: String,
    pub target: String,
    pub path: ProbePath,
    pub ok: bool,
    /// Сервер ответил HTTP 403 по региону или редиректом на `unsupported_country`:
    /// Zapret тут не поможет, Auto сразу ведёт домен в VPN.
    pub geo_blocked: bool,
    pub latency_ms: u64,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub at: String,
}

impl ProbeResult {
    pub fn short(&self) -> String {
        if self.ok {
            format!("{} {} мс", self.target, self.latency_ms)
        } else {
            format!(
                "{} - {}",
                self.target,
                self.error.as_deref().unwrap_or("ошибка")
            )
        }
    }
}

#[derive(Clone)]
pub struct Prober {
    system: Client,
    system_v4: Client,
    direct: Option<Client>,
    proxy: Option<Client>,
    direct_port: u16,
    proxy_port: u16,
}

impl Prober {
    pub fn new(direct_port: u16, proxy_port: u16) -> Self {
        let system = build_client(None);
        let direct = Some(build_client(Some(direct_port)));
        let proxy = Some(build_client(Some(proxy_port)));
        Self {
            system,
            system_v4: build_probe_client(None, true),
            direct,
            proxy,
            direct_port,
            proxy_port,
        }
    }

    fn client(&self, path: ProbePath) -> &Client {
        match path {
            ProbePath::System => &self.system,
            ProbePath::Direct => self.direct.as_ref().unwrap_or(&self.system),
            ProbePath::Proxy => self.proxy.as_ref().unwrap_or(&self.system),
        }
    }

    pub async fn probe_service(&self, service: &Service, path: ProbePath) -> Vec<ProbeResult> {
        let client = self.client(path);
        let futures = service.targets.iter().map(|t| self.probe_one(client, service, t, path));
        join_all(futures).await
    }

    /// Все цели всех сервисов проверяются одновременно: один медленный сервис
    /// не задерживает остальные.
    pub async fn probe_many(
        &self,
        services: &[Service],
        path: ProbePath,
    ) -> Vec<ProbeResult> {
        let client = self.client(path);
        let futures = services
            .iter()
            .flat_map(|s| s.targets.iter().map(move |t| self.probe_one(client, s, t, path)));
        join_all(futures).await
    }

    async fn probe_one(
        &self,
        client: &Client,
        service: &Service,
        target: &Target,
        path: ProbePath,
    ) -> ProbeResult {
        let started = Instant::now();
        let mut result = ProbeResult {
            service_id: service.id.to_string(),
            service_title: service.title.to_string(),
            target: target.label.to_string(),
            path,
            ok: false,
            geo_blocked: false,
            latency_ms: 0,
            status: None,
            error: None,
            at: crate::util::now_rfc3339(),
        };

        match target.kind {
            TargetKind::Tcp { host, port } => {
                let socks_port = match path {
                    ProbePath::System => None,
                    ProbePath::Direct => Some(self.direct_port).filter(|&p| p != 0),
                    ProbePath::Proxy => Some(self.proxy_port).filter(|&p| p != 0),
                };
                match tokio::time::timeout(
                    Duration::from_secs(2),
                    probe_tcp(host, port, socks_port),
                )
                .await
                {
                    Ok(Ok(())) => result.ok = true,
                    Ok(Err(msg)) => result.error = Some(msg),
                    Err(_) => result.error = Some("таймаут TCP".into()),
                }
            }
            TargetKind::Http {
                url,
                expect,
                reject_block_page,
            } => match self.http_request(client, url, path).await {
                Ok(mut resp) => {
                    let status = resp.status().as_u16();
                    result.status = Some(status);
                    let matched = match expect {
                        Expect::Status(s) => status == s,
                        Expect::AnyBelow(limit) => status < limit,
                    };
                    // Для геоблоков важны и ответы вне ожидаемого диапазона.
                    // Читаем только начало страницы, не скачивая её целиком.
                    let mut sample = Vec::new();
                    while sample.len() <= BODY_LIMIT {
                        match resp.chunk().await {
                            Ok(Some(bytes)) => {
                                let take = bytes.len().min(BODY_LIMIT + 1 - sample.len());
                                sample.extend_from_slice(&bytes[..take]);
                            }
                            Ok(None) => break,
                            Err(_) => {
                                result.error = Some("ответ прерван".into());
                                break;
                            }
                        }
                    }
                    let body = String::from_utf8_lossy(&sample);
                    if is_geo_block(status, resp.url().as_str(), &body) {
                        result.geo_blocked = true;
                        result.error = Some(format!("геоблок (HTTP {status})"));
                    } else if !matched {
                        result.error = Some(format!("HTTP {status}"));
                    } else if matches!(expect, Expect::Status(204)) && !body.trim().is_empty() {
                        result.error = Some("непустой ответ на generate_204".into());
                    } else if reject_block_page && is_block_page(&body) {
                        result.error = Some("похоже на заглушку провайдера".into());
                    } else {
                        result.ok = result.error.is_none();
                    }
                }
                Err(e) => result.error = Some(classify(&e.to_string())),
            },
        }

        result.latency_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        result
    }

    async fn http_request(
        &self,
        client: &Client,
        url: &str,
        path: ProbePath,
    ) -> reqwest::Result<reqwest::Response> {
        let started = Instant::now();
        match client.get(url).send().await {
            // У части сетей IPv6 принимает TCP, но сбрасывает TLS. Повторяем
            // только системную GET-пробу в пределах исходных трёх секунд.
            Err(err) if path == ProbePath::System && err.is_connect() => {
                let left = Duration::from_secs(3).saturating_sub(started.elapsed());
                if left < Duration::from_millis(250) {
                    return Err(err);
                }
                self.system_v4.get(url).timeout(left).send().await
            }
            other => other,
        }
    }
}

async fn probe_tcp(host: &str, port: u16, socks_port: Option<u16>) -> Result<(), String> {
    let Some(socks) = socks_port else {
        tokio::net::TcpStream::connect((host, port))
            .await
            .map(|_| ())
            .map_err(|e| classify(&e.to_string()))?;
        return Ok(());
    };
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", socks))
        .await
        .map_err(|e| classify(&format!("SOCKS: {e}")))?;
    stream
        .write_all(&[5, 1, 0])
        .await
        .map_err(|e| classify(&format!("SOCKS: {e}")))?;
    let mut greet = [0u8; 2];
    stream
        .read_exact(&mut greet)
        .await
        .map_err(|e| classify(&format!("SOCKS: {e}")))?;
    if greet != [5, 0] {
        return Err("SOCKS недоступен".into());
    }
    let host_bytes = host.as_bytes();
    let len = u8::try_from(host_bytes.len()).map_err(|_| "TCP: длинный хост".to_string())?;
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[5, 1, 0, 3, len]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&port.to_be_bytes());
    stream
        .write_all(&req)
        .await
        .map_err(|e| classify(&format!("SOCKS: {e}")))?;
    let mut head = [0u8; 4];
    stream
        .read_exact(&mut head)
        .await
        .map_err(|e| classify(&format!("SOCKS: {e}")))?;
    if head[1] != 0 {
        return Err(format!("SOCKS: код {}", head[1]));
    }
    Ok(())
}

fn build_client(socks_port: Option<u16>) -> Client {
    build_probe_client(socks_port, false)
}

fn build_probe_client(socks_port: Option<u16>, ipv4: bool) -> Client {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(3))
        .connect_timeout(Duration::from_secs(2))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .redirect(reqwest::redirect::Policy::limited(3))
        .pool_max_idle_per_host(0)
        // Пробы должны идти тем путём, который задаёт приложение, а не через
        // HTTP_PROXY/HTTPS_PROXY из окружения: иначе «системный» путь врёт.
        .no_proxy();
    if ipv4 {
        builder = builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }
    if let Some(port) = socks_port {
        if let Ok(proxy) = reqwest::Proxy::all(format!("socks5h://127.0.0.1:{port}")) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build().unwrap_or_else(|_| Client::new())
}

fn classify(err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        "таймаут".into()
    } else if lower.contains("dns") || lower.contains("resolve") {
        "DNS".into()
    } else if lower.contains("connection reset") || lower.contains("reset by peer") {
        "RST".into()
    } else if lower.contains("certificate") || lower.contains("tls") {
        "TLS".into()
    } else if lower.contains("connection refused") {
        "отказ соединения".into()
    } else if lower.contains("socks") {
        "SOCKS недоступен".into()
    } else {
        crate::util::clamp_text(err, 80)
    }
}

const BODY_LIMIT: usize = 16_384;

fn is_block_page(body: &str) -> bool {
    if body.len() > BODY_LIMIT {
        return false;
    }
    let lower = body.to_lowercase();
    const MARKERS: [&str; 8] = [
        "доступ ограничен",
        "доступ заблокирован",
        "заблокирован",
        "blocked by",
        "access denied",
        "captive portal",
        "roskomnadzor",
        "zapret-info",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

/// Детектор региональной блокировки (AI-сервисы, Spotify, Cloudflare):
/// - редирект на `unsupported_country` / `region_not_supported`
/// - HTTP 451 (Unavailable For Legal Reasons)
/// - явный текст про недоступность в стране/регионе даже при HTTP 200 (Spotify, ChatGPT)
/// - HTTP 403 с текстом про страну/регион или блокировку Cloudflare.
fn is_geo_block(status: u16, final_url: &str, body: &str) -> bool {
    let url_low = final_url.to_ascii_lowercase();
    if url_low.contains("unsupported_country") || url_low.contains("region_not_supported") {
        return true;
    }
    if status == 451 {
        return true;
    }
    let mut cut = body.len().min(BODY_LIMIT);
    while cut > 0 && !body.is_char_boundary(cut) {
        cut -= 1;
    }
    let sample = &body[..cut];
    let low = sample.to_ascii_lowercase();
    const EXPLICIT_GEO_MARKERS: [&str; 9] = [
        "unsupported_country",
        "not available in your country",
        "currently not available in your country",
        "not available in your region",
        "service is not available in",
        "country_not_supported",
        "region_not_supported",
        "unable to load site",
        "chatgpt is not available",
    ];
    if EXPLICIT_GEO_MARKERS.iter().any(|m| low.contains(m)) {
        return true;
    }
    if status != 403 {
        return false;
    }
    const CF_GEO_MARKERS: [&str; 3] = [
        "cf-error-details",
        "attention required! | cloudflare",
        "you have been blocked",
    ];
    CF_GEO_MARKERS.iter().any(|m| low.contains(m))
}

/// Быстрая проверка «есть ли интернет» (для онбординга/диагностики).
pub async fn quick_online() -> bool {
    let client = build_client(None);
    matches!(
        tokio::time::timeout(
            Duration::from_secs(4),
            client.get("https://1.1.1.1/cdn-cgi/trace").send()
        )
        .await,
        Ok(Ok(r)) if r.status().is_success()
    )
}

/// Замер TCP-пинга для сервера (без ICMP): среднее по нескольким попыткам.
/// Если указан `direct_socks_port` (локальный SOCKS `in-direct` sing-box),
/// подключение идёт через физический интерфейс мимо TUN - это даёт честный
/// прямой пинг до узлов даже при активном VPN.
pub async fn tcp_ping(host: &str, port: u16, attempts: usize) -> Option<u64> {
    tcp_ping_direct(host, port, attempts, None).await
}

pub async fn tcp_ping_direct(
    host: &str,
    port: u16,
    attempts: usize,
    direct_socks_port: Option<u16>,
) -> Option<u64> {
    let target_ip = if direct_socks_port.is_none() {
        resolve_target(host, port).await
    } else {
        None
    };
    let loopback = is_loopback_target(host) || target_ip.is_some_and(|a| a.ip().is_loopback());

    let mut samples = Vec::with_capacity(attempts.max(1));
    for _ in 0..attempts.max(1) {
        let elapsed = match direct_socks_port {
            Some(socks_port) => socks5_connect_ping(socks_port, host, port, loopback).await,
            None => direct_tcp_ping(host, port, target_ip, loopback).await,
        };
        if let Some(ms) = elapsed {
            samples.push(ms);
        }
    }
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable();
    Some(samples[samples.len() / 2])
}

async fn resolve_target(host: &str, port: u16) -> Option<std::net::SocketAddr> {
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return Some(std::net::SocketAddr::new(ip, port));
    }
    let addrs: Vec<_> = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .ok()?
    .ok()?
    .collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| addrs.first())
        .copied()
}

fn is_loopback_target(host: &str) -> bool {
    let h = host.trim().trim_matches(|c| c == '[' || c == ']');
    h.eq_ignore_ascii_case("localhost")
        || h.parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

async fn direct_tcp_ping(
    host: &str,
    port: u16,
    resolved: Option<std::net::SocketAddr>,
    loopback: bool,
) -> Option<u64> {
    let started = Instant::now();
    let mut stream = match resolved {
        Some(addr) => tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::TcpStream::connect(addr),
        )
        .await
        .ok()?
        .ok()?,
        None => tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::TcpStream::connect((host, port)),
        )
        .await
        .ok()?
        .ok()?,
    };
    let connect_ms = started.elapsed().as_millis() as u64;
    if loopback {
        return Some(connect_ms);
    }
    // Живость подтверждаем ответом сервера на ClientHello: операторские
    // фильтры принимают TCP к заблокированным узлам, но глотают данные -
    // без этой проверки «мёртвый» узел получает отличный пинг (время
    // TCP-подключения) и Авто выбирает его вместо рабочего.
    measure_stream_rtt(&mut stream, host)
        .await
        .map(|rtt| rtt.max(connect_ms))
}

async fn socks5_connect_ping(
    socks_port: u16,
    host: &str,
    port: u16,
    loopback: bool,
) -> Option<u64> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let host_bytes = host.as_bytes();
    if host_bytes.is_empty() || host_bytes.len() > 255 {
        return None;
    }
    let fut = async {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", socks_port))
            .await
            .ok()?;
        s.write_all(&[0x05, 0x01, 0x00]).await.ok()?;
        let mut greet = [0u8; 2];
        s.read_exact(&mut greet).await.ok()?;
        if greet != [0x05, 0x00] {
            return None;
        }
        let mut req = Vec::with_capacity(7 + host_bytes.len());
        req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
        req.extend_from_slice(host_bytes);
        req.extend_from_slice(&port.to_be_bytes());
        let started = Instant::now();
        s.write_all(&req).await.ok()?;
        let mut hdr = [0u8; 4];
        s.read_exact(&mut hdr).await.ok()?;
        if hdr[1] != 0x00 {
            return None;
        }
        // Вычитываем BND.ADDR + BND.PORT, чтобы поток был чистым перед замером RTT.
        let tail_len = match hdr[3] {
            0x01 => 4 + 2,
            0x04 => 16 + 2,
            0x03 => {
                let mut l = [0u8; 1];
                s.read_exact(&mut l).await.ok()?;
                l[0] as usize + 2
            }
            _ => return None,
        };
        let mut tail = vec![0u8; tail_len];
        s.read_exact(&mut tail).await.ok()?;

        let connect_ms = started.elapsed().as_millis() as u64;
        if loopback {
            return Some(connect_ms);
        }
        if connect_ms >= 15 {
            return Some(connect_ms);
        }
        measure_stream_rtt(&mut s, host)
            .await
            .or_else(|| (connect_ms >= 3).then_some(connect_ms))
    };
    tokio::time::timeout(Duration::from_secs(3), fut)
        .await
        .ok()
        .flatten()
}

async fn measure_stream_rtt(s: &mut tokio::net::TcpStream, host: &str) -> Option<u64> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let hello = build_probe_client_hello(host);
    let started = Instant::now();
    s.write_all(&hello).await.ok()?;
    let mut byte = [0u8; 1];
    match tokio::time::timeout(Duration::from_millis(1600), s.read(&mut byte)).await {
        Ok(Ok(_)) => {
            let ms = started.elapsed().as_millis() as u64;
            (ms >= 2).then_some(ms)
        }
        Ok(Err(err))
            if matches!(
                err.kind(),
                std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::UnexpectedEof
            ) =>
        {
            // Мгновенный RST (< 8 мс) от локального DPI не считаем за пинг до сервера.
            let ms = started.elapsed().as_millis() as u64;
            (ms >= 8).then_some(ms)
        }
        _ => None,
    }
}

/// Минимальный валидный TLS 1.2 ClientHello с SNI для честного 1-RTT замера.
fn build_probe_client_hello(host: &str) -> Vec<u8> {
    let sni_host = if host.parse::<std::net::IpAddr>().is_err() && !host.is_empty() && host.len() <= 240 {
        Some(host.as_bytes())
    } else {
        None
    };

    let mut ext = Vec::new();
    if let Some(h) = sni_host {
        let name_len = h.len() as u16;
        let list_len = name_len + 3;
        ext.extend_from_slice(&0x0000u16.to_be_bytes()); // server_name
        ext.extend_from_slice(&(list_len + 2).to_be_bytes());
        ext.extend_from_slice(&list_len.to_be_bytes());
        ext.push(0x00); // host_name
        ext.extend_from_slice(&name_len.to_be_bytes());
        ext.extend_from_slice(h);
    }

    let mut body = Vec::with_capacity(64 + ext.len());
    body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2
    body.extend_from_slice(&[0x42; 32]); // Random
    body.push(0x00); // Session ID length
    body.extend_from_slice(&4u16.to_be_bytes()); // Cipher suites len
    body.extend_from_slice(&[0x13, 0x01, 0xc0, 0x2f]);
    body.extend_from_slice(&[0x01, 0x00]); // Compression: null
    body.extend_from_slice(&(ext.len() as u16).to_be_bytes());
    body.extend_from_slice(&ext);

    let hs_len = body.len();
    let rec_len = 4 + hs_len;
    let mut rec = Vec::with_capacity(5 + rec_len);
    rec.extend_from_slice(&[0x16, 0x03, 0x01]);
    rec.extend_from_slice(&(rec_len as u16).to_be_bytes());
    rec.push(0x01); // ClientHello
    rec.extend_from_slice(&[
        ((hs_len >> 16) & 0xff) as u8,
        ((hs_len >> 8) & 0xff) as u8,
        (hs_len & 0xff) as u8,
    ]);
    rec.extend_from_slice(&body);
    rec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn http_status_body_and_truncated_response() {
        for (code, body, extra, ok, geo) in [
            (403, "not available in your country", 0, false, true),
            (403, "forbidden", 0, false, false),
            (451, "", 0, false, true),
            (200, "ДОСТУП ЗАБЛОКИРОВАН", 0, false, false),
            (200, "обрыв", 10, false, false),
            (200, "готово", 0, true, false),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap());
            let response = format!(
                "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len() + extra
            );
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                socket.read(&mut [0; 2048]).await.unwrap();
                socket.write_all(response.as_bytes()).await.unwrap();
            });
            let mut svc = crate::core::targets::idle_check().remove(0);
            svc.targets = vec![crate::core::targets::http(
                "тест", url.leak(), Expect::Status(200), true,
            )];
            let results = Prober::new(0, 0).probe_service(&svc, ProbePath::System).await;
            server.await.unwrap();
            assert_eq!((results[0].ok, results[0].geo_blocked), (ok, geo), "{code} {body}");
        }
    }

    #[test]
    fn detects_geo_block_403_and_redirect() {
        assert!(is_geo_block(
            403,
            "https://chatgpt.com/",
            "Sorry, OpenAI's services are not available in your country."
        ));
        assert!(is_geo_block(
            200,
            "https://platform.openai.com/unsupported_country",
            "<html>unsupported_country</html>"
        ));
        assert!(is_geo_block(
            403,
            "https://claude.ai/",
            "<title>Attention Required! | Cloudflare</title><div class=\"cf-error-details\"></div>"
        ));
        assert!(is_geo_block(
            200,
            "https://open.spotify.com/",
            "<html>Spotify is currently not available in your country.</html>"
        ));
        assert!(is_geo_block(
            200,
            "https://chatgpt.com/",
            "<div>Unable to load site</div>"
        ));
        // Обычный 401 от API без ключа не считается геоблоком.
        assert!(!is_geo_block(
            401,
            "https://api.openai.com/v1/models",
            "{\"error\": \"missing_bearer\"}"
        ));
        assert!(!is_geo_block(
            403,
            "https://example.com/",
            "{\"error\": \"forbidden\"}"
        ));
    }
}
