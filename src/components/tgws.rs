//! Health встроенного Telegram-прокси.
//!
//! Сам прокси живёт в нашем процессе (`components::tgws_native`); здесь
//! осталась только проверка, что локальный порт отвечает, и тест ссылки.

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

/// Живая сквозная проверка, работает ли TgWsProxy без VPN: проверяем прямой
/// WebSocket-шлюз Telegram (`149.154.167.220:443`) и при включённом CF-зеркале -
/// доступность Cloudflare-зеркал. Только если недоступно и то и другое,
/// TgWsProxy переключается на маршрут через рабочий VPN.
pub async fn upstream_direct_ok(direct_socks_port: Option<u16>, use_cfproxy: bool) -> bool {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_millis(1600))
        .timeout(std::time::Duration::from_millis(2200));
    if let Some(port) = direct_socks_port {
        if let Ok(proxy) = reqwest::Proxy::all(format!("socks5h://127.0.0.1:{port}")) {
            builder = builder.proxy(proxy);
        }
    }
    let Ok(client) = builder.build() else {
        return false;
    };
    if client.get("https://149.154.167.220/").send().await.is_ok() {
        return true;
    }
    if use_cfproxy {
        let cf_domains =
            tg_ws_proxy_plus::routing::Domains::new(&tg_ws_proxy_plus::config::Config::default());
        if direct_socks_port.is_none() {
            if let Ok(net) = tg_ws_proxy_plus::network::Network::new(0) {
                for domain in cf_domains.list.iter().take(4) {
                    let host = format!("kws2.{domain}");
                    if tokio::time::timeout(
                        std::time::Duration::from_millis(2000),
                        net.h2_stream(&host),
                    )
                    .await
                    .is_ok_and(|res| res.is_ok())
                        || tokio::time::timeout(
                            std::time::Duration::from_millis(2000),
                            net.websocket(&host, &host, "/apiws", false, false),
                        )
                        .await
                        .is_ok_and(|res| res.is_ok())
                    {
                        return true;
                    }
                }
            }
        }
        for domain in cf_domains.list.iter().take(4) {
            if client
                .get(format!("https://kws2.{domain}/apiws"))
                .send()
                .await
                .is_ok()
            {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::core::config::TgConfig;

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
