//! Своё VPN-ядро на Rust: локальный SOCKS5-прокси поверх VLESS, Trojan
//! и Shadowsocks.
//!
//! Зачем: sing-box - единственный внешний процесс, и он остаётся только
//! там, где нужен TUN, REALITY, WebSocket или экзотические протоколы.
//! Для режима «только прокси» (и для запуска без прав) соединение можно
//! поднимать прямо в нашем процессе - без .exe, Job Object и конфига.

pub mod crypto;
pub mod protocol;
pub mod ss;

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use protocol::{Addr, Dialer, SsSession, Stream, Target};

/// Запущенный локальный прокси. Остановка - `stop()` или `Drop`.
pub struct Proxy {
    port: u16,
    protocol: &'static str,
    shutdown: Option<watch::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl Proxy {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn protocol(&self) -> &'static str {
        self.protocol
    }

    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.task.abort();
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.task.abort();
    }
}

/// Название протокола, если ядро умеет этот outbound.
pub fn protocol_of(outbound: &Value) -> Option<&'static str> {
    Dialer::from_outbound(outbound).map(|d| d.protocol())
}

/// Поднимает SOCKS5 на 127.0.0.1:`port`.
pub async fn start(outbound: Value, port: u16) -> Result<Proxy> {
    start_on(outbound, &[port]).await
}

/// Поднимает SOCKS5 сразу на нескольких портах: основной (для приложений)
/// и порт проверок, чтобы пробы `proxy_ok` шли через то же ядро.
pub async fn start_on(outbound: Value, ports: &[u16]) -> Result<Proxy> {
    let dialer = Dialer::from_outbound(&outbound)
        .ok_or_else(|| anyhow::anyhow!("протокол не поддерживается Rust-ядром"))?;
    let protocol = dialer.protocol();
    let (first, rest) = ports
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("не задан порт локального прокси"))?;
    let listener = TcpListener::bind(("127.0.0.1", *first))
        .await
        .with_context(|| format!("не удалось занять порт {first}"))?;
    let actual_port = listener
        .local_addr()
        .map(|addr| addr.port())
        .unwrap_or(*first);

    let mut listeners = vec![listener];
    for port in rest {
        match TcpListener::bind(("127.0.0.1", *port)).await {
            Ok(listener) => listeners.push(listener),
            // Второй порт нужен только для проверок: без него VPN работает.
            Err(err) => tracing::warn!(
                target: "engine",
                "Rust-ядро: порт {port} не занят ({err}) - проверки через прокси пропущены"
            ),
        }
    }

    let (tx, rx) = watch::channel(());
    let mut tasks = Vec::new();
    for listener in listeners {
        let dialer = dialer.clone();
        let mut stop = rx.clone();
        tasks.push(tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop.changed() => break,
                    accepted = listener.accept() => match accepted {
                        Ok((stream, peer)) => {
                            let dialer = dialer.clone();
                            tokio::spawn(async move {
                                if let Err(err) = handle(stream, dialer).await {
                                    tracing::debug!(target: "engine", "Rust-ядро: {peer} - {err:#}");
                                }
                            });
                        }
                        Err(err) => {
                            tracing::warn!(target: "engine", "Rust-ядро: accept: {err}");
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    },
                }
            }
        }));
    }
    let task = tokio::spawn(async move {
        for task in tasks {
            let _ = task.await;
        }
    });

    Ok(Proxy {
        port: actual_port,
        protocol,
        shutdown: Some(tx),
        task,
    })
}

async fn handle(mut client: TcpStream, dialer: Dialer) -> Result<()> {
    // Приветствие SOCKS5 без аутентификации.
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 5 {
        bail!("не SOCKS5");
    }
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    client.write_all(&[5, 0]).await?;

    // Запрос: поддерживаем только CONNECT.
    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 5 || req[1] != 1 {
        let _ = client.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        bail!("поддерживается только CONNECT");
    }
    let target = read_target(&mut client, req[3]).await?;

    let (remote, ss) = match tokio::time::timeout(
        std::time::Duration::from_secs(15),
        dialer.open(&target),
    )
    .await
    {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => {
            let _ = client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Err(err);
        }
        Err(_) => {
            let _ = client.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            anyhow::bail!("таймаут подключения к удалённому серверу");
        }
    };
    client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    relay(client, remote, ss).await
}

async fn read_target(client: &mut TcpStream, atyp: u8) -> Result<Target> {
    let addr = match atyp {
        1 => {
            let mut octets = [0u8; 4];
            client.read_exact(&mut octets).await?;
            Addr::Ip(std::net::Ipv4Addr::from(octets).into())
        }
        4 => {
            let mut octets = [0u8; 16];
            client.read_exact(&mut octets).await?;
            Addr::Ip(std::net::Ipv6Addr::from(octets).into())
        }
        3 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut name = vec![0u8; len[0] as usize];
            client.read_exact(&mut name).await?;
            Addr::Domain(String::from_utf8_lossy(&name).into_owned())
        }
        other => bail!("неизвестный тип адреса: {other}"),
    };
    let mut port = [0u8; 2];
    client.read_exact(&mut port).await?;
    Ok(Target {
        addr,
        port: u16::from_be_bytes(port),
    })
}

