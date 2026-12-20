//! Сенсор блокировок: слушает сеть в режиме «только наблюдение» и быстро
//! замечает, когда провайдер режет соединения.
//!
//! Ждать системных тайм-аутов (30–120 с) нельзя: человек уже смотрит на
//! «бесконечную загрузку». Поэтому сенсор ставит свои жёсткие лимиты:
//! - TCP RST сразу после ClientHello - блокировка (мгновенно);
//! - нет ответа после ClientHello за 1,5 с - тихий сброс DPI;
//! - UDP 443: три исходящих пакета без единого ответа за 1,5 с - QUIC режут;
//! - дата-центры Telegram: запрос ушёл, а в ответе меньше 5 КБ за 2,5 с -
//!   загрузка «зависла на нуле» (шейпинг).
//!
//! Два дескриптора WinDivert с флагами `sniff + recv_only`: пакеты только
//! копируются нам и не переинжектируются, поэтому сенсор не искажает трафик
//! и спокойно живёт рядом с обходом DPI и VPN.
//! - FLOW-слой даёт факт установления соединения и pid процесса;
//! - NETWORK-слой даёт содержимое: TLS ClientHello, SNI, RST-флаги.
//!
//! Решения принимает движок (`runtime::apply_block_event`): домен - в список
//! Zapret, при повторе - в точечный VPN; зависший DC Telegram - перезапуск
//! прокси, при повторе - точечный VPN на подсеть.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sonicdpi_engine::tls;
use windivert::layer::{FlowLayer, NetworkLayer};
use windivert::prelude::{CloseAction, WinDivertEvent, WinDivertFlags};
use windivert::WinDivert;

/// Жёсткий лимит рукопожатия: сервер молчит после ClientHello - блокировка.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(1400);
/// Тишина до ClientHello (блокировка на этапе TCP SYN, часто в Kotlin/Java-клиентах).
pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(2000);
/// Зависший запрос после рукопожатия (шейпинг стриминга музыки / API).
pub const REQUEST_STALL_TIMEOUT: Duration = Duration::from_millis(3500);
/// Telegram: запрос ушёл, в ответе меньше 5 КБ за 2,5 с - загрузка на нуле.
pub const TG_STALL_TIMEOUT: Duration = Duration::from_millis(2500);
pub const TG_STALL_MIN_IN: u64 = 5 * 1024;
/// Порог «клиент реально просил данные»: пустые keep-alive стагнацией не считаем.
pub const TG_STALL_MIN_OUT: u64 = 1024;
/// QUIC / UDP звонков: сколько исходящих пакетов без ответа считаем блокировкой.
pub const QUIC_PROBES: u32 = 3;

/// Какие TCP-порты слушает сенсор: HTTPS, TLS-фронты Cloudflare и порт 8080 (Speedtest).
const TCP_PORTS: [u16; 8] = [80, 443, 2053, 2083, 2087, 2096, 8080, 8443];

/// Официальные подсети дата-центров Telegram (DC1–DC5 + TgWsProxy-фронты).
const TG_CIDRS: &[(&str, u8)] = &[
    ("149.154.160.0", 20),
    ("91.105.192.0", 23),
    ("91.108.4.0", 22),
    ("91.108.8.0", 22),
    ("91.108.12.0", 22),
    ("91.108.16.0", 22),
    ("91.108.20.0", 22),
    ("91.108.56.0", 22),
    ("185.76.151.0", 24),
];

/// IP принадлежит дата-центрам Telegram?
pub fn is_telegram_ip(ip: &IpAddr) -> bool {
    let IpAddr::V4(v4) = ip else {
        return false;
    };
    let value = u32::from(*v4);
    telegram_cidrs().iter().any(|(net, prefix)| {
        let shift = 32 - *prefix;
        (value >> shift) == (net >> shift)
    })
}

/// Подсеть Telegram, в которую попадает IP: для точечного VPN.
pub fn telegram_cidr_of(ip: &IpAddr) -> Option<String> {
    let IpAddr::V4(v4) = ip else {
        return None;
    };
    let value = u32::from(*v4);
    telegram_cidrs()
        .iter()
        .find(|(net, prefix)| (value >> (32 - *prefix)) == (net >> (32 - *prefix)))
        .map(|(net, prefix)| format!("{}.{}.{}.0/{}", net >> 24, net >> 16 & 0xFF, net >> 8 & 0xFF, prefix))
}

fn telegram_cidrs() -> &'static Vec<(u32, u8)> {
    static CACHE: std::sync::OnceLock<Vec<(u32, u8)>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        TG_CIDRS
            .iter()
            .filter_map(|(net, prefix)| {
                let ip: Ipv4Addr = net.parse().ok()?;
                Some((u32::from(ip), *prefix))
            })
            .collect()
    })
}

// ─────────────────────────────────────────── события

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// Зафиксировано обращение к домену (для пробуждения Auto по требованию).
    Demand,
    /// RST сразу после ClientHello.
    Reset,
    /// ServerHello или ответ на запрос не пришёл за лимит - тихий сброс DPI.
    Silence,
    /// QUIC (UDP 443): исходящие без ответа.
    QuicStall,
    /// Telegram: загрузка застряла на нуле.
    TelegramStall,
    /// Telegram: UDP звонка / STUN не отвечает.
    TelegramCallStall,
}

