//! Движок: единственный владелец сетевых подсистем.
//!
//! UI общается с ним командами и читает неизменяемый `Snapshot`.
//! Все процессы живут в Job Object и гарантированно умирают вместе с приложением.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::components::{dpi_native, download, process, singbox, subscription, tgws, tgws_native, vpn_native};
use crate::core::config::{AppConfig, Paths, VpnMode};
use crate::core::gamemode::{self, GameStatus};
use crate::core::health::{HealthLevel, HealthTracker, ServiceHealth};
use crate::core::probe::{ProbePath, ProbeResult, Prober};
use crate::core::state::LearnedState;
use crate::core::{ai, network, targets};
use crate::platform::job::JobObject;
use crate::platform::winapi;

const LOG_LIMIT: usize = 400;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ─────────────────────────────────────────────── публичные типы

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubState {
    Off,
    Starting,
    Running,
    Stopping,
    /// Подсистему пришлось приостановить: она включена, но физически не может
    /// работать (например, VPN при подключённом WARP).
    Paused,
    NotInstalled,
    Error,
}

impl SubState {
    pub fn label(self) -> &'static str {
        match self {
            SubState::Off => "выключено",
            SubState::Starting => "запуск",
            SubState::Running => "работает",
            SubState::Stopping => "остановка",
            SubState::Paused => "пауза",
            SubState::NotInstalled => "не установлено",
            SubState::Error => "ошибка",
        }
    }

    pub fn is_running(self) -> bool {
        matches!(self, SubState::Running | SubState::Starting)
    }
}

#[derive(Debug, Clone)]
pub struct Subsystem {
    pub state: SubState,
    pub detail: String,
    pub since: String,
}

impl Subsystem {
    fn new(state: SubState, detail: impl Into<String>) -> Self {
        Self {
            state,
            detail: detail.into(),
            since: now_hms(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub at: String,
    pub source: String,
    pub text: String,
    pub level: LogLevel,
}

#[derive(Debug, Clone)]
pub struct ServerView {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub ping_ms: Option<u64>,
    pub active: bool,
    pub subscription: Option<String>,
    /// id подписки, чтобы UI мог раскрыть серверы внутри её карточки.
    pub subscription_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SubView {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire_unix: i64,
    pub updated_at: Option<String>,
    pub last_error: Option<String>,
    pub servers: usize,
}

#[derive(Debug, Clone)]
pub struct InstallView {
    pub component: String,
    pub active: bool,
    pub percent: f32,
    pub message: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct BenchView {
    pub running: bool,
    pub current: Option<String>,
    pub done: usize,
    pub total: usize,
    pub best: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetCause {
    /// Кабель/адаптер: сеть не определена или link-local.
    Cable,
    /// WARP подключён и, судя по всему, забирает трафик/DNS.
    Warp,
    /// Сам VPN запущен, но канал не отвечает.
    Vpn,
    /// Отвечает сеть, но не резолвятся имена.
    Dns,
    /// Сеть есть, но причина неясна.
    Unknown,
}

impl NetCause {
    pub fn text(self) -> &'static str {
        match self {
            NetCause::Cable => "нет связи с роутером или кабелем",
            NetCause::Warp => "интернет пропал из-за WARP",
            NetCause::Vpn => "VPN запущен, но его канал не отвечает",
            NetCause::Dns => "сеть есть, но DNS не отвечает",
            NetCause::Unknown => "причина не определена",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub auto: bool,
    pub want_vpn: bool,
    pub want_dpi: bool,
    pub want_tg: bool,
    pub vpn: Subsystem,
    pub dpi: Subsystem,
    pub tg: Subsystem,
    /// Чем поднят VPN: «Rust · VLESS» или «sing-box». `None` — выключен.
    pub vpn_engine: Option<String>,
    pub health: HealthLevel,
    pub services: Vec<ServiceHealth>,
    pub servers: Vec<ServerView>,
    pub subscriptions: Vec<SubView>,
    pub active_server: Option<String>,
    pub network: String,
    pub strategy: Option<String>,
    pub split_domains: Vec<String>,
    pub game_active: bool,
    pub game_text: String,
    pub logs: Arc<Vec<LogLine>>,
    pub install: Option<InstallView>,
    pub bench: BenchView,
    pub auto_action: Option<String>,
    pub online: bool,
    /// Идёт «Починить интернет»: кнопка показывает это и не нажимается повторно.
    pub repairing: bool,
    pub cause: Option<NetCause>,
    pub warp_connected: bool,
    /// Порт локального прокси WARP: в этом режиме он не забирает маршруты
    /// и не мешает нашему VPN.
    pub warp_proxy: Option<u16>,
    pub admin: bool,
    /// Настроен ли постоянный запуск с правами администратора (без UAC).
    pub elevated: bool,
    pub last_probe_secs: Option<u64>,
    pub probing: bool,
    pub proxy_ok: Option<bool>,
    /// Обход ИИ: сколько доменов закреплено в hosts и что пошло не так.
    pub ai_pinned: usize,
    pub ai_busy: bool,
    pub ai_error: Option<String>,
    pub ai_updated: Option<String>,
    /// CPU/RAM/GPU и процессы для «Диагностики».
    pub metrics: crate::core::metrics::Metrics,
}

#[derive(Debug, Clone)]
pub enum Command {
    SetAuto(bool),
    SetVpn(bool),
    SetDpi(bool),
    SetTg(bool),
    SetWarp(bool),
    SelectServer(Option<String>),
    SaveConfig(Box<AppConfig>),
    RefreshSubscriptions,
    RefreshSubscription(String),
    AddSubscription(String),
    SetSubscriptionEnabled { id: String, enabled: bool },
    RemoveSubscription(String),
    AddLink(String),
    RemoveServer(String),
    ClearSplitDomains,
    RemoveSplitDomain(String),
    AddSplitDomain(String),
    /// Включить/выключить закрепление IP ИИ-сервисов в hosts.
    SetAiHosts(bool),
    /// Перерезолвить ИИ-домены и обновить блок в hosts.
    RefreshAiHosts,
    Install(download::Component),
    /// Исправить один сервис: включить Zapret/TgWsProxy и добавить домены.
    FixService(String),
    Benchmark,
    ProbeNow,
    /// Полный сброс сети: выключить всё, снять прокси, сбросить DNS и проверить.
    RepairInternet,
    /// Очистить список журнала в памяти (файл на диске остаётся).
    ClearLogs,
    /// Открыт/закрыт экран диагностики: включает сбор CPU/RAM/GPU и процессов.
    WatchMetrics(bool),
    Shutdown,
}

#[derive(Clone)]
pub struct Handle {
    cmd: UnboundedSender<Command>,
    snapshot: Arc<Mutex<Arc<Snapshot>>>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        let _ = self.cmd.send(cmd);
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.lock().clone()
    }
}

/// Запускает движок в отдельном потоке и возвращает ручку для UI.
pub fn spawn(ctx: egui::Context, paths: Paths, cfg: AppConfig) -> Handle {
    let snapshot = Arc::new(Mutex::new(Arc::new(initial_snapshot(&cfg))));
    let (cmd_tx, cmd_rx) = unbounded_channel();
    let snap = snapshot.clone();

    let thread = std::thread::Builder::new()
        .name("blokirovka-engine".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    tracing::error!("не удалось создать runtime движка: {err}");
                    return;
                }
            };
            rt.block_on(async move {
                let engine = Engine::new(paths, cfg, snap, ctx);
                engine.run(cmd_rx).await;
            });
        });

    if let Err(err) = thread {
        tracing::error!("не удалось запустить поток движка: {err}");
    }

    Handle {
        cmd: cmd_tx,
        snapshot,
    }
}

fn initial_snapshot(cfg: &AppConfig) -> Snapshot {
    let health = HealthTracker::default();
    let sub_names: HashMap<&str, &str> = cfg
        .subscriptions
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str()))
        .collect();
    Snapshot {
        auto: cfg.auto.enabled,
        want_vpn: cfg.vpn.enabled_on_start,
        want_dpi: cfg.dpi.enabled_on_start,
        want_tg: cfg.tg.enabled_on_start,
        vpn: Subsystem::new(SubState::Off, "выключено"),
        dpi: Subsystem::new(SubState::Off, "выключено"),
        tg: Subsystem::new(SubState::Off, "выключено"),
        vpn_engine: None,
        health: HealthLevel::Unknown,
        services: health.snapshot(),
        servers: cfg
            .servers
            .iter()
            .map(|s| ServerView {
                id: s.id.clone(),
                name: s.name.clone(),
                protocol: s.protocol.clone(),
                host: s.host.clone(),
                port: s.port,
                ping_ms: None,
                active: cfg.vpn.selected_server.as_deref() == Some(s.id.as_str()),
                subscription: s
                    .subscription_id
                    .as_deref()
                    .and_then(|id| sub_names.get(id))
                    .map(|n| n.to_string()),
                subscription_id: s.subscription_id.clone(),
            })
            .collect(),
        subscriptions: cfg
            .subscriptions
            .iter()
            .map(|s| SubView {
                id: s.id.clone(),
                name: s.name.clone(),
                url: s.url.clone(),
                enabled: s.enabled,
                upload: s.upload,
                download: s.download,
                total: s.total,
                expire_unix: s.expire_unix,
                updated_at: s.updated_at.clone(),
                last_error: s.last_error.clone(),
                servers: cfg
                    .servers
                    .iter()
                    .filter(|e| e.subscription_id.as_deref() == Some(s.id.as_str()))
                    .count(),
            })
            .collect(),
        active_server: cfg.vpn.selected_server.clone(),
        network: "…".into(),
        strategy: cfg.dpi.strategy.clone(),
        split_domains: cfg.vpn.split_domains.clone(),
        game_active: false,
        game_text: "игровой режим не активен".into(),
        logs: Arc::new(Vec::new()),
        install: None,
        bench: BenchView::default(),
        auto_action: None,
        online: false,
        repairing: false,
        cause: None,
        warp_connected: false,
        warp_proxy: None,
        admin: winapi::is_admin(),
        elevated: false,
        last_probe_secs: None,
        probing: false,
        proxy_ok: None,
        ai_pinned: ai::pinned_count(),
        ai_busy: false,
        ai_error: None,
        ai_updated: None,
        metrics: crate::core::metrics::Metrics::default(),
    }
}

// ─────────────────────────────────────────────── внутренние типы

struct ParsedEntry {
    id: String,
    parsed: subscription::ParsedServer,
}

struct Managed {
    info: Subsystem,
    child: Option<process::ChildProc>,
    retry_at: Option<Instant>,
}

/// Итог работы с hosts: резолв и запись идут в отдельной задаче.
enum AiResult {
    Pinned(usize),
    Cleared,
    Error(String),
}

/// Шаги «Починить интернет»: сначала всё выключаем, потом проверяем.
enum RepairStep {
    StopAll,
    Wait(Instant),
}

impl Managed {
    fn new(detail: &str) -> Self {
        Self {
            info: Subsystem::new(SubState::Off, detail),
            child: None,
            retry_at: None,
        }
    }

    fn set(&mut self, state: SubState, detail: impl Into<String>) {
        let detail = detail.into();
        if self.info.state != state || self.info.detail != detail {
            self.info = Subsystem::new(state, detail);
        }
    }

    /// Возвращает код завершения и наработку, если процесс только что упал.
    fn check_alive(&mut self) -> Option<(std::process::ExitStatus, Duration)> {
        if let Some(child) = self.child.as_mut() {
            if let Some(status) = child.has_exited() {
                let uptime = child.started.elapsed();
                self.child = None;
                self.set(SubState::Error, format!("процесс завершился ({status})"));
                return Some((status, uptime));
            }
        }
        None
    }
}

#[derive(Default)]
struct BenchShared {
    view: BenchView,
    generation: u64,
    error: Option<String>,
}

/// Результаты фоновой пробы: системный путь и, если VPN поднят, оба SOCKS-пути.
struct ProbeBatch {
    system: Vec<ProbeResult>,
    record: bool,
    vpn: Option<VpnPaths>,
}

struct VpnPaths {
    proxy: Vec<ProbeResult>,
    direct: Vec<ProbeResult>,
}

// ─────────────────────────────────────────────── движок

pub struct Engine {
    paths: Paths,
    cfg: AppConfig,
    learned: LearnedState,
    snap: Arc<Mutex<Arc<Snapshot>>>,
    ctx: egui::Context,
    line_tx: UnboundedSender<process::ProcLine>,
    line_rx: tokio::sync::mpsc::UnboundedReceiver<process::ProcLine>,
    job: Option<JobObject>,
    prober: Prober,
    probe_tx: UnboundedSender<ProbeBatch>,
    probe_rx: UnboundedReceiver<ProbeBatch>,
    probing: bool,
    health: HealthTracker,

    dpi: Managed,
    vpn: Managed,
    tg: Managed,
    /// Встроенный обход DPI: поток с WinDivert внутри нашего процесса.
    dpi_native: Option<dpi_native::Handle>,
    /// Встроенный MTProto-прокси: живёт в нашем tokio-рантайме, без .exe.
    tg_native: Option<tgws_native::Handle>,
    /// Своё VPN-ядро: локальный SOCKS5 поверх VLESS/Trojan/Shadowsocks.
    vpn_native: Option<vpn_native::Proxy>,
    vpn_engine: Option<String>,
    dpi_key: Option<String>,
    dpi_strategy: Option<String>,
    /// Когда обход DPI последний раз реально поднялся: нужно, чтобы Auto не
    /// эскалировал в VPN по пробе, снятой до включения Zapret.
    dpi_started_at: Option<Instant>,
    /// Сколько раз подряд движок не удержался: после нескольких неудач
    /// перестаём долбить перезапуск каждые 15 секунд.
    dpi_fail_streak: u32,
    /// Сколько профилей уже перебрали на этой сети.
    dpi_rotations: u32,
    /// Сколько смен профиля подряд случилось именно из-за жалоб на трафик
    /// (а не из-за падения движка). Когда проба снова зелёная — сбрасываем.
    dpi_recovery_streak: u32,
    /// Пауза между сменами профиля по жалобе: проба успевает пройти заново,
    /// поэтому мы не крутим профили быстрее, чем видим результат.
    dpi_recovery_at: Option<Instant>,
    vpn_key: Option<String>,
    tg_key: Option<String>,
    /// Дефер-проверка после запуска: тик не спит 0,9–1,1 с, а возвращается
    /// сразу и проверяет «жив ли движок» на следующих кругах. Из-за этих
    /// пауз кнопки раньше «не нажимались» и Auto переключался с задержкой.
    dpi_verify_at: Option<Instant>,
    vpn_verify_at: Option<Instant>,
    /// Ключ, имя сервера, режим и порт запущенного sing-box — чтобы завершить
    /// запуск на следующем тике без блокирующей паузы.
    vpn_pending: Option<(String, String, String, bool, u16)>,
    tg_verify_deadline: Option<Instant>,
    /// Системный прокси включён нами и его нужно снять при остановке VPN.
    sysproxy_on: bool,

