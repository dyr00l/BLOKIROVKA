//! Протоколы своего VPN-ядра: VLESS, Trojan и Shadowsocks (legacy AEAD).
//!
//! Всё, что требует WebSocket, gRPC, REALITY или XTLS, сюда не попадает:
//! такие серверы остаются на sing-box.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::Value;
use sha2::{Digest, Sha224};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use super::crypto::{Cipher, Method, evp_bytes_to_key};

pub trait AsyncReadWrite: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncReadWrite for T {}

/// Установленное соединение с сервером до протокольного рукопожатия.
pub type Stream = Box<dyn AsyncReadWrite>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Addr {
    Ip(IpAddr),
    Domain(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub addr: Addr,
    pub port: u16,
}

impl Target {
    /// Адрес в формате SOCKS5 / Trojan: 1 - IPv4, 3 - домен, 4 - IPv6.
    fn write_socks(&self, out: &mut Vec<u8>) -> Result<()> {
        match &self.addr {
            Addr::Ip(IpAddr::V4(ip)) => {
                out.push(1);
                out.extend_from_slice(&ip.octets());
            }
            Addr::Ip(IpAddr::V6(ip)) => {
                out.push(4);
                out.extend_from_slice(&ip.octets());
            }
            Addr::Domain(name) => {
                let len = u8::try_from(name.len())
                    .map_err(|_| anyhow::anyhow!("имя домена длиннее 255 байт"))?;
                out.push(3);
                out.push(len);
                out.extend_from_slice(name.as_bytes());
            }
        }
        out.extend_from_slice(&self.port.to_be_bytes());
        Ok(())
    }

    /// Адрес в формате VLESS: 1 - IPv4, 2 - домен, 3 - IPv6.
    fn write_vless(&self, out: &mut Vec<u8>) -> Result<()> {
        match &self.addr {
            Addr::Ip(IpAddr::V4(ip)) => {
                out.push(1);
                out.extend_from_slice(&ip.octets());
            }
            Addr::Ip(IpAddr::V6(ip)) => {
                out.push(3);
                out.extend_from_slice(&ip.octets());
            }
            Addr::Domain(name) => {
                let len = u8::try_from(name.len())
                    .map_err(|_| anyhow::anyhow!("имя домена длиннее 255 байт"))?;
                out.push(2);
                out.push(len);
                out.extend_from_slice(name.as_bytes());
            }
        }
        out.extend_from_slice(&self.port.to_be_bytes());
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct TlsConfig {
    server_name: String,
    insecure: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Vless {
    host: String,
    port: u16,
    uuid: [u8; 16],
    tls: Option<TlsConfig>,
}

#[derive(Debug, Clone)]
pub(crate) struct Trojan {
    host: String,
    port: u16,
    password: String,
    tls: Option<TlsConfig>,
}

#[derive(Debug, Clone)]
pub(crate) struct Shadowsocks {
    host: String,
    port: u16,
    method: Method,
    master: Vec<u8>,
}

#[derive(Debug, Clone)]
pub(crate) struct Socks5 {
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct HttpProxy {
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
    tls: Option<TlsConfig>,
}

#[derive(Debug, Clone)]
pub enum Dialer {
    Vless(Vless),
    Trojan(Trojan),
    Shadowsocks(Shadowsocks),
    Socks5(Socks5),
    Http(HttpProxy),
}

impl Dialer {
    /// Разбирает outbound из подписки. `None` - протокол/транспорт не наш.
    pub fn from_outbound(value: &Value) -> Option<Self> {
        let kind = value.get("type")?.as_str()?;
        let host = value.get("server")?.as_str()?.to_string();
        let port = u16::try_from(value.get("server_port")?.as_u64()?).ok()?;
        if host.is_empty() || port == 0 {
            return None;
        }
        // Любой не-TCP транспорт - WebSocket, gRPC, HTTP/2 - пока не наш.
        if let Some(transport) = value.get("transport") {
            let kind = transport.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if !kind.is_empty() && kind != "tcp" {
                return None;
            }
        }
        match kind {
            "vless" => {
                let uuid = value.get("uuid")?.as_str()?;
                let uuid = uuid::Uuid::parse_str(uuid).ok()?.into_bytes();
                let flow = value.get("flow").and_then(|v| v.as_str()).unwrap_or("");
                if !flow.is_empty() {
                    return None;
                }
                let tls = tls_from(value, &host)?;
                if let Some(tls_value) = value.get("tls") {
                    if tls_value.get("reality").is_some() {
                        return None;
                    }
                }
                Some(Self::Vless(Vless {
                    host,
                    port,
                    uuid,
                    tls,
                }))
            }
            "trojan" => {
                let password = value.get("password")?.as_str()?.to_string();
                if password.is_empty() {
                    return None;
                }
                let tls = tls_from(value, &host)?;
                Some(Self::Trojan(Trojan {
                    host,
                    port,
                    password,
                    tls,
                }))
            }
            "shadowsocks" => {
                let method = Method::parse(value.get("method")?.as_str()?)?;
                if value.get("plugin").is_some() {
                    return None;
                }
                let password = value.get("password")?.as_str()?.to_string();
                let master = evp_bytes_to_key(password.as_bytes(), method.key_len());
                Some(Self::Shadowsocks(Shadowsocks {
                    host,
                    port,
                    method,
                    master,
                }))
            }
            "socks" => {
                let version = value.get("version").and_then(|v| v.as_str()).unwrap_or("5");
                if version != "5" {
                    return None;
                }
                let username = value
                    .get("username")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let password = value
                    .get("password")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                Some(Self::Socks5(Socks5 {
                    host,
                    port,
                    username,
                    password,
                }))
            }
            "http" => {
                let tls = tls_from(value, &host)?;
                let username = value
                    .get("username")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let password = value
                    .get("password")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                Some(Self::Http(HttpProxy {
                    host,
                    port,
                    username,
                    password,
                    tls,
                }))
            }
            _ => None,
        }
    }

    pub fn protocol(&self) -> &'static str {
        match self {
            Self::Vless(_) => "VLESS",
            Self::Trojan(_) => "Trojan",
            Self::Shadowsocks(_) => "Shadowsocks",
            Self::Socks5(_) => "SOCKS5",
            Self::Http(_) => "HTTP",
        }
    }

    pub async fn open(&self, target: &Target) -> Result<(Stream, Option<SsSession>)> {
        match self {
            Self::Vless(cfg) => Ok((open_vless(cfg, target).await?, None)),
            Self::Trojan(cfg) => Ok((open_trojan(cfg, target).await?, None)),
            Self::Shadowsocks(cfg) => open_ss(cfg, target).await,
            Self::Socks5(cfg) => Ok((open_socks5(cfg, target).await?, None)),
            Self::Http(cfg) => Ok((open_http_proxy(cfg, target).await?, None)),
        }
    }
}

/// Всё, что нужно, чтобы шифровать оба направления Shadowsocks.
pub struct SsSession {
    pub method: Method,
    pub master: Vec<u8>,
    pub writer: Cipher,
}

fn tls_from(value: &Value, host: &str) -> Option<Option<TlsConfig>> {
    let Some(tls) = value.get("tls") else {
        return Some(None);
    };
    if !tls.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Some(None);
    }
    let server_name = tls
        .get("server_name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(host)
        .to_string();
    let insecure = tls
        .get("insecure")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Some(Some(TlsConfig {
        server_name,
        insecure,
    }))
}

async fn tcp(host: &str, port: u16) -> Result<TcpStream> {
    TcpStream::connect((host, port))
        .await
        .with_context(|| format!("не удалось подключиться к {host}:{port}"))
}

async fn tls_wrap(stream: TcpStream, cfg: &TlsConfig) -> Result<Stream> {
    let config = tls_client_config(cfg.insecure)?;
    let server_name = ServerName::try_from(cfg.server_name.clone())
        .map_err(|_| anyhow::anyhow!("неверное имя сервера: {}", cfg.server_name))?;
    let stream = TlsConnector::from(Arc::new(config))
        .connect(server_name, stream)
        .await
        .context("TLS-рукопожатие не удалось")?;
    Ok(Box::new(stream))
}

fn tls_client_config(insecure: bool) -> Result<rustls::ClientConfig> {
    if insecure {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .context("TLS: неподдерживаемая версия")?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify(provider)))
            .with_no_client_auth();
        Ok(config)
    } else {
        use rustls_platform_verifier::ConfigVerifierExt as _;
        Ok(rustls::ClientConfig::with_platform_verifier()?)
    }
}

#[derive(Debug)]
struct NoVerify(Arc<rustls::crypto::CryptoProvider>);

impl ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0
            .signature_verification_algorithms
            .supported_schemes()
    }
}

