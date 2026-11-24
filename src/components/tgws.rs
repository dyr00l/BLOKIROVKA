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
