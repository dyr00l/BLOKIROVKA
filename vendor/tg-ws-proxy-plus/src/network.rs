use anyhow::{Context, Result, ensure};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig},
};

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
pub type Stream = Box<dyn Io>;
pub type WebSocket = WebSocketStream<Stream>;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Network {
    tls: tokio_native_tls::TlsConnector,
    fronting: tokio_native_tls::TlsConnector,
    h2: tokio_native_tls::TlsConnector,
    upstream_socks: Arc<RwLock<Option<SocketAddr>>>,
    pub buffer: usize,
}

impl Network {
    pub fn new(buffer: usize) -> Result<Arc<Self>> {
        Self::new_with_upstream(buffer, Arc::new(RwLock::new(None)))
    }

    pub fn new_with_upstream(
        buffer: usize,
        upstream_socks: Arc<RwLock<Option<SocketAddr>>>,
    ) -> Result<Arc<Self>> {
        let tls = native_tls::TlsConnector::builder().build()?;
        let fronting = native_tls::TlsConnector::builder()
            .danger_accept_invalid_hostnames(true)
            .build()?;
        let h2 = native_tls::TlsConnector::builder()
            .request_alpns(&["h2"])
            .build()?;
        Ok(Arc::new(Self {
            tls: tls.into(),
            fronting: fronting.into(),
            h2: h2.into(),
            upstream_socks,
            buffer,
        }))
    }

    pub fn has_upstream_socks(&self) -> bool {
        self.upstream_socks.read().ok().and_then(|g| *g).is_some()
    }

    pub fn set_upstream_socks(&self, addr: Option<SocketAddr>) {
        if let Ok(mut guard) = self.upstream_socks.write() {
            *guard = addr;
        }
    }

    pub fn configure(&self, stream: &TcpStream) -> Result<()> {
        stream.set_nodelay(true)?;
        let socket = socket2::SockRef::from(stream);
        if self.buffer > 0 {
            socket.set_recv_buffer_size(self.buffer)?;
            socket.set_send_buffer_size(self.buffer)?;
        }
        socket
            .set_tcp_keepalive(&socket2::TcpKeepalive::new().with_time(Duration::from_secs(60)))?;
        Ok(())
    }

    pub async fn tcp(&self, host: &str, port: u16) -> Result<TcpStream> {
        let stream = connect_tcp_happy(host, port).await?;
        self.configure(&stream)?;
        Ok(stream)
    }

    pub async fn tcp_via_upstream(&self, host: &str, port: u16) -> Result<TcpStream> {
        let socks = self.upstream_socks.read().ok().and_then(|g| *g);
        let stream = match socks {
            Some(proxy) => timeout(CONNECT_TIMEOUT, socks5_connect(proxy, host, port))
                .await
                .context("SOCKS5 upstream connect timed out")??,
            None => connect_tcp_happy(host, port).await?,
        };
        self.configure(&stream)?;
        Ok(stream)
    }

    pub async fn stream(
        &self,
        host: &str,
        port: u16,
        sni: &str,
        secure: bool,
        fronting: bool,
    ) -> Result<Stream> {
        let tcp = self.tcp(host, port).await?;
        if !secure {
            return Ok(Box::new(tcp));
        }
        let connector = if fronting { &self.fronting } else { &self.tls };
        Ok(Box::new(
            timeout(CONNECT_TIMEOUT, connector.connect(sni, tcp))
                .await
                .context("TLS handshake timed out")??,
        ))
    }

    pub async fn h2_stream(&self, host: &str) -> Result<Stream> {
        let tcp = self.tcp(host, 443).await?;
        let stream = timeout(CONNECT_TIMEOUT, self.h2.connect(host, tcp))
            .await
            .context("H2 TLS handshake timed out")??;
        ensure!(
            stream.get_ref().negotiated_alpn()?.as_deref() == Some(b"h2"),
            "endpoint did not negotiate HTTP/2"
        );
        Ok(Box::new(stream))
    }

