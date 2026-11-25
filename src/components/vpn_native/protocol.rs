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
    /// Адрес в формате SOCKS5 / Trojan: 1 — IPv4, 3 — домен, 4 — IPv6.
    fn write_socks(&self, out: &mut Vec<u8>) {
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
                out.push(3);
                out.push(name.len().min(255) as u8);
                out.extend_from_slice(name.as_bytes());
            }
        }
        out.extend_from_slice(&self.port.to_be_bytes());
    }

    /// Адрес в формате VLESS: 1 — IPv4, 2 — домен, 3 — IPv6.
    fn write_vless(&self, out: &mut Vec<u8>) {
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
                out.push(2);
                out.push(name.len().min(255) as u8);
                out.extend_from_slice(name.as_bytes());
            }
        }
        out.extend_from_slice(&self.port.to_be_bytes());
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
pub enum Dialer {
    Vless(Vless),
    Trojan(Trojan),
    Shadowsocks(Shadowsocks),
}

impl Dialer {
    /// Разбирает outbound из подписки. `None` — протокол/транспорт не наш.
    pub fn from_outbound(value: &Value) -> Option<Self> {
        let kind = value.get("type")?.as_str()?;
        let host = value.get("server")?.as_str()?.to_string();
        let port = value.get("server_port")?.as_u64()? as u16;
        if host.is_empty() || port == 0 {
            return None;
        }
        // Любой не-TCP транспорт — WebSocket, gRPC, HTTP/2 — пока не наш.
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
            _ => None,
        }
    }

    pub fn protocol(&self) -> &'static str {
        match self {
            Self::Vless(_) => "VLESS",
            Self::Trojan(_) => "Trojan",
            Self::Shadowsocks(_) => "Shadowsocks",
        }
    }

    pub async fn open(&self, target: &Target) -> Result<(Stream, Option<SsSession>)> {
        match self {
            Self::Vless(cfg) => Ok((open_vless(cfg, target).await?, None)),
            Self::Trojan(cfg) => Ok((open_trojan(cfg, target).await?, None)),
            Self::Shadowsocks(cfg) => open_ss(cfg, target).await,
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
    target.write_vless(&mut header);
    stream.write_all(&header).await?;

    // Ответ: версия, длина addons, сами addons.
    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply).await?;
    if reply[1] > 0 {
        let mut addons = vec![0u8; reply[1] as usize];
        stream.read_exact(&mut addons).await?;
    }
    Ok(stream)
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
    target.write_socks(&mut header);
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
    target.write_socks(&mut addr);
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