    /// Обход ИИ: результат резолва и записи hosts приходит отдельной задачей.
    ai_tx: UnboundedSender<AiResult>,
    ai_rx: UnboundedReceiver<AiResult>,
    ai_busy: bool,
    ai_checked: bool,
    ai_desired: Option<bool>,
    ai_pinned: usize,
    ai_error: Option<String>,
    ai_updated: Option<String>,
    /// Замер TCP-пинга — в отдельной задаче: список серверов не должен
    /// задерживать команды и перерисовку.
    ping_tx: UnboundedSender<Vec<(String, Option<u64>)>>,
    ping_rx: UnboundedReceiver<Vec<(String, Option<u64>)>>,
    ping_busy: bool,
    /// Загрузка подписок — тоже в фоне: сеть не должна замораживать кнопки.
    subs_tx: UnboundedSender<Vec<(String, String, Result<FetchedSubscription, String>)>>,
    subs_rx: UnboundedReceiver<Vec<(String, String, Result<FetchedSubscription, String>)>>,
    subs_busy: bool,
    /// «Починить интернет»: пошаговый сброс без блокировки движка.
    repair: Option<RepairStep>,
    /// Сеть, на которой обход DPI уже ломал доступ: Auto не включает его снова.
    dpi_blocked_for: Option<String>,
    /// Следующая проба — проверка после «Починить интернет».
    repair_check: bool,
    /// Системные метрики: опрос раз в две секунды, не в UI-потоке.
    sampler: crate::core::metrics::Sampler,
    metrics: crate::core::metrics::Metrics,
    last_metrics: Option<Instant>,

    servers: Vec<ParsedEntry>,
    pings: HashMap<String, Option<u64>>,
    last_system: Vec<ProbeResult>,
    last_proxy: Vec<ProbeResult>,
    last_direct: Vec<ProbeResult>,
    proxy_ok: Option<bool>,
    direct_ok_streak: u8,

    logs: VecDeque<LogLine>,
    network: String,
    game: GameStatus,
    online: bool,
    /// С какого момента нет интернета и не сработал ли уже предохранитель.
    offline_since: Option<Instant>,
    net_guard_done: bool,
    cause: Option<NetCause>,
    warp_connected: bool,
    warp_proxy: Option<u16>,
    last_warp_check: Option<Instant>,
    /// Собирать тяжёлую диагностику (процессы, GPU) только пока открыт её экран.
    metrics_wanted: bool,
    /// Кэш журнала для снимка: без него каждые 0,7 с копировались все строки.
    logs_cache: Option<Arc<Vec<LogLine>>>,
    admin: bool,

    install_state: Arc<Mutex<Option<InstallView>>>,
    install_gen: Arc<AtomicU64>,
    install_gen_seen: u64,
    /// Когда последний раз пытались автоматически скачать компонент.
    singbox_auto_install: Option<Instant>,
    bench: Arc<Mutex<BenchShared>>,
    bench_gen_seen: u64,

    last_probe: Option<Instant>,
    /// Когда последний раз проверяли весь каталог сервисов (а не только
    /// критичные). Полный обход — раз в 2 минуты, чтобы не гонять 40 запросов
    /// каждые полминуты.
    last_full_probe: Option<Instant>,
    last_ping: Option<Instant>,
    last_game_poll: Option<Instant>,
    last_save: Instant,
    cooldown_until: Option<Instant>,
    auto_vpn_active: bool,
    warned_no_server: bool,
    learned_dirty: bool,
    auto_action: Option<(String, Instant)>,
    shutting_down: bool,
}

impl Engine {
    fn new(
        paths: Paths,
        mut cfg: AppConfig,
        snap: Arc<Mutex<Arc<Snapshot>>>,
        ctx: egui::Context,
    ) -> Self {
        let (line_tx, line_rx) = unbounded_channel();
        let (ai_tx, ai_rx) = unbounded_channel();
        let (ping_tx, ping_rx) = unbounded_channel();
        let (subs_tx, subs_rx) = unbounded_channel();
        let admin = winapi::is_admin();
        // После падения приложения системный прокси мог остаться включённым
        // на мёртвый локальный порт (тогда «интернет не работает» во всём
        // браузере). Возвращаем прежние настройки до любых проб.
        crate::platform::sysproxy::clear();
        let detected = network::current_id();
        // Если VPN уже поднят, ОС считает «своей» сетью TUN — берём последнюю
        // настоящую сеть, иначе обучение стратегий поедет.
        let mut network = if network::is_tunnel(&detected) {
            cfg.auto.last_network.clone().unwrap_or(detected)
        } else {
            detected
        };
        if !network::is_tunnel(&network) {
            cfg.auto.last_network = Some(network.clone());
        } else {
            network = "unknown".into();
        }
        let mut learned = LearnedState::load(&paths);
        {
            let entry = learned.network_mut(&network);
            entry.last_seen = crate::util::now_rfc3339();
        }

        let prober = Prober::new(cfg.vpn.socks_direct_port, cfg.vpn.socks_proxy_port);
        let (probe_tx, probe_rx) = unbounded_channel();
        let job = match JobObject::new("Blokirovka.Children") {
            Ok(job) => Some(job),
            Err(err) => {
                tracing::warn!("Job Object недоступен: {err}");
                None
            }
        };

        let mut engine = Self {
            dpi: Managed::new("выключено"),
            vpn: Managed::new("выключено"),
            tg: Managed::new("выключено"),
            dpi_native: None,
            tg_native: None,
            vpn_native: None,
            vpn_engine: None,
            paths,
            cfg,
            learned,
            snap,
            ctx,
            line_tx,
            line_rx,
            job,
            prober,
            probe_tx,
            probe_rx,
            probing: false,
            health: HealthTracker::default(),
            dpi_key: None,
            dpi_strategy: None,
            dpi_started_at: None,
            dpi_fail_streak: 0,
            dpi_rotations: 0,
            dpi_recovery_streak: 0,
            dpi_recovery_at: None,
            vpn_key: None,
            tg_key: None,
            dpi_verify_at: None,
            vpn_verify_at: None,
            vpn_pending: None,
            tg_verify_deadline: None,
            sysproxy_on: false,
            ai_tx,
            ai_rx,
            ai_busy: false,
            ai_checked: false,
            ai_desired: None,
            ai_pinned: ai::pinned_count(),
            ai_error: None,
            ai_updated: None,
            ping_tx,
            ping_rx,
            ping_busy: false,
            subs_tx,
            subs_rx,
            subs_busy: false,
            repair: None,
            dpi_blocked_for: None,
            repair_check: false,
            sampler: Default::default(),
            metrics: Default::default(),
            last_metrics: None,
            servers: Vec::new(),
            pings: HashMap::new(),
            last_system: Vec::new(),
            last_proxy: Vec::new(),
            last_direct: Vec::new(),
            proxy_ok: None,
            direct_ok_streak: 0,
            logs: VecDeque::new(),
            network,
            game: GameStatus::default(),
            online: false,
            offline_since: None,
            net_guard_done: false,
            cause: None,
            warp_connected: false,
            warp_proxy: None,
            last_warp_check: None,
            metrics_wanted: false,
            logs_cache: None,
            admin,
            install_state: Arc::new(Mutex::new(None)),
            install_gen: Arc::new(AtomicU64::new(0)),
            singbox_auto_install: None,
            install_gen_seen: 0,
            bench: Arc::new(Mutex::new(BenchShared::default())),
            bench_gen_seen: 0,
            last_probe: None,
            last_full_probe: None,
            last_ping: None,
            last_game_poll: None,
            last_save: Instant::now(),
            cooldown_until: None,
            auto_vpn_active: false,
            warned_no_server: false,
            learned_dirty: false,
            auto_action: None,
            shutting_down: false,
        };

        engine.rebuild_servers();
        engine.log(
            LogLevel::Info,
            "blokirovka",
            format!(
                "движок запущен · сеть {} · {} серверов · {}",
                network::friendly_name(&engine.network),
                engine.servers.len(),
                if admin { "права администратора" } else { "без прав администратора" }
            ),
        );
        if !admin {
            engine.log(
                LogLevel::Warn,
                "blokirovka",
                "нет прав администратора: TUN и обход DPI могут не работать — перезапустите от имени администратора",
            );
        }
        engine.maybe_install_autostart();
        engine.sync_elevation();
        {
            let runtime = engine.paths.runtime.clone();
            std::thread::spawn(move || {
                if let Err(err) = crate::platform::shortcut::ensure_start_menu(&runtime) {
                    tracing::warn!("ярлык в меню «Пуск»: {err:#}");
                }
            });
        }
        engine
    }