struct VlessStream {
    inner: Stream,
    state: VlessReadState,
}

enum VlessReadState {
    NeedHeader([u8; 2], usize),
    NeedAddons(usize),
    Ready,
}

impl VlessStream {
    fn new(inner: Stream) -> Self {
        Self {
            inner,
            state: VlessReadState::NeedHeader([0u8; 2], 0),
        }
    }
}

impl AsyncRead for VlessStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        loop {
            match &mut self.state {
                VlessReadState::Ready => {
                    return std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
                }
                VlessReadState::NeedHeader(hdr, pos) => {
                    let mut p = *pos;
                    let mut h = *hdr;
                    let mut rbuf = tokio::io::ReadBuf::new(&mut h[p..]);
                    match std::pin::Pin::new(&mut self.inner).poll_read(cx, &mut rbuf) {
                        std::task::Poll::Pending => return std::task::Poll::Pending,
                        std::task::Poll::Ready(Err(e)) => return std::task::Poll::Ready(Err(e)),
                        std::task::Poll::Ready(Ok(())) => {
                            let n = rbuf.filled().len();
                            if n == 0 {
                                return std::task::Poll::Ready(Ok(()));
                            }
                            p += n;
                            if p == 2 {
                                let addons = h[1] as usize;
                                self.state = if addons > 0 {
                                    VlessReadState::NeedAddons(addons)
                                } else {
                                    VlessReadState::Ready
                                };
                            } else {
                                self.state = VlessReadState::NeedHeader(h, p);
                            }
                        }
                    }
                }
                VlessReadState::NeedAddons(rem) => {
                    let mut r = *rem;
                    let mut scratch = [0u8; 256];
                    let take = r.min(scratch.len());
                    let mut rbuf = tokio::io::ReadBuf::new(&mut scratch[..take]);
                    match std::pin::Pin::new(&mut self.inner).poll_read(cx, &mut rbuf) {
                        std::task::Poll::Pending => return std::task::Poll::Pending,
                        std::task::Poll::Ready(Err(e)) => return std::task::Poll::Ready(Err(e)),
                        std::task::Poll::Ready(Ok(())) => {
                            let n = rbuf.filled().len();
                            if n == 0 {
                                return std::task::Poll::Ready(Ok(()));
                            }
                            r -= n;
                            self.state = if r == 0 {
                                VlessReadState::Ready
                            } else {
                                VlessReadState::NeedAddons(r)
                            };
                        }
                    }
                }
            }
        }
    }
}

