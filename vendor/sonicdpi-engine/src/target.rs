//! Target identification.
//!
//! Heuristics, in order of confidence:
//!  1. TLS ClientHello SNI substring (TCP/443)
//!  2. QUIC Initial — packet shape match (UDP/443)
//!  3. Discord voice — RTP shape on known UDP port ranges
//!  4. IP prefix in known target ranges (Discord ASN, Google CDN)
//!  5. Sticky: inherit a target already assigned to this flow

use crate::flow::Flow;
use crate::packet::Packet;
use crate::tls::{extract_sni, is_quic_initial};
use ipnet::IpNet;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    YouTube,           // *.googlevideo.com, youtube.com etc. — TLS/TCP
    YouTubeQuic,       // same hosts over QUIC/UDP/443
    DiscordGateway,    // discord.gg, *.discord.media — Discord-direct AS49544
    DiscordCloudflare, // discord.com, discordapp.com, discordapp.net — Cloudflare-fronted
    DiscordVoice,      // RTP/UDP to Discord media servers
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TargetSet {
    /// SNI suffix patterns ("googlevideo.com" matches "rr1.googlevideo.com").
    pub sni_patterns: Vec<(String, Target)>,
    /// IP prefixes (CIDR) — used as fallback when SNI is unavailable.
    pub ip_prefixes: Vec<(IpNet, Target)>,
    /// UDP port ranges that look like Discord voice (RTP shape).
    pub discord_voice_udp_ports: Vec<(u16, u16)>,
    /// SNI/Host-исключения (включая поддомены): такие соединения никогда не
    /// искажаются даже в режиме ipset_all или при совпадении с IP-префиксами.
    #[serde(default)]
    pub sni_excludes: Vec<String>,
    /// Режим ipset = All: применять обход ко всем внешним TCP-потокам при отсутствии SNI-совпадения.
    #[serde(default)]
    pub ipset_all: bool,
}

impl TargetSet {
    pub fn identify(&self, pkt: &Packet, flow: &Flow) -> Option<Target> {
        // 1. TLS SNI или HTTP Host (актуально для портов 80/8080 без TLS)
        if pkt.proto == crate::flow::L4Proto::Tcp {
            if let Some(host) = extract_sni(pkt.payload())
                .or_else(|| extract_http_host(pkt.payload()))
            {
                if self.sni_excludes.iter().any(|ex| host_matches(&host, ex)) {
                    return None;
                }
                for (needle, t) in &self.sni_patterns {
                    if host_matches(&host, needle) {
                        return Some(*t);
                    }
                }
            }
        }
        // 2. QUIC Initial — only classify when we can VERIFY the
        //    destination belongs to YouTube via an IP-prefix match.
        //    Default-tagging every QUIC packet as YouTubeQuic broke
        //    every other HTTP/3 site (Cloudflare, Discord CDN, GitHub
        //    pages, …) because we'd desync their Initials too.
        //    The Engine's DNS-cache fallback (in lib.rs::handle) will
        //    upgrade the flow target later if a recent A/AAAA response
        //    bound this IP to googlevideo.com et al.
        if pkt.proto == crate::flow::L4Proto::Udp
            && pkt.dst_port == 443
            && is_quic_initial(pkt.payload())
        {
            for (net, t) in &self.ip_prefixes {
                if net.contains(&pkt.dst) && matches!(t, Target::YouTube) {
                    return Some(Target::YouTubeQuic);
                }
            }
            // Unknown destination → leave it alone. fall through.
        }
        // 3. Discord voice RTP shape (strictly external/routable endpoints)
        if pkt.proto == crate::flow::L4Proto::Udp
            && !is_non_routable(&pkt.dst)
            && self.is_discord_voice_port(pkt.dst_port)
            && (looks_like_discord_rtp(pkt.payload()) || looks_like_ip_discovery(pkt.payload()))
        {
            return Some(Target::DiscordVoice);
        }
        // 5. IP-prefix fallback
        for (net, t) in &self.ip_prefixes {
            if net.contains(&pkt.dst) {
                return Some(*t);
            }
        }
        // 6. Sticky inheritance
        if flow.target.is_some() {
            return flow.target;
        }
        // 7. Full ipset (`any`): любые внешние (неприватные) TCP-соединения.
        if self.ipset_all
            && pkt.proto == crate::flow::L4Proto::Tcp
            && !is_non_routable(&pkt.dst)
        {
            return Some(Target::YouTube);
        }
        None
    }

    fn is_discord_voice_port(&self, port: u16) -> bool {
        self.discord_voice_udp_ports
            .iter()
            .any(|&(lo, hi)| port >= lo && port <= hi)
    }

    /// Добавляет расширенные IP-диапазоны для режима ipset Full/All
    /// (Cloudflare, Discord ASN, Google/YouTube CDN, CloudFront, Fastly).
    pub fn add_full_ipset_presets(&mut self) {
        const PRESETS: &[(&str, Target)] = &[
            ("162.159.128.0/20", Target::DiscordCloudflare),
            ("162.159.192.0/19", Target::DiscordCloudflare),
            ("104.16.0.0/12", Target::DiscordCloudflare),
            ("172.64.0.0/13", Target::DiscordCloudflare),
            ("66.22.192.0/18", Target::DiscordGateway),
            ("35.213.0.0/16", Target::DiscordGateway),
            ("142.250.0.0/15", Target::YouTube),
            ("172.217.0.0/16", Target::YouTube),
            ("216.58.192.0/19", Target::YouTube),
            ("74.125.0.0/16", Target::YouTube),
            ("13.32.0.0/15", Target::YouTube),
            ("151.101.0.0/16", Target::YouTube),
        ];
        for (cidr, target) in PRESETS {
            if let Ok(net) = cidr.parse::<IpNet>() {
                if !self.ip_prefixes.iter().any(|(existing, _)| existing == &net) {
                    self.ip_prefixes.push((net, *target));
                }
            }
        }
    }
}