    async fn run(mut self, mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<Command>) {
        // Первый снимок публикуем сразу: сеть и настройки видны до первых проб.
        self.publish();
        let mut ticker = tokio::time::interval(Duration::from_millis(700));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    self.tick().await;
                    self.publish();
                }
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(cmd) => {
                            if self.handle(cmd).await {
                                break;
                            }
                        }
                        None => break,
                    }
                    self.publish();
                }
            }
        }
        self.shutdown().await;
    }

    async fn tick(&mut self) {
        self.drain_lines();
        self.apply_install_results();
        self.apply_bench_results();
        self.drain_probes();
        self.poll_ai();
        self.tick_repair().await;
        self.net_guard().await;
        // Диагностика нужна только открытому экрану: перечисление всех
        // процессов с открытием handle каждые 2 с — самая дорогая часть
        // фонового тика, а показывается она на одном экране.
        if self.metrics_wanted
            && self
                .last_metrics
                .map(|t| t.elapsed() >= Duration::from_secs(2))
                .unwrap_or(true)
        {
            self.last_metrics = Some(Instant::now());
            self.metrics = self.sampler.sample();
        }
        if !self.ai_checked {
            self.ai_checked = true;
            if self.cfg.dpi.ai_hosts {
                self.ai_desired = Some(true);
                self.drive_ai();
            }
        }

        // WARP проверяем отдельно, не дожидаясь проб: от него зависит,
        // имеет ли смысл запускать VPN — два туннеля конфликтуют.
        //
        // Каждая проверка — запуск `warp-cli` (дважды: состояние и режим),
        // а движок живёт на одном tokio-потоке, поэтому впустую этого не
        // делаем: WARP нужен только Auto и VPN. Раньше опрос шёл всегда,
        // каждые 20 с, и заметно подъедал CPU в трее.
        let warp_relevant = self.cfg.auto.enabled
            || self.cfg.vpn.enabled_on_start
            || self.warp_connected;
        if warp_relevant
            && self
                .last_warp_check
                .map(|t| t.elapsed() >= Duration::from_secs(30))
                .unwrap_or(true)
        {
            self.last_warp_check = Some(Instant::now());
            self.warp_connected = matches!(
                crate::platform::warp::status(),
                crate::platform::warp::WarpState::Connected
            );
            self.warp_proxy = if self.warp_connected {
                crate::platform::warp::proxy_mode()
            } else {
                None
            };
        }

        // Обход DPI — поток внутри процесса: следим за его завершением.
        if self
            .dpi_native
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(false)
        {
            let err = self
                .dpi_native
                .as_ref()
                .and_then(|handle| handle.error())
                .unwrap_or_else(|| "встроенный обход завершился".into());
            self.dpi_native = None;
            self.dpi_key = None;
            self.dpi_started_at = None;
            self.dpi.set(SubState::Error, err);
            self.dpi.retry_at = Some(Instant::now() + Duration::from_secs(15));
        }
        self.vpn.check_alive();
        // VPN перестал работать, а системный прокси остался — браузер ходил бы
        // в мёртвый порт и «интернет пропадал». Снимаем сразу.
        if self.sysproxy_on && self.vpn.info.state != SubState::Running {
            crate::platform::sysproxy::clear();
            self.sysproxy_on = false;
            self.log(LogLevel::Warn, "vpn", "VPN остановился — системный прокси снят");
        }
        // Rust-ядро — не процесс: следим за tokio-задачей, иначе статус
        // останется зелёным, а SOCKS5 уже никто не слушает.
        if self
            .vpn_native
            .as_ref()
            .map(|proxy| proxy.is_finished())
            .unwrap_or(false)
        {
            self.vpn_native = None;
            self.vpn_key = None;
            self.vpn.set(SubState::Error, "Rust-ядро завершилось");
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(10));
        }
        // Встроенный прокси не процесс: следим за tokio-задачей. Если она
        // завершилась (занятый порт, битый секрет), показываем причину и
        // пробуем ещё раз с задержкой, а не молчим с зелёным статусом.
        if self
            .tg_native
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(false)
        {
            let err = self
                .tg_native
                .as_ref()
                .and_then(|handle| handle.error())
                .unwrap_or_else(|| "встроенный прокси завершился".into());
            self.tg_native = None;
            self.tg_key = None;
            self.tg.set(SubState::Error, err);
            self.tg.retry_at = Some(Instant::now() + Duration::from_secs(15));
        }

        self.poll_game();

        self.ensure_dpi().await;
        self.ensure_vpn().await;
        self.ensure_tg().await;

        self.maybe_ping();
        self.poll_pings();
        self.poll_subs();
        self.maybe_probe();
        self.auto_decide().await;

        if self.learned_dirty && self.last_save.elapsed() > Duration::from_secs(45) {
            self.learned.save(&self.paths);
            self.learned_dirty = false;
            self.last_save = Instant::now();
        }
    }

    // ─────────────────────────────────────── команды

    /// Возвращает true, если пора завершать работу.
    async fn handle(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::SetAuto(on) => {
                self.auto_enabled_set(on);
            }
            Command::SetVpn(on) => {
                self.want_vpn_set(on);
            }
            Command::SetDpi(on) => {
                self.want_dpi_set(on);
            }
            Command::SetTg(on) => {
                self.want_tg_set(on);
            }
            Command::SetWarp(on) => {
                let result = tokio::task::spawn_blocking(move || {
                    if on {
                        crate::platform::warp::connect()
                    } else {
                        crate::platform::warp::disconnect()
                    }
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                match result {
                    Ok(()) => {
                        self.warp_connected = on;
                        self.vpn_key = None;
                        self.last_warp_check = Some(Instant::now());
                        self.log(
                            LogLevel::Info,
                            "net",
                            if on {
                                "WARP подключён"
                            } else {
                                "WARP отключён — проверяю интернет заново"
                            },
                        );
                        self.last_probe = None;
                        self.probe_now();
                    }
                    Err(err) => self.log(LogLevel::Warn, "net", &format!("WARP: {err}")),
                }
            }
            Command::SelectServer(id) => {
                self.cfg.vpn.selected_server = id;
                self.vpn_key = None;
                self.last_probe = None;
                self.save_config();
                self.log(LogLevel::Info, "vpn", "сервер переключён");
            }
            Command::SaveConfig(cfg) => self.apply_settings(*cfg),
            Command::RefreshSubscriptions => {
                self.refresh_subs(None);
            }
            Command::RefreshSubscription(id) => {
                self.refresh_subs(Some(id));
            }
            Command::AddSubscription(url) => self.add_subscription(url).await,
            Command::SetSubscriptionEnabled { id, enabled } => {
                if let Some(sub) = self.cfg.subscriptions.iter_mut().find(|s| s.id == id) {
                    sub.enabled = enabled;
                }
                self.save_config();
                if enabled {
                    self.refresh_subs(Some(id));
                }
            }
            Command::RemoveSubscription(id) => self.remove_subscription(&id),
            Command::AddLink(link) => self.add_link(&link),
            Command::RemoveServer(id) => self.remove_server(&id),
            Command::ClearSplitDomains => {
                self.cfg.vpn.split_domains.clear();
                self.vpn_key = None;
                self.auto_vpn_active = false;
                self.save_config();
                self.log(LogLevel::Info, "vpn", "список доменов для VPN очищен");
            }
            Command::RemoveSplitDomain(domain) => {
                self.cfg.vpn.split_domains.retain(|d| d != &domain);
                self.vpn_key = None;
                self.save_config();
            }
            Command::AddSplitDomain(raw) => {
                if let Some(domain) = normalize_domain(&raw) {
                    if !self.cfg.vpn.split_domains.contains(&domain) {
                        self.cfg.vpn.split_domains.push(domain.clone());
                        self.vpn_key = None;
                        self.save_config();
                        self.log(
                            LogLevel::Info,
                            "vpn",
                            format!("домен {domain} добавлен в маршрут VPN"),
                        );
                    }
                }
            }
            Command::SetAiHosts(enabled) => {
                self.cfg.dpi.ai_hosts = enabled;
                self.save_config();
                if enabled && !self.admin {
                    self.ai_error = Some("нужны права администратора".into());
                    self.log(
                        LogLevel::Warn,
                        "ai",
                        "закрепление IP в hosts требует прав администратора",
                    );
                } else {
                    self.ai_desired = Some(enabled);
                    self.drive_ai();
                }
            }
            Command::RefreshAiHosts => {
                if !self.admin {
                    self.ai_error = Some("нужны права администратора".into());
                } else {
                    self.ai_desired = Some(true);
                    self.drive_ai();
                }
            }
            Command::Install(component) => self.spawn_install(component),
            Command::FixService(id) => {
                if let Some(service) = targets::by_id(&id) {
                    let mut added = 0usize;
                    for domain in service.domains {
                        if domain.parse::<std::net::IpAddr>().is_ok() {
                            continue;
                        }
                        let d = domain.trim().trim_start_matches("*.").to_string();
                        if !self.cfg.vpn.split_domains.iter().any(|x| x == &d) {
                            self.cfg.vpn.split_domains.push(d);
                            added += 1;
                        }
                    }
                    self.save_config();
                    let down = self.health.level(&id) == crate::core::health::HealthLevel::Down;
                    if id == "telegram" && !self.cfg.tg.enabled_on_start {
                        self.want_tg_set(true);
                    }
                    if self.cfg.dpi.enabled_on_start
                        && self.dpi.info.state == SubState::Running
                        && down
                    {
                        self.want_vpn_set(true);
                        self.log(
                            LogLevel::Info,
                            "auto",
                            &format!("{}: Zapret не справился — включаю VPN", service.title),
                        );
                    } else {
                        self.want_dpi_set(true);
                        self.log(
                            LogLevel::Info,
                            "auto",
                            &format!(
                                "{}: включаю Zapret и добавляю {added} домен(ов) в VPN",
                                service.title
                            ),
                        );
                    }
                    self.last_probe = None;
                    self.probe_now();
                }
            }
            Command::Benchmark => self.start_benchmark(true).await,
            Command::ProbeNow => self.probe_now(),
            Command::RepairInternet => self.start_repair(),
            Command::ClearLogs => {
                self.logs.clear();
                self.logs_cache = None;
                tracing::info!("журнал в интерфейсе очищен");
            }
            Command::WatchMetrics(on) => {
                self.metrics_wanted = on;
                if on {
                    // Первый снимок сразу, не ожидая двухсекундного интервала.
                    self.last_metrics = None;
                } else {
                    // Экран закрыт — не держим список процессов в памяти.
                    self.metrics = Default::default();
                }
            }
            Command::Shutdown => {
                self.shutting_down = true;
                return true;
            }
        }
        false
    }

    fn auto_enabled_set(&mut self, on: bool) {
        self.cfg.auto.enabled = on;
        self.last_probe = None;
        self.cooldown_until = None;
        // Auto смотрит на WARP — при включении спрашиваем его сразу.
        self.last_warp_check = None;
        self.save_config();
        self.log(
            LogLevel::Info,
            "auto",
            if on { "авто включено" } else { "авто выключено" },
        );
    }

    fn want_vpn_set(&mut self, on: bool) {
        self.cfg.vpn.enabled_on_start = on;
        self.auto_vpn_active = false;
        self.vpn_key = None;
        // Перед запуском VPN важно знать, не забрал ли маршруты WARP.
        if on {
            self.last_warp_check = None;
        }
        if !on {
            // Auto — независимый режим: выключение VPN не должно его сбрасывать,
            // иначе следующая же проверка снова включит нужный обход.
            self.log(LogLevel::Info, "vpn", "VPN выключен вручную");
        }
        self.save_config();
    }

    fn want_dpi_set(&mut self, on: bool) {
        self.cfg.dpi.enabled_on_start = on;
        self.dpi_key = None;
        self.dpi.retry_at = None;
        if !on {
            self.log(LogLevel::Info, "zapret", "Zapret выключен вручную");
        }
        self.save_config();
    }

    fn want_tg_set(&mut self, on: bool) {
        self.cfg.tg.enabled_on_start = on;
        self.tg_key = None;
        self.tg.retry_at = None;
        self.save_config();
    }

    fn apply_settings(&mut self, mut incoming: AppConfig) {
        let old = self.cfg.clone();
        incoming.version = crate::core::config::CONFIG_VERSION;
        // Данными о серверах и обучении владеет движок.
        incoming.servers = old.servers.clone();
        incoming.subscriptions = old.subscriptions.clone();
        incoming.vpn.split_domains = old.vpn.split_domains.clone();
        incoming.vpn.selected_server = old.vpn.selected_server.clone();
        incoming.dpi.best_by_network = old.dpi.best_by_network.clone();
        incoming.auto.last_network = old.auto.last_network.clone();
        if incoming.tg.secret.len() != 32
            || !incoming.tg.secret.chars().all(|c| c.is_ascii_hexdigit())
        {
            incoming.tg.secret = old.tg.secret.clone();
        }
        // Включённость подсистем и Auto — состояние движка, а не черновика UI.
        // Иначе сохранение любой настройки выключало Zapret/VPN, которые Auto
        // успел поднять (жалоба «Zapret взял и выключился»).
        incoming.auto.enabled = old.auto.enabled;
        incoming.vpn.enabled_on_start = old.vpn.enabled_on_start;
        incoming.dpi.enabled_on_start = old.dpi.enabled_on_start;
        incoming.tg.enabled_on_start = old.tg.enabled_on_start;

        if incoming.ui.autostart != old.ui.autostart {
            let enable = incoming.ui.autostart;
            std::thread::spawn(move || {
                let result = if enable {
                    crate::platform::autostart::enable()
                } else {
                    crate::platform::autostart::disable()
                };
                if let Err(err) = result {
                    tracing::warn!("автозапуск: {err}");
                }
            });
        }
        let elevation_changed = incoming.ui.always_admin != old.ui.always_admin;

        if incoming.vpn.socks_direct_port != old.vpn.socks_direct_port
            || incoming.vpn.socks_proxy_port != old.vpn.socks_proxy_port
        {
            self.prober =
                Prober::new(incoming.vpn.socks_direct_port, incoming.vpn.socks_proxy_port);
        }
        if incoming.vpn.local_port != old.vpn.local_port {
            self.vpn_key = None;
        }
        if incoming.dpi.strategy != old.dpi.strategy
            || incoming.dpi.custom_args != old.dpi.custom_args
            || incoming.dpi.hostlist_extra != old.dpi.hostlist_extra
            || incoming.dpi.hostlist_exclude != old.dpi.hostlist_exclude
            || incoming.dpi.ai_bypass != old.dpi.ai_bypass
            || incoming.dpi.ipset_mode != old.dpi.ipset_mode
            || incoming.dpi.game_filter != old.dpi.game_filter
        {
            self.dpi_key = None;
            self.dpi.retry_at = None;
        }
        if incoming.tg.host != old.tg.host
            || incoming.tg.port != old.tg.port
            || incoming.tg.secret != old.tg.secret
            || incoming.tg.worker_domain != old.tg.worker_domain
            || incoming.tg.use_cfproxy != old.tg.use_cfproxy
            || incoming.tg.use_h2 != old.tg.use_h2
            || incoming.tg.buffer_kb != old.tg.buffer_kb
            || incoming.tg.pool_size != old.tg.pool_size
            || incoming.tg.no_secure != old.tg.no_secure
            || incoming.tg.force_test_dc != old.tg.force_test_dc
        {
            self.tg_key = None;
        }

        self.cfg = incoming;
        if elevation_changed {
            self.sync_elevation();
        }
        if self.cfg.dpi.ai_hosts != old.dpi.ai_hosts {
            if self.cfg.dpi.ai_hosts && !self.admin {
                self.ai_error = Some("нужны права администратора".into());
            } else {
                self.ai_desired = Some(self.cfg.dpi.ai_hosts);
                self.drive_ai();
            }
        }
        self.save_config();
        self.log(LogLevel::Info, "settings", "настройки сохранены");
    }

    fn save_config(&mut self) {
        if let Err(err) = self.cfg.save(&self.paths) {
            self.log(
                LogLevel::Error,
                "settings",
                format!("не удалось сохранить конфиг: {err}"),
            );
        }
    }

    fn maybe_install_autostart(&self) {
        if !self.cfg.ui.autostart {
            return;
        }
        let admin = self.admin;
        let runtime = self.paths.runtime.clone();
        std::thread::spawn(move || crate::platform::autostart::ensure(admin, &runtime));
    }

    /// Одноразовая настройка: при запуске с правами создаём задачу
    /// Планировщика, чтобы следующие запуски тоже были с правами, но без UAC.
    fn sync_elevation(&self) {
        let enabled = self.cfg.ui.always_admin;
        let admin = self.admin;
        let runtime = self.paths.runtime.clone();
        let ready = crate::platform::elevate::is_ready(&runtime);
        if admin && enabled {
            // Если задача уже указывает на этот exe, `schtasks` не трогаем:
            // иначе каждый запуск с правами — лишний процесс и запись задачи.
            if !crate::platform::elevate::task_is_current(&runtime) {
                std::thread::spawn(move || {
                    if let Err(err) = crate::platform::elevate::install_launch_task(&runtime) {
                        tracing::warn!("постоянный запуск с правами: {err:#}");
                    }
                });
            }
        } else if !enabled && ready {
            std::thread::spawn(move || {
                if let Err(err) = crate::platform::elevate::remove_launch_task(&runtime) {
                    tracing::warn!("не удалось выключить постоянный запуск с правами: {err:#}");
                }
            });
        }
    }

    // ─────────────────────────────────────── подписки и серверы

    fn rebuild_servers(&mut self) {
        let mut parsed = Vec::new();
        for s in &self.cfg.servers {
            match subscription::parse_link(&s.raw_link) {
                Ok(p) => {
                    if p.is_placeholder() {
                        tracing::info!("сервер «{}» пропущен: заглушка подписки", s.name);
                        continue;
                    }
                    parsed.push(ParsedEntry {
                        id: s.id.clone(),
                        parsed: p,
                    });
                }
                Err(err) => {
                    tracing::warn!("сервер {} не разобран: {err}", s.name);
                }
            }
        }
        self.servers = parsed;
        let selected_exists = self
            .cfg
            .vpn
            .selected_server
            .as_ref()
            .map(|id| self.servers.iter().any(|e| &e.id == id))
            .unwrap_or(false);
        if !selected_exists {
            self.cfg.vpn.selected_server = self.servers.first().map(|e| e.id.clone());
            self.vpn_key = None;
        }
        if self.cfg.vpn.auto_select_best {
            if let Some(best) = self.best_ping_server() {
                if self.should_switch_server(&best) {
                    self.cfg.vpn.selected_server = Some(best);
                    self.vpn_key = None;
                }
            }
        }
    }

    fn best_ping_server(&self) -> Option<String> {
        self.servers
            .iter()
            .filter(|e| !e.parsed.is_placeholder())
            .filter_map(|e| {
                self.pings
                    .get(&e.id)
                    .copied()
                    .flatten()
                    .map(|p| (e.id.clone(), crate::util::server_rank(&e.parsed.name, p)))
            })
            .min_by_key(|(_, rank)| *rank)
            .map(|(id, _)| id)
    }

    /// Оставляем текущий сервер, пока он жив и не сильно хуже лучшего:
    /// Auto не должен «прыгать» между узлами из-за разницы в 10 мс.
    fn should_switch_server(&self, best: &str) -> bool {
        let Some(current) = self.cfg.vpn.selected_server.as_deref() else {
            return true;
        };
        if current == best {
            return false;
        }
        let Some(entry) = self.servers.iter().find(|e| e.id == current) else {
            return true;
        };
        if crate::util::server_is_whitelist(&entry.parsed.name) {
            return true;
        }
        let current_ping = self.pings.get(current).copied().flatten();
        let best_ping = self.pings.get(best).copied().flatten();
        match (current_ping, best_ping) {
            (None, _) => true,
            (Some(c), Some(b)) => b.saturating_add(80) < c,
            _ => false,
        }
    }

    fn effective_server(&self) -> Option<&ParsedEntry> {
        if let Some(id) = &self.cfg.vpn.selected_server {
            if let Some(entry) = self.servers.iter().find(|e| &e.id == id) {
                if !entry.parsed.is_placeholder() {
                    return Some(entry);
                }
            }
        }
        if self.cfg.vpn.auto_select_best {
            if let Some(best) = self.best_ping_server() {
                return self.servers.iter().find(|e| e.id == best);
            }
        }
        self.servers
            .iter()
            .find(|e| !e.parsed.is_placeholder())
    }

    async fn add_subscription(&mut self, url: String) {
        let url = url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            self.log(LogLevel::Error, "subs", "ссылка подписки должна начинаться с http(s)://");
            return;
        }
        if self.cfg.subscriptions.iter().any(|s| s.url == url) {
            self.log(LogLevel::Warn, "subs", "такая подписка уже добавлена");
            return;
        }
        let name = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_string()))
            .unwrap_or_else(|| "подписка".into());
        let id = uuid::Uuid::new_v4().to_string();
        self.cfg.subscriptions.push(crate::core::config::Subscription {
            id: id.clone(),
            name,
            url,
            enabled: true,
            ..Default::default()
        });
        self.save_config();
        self.log(LogLevel::Info, "subs", "подписка добавлена, загружаю серверы");
        self.refresh_subs(Some(id));
    }

    fn remove_subscription(&mut self, id: &str) {
        self.cfg.subscriptions.retain(|s| s.id != id);
        self.cfg
            .servers
            .retain(|s| s.subscription_id.as_deref() != Some(id));
        if let Some(selected) = &self.cfg.vpn.selected_server {
            if !self.cfg.servers.iter().any(|s| &s.id == selected) {
                self.cfg.vpn.selected_server = None;
            }
        }
        self.save_config();
        self.rebuild_servers();
        self.log(LogLevel::Info, "subs", "подписка удалена");
    }

    fn add_link(&mut self, link: &str) {
        let link = link.trim();
        match subscription::parse_link(link) {
            Ok(parsed) => {
                if self.cfg.servers.iter().any(|s| s.raw_link == link) {
                    self.log(LogLevel::Warn, "vpn", "этот сервер уже есть в списке");
                    return;
                }
                let id = crate::util::sha256_hex(link.as_bytes())[..16].to_string();
                self.cfg.servers.push(crate::core::config::ServerEntry {
                    id: id.clone(),
                    name: parsed.name.clone(),
                    protocol: parsed.protocol.as_str().to_string(),
                    host: parsed.host.clone(),
                    port: parsed.port,
                    raw_link: link.to_string(),
                    subscription_id: None,
                    added_at: crate::util::now_rfc3339(),
                });
                if self.cfg.vpn.selected_server.is_none() {
                    self.cfg.vpn.selected_server = Some(id);
                }
                self.save_config();
                self.rebuild_servers();
                self.log(
                    LogLevel::Info,
                    "vpn",
                    format!(
                        "сервер добавлен: {}",
                        crate::util::display_name(&parsed.name)
                    ),
                );
            }
            Err(err) => self.log(LogLevel::Error, "vpn", format!("не удалось разобрать ссылку: {err}")),
        }
    }

    fn remove_server(&mut self, id: &str) {
        self.cfg.servers.retain(|s| s.id != id);
        if self.cfg.vpn.selected_server.as_deref() == Some(id) {
            self.cfg.vpn.selected_server = None;
        }
        self.pings.remove(id);
        self.save_config();
        self.rebuild_servers();
        self.log(LogLevel::Info, "vpn", "сервер удалён");
    }

    fn refresh_subs(&mut self, only: Option<String>) {
        let subs: Vec<crate::core::config::Subscription> = self
            .cfg
            .subscriptions
            .iter()
            .filter(|s| s.enabled && only.as_ref().map(|id| &s.id == id).unwrap_or(true))
            .cloned()
            .collect();
        if subs.is_empty() {
            self.log(LogLevel::Warn, "subs", "нет включённых подписок");
            return;
        }
        if self.subs_busy {
            self.log(LogLevel::Info, "subs", "подписки уже обновляются");
            return;
        }
        let client = match reqwest::Client::builder()
            .user_agent("Blokirovka/0.1 (v2rayNG compatible)")
            .timeout(Duration::from_secs(25))
            .build()
        {
            Ok(c) => c,
            Err(err) => {
                self.log(LogLevel::Error, "subs", format!("HTTP-клиент: {err}"));
                return;
            }
        };
        self.subs_busy = true;
        let tx = self.subs_tx.clone();
        tokio::spawn(async move {
            let mut out = Vec::new();
            for sub in subs {
                let result = fetch_subscription(&client, &sub).await;
                out.push((sub.id.clone(), sub.name.clone(), result));
            }
            let _ = tx.send(out);
        });
    }

    /// Применяет скачанные подписки в тике: сеть уже отработала в фоне.
    fn poll_subs(&mut self) {
        let mut latest = None;
        while let Ok(batch) = self.subs_rx.try_recv() {
            latest = Some(batch);
        }
        let Some(batch) = latest else {
            return;
        };
        self.subs_busy = false;
        for (id, name, result) in batch {
            match result {
                Ok(fetched) => {
                    let count = fetched.servers.len();
                    if let Some(entry) = self.cfg.subscriptions.iter_mut().find(|s| s.id == id) {
                        entry.updated_at = Some(crate::util::now_rfc3339());
                        entry.upload = fetched.info.upload;
                        entry.download = fetched.info.download;
                        entry.total = fetched.info.total;
                        entry.expire_unix = fetched.info.expire_unix;
                        entry.last_error = None;
                        if entry.name.is_empty() {
                            entry.name = name.clone();
                        }
                    }
                    self.cfg
                        .servers
                        .retain(|s| s.subscription_id.as_deref() != Some(id.as_str()));
                    self.cfg.servers.extend(fetched.servers);
                    self.log(
                        LogLevel::Info,
                        "subs",
                        format!("«{name}»: серверов {count}"),
                    );
                }
                Err(err) => {
                    if let Some(entry) = self.cfg.subscriptions.iter_mut().find(|s| s.id == id) {
                        entry.last_error = Some(err.clone());
                    }
                    self.log(LogLevel::Error, "subs", format!("«{name}»: {err}"));
                }
            }
        }
        self.save_config();
        self.rebuild_servers();
        self.pings.clear();
        self.last_ping = None;
    }

    // ─────────────────────────────────────── игры и пробы

    fn poll_game(&mut self) {
        if self
            .last_game_poll
            .map(|t| t.elapsed() < Duration::from_secs(2))
            .unwrap_or(false)
        {
            return;
        }
        self.last_game_poll = Some(Instant::now());
        let info = winapi::foreground_info();
        let status = gamemode::evaluate(info.as_ref(), &self.cfg.auto.game_mode);
        if status.active != self.game.active {
            self.log(
                LogLevel::Info,
                "auto",
                if status.active {
                    format!("{} — пробы приостановлены", status.describe())
                } else {
                    "игровой режим завершён".into()
                },
            );
        }
        self.game = status;
    }

    /// Запускает замер пинга в фоне. Раньше список из 30 серверов опрашивался
    /// прямо в тике: до шести секунд ожидания, и кнопки в это время «не
    /// нажимались». Теперь тик только отдаёт задачу и читает готовый результат.
    fn maybe_ping(&mut self) {
        if self.ping_busy || self.servers.is_empty() || self.game.active {
            return;
        }
        // Под TUN любой TCP-коннект уходит в туннель, поэтому у всех серверов
        // получается одинаковое число — это не пинг сервера. Честнее показать
        // прочерк, чем врать.
        let tunnel = self.cfg.vpn.use_tun
            && self.cfg.vpn.mode != VpnMode::ProxyOnly
            && self.vpn.info.state == SubState::Running;
        if tunnel {
            if !self.pings.is_empty() {
                self.pings.clear();
            }
            return;
        }
        let due = self
            .last_ping
            .map(|t| t.elapsed() >= Duration::from_secs(90))
            .unwrap_or(true);
        if !due {
            return;
        }
        self.last_ping = Some(Instant::now());
        self.ping_busy = true;
        let list: Vec<(String, String, u16)> = self
            .servers
            .iter()
            .take(30)
            .map(|e| (e.id.clone(), e.parsed.host.clone(), e.parsed.port))
            .collect();
        let tx = self.ping_tx.clone();
        tokio::spawn(async move {
            let results = join_all(list.into_iter().map(|(id, host, port)| async move {
                (id, crate::core::probe::tcp_ping(&host, port, 3).await)
            }))
            .await;
            let _ = tx.send(results);
        });
    }

    fn poll_pings(&mut self) {
        while let Ok(results) = self.ping_rx.try_recv() {
            self.ping_busy = false;
            for (id, ping) in results {
                self.pings.insert(id, ping);
            }
            if self.cfg.vpn.auto_select_best {
                self.rebuild_servers();
            }
        }
    }

    fn maybe_probe(&mut self) {
        if self.probing || self.bench.lock().view.running || self.game.active {
            return;
        }
        let idle = !(self.cfg.auto.enabled
            || self.cfg.vpn.enabled_on_start
            || self.cfg.dpi.enabled_on_start
            || self.cfg.tg.enabled_on_start);
        let interval = if idle {
            120
        } else {
            self.cfg.auto.interval_secs.clamp(5, 600)
        };
        let due = self
            .last_probe
            .map(|t| t.elapsed() >= Duration::from_secs(interval))
            .unwrap_or(true);
        if due {
            if idle {
                // Всё выключено — достаточно понять, есть ли интернет.
                self.spawn_probe(targets::idle_check(), true);
                return;
            }
            // Критичные сервисы проверяем каждый круг — Auto должен узнавать
            // о блокировке SoundCloud/YouTube в течение полуминуты. Остальной
            // каталог обходим раз в 2 минуты, чтобы не тратить сеть зря.
            let full = self
                .last_full_probe
                .map(|t| t.elapsed() >= Duration::from_secs(120))
                .unwrap_or(true);
            if full {
                self.last_full_probe = Some(Instant::now());
                self.spawn_probe(targets::services(), true);
            } else {
                self.spawn_probe(targets::critical(), true);
            }
        }
    }

    fn probe_now(&mut self) {
        if self.probing {
            return;
        }
        self.log(LogLevel::Info, "probe", "проверка всех сервисов");
        self.spawn_probe(targets::services(), true);
        // Пинг серверов обновится на следующем тике.
        self.last_ping = None;
    }

    fn start_repair(&mut self) {
        if self.repair.is_some() {
            return;
        }
        self.log(
            LogLevel::Info,
            "net",
            "чиню интернет: выключаю VPN, Zapret и прокси Telegram",
        );
        self.auto_action = Some(("Чиню интернет…".into(), Instant::now()));
        // Auto выключаем: иначе он через 14 секунд включит Zapret обратно,
        // и сеть снова упадёт.
        self.cfg.auto.enabled = false;
        self.cfg.vpn.enabled_on_start = false;
        self.cfg.dpi.enabled_on_start = false;
        self.cfg.tg.enabled_on_start = false;
        self.vpn_key = None;
        self.save_config();
        self.repair = Some(RepairStep::StopAll);
    }

    async fn tick_repair(&mut self) {
        match self.repair.take() {
            Some(RepairStep::StopAll) => {
                self.stop_vpn().await;
                self.stop_dpi().await;
                self.stop_tg().await;
                crate::core::ai::flush_dns();
                crate::core::ai::reset_proxy();
                // Закреплённые IP ИИ-сервисов тоже могут устареть и мешать.
                if self.ai_pinned > 0 || self.cfg.dpi.ai_hosts {
                    self.ai_pinned = 0;
                    self.cfg.dpi.ai_hosts = false;
                    self.ai_desired = Some(false);
                    self.drive_ai();
                    self.save_config();
                }
                self.repair = Some(RepairStep::Wait(
                    Instant::now() + Duration::from_millis(1600),
                ));
                self.auto_action = Some((
                    "Всё выключено, проверяю доступ в сеть…".into(),
                    Instant::now(),
                ));
            }
            Some(RepairStep::Wait(at)) => {
                if Instant::now() < at {
                    self.repair = Some(RepairStep::Wait(at));
                    return;
                }
                self.last_probe = None;
                self.probe_now();
                self.repair_check = true;
                self.auto_action = Some(("Проверяю интернет после сброса…".into(), Instant::now()));
            }
            None => {}
        }
    }

    /// Предохранитель: если интернет пропал и мы сами что-то включили, через
    /// 20 секунд выключаем последнюю защиту. Лучше остаться без обхода, чем
    /// без сети; Auto потом сможет попробовать другой способ.
    async fn net_guard(&mut self) {
        if self.online {
            self.offline_since = None;
            self.net_guard_done = false;
            return;
        }
        let since = *self.offline_since.get_or_insert_with(Instant::now);
        if self.net_guard_done
            || self.repair.is_some()
            || self.repair_check
            || since.elapsed() < Duration::from_secs(20)
        {
            return;
        }
        let dpi = self.dpi.info.state.is_running();
        let vpn = self.vpn.info.state.is_running();
        let tg = self.tg.info.state.is_running();
        if !(dpi || vpn || tg) {
            return;
        }
        self.net_guard_done = true;
        let what = if dpi {
            self.dpi_blocked_for = Some(self.network.clone());
            self.cfg.dpi.enabled_on_start = false;
            self.stop_dpi().await;
            "обход DPI"
        } else if vpn {
            self.cfg.vpn.enabled_on_start = false;
            self.vpn_key = None;
            self.stop_vpn().await;
            "VPN"
        } else {
            self.cfg.tg.enabled_on_start = false;
            self.stop_tg().await;
            "прокси Telegram"
        };
        self.save_config();
        self.log(
            LogLevel::Warn,
            "net",
            format!("интернет пропал — выключил {what}, чтобы вернуть сеть"),
        );
        self.auto_action = Some((
            format!("Интернет пропал — выключил {what}. Сеть должна вернуться"),
            Instant::now(),
        ));
        self.offline_since = Some(Instant::now());
    }

    /// Пробы идут в отдельной задаче: движок не блокируется на таймаутах.
    fn spawn_probe(&mut self, services: Vec<targets::Service>, record: bool) {
        if self.probing {
            return;
        }
        self.probing = true;
        let prober = self.prober.clone();
        let tx = self.probe_tx.clone();
        let vpn_running = self.vpn.info.state.is_running();
        tokio::spawn(async move {
            let system = prober.probe_many(&services, ProbePath::System).await;
            let vpn = if vpn_running {
                let critical = targets::critical();
                let proxy = prober.probe_many(&critical, ProbePath::Proxy).await;
                let direct = prober.probe_many(&critical, ProbePath::Direct).await;
                Some(VpnPaths { proxy, direct })
            } else {
                None
            };
            let _ = tx.send(ProbeBatch {
                system,
                record,
                vpn,
            });
        });
    }

    fn drain_probes(&mut self) {
        let mut latest = None;
        while let Ok(batch) = self.probe_rx.try_recv() {
            latest = Some(batch);
        }
        let Some(batch) = latest else {
            return;
        };
        self.probing = false;
        if batch.system.is_empty() {
            return;
        }
        let was_online = self.online;
        self.online = batch.system.iter().any(|r| r.ok);
        self.cause = if self.online {
            None
        } else {
            Some(self.detect_cause(&batch.system))
        };
        if was_online && !self.online {
            let text = self.cause.map(|c| c.text()).unwrap_or("нет интернета");
            self.log(LogLevel::Warn, "net", &format!("пропал интернет: {text}"));
            // Если доступ пропал сразу после включения обхода DPI, виноват он:
            // выключаем и запоминаем сеть, чтобы Auto не повторял попытку.
            if self.dpi_native.is_some() || self.dpi.info.state.is_running() {
                self.dpi_blocked_for = Some(self.network.clone());
                self.cfg.dpi.enabled_on_start = false;
                self.save_config();
                self.auto_action = Some((
                    "Обход DPI ломал сеть — выключаю его".into(),
                    Instant::now(),
                ));
                self.log(
                    LogLevel::Warn,
                    "net",
                    "обход DPI нарушил доступ — выключаю, Auto больше не будет его включать на этой сети",
                );
            } else if self.vpn.info.state.is_running() && self.proxy_ok == Some(false) {
                self.cfg.vpn.enabled_on_start = false;
                self.vpn_key = None;
                self.save_config();
                self.auto_action = Some((
                    "VPN не пропускает трафик — выключаю".into(),
                    Instant::now(),
                ));
            }
            // Мягкое уведомление: показываем окно, чтобы человек увидел причину
            // и кнопку исправления. Фокус не отбираем насильно поверх игр.
            std::thread::spawn(|| {
                crate::platform::winapi::show_window_by_title("BLOKIROVKA");
            });
        }
        if self.repair_check {
            self.repair_check = false;
            self.auto_action = Some((
                if self.online {
                    "Интернет восстановлен. Auto выключен — включите его, когда нужно".into()
                } else {
                    let reason = self
                        .cause
                        .map(|c| c.text())
                        .unwrap_or("причина не определена");
                    format!(
                        "Интернет не вернулся: {reason}. Проверьте Wi-Fi, кабель или роутер"
                    )
                },
                Instant::now(),
            ));
        }
        let mut system = batch.system;
        // Telegram через TgWsProxy доступен, даже если прямой MTProto-DC
        // заблокирован: проверка DC идёт напрямую и иначе всегда покажет
        // «недоступно». Если прокси поднят — считаем сервис рабочим.
        if self.tg.info.state.is_running() {
            for result in &mut system {
                if result.service_id == "telegram" && !result.ok {
                    result.ok = true;
                    result.error = None;
                    result.latency_ms = 0;
                }
            }
        }
        if batch.record {
            self.health.record(&system);
        }
        self.last_system = system;
        if let Some(vpn) = batch.vpn {
            self.proxy_ok = Some(vpn.proxy.iter().any(|r| r.ok));
            self.last_proxy = vpn.proxy;
            let all_ok = !vpn.direct.is_empty() && vpn.direct.iter().all(|r| r.ok);
            self.last_direct = vpn.direct;
            if all_ok {
                self.direct_ok_streak = self.direct_ok_streak.saturating_add(1);
            } else {
                self.direct_ok_streak = 0;
            }
        } else {
            self.proxy_ok = None;
            self.last_proxy.clear();
            self.last_direct.clear();
            self.direct_ok_streak = 0;
        }
        self.last_probe = Some(Instant::now());
    }

    fn detect_cause(&self, results: &[ProbeResult]) -> NetCause {
        if self.network == "link-local" || self.network == "unknown" {
            return NetCause::Cable;
        }
        if self.warp_connected && self.warp_proxy.is_none() {
            return NetCause::Warp;
        }
        if self.vpn.info.state.is_running() && self.proxy_ok == Some(false) {
            return NetCause::Vpn;
        }
        let dns = results.iter().all(|r| {
            r.error
                .as_deref()
                .map(|e| {
                    let e = e.to_lowercase();
                    e.contains("dns") || e.contains("resolve") || e.contains("имя")
                })
                .unwrap_or(false)
        });
        if dns {
            return NetCause::Dns;
        }
        NetCause::Unknown
    }

    // ─────────────────────────────────────── Auto

    async fn auto_decide(&mut self) {
        // Пока WARP работает туннелем, Auto спит: он уже даёт туннель, а его
        // фильтры ломают и VPN, и обход DPI. Вмешиваться в чужой туннель
        // нельзя. WARP-прокси — другое дело: он маршруты не забирает.
        if !self.cfg.auto.enabled
            || (self.warp_connected && self.warp_proxy.is_none())
            || self.game.active
            || self.bench.lock().view.running
        {
            return;
        }
        if self.last_system.is_empty() || self.last_probe.is_none() {
            return;
        }
        if self
            .cooldown_until
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return;
        }

        // Критический сервис реагирует уже на первую неудачу (Degraded),
        // остальные — после двух подряд. Так SoundCloud/YouTube не ждут
        // лишние полминуты, но случайный сбой второстепенного сайта не
        // переключает весь трафик.
        let failing: Vec<targets::Service> = targets::services()
            .into_iter()
            .filter(|s| match self.health.level(s.id) {
                HealthLevel::Down => true,
                HealthLevel::Degraded => s.critical,
                _ => false,
            })
            .collect();

        if failing.is_empty() {
            // Проба снова зелёная — счётчик аварийных смен профиля обнуляем:
            // следующий сбой снова получит полный круг.
            self.dpi_recovery_streak = 0;
            self.dpi_recovery_at = None;
            // Прямой путь снова работает — можно убрать авто-VPN.
            if self.auto_vpn_active
                && self.vpn.info.state.is_running()
                && self.direct_ok_streak >= 3
                && self.cfg.vpn.mode != VpnMode::Full
                && !self.cfg.vpn.full_tunnel
            {
                self.log(
                    LogLevel::Info,
                    "auto",
                    "прямой путь снова работает — выключаю VPN",
                );
                self.auto_action = Some(("Auto: VPN больше не нужен".into(), Instant::now()));
                self.auto_vpn_active = false;
                self.vpn_key = None;
                self.cfg.vpn.enabled_on_start = false;
                self.cfg.auto.enabled = true;
                self.save_config();
                self.direct_ok_streak = 0;
                self.cooldown_until = Some(Instant::now() + Duration::from_secs(10));
            }
            return;
        }

        let failing_domains: Vec<String> = failing
            .iter()
            .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
            .collect();
        let names = failing
            .iter()
            .map(|s| s.title)
            .collect::<Vec<_>>()
            .join(", ");

        // Telegram блокируют на уровне MTProto, и Zapret тут часто бессилен:
        // лучший путь — локальный TgWsProxy. Включаем его раньше VPN и раньше
        // Zapret, потому что он не требует прав администратора.
        if failing.iter().any(|s| s.id == "telegram") && !self.cfg.tg.enabled_on_start {
            self.log(
                LogLevel::Info,
                "auto",
                "Telegram не открывается — включаю встроенный TgWsProxy",
            );
            self.auto_action = Some((
                "Auto: включаю встроенный прокси для Telegram".into(),
                Instant::now(),
            ));
            self.want_tg_set(true);
            self.cooldown_until = Some(Instant::now() + Duration::from_secs(16));
            self.last_probe = None;
            return;
        }

        // 1. Пробуем Zapret. Без прав администратора драйвер WinDivert не
        // поднимется, поэтому проверяем только права.
        if !self.cfg.dpi.enabled_on_start
            && self.admin
            && self.dpi_blocked_for.as_deref() != Some(self.network.as_str())
        {
            self.log(
                LogLevel::Info,
                "auto",
                format!("{names}: включаю Zapret"),
            );
            self.auto_action = Some((format!("Auto: включаю Zapret · {names}"), Instant::now()));
            self.cfg.dpi.enabled_on_start = true;
            self.save_config();
            self.cooldown_until = Some(Instant::now() + Duration::from_secs(14));
            self.last_probe = None;
            return;
        }

        // 2. Если Zapret уже включён, но не помогает — не запускаем полный
        // перебор профилей автоматически. Полный подбор на несколько секунд
        // снимает обход, и это выглядит как «Zapret сам выключился».
        // Вместо этого ensure_dpi сам меняет профиль после падений движка,
        // а полный подбор доступен кнопкой «Подобрать профиль».

        // 3. Эскалация в VPN. Но если Zapret уже поднят — сначала ждём пробу,
        // снятую после его запуска: иначе Auto уйдёт в VPN по устаревшей
        // неудаче, не дав обходу DPI шанса сработать.
        if self.cfg.dpi.enabled_on_start
            && matches!(
                self.dpi.info.state,
                SubState::Running | SubState::Starting
            )
        {
            let started = self.dpi_started_at.unwrap_or_else(Instant::now);
            let fresh = self.last_probe.map(|t| t >= started).unwrap_or(false);
            if !fresh || started.elapsed() < Duration::from_secs(20) {
                return;
            }
        }
        // 3. Обход уже работает, но трафик не идёт: меняем профиль сразу,
        // не дожидаясь, пока это заметит человек. Раньше в такой ситуации
        // приложение просто ждало и выглядело «включённым без интернета».
        if self.cfg.dpi.enabled_on_start
            && self.dpi.info.state == SubState::Running
            && self.try_dpi_recovery(&names)
        {
            return;
        }
        if self.cfg.auto.escalate_to_vpn && !self.cfg.vpn.enabled_on_start {
            if self.servers.is_empty() {
                if !self.warned_no_server {
                    self.warned_no_server = true;
                    let why = if self.admin {
                        "Zapret не помог"
                    } else {
                        "нет прав администратора для Zapret"
                    };
                    self.log(
                        LogLevel::Error,
                        "auto",
                        format!("{names}: {why}, а VPN-серверов нет — добавьте подписку"),
                    );
                    self.auto_action = Some(("Auto: нужен VPN-сервер".into(), Instant::now()));
                }
                return;
            }
            self.log(
                LogLevel::Info,
                "auto",
                format!("{names}: направляю через VPN"),
            );
            self.auto_action = Some((format!("Auto: VPN для {names}"), Instant::now()));
            // Обход DPI эти домены уже не взял: убираем их из его hostlist,
            // иначе один и тот же поток обрабатывают и TUN, и WinDivert —
            // именно от этого разваливался голос Discord.
            if self.cfg.dpi.enabled_on_start {
                for domain in &failing_domains {
                    if !self.cfg.dpi.hostlist_exclude.contains(domain) {
                        self.cfg.dpi.hostlist_exclude.push(domain.clone());
                    }
                }
            }
            self.learned.add_vpn_domains(&self.network, &failing_domains);
            self.learned_dirty = true;
            for d in failing_domains {
                if !self.cfg.vpn.split_domains.contains(&d) {
                    self.cfg.vpn.split_domains.push(d);
                }
            }
            self.cfg.vpn.enabled_on_start = true;
            self.auto_vpn_active = true;
            self.vpn_key = None;
            self.save_config();
            self.cooldown_until = Some(Instant::now() + Duration::from_secs(14));
            self.last_probe = None;
        }
    }

    fn want_vpn(&self) -> bool {
        self.cfg.vpn.enabled_on_start
    }

    // ─────────────────────────────────────── DPI

    async fn ensure_dpi(&mut self) {
        if self.bench.lock().view.running {
            return;
        }
        if !self.cfg.dpi.enabled_on_start {
            self.dpi_fail_streak = 0;
            if self.dpi_native.is_some() || self.dpi.info.state != SubState::Off {
                self.stop_dpi().await;
            }
            return;
        }
        // Отложенная проверка запуска: не спим в тике, а на следующем
        // круге смотрим, удержался ли движок.
        if let Some(at) = self.dpi_verify_at {
            if Instant::now() < at {
                return;
            }
            self.dpi_verify_at = None;
            let alive = self
                .dpi_native
                .as_ref()
                .map(|h| !h.is_finished())
                .unwrap_or(false);
            let name = self
                .dpi_strategy
                .as_deref()
                .and_then(dpi_native::profile)
                .map(|p| p.name)
                .unwrap_or("выбранный профиль");
            if alive {
                self.dpi_started_at = Some(Instant::now());
                self.dpi_fail_streak = 0;
                self.dpi_rotations = 0;
                self.dpi_recovery_streak = 0;
                self.dpi_recovery_at = None;
                self.dpi.set(SubState::Running, format!("профиль {name}"));
                self.log(
                    LogLevel::Info,
                    "zapret",
                    format!("включён встроенный обход · {name}"),
                );
            } else {
                let err = self
                    .dpi_native
                    .as_ref()
                    .and_then(|h| h.error())
                    .unwrap_or_else(|| "движок не удержался".to_string());
                if let Some(handle) = self.dpi_native.take() {
                    handle.stop();
                }
                self.dpi_key = None;
                self.dpi.set(SubState::Error, err.clone());
                let delay = self.dpi_backoff();
                self.log(
                    LogLevel::Warn,
                    "zapret",
                    format!(
                        "встроенный обход не удержался (попытка {}): {err} · следующая через {} с",
                        self.dpi_fail_streak,
                        delay.as_secs()
                    ),
                );
                self.dpi.retry_at = Some(Instant::now() + delay);
                if self.cfg.dpi.auto_strategy {
                    self.rotate_strategy(Duration::from_secs(4));
                }
            }
            return;
        }
        // Ключ профиля и домены считаем до проверки: если пользователь сменил
        // профиль или список, работающий движок нужно перезапустить.
        let strategy = self.choose_strategy();
        let domains = self.dpi_domains();
        let key = format!("{}|{}", strategy.id, domains.join("\u{1}"));
        let alive = self
            .dpi_native
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false);
        if self.dpi.info.state == SubState::Running
            && alive
            && self.dpi_key.as_deref() == Some(key.as_str())
        {
            return;
        }
        // Движок мог умереть уже после успешного старта (драйвер, паника).
        // Раньше состояние оставалось «работает», а трафик шёл без обхода:
        // именно так Discord «подключается и отваливается».
        if self.dpi.info.state == SubState::Running && !alive {
            let err = self.dpi_native.take().map(|handle| {
                let err = handle.error();
                handle.stop();
                err
            });
            let delay = self.dpi_backoff();
            self.dpi_key = None;
            self.dpi.set(SubState::Error, "движок остановился");
            self.dpi.retry_at = Some(Instant::now() + delay);
            self.log(
                LogLevel::Warn,
                "zapret",
                format!(
                    "встроенный обход остановился: {} · перезапуск через {} с",
                    err.flatten()
                        .unwrap_or_else(|| "поток движка завершился".into()),
                    delay.as_secs()
                ),
            );
            if self.cfg.dpi.auto_strategy {
                self.rotate_strategy(Duration::from_secs(5));
            }
            return;
        }
        if self
            .dpi
            .retry_at
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return;
        }
        if !self.admin {
            self.dpi.set(SubState::Error, "нужны права администратора");
            self.dpi.retry_at = Some(Instant::now() + Duration::from_secs(20));
            return;
        }

        // Движок живёт в нашем процессе, поэтому «установки» больше нет:
        // есть только выбор профиля и домены, по которым он работает.
        if self.dpi_native.is_some() {
            self.stop_dpi().await;
        }

        self.dpi.set(SubState::Starting, format!("профиль {}", strategy.name));
        match dpi_native::start(strategy.id, &domains) {
            Ok(handle) => {
                self.dpi_native = Some(handle);
                self.dpi_key = Some(key);
                self.dpi_strategy = Some(strategy.id.to_string());
                // Драйвер WinDivert поднимается за доли секунды; проверяем
                // «жив ли» на следующих тиках, не блокируя обработку команд.
                self.dpi_verify_at = Some(Instant::now() + Duration::from_millis(900));
            }
            Err(err) => {
                self.dpi_key = None;
                self.dpi.set(SubState::Error, err.clone());
                let delay = self.dpi_backoff();
                self.log(
                    LogLevel::Warn,
                    "zapret",
                    format!(
                        "встроенный обход не запустился: {err} · следующая попытка через {} с",
                        delay.as_secs()
                    ),
                );
                self.dpi.retry_at = Some(Instant::now() + delay);
                if self.cfg.dpi.auto_strategy {
                    self.rotate_strategy(Duration::from_secs(4));
                }
            }
        }
    }

    /// Следующий профиль по кругу. Возвращает true, если профиль сменился.
    /// `delay` — пауза перед перезапуском: при падении движка ждём дольше,
    /// при жалобе на трафик перезапускаем сразу.
    fn rotate_strategy(&mut self, delay: Duration) -> bool {
        let current = self
            .cfg
            .dpi
            .strategy
            .clone()
            .or_else(|| self.dpi_strategy.clone());
        let pos = current
            .as_deref()
            .and_then(|id| dpi_native::PROFILES.iter().position(|p| p.id == id));
        let next = match pos {
            Some(i) if dpi_native::PROFILES.len() > 1 => {
                &dpi_native::PROFILES[(i + 1) % dpi_native::PROFILES.len()]
            }
            _ => &dpi_native::PROFILES[0],
        };
        if current.as_deref() == Some(next.id) {
            return false;
        }
        self.dpi_rotations = self.dpi_rotations.saturating_add(1);
        self.cfg.dpi.strategy = Some(next.id.to_string());
        self.dpi_key = None;
        self.dpi.retry_at = Some(Instant::now() + delay);
        self.learned_mut_best(next.id);
        self.save_config();
        self.log(
            LogLevel::Warn,
            "zapret",
            format!(
                "профиль «{}» не подошёл — пробую «{}» ({}/{})",
                current
                    .as_deref()
                    .and_then(dpi_native::profile)
                    .map(|p| p.name)
                    .unwrap_or("текущий"),
                next.name,
                self.dpi_rotations,
                dpi_native::PROFILES.len()
            ),
        );
        true
    }

    /// Трафик не идёт, хотя обход запущен: сразу меняем профиль, не дожидаясь
    /// падения движка. Пауза между сменами нужна, чтобы новая проба успела
    /// пройти: иначе мы крутили бы профили быстрее, чем видим результат.
    fn try_dpi_recovery(&mut self, names: &str) -> bool {
        if !self.admin || self.bench.lock().view.running {
            return false;
        }
        // Профиль, выбранный вручную, не трогаем: человек знает лучше.
        if !self.cfg.dpi.auto_strategy {
            return false;
        }
        let Some(started) = self.dpi_started_at else {
            return false;
        };
        // Даём обходу шанс: драйвер поднимается не мгновенно, а первая проба
        // после старта и так снимается позже.
        if started.elapsed() < Duration::from_secs(15) {
            return false;
        }
        if self
            .dpi_recovery_at
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return false;
        }
        // Перебрали все профили — дальше только VPN (Auto решит сам).
        if self.dpi_recovery_streak as usize >= dpi_native::PROFILES.len() {
            return false;
        }
        // Реагируем только на пробу, снятую после запуска обхода.
        if self.last_probe.map(|t| t < started).unwrap_or(true) {
            return false;
        }
        if !self.rotate_strategy(Duration::from_secs(0)) {
            return false;
        }
        self.dpi_recovery_streak = self.dpi_recovery_streak.saturating_add(1);
        self.dpi_recovery_at = Some(Instant::now() + Duration::from_secs(45));
        // Auto не должен в это же время эскалировать в VPN: сначала смотрим,
        // помог ли новый профиль.
        self.cooldown_until = Some(Instant::now() + Duration::from_secs(20));
        self.last_probe = None;
        let next = self
            .cfg
            .dpi
            .strategy
            .as_deref()
            .and_then(dpi_native::profile)
            .map(|p| p.name)
            .unwrap_or("следующий профиль");
        self.log(
            LogLevel::Warn,
            "zapret",
            format!(
                "{names}: обход не помогает — сразу переключаю на «{next}» ({}/{})",
                self.dpi_recovery_streak,
                dpi_native::PROFILES.len()
            ),
        );
        true
    }

    fn learned_mut_best(&mut self, id: &str) {
        let net = self.learned.network_mut(&self.network);
        net.best_strategy = Some(id.to_string());
        self.learned_dirty = true;
    }

    /// Задержка перед следующей попыткой: 15 с → 60 с → 5 мин.
    fn dpi_backoff(&mut self) -> Duration {
        self.dpi_fail_streak = self.dpi_fail_streak.saturating_add(1);
        match self.dpi_fail_streak {
            0..=2 => Duration::from_secs(15),
            3..=5 => Duration::from_secs(60),
            _ => Duration::from_secs(300),
        }
    }

    fn choose_strategy(&self) -> dpi_native::ProfileInfo {
        if let Some(id) = self.cfg.dpi.strategy.as_deref() {
            if let Some(profile) = dpi_native::profile(id) {
                return profile;
            }
        }
        if let Some(id) = self
            .learned
            .network(&self.network)
            .and_then(|n| n.best_strategy.clone())
        {
            if let Some(profile) = dpi_native::profile(&id) {
                return profile;
            }
        }
        dpi_native::profile(dpi_native::default_profile_id()).expect("профиль по умолчанию")
    }

    /// Домены проблемных сервисов: маршрут по умолчанию для раздельного режима.
    fn default_split_domains() -> Vec<String> {
        targets::services()
            .iter()
            .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
            .filter(|d| d.parse::<std::net::IpAddr>().is_err())
            .collect()
    }

    /// Домены, для которых работает обход: каталог сервисов, свои списки и
    /// выученные маршруты VPN.
    /// Запускает одну операцию с hosts; если предыдущая ещё идёт, желаемое
    /// состояние запоминается и применится сразу после её завершения.
    fn drive_ai(&mut self) {
        if self.ai_busy {
            return;
        }
        let Some(enabled) = self.ai_desired.take() else {
            return;
        };
        if !self.admin {
            self.ai_error = Some("нужны права администратора".into());
            return;
        }
        self.ai_busy = true;
        self.ai_error = None;
        let tx = self.ai_tx.clone();
        tokio::spawn(async move {
            let result = if enabled {
                match crate::core::ai::refresh().await {
                    Ok(n) => AiResult::Pinned(n),
                    Err(err) => AiResult::Error(err),
                }
            } else {
                match crate::core::ai::clear().await {
                    Ok(_) => AiResult::Cleared,
                    Err(err) => AiResult::Error(err),
                }
            };
            let _ = tx.send(result);
        });
    }

    fn poll_ai(&mut self) {
        while let Ok(result) = self.ai_rx.try_recv() {
            self.ai_busy = false;
            match result {
                AiResult::Pinned(n) => {
                    self.ai_pinned = n;
                    self.ai_error = None;
                    self.ai_updated = Some(crate::util::now_rfc3339());
                    self.log(
                        LogLevel::Info,
                        "ai",
                        format!("hosts: закреплено {} ИИ-доменов", n),
                    );
                }
                AiResult::Cleared => {
                    self.ai_pinned = 0;
                    self.ai_error = None;
                    self.ai_updated = Some(crate::util::now_rfc3339());
                    self.log(LogLevel::Info, "ai", "hosts: блок ИИ-сервисов удалён");
                }
                AiResult::Error(err) => {
                    self.ai_error = Some(err.clone());
                    self.log(LogLevel::Warn, "ai", format!("hosts: {err}"));
                }
            }
        }
        self.drive_ai();
    }

    fn dpi_domains(&self) -> Vec<String> {
        let learned: &[String] = self
            .learned
            .network(&self.network)
            .map(|net| net.vpn_domains.as_slice())
            .unwrap_or(&[]);
        collect_dpi_domains(
            self.cfg.dpi.ai_bypass,
            &self.cfg.dpi.hostlist_extra,
            &self.cfg.dpi.hostlist_exclude,
            learned,
        )
    }

    /// Домены, которые сейчас держит Zapret. В раздельном VPN их отдавать
    /// нельзя: один и тот же поток обрабатывают TUN и WinDivert, и голос
    /// Discord «подключается и отваливается». Исключение — домены, которые
    /// Auto уже отправил в VPN: значит, обход именно там не справился.
    fn dpi_owned_domains(&self) -> Vec<String> {
        if !(self.cfg.dpi.enabled_on_start
            && matches!(
                self.dpi.info.state,
                SubState::Running | SubState::Starting
            ))
        {
            return Vec::new();
        }
        let learned: &[String] = self
            .learned
            .network(&self.network)
            .map(|net| net.vpn_domains.as_slice())
            .unwrap_or(&[]);
        targets::services()
            .iter()
            .flat_map(|s| s.domains.iter())
            .filter(|d| d.parse::<std::net::IpAddr>().is_err())
            .filter(|d| !learned.iter().any(|known| known == *d))
            .map(|d| d.to_string())
            .collect()
    }

    async fn stop_dpi(&mut self) {
        self.dpi.set(SubState::Stopping, "остановка");
        if let Some(handle) = self.dpi_native.take() {
            // Поток блокируется в recv(): будим пакетом и ждём не дольше 4 с.
            let _ = tokio::task::spawn_blocking(move || handle.stop()).await;
        }
        self.dpi_key = None;
        self.dpi_strategy = None;
        self.dpi_started_at = None;
        self.dpi_verify_at = None;
        self.dpi.set(SubState::Off, "выключено");
    }

    // ─────────────────────────────────────── VPN

    async fn ensure_vpn(&mut self) {
        if !self.cfg.vpn.enabled_on_start {
            if self.vpn.child.is_some()
                || self.vpn_native.is_some()
                || self.vpn.info.state != SubState::Off
            {
                self.stop_vpn().await;
            }
            return;
        }
        // Завершение запуска sing-box на следующем тике: раньше здесь была
        // пауза 1,1 с, из-за которой команды ждали в очереди.
        if let Some(at) = self.vpn_verify_at {
            if Instant::now() < at {
                return;
            }
            self.vpn_verify_at = None;
            let pending = self.vpn_pending.take();
            self.vpn.check_alive();
            if self.vpn.child.is_some() {
                if let Some((key, name, mode, tunnel, local_port)) = pending {
                    self.vpn_key = Some(key);
                    self.vpn_engine = Some("sing-box".to_string());
                    self.vpn.set(SubState::Running, format!("{mode} · {name}"));
                    self.log(
                        LogLevel::Info,
                        "vpn",
                        format!("sing-box запущен · {name} · {mode}"),
                    );
                    if !tunnel {
                        match crate::platform::sysproxy::apply(local_port) {
                            Ok(()) => {
                                self.sysproxy_on = true;
                                self.log(
                                    LogLevel::Info,
                                    "vpn",
                                    format!("системный прокси включён: 127.0.0.1:{local_port}"),
                                )
                            }
                            Err(err) => {
                                self.log(LogLevel::Warn, "vpn", format!("прокси: {err}"))
                            }
                        }
                    }
                    self.direct_ok_streak = 0;
                }
            } else {
                let err = self.last_child_error("sing-box");
                self.log(LogLevel::Error, "vpn", format!("sing-box завершился: {err}"));
                self.vpn.set(SubState::Error, err);
                self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(15));
            }
            return;
        }
        // WARP в режиме туннеля и наш TUN одновременно жить не могут: WARP
        // ставит фильтры WFP и блокирует исходящие сокеты sing-box
        // (WSAEACCES), поэтому «VPN работает» было бы ложью. WARP сами не
        // выключаем — приостанавливаем VPN и предлагаем это сделать человеку.
        // А вот WARP-прокси (WarpProxy on port N) просто слушает порт и нашим
        // маршрутам не мешает — из-за него VPN ставить на паузу нельзя.
        if self.warp_connected && self.warp_proxy.is_none() {
            if self.vpn.child.is_some() || self.vpn_native.is_some() {
                self.stop_vpn().await;
                self.log(
                    LogLevel::Info,
                    "vpn",
                    "WARP забрал маршруты — VPN приостановлен",
                );
            }
            self.vpn.set(
                SubState::Paused,
                "WARP включён — VPN приостановлен, чтобы не конфликтовали маршруты",
            );
            self.proxy_ok = None;
            self.last_proxy.clear();
            return;
        }
        // Раннего выхода по `Running` нет: ключ ниже сравнивает движок,
        // сервер, порты и маршруты. Смена сервера или режима перезапускает
        // VPN, а неизменённая конфигурация возвращается по совпадению ключа.
        if self
            .vpn
            .retry_at
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return;
        }
        let Some(entry) = self.effective_server() else {
            let detail = if self.cfg.servers.is_empty() {
                "нет серверов — добавьте подписку или ссылку"
            } else {
                "в подписке только заглушки — обновите её"
            };
            self.vpn.set(SubState::Error, detail);
            self.log(LogLevel::Warn, "vpn", detail);
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(30));
            return;
        };
        let server_id = entry.id.clone();
        let outbound = entry.parsed.outbound.clone();
        // Имя уходит только в статус и журнал, поэтому сразу чистим эмодзи:
        // в Inter флагов нет, и вместо них рисовались бы чужие глифы.
        let server_name = crate::util::display_name(&entry.parsed.name);

        let mut params = singbox::ConfigParams::from_config(&self.cfg, Some(outbound.clone()));
        // Раздельный режим без явного списка доменов: ведём через VPN все
        // проблемные сервисы, иначе «включённый VPN» не влияет ни на что.
        if !params.full_tunnel && params.split_domains.is_empty() {
            params.split_domains = Self::default_split_domains();
        }
        // Обход ИИ: в раздельном режиме ИИ-домены идут и через VPN. Это
        // запасной путь, когда DPI-обход не помогает (ChatGPT, Gemini).
        if self.cfg.dpi.ai_bypass && !params.full_tunnel {
            for domain in crate::core::ai::domains() {
                if !params.split_domains.contains(&domain) {
                    params.split_domains.push(domain);
                }
            }
        }
        // Пока Zapret работает, VPN не должен забирать те же домены: двойная
        // обработка (TUN + WinDivert) ломает TLS и голосовые UDP-потоки.
        if !params.full_tunnel {
            let owned = self.dpi_owned_domains();
            if !owned.is_empty() {
                params
                    .split_domains
                    .retain(|domain| !owned.iter().any(|own| own == domain));
            }
        }
        if !self.admin {
            params.tunnel = false;
            params.full_tunnel = false;
            params.route_local_proxy = true;
        }

        // Своё ядро умеет только локальный прокси: если нужен TUN —
        // остаётся sing-box. Проверяем протокол до запуска внешнего процесса.
        let native_protocol = if self.cfg.vpn.native_core && !params.tunnel {
            vpn_native::protocol_of(&outbound)
        } else {
            None
        };

        let mut split = params.split_domains.clone();
        split.sort();
        let key_body = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            server_id,
            split.join(","),
            params.local_port,
            params.direct_port,
            params.proxy_port,
            params.tunnel,
            params.full_tunnel
        );
        // Ключ помнит движок: после отката Rust → sing-box сравнивать нужно
        // именно фактический движок, иначе каждый тик снова пробуем Rust.
        let rust_key = format!("rust|{key_body}");
        let singbox_key = format!("sing-box|{key_body}");

        let alive = self.vpn.child.is_some()
            || self
                .vpn_native
                .as_ref()
                .map(|proxy| !proxy.is_finished())
                .unwrap_or(false);
        if alive
            && self
                .vpn_key
                .as_deref()
                .map(|k| k == rust_key || k == singbox_key)
                .unwrap_or(false)
        {
            return;
        }

        if let Some(protocol) = native_protocol {
            if self.vpn.child.is_some() || self.vpn_native.is_some() {
                self.stop_vpn().await;
            }
            self.vpn.set(SubState::Starting, "запуск Rust-ядра");
            match vpn_native::start_on(outbound, &[params.local_port, params.proxy_port]).await {
                Ok(proxy) => {
                    let port = proxy.port();
                    self.vpn_native = Some(proxy);
                    self.vpn_key = Some(rust_key.clone());
                    self.vpn_engine = Some(format!("Rust · {protocol}"));
                    self.vpn.set(
                        SubState::Running,
                        format!("локальный прокси :{port} · {server_name}"),
                    );
                    self.log(
                        LogLevel::Info,
                        "vpn",
                        format!("Rust-ядро: {protocol} · {server_name} · SOCKS5 :{port}"),
                    );
                    // Без прав администратора TUN нет: без системного прокси
                    // браузер не узнает про локальный порт и VPN будет «немым».
                    match crate::platform::sysproxy::apply(port) {
                        Ok(()) => {
                            self.sysproxy_on = true;
                            self.log(
                                LogLevel::Info,
                                "vpn",
                                format!("системный прокси включён: 127.0.0.1:{port}"),
                            )
                        }
                        Err(err) => self.log(LogLevel::Warn, "vpn", format!("прокси: {err}")),
                    }
                    self.direct_ok_streak = 0;
                    return;
                }
                Err(err) => {
                    // Порт занят или протокол всё же не наш — честно
                    // откатываемся на sing-box, а не оставляем VPN мёртвым.
                    self.log(
                        LogLevel::Warn,
                        "vpn",
                        format!("Rust-ядро не поднялось ({err:#}) — пробую sing-box"),
                    );
                }
            }
        }

        let Some(install) = singbox::resolve(
            self.cfg.components.singbox_path.as_deref(),
            &self.paths.singbox_dir(),
        ) else {
            // VPN включён, а ядра нет — ставим автоматически.
            self.vpn.set(SubState::NotInstalled, "sing-box скачивается…");
            self.ensure_component(download::Component::SingBox);
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(30));
            return;
        };
        if params.tunnel && install.wintun.is_none() {
            self.log(
                LogLevel::Warn,
                "vpn",
                "wintun.dll не найден — TUN недоступен, работаю как локальный прокси",
            );
            params.tunnel = false;
            params.route_local_proxy = true;
        }
        let config = singbox::build_config(&params);
        let dir = self.paths.runtime.join("singbox");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.vpn.set(SubState::Error, format!("каталог: {err}"));
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(10));
            return;
        }
        let config_path = dir.join("config.json");
        if let Err(err) = singbox::write_config(&config_path, &config) {
            self.vpn.set(SubState::Error, format!("config: {err}"));
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(10));
            return;
        }

        self.vpn.set(SubState::Starting, "проверка конфигурации");
        if let Err(err) = singbox::validate(&install.exe, &config_path).await {
            self.log(LogLevel::Error, "vpn", format!("sing-box отверг конфиг: {err}"));
            self.vpn.set(SubState::Error, err);
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(20));
            return;
        }
        if self.vpn.child.is_some() || self.vpn_native.is_some() {
            self.stop_vpn().await;
        }

        let spec = process::SpawnSpec::new("sing-box", install.exe.clone(), install.root.clone())
            .args([
                "run".to_string(),
                "-c".to_string(),
                config_path.to_string_lossy().into_owned(),
            ]);
        match process::spawn(spec, self.job.as_ref(), &self.line_tx) {
            Ok(child) => {
                self.vpn.child = Some(child);
                let mode = if params.tunnel {
                    if params.full_tunnel {
                        "полный туннель"
                    } else {
                        "раздельный туннель"
                    }
                } else {
                    "локальный прокси (без прав администратора)"
                };
                // Не спим 1,1 с в тике: завершаем запуск на следующем круге.
                self.vpn_pending = Some((
                    singbox_key.clone(),
                    server_name.clone(),
                    mode.to_string(),
                    params.tunnel,
                    params.local_port,
                ));
                self.vpn_verify_at = Some(Instant::now() + Duration::from_millis(1100));
            }
            Err(err) => {
                self.log(LogLevel::Error, "vpn", format!("не удалось запустить sing-box: {err}"));
                self.vpn.set(SubState::Error, err.to_string());
                self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(10));
            }
        }
    }

    async fn stop_vpn(&mut self) {
        self.vpn.set(SubState::Stopping, "остановка");
        if let Some(mut child) = self.vpn.child.take() {
            child.stop().await;
        }
        if let Some(proxy) = self.vpn_native.take() {
            proxy.stop();
        }
        self.vpn_key = None;
        self.vpn_engine = None;
        self.vpn_verify_at = None;
        self.vpn_pending = None;
        self.vpn.set(SubState::Off, "выключено");
        // Без TUN браузер ходит через системный прокси — снимаем его, иначе
        // после остановки VPN интернет останется «мёртвым».
        crate::platform::sysproxy::clear();
        self.sysproxy_on = false;
        self.proxy_ok = None;
        self.last_proxy.clear();
        self.last_direct.clear();
        self.direct_ok_streak = 0;
    }

    // ─────────────────────────────────────── Telegram

    async fn ensure_tg(&mut self) {
        if !self.cfg.tg.enabled_on_start {
            if self.tg_native.is_some() || self.tg.info.state != SubState::Off {
                self.stop_tg().await;
            }
            return;
        }
        // Отложенная проверка: слушает ли порт. Раньше здесь был цикл со
        // сном до 4 с прямо в тике.
        if let Some(deadline) = self.tg_verify_deadline {
            let alive = self
                .tg_native
                .as_ref()
                .map(|h| !h.is_finished())
                .unwrap_or(false);
            let listening = alive
                && tgws::port_alive(&self.cfg.tg.host, self.cfg.tg.port).await;
            if listening {
                self.tg_verify_deadline = None;
                self.tg.set(
                    SubState::Running,
                    format!("{}:{}", self.cfg.tg.host, self.cfg.tg.port),
                );
                self.log(
                    LogLevel::Info,
                    "tgws",
                    format!("встроенный прокси Telegram слушает {}", self.cfg.tg.port),
                );
                return;
            }
            if !alive || Instant::now() >= deadline {
                self.tg_verify_deadline = None;
                let err = self
                    .tg_native
                    .as_ref()
                    .and_then(|h| h.error())
                    .unwrap_or_else(|| {
                        "не слушает порт — проверьте хост, порт и секрет".to_string()
                    });
                if let Some(handle) = self.tg_native.take() {
                    handle.stop().await;
                }
                self.tg_key = None;
                self.tg.set(SubState::Error, err);
                self.tg.retry_at = Some(Instant::now() + Duration::from_secs(20));
            }
            return;
        }
        if self.tg.info.state == SubState::Running {
            return;
        }
        if self
            .tg
            .retry_at
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return;
        }
        let key = format!(
            "{}|{}|{}|{:?}|{}|{}|{}|{}|{}|{}",
            self.cfg.tg.host,
            self.cfg.tg.port,
            self.cfg.tg.secret,
            self.cfg.tg.worker_domain,
            self.cfg.tg.use_cfproxy,
            self.cfg.tg.use_h2,
            self.cfg.tg.no_secure,
            self.cfg.tg.force_test_dc,
            self.cfg.tg.buffer_kb,
            self.cfg.tg.pool_size
        );
        if self.tg_key.as_deref() == Some(key.as_str()) && self.tg_native.is_some() {
            return;
        }
        if self.tg_native.is_some() {
            self.stop_tg().await;
        }
        self.tg.set(SubState::Starting, "запуск встроенного прокси");
        match tgws_native::start(&self.cfg.tg) {
            Ok(handle) => {
                self.tg_native = Some(handle);
                self.tg_key = Some(key);
                // Порт занимается почти сразу; проверяем на следующих тиках,
                // не замораживая интерфейс.
                self.tg_verify_deadline = Some(Instant::now() + Duration::from_secs(4));
            }
            Err(err) => {
                self.tg_key = None;
                self.tg.set(SubState::Error, err);
                self.tg.retry_at = Some(Instant::now() + Duration::from_secs(15));
            }
        }
    }

    async fn stop_tg(&mut self) {
        self.tg.set(SubState::Stopping, "остановка");
        if let Some(handle) = self.tg_native.take() {
            handle.stop().await;
        }
        self.tg_key = None;
        self.tg_verify_deadline = None;
        self.tg.set(SubState::Off, "выключено");
    }

    // ─────────────────────────────────────── установка компонентов

    /// Ставит компонент сам, но не чаще раза в 10 минут — чтобы при отсутствии
    /// интернета не долбить GitHub каждые полминуты.
    fn ensure_component(&mut self, component: download::Component) {
        if self
            .install_state
            .lock()
            .as_ref()
            .map(|v| v.active)
            .unwrap_or(false)
        {
            return;
        }
        let now = Instant::now();
        let slot = match component {
            download::Component::SingBox => &mut self.singbox_auto_install,
        };
        if slot
            .map(|t| now.duration_since(t) < Duration::from_secs(600))
            .unwrap_or(false)
        {
            return;
        }
        *slot = Some(now);
        self.spawn_install(component);
    }

    fn spawn_install(&mut self, component: download::Component) {
        if self
            .install_state
            .lock()
            .as_ref()
            .map(|v| v.active)
            .unwrap_or(false)
        {
            self.log(LogLevel::Warn, "install", "установка уже идёт");
            return;
        }
        let title = component.title().to_string();
        *self.install_state.lock() = Some(InstallView {
            component: title.clone(),
            active: true,
            percent: 0.0,
            message: "поиск релиза".into(),
            error: None,
        });
        self.log(
            LogLevel::Info,
            "install",
            format!("устанавливаю {title} с GitHub"),
        );

        let state = self.install_state.clone();
        let gen_counter = self.install_gen.clone();
        let paths = self.paths.clone();
        tokio::spawn(async move {
            let (tx, mut rx) = unbounded_channel::<download::InstallProgress>();
            let st = state.clone();
            let title_reader = title.clone();
            let reader = tokio::spawn(async move {
                while let Some(p) = rx.recv().await {
                    let mut view = st.lock();
                    let v = view.get_or_insert_with(|| InstallView {
                        component: title_reader.clone(),
                        active: true,
                        percent: 0.0,
                        message: String::new(),
                        error: None,
                    });
                    v.active = true;
                    v.percent = if p.total > 0 {
                        (p.downloaded as f32 / p.total as f32).clamp(0.0, 1.0)
                    } else {
                        v.percent
                    };
                    v.message = p.message.clone();
                }
            });

            let result = download::install(component, &paths, tx.clone()).await;
            drop(tx);
            let _ = reader.await;

            let mut view = state.lock();
            let v = view.get_or_insert_with(|| InstallView {
                component: title.clone(),
                active: false,
                percent: 0.0,
                message: String::new(),
                error: None,
            });
            v.active = false;
            match result {
                Ok(path) => {
                    v.percent = 1.0;
                    v.error = None;
                    v.message = format!("установлено: {}", path.display());
                    tracing::info!("компонент {} установлен", title);
                }
                Err(err) => {
                    v.error = Some(err.to_string());
                    v.message = "ошибка установки".into();
                    tracing::warn!("установка {} не удалась: {err}", title);
                }
            }
            gen_counter.fetch_add(1, Ordering::SeqCst);
        });
    }

    fn apply_install_results(&mut self) {
        let current = self.install_gen.load(Ordering::SeqCst);
        if current == self.install_gen_seen {
            return;
        }
        self.install_gen_seen = current;
        self.dpi.retry_at = None;
        self.vpn.retry_at = None;
        self.tg.retry_at = None;
        self.dpi_key = None;
        self.vpn_key = None;
        self.tg_key = None;
        let message = self
            .install_state
            .lock()
            .as_ref()
            .map(|v| v.message.clone())
            .unwrap_or_default();
        self.log(LogLevel::Info, "install", message);
    }

    // ─────────────────────────────────────── бенчмарк стратегий

    async fn start_benchmark(&mut self, manual: bool) {
        if self.bench.lock().view.running {
            self.log(LogLevel::Warn, "zapret", "подбор уже идёт");
            return;
        }
        if self.cfg.vpn.enabled_on_start {
            if manual {
                self.log(
                    LogLevel::Warn,
                    "zapret",
                    "сначала выключите VPN — подбор идёт по прямому каналу",
                );
            }
            return;
        }
        if !self.admin {
            self.log(
                LogLevel::Error,
                "zapret",
                "для подбора профилей нужны права администратора",
            );
            return;
        }
        let domains = self.dpi_domains();

        self.stop_dpi().await;
        self.cooldown_until = Some(Instant::now() + Duration::from_secs(120));

        let profiles: Vec<dpi_native::ProfileInfo> = dpi_native::PROFILES.to_vec();
        let total = profiles.len();

        {
            let mut shared = self.bench.lock();
            shared.view = BenchView {
                running: true,
                current: None,
                done: 0,
                total,
                best: None,
                message: format!("проверяю {total} профилей"),
            };
            shared.error = None;
        }

        let shared = self.bench.clone();
        self.log(
            LogLevel::Info,
            "zapret",
            format!("подбор профиля обхода: {total} вариантов"),
        );
        tokio::spawn(async move {
            run_benchmark(shared, profiles, domains).await;
        });
    }

    fn apply_bench_results(&mut self) {
        let (generation, best, error, running) = {
            let b = self.bench.lock();
            (b.generation, b.view.best.clone(), b.error.clone(), b.view.running)
        };
        if running || generation == self.bench_gen_seen {
            return;
        }
        self.bench_gen_seen = generation;
        let now = crate::util::now_rfc3339();
        {
            let net = self.learned.network_mut(&self.network);
            net.benchmarked_at = Some(now);
            if let Some(id) = &best {
                net.best_strategy = Some(id.clone());
            }
        }
        match best.clone() {
            Some(id) => {
                let name = dpi_native::profile(&id)
                    .map(|p| p.name.to_string())
                    .unwrap_or_else(|| id.clone());
                self.cfg.dpi.best_by_network.insert(self.network.clone(), id.clone());
                self.cfg.dpi.strategy = Some(id.clone());
                self.log(
                    LogLevel::Info,
                    "zapret",
                    format!("лучший профиль: {name}"),
                );
                self.auto_action = Some((format!("Zapret: выбран профиль {name}"), Instant::now()));
            }
            None => {
                let reason = error.unwrap_or_else(|| "ни один профиль не дал результата".into());
                self.log(LogLevel::Warn, "zapret", format!("подбор не удался: {reason}"));
            }
        }
        self.learned_dirty = true;
        self.save_config();
        self.dpi_key = None;
        self.dpi.retry_at = None;
        self.last_probe = None;
        self.cooldown_until = Some(Instant::now() + Duration::from_secs(8));
    }

    // ─────────────────────────────────────── служебное

    fn drain_lines(&mut self) {
        while let Ok(line) = self.line_rx.try_recv() {
            let level = if line.stderr {
                LogLevel::Warn
            } else {
                LogLevel::Info
            };
            self.push_log(level, &line.source, line.text);
        }
    }

    fn last_child_error(&self, source: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        for line in self.logs.iter().rev() {
            if line.source == source && line.level != LogLevel::Info {
                parts.push(line.text.clone());
                if parts.len() >= 2 {
                    break;
                }
            }
        }
        if parts.is_empty() {
            "процесс завершился сразу после запуска — смотрите журнал".into()
        } else {
            parts.reverse();
            crate::util::clamp_text(&parts.join(" · "), 240)
        }
    }

    fn log(&mut self, level: LogLevel, source: &str, text: impl Into<String>) {
        let text = text.into();
        match level {
            LogLevel::Info => tracing::info!(target: "engine", "{source}: {text}"),
            LogLevel::Warn => tracing::warn!(target: "engine", "{source}: {text}"),
            LogLevel::Error => tracing::error!(target: "engine", "{source}: {text}"),
        }
        self.push_log(level, source, text);
    }

    fn push_log(&mut self, level: LogLevel, source: &str, text: impl Into<String>) {
        let text = crate::util::redact_log_line(&crate::util::clamp_text(&text.into(), 500));
        if text.trim().is_empty() {
            return;
        }
        self.logs.push_back(LogLine {
            at: now_hms(),
            source: source.to_string(),
            text,
            level,
        });
        while self.logs.len() > LOG_LIMIT {
            self.logs.pop_front();
        }
        self.logs_cache = None;
    }

    fn publish(&mut self) {
        if let Some((_, at)) = &self.auto_action {
            if at.elapsed() > Duration::from_secs(25) {
                self.auto_action = None;
            }
        }
        let active_id = self.effective_server().map(|e| e.id.clone());
        let sub_names: HashMap<String, String> = self
            .cfg
            .subscriptions
            .iter()
            .map(|s| (s.id.clone(), s.name.clone()))
            .collect();
        let servers = self
            .cfg
            .servers
            .iter()
            .filter(|s| self.servers.iter().any(|e| e.id == s.id))
            .map(|s| ServerView {
                id: s.id.clone(),
                name: s.name.clone(),
                protocol: s.protocol.clone(),
                host: s.host.clone(),
                port: s.port,
                ping_ms: self.pings.get(&s.id).copied().flatten(),
                active: active_id.as_deref() == Some(s.id.as_str()),
                subscription: s
                    .subscription_id
                    .as_ref()
                    .and_then(|id| sub_names.get(id).cloned()),
                subscription_id: s.subscription_id.clone(),
            })
            .collect();
        let subscriptions = self
            .cfg
            .subscriptions
            .iter()
            .map(|s| SubView {
                id: s.id.clone(),
                name: s.name.clone(),
                url: s.url.clone(),
                enabled: s.enabled,
                upload: s.upload,
                download: s.download,
                total: s.total,
                expire_unix: s.expire_unix,
                updated_at: s.updated_at.clone(),
                last_error: s.last_error.clone(),
                servers: self
                    .cfg
                    .servers
                    .iter()
                    .filter(|e| e.subscription_id.as_deref() == Some(s.id.as_str()))
                    .count(),
            })
            .collect();
        let bench = self.bench.lock().view.clone();
        let install = self.install_state.lock().clone();
        // Журнал меняется редко: пересобираем кэш только после новой строки,
        // иначе в снимок уходит дешёвая ссылка вместо копии 400 строк.
        let logs = if let Some(cache) = &self.logs_cache {
            cache.clone()
        } else {
            let cache: Arc<Vec<LogLine>> = Arc::new(self.logs.iter().cloned().collect());
            self.logs_cache = Some(cache.clone());
            cache
        };

        let snapshot = Snapshot {
            auto: self.cfg.auto.enabled,
            want_vpn: self.cfg.vpn.enabled_on_start,
            want_dpi: self.cfg.dpi.enabled_on_start,
            want_tg: self.cfg.tg.enabled_on_start,
            vpn: self.vpn.info.clone(),
            dpi: self.dpi.info.clone(),
            tg: self.tg.info.clone(),
            vpn_engine: self.vpn_engine.clone(),
            health: self.health.overall(),
            services: self.health.snapshot(),
            servers,
            subscriptions,
            active_server: active_id,
            network: network::friendly_name(&self.network),
            strategy: self.dpi_strategy.clone().or_else(|| self.cfg.dpi.strategy.clone()),
            split_domains: self.cfg.vpn.split_domains.clone(),
            game_active: self.game.active,
            game_text: self.game.describe(),
            logs,
            install,
            bench,
            auto_action: self.auto_action.as_ref().map(|(t, _)| t.clone()),
            online: self.online,
            repairing: self.repair.is_some() || self.repair_check,
            cause: self.cause,
            warp_connected: self.warp_connected,
            warp_proxy: self.warp_proxy,
            admin: self.admin,
            elevated: crate::platform::elevate::is_ready(&self.paths.runtime),
            last_probe_secs: self.last_probe.map(|t| t.elapsed().as_secs()),
            probing: self.probing,
            proxy_ok: self.proxy_ok,
            ai_pinned: self.ai_pinned,
            ai_busy: self.ai_busy,
            ai_error: self.ai_error.clone(),
            ai_updated: self.ai_updated.clone(),
            metrics: self.metrics.clone(),
        };
        *self.snap.lock() = Arc::new(snapshot);
        self.ctx.request_repaint();
    }

    async fn shutdown(&mut self) {
        tracing::info!("движок завершает работу");
        self.stop_tg().await;
        self.stop_dpi().await;
        self.stop_vpn().await;
        self.learned.save(&self.paths);
        self.save_config();
        self.logs.clear();
        self.shutting_down = true;
    }
}