impl BlockKind {
    pub fn label(self) -> &'static str {
        match self {
            BlockKind::Demand => "обращение к домену",
            BlockKind::Reset => "RST после запроса",
            BlockKind::Silence => "нет ответа от сервера",
            BlockKind::QuicStall => "QUIC без ответа",
            BlockKind::TelegramStall => "загрузка зависла на нуле",
            BlockKind::TelegramCallStall => "звонок Telegram (UDP) не отвечает",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BlockEvent {
    pub local: (IpAddr, u16),
    pub ip: IpAddr,
    pub port: u16,
    pub sni: Option<String>,
    pub process: Option<String>,
    pub kind: BlockKind,
}

#[repr(C)]
struct MibTcpRow {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
}

#[repr(C)]
struct MibTcpRowOwnerPid {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
    owning_pid: u32,
}

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn SetTcpEntry(row: *mut MibTcpRow) -> u32;
    fn GetExtendedTcpTable(
        tcp_table: *mut u8,
        size: *mut u32,
        order: i32,
        ul_af: u32,
        table_class: i32,
        reserved: u32,
    ) -> u32;
}

/// Принудительно закрывает зависшее IPv4 TCP-соединение через `SetTcpEntry`
/// (`MIB_TCP_STATE_DELETE_TCB`). Нужно для Telegram при зависании загрузки на
/// 0 МБ: клиент мгновенно переподключается уже через TgWsProxy или VPN.
pub fn close_tcp_connection(local: (IpAddr, u16), remote: (IpAddr, u16)) -> bool {
    let (IpAddr::V4(laddr), IpAddr::V4(raddr)) = (local.0, remote.0) else {
        return false;
    };
    const DELETE_TCB: u32 = 12;
    let mut row = MibTcpRow {
        state: DELETE_TCB,
        local_addr: u32::from_ne_bytes(laddr.octets()),
        local_port: local.1.to_be() as u32,
        remote_addr: u32::from_ne_bytes(raddr.octets()),
        remote_port: remote.1.to_be() as u32,
    };
    unsafe { SetTcpEntry(&mut row) == 0 }
}

/// Сбрасывает активные/полуоткрытые IPv4 TCP-соединения указанных процессов
/// на заданный удалённый порт (`MIB_TCP_STATE_DELETE_TCB`), чтобы клиент вроде
/// Discord сразу переоткрыл сокеты через свежевключённый Zapret/VPN.
pub fn reset_process_tcp_port(pids: &[u32], remote_port: u16) -> usize {
    if pids.is_empty() {
        return 0;
    }
    const AF_INET: u32 = 2;
    const TCP_TABLE_OWNER_PID_ALL: i32 = 5;
    const INSUFFICIENT_BUFFER: u32 = 122;
    const DELETE_TCB: u32 = 12;
    const SYN_SENT: u32 = 2;
    const ESTAB: u32 = 5;

    let mut size: u32 = 0;
    let first = unsafe {
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    };
    if first != INSUFFICIENT_BUFFER || size < 4 {
        return 0;
    }
    let words = (size as usize + 64).div_ceil(4);
    let mut buf = vec![0u32; words];
    let mut actual_size = (buf.len() * 4) as u32;
    let status = unsafe {
        GetExtendedTcpTable(
            buf.as_mut_ptr() as *mut u8,
            &mut actual_size,
            0,
            AF_INET,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    };
    if status != 0 {
        return 0;
    }
    let count = buf[0] as usize;
    let row_size = std::mem::size_of::<MibTcpRowOwnerPid>();
    if 4 + count.saturating_mul(row_size) > buf.len() * 4 {
        return 0;
    }
    let target_port_be = remote_port.to_be() as u32;
    let mut closed = 0usize;
    let base = unsafe { (buf.as_ptr() as *const u8).add(4) as *const MibTcpRowOwnerPid };
    for i in 0..count {
        let entry = unsafe { std::ptr::read_unaligned(base.add(i)) };
        if (entry.state == SYN_SENT || entry.state == ESTAB)
            && (entry.remote_port & 0xFFFF) == target_port_be
            && pids.contains(&entry.owning_pid)
        {
            let mut row = MibTcpRow {
                state: DELETE_TCB,
                local_addr: entry.local_addr,
                local_port: entry.local_port,
                remote_addr: entry.remote_addr,
                remote_port: entry.remote_port,
            };
            if unsafe { SetTcpEntry(&mut row) == 0 } {
                closed += 1;
            }
        }
    }
    closed
}

/// Возвращает активные/полуоткрытые IPv4 TCP-цели `(remote_ip, remote_port)` для
/// указанных процессов (например, `javaw.exe` / `Minecraft.exe`) на публичных IP
/// и нестандартных портах (кроме 53/80/443).
pub fn process_tcp_remotes(process_names: &[&str]) -> Vec<(Ipv4Addr, u16)> {
    if process_names.is_empty() {
        return Vec::new();
    }
    const AF_INET: u32 = 2;
    const TCP_TABLE_OWNER_PID_ALL: i32 = 5;
    const INSUFFICIENT_BUFFER: u32 = 122;
    const SYN_SENT: u32 = 2;
    const ESTAB: u32 = 5;

    let mut size: u32 = 0;
    let first = unsafe {
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    };
    if first != INSUFFICIENT_BUFFER || size < 4 {
        return Vec::new();
    }
    let words = (size as usize + 64).div_ceil(4);
    let mut buf = vec![0u32; words];
    let mut actual_size = (buf.len() * 4) as u32;
    let status = unsafe {
        GetExtendedTcpTable(
            buf.as_mut_ptr() as *mut u8,
            &mut actual_size,
            0,
            AF_INET,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    };
    if status != 0 {
        return Vec::new();
    }
    let count = buf[0] as usize;
    let row_size = std::mem::size_of::<MibTcpRowOwnerPid>();
    if 4 + count.saturating_mul(row_size) > buf.len() * 4 {
        return Vec::new();
    }
    let mut pid_match: HashMap<u32, bool> = HashMap::new();
    let mut out: Vec<(Ipv4Addr, u16)> = Vec::new();
    let base = unsafe { (buf.as_ptr() as *const u8).add(4) as *const MibTcpRowOwnerPid };
    for i in 0..count {
        let entry = unsafe { std::ptr::read_unaligned(base.add(i)) };
        if entry.state != SYN_SENT && entry.state != ESTAB {
            continue;
        }
        let remote_port = u16::from_be((entry.remote_port & 0xFFFF) as u16);
        if remote_port < 1024 {
            continue;
        }
        let ip = Ipv4Addr::from(entry.remote_addr.to_ne_bytes());
        let oct = ip.octets();
        // Пропускаем локальные, приватные, CGNAT и FakeIP (198.18.0.0/15).
        if ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (oct[0] == 100 && (64..=127).contains(&oct[1]))
            || (oct[0] == 198 && (oct[1] == 18 || oct[1] == 19))
        {
            continue;
        }
        let matched = *pid_match.entry(entry.owning_pid).or_insert_with(|| {
            query_process_name(entry.owning_pid)
                .map(|n| process_names.iter().any(|p| p.eq_ignore_ascii_case(&n)))
                .unwrap_or(false)
        });
        if matched && !out.contains(&(ip, remote_port)) {
            out.push((ip, remote_port));
        }
    }
    out
}

// ─────────────────────────────────────────── запущенный сенсор

pub struct Sensor {
    rx: Receiver<BlockEvent>,
    stop: Arc<AtomicBool>,
    raw_network: Option<isize>,
    raw_flow: Option<isize>,
    closed_rx: Receiver<()>,
}

impl Sensor {
    /// Очередное событие, если оно есть. Вызывать из тика движка.
    pub fn try_recv(&self) -> Option<BlockEvent> {
        self.rx.try_recv().ok()
    }

    fn stop_inner(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.raw_network.take() {
            let _ = windivert::shutdown_raw(handle);
        }
        if let Some(handle) = self.raw_flow.take() {
            let _ = windivert::shutdown_raw(handle);
        }
        // Дожидаемся закрытия обоих WinDivert-дескрипторов через WinDivertClose,
        // чтобы не оставлять висячие WFP-фильтры при перезапуске/подборе Zapret.
        let deadline = Instant::now() + Duration::from_millis(600);
        for _ in 0..2 {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if self.closed_rx.recv_timeout(rem).is_err() {
                break;
            }
        }
    }

    /// Гасит оба дескриптора: `recv` разблокируется через WinDivertShutdown -
    /// так же, как останавливается обход DPI.
    pub fn stop(mut self) {
        self.stop_inner();
    }
}

impl Drop for Sensor {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn open_with_retry<T>(mut opener: impl FnMut() -> Result<T, windivert::error::WinDivertError>) -> Result<T, windivert::error::WinDivertError> {
    let mut attempt = 0;
    loop {
        match opener() {
            Ok(h) => return Ok(h),
            Err(e) => {
                let msg = e.to_string();
                let in_use = msg.contains("-2144206838") || msg.contains("0x8032000a");
                if in_use && attempt < 4 {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                return Err(e);
            }
        }
    }
}

/// Запуск сенсора. Нужны права администратора (драйвер WinDivert).
/// `wake` вызывается сразу при появлении события, чтобы движок не ждал тика.
pub fn start(
    wake: Option<Arc<tokio::sync::Notify>>,
    traffic: Arc<AtomicU64>,
) -> Result<Sensor, String> {
    let (tx, rx) = channel();
    let (closed_tx, closed_rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let table = Arc::new(Mutex::new(FlowTable::new(traffic)));
    let proc_cache: Arc<Mutex<HashMap<u32, Option<String>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    let network_filter = build_network_filter();
    let mut net = open_with_retry(|| {
        WinDivert::<NetworkLayer>::network(
            &network_filter,
            15,
            WinDivertFlags::new().set_recv_only().set_sniff(),
        )
    })
    .map_err(|err| format!("WinDivert (наблюдение): {err}"))?;
    let raw_network = net.raw_handle();

    let flow_filter = build_flow_filter();
    let mut flow = match open_with_retry(|| {
        WinDivert::<FlowLayer>::flow(&flow_filter, 15, WinDivertFlags::new())
    }) {
        Ok(f) => f,
        Err(err) => {
            let _ = net.close(CloseAction::Nothing);
            return Err(format!("WinDivert (потоки): {err}"));
        }
    };
    let raw_flow = flow.raw_handle();

    // NETWORK: содержимое пакетов - ClientHello, SNI, RST-флаги, счётчики.
    {
        let table = table.clone();
        let stop = stop.clone();
        let tx = tx.clone();
        let cache = proc_cache.clone();
        let wake_net = wake.clone();
        let done_net = closed_tx.clone();
        std::thread::Builder::new()
            .name("sensor-network".into())
            .spawn(move || {
                let mut buf = vec![0u8; 65_535];
                while !stop.load(Ordering::SeqCst) {
                    let packet = match net.recv(Some(&mut buf)) {
                        Ok(p) => p,
                        Err(_) => {
                            if stop.load(Ordering::SeqCst) {
                                break;
                            }
                            // Мгновенный shutdown - выход; прочее - короткая пауза.
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                    };
                    let outbound = packet.address.outbound();
                    let now = Instant::now();
                    let events = {
                        let mut t = table.lock().unwrap_or_else(|e| e.into_inner());
                        t.on_packet(
                            packet.data.as_ref(),
                            outbound,
                            now,
                            &|pid| process_name(pid, &cache),
                        )
                    };
                    if !events.is_empty() {
                        for event in events {
                            let _ = tx.send(event);
                        }
                        if let Some(n) = &wake_net {
                            n.notify_one();
                        }
                    }
                }
                let _ = net.close(CloseAction::Nothing);
                let _ = done_net.send(());
            })
            .map_err(|err| format!("поток сенсора: {err}"))?;
    }

    // FLOW: кто открыл соединение (pid процесса).
    {
        let table = table.clone();
        let stop_thread = stop.clone();
        let done_flow = closed_tx;
        if let Err(err) = std::thread::Builder::new()
            .name("sensor-flow".into())
            .spawn(move || {
                while !stop_thread.load(Ordering::SeqCst) {
                    let packet = match flow.recv(None) {
                        Ok(p) => p,
                        Err(_) => {
                            if stop_thread.load(Ordering::SeqCst) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                    };
                    let mut t = table.lock().unwrap_or_else(|e| e.into_inner());
                    match packet.address.event() {
                        WinDivertEvent::FlowStablished => {
                            t.note_flow(
                                FlowId {
                                    src: (packet.address.local_address(), packet.address.local_port()),
                                    dst: (packet.address.remote_address(), packet.address.remote_port()),
                                    udp: packet.address.protocol() == 17,
                                },
                                packet.address.process_id(),
                            );
                        }
                        WinDivertEvent::FlowDeleted => {
                            t.drop_flow(FlowId {
                                src: (packet.address.local_address(), packet.address.local_port()),
                                dst: (packet.address.remote_address(), packet.address.remote_port()),
                                udp: packet.address.protocol() == 17,
                            });
                        }
                        _ => {}
                    }
                }
                let _ = flow.close(CloseAction::Nothing);
                let _ = done_flow.send(());
            })
        {
            stop.store(true, Ordering::SeqCst);
            let _ = windivert::shutdown_raw(raw_network);
            let _ = windivert::shutdown_raw(raw_flow);
            let _ = closed_rx.recv_timeout(Duration::from_millis(600));
            return Err(format!("поток сенсора: {err}"));
        }
    }

    // Периодическая проверка лимитов: recv блокирующий, поэтому «молчание»
    // замечает отдельный поток-смотритель.
    {
        let table = table.clone();
        let stop_thread = stop.clone();
        let tx = tx.clone();
        let cache = proc_cache.clone();
        let wake_watch = wake;
        if let Err(err) = std::thread::Builder::new()
            .name("sensor-watch".into())
            .spawn(move || {
                while !stop_thread.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(200));
                    let events = {
                        let mut t = table.lock().unwrap_or_else(|e| e.into_inner());
                        t.sweep(Instant::now(), &|pid| process_name(pid, &cache))
                    };
                    if !events.is_empty() {
                        for event in events {
                            let _ = tx.send(event);
                        }
                        if let Some(n) = &wake_watch {
                            n.notify_one();
                        }
                    }
                }
            })
        {
            Sensor {
                rx,
                stop,
                raw_network: Some(raw_network),
                raw_flow: Some(raw_flow),
                closed_rx,
            }
            .stop();
            return Err(format!("поток сенсора: {err}"));
        }
    }

    Ok(Sensor {
        rx,
        stop,
        raw_network: Some(raw_network),
        raw_flow: Some(raw_flow),
        closed_rx,
    })
}

/// Имя процесса по pid: короткое имя файла, как его видит диспетчер задач.
/// Кэшируется - Toolhelp/OpenProcess на каждый пакет недопустимы.
fn process_name(pid: u32, cache: &Mutex<HashMap<u32, Option<String>>>) -> Option<String> {
    if pid == 0 {
        return None;
    }
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.get(&pid) {
            return cached.clone();
        }
    }
    let name = query_process_name(pid);
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() >= 1024 {
        guard.clear();
        guard.shrink_to_fit();
    }
    guard.insert(pid, name.clone());
    name
}

fn query_process_name(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit(['\\', '/']).next().map(|s| s.to_string())
    }
}

fn build_network_filter() -> String {
    let tcp = TCP_PORTS
        .iter()
        .flat_map(|p| [format!("tcp.DstPort=={p}"), format!("tcp.SrcPort=={p}")])
        .collect::<Vec<_>>()
        .join(" or ");
    let lo = crate::components::dpi_native::PROBE_PORT_START;
    let hi = crate::components::dpi_native::PROBE_PORT_END;
    // Пустые ACK не несут ничего для детекции (только payload и флаги SYN/FIN/
    // RST), поэтому отсеиваем их ещё в драйвере. Исключаем порты изолированного
    // подбора Zapret, чтобы тестовые неудачи кандидатов не триггерили сенсор.
    format!(
        "ip and !loopback and ((tcp and ({tcp}) and (tcp.PayloadLength > 0 or tcp.Rst or tcp.Syn or tcp.Fin) and ((outbound and (tcp.SrcPort < {lo} or tcp.SrcPort > {hi})) or (inbound and (tcp.DstPort < {lo} or tcp.DstPort > {hi})))) or udp.DstPort==443 or udp.SrcPort==443 or udp.DstPort==3478 or udp.SrcPort==3478 or udp.DstPort==1400 or udp.SrcPort==1400 or udp.SrcPort==53)"
    )
}

fn build_flow_filter() -> String {
    let tcp = TCP_PORTS
        .iter()
        .map(|p| format!("remotePort=={p}"))
        .collect::<Vec<_>>()
        .join(" or ");
    let lo = crate::components::dpi_native::PROBE_PORT_START;
    let hi = crate::components::dpi_native::PROBE_PORT_END;
    format!(
        "ip and outbound and !loopback and (localPort < {lo} or localPort > {hi}) and ((tcp and ({tcp})) or (udp and (remotePort==443 or remotePort==3478 or remotePort==1400 or (remotePort >= 596 and remotePort <= 620))))"
    )
}

// ─────────────────────────────────────────── таблица потоков (чистая логика)

/// Идентификатор соединения: направления как в FLOW-событии (исходящие потоки).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FlowId {
    src: (IpAddr, u16),
    dst: (IpAddr, u16),
    udp: bool,
}

#[derive(Debug)]
struct FlowRec {
    udp: bool,
    local: (IpAddr, u16),
    dst: IpAddr,
    dport: u16,
    pid: u32,
    sni: Option<String>,
    /// Отправлена ли уже подсказка Demand для этого потока.
    demand_sent: bool,
    /// Видели исходящий TCP SYN (отличает реальную попытку коннекта от хвоста старого потока).
    syn_seen: bool,
    /// Когда ушёл ClientHello: теперь ждём ServerHello.
    hello_at: Option<Instant>,
    /// Пришёл первый ответ после hello - рукопожатие прошло.
    answered_at: Option<Instant>,
    /// Активный запрос данных в уже установленном соединении (для стриминга музыки / 8080).
    req_at: Option<Instant>,
    req_in_base: u64,
    /// Входящие байты на момент первого ответа: дельта после неё - это
    /// уже тело загрузки, по которому видно «ноль на счётчике».
    in_base: u64,
    /// Исходящие байты после первого ответа: запрос данных, который
    /// остался без ответа.
    out_req: u64,
    in_bytes: u64,
    out_pkts: u32,
    in_pkts: u32,
    born: Instant,
    last: Instant,
}

impl FlowRec {
    fn new(id: &FlowId, pid: u32, now: Instant) -> Self {
        Self {
            udp: id.udp,
            local: id.src,
            dst: id.dst.0,
            dport: id.dst.1,
            pid,
            sni: None,
            demand_sent: false,
            syn_seen: false,
            hello_at: None,
            answered_at: None,
            req_at: None,
            req_in_base: 0,
            in_base: 0,
            out_req: 0,
            in_bytes: 0,
            out_pkts: 0,
            in_pkts: 0,
            born: now,
            last: now,
        }
    }

    /// Дата-центр Telegram, за чьей загрузкой следим.
    fn watches_telegram(&self) -> bool {
        !self.udp && (self.dport == 443 || self.dport == 80) && is_telegram_ip(&self.dst)
    }

    /// Звонок Telegram / STUN UDP (исключая QUIC 443).
    fn is_tg_udp_call(&self, process: Option<&str>) -> bool {
        self.udp
            && self.dport != 443
            && (is_telegram_ip(&self.dst)
                || self.dport == 3478
                || self.dport == 1400
                || process.map(is_telegram_process).unwrap_or(false))
    }
}

type Resolver<'a> = &'a dyn Fn(u32) -> Option<String>;

/// Вся логика детекции - без WinDivert, чтобы покрыть тестами.
pub(crate) struct FlowTable {
    /// Байты полезной нагрузки на отслеживаемых портах: трафик через обход.
    traffic: Arc<AtomicU64>,
    flows: HashMap<FlowId, FlowRec>,
    /// Пассивная привязка IP -> домен из DNS-ответов (порт 53):
    /// помогает определять домен при обрыве на SYN, QUIC без SNI и Kotlin/Java-клиентах.
    dns_names: HashMap<IpAddr, (String, Instant)>,
    /// Дедуп: одинаковые события на один адрес не чаще, чем раз в 2 с.
    last_emit: HashMap<(IpAddr, BlockKind), Instant>,
    /// Дедуп Demand по домену: не чаще раза в 8 с на один хост.
    last_demand: HashMap<String, Instant>,
}

const MAX_FLOWS: usize = 2048;
const MAX_DNS_CACHE: usize = 4096;
const EMIT_DEDUPE: Duration = Duration::from_secs(2);
const DEMAND_DEDUPE: Duration = Duration::from_secs(8);
/// Записи без активности дольше этого удаляются.
const IDLE_TTL: Duration = Duration::from_secs(60);

impl FlowTable {
    pub(crate) fn new(traffic: Arc<AtomicU64>) -> Self {
        Self {
            traffic,
            flows: HashMap::new(),
            dns_names: HashMap::new(),
            last_emit: HashMap::new(),
            last_demand: HashMap::new(),
        }
    }

    /// FLOW-слой: соединение открыл процесс `pid`.
    pub(crate) fn note_flow(&mut self, id: FlowId, pid: u32) {
        if let Some(rec) = self.flows.get_mut(&id) {
            rec.pid = pid;
        } else if self.flows.len() < MAX_FLOWS {
            let mut rec = FlowRec::new(&id, pid, Instant::now());
            if let Some((dom, exp)) = self.dns_names.get(&rec.dst) {
                if *exp > Instant::now() {
                    rec.sni = Some(dom.clone());
                }
            }
            self.flows.insert(id, rec);
        }
    }

    pub(crate) fn drop_flow(&mut self, id: FlowId) {
        self.flows.remove(&id);
    }

    fn lookup_dns(&self, ip: &IpAddr, now: Instant) -> Option<String> {
        self.dns_names
            .get(ip)
            .filter(|(_, exp)| *exp > now)
            .map(|(dom, _)| dom.clone())
    }

    fn emit_demand(
        &mut self,
        local: (IpAddr, u16),
        dst: IpAddr,
        dport: u16,
        domain: &str,
        pid: u32,
        now: Instant,
        resolver: Resolver<'_>,
    ) -> Option<BlockEvent> {
        let Some(dom) = normalize_sensor_domain(domain) else {
            return None;
        };
        if is_ignored_sensor_domain(&dom) {
            return None;
        }
        let process = resolver(pid);
        if process.as_deref().map(is_ignored_process).unwrap_or(false) {
            return None;
        }
        if self
            .last_demand
            .get(&dom)
            .map(|at| now.duration_since(*at) < DEMAND_DEDUPE)
            .unwrap_or(false)
        {
            return None;
        }
        if self.last_demand.len() > 2048 {
            self.last_demand
                .retain(|_, at| now.duration_since(*at) < Duration::from_secs(30));
        }
        self.last_demand.insert(dom.clone(), now);
        Some(BlockEvent {
            local,
            ip: dst,
            port: dport,
            sni: Some(dom),
            process,
            kind: BlockKind::Demand,
        })
    }

    /// Разобрать пакет и обновить состояние. `data` - полный кадр Ethernet/…:
    /// WinDivert на NETWORK-слое отдаёт IP-пакет целиком.
    pub(crate) fn on_packet(
        &mut self,
        data: &[u8],
        outbound: bool,
        now: Instant,
        resolver: Resolver<'_>,
    ) -> Vec<BlockEvent> {
        let Some(parsed) = parse_packet(data) else {
            return Vec::new();
        };
        let ParsedPacket {
            udp,
            src,
            sport,
            dst,
            dport,
            tcp_flags,
            payload,
        } = parsed;
        // Полезная нагрузка на отслеживаемых портах: объём через обход.
        if !payload.is_empty() {
            self.traffic.fetch_add(payload.len() as u64, Ordering::Relaxed);
        }

        // Пассивное наблюдение DNS-ответов (UDP src=53): сохраняем IP -> домен.
        if !outbound && udp && sport == 53 {
            if let Some((qname, ips)) = sonicdpi_engine::dns::parse_dns_response(payload) {
                if let Some(dom) = normalize_sensor_domain(&qname) {
                    if !is_ignored_sensor_domain(&dom) {
                        if self.dns_names.len() >= MAX_DNS_CACHE {
                            self.dns_names.retain(|_, (_, exp)| *exp > now);
                            if self.dns_names.len() >= MAX_DNS_CACHE {
                                self.dns_names.clear();
                            }
                        }
                        let exp = now + Duration::from_secs(600);
                        for ip in ips {
                            self.dns_names.insert(ip, (dom.clone(), exp));
                        }
                    }
                }
            }
            return Vec::new();
        }

        let id = FlowId {
            src: (src, sport),
            dst: (dst, dport),
            udp,
        };
        // Для входящих пакетов запись в таблице создавалась по исходящему ключу
        // (src=локальный, dst=удалённый). Инвертируем ключ для поиска.
        let lookup_id = if outbound {
            id.clone()
        } else {
            FlowId {
                src: (dst, dport),
                dst: (src, sport),
                udp,
            }
        };

        if outbound {
            let dns_hit = self.lookup_dns(&dst, now);
            let mut demand_candidate: Option<(u32, String)> = None;
            {
                let rec = match self.flows.get_mut(&id) {
                    Some(rec) => rec,
                    None => {
                        if self.flows.len() >= MAX_FLOWS {
                            return Vec::new();
                        }
                        let mut rec = FlowRec::new(&id, 0, now);
                        rec.sni = dns_hit.clone();
                        let key = id.clone();
                        self.flows.insert(id, rec);
                        self.flows.get_mut(&key).expect("вставили выше")
                    }
                };
                if rec.sni.is_none() {
                    rec.sni = dns_hit;
                }
                rec.last = now;
                if udp {
                    rec.out_pkts = rec.out_pkts.saturating_add(1);
                    if !rec.demand_sent {
                        if let Some(dom) = rec.sni.clone() {
                            rec.demand_sent = true;
                            demand_candidate = Some((rec.pid, dom));
                        }
                    }
                } else {
                    rec.out_pkts = rec.out_pkts.saturating_add(1);
                    if tcp_flags & 0x02 != 0 {
                        rec.syn_seen = true;
                    }
                    if !payload.is_empty() {
                        // Первый ClientHello / HTTP-запрос (или сырой MTProto к DC Telegram):
                        // запоминаем хост и начинаем отсчёт лимита рукопожатия.
                        if rec.hello_at.is_none() {
                            if tls::is_client_hello(payload) {
                                rec.hello_at = Some(now);
                                if let Some(sni) = tls::extract_sni(payload)
                                    .and_then(|s| normalize_sensor_domain(&s))
                                {
                                    rec.sni = Some(sni);
                                }
                            } else if let Some(host) = extract_http_host(payload)
                                .and_then(|s| normalize_sensor_domain(&s))
                            {
                                rec.hello_at = Some(now);
                                rec.sni = Some(host);
                            } else if is_telegram_ip(&rec.dst) {
                                rec.hello_at = Some(now);
                            }
                        }
                        if !rec.demand_sent {
                            if let Some(dom) = rec.sni.clone() {
                                rec.demand_sent = true;
                                demand_candidate = Some((rec.pid, dom));
                            }
                        }
                        if rec.answered_at.is_some() {
                            // После рукопожатия это запрос данных: отслеживаем зависание
                            // (у H2-клиентов вроде KittyTune GET аудиочанка бывает ~48-90 байт).
                            rec.out_req += payload.len() as u64;
                            if payload.len() >= 48 && rec.req_at.is_none() {
                                rec.req_at = Some(now);
                                rec.req_in_base = rec.in_bytes;
                            }
                        }
                    } else if !rec.demand_sent {
                        if let Some(dom) = rec.sni.clone() {
                            rec.demand_sent = true;
                            demand_candidate = Some((rec.pid, dom));
                        }
                    }
                }
            }
            if let Some((pid, dom)) = demand_candidate {
                if let Some(ev) = self.emit_demand((src, sport), dst, dport, &dom, pid, now, resolver) {
                    return vec![ev];
                }
            }
            Vec::new()
        } else {
            let Some(rec) = self.flows.get_mut(&lookup_id) else {
                return Vec::new();
            };
            rec.last = now;
            rec.in_pkts = rec.in_pkts.saturating_add(1);
            rec.in_bytes += payload.len() as u64;
            if udp {
                // Любой ответ снимает QUIC / UDP-подозрение: соединение живое.
                self.flows.remove(&lookup_id);
                return Vec::new();
            }
            if tcp_flags & 0x04 != 0 {
                // RST. Опасен до первого ответа (либо на первом активном запросе стриминга).
                if (rec.hello_at.is_some() || rec.sni.is_some()) && rec.answered_at.is_none() {
                    let local = rec.local;
                    let dst = rec.dst;
                    let dport = rec.dport;
                    let rec_sni = rec.sni.clone();
                    let pid = rec.pid;
                    self.flows.remove(&lookup_id);
                    let sni = rec_sni.or_else(|| self.lookup_dns(&dst, now));
                    let event = self.dedup_emit(local, dst, dport, sni, pid, BlockKind::Reset, now, resolver);
                    return event.into_iter().collect();
                }
                self.flows.remove(&lookup_id);
                return Vec::new();
            }
            if !payload.is_empty() && rec.hello_at.is_some() && rec.answered_at.is_none() {
                // Ответ пришёл: рукопожатие прошло. Дальше следим только за
                // Telegram DC, портом 8080 (Speedtest) и не-браузерными приложениями
                // (например Kotlin/Java музыкальными клиентами).
                rec.answered_at = Some(now);
                rec.in_base = rec.in_bytes;
                rec.out_req = 0;
                rec.req_at = None;
                let keep = rec.watches_telegram()
                    || rec.dport == 8080
                    || resolver(rec.pid).as_deref().map(is_non_browser_user_app).unwrap_or(false);
                if !keep {
                    self.flows.remove(&lookup_id);
                }
            } else if rec.req_at.is_some() && rec.in_bytes.saturating_sub(rec.req_in_base) >= 4096 {
                // Ответ с полезной нагрузкой пришёл - сбрасываем таймер стагнации.
                rec.req_at = None;
            }
            Vec::new()
        }
    }

    /// Проверка лимитов по времени: молчание, таймаут SYN, QUIC/звонок без ответа,
    /// зависшая загрузка Telegram или медиа-приложения. Возвращает события и подчищает записи.
    pub(crate) fn sweep(&mut self, now: Instant, resolver: Resolver<'_>) -> Vec<BlockEvent> {
        struct PendingEvent {
            local: (IpAddr, u16),
            dst: IpAddr,
            dport: u16,
            sni: Option<String>,
            pid: u32,
            kind: BlockKind,
        }
        let mut pending: Vec<PendingEvent> = Vec::new();
        let dns_snapshot = &self.dns_names;
        self.flows.retain(|_, rec| {
            if now.duration_since(rec.last) > IDLE_TTL {
                return false;
            }
            let proc_name = if rec.pid != 0 { resolver(rec.pid) } else { None };
            let sni_or_dns = rec.sni.clone().or_else(|| {
                dns_snapshot
                    .get(&rec.dst)
                    .filter(|(_, exp)| *exp > now)
                    .map(|(dom, _)| dom.clone())
            });
            if !rec.udp {
                if let Some(hello) = rec.hello_at {
                    if rec.answered_at.is_none() && now.duration_since(hello) >= HANDSHAKE_TIMEOUT {
                        pending.push(PendingEvent {
                            local: rec.local,
                            dst: rec.dst,
                            dport: rec.dport,
                            sni: sni_or_dns,
                            pid: rec.pid,
                            kind: BlockKind::Silence,
                        });
                        return false;
                    }
                } else if rec.syn_seen
                    && rec.in_pkts == 0
                    && rec.out_pkts >= 1
                    && now.duration_since(rec.born) >= CONNECT_TIMEOUT
                    && (sni_or_dns.is_some()
                        || matches!(rec.dport, 80 | 443)
                        || proc_name.as_deref().map(is_non_browser_user_app).unwrap_or(false))
                {
                    // Блокировка на уровне TCP SYN (ClientHello не успел уйти).
                    pending.push(PendingEvent {
                        local: rec.local,
                        dst: rec.dst,
                        dport: rec.dport,
                        sni: sni_or_dns,
                        pid: rec.pid,
                        kind: BlockKind::Silence,
                    });
                    return false;
                }
                if let Some(answered) = rec.answered_at {
                    if rec.watches_telegram()
                        && now.duration_since(answered) >= TG_STALL_TIMEOUT
                        && rec.in_bytes.saturating_sub(rec.in_base) < TG_STALL_MIN_IN
                        && rec.out_req >= TG_STALL_MIN_OUT
                    {
                        pending.push(PendingEvent {
                            local: rec.local,
                            dst: rec.dst,
                            dport: rec.dport,
                            sni: sni_or_dns,
                            pid: rec.pid,
                            kind: BlockKind::TelegramStall,
                        });
                        return false;
                    }
                    if let Some(req_at) = rec.req_at {
                        // Если через сокет уже прошёл живой поток (>= 512 байт),
                        // не считаем паузу в воспроизведении/H2-простое зависанием,
                        // чтобы не рвать поток KittyTune посреди трека.
                        if !rec.watches_telegram()
                            && rec.in_bytes < 512
                            && now.duration_since(req_at) >= REQUEST_STALL_TIMEOUT
                            && rec.in_bytes.saturating_sub(rec.req_in_base) < 512
                        {
                            pending.push(PendingEvent {
                                local: rec.local,
                                dst: rec.dst,
                                dport: rec.dport,
                                sni: sni_or_dns,
                                pid: rec.pid,
                                kind: BlockKind::Silence,
                            });
                            return false;
                        }
                    }
                }
            } else if rec.out_pkts >= QUIC_PROBES
                && rec.in_pkts == 0
                && now.duration_since(rec.born) >= HANDSHAKE_TIMEOUT
            {
                let kind = if rec.is_tg_udp_call(proc_name.as_deref()) {
                    BlockKind::TelegramCallStall
                } else {
                    BlockKind::QuicStall
                };
                pending.push(PendingEvent {
                    local: rec.local,
                    dst: rec.dst,
                    dport: rec.dport,
                    sni: sni_or_dns,
                    pid: rec.pid,
                    kind,
                });
                return false;
            }
            true
        });
        let mut events = Vec::new();
        for p in pending {
            if let Some(ev) = self.dedup_emit(p.local, p.dst, p.dport, p.sni, p.pid, p.kind, now, resolver) {
                events.push(ev);
            }
        }
        if self.last_emit.len() > 1024 {
            self.last_emit
                .retain(|_, at| now.duration_since(*at) < Duration::from_secs(10));
        }
        events
    }

    /// Событие с дедупликацией: повтор на тот же адрес и тип гасится.
    /// Принимает поля явно, чтобы не требовать одновременного заимствования FlowRec.
    #[allow(clippy::too_many_arguments)]
    fn dedup_emit(
        &mut self,
        local: (IpAddr, u16),
        dst: IpAddr,
        dport: u16,
        sni: Option<String>,
        pid: u32,
        kind: BlockKind,
        now: Instant,
        resolver: Resolver<'_>,
    ) -> Option<BlockEvent> {
        let process = resolver(pid);
        if process.as_deref().map(is_ignored_process).unwrap_or(false) {
            return None;
        }
        let sni = sni.and_then(|s| normalize_sensor_domain(&s));
        if sni.as_deref().map(is_ignored_sensor_domain).unwrap_or(false) {
            return None;
        }
        // Голые IP без SNI (ECH, обрывки TLS 1.3, фоновый CDN-трафик) не трогаем,
        // кроме подсетей/звонков Telegram, QUIC без ответа и не-браузерных программ.
        let non_browser = process.as_deref().map(is_non_browser_user_app).unwrap_or(false);
        if kind != BlockKind::TelegramStall
            && kind != BlockKind::TelegramCallStall
            && kind != BlockKind::QuicStall
            && sni.is_none()
            && !is_telegram_ip(&dst)
            && !non_browser
        {
            return None;
        }
        let key = (dst, kind);
        if self
            .last_emit
            .get(&key)
            .map(|at| now.duration_since(*at) < EMIT_DEDUPE)
            .unwrap_or(false)
        {
            return None;
        }
        self.last_emit.insert(key, now);
        Some(BlockEvent {
            local,
            ip: dst,
            port: dport,
            sni,
            process,
            kind,
        })
    }
}

fn is_ignored_process(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.starts_with("blokirovka")
        || low.starts_with("sing-box")
        || low.starts_with("antigravity")
        || low.starts_with("language_server")
        || low.starts_with("ag_dns")
        || low.starts_with("fortnite")
        || low.starts_with("easyanticheat")
        || low.starts_with("epicgames")
        || low == "epicwebhelper.exe"
        || low.starts_with("beservice")
        || low == "battleye.exe"
        || low == "vgc.exe"
        || low == "vgtray.exe"
        || low.starts_with("valorant")
        || low == "cs2.exe"
        || low == "dota2.exe"
}

/// Убирает CNAME-суффиксы провайдеров (например `.cdn.cloudflare.net`), чтобы
/// в Zapret/VPN попадал реальный домен из SNI (`www.speedtest.net`, `r.cdnst.net`).
pub(crate) fn normalize_sensor_domain(raw: &str) -> Option<String> {
    let mut dom = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Some(base) = dom.strip_suffix(".cdn.cloudflare.net") {
        if base.contains('.') {
            dom = base.to_string();
        }
    }
    if dom.is_empty() || !dom.contains('.') {
        return None;
    }
    Some(dom)
}

pub(crate) fn is_telegram_process(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "telegram.exe"
            | "telegram-desktop.exe"
            | "ayugram.exe"
            | "exteragram.exe"
            | "kotatogram.exe"
            | "unigram.exe"
            | "64gram.exe"
            | "nekogram.exe"
    )
}

fn is_non_browser_user_app(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if is_ignored_process(&low) || is_telegram_process(&low) {
        return false;
    }
    !matches!(
        low.as_str(),
        "chrome.exe"
            | "firefox.exe"
            | "msedge.exe"
            | "opera.exe"
            | "opera_gx.exe"
            | "brave.exe"
            | "browser.exe"
            | "vivaldi.exe"
            | "svchost.exe"
            | "system"
            | "searchhost.exe"
            | "backgroundtaskhost.exe"
            | "runtimebroker.exe"
            | "smartscreen.exe"
            | "lsass.exe"
    )
}

fn is_ignored_sensor_domain(domain: &str) -> bool {
    if crate::core::runtime::is_sensor_noise_domain(domain) {
        return true;
    }
    let low = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if low.starts_with("kws") && low.ends_with(".co.uk") {
        return true;
    }
    if low == "lencr.org"
        || low.ends_with(".lencr.org")
        || low == "digicert.com"
        || low.ends_with(".digicert.com")
        || low == "pki.goog"
        || low.ends_with(".pki.goog")
        || low.ends_with(".browser-intake-datadoghq.com")
        || low.ends_with(".nova-app.eu")
    {
        return true;
    }
    matches!(
        low.as_str(),
        "localhost"
            | "cloudcode-pa.googleapis.com"
            | "daily-cloudcode-pa.googleapis.com"
            | "aicode.googleapis.com"
            | "mtalk.google.com"
            | "connectivitycheck.gstatic.com"
            | "captive.apple.com"
            | "detectportal.firefox.com"
            | "firefox-portal-detection.com"
            | "www.msftconnecttest.com"
            | "msftconnecttest.com"
            | "ipv6.msftconnecttest.com"
            | "www.msftncsi.com"
            | "dns.msftncsi.com"
    ) || low.ends_with(".local")
}

/// Извлекает заголовок `Host:` из открытого HTTP-запроса.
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

// ─────────────────────────────────────────── разбор IP/TCP/UDP

struct ParsedPacket<'a> {
    udp: bool,
    src: IpAddr,
    sport: u16,
    dst: IpAddr,
    dport: u16,
    /// TCP-флаги (0 для UDP).
    tcp_flags: u8,
    payload: &'a [u8],
}

/// Минимальный разбор IPv4/IPv6 + TCP/UDP. Расширения IPv6 не поддерживаем:
/// обычный трафик без них, а ошибку разбора сенсор просто пропускает.
fn parse_packet(data: &[u8]) -> Option<ParsedPacket<'_>> {
    if data.is_empty() {
        return None;
    }
    let version = data[0] >> 4;
    let (proto, offset, src, dst) = match version {
        4 => {
            if data.len() < 20 {
                return None;
            }
            let ihl = (data[0] & 0x0F) as usize * 4;
            if data.len() < ihl || ihl < 20 {
                return None;
            }
            let ip = |i: usize| Ipv4Addr::new(data[i], data[i + 1], data[i + 2], data[i + 3]);
            (
                data[9],
                ihl,
                IpAddr::V4(ip(12)),
                IpAddr::V4(ip(16)),
            )
        }
        6 => {
            if data.len() < 40 {
                return None;
            }
            let ip = |i: usize| {
                IpAddr::V6(std::net::Ipv6Addr::new(
                    u16::from_be_bytes([data[i], data[i + 1]]),
                    u16::from_be_bytes([data[i + 2], data[i + 3]]),
                    u16::from_be_bytes([data[i + 4], data[i + 5]]),
                    u16::from_be_bytes([data[i + 6], data[i + 7]]),
                    u16::from_be_bytes([data[i + 8], data[i + 9]]),
                    u16::from_be_bytes([data[i + 10], data[i + 11]]),
                    u16::from_be_bytes([data[i + 12], data[i + 13]]),
                    u16::from_be_bytes([data[i + 14], data[i + 15]]),
                ))
            };
            (data[6], 40, ip(8), ip(24))
        }
        _ => return None,
    };
    match proto {
        6 => {
            if data.len() < offset + 20 {
                return None;
            }
            let data_offset = (data[offset + 12] >> 4) as usize * 4;
            if data_offset < 20 || data.len() < offset + data_offset {
                return None;
            }
            Some(ParsedPacket {
                udp: false,
                src,
                sport: u16::from_be_bytes([data[offset], data[offset + 1]]),
                dst,
                dport: u16::from_be_bytes([data[offset + 2], data[offset + 3]]),
                tcp_flags: data[offset + 13],
                payload: &data[offset + data_offset..],
            })
        }
        17 => {
            if data.len() < offset + 8 {
                return None;
            }
            Some(ParsedPacket {
                udp: true,
                src,
                sport: u16::from_be_bytes([data[offset], data[offset + 1]]),
                dst,
                dport: u16::from_be_bytes([data[offset + 2], data[offset + 3]]),
                tcp_flags: 0,
                payload: &data[offset + 8..],
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_resolver(_pid: u32) -> Option<String> {
        None
    }

    /// Синтетический IPv4+TCP пакет.
    fn tcp_packet(src: [u8; 4], sport: u16, dst: [u8; 4], dport: u16, flags: u8, payload: &[u8]) -> Vec<u8> {
        let mut data = Vec::with_capacity(20 + 20 + payload.len());
        data.extend_from_slice(&[0x45, 0x00, 0, 0, 0, 0, 0, 0, 64, 6, 0, 0, src[0], src[1], src[2], src[3], dst[0], dst[1], dst[2], dst[3]]);
        data.extend_from_slice(&sport.to_be_bytes());
        data.extend_from_slice(&dport.to_be_bytes());
        data.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 2]); // seq/ack
        data.push(0x50); // data offset = 5 слов
        data.push(flags);
        data.extend_from_slice(&[0x20, 0x00, 0, 0, 0, 0]); // окно, checksum, urgent
        data.extend_from_slice(payload);
        data
    }

    /// Минимальный TLS ClientHello с SNI `example.com`.
    fn client_hello(host: &str) -> Vec<u8> {
        let mut sni = Vec::new();
        sni.extend_from_slice(&(host.len() as u16 + 3).to_be_bytes());
        sni.push(0x00);
        sni.extend_from_slice(&(host.len() as u16).to_be_bytes());
        sni.extend_from_slice(host.as_bytes());

        let mut ext = Vec::new();
        ext.extend_from_slice(&[0x00, 0x00]); // server_name
        ext.extend_from_slice(&(sni.len() as u16).to_be_bytes());
        ext.extend_from_slice(&sni);

        let mut handshake = Vec::new();
        handshake.push(0x01);
        let body_len = 2 + 32 + 1 + 4 + 2 + 2 + ext.len();
        handshake.extend_from_slice(&(body_len as u32).to_be_bytes()[1..]);
        handshake.extend_from_slice(&[0x03, 0x03]);
        handshake.extend_from_slice(&[0u8; 32]); // random
        handshake.push(0x00); // session id
        handshake.extend_from_slice(&[0x00, 0x02, 0x13, 0x01]); // cipher suites (len=2, TLS_AES_128_GCM_SHA256)
        handshake.extend_from_slice(&[0x01, 0x00]); // compression methods (len=1, null)
        handshake.extend_from_slice(&(ext.len() as u16).to_be_bytes());
        handshake.extend_from_slice(&ext);

        let mut record = Vec::new();
        record.push(0x16);
        record.extend_from_slice(&[0x03, 0x01]);
        record.extend_from_slice(&(handshake.len() as u16).to_be_bytes());
        record.extend_from_slice(&handshake);
        record
    }

    const CLIENT: [u8; 4] = [192, 168, 1, 10];
    const SERVER: [u8; 4] = [149, 154, 167, 51]; // DC Telegram

    #[test]
    fn telegram_ranges_are_recognized() {
        assert!(is_telegram_ip(&IpAddr::V4(Ipv4Addr::new(149, 154, 167, 51))));
        assert!(is_telegram_ip(&IpAddr::V4(Ipv4Addr::new(91, 108, 56, 10))));
        assert!(is_telegram_ip(&IpAddr::V4(Ipv4Addr::new(185, 76, 151, 4))));
        assert!(!is_telegram_ip(&IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
        assert_eq!(
            telegram_cidr_of(&IpAddr::V4(Ipv4Addr::new(149, 154, 167, 51))).as_deref(),
            Some("149.154.160.0/20")
        );
    }

    /// RST сразу после ClientHello - событие Reset со SNI.
    #[test]
    fn reset_after_client_hello_is_blocked() {
        let mut table = FlowTable::new(Default::default());
        let hello = client_hello("example.com");
        let out = tcp_packet(CLIENT, 50000, SERVER, 443, 0x18, &hello); // PSH|ACK
        table.on_packet(&out, true, Instant::now(), &no_resolver);
        let rst = tcp_packet(SERVER, 443, CLIENT, 50000, 0x04, b""); // RST
        let events = table.on_packet(&rst, false, Instant::now(), &no_resolver);
        assert_eq!(events.len(), 1, "RST должен стать событием");
        assert_eq!(events[0].kind, BlockKind::Reset);
        assert_eq!(events[0].sni.as_deref(), Some("example.com"));
        assert_eq!(events[0].ip, IpAddr::V4(Ipv4Addr::new(149, 154, 167, 51)));
    }

    /// Ответ пришёл, потом RST при закрытии - это норма, не блокировка.
    #[test]
    fn reset_after_answer_is_normal_close() {
        let mut table = FlowTable::new(Default::default());
        let hello = client_hello("example.com");
        table.on_packet(
            &tcp_packet(CLIENT, 50001, SERVER, 443, 0x18, &hello),
            true,
            Instant::now(),
            &no_resolver,
        );
        table.on_packet(
            &tcp_packet(SERVER, 443, CLIENT, 50001, 0x18, b"\x16\x03\x03\x00\x04ok"),
            false,
            Instant::now(),
            &no_resolver,
        );
        let rst = tcp_packet(SERVER, 443, CLIENT, 50001, 0x04, b"");
        let events = table.on_packet(&rst, false, Instant::now(), &no_resolver);
        assert!(events.is_empty(), "RST после ответа - закрытие, {events:?}");
    }

    /// Молчание после ClientHello дольше 1,5 с - тихий сброс DPI.
    #[test]
    fn silence_after_handshake_times_out() {
        let mut table = FlowTable::new(Default::default());
        let hello = client_hello("blocked.example");
        table.on_packet(
            &tcp_packet(CLIENT, 50002, SERVER, 443, 0x18, &hello),
            true,
            Instant::now(),
            &no_resolver,
        );
        let too_soon = table.sweep(Instant::now(), &no_resolver);
        assert!(too_soon.is_empty(), "раньше лимита событий быть не должно");
        let later = Instant::now() + HANDSHAKE_TIMEOUT + Duration::from_millis(50);
        let events = table.sweep(later, &no_resolver);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, BlockKind::Silence);
        assert_eq!(events[0].sni.as_deref(), Some("blocked.example"));
    }

    /// QUIC: три исходящих без ответа за лимит - блокировка UDP.
    #[test]
    fn quic_without_replies_is_reported() {
        let mut table = FlowTable::new(Default::default());
        let born = Instant::now();
        // UDP-пакет собираем вручную: версия 4, протокол 17.
        let udp = {
            let mut d = Vec::new();
            d.extend_from_slice(&[0x45, 0x00, 0, 0, 0, 0, 0, 0, 64, 17, 0, 0, CLIENT[0], CLIENT[1], CLIENT[2], CLIENT[3], SERVER[0], SERVER[1], SERVER[2], SERVER[3]]);
            d.extend_from_slice(&50004u16.to_be_bytes());
            d.extend_from_slice(&443u16.to_be_bytes());
            d.extend_from_slice(&12u16.to_be_bytes());
            d.extend_from_slice(&0u16.to_be_bytes());
            d.extend_from_slice(b"quic-initial");
            d
        };
        for _ in 0..QUIC_PROBES {
            table.on_packet(&udp, true, born, &no_resolver);
        }
        assert!(table.sweep(born + Duration::from_millis(200), &no_resolver).is_empty());
        let events = table.sweep(born + HANDSHAKE_TIMEOUT + Duration::from_millis(10), &no_resolver);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, BlockKind::QuicStall);
        // Ответ снимает подозрение раньше лимита (входящий пакет: src=SERVER, dst=CLIENT).
        let udp_reply = {
            let mut d = Vec::new();
            d.extend_from_slice(&[0x45, 0x00, 0, 0, 0, 0, 0, 0, 64, 17, 0, 0, SERVER[0], SERVER[1], SERVER[2], SERVER[3], CLIENT[0], CLIENT[1], CLIENT[2], CLIENT[3]]);
            d.extend_from_slice(&443u16.to_be_bytes());
            d.extend_from_slice(&50004u16.to_be_bytes());
            d.extend_from_slice(&12u16.to_be_bytes());
            d.extend_from_slice(&0u16.to_be_bytes());
            d.extend_from_slice(b"quic-server!");
            d
        };
        let mut fresh = FlowTable::new(Default::default());
        for _ in 0..QUIC_PROBES {
            fresh.on_packet(&udp, true, born, &no_resolver);
        }
        fresh.on_packet(&udp_reply, false, born + Duration::from_millis(50), &no_resolver);
        assert!(
            fresh.sweep(born + HANDSHAKE_TIMEOUT, &no_resolver).is_empty(),
            "ответивший QUIC не блокировка"
        );
    }

    /// Загрузка Telegram на нуле: ответ был, дальше в ответе меньше 5 КБ,
    /// а клиент запросил больше 1 КБ - стагнация за 2,5 с.
    #[test]
    fn telegram_zero_throughput_is_reported() {
        let mut table = FlowTable::new(Default::default());
        let hello = client_hello("web.telegram.org");
        let t0 = Instant::now();
        table.on_packet(&tcp_packet(CLIENT, 50005, SERVER, 443, 0x18, &hello), true, t0, &no_resolver);
        // Сервер ответил: рукопожатие прошло, сенсор продолжает смотреть за DC.
        table.on_packet(
            &tcp_packet(SERVER, 443, CLIENT, 50005, 0x18, &[0x17u8; 512]),
            false,
            t0 + Duration::from_millis(100),
            &no_resolver,
        );
        // Клиент запросил медиа (2 КБ), в ответе за 2,5 с почти ничего.
        table.on_packet(
            &tcp_packet(CLIENT, 50005, SERVER, 443, 0x18, &[0x17u8; 2048]),
            true,
            t0 + Duration::from_millis(200),
            &no_resolver,
        );
        table.on_packet(
            &tcp_packet(SERVER, 443, CLIENT, 50005, 0x18, &[0x17u8; 256]),
            false,
            t0 + Duration::from_millis(300),
            &no_resolver,
        );
        // Отсчёт стагнации идёт от момента первого ответа (t0 + 100 мс).
        let later = t0 + Duration::from_millis(100) + TG_STALL_TIMEOUT + Duration::from_millis(50);
        let events = table.sweep(later, &no_resolver);
        assert_eq!(events.len(), 1, "загрузка на нуле должна обнаружиться");
        assert_eq!(events[0].kind, BlockKind::TelegramStall);
    }

    /// Обычный сайт после ответа перестаёт наблюдаться: стагнация - только
    /// для дата-центров Telegram, у остальных паузы между ответами норма.
    #[test]
    fn ordinary_sites_are_not_stall_watched() {
        let mut table = FlowTable::new(Default::default());
        let google = [142u8, 250, 74, 132];
        let hello = client_hello("google.com");
        let t0 = Instant::now();
        table.on_packet(&tcp_packet(CLIENT, 50006, google, 443, 0x18, &hello), true, t0, &no_resolver);
        table.on_packet(
            &tcp_packet(google, 443, CLIENT, 50006, 0x18, &[0x17u8; 100]),
            false,
            t0 + Duration::from_millis(80),
            &no_resolver,
        );
        let events = table.sweep(t0 + TG_STALL_TIMEOUT * 10, &no_resolver);
        assert!(events.is_empty(), "обычный сайт не под стагнацией");
        assert!(table.flows.is_empty(), "наблюдение снято после ответа");
    }

    /// Дедуп: две RST-волны на тот же адрес подряд дают одно событие.
    #[test]
    fn duplicate_events_are_deduped() {
        let mut table = FlowTable::new(Default::default());
        let hello = client_hello("example.com");
        let t0 = Instant::now();
        for i in 0..2u16 {
            let sport = 51000 + i;
            table.on_packet(
                &tcp_packet(CLIENT, sport, SERVER, 443, 0x18, &hello),
                true,
                t0,
                &no_resolver,
            );
            table.on_packet(
                &tcp_packet(SERVER, 443, CLIENT, sport, 0x04, b""),
                false,
                t0,
                &no_resolver,
            );
        }
        assert_eq!(table.last_emit.len(), 1, "второе событие за 2 с погашено");
    }

    #[test]
    fn http_host_is_extracted_and_reported() {
        let mut table = FlowTable::new(Default::default());
        let req = b"GET / HTTP/1.1\r\nHost: Blocked-Http.Example:80\r\n\r\n";
        let t0 = Instant::now();
        table.on_packet(
            &tcp_packet(CLIENT, 52000, [93, 184, 216, 34], 80, 0x18, req),
            true,
            t0,
            &no_resolver,
        );
        let events = table.on_packet(
            &tcp_packet([93, 184, 216, 34], 80, CLIENT, 52000, 0x04, b""),
            false,
            t0,
            &no_resolver,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].sni.as_deref(), Some("blocked-http.example"));
    }

    #[test]
    fn telegram_raw_mtproto_stall_is_reported() {
        let mut table = FlowTable::new(Default::default());
        let t0 = Instant::now();
        // Сырой MTProto (без TLS ClientHello) на порт 443 DC Telegram.
        table.on_packet(
            &tcp_packet(CLIENT, 52001, SERVER, 443, 0x18, &[0xef, 0xaa, 0xbb, 0xcc, 0xdd]),
            true,
            t0,
            &no_resolver,
        );
        table.on_packet(
            &tcp_packet(SERVER, 443, CLIENT, 52001, 0x18, &[0x11u8; 64]),
            false,
            t0 + Duration::from_millis(50),
            &no_resolver,
        );
        table.on_packet(
            &tcp_packet(CLIENT, 52001, SERVER, 443, 0x18, &[0x22u8; 2048]),
            true,
            t0 + Duration::from_millis(120),
            &no_resolver,
        );
        let events = table.sweep(
            t0 + Duration::from_millis(50) + TG_STALL_TIMEOUT + Duration::from_millis(20),
            &no_resolver,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, BlockKind::TelegramStall);
    }

    #[test]
    fn windivert_compiles_network_and_flow_filters() {
        let net = build_network_filter();
        windivert::validate_filter(&net, windivert::prelude::WinDivertLayer::Network)
            .unwrap_or_else(|e| panic!("network filter failed: {net}: {e}"));
        let flow = build_flow_filter();
        windivert::validate_filter(&flow, windivert::prelude::WinDivertLayer::Flow)
            .unwrap_or_else(|e| panic!("flow filter failed: {flow}: {e}"));
    }

    #[test]
    fn noise_domains_and_own_processes_are_ignored() {
        let mut table = FlowTable::new(Default::default());
        let t0 = Instant::now();
        let blokirovka_resolver = |_: u32| Some("blokirovka.exe".to_string());
        table.on_packet(
            &tcp_packet(CLIENT, 53000, [93, 184, 216, 34], 443, 0x18, &client_hello("blocked.example")),
            true,
            t0,
            &blokirovka_resolver,
        );
        assert!(table.sweep(t0 + HANDSHAKE_TIMEOUT + Duration::from_millis(50), &blokirovka_resolver).is_empty());

        let browser_resolver = |_: u32| Some("firefox.exe".to_string());
        table.on_packet(
            &tcp_packet(CLIENT, 53001, [93, 184, 216, 35], 443, 0x18, &client_hello("kws2.havegreatday.co.uk")),
            true,
            t0,
            &browser_resolver,
        );
        assert!(table.sweep(t0 + HANDSHAKE_TIMEOUT + Duration::from_millis(50), &browser_resolver).is_empty());
    }

    #[test]
    fn kittytune_client_hello_emits_demand_immediately() {
        let mut table = FlowTable::new(Default::default());
        let resolver = |_: u32| Some("KittyTune.exe".to_string());
        let id = FlowId {
            src: (IpAddr::V4(Ipv4Addr::from(CLIENT)), 54000),
            dst: (IpAddr::V4(Ipv4Addr::new(52, 84, 1, 1)), 443),
            udp: false,
        };
        table.note_flow(id, 4242);
        let events = table.on_packet(
            &tcp_packet(CLIENT, 54000, [52, 84, 1, 1], 443, 0x18, &client_hello("cf-hls-opus-media.sndcdn.com")),
            true,
            Instant::now(),
            &resolver,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, BlockKind::Demand);
        assert_eq!(events[0].sni.as_deref(), Some("cf-hls-opus-media.sndcdn.com"));
        assert_eq!(events[0].process.as_deref(), Some("KittyTune.exe"));
    }
}