fn host_matches(host: &str, needle: &str) -> bool {
    host == needle
        || (host.len() > needle.len()
            && host.ends_with(needle)
            && host.as_bytes()[host.len() - needle.len() - 1] == b'.')
}

fn is_non_routable(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_unspecified()
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.is_multicast() || v6.is_unspecified()
        }
    }
}

/// Discord voice & screen-share media over RTP (V=2, PT 96..=127), RTCP (200..=209),
/// or STUN packets with magic cookie `0x2112A442`.
fn looks_like_discord_rtp(p: &[u8]) -> bool {
    if p.len() >= 12 && (p[0] & 0xC0) == 0x80 {
        let pt = p[1] & 0x7F;
        if pt >= 96 || (200..=209).contains(&p[1]) {
            return true;
        }
    }
    p.len() >= 20 && (p[0] & 0xFC) == 0x00 && p[4..8] == [0x21, 0x12, 0xA4, 0x42]
}

/// Discord IP-Discovery first datagram: 74 bytes (type=0x0001, len=0x0046) or legacy 70 bytes (len=0x0042).
fn looks_like_ip_discovery(p: &[u8]) -> bool {
    (p.len() == 74 && p[0] == 0x00 && p[1] == 0x01 && p[2] == 0x00 && p[3] == 0x46)
        || (p.len() == 70 && p[0] == 0x00 && p[1] == 0x01 && p[2] == 0x00 && p[3] == 0x42)
}

fn extract_http_host(payload: &[u8]) -> Option<String> {
    const METHODS: [&[u8]; 7] = [
        b"GET ",
        b"POST ",
        b"HEAD ",
        b"PUT ",
        b"DELETE ",
        b"OPTIONS ",
        b"CONNECT ",
    ];
    if !METHODS.iter().any(|m| payload.starts_with(m)) {
        return None;
    }
    let head = std::str::from_utf8(&payload[..payload.len().min(2048)]).ok()?;
    for line in head.lines().skip(1) {
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("host") {
                let host = val.trim().split(':').next()?.trim().to_ascii_lowercase();
                if !host.is_empty() && host.contains('.') {
                    return Some(host);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_discord_audio_video_rtcp_and_stun() {
        let mut opus = [0u8; 20];
        opus[0] = 0x80;
        opus[1] = 0x78;
        assert!(looks_like_discord_rtp(&opus));

        let mut vp8_screen = [0u8; 20];
        vp8_screen[0] = 0x90;
        vp8_screen[1] = 0x60; // PT 96 (VP8/Screen Share)
        assert!(looks_like_discord_rtp(&vp8_screen));

        let mut rtcp = [0u8; 16];
        rtcp[0] = 0x80;
        rtcp[1] = 201; // Receiver Report
        assert!(looks_like_discord_rtp(&rtcp));

        let mut stun = [0u8; 20];
        stun[0] = 0x00;
        stun[1] = 0x01;
        stun[4..8].copy_from_slice(&[0x21, 0x12, 0xA4, 0x42]);
        assert!(looks_like_discord_rtp(&stun));
    }

    #[test]
    fn sni_excludes_bypass_patterns_and_ipset_all() {
        use crate::flow::{Direction, FlowKey, L4Proto};
        use etherparse::PacketBuilder;

        let targets = TargetSet {
            sni_patterns: vec![("hcaptcha.com".into(), Target::DiscordCloudflare)],
            ip_prefixes: Vec::new(),
            discord_voice_udp_ports: Vec::new(),
            sni_excludes: vec!["hcaptcha.com".into(), "challenges.cloudflare.com".into()],
            ipset_all: true,
        };
        let make_pkt = |dst: [u8; 4], sport: u16, payload: &[u8]| {
            let mut bytes = Vec::new();
            PacketBuilder::ipv4([10, 0, 0, 2], dst, 64)
                .tcp(sport, 80, 1, 65535)
                .write(&mut bytes, payload)
                .unwrap();
            let pkt = Packet::parse(bytes, Direction::Outbound).unwrap();
            let flow = Flow::new(FlowKey {
                proto: L4Proto::Tcp,
                src: pkt.src,
                dst: pkt.dst,
                src_port: sport,
                dst_port: 80,
            });
            (pkt, flow)
        };

        let (pkt_excl, flow_excl) =
            make_pkt([104, 16, 1, 1], 50001, b"GET / HTTP/1.1\r\nHost: js.hcaptcha.com\r\n\r\n");
        assert_eq!(targets.identify(&pkt_excl, &flow_excl), None);

        let (pkt_other, flow_other) =
            make_pkt([93, 184, 216, 34], 50002, b"GET / HTTP/1.1\r\nHost: example.org\r\n\r\n");
        assert_eq!(targets.identify(&pkt_other, &flow_other), Some(Target::YouTube));
    }
}
