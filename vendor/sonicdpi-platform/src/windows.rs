//! Windows backend — WinDivert.
//!
//! Opens a single NETWORK-layer handle with a filter that captures all
//! TCP/UDP traffic to our target ports. Each captured packet is run
//! through the engine; based on the resulting `Action` we either
//! reinject as-is, mangle, drop, or inject extra fakes.
//!
//! Privilege: Administrator on first run (driver service install).
//! WinDivert64.sys is bundled via the `vendored` feature of the
//! `windivert` crate.
//!
//! Note on shutdown: `recv()` is blocking. The interceptor exposes its raw
//! WinDivert handle and the owner calls `WinDivertShutdown` from another
//! thread; `recv` then returns an error, the loop checks the stop flag and
//! exits, and `close()` releases the driver handle. A UDP wake packet on
//! port 55555 remains as a fallback for older drivers.

use crate::{Interceptor, InterceptorConfig};
use anyhow::{Context, Result};
use sonicdpi_engine::{Action, Direction, Engine};
use std::sync::Arc;
use windivert::layer::NetworkLayer;
use windivert::packet::WinDivertPacket;
use windivert::prelude::{CloseAction, WinDivertFlags};
use windivert::WinDivert;

pub struct WinDivertInterceptor {
    handle: Option<WinDivert<NetworkLayer>>,
    /// Дропать исходящий QUIC (UDP 443) до движка: без ответа браузеры
    /// сразу переходят на TCP, который обход чинит надёжнее.
    drop_quic: bool,
}

impl Interceptor for WinDivertInterceptor {
    fn open(cfg: &InterceptorConfig) -> Result<Self> {
        if !is_elevated() {
            anyhow::bail!(
                "Administrator privileges required. Re-launch from an elevated PowerShell or use `sonicdpi install` to register the system service."
            );
        }
        let filter = build_filter(cfg);
        tracing::info!(filter_len = filter.len(), filter = %filter, "opening WinDivert (about to call network())");

        // The actual native call lives on its own thread with a fat
        // stack so a panic / stack-overflow inside windivert-sys'
        // C bindings doesn't kill the entire process. We `join()` and
        // surface any error as a normal Result.
        let filter_owned = filter.clone();
        let priority = cfg.priority;
        let join = std::thread::Builder::new()
            .name("windivert-open".into())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                // При быстром перезапуске фильтра WFP (BFE) иногда отвечает
                // FWP_E_IN_USE (-2144206838) пока закрытый дескриптор дочищается.
                let mut attempt = 0;
                loop {
                    match WinDivert::<NetworkLayer>::network(
                        filter_owned.as_str(),
                        priority,
                        WinDivertFlags::new(),
                    ) {
                        Ok(h) => return Ok(h),
                        Err(e) => {
                            let msg = e.to_string();
                            let in_use = msg.contains("-2144206838") || msg.contains("0x8032000a");
                            if in_use && attempt < 4 {
                                attempt += 1;
                                std::thread::sleep(std::time::Duration::from_millis(200));
                                continue;
                            }
                            return Err(e);
                        }
                    }
                }
            })
            .map_err(|e| anyhow::anyhow!("spawn windivert-open thread: {e}"))?;

        let handle = match join.join() {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => {
                anyhow::bail!("WinDivert::network failed: {e} (driver loadable? security software? filter syntax?)")
            }
            Err(panic) => {
                let msg = panic
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| panic.downcast_ref::<String>().map(|s| s.as_str()))
                    .unwrap_or("native panic / stack overflow");
                anyhow::bail!("WinDivert::network panicked: {msg}")
            }
        };
        tracing::info!("WinDivert::network() returned OK");

        Ok(Self {
            handle: Some(handle),
            drop_quic: cfg.drop_quic_udp,
        })
    }

    fn run(
        &mut self,
        engine: Arc<Engine>,
        stop_flag: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<()> {
        let h = self.handle.as_ref().context("interceptor not open")?;
        let mut buf = vec![0u8; 65_535];
        loop {
            if stop_flag() {
                break;
            }
            let pkt = match h.recv(Some(&mut buf)) {
                Ok(p) => p,
                Err(e) => {
                    // После WinDivertShutdown recv возвращает ошибку всегда.
                    // Раньше цикл делал `continue` и крутился вхолостую: поток
                    // не завершался, дескриптор не закрывался, и перехватчик
                    // продолжал держать порты 80/443 до выхода из приложения.
                    if stop_flag() {
                        break;
                    }
                    tracing::warn!(error = ?e, "WinDivert recv error");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                }
            };
            let direction = if pkt.address.outbound() {
                Direction::Outbound
            } else {
                Direction::Inbound
            };
            let bytes = pkt.data.as_ref().to_vec();
            let address = pkt.address.clone();
            let outbound = pkt.address.outbound();
            let _ = self.drop_quic;

            match crate::dispatch(&engine, bytes, direction) {
                Action::Pass | Action::PassModified => {
                    let _ = h.send(&pkt);
                }
                Action::Drop => {
                    // do nothing — packet is dropped by not re-injecting
                }
                Action::InjectThenPass(fakes) => {
                    for f in fakes {
                        if let Err(e) = inject(h, &address, outbound, f.bytes) {
                            tracing::warn!(error = ?e, "fake inject failed");
                        }
                    }
                    let _ = h.send(&pkt);
                }
                Action::Replace(replacements) => {
                    for r in replacements {
                        if let Err(e) = inject(h, &address, outbound, r.bytes) {
                            tracing::warn!(error = ?e, "replacement inject failed");
                        }
                    }
                    // Original is dropped by not re-injecting.
                }
            }
        }
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        // windivert 0.6 не реализует Drop для WinDivert<L>: без явного close()
        // дескриптор ядра и WFP-фильтр/callout остаются висеть до конца процесса.
        if let Some(mut handle) = self.handle.take() {
            if let Err(e) = handle.close(CloseAction::Nothing) {
                tracing::warn!(error = ?e, "WinDivert::close failed");
            }
        }
        Ok(())
    }

    fn raw_handle(&self) -> Option<isize> {
        self.handle.as_ref().map(|h| h.raw_handle())
    }
}

