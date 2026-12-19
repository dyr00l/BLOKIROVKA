//! Публичные типы снимка, команд и состояния подсистем движка.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::components::download;
use crate::core::ai;
use crate::core::config::{AppConfig, Paths};
use crate::core::health::{HealthLevel, HealthTracker, ServiceHealth};
use crate::platform::winapi;

use super::{Engine, now_hms};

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
    pub(super) fn new(state: SubState, detail: impl Into<String>) -> Self {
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
    /// Краткий итог проверки из подбора серверов («3/3 · 85 мс», «без ChatGPT» и т.п.).
    pub bench_note: Option<String>,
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
    /// Профили, прошедшие все цели проверки; `None` - фильтрация ещё не собиралась.
    pub working: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetCause {
    /// Кабель/адаптер: сеть не определена или link-local.
    Cable,
    /// WARP подключён и, судя по всему, забирает трафик/DNS.
    Warp,
    /// Сам VPN запущен, но канал не отвечает.
    Vpn,
    /// Локальная сеть есть, но DNS не резолвит имена (IP-адреса при этом доступны).
    Dns,
    /// Провайдер или точка доступа подменяет ответы (captive-портал / заглушка).
    Captive,
    /// Локальный адаптер и роутер работают, но внешний канал провайдера не отвечает.
    Isp,
    /// Интернет забрал себе другой VPN (Happ и т.п.) - наш трафик уходит в его туннель.
    ForeignVpn,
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
            NetCause::Captive => "нужна авторизация в сети (captive-портал) или блокировка провайдера",
            NetCause::Isp => "нет выхода в интернет на стороне провайдера",
            NetCause::ForeignVpn => "интернет забрал себе другой VPN - выключите его или нажмите «Починить»",
            NetCause::Unknown => "причина не определена",
        }
    }
}