impl AsyncWrite for VlessStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

async fn open_vless(cfg: &Vless, target: &Target) -> Result<Stream> {
    let stream = tcp(&cfg.host, cfg.port).await?;
    let mut stream: Stream = match &cfg.tls {
        Some(tls) => tls_wrap(stream, tls).await?,
        None => Box::new(stream),
    };

    let mut header = Vec::with_capacity(32);
    header.push(0); // версия протокола
    header.extend_from_slice(&cfg.uuid);
    header.push(0); // длина addons
    header.push(1); // команда TCP
    target.write_vless(&mut header)?;
    stream.write_all(&header).await?;
    Ok(Box::new(VlessStream::new(stream)))
}

async fn open_trojan(cfg: &Trojan, target: &Target) -> Result<Stream> {
    let stream = tcp(&cfg.host, cfg.port).await?;
    let mut stream: Stream = match &cfg.tls {
        Some(tls) => tls_wrap(stream, tls).await?,
        None => Box::new(stream),
    };

    let mut header = Vec::with_capacity(80);
    let hash = Sha224::digest(cfg.password.as_bytes());
    header.extend_from_slice(hex::encode(hash).as_bytes());
    header.extend_from_slice(b"\r\n");
    header.push(1); // CONNECT
    target.write_socks(&mut header)?;
    header.extend_from_slice(b"\r\n");
    stream.write_all(&header).await?;
    Ok(stream)
}

async fn open_ss(
    cfg: &Shadowsocks,
    target: &Target,
) -> Result<(Stream, Option<SsSession>)> {
    let mut stream = tcp(&cfg.host, cfg.port).await?;
    let mut salt = vec![0u8; cfg.method.key_len()];
    rand::fill(&mut salt[..]);
    stream.write_all(&salt).await?;

    let mut writer = Cipher::new(cfg.method, &cfg.master, &salt)?;
    let mut addr = Vec::new();
    target.write_socks(&mut addr)?;
    let frame = ss_frame(&mut writer, &addr)?;
    stream.write_all(&frame).await?;
    Ok((
        Box::new(stream),
        Some(SsSession {
            method: cfg.method,
            master: cfg.master.clone(),
            writer,
        }),
    ))
}