async fn relay(client: TcpStream, remote: Stream, ss: Option<SsSession>) -> Result<()> {
    match ss {
        None => {
            let mut remote = remote;
            let mut client = client;
            let _ = tokio::io::copy_bidirectional(&mut client, &mut remote).await;
            Ok(())
        }
        Some(session) => {
            let (client_rx, client_tx) = client.into_split();
            let (remote_rx, remote_tx) = tokio::io::split(remote);
            let mut writer = ss::Writer::new(remote_tx, session.writer);
            let mut reader = ss::Reader::new(remote_rx, session.method, session.master);
            let up = async move {
                let mut client_rx = client_rx;
                let _ = tokio::io::copy(&mut client_rx, &mut writer).await;
                let _ = writer.flush().await;
                let _ = writer.shutdown().await;
            };
            let down = async move {
                let mut client_tx = client_tx;
                let _ = tokio::io::copy(&mut reader, &mut client_tx).await;
                let _ = client_tx.flush().await;
                let _ = client_tx.shutdown().await;
            };
            tokio::join!(up, down);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_outbounds_are_rejected() {
        let ws = serde_json::json!({
            "type": "vless", "server": "example.com", "server_port": 443,
            "uuid": "11111111-2222-3333-4444-555555555555",
            "transport": {"type": "ws", "path": "/ws"}
        });
        assert!(protocol_of(&ws).is_none());

        let reality = serde_json::json!({
            "type": "vless", "server": "example.com", "server_port": 443,
            "uuid": "11111111-2222-3333-4444-555555555555",
            "tls": {"enabled": true, "reality": {"public_key": "x"}}
        });
        assert!(protocol_of(&reality).is_none());

        let hysteria = serde_json::json!({"type": "hysteria2", "server": "example.com", "server_port": 443});
        assert!(protocol_of(&hysteria).is_none());
    }

    #[test]
    fn supported_protocols_are_named() {
        let vless = serde_json::json!({
            "type": "vless", "server": "example.com", "server_port": 443,
            "uuid": "11111111-2222-3333-4444-555555555555",
            "tls": {"enabled": true, "server_name": "example.com"}
        });
        assert_eq!(protocol_of(&vless), Some("VLESS"));

        let trojan = serde_json::json!({
            "type": "trojan", "server": "example.com", "server_port": 443,
            "password": "secret", "tls": {"enabled": true}
        });
        assert_eq!(protocol_of(&trojan), Some("Trojan"));

        let ss = serde_json::json!({
            "type": "shadowsocks", "server": "example.com", "server_port": 8388,
            "method": "aes-256-gcm", "password": "secret"
        });
        assert_eq!(protocol_of(&ss), Some("Shadowsocks"));
    }

    /// Проверяет SOCKS5-обвязку и Trojan без TLS на локальном эхо-сервере.
    #[tokio::test]
    async fn trojan_tunnel_echoes_data() {
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let server_port = server.local_addr().unwrap().port();
        let mock = tokio::spawn(async move {
            let (mut sock, _) = server.accept().await.unwrap();
            // 56 hex + CRLF + команда + тип адреса.
            let mut head = [0u8; 60];
            sock.read_exact(&mut head).await.unwrap();
            assert_eq!(&head[56..58], b"\r\n");
            assert_eq!(head[58], 1);
            let atyp = head[59];
            let extra = match atyp {
                1 => 4,
                3 => {
                    let mut len = [0u8; 1];
                    sock.read_exact(&mut len).await.unwrap();
                    len[0] as usize
                }
                4 => 16,
                _ => 0,
            };
            let mut rest = vec![0u8; extra + 2 + 2];
            sock.read_exact(&mut rest).await.unwrap();
            let mut buf = [0u8; 1024];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                sock.write_all(&buf[..n]).await.unwrap();
            }
        });

        let outbound = serde_json::json!({
            "type": "trojan", "server": "127.0.0.1", "server_port": server_port,
            "password": "secret"
        });
        let proxy = start(outbound, 0).await.unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", proxy.port()))
            .await
            .unwrap();

        client.write_all(&[5, 1, 0]).await.unwrap();
        let mut hello = [0u8; 2];
        client.read_exact(&mut hello).await.unwrap();
        assert_eq!(hello, [5, 0]);

        let mut req = vec![5, 1, 0, 3, 11];
        req.extend_from_slice(b"example.com");
        req.extend_from_slice(&80u16.to_be_bytes());
        client.write_all(&req).await.unwrap();
        let mut reply = [0u8; 10];
        client.read_exact(&mut reply).await.unwrap();
        assert_eq!(reply[1], 0, "SOCKS5 должен подтвердить CONNECT");

        client.write_all(b"hello").await.unwrap();
        let mut echo = [0u8; 5];
        client.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"hello");

        proxy.stop();
        mock.abort();
    }
}