/// Статистика за текущий сеанс: показывается во вкладках VPN/Zapret/TgWsProxy.
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionStats {
    /// Байты, увиденные сенсором на портах обхода DPI.
    pub zapret_traffic: u64,
    /// Домены, добавленные сенсором в обход.
    pub zapret_fixes: u64,
    /// Реальные ошибки/перезапуски обхода DPI (старт/падение/эскалация).
    pub zapret_errors: u64,
    /// Байты через VPN (clash-api sing-box).
    pub vpn_traffic: u64,
    /// Цели, переведённые Auto с Zapret на VPN.
    pub vpn_redirects: u64,
    /// Байты через TgWsProxy (up+down).
    pub tg_traffic: u64,
    /// Обновления зависших медиа-каналов Telegram.
    pub tg_media_fixes: u64,
    /// Сигналы блокировки от сенсора.
    pub sensor_hits: u64,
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
    /// Чем поднят VPN: «Rust · VLESS» или «sing-box». `None` - выключен.
    pub vpn_engine: Option<String>,
    pub health: HealthLevel,
    pub services: Vec<ServiceHealth>,
    pub servers: Vec<ServerView>,
    pub subscriptions: Vec<SubView>,
    pub active_server: Option<String>,
    pub network: String,
    pub strategy: Option<String>,
    pub split_domains: Vec<String>,
    pub split_ips: Vec<String>,
    pub split_processes: Vec<String>,
    pub bypass_processes: Vec<String>,
    /// Домены обхода и исключения: ими владеет движок (сенсор добавляет
    /// домены сам), интерфейс показывает копию и отдаёт её же при сохранении.
    pub hostlist_extra: Vec<String>,
    pub hostlist_exclude: Vec<String>,
    /// Хронология решений Auto (последние 80) для Диагностики.
    pub auto_log: Arc<Vec<(String, String)>>,
    /// Профили обхода для вкладки Zapret: (id, имя). Для Flowseal - батники.
    pub dpi_profiles: Vec<(String, String)>,
    /// Статистика сеанса.
    pub stats: SessionStats,
    /// Авто-чистка неиспользуемых списков: дней, 0 - выключена.
    pub cleanup_days: u32,
    pub game_active: bool,
    pub game_text: String,
    pub running_apps: crate::platform::winapi::AppFlags,
    pub dpi_switching: Option<String>,
    /// Результат быстрой контрольной проверки после старта Zapret (`None` - не проверялся,
    /// `Some(true)` - трафик идёт, `Some(false)` - запущен, но цели не открываются).
    pub dpi_verified: Option<bool>,
    /// Активный движок Zapret: `Some("Flowseal (winws)")` или `Some("Встроенный")`.
    pub dpi_engine: Option<String>,
    pub recent_sensor_blocks: Vec<String>,
    pub repair_notice: Option<(u64, String)>,
    /// Доступное обновление Zapret (Flowseal): версия с GitHub, если новее.
    pub zapret_update: Option<String>,
    /// Доступное обновление самого приложения BLOKIROVKA.
    pub app_update: Option<AppUpdateState>,
    pub logs: Arc<Vec<LogLine>>,
    pub install: Option<InstallView>,
    pub bench: BenchView,
    pub vpn_bench: BenchView,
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
    /// Настроен ли быстрый автозапуск при входе с высоким приоритетом.
    pub fast_autostart_ready: bool,
    pub last_probe_secs: Option<u64>,
    pub last_probe_at: Option<Instant>,
    pub probing: bool,
    pub proxy_ok: Option<bool>,
    /// Чужой VPN держит маршрут по умолчанию: описание его адаптера.
    pub foreign_vpn: Option<String>,
    pub active_vpn_ping_ms: Option<u64>,
    pub vpn_ping_busy: bool,
    pub subs_busy: bool,
    pub vpn_dial_errors: usize,
    /// Пересадка на другой узел при работающем VPN (для жёлтой карточки).
    pub vpn_switching: bool,
    /// Авто ещё перебирает узлы: текущий мёртв, но есть непроверенные.
    pub vpn_searching: bool,
    /// VPN работает, но часть сайтов через него не открывается.
    pub vpn_partial: bool,
    /// Соединение поднимается заново (не первый запуск): «Переподключаю…».
    pub vpn_reconnecting: bool,
    /// Самый первый запуск VPN в этой сессии (ручное включение или автостарт).
    pub vpn_first_start: bool,
    /// Обход ИИ: сколько доменов закреплено в hosts и что пошло не так.
    pub ai_pinned: usize,
    pub ai_busy: bool,
    pub ai_error: Option<String>,
    pub ai_updated: Option<String>,
    /// CPU/RAM/GPU и процессы для «Диагностики».
    pub metrics: crate::core::metrics::Metrics,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppUpdateState {
    Available {
        version: String,
        download_url: String,
        sha256: Option<String>,
    },
    Downloading {
        version: String,
        pct: u8,
    },
    ReadyToRestart {
        version: String,
        new_exe: std::path::PathBuf,
    },
    Failed {
        version: String,
        download_url: String,
        sha256: Option<String>,
        error: String,
    },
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
    SaveUiLayout {
        nav_collapsed: bool,
        nav_width: f32,
        window_width: f32,
        window_height: f32,
        window_maximized: bool,
    },
    RefreshSubscriptions,
    RefreshSubscription(String),
    AddSubscription(String),
    AddBatch(String),
    PingNow,
    SetSubscriptionEnabled { id: String, enabled: bool },
    RemoveSubscription(String),
    AddLink(String),
    RemoveServer(String),
    ClearSplitDomains,
    RemoveSplitDomain(String),
    AddSplitDomain(String),
    ClearSplitIps,
    RemoveSplitIp(String),
    AddSplitIp(String),
    ClearSplitProcesses,
    RemoveSplitProcess(String),
    AddSplitProcess(String),
    ClearBypassProcesses,
    RemoveBypassProcess(String),
    AddBypassProcess(String),
    /// Включить/выключить закрепление IP ИИ-сервисов в hosts.
    SetAiHosts(bool),
    /// Перерезолвить ИИ-домены и обновить блок в hosts.
    RefreshAiHosts,
    Install(download::Component),
    /// Обновить пакет Zapret (Flowseal) с GitHub Releases.
    UpdateZapret,
    /// Проверить наличие новой версии приложения BLOKIROVKA.
    CheckAppUpdate { manual: bool },
    /// Скачать обновление самого приложения BLOKIROVKA.
    DownloadAppUpdate,
    /// Перезапуститься с новым exe после скачивания обновления.
    RestartForAppUpdate,
    /// Исправить один сервис: включить Zapret/TgWsProxy и добавить домены.
    FixService(String),
    Benchmark,
    CancelBenchmark,
    VpnBenchmark,
    CancelVpnBenchmark,
    ProbeNow,
    /// Полный сброс сети: выключить всё, снять прокси, сбросить DNS и проверить.
    RepairInternet,
    /// Включить зашифрованный DoH (1.1.1.1 / 8.8.8.8) на активном интерфейсе Windows.
    EnableDoH,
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
    window_visible: Arc<AtomicBool>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        let _ = self.cmd.send(cmd);
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.lock().clone()
    }

    pub fn set_window_visible(&self, visible: bool) {
        self.window_visible.store(visible, Ordering::Relaxed);
    }
}

