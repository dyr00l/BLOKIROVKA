//! Движок проб: HTTP/TCP через разные пути (system / direct SOCKS / proxy SOCKS).
//! Все пробы асинхронные, с таймаутами и без паник.

use std::time::{Duration, Instant};

use futures_util::future::join_all;
use reqwest::Client;

use crate::core::targets::{Expect, Service, Target, TargetKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProbePath {
    /// Обычный системный путь (TUN/без TUN — как настроено).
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
                "{} — {}",
                self.target,
                self.error.as_deref().unwrap_or("ошибка")
            )
        }
    }
}

#[derive(Clone)]
pub struct Prober {
    system: Client,
    direct: Option<Client>,
    proxy: Option<Client>,
}

impl Prober {
    pub fn new(direct_port: u16, proxy_port: u16) -> Self {
        let system = build_client(None);
        let direct = Some(build_client(Some(direct_port)));
        let proxy = Some(build_client(Some(proxy_port)));
        Self {
            system,
            direct,
            proxy,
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
            latency_ms: 0,
            status: None,
            error: None,
            at: crate::util::now_rfc3339(),
        };

        match target.kind {
            TargetKind::Tcp { host, port } => {
                let addr = format!("{host}:{port}");
                match tokio::time::timeout(
                    Duration::from_secs(4),
                    tokio::net::TcpStream::connect(&addr),
                )
                .await
                {
                    Ok(Ok(_)) => result.ok = true,
                    Ok(Err(e)) => result.error = Some(classify(&e.to_string())),
                    Err(_) => result.error = Some("таймаут TCP".into()),
                }
            }
            TargetKind::Http {
                url,
                expect,
                reject_block_page,
            } => match client.get(url).send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    result.status = Some(status);
                    let matched = match expect {
                        Expect::Status(s) => status == s,
                        Expect::AnyBelow(limit) => status < limit,
                    };
                    if !matched {
                        result.error = Some(format!("HTTP {status}"));
                    } else {
                        // Читаем небольшой хвост, чтобы отличить заглушку провайдера.
                        let body = resp.text().await.unwrap_or_default();
                        let body_trim = body.trim();
                        let looks_blocked = reject_block_page && is_block_page(body_trim);
                        if matches!(expect, Expect::Status(204)) && !body_trim.is_empty() {
                            result.error = Some("непустой ответ на generate_204".into());
                        } else if looks_blocked {
                            result.error = Some("похоже на заглушку провайдера".into());
                        } else {
                            result.ok = true;
                        }
                    }
                }
                Err(e) => result.error = Some(classify(&e.to_string())),
            },
        }

        result.latency_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        result
    }
}

fn build_client(socks_port: Option<u16>) -> Client {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(6))
        .connect_timeout(Duration::from_secs(4))
        .user_agent("Blokirovka/0.1 (network probe)")
        .redirect(reqwest::redirect::Policy::limited(3))
        .pool_max_idle_per_host(2)
        // Пробы должны идти тем путём, который задаёт приложение, а не через
        // HTTP_PROXY/HTTPS_PROXY из окружения: иначе «системный» путь врёт.
        .no_proxy();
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

fn is_block_page(body: &str) -> bool {
    if body.len() > 16_384 {
        return false;
    }
    let lower = body.to_ascii_lowercase();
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
/// Именно TCP-соединение, а не ICMP: так видно задержку до точки входа.
pub async fn tcp_ping(host: &str, port: u16, attempts: usize) -> Option<u64> {
    let mut total = 0u64;
    let mut ok = 0u64;
    for _ in 0..attempts.max(1) {
        let started = Instant::now();
        let addr = format!("{host}:{port}");
        if let Ok(Ok(_)) = tokio::time::timeout(
            Duration::from_secs(3),
            tokio::net::TcpStream::connect(&addr),
        )
        .await
        {
            total += started.elapsed().as_millis() as u64;
            ok += 1;
        }
    }
    if ok == 0 { None } else { Some(total / ok) }
}