/// Один AEAD-блок Shadowsocks: длина (2 байта) + данные, каждый со своим тегом.
pub fn ss_frame(cipher: &mut Cipher, plain: &[u8]) -> Result<Vec<u8>> {
    if plain.len() > super::crypto::MAX_CHUNK {
        bail!("Shadowsocks: слишком длинный блок");
    }
    let len = (plain.len() as u16).to_be_bytes();
    let mut out = cipher.seal(&len)?;
    out.extend_from_slice(&cipher.seal(plain)?);
    Ok(out)
}

async fn open_socks5(cfg: &Socks5, target: &Target) -> Result<Stream> {
    let mut stream = tcp(&cfg.host, cfg.port).await?;
    let has_auth = cfg.username.is_some();
    if has_auth {
        stream.write_all(&[5, 2, 0, 2]).await?;
    } else {
        stream.write_all(&[5, 1, 0]).await?;
    }
    let mut greet = [0u8; 2];
    stream.read_exact(&mut greet).await?;
    if greet[0] != 5 {
        bail!("SOCKS5: неверная версия ответа");
    }
    match greet[1] {
        0 => {}
        2 => {
            let user = cfg.username.as_deref().unwrap_or("");
            let pass = cfg.password.as_deref().unwrap_or("");
            let mut auth = Vec::with_capacity(3 + user.len() + pass.len());
            auth.push(1);
            auth.push(user.len().min(255) as u8);
            auth.extend_from_slice(&user.as_bytes()[..user.len().min(255)]);
            auth.push(pass.len().min(255) as u8);
            auth.extend_from_slice(&pass.as_bytes()[..pass.len().min(255)]);
            stream.write_all(&auth).await?;
            let mut status = [0u8; 2];
            stream.read_exact(&mut status).await?;
            if status[1] != 0 {
                bail!("SOCKS5: неверный логин или пароль");
            }
        }
        _ => bail!("SOCKS5: сервер отклонил метод авторизации"),
    }
    let mut req = Vec::with_capacity(32);
    req.extend_from_slice(&[5, 1, 0]);
    target.write_socks(&mut req)?;
    stream.write_all(&req).await?;
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[1] != 0 {
        bail!("SOCKS5: отказ подключения (код {})", head[1]);
    }
    match head[3] {
        1 => {
            let mut rest = [0u8; 6];
            stream.read_exact(&mut rest).await?;
        }
        3 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut rest = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut rest).await?;
        }
        4 => {
            let mut rest = [0u8; 18];
            stream.read_exact(&mut rest).await?;
        }
        _ => bail!("SOCKS5: неизвестный тип адреса"),
    }
    Ok(Box::new(stream))
}

async fn open_http_proxy(cfg: &HttpProxy, target: &Target) -> Result<Stream> {
    use base64::Engine as _;
    let stream = tcp(&cfg.host, cfg.port).await?;
    let mut stream: Stream = match &cfg.tls {
        Some(tls) => tls_wrap(stream, tls).await?,
        None => Box::new(stream),
    };
    let dest = match &target.addr {
        Addr::Ip(IpAddr::V6(v6)) => format!("[{v6}]:{}", target.port),
        Addr::Ip(IpAddr::V4(v4)) => format!("{v4}:{}", target.port),
        Addr::Domain(d) => {
            if d.contains(['\r', '\n']) {
                bail!("HTTP-прокси: недопустимый символ в имени хоста");
            }
            format!("{d}:{}", target.port)
        }
    };
    let mut req = format!("CONNECT {dest} HTTP/1.1\r\nHost: {dest}\r\n");
    if let Some(user) = &cfg.username {
        let pass = cfg.password.as_deref().unwrap_or("");
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;

    let mut resp = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while !resp.ends_with(b"\r\n\r\n") {
        if resp.len() > 8192 {
            bail!("HTTP-прокси: слишком длинный заголовок ответа");
        }
        stream.read_exact(&mut byte).await?;
        resp.push(byte[0]);
    }
    let head = std::str::from_utf8(&resp).unwrap_or("");
    let ok = head
        .lines()
        .next()
        .map(|line| line.contains(" 200 "))
        .unwrap_or(false);
    if !ok {
        bail!("HTTP-прокси отклонил CONNECT");
    }
    Ok(stream)
}