/// Запускает движок в отдельном потоке и возвращает ручку для UI.
pub fn spawn(ctx: egui::Context, paths: Paths, cfg: AppConfig) -> Handle {
    let snapshot = Arc::new(Mutex::new(Arc::new(initial_snapshot(&cfg))));
    let window_visible = Arc::new(AtomicBool::new(true));
    let (cmd_tx, cmd_rx) = unbounded_channel();
    let snap = snapshot.clone();
    let vis_engine = window_visible.clone();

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
                let engine = Engine::new(paths, cfg, snap, ctx, vis_engine);
                engine.run(cmd_rx).await;
            });
        });

    if let Err(err) = thread {
        tracing::error!("не удалось запустить поток движка: {err}");
    }

    Handle {
        cmd: cmd_tx,
        snapshot,
        window_visible,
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
                bench_note: None,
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
        split_ips: cfg.vpn.split_ips.clone(),
        split_processes: cfg.vpn.split_processes.clone(),
        bypass_processes: cfg.vpn.bypass_processes.clone(),
            hostlist_extra: cfg.dpi.hostlist_extra.clone(),
            hostlist_exclude: cfg.dpi.hostlist_exclude.clone(),
            auto_log: Arc::new(Vec::new()),
            dpi_profiles: Vec::new(),
            stats: SessionStats::default(),
            cleanup_days: cfg.auto.cleanup_days,
        game_active: false,
        game_text: "игровой режим не активен".into(),
        running_apps: crate::platform::winapi::AppFlags::default(),
        dpi_switching: None,
        dpi_verified: None,
        dpi_engine: None,
        recent_sensor_blocks: Vec::new(),
        repair_notice: None,
        zapret_update: None,
        app_update: None,
        logs: Arc::new(Vec::new()),
        install: None,
        bench: BenchView::default(),
        vpn_bench: BenchView::default(),
        auto_action: None,
        online: false,
        repairing: false,
        cause: None,
        warp_connected: false,
        warp_proxy: None,
        admin: winapi::is_admin(),
        elevated: false,
        fast_autostart_ready: false,
        last_probe_secs: None,
        last_probe_at: None,
        probing: false,
        proxy_ok: None,
        foreign_vpn: None,
        active_vpn_ping_ms: None,
        vpn_ping_busy: false,
        subs_busy: false,
        vpn_dial_errors: 0,
        vpn_switching: false,
        vpn_searching: false,
        vpn_partial: false,
        vpn_reconnecting: false,
        vpn_first_start: true,
        ai_pinned: ai::pinned_count(),
        ai_busy: false,
        ai_error: None,
        ai_updated: None,
        metrics: crate::core::metrics::Metrics::default(),
    }
}
