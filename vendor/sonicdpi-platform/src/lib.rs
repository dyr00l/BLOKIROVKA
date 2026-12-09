//! Перехват пакетов для движка sonicdpi (вендор upstream, только Windows).
//!
//! Каждый бэкенд отдаёт один и тот же трейт `Interceptor`. BLOKIROVKA
//! использует Windows-бэкенд на WinDivert: он требует прав администратора,
//! зато не запускает отдельный процесс.

use anyhow::Result;
use sonicdpi_engine::{Direction, Engine};
use std::sync::Arc;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::WinDivertInterceptor as DefaultInterceptor;

pub use sonicdpi_engine::Engine as SonicEngine;

/// Что приложение передаёт бэкенду при старте.
#[derive(Debug, Clone)]
pub struct InterceptorConfig {
    /// TCP-порты назначения (обычно 80 и 443).
    pub tcp_ports: Vec<u16>,
    /// Дополнительные диапазоны TCP-портов (например, 1024..=65535 для GameFilter).
    pub tcp_port_ranges: Vec<PortRange>,
    /// UDP-порты назначения (443 и диапазоны голоса Discord).
    pub udp_ports: Vec<PortRange>,
    /// Отдавать ли движку входящий трафик.
    pub include_inbound: bool,
    /// Дропать исходящий QUIC (UDP 443): браузеры мгновенно падают на TCP,
    /// который обход чинит надёжнее. Фейк-стратегии QUIC при этом отключаются
    /// сами — дроп идёт до движка.
    pub drop_quic_udp: bool,
    /// Приоритет фильтра WinDivert (выше = раньше, обычный = 0).
    pub priority: i16,
    /// Зарезервированный диапазон локальных портов, который живой обход не трогает
    /// (используется фоновым подбором стратегий параллельно без остановки Zapret).
    pub exclude_local_port_range: Option<(u16, u16)>,
    /// Если задан — перехватывать только трафик с этого локального порта
    /// (изолированная проверка одного профиля-кандидата).
    pub probe_local_port: Option<u16>,
    /// Диапазон локальных TCP-портов для изолированного подбора профиля
    /// (несколько параллельных `curl --local-port` без остановки живого Zapret).
    pub probe_local_port_range: Option<(u16, u16)>,
}

#[derive(Debug, Clone, Copy)]
pub struct PortRange {
    pub lo: u16,
    pub hi: u16,
}

impl PortRange {
    pub fn single(port: u16) -> Self {
        Self { lo: port, hi: port }
    }
}

/// Общий интерфейс бэкенда.
pub trait Interceptor: Send {
    /// Открыть перехват. Может установить драйвер WinDivert.
    fn open(cfg: &InterceptorConfig) -> Result<Self>
    where
        Self: Sized;

    /// Крутиться до закрытия источника или `stop_flag`.
    fn run(
        &mut self,
        engine: Arc<Engine>,
        stop_flag: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<()>;

    /// Сырой дескриптор перехватчика, если бэкенд умеет его отдавать.
    /// Нужен, чтобы прервать блокирующий приём пакетов из другого потока.
    fn raw_handle(&self) -> Option<isize> {
        None
    }

    /// Закрыть дескрипторы и освободить драйвер.
    fn close(&mut self) -> Result<()>;
}

/// Прерывает блокирующий приём пакетов по сырому дескриптору.
#[cfg(target_os = "windows")]
pub fn shutdown(handle: isize) -> bool {
    windivert::shutdown_raw(handle)
}

/// Превращает пакет из ОС в решение движка.
pub(crate) fn dispatch(
    engine: &Engine,
    bytes: Vec<u8>,
    direction: Direction,
) -> sonicdpi_engine::Action {
    use sonicdpi_engine::Packet;
    let Some(mut pkt) = Packet::parse(bytes, direction) else {
        return sonicdpi_engine::Action::Pass;
    };
    // Один кривой пакет не должен ронять весь обход: раньше разбор SNI
    // паниковал на обрезанном ClientHello, а с `panic = "abort"` это убивало
    // приложение целиком. Теперь — просто Pass.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.handle(&mut pkt))) {
        Ok(action) => action,
        Err(_) => sonicdpi_engine::Action::Pass,
    }
}