// ─────────────────────────────────────────────── вспомогательные функции

fn now_hms() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

struct FetchedSubscription {
    servers: Vec<crate::core::config::ServerEntry>,
    info: subscription::SubscriptionUserInfo,
}

async fn fetch_subscription(
    client: &reqwest::Client,
    sub: &crate::core::config::Subscription,
) -> Result<FetchedSubscription, String> {
    let resp = client
        .get(&sub.url)
        .header("Accept", "*/*")
        .send()
        .await
        .map_err(|e| format!("сеть: {}", e.without_url()))?
        .error_for_status()
        .map_err(|e| format!("HTTP: {}", e.without_url()))?;

    let info = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|v| v.to_str().ok())
        .map(subscription::parse_userinfo)
        .unwrap_or_default();

    let body = resp
        .text()
        .await
        .map_err(|e| format!("чтение: {}", e.without_url()))?;
    let outcome = subscription::parse_subscription(&body);
    if outcome.servers.is_empty() {
        let err = outcome
            .errors
            .first()
            .cloned()
            .unwrap_or_else(|| "серверов не найдено".into());
        return Err(err);
    }

    let mut servers = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for parsed in outcome.servers.into_iter().take(500) {
        let raw = format!("{}-{}", parsed.protocol.as_str(), crate::util::sha256_hex(
            format!("{}:{}:{}", parsed.host, parsed.port, parsed.name).as_bytes(),
        ));
        if !seen.insert(raw.clone()) {
            continue;
        }
        servers.push(crate::core::config::ServerEntry {
            id: crate::util::sha256_hex(raw.as_bytes())[..16].to_string(),
            name: parsed.name,
            protocol: parsed.protocol.as_str().to_string(),
            host: parsed.host,
            port: parsed.port,
            raw_link: parsed.raw_link,
            subscription_id: Some(sub.id.clone()),
            added_at: crate::util::now_rfc3339(),
        });
    }
    Ok(FetchedSubscription { servers, info })
}