impl Drop for WinDivertInterceptor {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn inject(
    handle: &WinDivert<NetworkLayer>,
    template_addr: &windivert::address::WinDivertAddress<NetworkLayer>,
    outbound: bool,
    bytes: Vec<u8>,
) -> Result<()> {
    // Clone the captured packet's address so the synthetic packet
    // inherits the correct interface index, sub-layer, etc. WinDivert
    // requires this for outbound-direction packets to be routed via
    // the same NIC the original came from. We then override only the
    // outbound flag (already correct) and the impostor flag, which
    // tells WinDivert this is OUR fake and should not loop back into
    // our own NETWORK-layer filter.
    let mut pkt = WinDivertPacket {
        address: template_addr.clone(),
        data: std::borrow::Cow::Owned(bytes),
    };
    pkt.address.set_outbound(outbound);
    pkt.address.set_impostor(true);

    handle
        .send(&pkt)
        .map_err(|e| anyhow::anyhow!("WinDivert::send: {e}"))?;
    Ok(())
}

/// Check whether the current process token has elevated privileges.
fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        let elevated = ok != 0 && elevation.TokenIsElevated != 0;
        CloseHandle(token);
        elevated
    }
}

fn build_filter(cfg: &InterceptorConfig) -> String {
    if let Some((lo, hi)) = cfg
        .probe_local_port_range
        .or_else(|| cfg.probe_local_port.map(|p| (p, p)))
    {
        let tcp_out = if cfg.tcp_ports.is_empty() {
            "tcp".to_string()
        } else {
            let or = cfg
                .tcp_ports
                .iter()
                .map(|p| format!("tcp.DstPort=={p}"))
                .collect::<Vec<_>>()
                .join(" or ");
            format!("tcp and ({or})")
        };
        let tcp_in = if cfg.tcp_ports.is_empty() {
            "tcp".to_string()
        } else {
            let or = cfg
                .tcp_ports
                .iter()
                .map(|p| format!("tcp.SrcPort=={p}"))
                .collect::<Vec<_>>()
                .join(" or ");
            format!("tcp and ({or})")
        };
        let src_match = if lo == hi {
            format!("tcp.SrcPort=={lo}")
        } else {
            format!("(tcp.SrcPort >= {lo} and tcp.SrcPort <= {hi})")
        };
        let dst_match = if lo == hi {
            format!("tcp.DstPort=={lo}")
        } else {
            format!("(tcp.DstPort >= {lo} and tcp.DstPort <= {hi})")
        };
        if cfg.include_inbound {
            return format!(
                "!loopback and ((outbound and {src_match} and ({tcp_out})) or (!outbound and {dst_match} and ({tcp_in})))"
            );
        }
        return format!("outbound and !loopback and {src_match} and ({tcp_out})");
    }

    let tcp_excl = cfg
        .exclude_local_port_range
        .map(|(lo, hi)| {
            format!(
                " and ((outbound and (tcp.SrcPort < {lo} or tcp.SrcPort > {hi})) or (inbound and (tcp.DstPort < {lo} or tcp.DstPort > {hi})))"
            )
        })
        .unwrap_or_default();
    let udp_excl = cfg
        .exclude_local_port_range
        .map(|(lo, hi)| {
            format!(
                " and ((outbound and (udp.SrcPort < {lo} or udp.SrcPort > {hi})) or (inbound and (udp.DstPort < {lo} or udp.DstPort > {hi})))"
            )
        })
        .unwrap_or_default();

    let mut clauses: Vec<String> = Vec::new();
    if !cfg.tcp_ports.is_empty() || !cfg.tcp_port_ranges.is_empty() {
        let mut parts: Vec<String> = cfg
            .tcp_ports
            .iter()
            .map(|p| {
                if cfg.include_inbound {
                    format!("(tcp.DstPort=={p} or (!outbound and tcp.SrcPort=={p}))")
                } else {
                    format!("tcp.DstPort=={p}")
                }
            })
            .collect();
        for r in &cfg.tcp_port_ranges {
            let expr = if r.lo == r.hi {
                format!("tcp.DstPort=={}", r.lo)
            } else {
                format!("(tcp.DstPort >= {} and tcp.DstPort <= {})", r.lo, r.hi)
            };
            if cfg.include_inbound {
                parts.push(format!("(outbound and {expr})"));
            } else {
                parts.push(expr);
            }
        }
        let or = parts.join(" or ");
        clauses.push(format!("(({or}){tcp_excl})"));
    }
    if !cfg.udp_ports.is_empty() {
        let or = cfg
            .udp_ports
            .iter()
            .map(|r| {
                if r.lo == r.hi {
                    format!("udp.DstPort=={}", r.lo)
                } else {
                    format!("(udp.DstPort >= {} and udp.DstPort <= {})", r.lo, r.hi)
                }
            })
            .collect::<Vec<_>>()
            .join(" or ");
        let clause = if cfg.include_inbound {
            format!("((outbound and ({or}){udp_excl}) or (!outbound and udp.SrcPort==53))")
        } else {
            format!("(({or}){udp_excl})")
        };
        clauses.push(clause);
    }
    let tun_excl = "(!ip or (ip.SrcAddr != 198.18.0.1 and ip.DstAddr != 198.18.0.1)) and (!ipv6 or (ipv6.SrcAddr != fd00:198:18::1 and ipv6.DstAddr != fd00:198:18::1))";
    if cfg.include_inbound {
        format!("!loopback and {tun_excl} and ({})", clauses.join(" or "))
    } else {
        format!("outbound and !loopback and {tun_excl} and ({})", clauses.join(" or "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PortRange;

    #[test]
    fn filter_supports_probe_port_and_exclusion() {
        let live = build_filter(&InterceptorConfig {
            tcp_ports: vec![80, 443, 2053, 2083, 2087, 2096, 8080, 8443],
            tcp_port_ranges: Vec::new(),
            udp_ports: vec![
                PortRange::single(443),
                PortRange::single(1400),
                PortRange::single(3478),
                PortRange::single(55555),
                PortRange { lo: 19294, hi: 19344 },
                PortRange { lo: 50000, hi: 50200 },
            ],
            include_inbound: true,
            drop_quic_udp: false,
            priority: 0,
            exclude_local_port_range: Some((61500, 61563)),
            probe_local_port: None,
            probe_local_port_range: None,
        });
        assert!(live.contains("tcp.DstPort==8080"));
        assert!(live.contains("61500"));
        windivert::validate_filter(&live, windivert::prelude::WinDivertLayer::Network)
            .unwrap_or_else(|e| panic!("live filter invalid: {live}: {e}"));

        let probe = build_filter(&InterceptorConfig {
            tcp_ports: vec![443],
            tcp_port_ranges: vec![],
            udp_ports: vec![],
            include_inbound: true,
            drop_quic_udp: false,
            priority: 5,
            exclude_local_port_range: None,
            probe_local_port: Some(61501),
            probe_local_port_range: None,
        });
        assert!(probe.contains("tcp.SrcPort==61501"));
        assert!(probe.contains("tcp.DstPort==61501"));
        windivert::validate_filter(&probe, windivert::prelude::WinDivertLayer::Network)
            .unwrap_or_else(|e| panic!("probe filter invalid: {probe}: {e}"));

        let range = build_filter(&InterceptorConfig {
            tcp_ports: vec![80, 443],
            tcp_port_ranges: vec![],
            udp_ports: vec![],
            include_inbound: true,
            drop_quic_udp: false,
            priority: 5,
            exclude_local_port_range: None,
            probe_local_port: None,
            probe_local_port_range: Some((61500, 61563)),
        });
        assert!(range.contains("tcp.SrcPort >= 61500"));
        assert!(range.contains("tcp.DstPort <= 61563"));
        windivert::validate_filter(&range, windivert::prelude::WinDivertLayer::Network)
            .unwrap_or_else(|e| panic!("range filter invalid: {range}: {e}"));
    }
}