    pub async fn websocket(
        &self,
        host: &str,
        domain: &str,
        path: &str,
        secure: bool,
        fronting: bool,
    ) -> Result<WebSocket> {
        let sni = if fronting { "sprinthost.ru" } else { domain };
        timeout(CONNECT_TIMEOUT, async {
            let stream = self
                .stream(host, if secure { 443 } else { 80 }, sni, secure, fronting)
                .await?;
            websocket_handshake(stream, domain, path, secure).await
        })
        .await
        .context("WebSocket setup timed out")?
    }
}

pub async fn websocket_handshake(
    stream: Stream,
    domain: &str,
    path: &str,
    secure: bool,
) -> Result<WebSocket> {
    ensure!(
        path.starts_with('/') && !path.contains(['\r', '\n']),
        "invalid WebSocket path"
    );
    let mut request =
        format!("{}://{domain}{path}", if secure { "wss" } else { "ws" }).into_client_request()?;
    if !path.starts_with("/apiws?dst=") {
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", "binary".parse()?);
    }
    let limits = WebSocketConfig::default()
        .max_message_size(Some(16 * 1024 * 1024))
        .max_frame_size(Some(16 * 1024 * 1024));
    let (socket, _) =
        tokio_tungstenite::client_async_with_config(request, stream, Some(limits)).await?;
    Ok(socket)
}

async fn connect_tcp_happy(host: &str, port: u16) -> Result<TcpStream> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect(SocketAddr::new(ip, port)))
            .await
            .context("TCP connect timed out")??;
        return Ok(stream);
    }
    let resolved = timeout(Duration::from_secs(3), tokio::net::lookup_host((host, port)))
        .await
        .context("DNS lookup timed out")??;
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    for addr in resolved {
        if addr.is_ipv4() {
            v4.push(addr);
        } else {
            v6.push(addr);
        }
    }
    // IPv4 пробуем в первую очередь: во многих сетях РФ IPv6 недоступен и
    // последовательный TcpStream::connect тратит на него весь таймаут до 8 с.
    v4.extend(v6);
    ensure!(!v4.is_empty(), "DNS returned no addresses for {host}");

    let mut last_err = None;
    for addr in v4.into_iter().take(4) {
        match timeout(Duration::from_millis(1800), TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last_err = Some(anyhow::Error::from(e)),
            Err(_) => last_err = Some(anyhow::anyhow!("connect timeout for {addr}")),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("failed to connect {host}:{port}")))
}

async fn socks5_connect(proxy: SocketAddr, host: &str, port: u16) -> Result<TcpStream> {
    let mut stream = TcpStream::connect(proxy)
        .await
        .with_context(|| format!("cannot reach upstream SOCKS5 {proxy}"))?;
    stream.write_all(&[0x05, 0x01, 0x00]).await?;
    let mut greeting = [0u8; 2];
    stream.read_exact(&mut greeting).await?;
    ensure!(
        greeting[0] == 0x05 && greeting[1] == 0x00,
        "upstream SOCKS5 rejected no-auth"
    );

    let mut req = Vec::with_capacity(7 + host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            req.push(0x01);
            req.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            req.push(0x04);
            req.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            let bytes = host.as_bytes();
            ensure!(bytes.len() <= u8::MAX as usize, "host too long for SOCKS5");
            req.push(0x03);
            req.push(bytes.len() as u8);
            req.extend_from_slice(bytes);
        }
    }
    req.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&req).await?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    ensure!(
        head[0] == 0x05 && head[1] == 0x00,
        "upstream SOCKS5 connect error: {}",
        head[1]
    );
    match head[3] {
        0x01 => {
            let mut buf = [0u8; 4 + 2];
            stream.read_exact(&mut buf).await?;
        }
        0x04 => {
            let mut buf = [0u8; 16 + 2];
            stream.read_exact(&mut buf).await?;
        }
        0x03 => {
            let len = stream.read_u8().await? as usize;
            let mut buf = vec![0u8; len + 2];
            stream.read_exact(&mut buf).await?;
        }
        other => anyhow::bail!("unsupported SOCKS5 ATYP {other}"),
    }
    Ok(stream)
}