async fn run_benchmark(
    shared: Arc<Mutex<BenchShared>>,
    profiles: Vec<dpi_native::ProfileInfo>,
    domains: Vec<String>,
) {
    /// Гарантированно снимает перехватчик, даже если задача отменена или
    /// проверка запаниковала. Иначе WinDivert остаётся висеть на портах 80/443
    /// и ломает интернет до перезапуска приложения.
    struct StopOnDrop(Option<dpi_native::Handle>);

    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            if let Some(handle) = self.0.take() {
                handle.stop();
            }
        }
    }

    let prober = Prober::new(21081, 21082);
    let services = targets::benchmark();
    let mut best: Option<(String, i64)> = None;
    let mut last_error: Option<String> = None;

    for (i, profile) in profiles.iter().enumerate() {
        if !shared.lock().view.running {
            break;
        }
        {
            let mut s = shared.lock();
            s.view.current = Some(profile.name.to_string());
            s.view.message = format!(
                "{} · {}/{}",
                profile.name,
                i + 1,
                profiles.len()
            );
        }

        match dpi_native::start(profile.id, &domains) {
            Ok(handle) => {
                let mut guard = StopOnDrop(Some(handle));
                tokio::time::sleep(Duration::from_millis(1500)).await;
                // Общий предохранитель на случай, если проба зависнет сильнее
                // собственных таймаутов reqwest.
                let results = match tokio::time::timeout(
                    Duration::from_secs(15),
                    prober.probe_many(&services, ProbePath::System),
                )
                .await
                {
                    Ok(results) => results,
                    Err(_) => {
                        last_error = Some("проверка профиля заняла больше 15 с".into());
                        Vec::new()
                    }
                };
                // Снимаем обход сразу после замера, до любого раннего выхода.
                if let Some(handle) = guard.0.take() {
                    let _ = tokio::task::spawn_blocking(move || handle.stop()).await;
                }
                let ok = results.iter().filter(|r| r.ok).count();
                let latency = if ok > 0 {
                    results
                        .iter()
                        .filter(|r| r.ok)
                        .map(|r| r.latency_ms)
                        .sum::<u64>()
                        / ok as u64
                } else {
                    9999
                };
                tokio::time::sleep(Duration::from_millis(250)).await;

                if ok >= 2 {
                    let score = ok as i64 * 10_000 - latency as i64;
                    if best.as_ref().map(|(_, b)| score > *b).unwrap_or(true) {
                        best = Some((profile.id.to_string(), score));
                    }
                }
                let mut s = shared.lock();
                s.view.done = i + 1;
                if let Some((id, _)) = &best {
                    s.view.best = Some(id.clone());
                }
            }
            Err(err) => {
                last_error = Some(format!("не удалось включить обход: {err}"));
                break;
            }
        }
    }

    let mut s = shared.lock();
    s.view.running = false;
    s.view.current = None;
    s.view.best = best.map(|(id, _)| id);
    s.error = last_error;
    s.view.message = match &s.view.best {
        Some(id) => {
            let name = dpi_native::profile(id).map(|p| p.name).unwrap_or(id.as_str());
            format!("лучшая: {name}")
        }
        None => "рабочий профиль не найден".into(),
    };
    s.view.done = s.view.total;
    s.generation = s.generation.wrapping_add(1);
}

/// Собирает домены для hostlist: каталог сервисов (с учётом ИИ), свои домены
/// и выученные маршруты. `exclude` убирает домены из авто-списка и выученных,
/// но не отменяет явно добавленный свой домен.
fn collect_dpi_domains(
    ai_on: bool,
    extra: &[String],
    exclude: &[String],
    learned: &[String],
) -> Vec<String> {
    let is_excluded = |domain: &str| exclude.iter().any(|d| d == domain);
    let mut domains: Vec<String> = targets::services()
        .iter()
        .filter(|s| ai_on || s.group != targets::Group::Ai)
        .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
        .filter(|d| !is_excluded(d) && d.parse::<std::net::IpAddr>().is_err())
        .collect();
    domains.extend(extra.iter().cloned());
    domains.extend(learned.iter().filter(|d| !is_excluded(d)).cloned());
    domains.sort();
    domains.dedup();
    domains
}

/// Приводит ввод к домену: убирает схему, путь, порт и звёздочки.
/// Возвращает `None`, если это не похоже на домен или IP.
fn normalize_domain(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if let Some((_, rest)) = s.split_once("://") {
        s = rest.to_string();
    }
    s = s.split('/').next()?.to_string();
    s = s.split(':').next()?.to_string();
    s = s.trim_start_matches("*.").trim_start_matches('.').to_string();
    if s.is_empty() || s.contains(' ') {
        return None;
    }
    if s.parse::<std::net::IpAddr>().is_ok() {
        return Some(s);
    }
    if s.contains('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        Some(s)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{collect_dpi_domains, normalize_domain, run_benchmark, BenchShared};
    use crate::components::dpi_native;
    use parking_lot::Mutex;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn domains_are_normalized() {
        assert_eq!(normalize_domain(" https://ChatGPT.com/chat "), Some("chatgpt.com".into()));
        assert_eq!(normalize_domain("*.example.com"), Some("example.com".into()));
        assert_eq!(normalize_domain("example.com:443"), Some("example.com".into()));
        assert_eq!(normalize_domain("1.1.1.1"), Some("1.1.1.1".into()));
        assert_eq!(normalize_domain("не домен"), None);
        assert_eq!(normalize_domain(""), None);
    }

    #[test]
    fn excluded_auto_domains_leave_hostlist() {
        let auto = crate::core::targets::services()[0].domains[0].to_string();
        let domains = collect_dpi_domains(true, &[], &[auto.clone()], &[]);
        assert!(
            !domains.contains(&auto),
            "удалённый авто-домен не должен попадать в hostlist"
        );

        // Свой домен важнее исключения: пользователь добавил его вручную.
        let domains = collect_dpi_domains(true, &[auto.clone()], &[auto.clone()], &[]);
        assert!(domains.contains(&auto), "свой домен не должен теряться");

        // Выученные маршруты тоже уважают исключения.
        let learned = vec!["learned.example".to_string()];
        let domains = collect_dpi_domains(
            true,
            &[],
            &["learned.example".to_string()],
            &learned,
        );
        assert!(!domains.iter().any(|d| d == "learned.example"));
    }

    /// Полный прогон подбора профилей: два варианта, затем проверка, что обход
    /// снят и обычный TCP-коннект наружу проходит без перезапуска приложения.
    /// Ровно та регрессия, из-за которой «Zapret ломал интернет до закрытия».
    #[test]
    #[ignore = "диагностика: нужны права администратора, драйвер WinDivert и сеть"]
    fn benchmark_returns_internet() {
        if !crate::platform::winapi::is_admin() {
            eprintln!("нет прав администратора — пропуск");
            return;
        }
        let profiles: Vec<dpi_native::ProfileInfo> = dpi_native::PROFILES
            .iter()
            .filter(|p| matches!(p.id, "native-default" | "native-split"))
            .cloned()
            .collect();
        assert!(!profiles.is_empty(), "профили не найдены");

        let shared = Arc::new(Mutex::new(BenchShared::default()));
        {
            let mut s = shared.lock();
            s.view.running = true;
            s.view.total = profiles.len();
        }

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(run_benchmark(shared.clone(), profiles, Vec::new()));

        {
            let s = shared.lock();
            eprintln!(
                "подбор завершён: running={} best={:?} error={:?}",
                s.view.running, s.view.best, s.error
            );
            assert!(!s.view.running, "подбор не завершился");
        }

        let deadline = Instant::now() + Duration::from_secs(10);
        let addr = "1.1.1.1:443".parse().unwrap();
        loop {
            if std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "интернет не вернулся после подбора профилей"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}
