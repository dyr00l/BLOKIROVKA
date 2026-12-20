//! Движок: единственный владелец сетевых подсистем.
//!
//! UI общается с ним командами и читает неизменяемый `Snapshot`.
//! Все процессы живут в Job Object и гарантированно умирают вместе с приложением.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::components::{
    dpi_native, download, process,
    sensor::{self, BlockEvent, BlockKind},
    singbox, subscription, tgws, tgws_native, vpn_native,
};
use crate::core::config::{AppConfig, GameFilter, IpsetMode, Paths, VpnMode};
use crate::core::gamemode::{self, GameStatus};
use crate::core::health::{HealthLevel, HealthTracker};
use crate::core::probe::{ProbePath, ProbeResult, Prober};
use crate::core::state::LearnedState;
use crate::core::{ai, network, targets};
use crate::platform::job::JobObject;
use crate::platform::winapi;

const LOG_LIMIT: usize = 150;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

mod bench;
mod types;

use bench::{curl_probe, run_benchmark, run_vpn_benchmark};
pub use types::*;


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

/// Шаги «Починить интернет»: анализ, сброс сбитых настроек, проверка прямой
/// сети, восстановление защиты и краткий отчёт уведомлением.
struct RepairPlan {
    was_auto: bool,
    was_vpn: bool,
    was_dpi: bool,
    was_tg: bool,
    cleared_bad_servers: bool,
}

enum RepairStep {
    Diagnose,
    DiagnoseWait(Instant),
    StopAll,
    WaitDirect(Instant),
    VerifyRestore(Instant),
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
    cancelled: bool,
    notes: std::collections::BTreeMap<String, String>,
}

/// Результаты фоновой пробы: системный путь и, если VPN поднят, оба SOCKS-пути.
struct ProbeBatch {
    system: Vec<ProbeResult>,
    record: bool,
    vpn: Option<VpnPaths>,
    epoch: u64,
}

struct VpnPaths {
    proxy: Vec<ProbeResult>,
    direct: Vec<ProbeResult>,
}

/// TCP-порт может принимать соединения, пока HTTPS через узел уже не работает.
/// Первая неудача запускает быструю перепроверку, вторая подтверждает отказ.
fn vpn_probe_verdict(results: &[ProbeResult], streak: &mut u8) -> Option<bool> {
    if results.is_empty() {
        return None;
    }
    if results.iter().any(|r| r.ok && r.status.is_some()) {
        *streak = 0;
        return Some(true);
    }
    *streak = streak.saturating_add(1);
    (*streak >= 2).then_some(false)
}

fn matching_proxy_success<'a>(system: &ProbeResult, proxy: &'a [ProbeResult]) -> Option<&'a ProbeResult> {
    proxy.iter().find(|r| {
        r.ok && r.service_id == system.service_id && r.target == system.target
    })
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
    probing_since: Option<Instant>,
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
    vpn_xray: Option<process::ChildProc>,
    vpn_engine: Option<String>,
    dpi_key: Option<String>,
    /// Настройки Zapret изменились - применяем одним перезапуском, когда пачка
    /// правок утихла. Каждый рестарт winws переоткрывает драйвер WinDivert, и
    /// быстрый повтор ловит «object is referenced by other objects» (exit code 10).
    dpi_cfg_changed_at: Option<Instant>,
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
    /// (а не из-за падения движка). Когда проба снова зелёная - сбрасываем.
    dpi_recovery_streak: u32,
    /// Пауза между сменами профиля по жалобе: проба успевает пройти заново,
    /// поэтому мы не крутим профили быстрее, чем видим результат.
    dpi_recovery_at: Option<Instant>,
    /// Накоплены новые домены от сенсора: перезапускаем Zapret не чаще раза в 15 с.
    dpi_hostlist_dirty: bool,
    dpi_hostlist_reload_at: Option<Instant>,
    /// Текст активной смены листа стратегий Zapret (`"Alt 13 → ALT11"`).
    dpi_switching: Option<String>,
    vpn_key: Option<String>,
    tg_key: Option<String>,
    /// Дефер-проверка после запуска: тик не спит 0,9–1,1 с, а возвращается
    /// сразу и проверяет «жив ли движок» на следующих кругах. Из-за этих
    /// пауз кнопки раньше «не нажимались» и Auto переключался с задержкой.
    dpi_verify_at: Option<Instant>,
    last_bench_at: Option<Instant>,
    settling_until: Option<Instant>,
    probe_epoch: u64,
    vpn_verify_at: Option<Instant>,
    /// Когда VPN последний раз реально запустился: нужно для проверки
    /// работоспособности узла (proxy_ok) и автопереключения мёртвого сервера.
    vpn_started_at: Option<Instant>,
    /// Временно забракованные VPN-серверы (id -> до какого момента пропускать).
    vpn_bad_servers: HashMap<String, Instant>,
    vpn_fail_streak: u8,
    /// Ключ, имя сервера, режим и порт запущенного sing-box - чтобы завершить
    /// запуск на следующем тике без блокирующей паузы.
    vpn_pending: Option<(String, String, String, bool, u16)>,
    /// Домены выборочного сплита (FakeIP + PAC + NRPT) для запускаемого sing-box.
    vpn_pending_split_dns: Option<Vec<String>>,
    /// Локальный HTTP-порт PAC-сервера и актуальный скрипт split.pac.
    pac_port: Option<u16>,
    pac_body: Arc<Mutex<String>>,
    tg_verify_deadline: Option<Instant>,
    /// Системный прокси включён нами и его нужно снять при остановке VPN.
    sysproxy_on: bool,
    /// Переоткрыть подвисшие TCP:443 сокеты Discord сразу после ручного включения обхода.
    refresh_discord_sockets: bool,

    /// Обход ИИ: результат резолва и записи hosts приходит отдельной задачей.
    ai_tx: UnboundedSender<AiResult>,
    ai_rx: UnboundedReceiver<AiResult>,
    ai_busy: bool,
    ai_checked: bool,
    ai_desired: Option<bool>,
    ai_pinned: usize,
    ai_error: Option<String>,
    ai_updated: Option<String>,
    /// Замер TCP-пинга - в отдельной задаче: список серверов не должен
    /// задерживать команды и перерисовку.
    ping_tx: UnboundedSender<Vec<(String, Option<u64>)>>,
    ping_rx: UnboundedReceiver<Vec<(String, Option<u64>)>>,
    ping_busy: bool,
    /// Загрузка подписок - тоже в фоне: сеть не должна замораживать кнопки.
    subs_tx: UnboundedSender<(String, Result<FetchedSubscription, String>)>,
    subs_rx: UnboundedReceiver<(String, Result<FetchedSubscription, String>)>,
    subs_pending: HashSet<String>,
    subs_slots: Arc<tokio::sync::Semaphore>,
    /// «Починить интернет»: пошаговый сброс и восстановление без блокировки движка.
    repair: Option<RepairStep>,
    repair_plan: Option<RepairPlan>,
    repair_notice: Option<(u64, String)>,
    /// Доступное обновление Zapret (Flowseal) - версия, если новее нашей.
    zapret_update: Option<String>,
    zapret_update_check: Option<Instant>,
    zapret_update_tx: UnboundedSender<String>,
    zapret_update_rx: UnboundedReceiver<String>,
    app_update: Option<AppUpdateState>,
    app_update_check: Option<Instant>,
    app_update_retry_at: Option<Instant>,
    app_update_retries: u8,
    app_update_checking: bool,
    app_update_check_tx:
        UnboundedSender<(bool, Result<Option<download::AppUpdateRelease>, String>)>,
    app_update_check_rx:
        UnboundedReceiver<(bool, Result<Option<download::AppUpdateRelease>, String>)>,
    app_update_tx: UnboundedSender<AppUpdateState>,
    app_update_rx: UnboundedReceiver<AppUpdateState>,
    flowseal_auto_install: Option<Instant>,
    /// Чужой VPN-адаптер (Happ и т.п.), который сейчас держит маршрут по
    /// умолчанию. Пока он есть, наш dial до узла уходит в его туннель.
    foreign_vpn: Option<String>,
    foreign_check: Option<Instant>,
    /// Идёт пересадка на другой сервер при работающем VPN.
    vpn_switching: bool,
    /// Фоновая проверка доступности серверов без включения VPN на ПК.
    vpn_bg_busy: bool,
    vpn_bg_offset: usize,
    vpn_bg_tx: UnboundedSender<Option<String>>,
    vpn_bg_rx: UnboundedReceiver<Option<String>>,
    /// Соединение поднимается заново после обрыва/перезапуска (не первый старт).
    vpn_reconnect: bool,
    /// Сколько раз соединение запускалось в этой сессии (сброс при включении).
    vpn_start_seq: u32,
    repair_seq: u64,
    /// Сеть, на которой обход DPI уже ломал доступ: Auto не включает его снова.
    dpi_blocked_for: Option<String>,
    /// Следующая проба - проверка после «Починить интернет».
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
    running_apps: winapi::AppFlags,
    last_app_poll: Option<Instant>,
    tg_auto_started: bool,
    tg_gone_since: Option<Instant>,
    recent_blocks: Vec<(String, Instant)>,
    online: bool,
    offline_streak: u8,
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
    vpn_bench: Arc<Mutex<BenchShared>>,
    vpn_bench_gen_seen: u64,
    /// Когда последний раз автодеградация запускала переподбор.
    last_auto_bench: Option<Instant>,
    /// Когда последний раз запускали авто-переподбор.

    last_probe: Option<Instant>,
    /// Когда последний раз проверяли весь каталог сервисов (а не только
    /// критичные). Полный обход - раз в 2 минуты, чтобы не гонять 40 запросов
    /// каждые полминуты.
    last_full_probe: Option<Instant>,
    last_ping: Option<Instant>,
    last_game_poll: Option<Instant>,
    last_save: Instant,
    cooldown_until: Option<Instant>,
    auto_vpn_active: bool,
    auto_dpi_active: bool,
    dpi_demand_until: Option<Instant>,
    vpn_demand_until: Option<Instant>,
    /// До этого момента Авто не гасит VPN «за ненадобностью»: он был включён
    /// под конкретные сайты (эскалация), и без сенсора спрос не виден.
    vpn_hold_until: Option<Instant>,
    warned_no_server: bool,
    /// Перезапуск TgWsProxy на эпизод сбоя (кулдаун 90 с - только при реальном зависании/сбое).
    tg_restart_done: bool,
    tg_restart_at: Option<Instant>,
    /// Сенсор блокировок (WinDivert sniff+recv_only): ловит RST, молчание 1,5 с,
    /// зависание QUIC и нулевую скорость Telegram, пока включён Auto.
    sensor: Option<sensor::Sensor>,
    sensor_wake: Arc<tokio::sync::Notify>,
    sensor_retry_at: Option<Instant>,
    /// Счётчик повторных сбоев по домену/IP уже после включения Zapret (эскалация в VPN).
    sensor_strikes: HashMap<String, (u8, Instant)>,
    pending_dpi_resets: Vec<((std::net::IpAddr, u16), (std::net::IpAddr, u16))>,
    /// Счётчик зависаний Telegram на нуле по подсети DC.
    tg_stall_strikes: HashMap<String, (u8, Instant)>,
    learned_dirty: bool,
    auto_action: Option<(String, Instant)>,
    /// Хронология решений Auto: (время, текст).
    auto_log: std::collections::VecDeque<(String, String)>,
    /// Статистика сеанса.
    stats: SessionStats,
    /// Списки, добавленные автоматически: кандидаты на авто-чистку.
    auto_lists: std::collections::HashSet<String>,
    /// Последнее использование ключа списка (домен/подсеть).
    list_last_use: std::collections::HashMap<String, Instant>,
    /// Счётчик посещений ключа списка: помогает авто-чистке удалять разовые сайты.
    list_visits: std::collections::HashMap<String, (u32, Instant)>,
    /// Время старта или последней смены сети (для адаптивного интервала Авто).
    auto_busy_until: Option<Instant>,
    /// Последний момент авто-подстройки режима TgWsProxy.
    last_tg_tune: Option<Instant>,
    /// Байты VPN из clash-api sing-box (up, down).
    vpn_bytes: Arc<(std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64)>,
    /// Поколение задачи опроса clash-api.
    vpn_traffic_gen: Arc<std::sync::atomic::AtomicU64>,
    /// Задача опроса clash-api запущена.
    vpn_traffic_alive: bool,
    /// Последние сырые счётчики TgWsProxy: по дельтам копим трафик.
    tg_bytes_seen: Option<(u64, u64)>,
    /// Последняя чистка списков.
    last_list_sweep: Option<Instant>,
    /// Байты трафика на портах обхода (общий счётчик с сенсором).
    dpi_traffic: Arc<std::sync::atomic::AtomicU64>,
    /// Пакет Flowseal (настоящий winws), если найден: профиль = .bat.
    flowseal_pack: Option<PathBuf>,
    shutting_down: bool,
    tg_probe_tx: UnboundedSender<bool>,
    tg_probe_rx: UnboundedReceiver<bool>,
    tg_probe_busy: bool,
    tg_direct_ok: Option<bool>,
    last_tg_probe: Option<Instant>,
    tg_stall_track: Option<(u64, u64, Instant)>,
    tg_media_vpn_until: Option<Instant>,
    vpn_dial_timeouts: Vec<Instant>,
    vpn_access_errors: Vec<Instant>,
    vpn_access_blocked: bool,
    dpi_bad_strategies: Vec<String>,
    dpi_bench_switched_at: Option<Instant>,
    window_visible: Arc<AtomicBool>,
    last_publish: Instant,
    last_publish_digest: u64,
    last_mem_trim: Instant,
    last_vpn_trim: Instant,
    manual_mute_vpn: bool,
    manual_mute_dpi: bool,
    manual_mute_tg: bool,
    boot_bench_done: bool,
    rollback: Option<RollbackSnapshot>,
    last_rollback_at: Option<Instant>,
    last_app_update_check: Option<Instant>,
    /// Zapret временно снят из-за активной игры (`relax_dpi`).
    dpi_paused_for_game: bool,
    /// VPN (TUN) временно снят из-за активной игры (`pause_vpn_in_game`).
    vpn_paused_for_game: bool,
    /// Факт того, что процесс игры/античита запущен в системе (даже при alt-tab).
    game_proc_alive: bool,
    game_dpi_paused_at: Option<Instant>,
    game_resume_at: Option<Instant>,
    game_vpn_resume_at: Option<Instant>,
    /// Гистерезис WARP (подряд совпадений перед переключением состояния).
    warp_streak: u8,
    /// Фоновая верификация свежезапущенного Zapret (youtube generate_204).
    dpi_verify_tx: UnboundedSender<(u64, bool, String)>,
    dpi_verify_rx: UnboundedReceiver<(u64, bool, String)>,
    dpi_verify_gen: u64,
    dpi_verified: Option<bool>,
    /// Нужно ли поднять живой Flowseal после окончания бенчмарка.
    bench_restore_dpi: bool,
    /// VPN был включён до подбора - вернуть его после.
    bench_restore_vpn: bool,
    /// IPSet был переведён в «any» на время подбора - вернуть режим после.
    bench_restore_ipset: bool,
    /// Первый авто-сброс зависших сокетов Discord после старта Zapret на загрузке ПК.
    boot_discord_refreshed: bool,
    /// Время последнего авто-переключения Steam CDN между Zapret и прямым путём.
    steam_cdn_toggled_at: Option<Instant>,
    /// Результаты авто-проверки игровых TCP-серверов Minecraft (`(ip, port, blocked)`).
    mc_probe_tx: UnboundedSender<(std::net::Ipv4Addr, u16, bool)>,
    mc_probe_rx: UnboundedReceiver<(std::net::Ipv4Addr, u16, bool)>,
    mc_probed: std::collections::HashMap<(std::net::Ipv4Addr, u16), Instant>,
}

#[derive(Debug, Clone)]
struct RollbackSnapshot {
    reason: String,
    armed_at: Instant,
    was_online: bool,
    was_up_targets: Vec<String>,
    dpi_enabled: bool,
    dpi_strategy: Option<String>,
    vpn_enabled: bool,
    vpn_selected_server: Option<String>,
    vpn_full_tunnel: bool,
    vpn_mode: VpnMode,
}

impl Engine {
    fn new(
        paths: Paths,
        mut cfg: AppConfig,
        snap: Arc<Mutex<Arc<Snapshot>>>,
        ctx: egui::Context,
        window_visible: Arc<AtomicBool>,
    ) -> Self {
        let (line_tx, line_rx) = unbounded_channel();
        let (ai_tx, ai_rx) = unbounded_channel();
        let (ping_tx, ping_rx) = unbounded_channel();
        let (vpn_bg_tx, vpn_bg_rx) = unbounded_channel();
        let (subs_tx, subs_rx) = unbounded_channel();
        let admin = winapi::is_admin();
        // После падения приложения системный прокси мог остаться включённым
        // на мёртвый локальный порт (тогда «интернет не работает» во всём
        // браузере). Возвращаем прежние настройки до любых проб.
        crate::platform::sysproxy::clear();
        let detected = network::current_id();
        // Если VPN уже поднят, ОС считает «своей» сетью TUN - берём последнюю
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
        let (tg_probe_tx, tg_probe_rx) = unbounded_channel();
        let (dpi_verify_tx, dpi_verify_rx) = unbounded_channel();
        let (zapret_update_tx, zapret_update_rx) = unbounded_channel::<String>();
        let (app_update_check_tx, app_update_check_rx) =
            unbounded_channel::<(bool, Result<Option<download::AppUpdateRelease>, String>)>();
        let (app_update_tx, app_update_rx) = unbounded_channel::<AppUpdateState>();
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(exe.with_extension("prev.exe"));
        }
        // Сначала наш экземпляр пакета 2.0.0 в data\components\flowseal,
        // затем старые типовые места (D:\useless\zapret и т.п.). Считаем до
        // конструирования Engine: paths там переезжает в поле.
        let flowseal_pack = crate::components::flowseal::find_pack(Some(
            &paths.components.join("flowseal").to_string_lossy(),
        ));
        let job = match JobObject::new("Blokirovka.Children") {
            Ok(job) => Some(job),
            Err(err) => {
                tracing::warn!("Job Object недоступен: {err}");
                None
            }
        };

        // Режим запуска из Настроек: «последнее» (как сохранено), «всё» или
        // «ничего» - распространяется и на VPN, и на Zapret, и на TgWsProxy.
        match cfg.ui.start_mode {
            crate::core::config::StartMode::All => {
                cfg.vpn.enabled_on_start = true;
                cfg.dpi.enabled_on_start = true;
                cfg.tg.enabled_on_start = true;
            }
            crate::core::config::StartMode::Nothing => {
                cfg.auto.enabled = false;
                cfg.vpn.enabled_on_start = false;
                cfg.dpi.enabled_on_start = false;
                cfg.tg.enabled_on_start = false;
            }
            crate::core::config::StartMode::Last => {}
        }
        // Пакет Flowseal: служебные домены вычищаем из списка обхода и
        // заносим в исключения (имена и IP) ещё до первого запуска Zapret -
        // иначе до старта обхода они оставались «в обходе».
        if let Some(pack) = &flowseal_pack {
            if pack.starts_with(&paths.components) {
                let lists = pack.join("lists");
                let general = lists.join("list-general-user.txt");
                if let Ok(text) = std::fs::read_to_string(&general) {
                    let kept: Vec<&str> = text
                        .lines()
                        .filter(|l| {
                            let d = l.trim();
                            !is_service_domain(d)
                                && !ROBLOX_CDN_EXCLUDES.iter().any(|r| {
                                    Self::domain_matches(d, r)
                                        && !cfg
                                            .dpi
                                            .hostlist_extra
                                            .iter()
                                            .any(|e| Self::domain_matches(e, r))
                                })
                        })
                        .collect();
                    if kept.len() != text.lines().count() {
                        let _ = std::fs::write(&general, kept.join("
") + "
");
                    }
                }
                let mut excludes: Vec<String> =
                    SERVICE_DOMAINS.iter().map(|s| (*s).to_string()).collect();
                for d in ROBLOX_CDN_EXCLUDES {
                    if !cfg
                        .dpi
                        .hostlist_extra
                        .iter()
                        .any(|e| Self::domain_matches(e, d))
                    {
                        excludes.push(d.to_string());
                    }
                }
                excludes.extend(
                    cfg.dpi
                        .hostlist_exclude
                        .iter()
                        .filter(|d| !is_service_domain(d))
                        .cloned(),
                );
                let mut lines = std::fs::read_to_string(lists.join("list-exclude-user.txt"))
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                for d in &excludes {
                    if !lines.iter().any(|x| x.eq_ignore_ascii_case(d)) {
                        lines.push(d.clone());
                    }
                }
                let _ = std::fs::write(
                    lists.join("list-exclude-user.txt"),
                    lines.join("
") + "
",
                );
                let mut ips = std::fs::read_to_string(lists.join("ipset-exclude-user.txt"))
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                for host in ["api.z.ai", "chat.z.ai", "zcode.z.ai", "open.bigmodel.cn"] {
                    if let Ok(addrs) = std::net::ToSocketAddrs::to_socket_addrs(&(host, 443)) {
                        for addr in addrs {
                            if addr.is_ipv4() {
                                let cidr = format!("{}/32", addr.ip());
                                if !ips.contains(&cidr) {
                                    ips.push(cidr);
                                }
                            }
                        }
                    }
                }
                let _ = std::fs::write(
                    lists.join("ipset-exclude-user.txt"),
                    ips.join("
") + "
",
                );
            }
        }
        let boot_flags = if cfg.auto.enabled {
            Some(winapi::running_app_flags())
        } else {
            None
        };
        if cfg.auto.enabled
            && admin
            && cfg.auto.prefer_zapret
            && !cfg.dpi.enabled_on_start
        {
            if let Some(flags) = boot_flags {
                if flags.browser || flags.discord || flags.kittytune {
                    cfg.dpi.enabled_on_start = true;
                }
                if flags.telegram && !cfg.tg.enabled_on_start {
                    cfg.tg.enabled_on_start = true;
                }
            }
        }
        // Свои служебные домены (агентский API) не отдаём Zapret: его фейки
        // ломали TLS до них, а оператор эти адреса не блокирует.
        {
            let before_extra = cfg.dpi.hostlist_extra.len();
            cfg.dpi.hostlist_extra.retain(|d| !is_service_domain(d));
            let mut excludes_changed = cfg.dpi.hostlist_extra.len() != before_extra;
            for d in SERVICE_DOMAINS {
                if !cfg.dpi.hostlist_exclude.iter().any(|x| x == d) {
                    cfg.dpi.hostlist_exclude.push(d.to_string());
                    excludes_changed = true;
                }
            }
            for d in ROBLOX_CDN_EXCLUDES {
                let explicitly_added = cfg
                    .dpi
                    .hostlist_extra
                    .iter()
                    .any(|e| Self::domain_matches(e, d));
                if !explicitly_added && !cfg.dpi.hostlist_exclude.iter().any(|x| x == d) {
                    cfg.dpi.hostlist_exclude.push(d.to_string());
                    excludes_changed = true;
                }
            }
            if excludes_changed {
                let _ = cfg.save(&paths);
            }
        }
        let auto_dpi_on_boot = cfg.auto.enabled && cfg.dpi.enabled_on_start;
        let auto_vpn_on_boot = cfg.auto.enabled && cfg.vpn.enabled_on_start;
        let vpn_boot_on = cfg.vpn.enabled_on_start;
        let has_ag = cfg
            .vpn
            .bypass_processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case("Antigravity.exe"));
        let has_ls = cfg
            .vpn
            .bypass_processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case("language_server.exe") || p.eq_ignore_ascii_case("language_server_windows_x64.exe"));
        let has_ag_dns = cfg
            .vpn
            .bypass_processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case("ag_dns.exe"));
        if (has_ag || has_ag_dns) && !has_ls {
            cfg.vpn.bypass_processes.push("language_server.exe".to_string());
        }
        if (has_ls || has_ag_dns) && !has_ag {
            cfg.vpn.bypass_processes.push("Antigravity.exe".to_string());
        }
        if (has_ag || has_ls) && !has_ag_dns {
            cfg.vpn.bypass_processes.push("ag_dns.exe".to_string());
        }
        cfg.vpn.split_domains.retain(|d| {
            !d.ends_with(".cdn.cloudflare.net")
                && !matches!(
                    d.as_str(),
                    "cloudcode-pa.googleapis.com"
                        | "daily-cloudcode-pa.googleapis.com"
                        | "aicode.googleapis.com"
                )
        });
        cfg.dpi
            .hostlist_extra
            .retain(|d| !d.ends_with(".cdn.cloudflare.net"));

        let (mc_probe_tx, mc_probe_rx) = unbounded_channel();
        let mut engine = Self {
            dpi: Managed::new("выключено"),
            vpn: Managed::new("выключено"),
            tg: Managed::new("выключено"),
            dpi_native: None,
            tg_native: None,
            vpn_native: None,
            vpn_xray: None,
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
            probing_since: None,
            health: HealthTracker::default(),
            dpi_key: None,
            dpi_strategy: None,
            dpi_cfg_changed_at: None,
            dpi_started_at: None,
            dpi_fail_streak: 0,
            dpi_rotations: 0,
            dpi_recovery_streak: 0,
            dpi_recovery_at: None,
            dpi_hostlist_dirty: false,
            dpi_hostlist_reload_at: None,
            dpi_switching: None,
            vpn_key: None,
            tg_key: None,
            dpi_verify_at: None,
            last_bench_at: None,
            settling_until: None,
            probe_epoch: 0,
            vpn_verify_at: None,
            vpn_started_at: None,
            vpn_bad_servers: HashMap::new(),
            vpn_fail_streak: 0,
            vpn_pending: None,
            vpn_pending_split_dns: None,
            pac_body: Arc::new(Mutex::new("function FindProxyForURL(u,h){return \"DIRECT\";}".into())),
            pac_port: None,
            tg_verify_deadline: None,
            sysproxy_on: false,
            refresh_discord_sockets: false,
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
            subs_pending: HashSet::new(),
            subs_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            repair: None,
            repair_plan: None,
            repair_notice: None,
            zapret_update: None,
            zapret_update_check: None,
            zapret_update_rx,
            zapret_update_tx,
            app_update: None,
            app_update_check: None,
            app_update_retry_at: None,
            app_update_retries: 0,
            app_update_checking: false,
            app_update_check_tx,
            app_update_check_rx,
            app_update_tx,
            app_update_rx,
            flowseal_auto_install: None,
            foreign_vpn: None,
            foreign_check: None,
            vpn_switching: false,
            vpn_bg_busy: false,
            vpn_bg_offset: 0,
            vpn_bg_tx,
            vpn_bg_rx,
            vpn_reconnect: false,
            vpn_start_seq: 0,
            repair_seq: 0,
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
            running_apps: winapi::AppFlags::default(),
            last_app_poll: None,
            tg_auto_started: false,
            tg_gone_since: None,
            recent_blocks: Vec::new(),
            online: false,
            offline_streak: 0,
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
            vpn_bench: Arc::new(Mutex::new(BenchShared::default())),
            vpn_bench_gen_seen: 0,
            last_auto_bench: None,
            last_probe: None,
            last_full_probe: None,
            last_ping: Some(
                Instant::now() - Duration::from_secs(if vpn_boot_on { 85 } else { 75 }),
            ),
            last_game_poll: None,
            last_save: Instant::now(),
            cooldown_until: None,
            auto_vpn_active: auto_vpn_on_boot,
            auto_dpi_active: auto_dpi_on_boot,
            dpi_demand_until: None,
            vpn_demand_until: None,
            vpn_hold_until: None,
            warned_no_server: false,
            tg_restart_done: false,
            tg_restart_at: None,
            sensor: None,
            sensor_wake: Arc::new(tokio::sync::Notify::new()),
            sensor_retry_at: None,
            sensor_strikes: HashMap::new(),
            pending_dpi_resets: Vec::new(),
            tg_stall_strikes: HashMap::new(),
            learned_dirty: false,
            auto_action: None,
            auto_log: Default::default(),
            stats: SessionStats::default(),
            auto_lists: Default::default(),
            list_last_use: Default::default(),
            list_visits: Default::default(),
            auto_busy_until: Some(Instant::now() + Duration::from_secs(90)),
            last_tg_tune: None,
            vpn_bytes: Arc::new((
                std::sync::atomic::AtomicU64::new(0),
                std::sync::atomic::AtomicU64::new(0),
            )),
            vpn_traffic_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            vpn_traffic_alive: false,
            tg_bytes_seen: None,
            last_list_sweep: None,
            dpi_traffic: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            flowseal_pack,
            shutting_down: false,
            tg_probe_tx,
            tg_probe_rx,
            tg_probe_busy: false,
            tg_direct_ok: None,
            last_tg_probe: None,
            tg_stall_track: None,
            tg_media_vpn_until: None,
            vpn_dial_timeouts: Vec::new(),
            vpn_access_errors: Vec::new(),
            vpn_access_blocked: false,
            dpi_bad_strategies: Vec::new(),
            dpi_bench_switched_at: None,
            window_visible,
            last_publish: Instant::now(),
            last_publish_digest: 0,
            last_mem_trim: Instant::now(),
            last_vpn_trim: Instant::now(),
            manual_mute_vpn: false,
            manual_mute_dpi: false,
            manual_mute_tg: false,
            boot_bench_done: false,
            rollback: None,
            last_rollback_at: None,
            last_app_update_check: None,
            dpi_paused_for_game: false,
            vpn_paused_for_game: false,
            game_proc_alive: false,
            game_dpi_paused_at: None,
            game_resume_at: None,
            game_vpn_resume_at: None,
            warp_streak: 0,
            dpi_verify_tx,
            dpi_verify_rx,
            dpi_verify_gen: 0,
            dpi_verified: None,
            bench_restore_dpi: false,
            bench_restore_vpn: false,
            bench_restore_ipset: false,
            boot_discord_refreshed: false,
            steam_cdn_toggled_at: None,
            mc_probe_tx,
            mc_probe_rx,
            mc_probed: std::collections::HashMap::new(),
        };

        // Чистим системный прокси и split-NRPT на самом старте до любых подсистем:
        // после сбоя браузер/DNS иначе продолжили бы ходить в мёртвый локальный порт.
        crate::platform::sysproxy::clear();
        crate::platform::sysproxy::clear_split_dns();
        engine.pac_port = start_pac_server(engine.pac_body.clone());
        if engine.cfg.ui.autostart
            && !engine.cfg.ui.fast_autostart
            && crate::platform::autostart::is_task_manager_disabled()
        {
            engine.cfg.ui.autostart = false;
            engine.save_config();
        }
        if engine.flowseal_pack.is_none() {
            if let Some(id) = engine.cfg.dpi.strategy.clone() {
                let norm = normalize_strategy_id(&id);
                if norm != id {
                    engine.cfg.dpi.strategy = Some(norm);
                    engine.save_config();
                }
            }
        }
        if admin {
            let killed_vpn = winapi::kill_stale_vpn_processes();
            if killed_vpn > 0 {
                engine.log(
                    LogLevel::Info,
                    "vpn",
                    format!("остановлено зависших процессов VPN: {killed_vpn}"),
                );
            }
            // Завершаем чужие процессы обхода только вне игры: во время
            // игры любая перезагрузка драйвера WinDivert роняет античит.
            let killed = if winapi::is_anticheat_active() {
                0
            } else {
                winapi::kill_conflicting_dpi_processes()
            };
            if killed > 0 {
                engine.log(
                    LogLevel::Info,
                    "zapret",
                    format!("завершено сторонних процессов DPI: {killed}"),
                );
            }
        }
        let killed_tg = winapi::kill_conflicting_tg_processes()
            + if engine.cfg.tg.enabled_on_start {
                winapi::kill_process_listening_on_port(engine.cfg.tg.port)
            } else {
                0
            };
        if killed_tg > 0 {
            engine.log(
                LogLevel::Info,
                "tgws",
                format!("завершено сторонних процессов TgWsProxy: {killed_tg}"),
            );
        }
        engine.sanitize_split_domains();
        {
            let mut changed = false;
            for proc_name in crate::core::config::default_bypass_processes() {
                if !engine
                    .cfg
                    .vpn
                    .bypass_processes
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&proc_name))
                {
                    engine.cfg.vpn.bypass_processes.push(proc_name);
                    changed = true;
                }
            }
            let mut extra_bypass: Vec<String> = engine.cfg.auto.game_mode.processes.clone();
            for p in [
                "FortniteClient-Win64-Shipping.exe",
                "FortniteClient-Win64-Shipping_EAC_EOS.exe",
                "FortniteClient-Win64-Shipping_BE.exe",
                "EasyAntiCheat_EOS.exe",
                "EasyAntiCheat.exe",
                "BEService.exe",
                "RobloxPlayerBeta.exe",
            ] {
                extra_bypass.push(p.into());
            }
            for p in winapi::ZAPRET_MUSIC_PROCESSES {
                extra_bypass.push((*p).into());
            }
            for proc_name in extra_bypass {
                if !engine
                    .cfg
                    .vpn
                    .bypass_processes
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&proc_name))
                {
                    engine.cfg.vpn.bypass_processes.push(proc_name);
                    changed = true;
                }
            }
            for game_proc in [
                "FortniteClient-Win64-Shipping.exe",
                "FortniteClient-Win64-Shipping_EAC_EOS.exe",
                "FortniteClient-Win64-Shipping_BE.exe",
            ] {
                if !engine
                    .cfg
                    .auto
                    .game_mode
                    .processes
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(game_proc))
                {
                    engine.cfg.auto.game_mode.processes.push(game_proc.into());
                    changed = true;
                }
            }
            if changed {
                engine.save_config();
            }
        }
        engine.resolve_conflicts("запуск");
        engine.rebuild_servers();
        if engine.cfg.auto.enabled && engine.cfg.auto.escalate_to_vpn && !engine.servers.is_empty() {
            let boot_flags = boot_flags.unwrap_or_else(winapi::running_app_flags);
            let has_ai_split = engine.cfg.vpn.split_domains.iter().any(|d| {
                d.contains("chatgpt")
                    || d.contains("openai")
                    || d.contains("gemini")
                    || d.contains("claude")
            });
            if boot_flags.browser || has_ai_split {
                if engine.cfg.vpn.full_tunnel || engine.cfg.vpn.mode == VpnMode::Full {
                    engine.cfg.vpn.full_tunnel = false;
                    engine.cfg.vpn.mode = VpnMode::Split;
                }
                if !engine.cfg.vpn.enabled_on_start {
                    engine.cfg.vpn.enabled_on_start = true;
                    engine.auto_vpn_active = true;
                }
                engine.vpn_demand_until = Some(Instant::now() + Duration::from_secs(240));
            }
        }
        engine.log(
            LogLevel::Info,
            "blokirovka",
            format!(
                "движок запущен · сеть {} · {} серверов · {} · zapret={}",
                network::friendly_name(&engine.network),
                engine.servers.len(),
                if admin { "права администратора" } else { "без прав администратора" },
                engine
                    .flowseal_pack
                    .as_ref()
                    .map(|p| format!("Flowseal ({})", p.display()))
                    .unwrap_or_else(|| "встроенный".to_string())
            ),
        );
        if !engine.cfg.dpi.hostlist_extra.is_empty() {
            engine.log(
                LogLevel::Info,
                "zapret",
                format!(
                    "своих доменов: {}",
                    engine.cfg.dpi.hostlist_extra.len()
                ),
            );
        }
        if !admin {
            engine.log(
                LogLevel::Warn,
                "blokirovka",
                "нет прав администратора: TUN и обход DPI могут не работать - перезапустите от имени администратора",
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
        // Проверяем наличие обновлений сразу при входе в приложение.
        self.check_app_update(false);
        // Первый снимок публикуем сразу: сеть и настройки видны до первых проб.
        self.publish();
        // На самом первом запуске в новой сети (когда ещё нет сохранённого профиля Zapret)
        // сразу запускаем Zapret и фоново подбираем лучший рабочий профиль под провайдера.
        if self.admin
            && !self.in_game()
            && (self.cfg.dpi.enabled_on_start || self.cfg.auto.enabled)
            && !self.cfg.dpi.best_by_network.contains_key(&self.network)
            && !self.bench_is_fresh()
        {
            self.cfg.dpi.enabled_on_start = true;
            self.ensure_dpi().await;
            self.start_benchmark(false).await;
            self.bench_restore_dpi = true;
            self.publish();
        }
        let mut ticker = tokio::time::interval(Duration::from_millis(350));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let sensor_wake = self.sensor_wake.clone();

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    self.tick().await;
                    self.publish_if_needed(false);
                }
                _ = sensor_wake.notified() => {
                    self.poll_sensor().await;
                    self.ensure_dpi().await;
                    self.ensure_vpn().await;
                    self.ensure_tg().await;
                    self.publish_if_needed(true);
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
                    self.publish_if_needed(true);
                }
            }
        }
        self.shutdown().await;
    }

    async fn tick(&mut self) {
        if self.probing_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(30)) {
            self.invalidate_probes();
            self.log(LogLevel::Warn, "probe", "проверка зависла, повторяю");
        }
        self.drain_lines();
        self.apply_install_results();
        self.apply_bench_results();
        self.apply_vpn_bench_results();
        self.drain_probes();
        while let Ok((gen_id, ok, detail)) = self.dpi_verify_rx.try_recv() {
            if gen_id == self.dpi_verify_gen && self.dpi.info.state == SubState::Running {
                self.dpi_verified = Some(ok);
                let prof_name = self.choose_strategy().1;
                if ok {
                    self.dpi.set(SubState::Running, format!("профиль {prof_name}"));
                    self.log(
                        LogLevel::Info,
                        "zapret",
                        format!("проверка трафика ({prof_name}): {detail}"),
                    );
                } else {
                    self.dpi.set(
                        SubState::Running,
                        format!("запущен · цели не открываются ({prof_name})"),
                    );
                    self.log(
                        LogLevel::Warn,
                        "zapret",
                        format!("проверка трафика ({prof_name}): не открылось - {detail}"),
                    );
                }
            }
        }
        self.poll_ai();
        self.tick_repair().await;
        self.net_guard().await;
        // Диагностика нужна только открытому экрану: перечисление всех
        // процессов с открытием handle каждые 2 с - самая дорогая часть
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
        // имеет ли смысл запускать VPN - два туннеля конфликтуют.
        //
        // Каждая проверка - запуск `warp-cli` (дважды: состояние и режим),
        // а движок живёт на одном tokio-потоке, поэтому впустую этого не
        // делаем: WARP нужен только Auto и VPN. Раньше опрос шёл всегда,
        // каждые 20 с, и заметно подъедал CPU в трее.
        // Обновление Zapret (Flowseal): тихая проверка версии раз в 6 часов.
        if self.flowseal_pack.is_some()
            && self
                .zapret_update_check
                .map(|t| t.elapsed() >= Duration::from_secs(6 * 3600))
                .unwrap_or(true)
        {
            self.zapret_update_check = Some(Instant::now());
            self.check_zapret_update();
        }
        while let Ok(version) = self.zapret_update_rx.try_recv() {
            if self.zapret_update.as_deref() != Some(version.as_str()) {
                self.log(
                    LogLevel::Info,
                    "zapret",
                    format!("доступно обновление Zapret (Flowseal) {version} - кнопка во вкладке Zapret"),
                );
                self.zapret_update = Some(version);
            }
        }
        // Обновление самого приложения BLOKIROVKA: при старте (с повтором при ошибке сети) и раз в 6 часов.
        let due_periodic = self
            .app_update_check
            .map(|t| t.elapsed() >= Duration::from_secs(6 * 3600))
            .unwrap_or(true);
        let due_retry = self
            .app_update_retry_at
            .map(|t| Instant::now() >= t)
            .unwrap_or(false);
        if self.app_update.is_none() && !self.app_update_checking && (due_periodic || due_retry) {
            self.app_update_retry_at = None;
            self.check_app_update(false);
        }
        while let Ok((manual, res)) = self.app_update_check_rx.try_recv() {
            self.app_update_checking = false;
            match res {
                Ok(Some(rel)) => {
                    self.app_update_retries = 0;
                    self.app_update_retry_at = None;
                    self.app_update_check = Some(Instant::now());
                    if self.app_update.is_none() || manual {
                        self.log(
                            LogLevel::Info,
                            "core",
                            format!("доступно обновление BLOKIROVKA v{}", rel.version),
                        );
                    }
                    self.app_update = Some(AppUpdateState::Available {
                        version: rel.version,
                        download_url: rel.download_url,
                        sha256: rel.sha256,
                    });
                    self.publish();
                }
                Ok(None) => {
                    self.app_update_retries = 0;
                    self.app_update_retry_at = None;
                    self.app_update_check = Some(Instant::now());
                    if manual {
                        self.log(
                            LogLevel::Info,
                            "core",
                            format!(
                                "установлена актуальная версия BLOKIROVKA v{}",
                                env!("CARGO_PKG_VERSION")
                            ),
                        );
                        self.publish();
                    }
                }
                Err(err) => {
                    if manual {
                        self.log(
                            LogLevel::Warn,
                            "core",
                            format!("не удалось проверить обновления: {err}"),
                        );
                        self.publish();
                    } else if self.app_update_retries < 4 {
                        self.app_update_retries += 1;
                        self.app_update_retry_at =
                            Some(Instant::now() + Duration::from_secs(8));
                    } else {
                        self.app_update_check = Some(Instant::now());
                    }
                }
            }
        }
        while let Ok(next) = self.app_update_rx.try_recv() {
            if let AppUpdateState::Available { ref version, .. } = next {
                if self.app_update.is_none() {
                    self.log(
                        LogLevel::Info,
                        "core",
                        format!("доступно обновление BLOKIROVKA v{version}"),
                    );
                }
            }
            self.app_update = Some(next);
            self.publish();
        }
        // Чужой VPN рядом: раз в 2 с смотрим, чей адаптер держит маршрут
        // по умолчанию. Свой TUN пропускаем - он и должен его держать.
        if self
            .foreign_check
            .map(|t| t.elapsed() >= Duration::from_secs(2))
            .unwrap_or(true)
        {
            self.foreign_check = Some(Instant::now());
            self.detect_foreign_vpn();
        }
        let warp_relevant = (self.cfg.auto.enabled
            || self.cfg.vpn.enabled_on_start
            || self.warp_connected)
            && (!self.cfg.dpi.enabled_on_start || self.dpi_started_at.is_some());
        if warp_relevant
            && self
                .last_warp_check
                .map(|t| t.elapsed() >= Duration::from_secs(30))
                .unwrap_or(true)
        {
            self.last_warp_check = Some(Instant::now());
            let prev = self.warp_connected;
            let (raw_warp, proxy_port) = tokio::task::spawn_blocking(|| {
                let connected = matches!(
                    crate::platform::warp::status(),
                    crate::platform::warp::WarpState::Connected
                );
                let mode = if connected {
                    crate::platform::warp::proxy_mode()
                } else {
                    None
                };
                (connected, mode)
            })
            .await
            .unwrap_or((prev, self.warp_proxy));
            if raw_warp != prev {
                self.warp_streak = self.warp_streak.saturating_add(1);
                if self.warp_streak >= 2 {
                    self.warp_streak = 0;
                    self.warp_connected = raw_warp;
                    self.warp_proxy = proxy_port;
                    if self.warp_connected {
                        self.log(
                            LogLevel::Warn,
                            "net",
                            match self.warp_proxy {
                                Some(p) => format!("обнаружен Cloudflare WARP (режим прокси :{p})"),
                                None => "обнаружен активный Cloudflare WARP (туннель) - Auto и VPN ждут".into(),
                            },
                        );
                    } else {
                        self.log(LogLevel::Info, "net", "Cloudflare WARP отключён");
                    }
                }
            } else {
                self.warp_streak = 0;
                if self.warp_connected {
                    self.warp_proxy = proxy_port;
                }
            }
        }

        // Следим как за встроенным dpi_native, так и за внешним winws.exe (Flowseal).
        if let Some((status, _)) = self.dpi.check_alive() {
            self.dpi_verify_at = None;
            let raw = self.collect_zapret_error(&status.to_string());
            self.handle_dpi_failure(&raw, "winws завершился").await;
        }
        // Обход DPI - поток внутри процесса: следим за его завершением.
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
                .unwrap_or_else(|| "поток обхода завершился".into());
            self.dpi_verify_at = None;
            self.handle_dpi_failure(&err, "Zapret остановился").await;
        }
        if self.vpn_xray.as_mut().is_some_and(|child| !child.is_running()) {
            self.stop_vpn().await;
            self.vpn.set(SubState::Error, "Xray завершился");
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(5));
        }
        if let Some((status, uptime)) = self.vpn.check_alive() {
            if let Some(mut child) = self.vpn_xray.take() {
                child.stop().await;
            }
            self.vpn_key = None;
            let delay = if uptime < Duration::from_secs(10) {
                Duration::from_secs(15)
            } else {
                Duration::from_secs(5)
            };
            self.vpn.retry_at = Some(Instant::now() + delay);
            self.log(
                LogLevel::Warn,
                "vpn",
                format!(
                    "sing-box завершился ({status}) - перезапуск через {} с",
                    delay.as_secs()
                ),
            );
        }
        // VPN перестал работать, а системный прокси остался - браузер ходил бы
        // в мёртвый порт и «интернет пропадал». Снимаем сразу.
        if self.sysproxy_on && self.vpn.info.state != SubState::Running {
            crate::platform::sysproxy::clear();
            crate::platform::sysproxy::clear_split_dns();
            self.sysproxy_on = false;
            self.log(LogLevel::Warn, "vpn", "VPN остановился - системный прокси снят");
        }
        // Rust-ядро - не процесс: следим за tokio-задачей, иначе статус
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

        self.poll_game().await;
        self.poll_running_apps();
        self.poll_app_updates();

        self.ensure_dpi().await;
        if self.cfg.auto.enabled
            && self.admin
            && !self.boot_bench_done
            && self.dpi.info.state == SubState::Running
            && self
                .dpi_started_at
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
            && !self.in_game()
            && self.online
            && !(self.cfg.vpn.enabled_on_start
                && (self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full))
        {
            self.boot_bench_done = true;
            let has_working = self
                .learned
                .network(&self.network)
                .is_some_and(|n| !n.working_strategies.is_empty());
            if !has_working {
                self.start_benchmark(false).await;
            }
        }
        self.ensure_vpn().await;
        self.ensure_tg().await;
        self.poll_traffic_counters();
        if self.vpn.info.state == SubState::Running && self.vpn_native.is_none() {
            self.ensure_vpn_traffic_task();
        } else if !self.vpn.info.state.is_running() {
            self.vpn_traffic_alive = false;
            self.vpn_traffic_gen.fetch_add(1, Ordering::Relaxed);
        }
        self.sweep_lists();
        self.poll_tg_health();
        self.ensure_sensor().await;
        self.poll_sensor().await;

        self.maybe_ping();
        self.poll_pings();
        self.poll_vpn_bg();
        self.poll_subs();
        self.maybe_probe();
        self.auto_decide().await;

        if self.learned_dirty && self.last_save.elapsed() > Duration::from_secs(45) {
            self.learned.prune(32);
            self.learned.save(&self.paths);
            self.learned_dirty = false;
            self.last_save = Instant::now();
        }

        if !(self.cfg.auto.enabled
            || self.cfg.vpn.enabled_on_start
            || self.cfg.dpi.enabled_on_start
            || self.cfg.tg.enabled_on_start)
            && !self.pings.is_empty()
        {
            self.pings.clear();
            self.pings.shrink_to_fit();
        }

        // Регулярно сбрасываем холодные страницы рабочего набора (нашего процесса и
        // BLOKIROVKA-VPN.exe), но НЕ во время игры и не чаще 60 с для VPN:
        // иначе EmptyWorkingSet выгружает горячие буферы UDP/TUN и даёт скачки пинга.
        let vpn_pid = self.vpn.child.as_ref().map(|c| c.pid).unwrap_or(0);
        let window_hidden = !self.window_visible.load(Ordering::Relaxed);
        let in_game = self.in_game();
        if !in_game && !self.probing && !self.bench.lock().view.running {
            let app_interval = if window_hidden {
                Duration::from_secs(12)
            } else {
                Duration::from_secs(30)
            };
            let trim_app_due = self.last_mem_trim.elapsed() >= app_interval;
            let trim_vpn_due =
                vpn_pid != 0 && self.last_vpn_trim.elapsed() >= Duration::from_secs(60);
            if trim_app_due || trim_vpn_due {
                if trim_app_due {
                    self.last_mem_trim = Instant::now();
                }
                if trim_vpn_due {
                    self.last_vpn_trim = Instant::now();
                }
                let child_pid = if trim_vpn_due { vpn_pid } else { 0 };
                tokio::task::spawn_blocking(move || {
                    if trim_app_due {
                        winapi::trim_memory();
                    }
                    if child_pid != 0 {
                        winapi::trim_process_memory(child_pid);
                    }
                });
            }
        }
    }

    // ─────────────────────────────────────── команды

    /// Возвращает true, если пора завершать работу.
    async fn handle(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::SetAuto(on) => {
                self.auto_enabled_set(on).await;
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
                                "WARP отключён - проверяю интернет заново"
                            },
                        );
                        self.last_probe = None;
                        self.probe_now();
                    }
                    Err(err) => self.log(LogLevel::Warn, "net", &format!("WARP: {err}")),
                }
            }
            Command::SelectServer(id) => {
                self.cancel_vpn_benchmark();
                if let Some(ref sid) = id {
                    if !self.servers.iter().any(|e| &e.id == sid) {
                        return false;
                    }
                    if self.cfg.vpn.selected_server.as_ref() == Some(sid)
                        && self.vpn.info.state.is_running()
                        && self.proxy_ok != Some(false)
                    {
                        return false;
                    }
                    self.vpn_bad_servers.remove(sid);
                }
                self.rollback = None;
                self.invalidate_probes();
                self.proxy_ok = None;
                self.vpn_fail_streak = 0;
                if self.vpn.child.is_some()
                    || self.vpn_native.is_some()
                    || self.vpn.info.state.is_running()
                    || self.vpn.info.state == SubState::Error
                {
                    self.vpn_switching = true;
                    self.vpn_start_seq = self.vpn_start_seq.max(2);
                }
                self.cfg.vpn.selected_server = id;
                self.vpn_key = None;
                self.vpn.retry_at = None;
                self.last_probe = None;
                self.save_config();
                self.log(LogLevel::Info, "vpn", "сервер переключён");
            }
            Command::SaveConfig(cfg) => self.apply_settings(*cfg).await,
            Command::SaveUiLayout {
                nav_collapsed,
                nav_width,
                window_width,
                window_height,
                window_maximized,
            } => {
                self.cfg.ui.nav_collapsed = nav_collapsed;
                self.cfg.ui.nav_width = nav_width;
                self.cfg.ui.window_width = window_width;
                self.cfg.ui.window_height = window_height;
                self.cfg.ui.window_maximized = window_maximized;
                self.save_config();
            }
            Command::RefreshSubscriptions => {
                self.refresh_subs(None);
            }
            Command::RefreshSubscription(id) => {
                self.refresh_subs(Some(id));
            }
            Command::AddSubscription(url) => self.add_subscription(url).await,
            Command::AddBatch(text) => self.add_batch(&text).await,
            Command::PingNow => {
                self.last_ping = None;
                self.maybe_ping();
            }
            Command::SetSubscriptionEnabled { id, enabled } => {
                if let Some(sub) = self.cfg.subscriptions.iter_mut().find(|s| s.id == id) {
                    sub.enabled = enabled;
                    self.rebuild_servers();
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
                        self.resolve_conflicts("маршрут VPN");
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
            Command::ClearSplitIps => {
                self.cfg.vpn.split_ips.clear();
                self.vpn_key = None;
                self.save_config();
                self.log(LogLevel::Info, "vpn", "список IP/подсетей для VPN очищен");
            }
            Command::RemoveSplitIp(ip) => {
                self.cfg.vpn.split_ips.retain(|x| x != &ip);
                self.vpn_key = None;
                self.save_config();
            }
            Command::AddSplitIp(raw) => {
                if let Some(ip) = normalize_ip_entry(&raw) {
                    if !self.cfg.vpn.split_ips.contains(&ip) {
                        self.cfg.vpn.split_ips.push(ip.clone());
                        self.vpn_key = None;
                        self.save_config();
                        self.log(
                            LogLevel::Info,
                            "vpn",
                            format!("адрес {ip} добавлен в маршрут VPN"),
                        );
                    }
                }
            }
            Command::ClearSplitProcesses => {
                self.cfg.vpn.split_processes.clear();
                self.vpn_key = None;
                self.save_config();
                self.log(LogLevel::Info, "vpn", "список приложений для VPN очищен");
            }
            Command::RemoveSplitProcess(proc_name) => {
                self.cfg.vpn.split_processes.retain(|x| x != &proc_name);
                self.vpn_key = None;
                self.save_config();
            }
            Command::AddSplitProcess(raw) => {
                if let Some(proc_name) = normalize_process_entry(&raw) {
                    if !self.cfg.vpn.split_processes.iter().any(|p| p.eq_ignore_ascii_case(&proc_name)) {
                        self.cfg.vpn.split_processes.push(proc_name.clone());
                        self.resolve_conflicts("приложения VPN");
                        self.vpn_key = None;
                        self.save_config();
                        self.log(
                            LogLevel::Info,
                            "vpn",
                            format!("приложение {proc_name} добавлено в маршрут VPN"),
                        );
                    }
                }
            }
            Command::ClearBypassProcesses => {
                self.cfg.vpn.bypass_processes.clear();
                self.vpn_key = None;
                self.save_config();
                self.log(LogLevel::Info, "vpn", "список исключений программ очищен");
            }
            Command::RemoveBypassProcess(proc_name) => {
                self.cfg.vpn.bypass_processes.retain(|x| !x.eq_ignore_ascii_case(&proc_name));
                self.vpn_key = None;
                self.save_config();
            }
            Command::AddBypassProcess(raw) => {
                if let Some(proc_name) = normalize_process_entry(&raw) {
                    if !self.cfg.vpn.bypass_processes.iter().any(|p| p.eq_ignore_ascii_case(&proc_name)) {
                        self.cfg.vpn.bypass_processes.push(proc_name.clone());
                        self.resolve_conflicts("исключения программ");
                        self.vpn_key = None;
                        self.save_config();
                        self.log(
                            LogLevel::Info,
                            "vpn",
                            format!("приложение {proc_name} добавлено в исключения (мимо VPN)"),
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
            Command::UpdateZapret => {
                // Обновляем файлы пакета: сначала останавливаем winws, чтобы
                // его бинарник не был занят.
                self.stop_dpi().await;
                self.spawn_install(download::Component::Flowseal);
            }
            Command::EnableDoH => {
                if !self.admin {
                    self.log(
                        LogLevel::Warn,
                        "dns",
                        "для включения DoH нужны права администратора",
                    );
                } else {
                    match tokio::task::spawn_blocking(crate::platform::sysproxy::enable_windows_doh).await {
                        Ok(Ok(msg)) => {
                            self.set_auto_action("DoH включён (1.1.1.1)");
                            self.log(LogLevel::Info, "dns", msg);
                        }
                        Ok(Err(err)) => {
                            self.log(LogLevel::Warn, "dns", format!("не удалось включить DoH: {err}"));
                        }
                        Err(e) => {
                            self.log(LogLevel::Warn, "dns", format!("сбой задачи DoH: {e}"));
                        }
                    }
                }
            }
            Command::CheckAppUpdate { manual } => {
                if manual
                    || (self.app_update.is_none()
                        && self
                            .app_update_check
                            .map(|t| t.elapsed() >= Duration::from_secs(120))
                            .unwrap_or(true))
                {
                    self.check_app_update(manual);
                }
            }
            Command::DownloadAppUpdate => {
                self.start_app_update_download();
            }
            Command::RestartForAppUpdate => {
                self.apply_app_update_and_restart().await;
            }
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
                            &format!("{}: Zapret не справился - включаю VPN", service.title),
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
            Command::CancelBenchmark => self.cancel_benchmark(),
            Command::VpnBenchmark => self.start_vpn_benchmark().await,
            Command::CancelVpnBenchmark => self.cancel_vpn_benchmark(),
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
                    // Экран закрыт - освобождаем дескрипторы PDH и список процессов.
                    self.metrics = Default::default();
                    self.sampler.release();
                }
            }
            Command::Shutdown => {
                self.shutting_down = true;
                return true;
            }
        }
        false
    }

    async fn auto_enabled_set(&mut self, on: bool) {
        self.cfg.auto.enabled = on;
        if !on {
            self.rollback = None;
        }
        self.last_probe = None;
        self.cooldown_until = None;
        self.last_warp_check = None;
        self.dpi_demand_until = None;
        self.vpn_demand_until = None;
        self.vpn_hold_until = None;
        if on {
            self.dpi_blocked_for = None;
        }
        self.log(
            LogLevel::Info,
            "auto",
            if on { "авто включено (по требованию)" } else { "авто выключено" },
        );
        if on {
            self.manual_mute_vpn = false;
            self.manual_mute_dpi = false;
            self.manual_mute_tg = false;
            self.auto_dpi_active = false;
            self.auto_vpn_active = false;
            self.save_config();
            self.last_app_poll = None;
            self.poll_running_apps();
            self.ensure_sensor().await;
            self.ensure_dpi().await;
            self.ensure_tg().await;
            self.probe_now();
        } else {
            self.manual_mute_vpn = false;
            self.manual_mute_dpi = false;
            self.manual_mute_tg = false;
            // Выключение «Автоматически» не трогает уже работающие службы
            // (VPN/Zapret/TgWsProxy): Auto лишь перестаёт принимать новые решения.
            self.auto_dpi_active = false;
            self.auto_vpn_active = false;
            self.tg_auto_started = false;
            self.tg_gone_since = None;
            self.save_config();
            self.ensure_sensor().await;
        }
    }

    fn reset_discord_stale_sockets(&self) {
        if !self.admin {
            return;
        }
        tokio::task::spawn_blocking(|| {
            let pids = winapi::running_pids_matching(&[
                "discord.exe",
                "discordptb.exe",
                "discordcanary.exe",
            ]);
            if !pids.is_empty() {
                let closed = sensor::reset_process_tcp_port(&pids, 443);
                if closed > 0 {
                    tracing::info!("discord: сброшено {closed} зависших TCP:443 сокетов для мгновенного переподключения");
                }
            }
        });
    }

    fn want_vpn_set(&mut self, on: bool) {
        if on && self.effective_server().is_none() {
            self.cfg.vpn.enabled_on_start = false;
            self.manual_mute_vpn = false;
            self.auto_vpn_active = false;
            self.vpn_demand_until = None;
            self.vpn.retry_at = None;
            let detail = if self.cfg.servers.is_empty() {
                "Добавьте подписку или сервер VPN"
            } else {
                "В подписке только заглушки - обновите её"
            };
            self.vpn.set(SubState::Off, detail);
            self.log(LogLevel::Warn, "vpn", detail);
            return;
        }
        let desired_mute = !on && self.cfg.auto.enabled;
        let same_target = self.cfg.vpn.enabled_on_start == on && self.manual_mute_vpn == desired_mute;
        if same_target
            && ((on && (self.vpn.child.is_some() || self.vpn.info.state.is_running() || self.vpn.info.state == SubState::Starting))
                || (!on && self.vpn.child.is_none() && self.vpn.info.state == SubState::Off))
        {
            return;
        }
        self.cfg.vpn.enabled_on_start = on;
        self.manual_mute_vpn = desired_mute;
        self.auto_vpn_active = false;
        self.vpn_demand_until = None;
        if on {
            self.vpn_start_seq = 0;
            self.vpn.retry_at = None;
            self.vpn_switching = false;
        }
        if !on {
            self.vpn_hold_until = None;
            self.vpn_reconnect = false;
        }
        self.vpn_key = None;
        self.settling_until = Some(Instant::now() + Duration::from_secs(5));
        self.invalidate_probes();
        // Перед запуском VPN важно знать, не забрал ли маршруты WARP.
        if on {
            self.last_warp_check = None;
            self.refresh_discord_sockets = true;
        }
        if !on {
            // Auto - независимый режим: выключение VPN не должно его сбрасывать,
            // иначе следующая же проверка снова включит нужный обход.
            self.log(LogLevel::Info, "vpn", "VPN выключен вручную");
        }
        self.save_config();
    }

    fn want_dpi_set(&mut self, on: bool) {
        let desired_mute = !on && self.cfg.auto.enabled;
        let same_target = self.cfg.dpi.enabled_on_start == on && self.manual_mute_dpi == desired_mute;
        let dpi_alive = self.dpi_native.as_ref().is_some_and(|h| !h.is_finished());
        if same_target
            && ((on && (dpi_alive || self.dpi.info.state.is_running() || self.dpi.info.state == SubState::Starting))
                || (!on && self.dpi_native.is_none() && self.dpi.info.state == SubState::Off))
        {
            return;
        }
        self.cfg.dpi.enabled_on_start = on;
        self.manual_mute_dpi = desired_mute;
        if on {
            self.dpi_blocked_for = None;
            self.refresh_discord_sockets = true;
        }
        self.auto_dpi_active = false;
        self.dpi_demand_until = None;
        self.dpi_key = None;
        self.dpi.retry_at = None;
        self.dpi_fail_streak = 0;
        self.dpi_rotations = 0;
        self.dpi_switching = None;
        self.settling_until = Some(Instant::now() + Duration::from_secs(5));
        self.invalidate_probes();
        if !on {
            self.log(LogLevel::Info, "zapret", "Zapret выключен вручную");
        }
        self.save_config();
    }

    fn want_tg_set(&mut self, on: bool) {
        self.cfg.tg.enabled_on_start = on;
        self.manual_mute_tg = !on && self.cfg.auto.enabled;
        self.tg_auto_started = false;
        self.tg_gone_since = None;
        self.tg_key = None;
        self.tg.retry_at = None;
        self.settling_until = Some(Instant::now() + Duration::from_secs(4));
        self.invalidate_probes();
        self.save_config();
    }

    async fn apply_settings(&mut self, mut incoming: AppConfig) {
        let old = self.cfg.clone();
        incoming.version = crate::core::config::CONFIG_VERSION;
        // Данными о серверах и обучении владеет движок.
        incoming.servers = old.servers.clone();
        incoming.subscriptions = old.subscriptions.clone();
        incoming.vpn.split_domains = old.vpn.split_domains.clone();
        incoming.vpn.split_ips = old.vpn.split_ips.clone();
        incoming.vpn.split_processes = old.vpn.split_processes.clone();
        incoming.vpn.bypass_processes = old.vpn.bypass_processes.clone();
        incoming.vpn.selected_server = old.vpn.selected_server.clone();
        incoming.dpi.best_by_network = old.dpi.best_by_network.clone();
        incoming.auto.last_network = old.auto.last_network.clone();
        if incoming.tg.secret.len() != 32
            || !incoming.tg.secret.chars().all(|c| c.is_ascii_hexdigit())
        {
            incoming.tg.secret = old.tg.secret.clone();
        }
        // Включённость подсистем и Auto - состояние движка, а не черновика UI.
        // Иначе сохранение любой настройки выключало Zapret/VPN, которые Auto
        // успел поднять (жалоба «Zapret взял и выключился»).
        incoming.auto.enabled = old.auto.enabled;
        incoming.vpn.enabled_on_start = old.vpn.enabled_on_start;
        incoming.dpi.enabled_on_start = old.dpi.enabled_on_start;
        incoming.tg.enabled_on_start = old.tg.enabled_on_start;

        let autostart_changed = incoming.ui.autostart != old.ui.autostart
            || incoming.ui.fast_autostart != old.ui.fast_autostart;
        let elevation_changed =
            incoming.ui.always_admin != old.ui.always_admin || autostart_changed;

        if incoming.vpn.socks_direct_port != old.vpn.socks_direct_port
            || incoming.vpn.socks_proxy_port != old.vpn.socks_proxy_port
        {
            self.prober =
                Prober::new(incoming.vpn.socks_direct_port, incoming.vpn.socks_proxy_port);
        }
        if incoming.vpn.local_port != old.vpn.local_port {
            self.vpn_key = None;
        }
        if self.flowseal_pack.is_none() {
            if let Some(ref mut id) = incoming.dpi.strategy {
                *id = normalize_strategy_id(id);
            }
        }
        if incoming.dpi.strategy != old.dpi.strategy
            || incoming.dpi.custom_args != old.dpi.custom_args
            || incoming.dpi.ai_bypass != old.dpi.ai_bypass
            || incoming.dpi.block_quic != old.dpi.block_quic
            || incoming.dpi.ipset_mode != old.dpi.ipset_mode
            || incoming.dpi.game_filter != old.dpi.game_filter
            || incoming.dpi.youtube_ws != old.dpi.youtube_ws
        {
            // Не рвём Zapret на каждый тумблер: настройки применяются одним
            // перезапуском, когда пачка правок утихла (см. ensure_dpi).
            self.dpi_cfg_changed_at = Some(Instant::now());
            self.dpi.retry_at = None;
            if incoming.dpi.strategy != old.dpi.strategy {
                self.dpi_strategy = incoming.dpi.strategy.clone();
                if let Some(name) = incoming
                    .dpi
                    .strategy
                    .as_deref()
                    .and_then(dpi_native::profile)
                    .map(|p| p.name)
                {
                    if self.dpi.info.state == SubState::Running {
                        self.dpi.info.detail = format!("профиль {name}");
                    }
                }
            }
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
            if incoming.tg.use_cfproxy != old.tg.use_cfproxy {
                self.tg_direct_ok = None;
                self.last_tg_probe = None;
            }
        }

        self.cfg = incoming;
        self.resolve_conflicts("настройки");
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
        let fast = self.cfg.ui.fast_autostart;
        let runtime = self.paths.runtime.clone();
        std::thread::spawn(move || crate::platform::autostart::ensure(fast, &runtime));
    }

    /// Одноразовая настройка: при запуске с правами создаём задачу
    /// Планировщика, чтобы следующие запуски тоже были с правами, но без UAC,
    /// а при включённом быстром автозапуске - ставим `LogonTrigger` (Priority 4).
    fn sync_elevation(&self) {
        let enabled = self.cfg.ui.always_admin;
        let autostart = self.cfg.ui.autostart;
        let fast = autostart && self.cfg.ui.fast_autostart;
        let admin = self.admin;
        let runtime = self.paths.runtime.clone();
        let ready = crate::platform::elevate::is_ready(&runtime);
        let fast_ready = crate::platform::elevate::is_fast_ready(&runtime);

        std::thread::spawn(move || {
            if admin && enabled {
                if !crate::platform::elevate::task_is_current(&runtime) {
                    if let Err(err) = crate::platform::elevate::install_launch_task(&runtime) {
                        tracing::warn!("постоянный запуск с правами: {err:#}");
                    }
                }
            } else if !enabled && ready {
                if let Err(err) = crate::platform::elevate::remove_launch_task(&runtime) {
                    tracing::warn!("не удалось выключить постоянный запуск с правами: {err:#}");
                }
            }

            if fast {
                if admin {
                    if !crate::platform::elevate::fast_task_is_current(&runtime) {
                        if let Err(err) =
                            crate::platform::elevate::install_fast_autostart_task(&runtime)
                        {
                            tracing::warn!("быстрый автозапуск: {err:#}");
                        }
                    }
                    crate::platform::autostart::ensure(true, &runtime);
                }
            } else {
                if fast_ready {
                    if let Err(err) =
                        crate::platform::elevate::remove_fast_autostart_task(&runtime)
                    {
                        tracing::warn!("не удалось выключить быстрый автозапуск: {err:#}");
                    }
                }
                let res = if autostart {
                    crate::platform::autostart::enable()
                } else {
                    crate::platform::autostart::disable()
                };
                if let Err(err) = res {
                    tracing::warn!("автозапуск: {err}");
                }
            }
        });
    }

    // ─────────────────────────────────────── подписки и серверы

    fn rebuild_servers(&mut self) {
        let mut parsed = Vec::new();
        for s in self.cfg.servers.iter().filter(|s| server_enabled(&self.cfg, s)) {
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
        let ids: HashSet<_> = parsed.iter().map(|e| e.id.as_str()).collect();
        self.pings.retain(|id, _| ids.contains(id.as_str()));
        self.vpn_bad_servers.retain(|id, _| ids.contains(id.as_str()));
        self.servers = parsed;
        let selected_exists = self
            .cfg
            .vpn
            .selected_server
            .as_ref()
            .map(|id| self.servers.iter().any(|e| &e.id == id))
            .unwrap_or(false);
        if !selected_exists {
            self.invalidate_probes();
            self.rollback = None;
            self.cfg.vpn.selected_server = self
                .servers
                .iter()
                .find(|e| {
                    !self.is_server_bad(&e.id) && !crate::util::server_is_whitelist(&e.parsed.name)
                })
                .or_else(|| self.servers.first())
                .map(|e| e.id.clone());
            if self.vpn.child.is_some() || self.vpn.info.state.is_running() {
                self.vpn_switching = true;
                self.vpn_start_seq = self.vpn_start_seq.max(2);
            }
            self.vpn_key = None;
        }
    }

    fn is_server_bad(&self, id: &str) -> bool {
        self.vpn_bad_servers
            .get(id)
            .map(|until| *until > Instant::now())
            .unwrap_or(false)
    }

    fn is_discord_voice_domain(domain: &str) -> bool {
        Self::domain_matches(domain, "discord.media")
            || Self::domain_matches(domain, "discordapp.net")
            || Self::domain_matches(domain, "discord.gg")
    }

    fn is_kittytune_audio_domain(domain: &str) -> bool {
        Self::KITTYTUNE_DOMAINS
            .iter()
            .any(|d| Self::domain_matches(domain, d))
    }

    fn is_soundcloud_domain(domain: &str) -> bool {
        ["soundcloud.com", "sndcdn.com", "soundcloud.cloud"]
            .iter()
            .any(|d| Self::domain_matches(domain, d))
    }

    /// Убирает из сохранённых автомаршрутов широкие корневые домены
    /// инфраструктуры (google.com, cloudflare.com, github.com, steampowered.com,
    /// bing.com), голосовой/демковый Discord (чтобы голос шёл только через Zapret),
    /// аудио-домены KittyTune из исключений Zapret и служебный шум (FakeTLS kws*.co.uk).
    fn sanitize_split_domains(&mut self) {
        let before = self.cfg.vpn.split_domains.len()
            + self.cfg.dpi.hostlist_extra.len()
            + self.cfg.dpi.hostlist_exclude.len();
        self.cfg.vpn.split_domains.retain(|d| {
            !is_core_infra_domain(d)
                && !is_sensor_noise_domain(d)
                && !Self::is_discord_voice_domain(d)
                && !(self.cfg.auto.prefer_zapret && Self::is_kittytune_audio_domain(d))
        });
        self.cfg.dpi.hostlist_exclude.retain(|d| {
            !is_core_infra_domain(d)
                && !is_sensor_noise_domain(d)
                && !Self::is_kittytune_audio_domain(d)
        });
        self.cfg
            .dpi
            .hostlist_extra
            .retain(|d| !is_core_infra_domain(d) && !is_sensor_noise_domain(d));
        let prefer_zapret = self.cfg.auto.prefer_zapret;
        if let Some(net) = self.learned.networks.get_mut(&self.network) {
            net.vpn_domains.retain(|d| {
                !is_core_infra_domain(d)
                    && !is_sensor_noise_domain(d)
                    && !Self::is_discord_voice_domain(d)
                    && !(prefer_zapret && Self::is_soundcloud_domain(d))
            });
        }
        let after = self.cfg.vpn.split_domains.len()
            + self.cfg.dpi.hostlist_extra.len()
            + self.cfg.dpi.hostlist_exclude.len();
        if after != before {
            self.save_config();
            self.learned_dirty = true;
        }
    }

    fn best_ping_server(&self) -> Option<String> {
        let half_dead = |id: &str| {
            self.learned
                .network(&self.network)
                .and_then(|n| n.vpn_server_notes.get(id))
                .is_some_and(|note| {
                    note.starts_with("не открыл")
                        || note.starts_with("частично")
                        || note.starts_with("таймаут")
                        || note.starts_with("прокси не")
                })
        };
        let healthy = self
            .servers
            .iter()
            .filter(|e| !e.parsed.is_placeholder() && !self.is_server_bad(&e.id) && !half_dead(&e.id))
            .filter_map(|e| {
                self.pings
                    .get(&e.id)
                    .copied()
                    .flatten()
                    .map(|p| (e.id.clone(), crate::util::server_rank(&e.parsed.name, p)))
            })
            .min_by_key(|(_, rank)| *rank)
            .map(|(id, _)| id);
        if healthy.is_some() {
            return healthy;
        }
        self.servers
            .iter()
            .filter(|e| !e.parsed.is_placeholder() && !self.is_server_bad(&e.id))
            .filter(|e| !crate::util::server_is_whitelist(&e.parsed.name))
            .map(|e| e.id.clone())
            .next()
            .or_else(|| {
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
            })
    }

    /// Переключает VPN на следующий живой не-RU/не-белый сервер, когда текущий
    /// не пропускает трафик по proxy-пробам.
    fn failover_vpn_server(&mut self) -> bool {
        // Чужой VPN держит маршрут: любые узлы будут «мёртвыми», перебор
        // бессмыслен и только дёргает систему.
        if !self.cfg.auto.enabled || self.foreign_vpn.is_some() {
            return false;
        }
        let current = match self.effective_server() {
            Some(e) => (e.id.clone(), crate::util::display_name(&e.parsed.name)),
            None => return false,
        };
        let now = Instant::now();
        self.vpn_bad_servers.retain(|_, until| *until > now);

        let proven = self.recent_vpn_ranking();
        let next = self
            .servers
            .iter()
            .filter(|e| {
                !e.parsed.is_placeholder()
                    && e.id != current.0
                    && !self.is_server_bad(&e.id)
            })
            .min_by_key(|e| {
                let whitelist_penalty = if crate::util::server_is_whitelist(&e.parsed.name) {
                    100_000u64
                } else {
                    0
                };
                let ping_score = self
                    .pings
                    .get(&e.id)
                    .copied()
                    .flatten()
                    .unwrap_or(500);
                let rank = proven.iter().position(|id| id == &e.id).unwrap_or(usize::MAX);
                (rank, whitelist_penalty + ping_score)
            })
            .map(|e| (e.id.clone(), crate::util::display_name(&e.parsed.name)));

        let Some((next_id, next_name)) = next else {
            return false;
        };
        self.vpn_bad_servers
            .insert(current.0.clone(), now + Duration::from_secs(300));
        self.invalidate_probes();
        // Не ставим автооткат обратно на только что забракованный узел.
        self.rollback = None;
        self.cfg.vpn.selected_server = Some(next_id);
        self.vpn_key = None;
        self.vpn_switching = true;
        self.vpn_start_seq = self.vpn_start_seq.max(2);
        self.vpn.retry_at = None;
        self.proxy_ok = None;
        self.vpn_fail_streak = 0;
        self.last_probe = None;
        self.save_config();
        self.log(
            LogLevel::Warn,
            "vpn",
            format!(
                "сервер «{}» не пропускает трафик - переключаюсь на «{}»",
                current.1, next_name
            ),
        );
        let clean_next = crate::util::strip_emoji(&next_name).trim().to_string();
        let shown_next = if clean_next.is_empty() { &next_name } else { &clean_next };
        self.set_auto_action(format!("Сервер {shown_next}"));
        true
    }

    /// Сайты, которые Авто ведёт через VPN, сейчас не открываются:
    /// узел жив, но не подходит - жёлтый «подключено не всё».
    fn vpn_sites_failing(&self) -> bool {
        use crate::core::health::HealthLevel;
        self.health.snapshot().iter()
            .any(|s| {
                matches!(s.level, HealthLevel::Down | HealthLevel::Degraded)
                    && targets::by_id(&s.id)
                        .map(|svc| {
                            svc.group == targets::Group::Ai
                                || matches!(svc.id, "spotify" | "instagram" | "netflix")
                        })
                        .unwrap_or(false)
            })
    }

    /// Есть ли узел, который Авто ещё не браковал в этом заходе.
    fn has_untried_vpn_server(&self) -> bool {
        let current = self.cfg.vpn.selected_server.as_deref();
        self.servers.iter().any(|e| {
            !e.parsed.is_placeholder() && Some(e.id.as_str()) != current && !self.is_server_bad(&e.id)
        })
    }

    /// Свежая проверка сайтов на этой сети важнее разницы в пинге.
    fn recent_vpn_ranking(&self) -> &[String] {
        self.learned.network(&self.network)
            .filter(|net| net.vpn_benchmarked_unix.is_some_and(|at| {
                (crate::util::now_unix() as u64).saturating_sub(at) < 3600
            }))
            .map(|net| net.working_vpn_servers.as_slice()).unwrap_or_default()
    }

    /// Пинг применяется только перед подключением и только в Авто.
    fn should_switch_server(&self, best: &str) -> bool {
        if !self.cfg.auto.enabled || !self.cfg.vpn.auto_select_best
            || self.vpn.info.state != SubState::Off || self.cfg.vpn.enabled_on_start
            || self.pings.get(best).copied().flatten().is_none() || self.is_server_bad(best)
        {
            return false;
        }
        let Some(current) = self.cfg.vpn.selected_server.as_deref() else {
            return true;
        };
        if current == best || self.recent_vpn_ranking().iter().any(|id| id == current) {
            return false;
        }
        if self.is_server_bad(current) {
            return true;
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
                if !entry.parsed.is_placeholder()
                    && (!self.cfg.auto.enabled || !self.is_server_bad(&entry.id))
                {
                    return Some(entry);
                }
            }
        }
        if let Some(best) = self.best_ping_server() {
            if let Some(entry) = self.servers.iter().find(|e| e.id == best) {
                return Some(entry);
            }
        }
        self.servers
            .iter()
            .find(|e| !e.parsed.is_placeholder() && !crate::util::server_is_whitelist(&e.parsed.name))
            .or_else(|| self.servers.iter().find(|e| !e.parsed.is_placeholder()))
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
        self.rebuild_servers();
        self.save_config();
        self.log(LogLevel::Info, "subs", "подписка удалена");
    }

    fn add_parsed_server(&mut self, parsed: subscription::ParsedServer) -> bool {
        let raw = parsed.raw_link.clone();
        if self.cfg.servers.iter().any(|s| s.raw_link == raw) {
            return false;
        }
        let id = crate::util::sha256_hex(raw.as_bytes())[..16].to_string();
        self.cfg.servers.push(crate::core::config::ServerEntry {
            id: id.clone(),
            name: parsed.name.clone(),
            protocol: parsed.protocol.as_str().to_string(),
            host: parsed.host.clone(),
            port: parsed.port,
            raw_link: raw,
            subscription_id: None,
            added_at: crate::util::now_rfc3339(),
        });
        if self.cfg.vpn.selected_server.is_none() {
            self.cfg.vpn.selected_server = Some(id);
        }
        self.log(
            LogLevel::Info,
            "vpn",
            format!(
                "сервер добавлен: {}",
                crate::util::display_name(&parsed.name)
            ),
        );
        true
    }

    fn add_link(&mut self, link: &str) {
        let link = link.trim();
        match subscription::parse_link(link) {
            Ok(parsed) => {
                if !self.add_parsed_server(parsed) {
                    self.log(LogLevel::Warn, "vpn", "этот сервер уже есть в списке");
                    return;
                }
                self.rebuild_servers();
                self.save_config();
                self.last_ping = None;
            }
            Err(err) => self.log(LogLevel::Error, "vpn", format!("не удалось разобрать ссылку: {err}")),
        }
    }

    async fn add_batch(&mut self, text: &str) {
        let (subs, outcome) = subscription::parse_batch(text);
        let mut added = 0usize;
        for s in outcome.servers {
            if self.add_parsed_server(s) {
                added += 1;
            }
        }
        if added > 0 {
            self.rebuild_servers();
            self.save_config();
            self.last_ping = None;
        }
        for err in outcome.errors {
            self.log(LogLevel::Warn, "vpn", format!("импорт: {err}"));
        }
        for url in subs {
            self.add_subscription(url).await;
        }
    }

    fn remove_server(&mut self, id: &str) {
        self.cfg.servers.retain(|s| s.id != id);
        if self.cfg.vpn.selected_server.as_deref() == Some(id) {
            self.cfg.vpn.selected_server = None;
        }
        self.pings.remove(id);
        self.rebuild_servers();
        self.save_config();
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
        for sub in subs {
            if !self.subs_pending.insert(sub.id.clone()) {
                continue;
            }
            let tx = self.subs_tx.clone();
            let client = client.clone();
            let slots = self.subs_slots.clone();
            tokio::spawn(async move {
                let Ok(_slot) = slots.acquire().await else { return };
                let result = fetch_subscription(&client, &sub).await;
                let _ = tx.send((sub.id, result));
            });
        }
    }

    fn poll_subs(&mut self) {
        let mut changed = false;
        let mut updated = false;
        while let Ok((id, result)) = self.subs_rx.try_recv() {
            self.subs_pending.remove(&id);
            let Some(entry) = self.cfg.subscriptions.iter_mut().find(|s| s.id == id && s.enabled) else {
                continue;
            };
            changed = true;
            let name = entry.name.clone();
            match result {
                Ok(fetched) => {
                    let count = fetched.servers.len();
                    entry.updated_at = Some(crate::util::now_rfc3339());
                    entry.upload = fetched.info.upload;
                    entry.download = fetched.info.download;
                    entry.total = fetched.info.total;
                    entry.expire_unix = fetched.info.expire_unix;
                    entry.last_error = None;
                    replace_subscription_servers(&mut self.cfg, &id, fetched.servers);
                    updated = true;
                    self.log(LogLevel::Info, "subs", format!("«{name}»: серверов {count}"));
                }
                Err(err) => {
                    entry.last_error = Some(err.clone());
                    self.log(LogLevel::Error, "subs", format!("«{name}»: {err}"));
                }
            }
        }
        if updated {
            self.rebuild_servers();
            self.last_ping = None;
            self.maybe_ping();
        }
        if changed {
            self.save_config();
        }
    }

    // ─────────────────────────────────────── игры и пробы

    async fn poll_minecraft_servers(&mut self) {
        let mut need_vpn_refresh = false;
        let mut reset_ports: Vec<u16> = Vec::new();
        while let Ok((ip, port, blocked)) = self.mc_probe_rx.try_recv() {
            if !blocked {
                continue;
            }
            let cidr = format!("{ip}/32");
            if !self.cfg.vpn.split_ips.iter().any(|x| x == &cidr) {
                self.cfg.vpn.split_ips.push(cidr.clone());
                self.cfg.vpn.mode = VpnMode::Split;
                self.cfg.vpn.enabled_on_start = true;
                self.save_config();
                self.log(
                    LogLevel::Warn,
                    "minecraft",
                    format!(
                        "сервер {ip}:{port} не отвечает напрямую — переводим {cidr} в точечный туннель"
                    ),
                );
                need_vpn_refresh = true;
                if !reset_ports.contains(&port) {
                    reset_ports.push(port);
                }
            }
        }
        if need_vpn_refresh {
            self.ensure_vpn().await;
            let pids = winapi::running_pids_matching(&["javaw.exe", "Minecraft.exe"]);
            for port in reset_ports {
                sensor::reset_process_tcp_port(&pids, port);
            }
        }
        if !self.admin || !self.cfg.auto.enabled || !self.cfg.auto.escalate_to_vpn {
            return;
        }
        if winapi::running_pids_matching(&["javaw.exe", "Minecraft.exe"]).is_empty() {
            return;
        }
        let now = Instant::now();
        self.mc_probed
            .retain(|_, at| now.duration_since(*at) < Duration::from_secs(300));
        for (ip, port) in sensor::process_tcp_remotes(&["javaw.exe", "Minecraft.exe"]) {
            let cidr = format!("{ip}/32");
            if self.cfg.vpn.split_ips.iter().any(|x| x == &cidr) {
                continue;
            }
            if self
                .mc_probed
                .get(&(ip, port))
                .map(|at| now.duration_since(*at) < Duration::from_secs(60))
                .unwrap_or(false)
            {
                continue;
            }
            self.mc_probed.insert((ip, port), now);
            let tx = self.mc_probe_tx.clone();
            tokio::spawn(async move {
                let blocked = probe_minecraft_blocked(ip, port).await;
                let _ = tx.send((ip, port, blocked));
            });
        }
    }

    fn in_game(&self) -> bool {
        self.game.active || self.game_proc_alive
    }

    async fn poll_game(&mut self) {
        if self
            .last_game_poll
            .map(|t| t.elapsed() < Duration::from_secs(2))
            .unwrap_or(false)
        {
            return;
        }
        self.last_game_poll = Some(Instant::now());
        let prev_in_game = self.in_game();
        let info = winapi::foreground_info();
        let status = gamemode::evaluate(info.as_ref(), &self.cfg.auto.game_mode);
        if status.active
            && !status.process.is_empty()
            && !self
                .cfg
                .vpn
                .bypass_processes
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&status.process))
        {
            self.cfg.vpn.bypass_processes.push(status.process.clone());
            self.save_config();
        }
        self.game = status;

        let mut watched_procs: Vec<&str> = self
            .cfg
            .auto
            .game_mode
            .processes
            .iter()
            .map(|s| s.as_str())
            .collect();
        for extra in [
            "FortniteClient-Win64-Shipping.exe",
            "FortniteClient-Win64-Shipping_EAC_EOS.exe",
            "FortniteClient-Win64-Shipping_BE.exe",
            "EasyAntiCheat_EOS.exe",
            "EasyAntiCheat.exe",
            "BEService.exe",
        ] {
            if !watched_procs.iter().any(|p| p.eq_ignore_ascii_case(extra)) {
                watched_procs.push(extra);
            }
        }
        let game_proc_alive = self.cfg.auto.game_mode.enabled
            && !winapi::running_pids_matching(&watched_procs).is_empty();
        self.game_proc_alive = game_proc_alive;
        self.poll_minecraft_servers().await;
        let now_in_game = self.in_game();
        if now_in_game != prev_in_game {
            self.log(
                LogLevel::Info,
                "auto",
                if now_in_game {
                    if self.game.active {
                        format!("{} - пробы приостановлены", self.game.describe())
                    } else {
                        "игровой режим: активен процесс игры - пробы приостановлены".into()
                    }
                } else {
                    "игровой режим завершён".into()
                },
            );
            // Если Zapret ждал закрытия игры/античита для безопасной выгрузки
            // залипшего WinDivert - сбрасываем backoff и поднимаем сразу.
            if !now_in_game
                && self.cfg.dpi.enabled_on_start
                && self.dpi.info.state != SubState::Running
            {
                self.dpi_fail_streak = 0;
                self.dpi.retry_at = None;
            }
        }

        // Во время игры (включая alt-tab) держим сенсор выключенным, чтобы WinDivert
        // FLOW/NETWORK-фильтр и автопробы не создавали скачков пинга и FWP_E_IN_USE.
        if self.in_game() && self.sensor.is_some() {
            if let Some(s) = self.sensor.take() {
                let _ = tokio::task::spawn_blocking(move || s.stop()).await;
                self.log(LogLevel::Info, "sensor", "сенсор приостановлен на время игры");
            }
        }

        if self.game.active && self.cfg.auto.game_mode.relax_dpi {
            self.game_resume_at = None;
            if !self.dpi_paused_for_game {
                let dpi_running = self.dpi_native.is_some()
                    || self.dpi.child.is_some()
                    || self.dpi.info.state != SubState::Off;
                if dpi_running {
                    let anti_flap = self
                        .game_dpi_paused_at
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(10));
                    if !anti_flap {
                        self.game_dpi_paused_at = Some(Instant::now());
                        self.dpi_paused_for_game = true;
                        self.stop_dpi().await;
                        self.dpi.set(SubState::Paused, "пауза в игре");
                        self.log(
                            LogLevel::Info,
                            "auto",
                            "игровой режим: WinDivert временно снят для стабильности античита и пинга",
                        );
                    }
                }
            }
        } else if self.dpi_paused_for_game {
            if !self.cfg.auto.game_mode.enabled || !self.cfg.auto.game_mode.relax_dpi || !self.in_game() {
                let ready_at = if !self.cfg.auto.game_mode.relax_dpi {
                    Instant::now()
                } else {
                    *self
                        .game_resume_at
                        .get_or_insert_with(|| Instant::now() + Duration::from_secs(10))
                };
                if Instant::now() >= ready_at {
                    self.dpi_paused_for_game = false;
                    self.game_resume_at = None;
                    self.game_dpi_paused_at = Some(Instant::now());
                    self.dpi_key = None;
                    self.dpi.retry_at = None;
                    // Даём Zapret успеть открыть WinDivert раньше сенсора (без -2144206838).
                    self.sensor_retry_at = Some(Instant::now() + Duration::from_secs(5));
                    if self.cfg.dpi.enabled_on_start {
                        self.log(
                            LogLevel::Info,
                            "auto",
                            "выход из игры - возвращаю Zapret",
                        );
                    } else {
                        self.dpi.set(SubState::Off, "выключено");
                    }
                }
            } else {
                // Игра/EAC ещё запущены (свернули Alt+Tab) - не дёргаем WinDivert.
                self.game_resume_at = None;
            }
        }

        // В игре работает только Zapret: VPN (sing-box TUN) останавливаем на время игры,
        // чтобы не забирать маршруты в user-space TUN и не мешать пингу/античиту.
        if self.in_game()
            && self.cfg.auto.game_mode.enabled
            && self.cfg.auto.game_mode.pause_vpn_in_game
        {
            self.game_vpn_resume_at = None;
            if !self.vpn_paused_for_game {
                let vpn_running = self.vpn.child.is_some()
                    || self.vpn_native.is_some()
                    || self.vpn.info.state != SubState::Off;
                if vpn_running {
                    self.vpn_paused_for_game = true;
                    self.stop_vpn().await;
                    self.vpn.set(SubState::Paused, "пауза в игре");
                    self.log(
                        LogLevel::Info,
                        "auto",
                        "игровой режим: VPN отключён - в игре работает только Zapret",
                    );
                }
            }
        } else if self.vpn_paused_for_game {
            let ready_at = if !self.cfg.auto.game_mode.enabled
                || !self.cfg.auto.game_mode.pause_vpn_in_game
            {
                Instant::now()
            } else {
                *self
                    .game_vpn_resume_at
                    .get_or_insert_with(|| Instant::now() + Duration::from_secs(4))
            };
            if Instant::now() >= ready_at {
                self.vpn_paused_for_game = false;
                self.game_vpn_resume_at = None;
                self.vpn_key = None;
                self.vpn.retry_at = None;
                if self.cfg.vpn.enabled_on_start {
                    self.log(
                        LogLevel::Info,
                        "auto",
                        "выход из игры - возвращаю VPN",
                    );
                } else {
                    self.vpn.set(SubState::Off, "выключено");
                }
            }
        }
    }

    /// Раз в 1,4 с проверяет открытые целевые приложения (Telegram, Discord, браузер).
    /// Помогает Auto включать нужную защиту мгновенно без ожидания пробы и гасить
    /// TgWsProxy после закрытия Telegram.
    fn poll_running_apps(&mut self) {
        if self.bench.lock().view.running {
            return;
        }
        if self
            .last_app_poll
            .map(|t| t.elapsed() < Duration::from_millis(2000))
            .unwrap_or(false)
        {
            return;
        }
        self.last_app_poll = Some(Instant::now());
        let flags = winapi::running_app_flags();
        let prev_flags = self.running_apps;
        self.running_apps = flags;

        if !self.cfg.auto.enabled || self.in_game() || self.repair.is_some() {
            return;
        }

        if flags.telegram {
            self.tg_gone_since = None;
            if !prev_flags.telegram {
                self.tg.retry_at = None;
                self.tg_verify_deadline = None;
                self.cooldown_until = None;
            }
            if !self.cfg.tg.enabled_on_start && !self.manual_mute_tg {
                self.tg_auto_started = true;
                self.cfg.tg.enabled_on_start = true;
                self.tg_key = None;
                self.tg.retry_at = None;
                self.save_config();
                self.log(LogLevel::Info, "auto", "обнаружен Telegram - запускаю TgWsProxy");
                self.set_auto_action("TgWsProxy включён");
            }
        } else if self.tg_auto_started && self.cfg.tg.enabled_on_start {
            let gone = *self.tg_gone_since.get_or_insert_with(Instant::now);
            if gone.elapsed() >= Duration::from_secs(8) {
                self.tg_auto_started = false;
                self.tg_gone_since = None;
                self.cfg.tg.enabled_on_start = false;
                self.tg_key = None;
                self.save_config();
                self.log(LogLevel::Info, "auto", "Telegram закрыт - останавливаю TgWsProxy");
                self.set_auto_action("TgWsProxy остановлен");
            }
        }

        if flags.discord {
            self.dpi_demand_until = Some(Instant::now() + Duration::from_secs(120));
            if !prev_flags.discord {
                self.dpi.retry_at = None;
                self.cooldown_until = None;
            }
            if !self.cfg.dpi.enabled_on_start
                && !self.manual_mute_dpi
                && self.admin
                && self.cfg.auto.prefer_zapret
                && self.dpi_blocked_for.as_deref() != Some(self.network.as_str())
            {
                self.auto_dpi_active = true;
                self.cfg.dpi.enabled_on_start = true;
                self.dpi.retry_at = None;
                self.save_config();
                self.log(LogLevel::Info, "auto", "обнаружен Discord - запускаю Zapret");
                self.set_auto_action("Включаю Zapret для Discord");
            }
        }

        if flags.kittytune {
            self.dpi_demand_until = Some(Instant::now() + Duration::from_secs(120));
            if !prev_flags.kittytune {
                self.dpi.retry_at = None;
                self.cooldown_until = None;
            }
            if self.cfg.auto.prefer_zapret {
                let before_split = self.cfg.vpn.split_domains.len();
                let before_excl = self.cfg.dpi.hostlist_exclude.len();
                self.cfg
                    .vpn
                    .split_domains
                    .retain(|d| !Self::is_kittytune_audio_domain(d));
                self.cfg
                    .dpi
                    .hostlist_exclude
                    .retain(|d| !Self::is_kittytune_audio_domain(d));
                if self.cfg.vpn.split_domains.len() != before_split
                    || self.cfg.dpi.hostlist_exclude.len() != before_excl
                {
                    if let Some(net) = self.learned.networks.get_mut(&self.network) {
                        net.vpn_domains
                            .retain(|d| !Self::is_kittytune_audio_domain(d));
                    }
                    self.learned_dirty = true;
                    self.resolve_conflicts("Музыка (Zapret)");
                    self.save_config();
                }
            }
            let current = self.dpi_domains();
            let missing: Vec<String> = Self::KITTYTUNE_DOMAINS
                .iter()
                .filter(|dom| !current.iter().any(|d| d == *dom))
                .filter(|dom| {
                    !self
                        .cfg
                        .vpn
                        .split_domains
                        .iter()
                        .any(|v| Self::domain_matches(v, dom) || Self::domain_matches(dom, v))
                })
                .map(|dom| (*dom).to_string())
                .collect();
            if !missing.is_empty() {
                self.hot_add_dpi_domains(&missing);
                self.save_config();
                self.log(
                    LogLevel::Info,
                    "auto",
                    format!(
                        "KittyTune: добавлены аудио-домены в Zapret ({})",
                        missing.join(", ")
                    ),
                );
            }
            if !self.cfg.dpi.enabled_on_start
                && !self.manual_mute_dpi
                && self.admin
                && self.cfg.auto.prefer_zapret
                && self.dpi_blocked_for.as_deref() != Some(self.network.as_str())
            {
                self.auto_dpi_active = true;
                self.cfg.dpi.enabled_on_start = true;
                self.dpi.retry_at = None;
                self.save_config();
                self.log(LogLevel::Info, "auto", "обнаружен KittyTune - запускаю Zapret");
                self.set_auto_action("Включаю Zapret для музыки");
            }
        }
    }

    /// Восстановление после отказа всех узлов. Проверяем HTTPS изолированно,
    /// без системного прокси и TUN. Большие подписки обходим порциями.
    fn spawn_vpn_bg_check(&mut self) {
        if self.vpn_bg_busy || self.servers.is_empty() || self.foreign_vpn.is_some()
            || self.vpn_bench.lock().view.running
        {
            return;
        }
        let count = self.servers.len().min(12);
        let candidates = self.servers.iter().cycle()
            .skip(self.vpn_bg_offset % self.servers.len()).take(count)
            .map(|e| (e.id.clone(), String::new(), e.parsed.host.clone(), e.parsed.port,
                e.parsed.outbound.clone(), self.pings.get(&e.id).copied().flatten()))
            .collect();
        self.vpn_bg_offset = (self.vpn_bg_offset + count) % self.servers.len();
        self.vpn_bg_busy = true;
        let tx = self.vpn_bg_tx.clone();
        let dir = self.paths.runtime.join("singbox");
        let exe = singbox::resolve(self.cfg.components.singbox_path.as_deref(),
            &self.paths.singbox_dir()).map(|inst| inst.exe);
        tokio::spawn(async move {
            let shared = Arc::new(Mutex::new(BenchShared::default()));
            run_vpn_benchmark(shared.clone(), candidates, exe, dir, None).await;
            let _ = tx.send(shared.lock().view.best.clone());
        });
    }

    fn poll_vpn_bg(&mut self) {
        let mut latest = None;
        while let Ok(res) = self.vpn_bg_rx.try_recv() {
            latest = Some(res);
            self.vpn_bg_busy = false;
        }
        let Some(Some(best_id)) = latest else {
            return;
        };
        if self.cfg.auto.enabled && self.cfg.vpn.enabled_on_start
            && self.foreign_vpn.is_none() && !self.in_game()
            && self.vpn.info.state == SubState::Error
            && self.vpn.info.detail == "VPN не работает"
            && self.servers.iter().any(|e| e.id == best_id)
        {
            self.vpn_bad_servers.clear();
            self.cfg.vpn.selected_server = Some(best_id);
            self.vpn_key = None;
            self.vpn.retry_at = None;
            self.vpn_fail_streak = 0;
            self.vpn.set(SubState::Starting, "переподключаю…");
            self.save_config();
            self.log(
                LogLevel::Info,
                "vpn",
                "сервер открыл сайты при фоновой проверке, подключаю VPN",
            );
        }
    }

    fn maybe_ping(&mut self) {
        if self.ping_busy || self.servers.is_empty() || self.in_game() {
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
        // При активном sing-box TUN измеряем через `in-direct` (физический интерфейс),
        // чтобы получать честный прямой пинг до серверов вместо «-».
        let direct_socks = (self.vpn.info.state == SubState::Running && self.vpn.child.is_some())
            .then_some(self.cfg.vpn.socks_direct_port);
        let list: Vec<(String, String, u16)> = self
            .servers
            .iter()
            .take(120)
            .map(|e| (e.id.clone(), e.parsed.host.clone(), e.parsed.port))
            .collect();
        let tx = self.ping_tx.clone();
        tokio::spawn(async move {
            let results = join_all(list.into_iter().map(|(id, host, port)| async move {
                (
                    id,
                    crate::core::probe::tcp_ping_direct(&host, port, 3, direct_socks).await,
                )
            }))
            .await;
            let _ = tx.send(results);
        });
    }

    fn poll_pings(&mut self) {
        while let Ok(results) = self.ping_rx.try_recv() {
            self.ping_busy = false;
            let available: HashSet<_> = self.servers.iter().map(|e| e.id.as_str()).collect();
            for (id, ping) in results {
                if available.contains(id.as_str()) {
                    self.pings.insert(id, ping);
                }
            }
            if self.cfg.auto.enabled && self.cfg.vpn.auto_select_best {
                if let Some(best) = self.best_ping_server().filter(|id| self.should_switch_server(id)) {
                    self.cfg.vpn.selected_server = Some(best);
                    self.vpn_key = None;
                    self.save_config();
                }
            }
        }
    }

    fn maybe_probe(&mut self) {
        if self.probing
            || self.bench.lock().view.running
            || self.in_game()
            || self
                .settling_until
                .is_some_and(|t| t > Instant::now())
            || matches!(self.vpn.info.state, SubState::Starting | SubState::Stopping)
            || matches!(self.dpi.info.state, SubState::Starting | SubState::Stopping)
        {
            return;
        }
        let idle = !(self.cfg.auto.enabled
            || self.cfg.vpn.enabled_on_start
            || self.cfg.dpi.enabled_on_start
            || self.cfg.tg.enabled_on_start);
        // Когда сеть лежит - опрашиваем каждые 4 с даже в простое, чтобы плашка
        // об отсутствии интернета снималась сразу после возвращения сети провайдера.
        let interval = if !self.online {
            4
        } else if idle {
            120
        } else if self.cfg.auto.interval_secs == 0 {
            // Режим «Авто»: чаще проверяем сразу после старта, смены сети
            // или недавнего сбоя, а когда всё спокойно - реже (45 с).
            let recovering = self
                .auto_busy_until
                .map(|t| t > Instant::now())
                .unwrap_or(false)
                || self
                    .cooldown_until
                    .map(|t| t > Instant::now())
                    .unwrap_or(false)
                || matches!(
                    self.vpn.info.state,
                    SubState::Starting | SubState::Error
                )
                || matches!(
                    self.dpi.info.state,
                    SubState::Starting | SubState::Error
                )
                || self.proxy_ok == Some(false)
                || !self.online;
            if recovering { 15 } else { 45 }
        } else {
            self.cfg.auto.interval_secs.clamp(5, 600)
        };
        let vpn_fast_check = self.vpn.info.state.is_running()
            && self.proxy_ok.is_none()
            && self
                .vpn_started_at
                .map(|t| t.elapsed() >= Duration::from_secs(4))
                .unwrap_or(false);
        let retry = self.vpn_fail_streak == 1
            && self.last_probe.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        let due = retry || (vpn_fast_check && self.vpn_fail_streak == 0)
            || self
                .last_probe
                .map(|t| t.elapsed() >= Duration::from_secs(interval))
                .unwrap_or(true);
        if due {
            if idle {
                // Всё выключено - достаточно понять, есть ли интернет.
                self.spawn_probe(targets::idle_check(), true);
                return;
            }
            // Первый старт - быстрая проверка только критичных сервисов (~1-2 с),
            // полный каталог (17 сервисов) уходит в фон через ~20 с, чтобы старт не висел.
            let full = if self.last_probe.is_none() && self.last_full_probe.is_none() {
                self.last_full_probe = Some(Instant::now() - Duration::from_secs(100));
                false
            } else {
                self.last_full_probe
                    .map(|t| t.elapsed() >= Duration::from_secs(120))
                    .unwrap_or(true)
            };
            if full {
                self.last_full_probe = Some(Instant::now());
                self.spawn_probe(targets::services(), true);
            } else {
                // Обязательно включаем базовые ориентиры (Google/Cloudflare), иначе
                // на сети, где заблокированы только критичные сервисы (YouTube,
                // Discord, SoundCloud), приложение ошибочно решит, что «интернет пропал».
                let mut list = targets::idle_check();
                for svc in targets::critical() {
                    if !list.iter().any(|x| x.id == svc.id) {
                        list.push(svc);
                    }
                }
                self.spawn_probe(list, true);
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
        let cleared_bad = !self.vpn_bad_servers.is_empty();
        self.repair_plan = Some(RepairPlan {
            was_auto: self.cfg.auto.enabled,
            was_vpn: self.cfg.vpn.enabled_on_start,
            was_dpi: self.cfg.dpi.enabled_on_start,
            was_tg: self.cfg.tg.enabled_on_start,
            cleared_bad_servers: cleared_bad,
        });
        self.vpn_bad_servers.clear();
        self.vpn_fail_streak = 0;
        self.dpi_blocked_for = None;
        self.log(
            LogLevel::Info,
            "net",
            "чиню интернет: диагностика DNS, прокси и узлов (без сноса рабочих служб)",
        );
        self.set_auto_action("Чиню: диагностика…");
        self.settling_until = Some(Instant::now() + Duration::from_secs(6));
        self.invalidate_probes();
        self.repair = Some(RepairStep::Diagnose);
    }

    /// Сверяет версию BLOKIROVKA с последним релизом на GitHub.
    fn check_app_update(&mut self, manual: bool) {
        if self.app_update_checking {
            return;
        }
        self.app_update_checking = true;
        if !manual {
            self.app_update_check = Some(Instant::now());
        }
        let tx = self.app_update_check_tx.clone();
        let ui_ctx = self.ctx.clone();
        tokio::spawn(async move {
            let res = download::check_app_update_result(env!("CARGO_PKG_VERSION"))
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send((manual, res));
            ui_ctx.request_repaint();
        });
    }

    fn start_app_update_download(&mut self) {
        let (version, download_url, sha256) = match self.app_update.clone() {
            Some(AppUpdateState::Available {
                version,
                download_url,
                sha256,
            })
            | Some(AppUpdateState::Failed {
                version,
                download_url,
                sha256,
                ..
            }) => (version, download_url, sha256),
            _ => return,
        };
        self.app_update = Some(AppUpdateState::Downloading {
            version: version.clone(),
            pct: 0,
        });
        let tx = self.app_update_tx.clone();
        let paths = self.paths.clone();
        tokio::spawn(async move {
            let ver_prog = version.clone();
            let tx_prog = tx.clone();
            let res = download::download_app_update(
                &download_url,
                sha256.as_deref(),
                &paths,
                move |pct| {
                    let _ = tx_prog.send(AppUpdateState::Downloading {
                        version: ver_prog.clone(),
                        pct,
                    });
                },
            )
            .await;
            match res {
                Ok(new_exe) => {
                    let _ = tx.send(AppUpdateState::ReadyToRestart { version, new_exe });
                }
                Err(err) => {
                    let _ = tx.send(AppUpdateState::Failed {
                        version,
                        download_url,
                        sha256,
                        error: format!("{err:#}"),
                    });
                }
            }
        });
    }

    async fn apply_app_update_and_restart(&mut self) {
        let Some(AppUpdateState::ReadyToRestart { version, new_exe }) = self.app_update.clone()
        else {
            return;
        };
        if !new_exe.exists() {
            self.log(LogLevel::Error, "core", "файл обновления не найден");
            return;
        }
        let Ok(current_exe) = std::env::current_exe() else {
            return;
        };

        self.log(
            LogLevel::Info,
            "core",
            format!("устанавливаю обновление v{version} и перезапускаюсь"),
        );
        self.stop_vpn().await;
        self.stop_dpi().await;
        self.stop_tg().await;

        let prev = current_exe.with_extension("prev.exe");
        let _ = std::fs::remove_file(&prev);
        if std::fs::copy(&new_exe, &current_exe).is_err() {
            if let Err(err) = std::fs::rename(&current_exe, &prev) {
                self.log(
                    LogLevel::Error,
                    "core",
                    format!("не удалось заменить exe: {err}"),
                );
                return;
            }
            if let Err(err) = std::fs::copy(&new_exe, &current_exe) {
                let _ = std::fs::rename(&prev, &current_exe);
                self.log(
                    LogLevel::Error,
                    "core",
                    format!("не удалось скопировать новый exe: {err}"),
                );
                return;
            }
        }
        let _ = std::fs::remove_file(&new_exe);

        let mut cmd = std::process::Command::new(&current_exe);
        if winapi::is_admin() {
            cmd.arg("--elevated");
        }
        if let Some(dir) = current_exe.parent() {
            cmd.current_dir(dir);
        }
        if cmd.spawn().is_ok() {
            std::process::exit(0);
        }
    }

    /// Сверяет версию пакета Flowseal с GitHub. Результат приходит каналом.
    fn check_zapret_update(&mut self) {
        let Some(pack) = self.flowseal_pack.clone() else {
            return;
        };
        if !pack.starts_with(&self.paths.components) {
            // Внешний пакет пользователя не обновляем сами.
            return;
        }
        let local = crate::components::flowseal::pack_version(&pack);
        let tx = self.zapret_update_tx.clone();
        tokio::spawn(async move {
            let client = match reqwest::Client::builder()
                .user_agent("BLOKIROVKA/0.1")
                .timeout(std::time::Duration::from_secs(15))
                .build()
            {
                Ok(c) => c,
                Err(_) => return,
            };
            let latest = match client
                .get(crate::components::flowseal::VERSION_URL)
                .send()
                .await
            {
                Ok(resp) => match resp.error_for_status().and_then(|r| r.error_for_status()) {
                    Ok(r) => r.text().await.ok(),
                    Err(_) => None,
                },
                Err(_) => None,
            };
            let Some(latest) = latest.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
            else {
                return;
            };
            let Some(local) = local else {
                return;
            };
            if crate::components::flowseal::version_newer(&latest, &local) {
                let _ = tx.send(latest);
            }
        });
    }

    /// Чужой VPN-адаптер (Happ, WireGuard и т.п.) забрал маршрут по
    /// умолчанию: наш dial до узла уйдёт в его туннель и не дойдёт.
    /// Свой TUN - легитимный держатель маршрута, его не считаем чужим.
    /// Служба чужого VPN (Happ держит туннель службой happd): без её
    /// остановки клиент поднимет туннель заново через пару секунд.
    async fn stop_foreign_vpn_service(&mut self, name: &str) {
        let service = if name.to_lowercase().contains("happ") {
            "happd"
        } else {
            return;
        };
        let mut spec = process::SpawnSpec::new(
            "net",
            PathBuf::from("net.exe"),
            std::env::temp_dir(),
        );
        spec.args = vec!["stop".to_string(), service.to_string()];
        match process::spawn(spec, self.job.as_ref(), &self.line_tx) {
            Ok(mut child) => {
                tokio::time::sleep(Duration::from_secs(3)).await;
                child.stop().await;
            }
            Err(err) => self.log(LogLevel::Info, "net", format!("служба {service}: {err}")),
        }
    }

    /// Чужой VPN-адаптер (Happ, WireGuard и т.п.) забрал маршрут по умолчанию:
    /// весь трафик уходит в его туннель, и до провайдера мы не доходим.
    /// Свой TUN не считаем чужим. Работает всегда - и когда наш VPN выключен.
    fn detect_foreign_vpn(&mut self) {
        let ours_tun = (self.vpn.info.state.is_running()
            || self.vpn.info.state == SubState::Starting)
            && self.cfg.vpn.use_tun
            && self.cfg.vpn.mode != crate::core::config::VpnMode::ProxyOnly;
        let next = crate::platform::winapi::default_route().and_then(|route| {
            (route.tunnel && !(ours_tun && crate::platform::winapi::default_route_is_our_tun()))
                .then_some(route.name)
        });
        if next != self.foreign_vpn {
            self.invalidate_probes();
            self.vpn_dial_timeouts.clear();
            self.vpn_bad_servers.clear();
            match &next {
                Some(name) => {
                    self.log(
                        LogLevel::Warn,
                        "vpn",
                        format!("обнаружен другой VPN ({name}) - интернет идёт через него, наш трафик до узла не дойдёт"),
                    );
                    self.set_auto_action("Другой VPN держит интернет");
                }
                None => {
                    if self.foreign_vpn.is_some() {
                        self.log(LogLevel::Info, "vpn", "другой VPN отключён");
                        self.last_probe = None;
                    }
                }
            }
            self.foreign_vpn = next;
        }
    }

    fn push_repair_notice(&mut self, msg: impl Into<String>) {
        self.repair_seq = self.repair_seq.wrapping_add(1);
        self.repair_notice = Some((self.repair_seq, msg.into()));
    }

    async fn tick_repair(&mut self) {
        match self.repair.take() {
            Some(RepairStep::Diagnose) => {
                if self.warp_connected && self.warp_proxy.is_none() {
                    self.repair_plan = None;
                    let msg = "Обнаружен Cloudflare WARP - выключите его, защита не тронута";
                    self.log(LogLevel::Warn, "net", msg);
                    self.set_auto_action("Мешает Cloudflare WARP");
                    self.push_repair_notice(msg);
                    return;
                }
                if !self.sysproxy_on {
                    crate::platform::sysproxy::clear();
                }
                // Чужой VPN забрал интернет себе: глушим его процессы и
                // перепроверяем сеть на следующем шаге ремонта.
                if self.foreign_vpn.is_some() {
                    let descr = self.foreign_vpn.clone().unwrap_or_default();
                    self.set_auto_action("Отключаю другой VPN…");
                    let exclude = self.vpn.child.as_ref().map(|c| c.pid);
                    let killed = winapi::kill_foreign_vpn_processes(exclude);
                    if killed > 0 {
                        self.log(
                            LogLevel::Warn,
                            "net",
                            format!("интернет забрал другой VPN ({descr}) - отключил его процессы: {killed}"),
                        );
                    } else {
                        self.log(
                            LogLevel::Warn,
                            "net",
                            format!("интернет забрал другой VPN ({descr}) - не удалось отключить, нужны права администратора"),
                        );
                    }
                    self.stop_foreign_vpn_service(&descr).await;
                    self.foreign_check = Some(Instant::now());
                }
                crate::core::ai::flush_dns();
                if self.ai_pinned > 0 && !self.cfg.dpi.ai_hosts {
                    self.ai_pinned = 0;
                    self.ai_desired = Some(false);
                    self.drive_ai();
                }
                if self.vpn.info.state.is_running()
                    && self.proxy_ok == Some(false)
                    && self.foreign_vpn.is_none()
                {
                    let _ = self.failover_vpn_server();
                }
                self.set_auto_action("Чиню: DNS и прокси…");
                self.repair = Some(RepairStep::DiagnoseWait(
                    Instant::now() + Duration::from_millis(800),
                ));
            }
            Some(RepairStep::DiagnoseWait(at)) => {
                if Instant::now() < at {
                    self.repair = Some(RepairStep::DiagnoseWait(at));
                    return;
                }
                let ok_now = crate::core::probe::quick_online().await;
                if ok_now && self.proxy_ok != Some(false) {
                    self.repair_plan = None;
                    self.online = true;
                    self.offline_streak = 0;
                    self.cause = None;
                    self.last_probe = None;
                    self.probe_now();
                    let summary = "Нашёл причину: сброшены DNS и зависший прокси · работа сохранена";
                    self.log(LogLevel::Info, "net", summary);
                    self.set_auto_action("Готово: DNS и прокси");
                    self.push_repair_notice(summary);
                    return;
                }
                // Мягкий сброс не помог - переходим к полному перезапуску с восстановлением.
                self.cfg.auto.enabled = false;
                self.cfg.vpn.enabled_on_start = false;
                self.cfg.dpi.enabled_on_start = false;
                self.cfg.tg.enabled_on_start = false;
                self.vpn_key = None;
                self.save_config();
                self.set_auto_action("Чиню: полный перезапуск…");
                self.repair = Some(RepairStep::StopAll);
            }
            Some(RepairStep::StopAll) => {
                self.stop_vpn().await;
                self.stop_dpi().await;
                self.stop_tg().await;
                crate::core::ai::flush_dns();
                let _ = tokio::task::spawn_blocking(crate::core::ai::reset_proxy).await;
                if self.ai_pinned > 0 || self.cfg.dpi.ai_hosts {
                    self.ai_pinned = 0;
                    self.cfg.dpi.ai_hosts = false;
                    self.ai_desired = Some(false);
                    self.drive_ai();
                    self.save_config();
                }
                self.repair = Some(RepairStep::WaitDirect(
                    Instant::now() + Duration::from_millis(1200),
                ));
                self.set_auto_action("Проверяю прямой доступ…");
            }
            Some(RepairStep::WaitDirect(at)) => {
                if Instant::now() < at {
                    self.repair = Some(RepairStep::WaitDirect(at));
                    return;
                }
                let direct_ok = crate::core::probe::quick_online().await;
                let warp_tunnel = self.warp_connected && self.warp_proxy.is_none();
                let plan = self.repair_plan.take().unwrap_or(RepairPlan {
                    was_auto: true,
                    was_vpn: false,
                    was_dpi: false,
                    was_tg: false,
                    cleared_bad_servers: false,
                });
                if !direct_ok {
                    let msg = if warp_tunnel {
                        "Интернет не вернулся: мешает Cloudflare WARP - выключите его"
                    } else if self.network == "link-local" || self.network == "unknown" {
                        "Нет связи с роутером или кабелем - проверьте Wi-Fi / LAN"
                    } else {
                        "Сеть не отвечает даже без обхода - проверьте роутер или провайдера"
                    };
                    self.set_auto_action("Сеть не отвечает");
                    self.push_repair_notice(msg);
                    self.log(LogLevel::Warn, "net", msg);
                    self.last_probe = None;
                    self.probe_now();
                    return;
                }

                // Прямой интернет жив - аккуратно возвращаем нужную защиту.
                let restore_auto = plan.was_auto || (!plan.was_vpn && !plan.was_dpi && !plan.was_tg);
                self.cfg.auto.enabled = restore_auto;
                self.cfg.dpi.enabled_on_start = plan.was_dpi || (restore_auto && self.admin && self.cfg.auto.prefer_zapret);
                self.cfg.vpn.enabled_on_start = plan.was_vpn;
                self.cfg.tg.enabled_on_start = plan.was_tg || (restore_auto && self.running_apps.telegram);
                self.vpn_key = None;
                self.dpi_key = None;
                self.tg_key = None;
                self.save_config();
                crate::core::ai::flush_dns();
                self.repair_plan = Some(plan);
                self.repair = Some(RepairStep::VerifyRestore(
                    Instant::now() + Duration::from_secs(2),
                ));
                self.set_auto_action("Восстанавливаю защиту…");
            }
            Some(RepairStep::VerifyRestore(at)) => {
                if Instant::now() < at {
                    self.repair = Some(RepairStep::VerifyRestore(at));
                    return;
                }
                let plan = self.repair_plan.take();
                self.last_probe = None;
                self.probe_now();
                let mut parts = vec!["сброшены прокси и DNS"];
                if plan.as_ref().map(|p| p.cleared_bad_servers).unwrap_or(false) {
                    parts.push("очищен кэш нерабочих VPN-узлов");
                }
                parts.push("защита перезапущена");
                let summary = format!("Готово: {} - интернет должен работать", parts.join(", "));
                self.log(LogLevel::Info, "net", &summary);
                self.set_auto_action("Готово, интернет работает");
                self.push_repair_notice(summary);
            }
            None => {}
        }
    }

    /// Предохранитель: если сокеты VPN заблокированы (WSAEACCES) или пропал
    /// интернет при включённом VPN/Zapret, мгновенно отключаем виновную службу,
    /// чтобы сеть оставалась полностью рабочей.
    async fn net_guard(&mut self) {
        if self.vpn_access_blocked {
            self.vpn_access_blocked = false;
            self.vpn_access_errors.clear();
            self.vpn_dial_timeouts.clear();
            if self.vpn.child.is_some()
                || self.vpn_native.is_some()
                || self.vpn.info.state != SubState::Off
            {
                self.cfg.vpn.enabled_on_start = false;
                self.auto_vpn_active = false;
                self.stop_vpn().await;
                self.save_config();
                self.log(
                    LogLevel::Warn,
                    "vpn",
                    "VPN отключён: сокеты туннеля блокируются системой/узлом - возвращаю прямой интернет",
                );
                self.set_auto_action("VPN снят (сохранён интернет)");
            }
            return;
        }
        if self.online {
            self.offline_since = None;
            self.net_guard_done = false;
            return;
        }
        if self.net_guard_done
            || self.repair.is_some()
            || self.repair_check
            || self.last_probe.is_none()
            || self.offline_streak < 3
            || self.settling_until.is_some_and(|t| t > Instant::now())
        {
            if self.offline_streak < 3 {
                self.offline_since = None;
            }
            return;
        }
        let since = *self.offline_since.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_secs(15) {
            return;
        }
        let dpi = self.dpi.info.state.is_running();
        let vpn = self.vpn.info.state.is_running();
        let tg = self.tg.info.state.is_running();
        if !(dpi || vpn || tg) {
            return;
        }
        self.net_guard_done = true;
        // Приоритет отключения при обрыве сети: сначала VPN (TUN/DNS влияет на весь ПК),
        // затем Zapret, затем TgWsProxy.
        let what = if vpn {
            self.cfg.vpn.enabled_on_start = false;
            self.auto_vpn_active = false;
            self.vpn_key = None;
            self.stop_vpn().await;
            "VPN"
        } else if dpi {
            self.dpi_blocked_for = Some(self.network.clone());
            self.cfg.dpi.enabled_on_start = false;
            self.stop_dpi().await;
            "обход DPI"
        } else {
            self.cfg.tg.enabled_on_start = false;
            self.stop_tg().await;
            "прокси Telegram"
        };
        self.save_config();
        self.log(
            LogLevel::Warn,
            "net",
            format!("интернет пропал - сразу выключил {what}, чтобы вернуть сеть"),
        );
        self.set_auto_action(format!("Выключил {what}"));
        self.offline_since = Some(Instant::now());
    }

    fn invalidate_probes(&mut self) {
        self.probe_epoch = self.probe_epoch.wrapping_add(1);
        self.probing = false;
        self.probing_since = None;
        self.last_probe = None;
        self.vpn_fail_streak = 0;
    }

    /// Пробы идут в отдельной задаче: движок не блокируется на таймаутах.
    fn spawn_probe(&mut self, services: Vec<targets::Service>, record: bool) {
        if self.probing {
            return;
        }
        self.probing = true;
        self.probing_since = Some(Instant::now());
        let prober = self.prober.clone();
        let tx = self.probe_tx.clone();
        let vpn_running = self.vpn.info.state.is_running();
        let epoch = self.probe_epoch;
        tokio::spawn(async move {
            let (system, vpn) = if vpn_running {
                let critical = targets::critical();
                let (sys, proxy, direct) = tokio::join!(
                    prober.probe_many(&services, ProbePath::System),
                    prober.probe_many(&critical, ProbePath::Proxy),
                    prober.probe_many(&critical, ProbePath::Direct),
                );
                (sys, Some(VpnPaths { proxy, direct }))
            } else {
                (prober.probe_many(&services, ProbePath::System).await, None)
            };
            let _ = tx.send(ProbeBatch {
                system,
                record,
                vpn,
                epoch,
            });
        });
    }

    fn drain_probes(&mut self) {
        let mut latest = None;
        while let Ok(batch) = self.probe_rx.try_recv() {
            // Старый ответ не должен сбрасывать флаг новой проверки.
            if batch.epoch == self.probe_epoch {
                latest = Some(batch);
            }
        }
        let Some(batch) = latest else {
            return;
        };
        self.probing = false;
        self.probing_since = None;
        if batch.system.is_empty() || batch.vpn.is_some() != self.vpn.info.state.is_running() {
            return;
        }
        let bench_running = self.bench.lock().view.running;
        let settling = bench_running
            || self
                .settling_until
                .is_some_and(|t| t > Instant::now())
            || matches!(self.vpn.info.state, SubState::Starting | SubState::Stopping)
            || matches!(self.dpi.info.state, SubState::Starting | SubState::Stopping);
        let was_online = self.online;
        // Наличие интернета проверяем по базовым незаблокированным ориентирам
        // (Cloudflare 1.1.1.1 / Google), если они есть в батче; иначе по любому ok.
        let has_core = batch
            .system
            .iter()
            .any(|r| r.service_id == "cloudflare" || r.service_id == "google");
        let now_online = if has_core {
            batch
                .system
                .iter()
                .any(|r| (r.service_id == "cloudflare" || r.service_id == "google") && r.ok)
        } else {
            batch.system.iter().any(|r| r.ok)
        };
        if settling && !now_online {
            // Переключение VPN/Zapret или подбор профилей не должны вызывать ложную
            // плашку «нет выхода в интернет».
            return;
        }
        let had_vpn_batch = batch.vpn.is_some();
        if let Some(vpn) = batch.vpn {
            if !settling && (now_online || vpn.direct.iter().any(|r| r.ok && r.status.is_some())) {
                let verdict = vpn_probe_verdict(&vpn.proxy, &mut self.vpn_fail_streak);
                if verdict.is_some() {
                    self.proxy_ok = verdict;
                }
                if verdict == Some(true) {
                    self.vpn_dial_timeouts.clear();
                }
            } else {
                self.vpn_fail_streak = 0;
            }
            self.last_proxy = vpn.proxy;
            let all_ok = !vpn.direct.is_empty() && vpn.direct.iter().all(|r| r.ok);
            self.last_direct = vpn.direct;
            if all_ok {
                self.direct_ok_streak = self.direct_ok_streak.saturating_add(1);
            } else {
                self.direct_ok_streak = 0;
            }
        }
        if now_online {
            if !was_online
                && self
                    .offline_since
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(60))
            {
                self.dpi_blocked_for = None;
            }
            self.offline_streak = 0;
            self.online = true;
            self.cause = None;
            if self.dpi_verified == Some(false)
                && self.dpi.info.state == SubState::Running
                && !settling
                && batch
                    .system
                    .iter()
                    .any(|r| (r.service_id == "youtube" || r.service_id == "discord") && r.ok)
            {
                self.dpi_verified = Some(true);
                let prof_name = self.choose_strategy().1;
                self.dpi
                    .set(SubState::Running, format!("профиль {prof_name}"));
            }
        } else {
            self.offline_streak = self.offline_streak.saturating_add(1);
            // Минимум 3 неудачные пробы подряд, чтобы единичный лаг сети не ронял обход.
            if was_online && self.offline_streak < 3 {
                return;
            }
            self.online = false;
            self.cause = Some(self.detect_cause(&batch.system));
        }
        let rolled_back = self.verify_or_rollback(&batch.system, self.online);
        if !rolled_back && was_online && !self.online {
            let text = self.cause.map(|c| c.text()).unwrap_or("нет интернета");
            self.log(LogLevel::Warn, "net", &format!("пропал интернет: {text}"));
            // Пока включён VPN (TUN/DNS управляет всей сетью), никогда не
            // списываем обрыв на Zapret и не баним его на этой сети.
            if self.vpn.info.state.is_running() || self.vpn.child.is_some() {
                // Меняем узел при обрыве; если ни один не отвечает - останавливаем
                // туннель/прокси (чтобы не ломать интернет) и оставляем ошибку красной.
                if self.cfg.auto.enabled && self.foreign_vpn.is_none()
                    && self.vpn_fail_streak >= 2 && !self.in_game()
                    && self.proxy_ok == Some(false)
                    && !self.failover_vpn_server()
                {
                    self.auto_vpn_active = false;
                    self.vpn_switching = false;
                    self.vpn_key = None;
                    self.vpn.set(SubState::Error, "VPN не работает");
                    self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(90));
                    self.set_auto_action("VPN не работает");
                    self.log(
                        LogLevel::Warn,
                        "vpn",
                        "ни один сервер VPN не отвечает - показываю ошибку и жду смены узла/сети",
                    );
                }
            } else if (self.dpi_native.is_some() || self.dpi.info.state.is_running())
                && (matches!(self.cfg.dpi.ipset_mode, IpsetMode::All | IpsetMode::Any)
                    || self
                        .dpi_started_at
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(25)))
            {
                // Zapret баним на сети только если сеть пропала сразу после его запуска
                // (или включён перехват всего IP-трафика ipset=All).
                self.dpi_blocked_for = Some(self.network.clone());
                self.cfg.dpi.enabled_on_start = false;
                self.save_config();
                self.set_auto_action("Отключил Zapret (ломал сеть)");
                self.log(
                    LogLevel::Warn,
                    "net",
                    "обход DPI нарушил доступ - выключаю, Auto больше не будет его включать на этой сети",
                );
            }
            // Мягкое уведомление: показываем окно, чтобы человек увидел причину
            // и кнопку исправления. Фокус не отбираем насильно поверх игр.
            std::thread::spawn(|| {
                crate::platform::winapi::show_window_by_title("BLOKIROVKA");
            });
        }
        if self.repair_check {
            self.repair_check = false;
                    self.set_auto_action(if self.online {
                        "Интернет восстановлен"
                    } else {
                        "Интернет не вернулся"
                    });
                    self.push_repair_notice(if self.online {
                        "Интернет восстановлен. Auto выключен - включите его, когда нужно".into()
                    } else {
                        let reason = self
                            .cause
                            .map(|c| c.text())
                            .unwrap_or("причина не определена");
                        format!(
                            "Интернет не вернулся: {reason}. Проверьте Wi-Fi, кабель или роутер"
                        )
                    });
        }
        let system = batch.system;
        // Если TgWsProxy поднят дольше 90 с после прошлого перезапуска и Telegram
        // всё ещё реально зависает - сбрасываем кулдаун для редкого восстановления.
        if self.tg_restart_done
            && self
                .tg_restart_at
                .map(|t| t.elapsed() >= Duration::from_secs(90))
                .unwrap_or(false)
        {
            self.tg_restart_done = false;
            self.tg_restart_at = None;
        }
        if batch.record {
            let tg_alive = self.cfg.tg.enabled_on_start
                && self.tg.info.state == SubState::Running
                && self.tg_native.as_ref().is_some_and(|h| {
                    let stats = h.stats();
                    !h.is_finished() && stats.active > 0 && stats.down > 0
                });
            let vpn_up = self.vpn.info.state == SubState::Running;
            let discord_any_ok = system.iter().any(|r| r.service_id == "discord" && r.ok);
            let mut adjusted = system.clone();
            for res in &mut adjusted {
                if tg_alive && res.service_id == "telegram" && res.target == "dc4" && !res.ok {
                    res.ok = true;
                    res.error = None;
                } else if res.service_id == "discord"
                    && !res.ok
                    && self.running_apps.discord
                    && discord_any_ok
                    && res.status.is_none()
                    && res.target == "gateway ws"
                {
                    // Если Discord запущен под активным Zapret и хотя бы одна цель
                    // или трафик проходит, одиночный таймаут пробы не должен кричать о сбое.
                    res.ok = true;
                    res.error = None;
                } else if vpn_up && had_vpn_batch && !res.ok {
                    let is_routed = self.cfg.vpn.full_tunnel
                        || self.cfg.vpn.mode == VpnMode::Full
                        || targets::by_id(&res.service_id)
                            .map(|svc| {
                                svc.domains.iter().any(|d| {
                                    self.cfg
                                        .vpn
                                        .split_domains
                                        .iter()
                                        .any(|sd| Self::domain_matches(d, sd))
                                })
                            })
                            .unwrap_or(false);
                    if is_routed {
                        if let Some(ok) = matching_proxy_success(res, &self.last_proxy) {
                            *res = ok.clone();
                        }
                    }
                }
            }
            self.health.record(&adjusted);
        }
        self.last_system = system;
        if had_vpn_batch {
            if !rolled_back && !settling && self.online && self.cfg.auto.enabled
                && self.vpn.info.state.is_running()
                && self.vpn_fail_streak >= 2 && self.proxy_ok == Some(false)
                && self.foreign_vpn.is_none() && !self.in_game()
                && !self.failover_vpn_server()
            {
                self.auto_vpn_active = false;
                self.vpn_switching = false;
                self.vpn_key = None;
                self.vpn.set(SubState::Error, "VPN не работает");
                self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(90));
                self.set_auto_action("VPN не работает");
                self.log(LogLevel::Warn, "vpn", "VPN не прошёл повторную проверку, проверю узлы в фоне");
            }
        } else {
            self.proxy_ok = None;
            self.vpn_fail_streak = 0;
            self.last_proxy.clear();
            self.last_direct.clear();
            self.direct_ok_streak = 0;
        }
        self.last_probe = Some(Instant::now());
    }

    fn detect_cause(&self, results: &[ProbeResult]) -> NetCause {
        let cur_net = network::current_id();
        if self.network == "link-local"
            || self.network == "unknown"
            || cur_net == "link-local"
            || cur_net == "unknown"
        {
            return NetCause::Cable;
        }
        if self.warp_connected && self.warp_proxy.is_none() {
            return NetCause::Warp;
        }
        // Чужой VPN (Happ и т.п.) держит маршрут по умолчанию: до провайдера
        // мы просто не доходим, и «чинить» провайдера бессмысленно.
        if self.foreign_vpn.is_some() {
            return NetCause::ForeignVpn;
        }
        if self.vpn.info.state.is_running()
            && (self.proxy_ok == Some(false)
                || !self.vpn_dial_timeouts.is_empty()
                || !self.vpn_access_errors.is_empty())
        {
            return NetCause::Vpn;
        }
        let has_captive = results.iter().any(|r| {
            r.status == Some(511)
                || r.error
                    .as_deref()
                    .map(|e| {
                        let e = e.to_lowercase();
                        e.contains("заглушк") || e.contains("captive") || e.contains("непустой ответ")
                    })
                    .unwrap_or(false)
        });
        if has_captive {
            return NetCause::Captive;
        }
        let cf_ip_ok = results.iter().any(|r| r.service_id == "cloudflare" && r.ok);
        let all_dns_err = !results.is_empty()
            && results.iter().filter(|r| !r.ok).all(|r| {
                r.error
                    .as_deref()
                    .map(|e| {
                        let e = e.to_lowercase();
                        e.contains("dns") || e.contains("resolve") || e.contains("имя")
                    })
                    .unwrap_or(false)
            });
        if cf_ip_ok || all_dns_err {
            return NetCause::Dns;
        }
        let external_dropped = results.iter().any(|r| {
            !r.ok
                && r.error
                    .as_deref()
                    .map(|e| {
                        let e = e.to_lowercase();
                        e.contains("таймаут")
                            || e.contains("rst")
                            || e.contains("отказ")
                            || e.contains("error")
                            || e.contains("timed out")
                    })
                    .unwrap_or(true)
        });
        if external_dropped {
            return NetCause::Isp;
        }
        NetCause::Unknown
    }

    // ─────────────────────────────────────── Auto

    async fn auto_decide(&mut self) {
        // Пока WARP работает туннелем, Auto спит: он уже даёт туннель, а его
        // фильтры ломают и VPN, и обход DPI. Вмешиваться в чужой туннель
        // нельзя. WARP-прокси - другое дело: он маршруты не забирает.
        if !self.cfg.auto.enabled
            || !self.online
            || (self.warp_connected && self.warp_proxy.is_none())
            || self.in_game()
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
        // остальные - после двух подряд. Базовые ориентиры (Google, Cloudflare,
        // GitHub, Steam) в авто-эскалацию по пробам не берём, чтобы не тащить
        // пол-интернета в VPN при случайной просадке CDN.
        let failing: Vec<targets::Service> = targets::services()
            .into_iter()
            .filter(|s| !matches!(s.id, "cloudflare" | "google" | "github" | "steam"))
            .filter(|s| match self.health.level(s.id) {
                HealthLevel::Down => true,
                HealthLevel::Degraded => s.critical,
                _ => false,
            })
            .collect();

        let now = Instant::now();
        let dpi_demanded = self.running_apps.discord
            || self.running_apps.kittytune
            || self.dpi_demand_until.map(|t| t > now).unwrap_or(false);
        let vpn_demanded = self.vpn_demand_until.map(|t| t > now).unwrap_or(false);
        let vpn_held = self.vpn_hold_until.map(|t| t > now).unwrap_or(false);

        if self.cfg.auto.enabled && self.auto_dpi_active && self.cfg.dpi.enabled_on_start && !dpi_demanded {
            self.log(
                LogLevel::Info,
                "auto",
                "активность DPI-сервисов завершена - выключаю Zapret",
            );
            self.set_auto_action("Zapret в ожидании");
            self.auto_dpi_active = false;
            self.cfg.dpi.enabled_on_start = false;
            self.dpi_key = None;
            self.save_config();
        }
        if self.cfg.auto.enabled
            && self.auto_vpn_active
            && self.cfg.vpn.enabled_on_start
            && self.vpn.info.state.is_running()
            && !vpn_demanded
            && !vpn_held
            // Пробы видят сбой сайтов - VPN ещё нужен, даже если сенсор
            // молчит: иначе Auto гасит VPN, при котором chatgpt не открывался.
            && !failing.iter().any(|s| s.id != "telegram")
            && self.cfg.vpn.mode != VpnMode::Full
            && !self.cfg.vpn.full_tunnel
        {
            self.log(
                LogLevel::Info,
                "auto",
                "VPN-сайты не используются - выключаю VPN",
            );
            self.set_auto_action("VPN в ожидании");
            self.auto_vpn_active = false;
            self.vpn_key = None;
            self.cfg.vpn.enabled_on_start = false;
            self.save_config();
            self.cooldown_until = Some(now + Duration::from_secs(6));
            return;
        }

        if failing.is_empty() {
            // Проба снова зелёная - счётчик аварийных смен профиля обнуляем.
            self.dpi_recovery_streak = 0;
            self.dpi_recovery_at = None;
            self.tg_restart_done = false;
            // Прямой путь к базовым сайтам (Google, Cloudflare) работает
            // всегда - это не повод гасить VPN, поднятый под ChatGPT/Spotify.
            if self.auto_vpn_active
                && self.vpn.info.state.is_running()
                && self.direct_ok_streak >= 3
                && !vpn_held
                && self.cfg.vpn.mode != VpnMode::Full
                && !self.cfg.vpn.full_tunnel
            {
                self.log(
                    LogLevel::Info,
                    "auto",
                    "прямой путь снова работает - выключаю VPN",
                );
                self.set_auto_action("Выключаю лишний VPN");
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
            .filter(|s| s.id != "telegram" || !self.cfg.tg.enabled_on_start)
            .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
            .filter(|d| !is_core_infra_domain(d))
            .collect();
        let names = failing
            .iter()
            .map(|s| s.title)
            .collect::<Vec<_>>()
            .join(", ");

        // Геоблок (HTTP 403 по региону / unsupported_country): обход DPI тут
        // бессилен. При активном обращении направляем домены этого сервиса в VPN.
        let geo_failing: Vec<&targets::Service> = failing
            .iter()
            .filter(|s| {
                self.last_system
                    .iter()
                    .any(|r| r.service_id == s.id && r.geo_blocked)
            })
            .collect();
        if !geo_failing.is_empty()
            && vpn_demanded
            && !self.manual_mute_vpn
            && self.cfg.auto.escalate_to_vpn
            && !self.servers.is_empty()
        {
            let geo_domains: Vec<String> = geo_failing
                .iter()
                .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
                .filter(|d| d.parse::<std::net::IpAddr>().is_err())
                .collect();
            let geo_names = geo_failing
                .iter()
                .map(|s| s.title)
                .collect::<Vec<_>>()
                .join(", ");
            let need_vpn = !self.cfg.vpn.enabled_on_start
                || geo_domains
                    .iter()
                    .any(|d| !self.cfg.vpn.split_domains.contains(d));
            if need_vpn {
                self.log(
                    LogLevel::Info,
                    "auto",
                    format!("{geo_names}: обнаружен геоблок (403) - направляю через VPN"),
                );
                self.set_auto_action(format!("Включаю VPN для {geo_names}"));
                self.escalate_domains_to_vpn(&geo_domains);
                self.cooldown_until = Some(Instant::now() + Duration::from_secs(14));
                self.last_probe = None;
                return;
            }
        }

        // Telegram: включаем TgWsProxy по требованию (когда открыт Telegram или
        // сенсор увидел активность). Если зависли медиа - обновляем только медиа,
        // не обрывая переписку!
        let non_tg_failing = failing.iter().any(|s| s.id != "telegram");
        if failing.iter().any(|s| s.id == "telegram")
            && self.running_apps.telegram
            && !self.cfg.tg.enabled_on_start
            && !self.manual_mute_tg
        {
            self.log(
                LogLevel::Info,
                "auto",
                "Telegram не открывается - включаю встроенный TgWsProxy",
            );
            self.set_auto_action("Включаю TgWsProxy для Telegram");
            self.want_tg_set(true);
            if !non_tg_failing {
                self.cooldown_until = Some(Instant::now() + Duration::from_secs(16));
                self.last_probe = None;
                return;
            }
        }

        if failing.iter().any(|s| s.id == "telegram")
            && self.cfg.tg.enabled_on_start
            && self.tg.info.state == SubState::Running
            && !self.tg_restart_done
        {
            self.tg_restart_done = true;
            self.tg_restart_at = Some(Instant::now());
            self.log(
                LogLevel::Warn,
                "auto",
                "Telegram: обновляю каналы медиа без обрыва сообщений",
            );
            self.set_auto_action("Обновление медиа TG");
            if let Some(handle) = &self.tg_native {
                handle.refresh_media();
            }
            if !non_tg_failing {
                self.cooldown_until = Some(Instant::now() + Duration::from_secs(10));
                self.last_probe = None;
                return;
            }
        }

        // Разделяем сбойные сервисы на:
        // - те, что по геоблоку / жёсткой блокировке IP лечатся только Split VPN
        // - и те, что обходятся через Zapret (YouTube, Discord, SoundCloud и т.д.).
        let vpn_only_failing: Vec<&targets::Service> = failing
            .iter()
            .filter(|s| {
                s.group == targets::Group::Ai
                    || matches!(s.id, "spotify" | "instagram" | "netflix")
                    || self
                        .last_system
                        .iter()
                        .any(|r| r.service_id == s.id && r.geo_blocked)
            })
            .collect();
        let dpi_failing: Vec<&targets::Service> = failing
            .iter()
            .filter(|s| {
                s.id != "telegram"
                    && !vpn_only_failing.iter().any(|v| v.id == s.id)
            })
            .collect();
        let dpi_names = dpi_failing
            .iter()
            .map(|s| s.title)
            .collect::<Vec<_>>()
            .join(", ");

        // 1. Включаем Zapret только при реальной активности (dpi_demanded),
        //    чтобы он не крутился вхолостую на пустом рабочем столе.
        if !dpi_failing.is_empty()
            && dpi_demanded
            && !self.cfg.dpi.enabled_on_start
            && !self.manual_mute_dpi
            && self.admin
            && self.dpi_blocked_for.as_deref() != Some(self.network.as_str())
        {
            self.log(
                LogLevel::Info,
                "auto",
                format!("{dpi_names}: включаю Zapret"),
            );
            self.set_auto_action(format!("Включаю Zapret для {dpi_names}"));
            self.auto_dpi_active = true;
            self.cfg.dpi.enabled_on_start = true;
            self.save_config();
            self.cooldown_until = Some(Instant::now() + Duration::from_secs(14));
            self.last_probe = None;
            return;
        }

        // 2. Если Zapret поднят и идёт старт - ждём свежую пробу.
        if self.cfg.dpi.enabled_on_start
            && matches!(
                self.dpi.info.state,
                SubState::Running | SubState::Starting
            )
        {
            let started = self.dpi_started_at.unwrap_or_else(Instant::now);
            let fresh = self.last_probe.map(|t| t >= started).unwrap_or(false);
            if !fresh || started.elapsed() < Duration::from_secs(14) {
                return;
            }
        }

        // 3. При сбое критичных DPI-сервисов запускаем быструю фоновую
        //    проверку всех профилей БЕЗ остановки текущего Zapret.
        if dpi_failing.iter().any(|s| s.critical)
            && self.cfg.dpi.enabled_on_start
            && self.dpi.info.state == SubState::Running
            && self.try_dpi_recovery(&dpi_names).await
        {
            return;
        }

        // 4. Эскалация в точечный VPN: при prefer_zapret сюда попадают ТОЛЬКО
        //    гео-ограниченные и ИИ-сервисы (vpn_only_failing), но не YouTube/Discord/
        //    SoundCloud/Twitch - они всегда остаются за Zapret.
        let allow_dpi_fallback = !self.cfg.auto.prefer_zapret && !dpi_failing.is_empty() && dpi_demanded;
        if !self.manual_mute_vpn
            && self.cfg.auto.escalate_to_vpn
            && (!vpn_only_failing.is_empty() || allow_dpi_fallback)
        {
            let mut to_vpn_domains: Vec<String> = Vec::new();
            let mut to_vpn_names: Vec<&str> = Vec::new();
            let candidates: Vec<&targets::Service> = if self.cfg.auto.prefer_zapret {
                vpn_only_failing.clone()
            } else {
                vpn_only_failing.iter().chain(dpi_failing.iter()).copied().collect()
            };
            for s in candidates {
                let mut added_svc = false;
                for d in s.domains {
                    let dom = d.to_string();
                    if d.parse::<std::net::IpAddr>().is_err()
                        && !is_core_infra_domain(&dom)
                        && !Self::is_discord_voice_domain(&dom)
                        && !(self.cfg.auto.prefer_zapret && Self::is_soundcloud_domain(&dom))
                        && !self.cfg.vpn.split_domains.contains(&dom)
                    {
                        to_vpn_domains.push(dom);
                        added_svc = true;
                    }
                }
                if added_svc {
                    to_vpn_names.push(s.title);
                }
            }
            let need_vpn = !to_vpn_domains.is_empty()
                || (!self.cfg.vpn.enabled_on_start && !vpn_only_failing.is_empty());
            if need_vpn {
                if self.servers.is_empty() {
                    if !self.warned_no_server {
                        self.warned_no_server = true;
                        let who = if to_vpn_names.is_empty() {
                            names.clone()
                        } else {
                            to_vpn_names.join(", ")
                        };
                        self.log(
                            LogLevel::Error,
                            "auto",
                            format!("{who}: нужен рабочий VPN-сервер - добавьте подписку"),
                        );
                        self.set_auto_action("Нет сервера VPN");
                    }
                    return;
                }
                let who = if to_vpn_names.is_empty() {
                    names
                } else {
                    to_vpn_names.join(", ")
                };
                self.log(
                    LogLevel::Info,
                    "auto",
                    format!("{who}: направляю через точечный VPN"),
                );
                self.set_auto_action(format!("Включаю VPN для {who}"));
                if to_vpn_domains.is_empty() {
                    self.escalate_domains_to_vpn(&failing_domains);
                } else {
                    self.escalate_domains_to_vpn(&to_vpn_domains);
                }
                self.cooldown_until = Some(Instant::now() + Duration::from_secs(14));
                self.last_probe = None;
            }
        }
    }

    /// Переносит домены в точечный VPN (убирает из Zapret, сохраняет в обучение,
    /// выключает полный туннель в Auto и поднимает VPN).
    fn escalate_domains_to_vpn(&mut self, domains: &[String]) {
        if self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full {
            self.cfg.vpn.full_tunnel = false;
            self.cfg.vpn.mode = VpnMode::Split;
            self.log(
                LogLevel::Info,
                "auto",
                "полный туннель отключён: Auto работает только по доменам",
            );
        }
        let filtered: Vec<String> = domains
            .iter()
            .filter(|d| {
                d.parse::<std::net::IpAddr>().is_err()
                    && !is_core_infra_domain(d)
                    && !is_direct_only_domain(d)
                    && !Self::is_discord_voice_domain(d)
                    && !(self.cfg.auto.prefer_zapret && Self::is_kittytune_audio_domain(d))
            })
            .cloned()
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.stats.vpn_redirects = self.stats.vpn_redirects.saturating_add(filtered.len() as u64);
        for d in &filtered {
            let key = format!("d:{d}");
            self.auto_lists.insert(key.clone());
            self.touch_list_key(key, Instant::now());
        }
        // Не вычищаем сайты из Zapret навсегда при prefer_zapret, если это не ИИ/гео-сервис:
        // временная эскалация не должна ломать то, что обычно работает через Zapret.
        let is_permanent_vpn_domain = |d: &str| {
            crate::core::ai::domains().iter().any(|ai| Self::domain_matches(d, ai))
                || Self::DISCORD_VPN_DOMAINS
                    .iter()
                    .any(|dv| Self::domain_matches(d, dv))
                || matches!(d, "spotify.com" | "instagram.com" | "netflix.com")
                || d.ends_with(".spotify.com")
                || d.ends_with(".instagram.com")
                || d.ends_with(".netflix.com")
        };
        let permanent: Vec<String> = filtered
            .iter()
            .filter(|d| !self.cfg.auto.prefer_zapret || is_permanent_vpn_domain(d))
            .cloned()
            .collect();
        if self.cfg.dpi.enabled_on_start && !permanent.is_empty() {
            self.stats.zapret_errors = self.stats.zapret_errors.saturating_add(1);
            for domain in &permanent {
                self.cfg.dpi.hostlist_extra.retain(|d| d != domain);
                if !self.cfg.dpi.hostlist_exclude.contains(domain) {
                    self.cfg.dpi.hostlist_exclude.push(domain.clone());
                }
            }
        }
        if !permanent.is_empty() {
            self.learned.add_vpn_domains(&self.network, &permanent);
            self.learned_dirty = true;
        }
        self.vpn_hold_until = Some(Instant::now() + Duration::from_secs(30 * 60));
        for d in &filtered {
            if !self.cfg.vpn.split_domains.contains(d) {
                self.cfg.vpn.split_domains.push(d.clone());
            }
        }
        if !self.cfg.vpn.enabled_on_start {
            self.arm_rollback("авто-эскалация доменов в VPN");
        }
        self.cfg.vpn.enabled_on_start = true;
        self.auto_vpn_active = true;
        self.resolve_conflicts("эскалация в VPN");
        self.vpn_key = None;
        self.save_config();
    }

    // ─────────────────────────────────────── Сенсор блокировок (Auto)

    async fn ensure_sensor(&mut self) {
        // Сенсор работает в пассивном режиме (SNIFF + recv_only) и при встроенном
        // sonicdpi, и при Flowseal (winws.exe): перед рестартом winws.exe
        // ensure_dpi сам убирает сенсор на 5 с, чтобы избежать FWP_E_IN_USE.
        let wanted = self.cfg.auto.enabled
            && self.admin
            && !self.shutting_down
            && !self.in_game()
            && !self.dpi_paused_for_game
            && !self.bench.lock().view.running
            && !(self.warp_connected && self.warp_proxy.is_none());

        if !wanted {
            if let Some(s) = self.sensor.take() {
                let _ = tokio::task::spawn_blocking(move || s.stop()).await;
                self.log(LogLevel::Info, "sensor", "сенсор блокировок остановлен");
            }
            self.sensor_retry_at = None;
            return;
        }
        if self.sensor.is_some() {
            return;
        }
        if self
            .sensor_retry_at
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return;
        }
        match sensor::start(Some(self.sensor_wake.clone()), self.dpi_traffic.clone()) {
            Ok(s) => {
                self.sensor = Some(s);
                self.sensor_retry_at = None;
                self.log(LogLevel::Info, "sensor", "сенсор блокировок запущен");
            }
            Err(err) => {
                if Self::is_windivert_in_use(&err) {
                    if self.dpi_native.is_none() && self.dpi.child.is_none() && !self.in_game() {
                        winapi::kill_conflicting_dpi_processes();
                    }
                    self.sensor_retry_at = Some(Instant::now() + Duration::from_secs(12));
                } else {
                    self.sensor_retry_at = Some(Instant::now() + Duration::from_secs(30));
                }
                self.log(
                    LogLevel::Warn,
                    "sensor",
                    format!("сенсор не запустился: {err}"),
                );
            }
        }
    }

    async fn poll_sensor(&mut self) {
        if !self.cfg.auto.enabled || self.bench.lock().view.running {
            return;
        }
        let mut batch = Vec::new();
        if let Some(s) = &self.sensor {
            for _ in 0..32 {
                let Some(ev) = s.try_recv() else {
                    break;
                };
                batch.push(ev);
            }
        }
        // Во время запуска или переключения движков пакеты на мгновение рвутся:
        // дренируем очередь, но не реагируем, чтобы не устроить цикл перезапусков.
        let settling = self.dpi.info.state == SubState::Starting
            || self.vpn.info.state == SubState::Starting
            || self.tg.info.state == SubState::Starting
            || self
                .dpi_started_at
                .map(|t| t.elapsed() < Duration::from_secs(2))
                .unwrap_or(false)
            || self
                .vpn_started_at
                .map(|t| t.elapsed() < Duration::from_secs(2))
                .unwrap_or(false);
        for ev in batch {
            if settling && ev.kind != BlockKind::Demand {
                continue;
            }
            if ev.kind != BlockKind::Demand {
                self.stats.sensor_hits = self.stats.sensor_hits.saturating_add(1);
            }
            self.apply_block_event(ev).await;
        }
    }

    async fn apply_block_event(&mut self, event: BlockEvent) {
        if is_local_or_private(&event.ip) {
            return;
        }
        let ip_str = event.ip.to_string();
        // Никогда не трогаем трафик до наших собственных VPN-серверов.
        if self.servers.iter().any(|e| e.parsed.host == ip_str) {
            return;
        }
        // Пока запущена игра (включая фоновый процесс после alt-tab) - не трогаем маршруты, сокеты и TUN/WinDivert,
        // чтобы не вызывать лаги, таймауты пинга и кик античита (EAC/BattlEye).
        if self.in_game() {
            return;
        }
        // Обращение по IP продлевает жизнь подсетям из авто-списков.
        {
            let now0 = Instant::now();
            let hits: Vec<String> = self
                .auto_lists
                .iter()
                .filter(|k| k.starts_with("i:") && ip_in_key(&event.ip, &k[2..]))
                .cloned()
                .collect();
            for key in hits {
                self.touch_list_key(key, now0);
            }
        }

        // 0. Обычный трафик (Demand): проснуться по требованию для Zapret или VPN,
        //    не гоняя службы на пустом рабочем столе.
        if event.kind == BlockKind::Demand {
            let Some(domain) = event.sni.as_deref().and_then(normalize_domain) else {
                return;
            };
            if is_core_infra_domain(&domain) || is_sensor_noise_domain(&domain) {
                return;
            }
            let now = Instant::now();
            self.touch_list_key(format!("d:{domain}"), now);
            let ai_or_geo = targets::services()
                .iter()
                .filter(|s| s.group == targets::Group::Ai || matches!(s.id, "spotify" | "instagram" | "netflix"))
                .flat_map(|s| s.domains.iter())
                .any(|d| Self::domain_matches(&domain, d));
            let in_split = self
                .cfg
                .vpn
                .split_domains
                .iter()
                .any(|d| Self::domain_matches(&domain, d));
            let is_discord_billing = Self::DISCORD_VPN_DOMAINS
                .iter()
                .filter(|d| !matches!(**d, "discord.com" | "discordapp.com"))
                .any(|d| Self::domain_matches(&domain, d));
            let is_music_app = event
                .process
                .as_deref()
                .map(winapi::is_zapret_music_process)
                .unwrap_or(false);

            if !is_music_app
                && (ai_or_geo
                    || is_discord_billing
                    || (in_split
                        && !Self::is_discord_voice_domain(&domain)
                        && !self.dpi_domains().iter().any(|d| Self::domain_matches(&domain, d))))
            {
                let already_split = self.cfg.vpn.split_domains.contains(&domain);
                self.vpn_demand_until = Some(now + Duration::from_secs(240));
                if ai_or_geo && !already_split {
                    self.cfg.vpn.split_domains.push(domain.clone());
                    self.vpn_key = None;
                    self.save_config();
                }
                if !self.cfg.vpn.enabled_on_start
                    && !self.manual_mute_vpn
                    && self.cfg.auto.escalate_to_vpn
                    && !self.servers.is_empty()
                {
                    if self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full {
                        self.cfg.vpn.full_tunnel = false;
                        self.cfg.vpn.mode = VpnMode::Split;
                    }
                    let was_first_wake = !self.auto_vpn_active;
                    self.cfg.vpn.enabled_on_start = true;
                    self.auto_vpn_active = true;
                    self.vpn_key = None;
                    self.save_config();
                    if was_first_wake || !already_split {
                        self.set_auto_action("Включаю VPN по требованию");
                        self.log(
                            LogLevel::Info,
                            "auto",
                            format!("обнаружен {domain} - включаю VPN по требованию"),
                        );
                    }
                }
                return;
            }

            let dpi_allowed = self.dpi_blocked_for.as_deref() != Some(self.network.as_str());
            let in_dpi = self
                .dpi_domains()
                .iter()
                .any(|d| Self::domain_matches(&domain, d));
            let watched_media_app = event
                .process
                .as_deref()
                .map(|p| {
                    let low = p.to_ascii_lowercase();
                    winapi::is_zapret_music_process(p) || low.starts_with("discord")
                })
                .unwrap_or(false);
            if watched_media_app && !in_dpi {
                let eco: Vec<String> = expand_ecosystem_domains(&domain)
                    .into_iter()
                    .filter(|d| !is_core_infra_domain(d) && !is_sensor_noise_domain(d))
                    .collect();
                let current_dpi = self.dpi_domains();
                let missing: Vec<String> = eco
                    .into_iter()
                    .filter(|d| {
                        !current_dpi.contains(d)
                            && (is_music_app || !self.cfg.vpn.split_domains.contains(d))
                    })
                    .collect();
                if !missing.is_empty() {
                    self.hot_add_dpi_domains(&missing);
                    if is_music_app && self.dpi_native.is_some() {
                        // Сразу рвём сокет без Zapret, чтобы плеер мгновенно переподключился с обходом.
                        let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
                    }
                    self.dpi_demand_until = Some(now + Duration::from_secs(150));
                    if !self.cfg.dpi.enabled_on_start
                        && !self.manual_mute_dpi
                        && dpi_allowed
                        && self.admin
                        && self.cfg.auto.prefer_zapret
                    {
                        self.auto_dpi_active = true;
                        self.cfg.dpi.enabled_on_start = true;
                        self.dpi.retry_at = None;
                    }
                    self.save_config();
                    self.log(
                        LogLevel::Info,
                        "sensor",
                        format!(
                            "{}: авто-добавлены домены в Zapret ({})",
                            event.process.as_deref().unwrap_or("app"),
                            missing.join(", ")
                        ),
                    );
                }
            } else if in_dpi {
                self.dpi_demand_until = Some(now + Duration::from_secs(150));
                if !self.cfg.dpi.enabled_on_start && !self.manual_mute_dpi && dpi_allowed && self.admin {
                    self.auto_dpi_active = true;
                    self.cfg.dpi.enabled_on_start = true;
                    self.dpi.retry_at = None;
                    self.save_config();
                    self.set_auto_action(format!("Zapret: {domain}"));
                    self.log(LogLevel::Info, "auto", format!("обнаружен {domain} - включаю Zapret по требованию"));
                }
            }
            return;
        }

        // 0b. Звонок Telegram (UDP/STUN без ответа): включаем точечный VPN на DC/Telegram.exe,
        //     не рвя при этом текстовые чаты TgWsProxy.
        if event.kind == BlockKind::TelegramCallStall {
            let now = Instant::now();
            self.vpn_demand_until = Some(now + Duration::from_secs(300));
            let strikes = bump_strike(&mut self.tg_stall_strikes, "__tg_calls__", now, Duration::from_secs(120));
            if strikes >= 1 && !self.manual_mute_vpn && self.cfg.auto.escalate_to_vpn && !self.servers.is_empty() {
                let mut changed = false;
                for cidr in ["91.105.192.0/23", "91.108.0.0/16", "95.161.64.0/20", "149.154.160.0/20", "185.76.151.0/24"] {
                    let s = cidr.to_string();
                    if !self.cfg.vpn.split_ips.contains(&s) {
                        self.cfg.vpn.split_ips.push(s);
                        changed = true;
                    }
                }
                if !self.cfg.vpn.split_processes.iter().any(|p| p.eq_ignore_ascii_case("Telegram.exe")) {
                    self.cfg.vpn.split_processes.push("Telegram.exe".into());
                    changed = true;
                }
                if self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full {
                    self.cfg.vpn.full_tunnel = false;
                    self.cfg.vpn.mode = VpnMode::Split;
                }
                if !self.cfg.vpn.enabled_on_start || changed {
                    self.cfg.vpn.enabled_on_start = true;
                    self.auto_vpn_active = true;
                    self.vpn_key = None;
                    self.save_config();
                    self.set_auto_action("Звонки TG через VPN");
                    self.log(LogLevel::Info, "auto", "звонок Telegram (UDP) заблокирован - маршрутизирую через VPN");
                }
            }
            return;
        }

        // 1. Зависание Telegram на 0 МБ или сбой прямого сокета на DC:
        //    - сбрасываем сокет только у реального Telegram-клиента (не при pid=0,
        //      чтобы не оборвать сокеты blokirovka-vpn.exe / TgWsProxy);
        //    - обновляем ТОЛЬКО медиа-каналы (refresh_media), чтобы переписка в чатах
        //      не прерывалась!
        if event.kind == BlockKind::TelegramStall
            || (sensor::is_telegram_ip(&event.ip)
                && matches!(event.kind, BlockKind::Reset | BlockKind::Silence))
        {
            let confirmed_tg = event
                .process
                .as_deref()
                .map(sensor::is_telegram_process)
                .unwrap_or(false);
            if !confirmed_tg {
                return;
            }
            let closed = sensor::close_tcp_connection(event.local, (event.ip, event.port));
            if event.kind == BlockKind::TelegramStall || closed {
                self.log(
                    LogLevel::Warn,
                    "sensor",
                    format!(
                        "Telegram ({ip_str}:{}): {} {}",
                        event.port,
                        event.kind.label(),
                        if closed { "- сокет сброшен" } else { "" }
                    ),
                );
            }
            let cidr = sensor::telegram_cidr_of(&event.ip)
                .unwrap_or_else(|| format!("{ip_str}/32"));
            if !self.cfg.tg.enabled_on_start && !self.manual_mute_tg {
                self.set_auto_action("TgWsProxy включён");
                self.want_tg_set(true);
                self.tg_auto_started = true;
                return;
            }
            if event.kind == BlockKind::TelegramStall
                && !self.tg_restart_done
                && self.tg.info.state == SubState::Running
            {
                self.tg_restart_done = true;
                self.stats.tg_media_fixes = self.stats.tg_media_fixes.saturating_add(1);
                self.tg_restart_at = Some(Instant::now());
                self.set_auto_action("Перезапускаю TgWsProxy");
                if let Some(handle) = &self.tg_native {
                    handle.refresh_media();
                }
                return;
            }
            if event.kind == BlockKind::TelegramStall {
                let now = Instant::now();
                let strikes = bump_strike(&mut self.tg_stall_strikes, &cidr, now, Duration::from_secs(120));
                if strikes >= 2
                    && !self.manual_mute_vpn
                    && self.cfg.auto.escalate_to_vpn
                    && !self.servers.is_empty()
                {
                    self.tg_media_vpn_until = Some(now + Duration::from_secs(120));
                    self.vpn_demand_until = Some(now + Duration::from_secs(150));
                    if self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full {
                        self.cfg.vpn.full_tunnel = false;
                        self.cfg.vpn.mode = VpnMode::Split;
                    }
                    if !self.cfg.vpn.enabled_on_start {
                        self.cfg.vpn.enabled_on_start = true;
                        self.auto_vpn_active = true;
                        self.vpn_key = None;
                        self.save_config();
                    }
                    self.set_auto_action("Медиа TG через VPN");
                    self.log(
                        LogLevel::Info,
                        "auto",
                        "медиа Telegram зависли после перезапуска TgWsProxy - временно помогаю через VPN (120 с)",
                    );
                }
            }
            return;
        }

        // 2. QUIC (UDP 443): если сброс QUIC уже включён в Zapret, любые
        //    QuicStall ожидаемы (мы сами дропнули UDP 443) - не эскалируем в VPN.
        if event.kind == BlockKind::QuicStall {
            if self.cfg.dpi.block_quic {
                return;
            }
            if event.sni.is_none() {
                let now = Instant::now();
                self.dpi_demand_until = Some(now + Duration::from_secs(150));
                let strikes = bump_strike(
                    &mut self.sensor_strikes,
                    "__quic_udp443__",
                    now,
                    Duration::from_secs(90),
                );
                if strikes >= 2 && self.cfg.dpi.enabled_on_start {
                    self.cfg.dpi.block_quic = true;
                    self.dpi_key = None;
                    self.save_config();
                    self.set_auto_action("Сброс QUIC (443)");
                    self.log(
                        LogLevel::Info,
                        "auto",
                        "сенсор заметил блокировку QUIC - включён сброс UDP 443",
                    );
                }
                return;
            }
        }

        // 3. Каскад «Direct -> мгновенно горячее добавление в Zapret (+ сброс зависшего сокета)
        //    -> при повторе точечный VPN».
        let target_domain = event.sni.as_deref().and_then(normalize_domain);
        if let Some(domain) = target_domain {
            let now = Instant::now();
            // Адаптивный переключатель Steam CDN должен срабатывать и для корневых
            // доменов (до фильтра is_core_infra_domain и split_domains).
            if is_steam_cdn_domain(&domain)
                && self.cfg.dpi.enabled_on_start
                && !self.manual_mute_dpi
                && !self.in_game()
            {
                let cooldown_ok = self
                    .steam_cdn_toggled_at
                    .map(|t| t.elapsed() >= Duration::from_secs(120))
                    .unwrap_or(true);
                if cooldown_ok {
                    let strikes = bump_strike(
                        &mut self.sensor_strikes,
                        "steam_cdn_toggle",
                        now,
                        Duration::from_secs(60),
                    );
                    if strikes >= 2 {
                        self.sensor_strikes.remove("steam_cdn_toggle");
                        self.steam_cdn_toggled_at = Some(now);
                        let currently_excluded = STEAM_CDN_DOMAINS.iter().any(|sd| {
                            self.cfg
                                .dpi
                                .hostlist_exclude
                                .iter()
                                .any(|ex| Self::domain_matches(ex, sd) || Self::domain_matches(sd, ex))
                        });
                        if currently_excluded {
                            // Steam CDN шёл напрямую, но снова начал падать — возвращаем в Zapret.
                            self.cfg.dpi.hostlist_exclude.retain(|ex| !is_steam_cdn_domain(ex));
                            for sd in STEAM_CDN_DOMAINS {
                                if !self
                                    .cfg
                                    .dpi
                                    .hostlist_extra
                                    .iter()
                                    .any(|e| e.eq_ignore_ascii_case(sd))
                                {
                                    self.cfg.dpi.hostlist_extra.push((*sd).to_string());
                                }
                            }
                            if let Some(pack) = self.flowseal_pack.as_deref() {
                                let exclude_path = pack.join("lists").join("list-exclude-user.txt");
                                if let Ok(text) = std::fs::read_to_string(&exclude_path) {
                                    let kept: Vec<&str> = text
                                        .lines()
                                        .filter(|l| !is_steam_cdn_domain(l.trim()))
                                        .collect();
                                    let _ = std::fs::write(&exclude_path, kept.join("\n") + "\n");
                                }
                            }
                            self.set_auto_action("Steam CDN: через Zapret");
                            self.log(
                                LogLevel::Info,
                                "auto",
                                format!("{domain}: Steam CDN не отвечает напрямую — вернул в Zapret"),
                            );
                        } else {
                            // Steam CDN не отвечает через Zapret — временно выводим напрямую.
                            self.cfg.dpi.hostlist_extra.retain(|e| !is_steam_cdn_domain(e));
                            for sd in STEAM_CDN_DOMAINS {
                                if !self
                                    .cfg
                                    .dpi
                                    .hostlist_exclude
                                    .iter()
                                    .any(|ex| ex.eq_ignore_ascii_case(sd))
                                {
                                    self.cfg.dpi.hostlist_exclude.push((*sd).to_string());
                                }
                            }
                            self.set_auto_action("Steam CDN: напрямую");
                            self.log(
                                LogLevel::Info,
                                "auto",
                                format!("{domain}: Steam CDN не отвечает через Zapret — временно вывел напрямую"),
                            );
                        }
                        if let Some(handle) = &self.dpi_native {
                            handle.update_excludes(&self.cfg.dpi.hostlist_exclude);
                        }
                        let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
                        self.dpi_key = None;
                        self.save_config();
                        if self.flowseal_pack.is_some() {
                            self.ensure_dpi().await;
                        }
                        return;
                    }
                }
            }
            if is_core_infra_domain(&domain) || is_sensor_noise_domain(&domain) {
                return;
            }
            self.dpi_demand_until = Some(now + Duration::from_secs(150));
            self.recent_blocks
                .retain(|(d, at)| d != &domain && now.duration_since(*at) < Duration::from_secs(45));
            if self.recent_blocks.len() < 8 {
                self.recent_blocks.push((domain.clone(), now));
            }
            if self.cfg.vpn.split_domains.contains(&domain) {
                self.vpn_demand_until = Some(now + Duration::from_secs(240));
                if !self.cfg.vpn.enabled_on_start && !self.manual_mute_vpn && self.cfg.auto.escalate_to_vpn && !self.servers.is_empty() {
                    self.cfg.vpn.enabled_on_start = true;
                    self.auto_vpn_active = true;
                    self.vpn_key = None;
                    self.save_config();
                    let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
                }
                return;
            }
            let eco_domains: Vec<String> = expand_ecosystem_domains(&domain)
                .into_iter()
                .filter(|d| {
                    !is_core_infra_domain(d)
                        && !is_sensor_noise_domain(d)
                        && !self
                            .cfg
                            .vpn
                            .split_domains
                            .iter()
                            .any(|v| Self::domain_matches(d, v))
                        && !self
                            .cfg
                            .dpi
                            .hostlist_exclude
                            .iter()
                            .any(|x| Self::domain_matches(d, x))
                })
                .collect();
            let to_add: Vec<String> = if eco_domains.is_empty() {
                vec![domain.clone()]
            } else {
                eco_domains
            };

            let dpi_allowed = self.dpi_blocked_for.as_deref() != Some(self.network.as_str());
            if !self.cfg.dpi.enabled_on_start && !self.manual_mute_dpi && dpi_allowed && self.admin {
                for dom in &to_add {
                    self.add_to_dpi_hostlist(dom);
                }
                self.auto_dpi_active = true;
                self.cfg.dpi.enabled_on_start = true;
                self.dpi.retry_at = None;
                self.save_config();
                let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
                self.set_auto_action(format!("Включаю Zapret для {domain}"));
                self.log(
                    LogLevel::Info,
                    "sensor",
                    format!(
                        "{domain} ({}): включаю Zapret (+{} доменов)",
                        event.kind.label(),
                        to_add.len()
                    ),
                );
                return;
            }

            if self.cfg.dpi.enabled_on_start {
                let current_dpi = self.dpi_domains();
                let missing: Vec<String> = to_add
                    .iter()
                    .filter(|d| {
                        !current_dpi.iter().any(|ex| Self::domain_matches(d, ex))
                            && !self
                                .cfg
                                .dpi
                                .hostlist_extra
                                .iter()
                                .any(|ex| Self::domain_matches(d, ex))
                    })
                    .cloned()
                    .collect();
                if !missing.is_empty() {
                    // Защита от ложных добавлений по единичному медленному ответу в браузере:
                    // Silence/Reset добавляем в Zapret только со второго подтверждения за 90 с.
                    let is_music = event
                        .process
                        .as_deref()
                        .map(winapi::is_zapret_music_process)
                        .unwrap_or(false);
                    if !is_music {
                        let parts: Vec<&str> = domain.split('.').collect();
                        let base_dom = if parts.len() >= 2 {
                            format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
                        } else {
                            domain.clone()
                        };
                        let dpi_strikes = bump_strike(
                            &mut self.sensor_strikes,
                            &format!("dpi:{base_dom}"),
                            now,
                            Duration::from_secs(90),
                        );
                        let needed_dpi = if event.kind == BlockKind::Reset { 1 } else { 2 };
                        if dpi_strikes < needed_dpi {
                            return;
                        }
                    }
                    for dom in &missing {
                        self.add_to_dpi_hostlist(dom);
                    }
                    // Горячее добавление всей экосистемы домена прямо в работающий движок (<1 мс)
                    // БЕЗ перезапуска WinDivert; не рвём активный Discord, пока служба здорова.
                    if let Some(handle) = &self.dpi_native {
                        handle.add_domains(&missing);
                        let updated_domains = self.dpi_domains();
                        let strategy = self.choose_strategy();
                        self.dpi_key = Some(format!(
                            "{}|{}",
                            self.dpi_base_key(&strategy.0),
                            updated_domains.join("\u{1}")
                        ));
                    } else {
                        self.dpi_key = None;
                    }
                    let is_discord_proc = event
                        .process
                        .as_deref()
                        .map(|p| p.to_ascii_lowercase().starts_with("discord"))
                        .unwrap_or(false);
                    let discord_healthy = self.health.level("discord") == HealthLevel::Ok;
                    if !(is_discord_proc && discord_healthy) {
                        if self.dpi_native.is_some() {
                            let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
                        } else if self.pending_dpi_resets.len() < 16 {
                            self.pending_dpi_resets
                                .push((event.local, (event.ip, event.port)));
                        }
                    }
                    self.save_config();
                    self.set_auto_action(format!("Zapret: {domain}"));
                    self.log(
                        LogLevel::Info,
                        "sensor",
                        format!(
                            "{domain} ({}): добавлен в Zapret ({})",
                            event.kind.label(),
                            missing.join(", ")
                        ),
                    );
                    if self.dpi_native.is_none() && self.flowseal_pack.is_some() {
                        self.ensure_dpi().await;
                    }
                    return;
                }

                // При prefer_zapret домены DPI-сервисов (YouTube, Discord, SoundCloud, Twitch)
                // и ручные домены пользователя из hostlist_extra НИКОГДА не уходят в VPN.
                let is_dpi_catalog_domain = targets::services().iter().any(|s| {
                    s.group != targets::Group::Ai
                        && !matches!(s.id, "spotify" | "instagram" | "netflix" | "telegram")
                        && s.domains.iter().any(|d| Self::domain_matches(&domain, d))
                });
                let is_user_zapret_domain = self
                    .cfg
                    .dpi
                    .hostlist_extra
                    .iter()
                    .any(|d| Self::domain_matches(&domain, d));
                if is_no_vpn_escalate_domain(&domain)
                    || Self::is_discord_voice_domain(&domain)
                    || (self.cfg.auto.prefer_zapret
                        && (Self::is_soundcloud_domain(&domain)
                            || is_dpi_catalog_domain
                            || is_user_zapret_domain))
                    || self
                        .cfg
                        .vpn
                        .split_domains
                        .iter()
                        .any(|v| Self::domain_matches(&domain, v))
                {
                    return;
                }

                if self.settling_until.is_some_and(|t| t > now)
                    || self.proxy_ok == Some(false)
                    || self.vpn_dial_timeouts.len() >= 2
                {
                    return;
                }
                // Домен уже в Zapret: ждём прогрева и подтверждённой работы Zapret,
                // чтобы случайный лаг не утащил его в VPN.
                let warmup = if Self::is_kittytune_audio_domain(&domain) {
                    Duration::from_secs(8)
                } else {
                    Duration::from_secs(3)
                };
                let dpi_warmed = self.dpi.info.state == SubState::Running
                    && self.dpi_verified == Some(true)
                    && self
                        .dpi_started_at
                        .map(|t| t.elapsed() >= warmup)
                        .unwrap_or(false);
                if !dpi_warmed {
                    return;
                }

                let parts: Vec<&str> = domain.split('.').collect();
                let base_dom = if parts.len() >= 2 {
                    format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
                } else {
                    domain.clone()
                };
                let strikes = bump_strike(
                    &mut self.sensor_strikes,
                    &base_dom,
                    now,
                    Duration::from_secs(90),
                );
                let needed = if Self::is_kittytune_audio_domain(&domain) {
                    4
                } else {
                    2
                };
                if strikes >= needed
                    && !self.manual_mute_vpn
                    && self.cfg.auto.escalate_to_vpn
                    && !Self::is_discord_voice_domain(&domain)
                {
                    if self.servers.is_empty() {
                        if !self.warned_no_server {
                            self.warned_no_server = true;
                            self.log(
                                LogLevel::Warn,
                                "auto",
                                format!("{domain}: Zapret не помог, а VPN-серверов нет"),
                            );
                        }
                        return;
                    }
                    self.sensor_strikes.remove(&base_dom);
                    self.vpn_demand_until = Some(now + Duration::from_secs(240));
                    self.escalate_domains_to_vpn(&to_add);
                    let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
                    crate::core::ai::flush_dns();
                    self.set_auto_action(format!("VPN: {base_dom}"));
                    self.log(
                        LogLevel::Info,
                        "auto",
                        format!("{base_dom}: Zapret не пробил - перенесён в VPN"),
                    );
                }
            }
        } else if let Some(proc_name) = event.process.clone() {
            // 4. Не-браузерное приложение (например KittyTune / Kotlin-плеер),
            //    у которого соединение зависло без читаемого SNI (на SYN или на аудиопотоке):
            //    сбрасываем зависший сокет и отправляем подсеть /24 в точечный VPN.
            if self.cfg.vpn.bypass_processes.iter().any(|b| b.eq_ignore_ascii_case(&proc_name)) {
                return;
            }
            let now = Instant::now();
            if !(winapi::is_music_process(&proc_name) && event.kind != BlockKind::Reset)
            {
                let _ = sensor::close_tcp_connection(event.local, (event.ip, event.port));
            }
            if winapi::is_zapret_music_process(&proc_name) {
                let current = self.dpi_domains();
                let missing: Vec<String> = Self::KITTYTUNE_DOMAINS
                    .iter()
                    .filter(|d| !current.iter().any(|x| x == *d))
                    .filter(|d| {
                        !self
                            .cfg
                            .vpn
                            .split_domains
                            .iter()
                            .any(|v| Self::domain_matches(v, d) || Self::domain_matches(d, v))
                    })
                    .map(|d| (*d).to_string())
                    .collect();
                if !missing.is_empty() {
                    self.hot_add_dpi_domains(&missing);
                    self.save_config();
                    self.log(
                        LogLevel::Info,
                        "sensor",
                        format!("KittyTune: добавлены аудио-домены в Zapret ({})", missing.join(", ")),
                    );
                }
            }
            if self.cfg.dpi.enabled_on_start && !self.manual_mute_dpi {
                let using_flowseal = self.flowseal_pack.is_some();
                let is_high_port = event.port >= 1024
                    && !matches!(event.port, 2053 | 2083 | 2087 | 2096 | 8080 | 8443)
                    && !(19_294..=19_344).contains(&event.port)
                    && !(50_000..=50_100).contains(&event.port);
                let dpi_strikes = bump_strike(
                    &mut self.sensor_strikes,
                    &format!("dpi_nosni:{proc_name}"),
                    now,
                    Duration::from_secs(90),
                );
                if dpi_strikes >= 2 {
                    if is_high_port
                        && ((using_flowseal && self.cfg.dpi.game_filter != GameFilter::Both)
                            || matches!(self.cfg.dpi.game_filter, GameFilter::Off | GameFilter::Udp))
                    {
                        let next_gf = if using_flowseal || self.cfg.dpi.game_filter == GameFilter::Udp {
                            GameFilter::Both
                        } else {
                            GameFilter::Tcp
                        };
                        self.cfg.dpi.game_filter = next_gf;
                        self.dpi_key = None;
                        self.dpi.retry_at = None;
                        self.save_config();
                        self.set_auto_action(if next_gf == GameFilter::Both {
                            "GameFilter: TCP и UDP"
                        } else {
                            "GameFilter включён"
                        });
                        self.log(
                            LogLevel::Info,
                            "auto",
                            format!(
                                "{proc_name} ({ip_str}:{} без SNI, {dpi_strikes} сбоя): включён GameFilter ({:?}) для нестандартных портов",
                                event.port, next_gf
                            ),
                        );
                        return;
                    }
                    if using_flowseal
                        && matches!(self.cfg.dpi.ipset_mode, IpsetMode::Basic | IpsetMode::Full)
                    {
                        self.cfg.dpi.ipset_mode = IpsetMode::Any;
                        self.dpi_key = None;
                        self.dpi.retry_at = None;
                        self.save_config();
                        self.set_auto_action("IPset: Любой (any)");
                        self.log(
                            LogLevel::Info,
                            "auto",
                            format!(
                                "{proc_name} ({ip_str}:{} без SNI, {dpi_strikes} сбоя): переключил IPset на Любой (any)",
                                event.port
                            ),
                        );
                        return;
                    } else if !using_flowseal && self.cfg.dpi.ipset_mode == IpsetMode::Basic {
                        self.cfg.dpi.ipset_mode = IpsetMode::Full;
                        self.dpi_key = None;
                        self.dpi.retry_at = None;
                        self.save_config();
                        self.set_auto_action("IPset: Полный");
                        self.log(
                            LogLevel::Info,
                            "auto",
                            format!(
                                "{proc_name} ({ip_str}:{} без SNI, {dpi_strikes} сбоя): переключил IPset на Полный",
                                event.port
                            ),
                        );
                        return;
                    }
                }
            }
            if let Some(ip24) = ip_to_slash24(&event.ip) {
                let strikes = bump_strike(
                    &mut self.sensor_strikes,
                    &format!("app:{proc_name}:{ip24}"),
                    now,
                    Duration::from_secs(90),
                );
                if strikes >= 1
                    && !self.manual_mute_vpn
                    && self.cfg.auto.escalate_to_vpn
                    && !self.servers.is_empty()
                {
                    self.vpn_demand_until = Some(now + Duration::from_secs(240));
                    if !self.cfg.vpn.split_ips.contains(&ip24) {
                        self.cfg.vpn.split_ips.push(ip24.clone());
                        self.auto_lists.insert(format!("i:{ip24}"));
                    }
                    if self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full {
                        self.cfg.vpn.full_tunnel = false;
                        self.cfg.vpn.mode = VpnMode::Split;
                    }
                    self.cfg.vpn.enabled_on_start = true;
                    self.auto_vpn_active = true;
                    self.vpn_key = None;
                    self.save_config();
                    self.set_auto_action(format!("VPN: {proc_name}"));
                    self.log(
                        LogLevel::Info,
                        "sensor",
                        format!("{proc_name} ({ip_str}:{} без SNI): направляю {ip24} в VPN", event.port),
                    );
                }
            }
        }
    }

    /// Профили обхода: батники оригинального Flowseal (если найден пакет), иначе
    /// встроенный набор `dpi_native`.
    fn dpi_profile_list(&self) -> Vec<(String, String)> {
        if let Some(pack) = &self.flowseal_pack {
            let list = crate::components::flowseal::profiles(pack);
            if !list.is_empty() {
                return list
                    .into_iter()
                    .map(|id| {
                        let label = crate::components::flowseal::display_name(&id);
                        (id, label)
                    })
                    .collect();
            }
        }
        dpi_native::PROFILES
            .iter()
            .map(|p| (p.id.to_string(), p.name.to_string()))
            .collect()
    }

    /// Текущий профиль как (id, имя) с учётом движка.
    fn current_dpi_profile(&self) -> (String, String) {
        let list = self.dpi_profile_list();
        let chosen = self
            .cfg
            .dpi
            .strategy
            .clone()
            .unwrap_or_else(|| list.first().map(|c| c.0.clone()).unwrap_or_default());
        list.into_iter()
            .find(|(id, _)| *id == chosen)
            .unwrap_or_else(|| {
                (
                    chosen.clone(),
                    chosen.clone(),
                )
            })
    }

    /// Решение Auto: попадает в хронологию Диагностики.
    fn set_auto_action(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.auto_action = Some((text.clone(), Instant::now()));
        self.auto_log.push_back((now_hms(), text));
        while self.auto_log.len() > 80 {
            self.auto_log.pop_front();
        }
    }

    /// Отметить использование ключа списка (домен или подсеть).
    fn touch_list_key(&mut self, key: String, now: Instant) {
        self.list_last_use.insert(key.clone(), now);
        match self.list_visits.get_mut(&key) {
            Some((count, last_bumped)) => {
                if now.duration_since(*last_bumped) >= Duration::from_secs(60) {
                    *count = count.saturating_add(1);
                    *last_bumped = now;
                }
            }
            None => {
                self.list_visits.insert(key, (1, now));
            }
        }
        if self.list_last_use.len() > 4096 {
            self.list_last_use
                .retain(|_, at| now.duration_since(*at) < Duration::from_secs(86_400 * 30));
            self.list_visits
                .retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(86_400 * 30));
        }
    }

    /// Дельты счётчиков: Zapret (сенсор), TgWsProxy (дельты), VPN (clash-api).
    fn poll_traffic_counters(&mut self) {
        self.stats.zapret_traffic = self.dpi_traffic.load(std::sync::atomic::Ordering::Relaxed);
        if let Some(handle) = &self.tg_native {
            let snap = handle.stats();
            if let Some((up0, down0)) = self.tg_bytes_seen {
                if snap.up >= up0 && snap.down >= down0 {
                    let delta = (snap.up - up0).saturating_add(snap.down - down0);
                    self.stats.tg_traffic = self.stats.tg_traffic.saturating_add(delta);
                }
            }
            self.tg_bytes_seen = Some((snap.up, snap.down));
        } else {
            self.tg_bytes_seen = None;
        }
        let (up, down) = &*self.vpn_bytes;
        self.stats.vpn_traffic = up.load(std::sync::atomic::Ordering::Relaxed)
            + down.load(std::sync::atomic::Ordering::Relaxed);
    }

    // clash-api убран ради экономии памяти и ЦП в BLOKIROVKA-VPN.
    fn ensure_vpn_traffic_task(&mut self) {}

    /// Чистка списков, к которым давно не было обращений (если включена или в режиме Авто).
    /// В режиме «Авто» разовые сайты (1 визит) удаляются уже через сутки бездействия,
    /// периодические - через 3–7 дней; ручные записи не трогаем.
    fn sweep_lists(&mut self) {
        let auto_mode = self.cfg.auto.auto_cleanup;
        let days = self.cfg.auto.cleanup_days;
        if !auto_mode && days == 0 {
            return;
        }
        if self
            .last_list_sweep
            .map(|t| t.elapsed() < Duration::from_secs(60))
            .unwrap_or(false)
        {
            return;
        }
        self.last_list_sweep = Some(Instant::now());
        let now = Instant::now();
        let stale_keys: Vec<String> = self
            .auto_lists
            .iter()
            .filter(|key| {
                let Some(&at) = self.list_last_use.get(*key) else {
                    return false;
                };
                let ttl = if !auto_mode {
                    Duration::from_secs(u64::from(days) * 86_400)
                } else {
                    let visits = self.list_visits.get(*key).map(|v| v.0).unwrap_or(1);
                    if visits <= 1 {
                        Duration::from_secs(86_400)
                    } else if visits <= 4 {
                        Duration::from_secs(3 * 86_400)
                    } else {
                        Duration::from_secs(7 * 86_400)
                    }
                };
                now.duration_since(at) > ttl
            })
            .cloned()
            .collect();
        let mut domains = 0usize;
        let mut cidrs = 0usize;
        for key in stale_keys {
            match key.split_once(':') {
                Some(("d", domain)) => {
                    self.cfg.dpi.hostlist_extra.retain(|d| d != domain);
                    self.cfg.vpn.split_domains.retain(|d| d != domain);
                    domains += 1;
                }
                Some(("i", cidr)) => {
                    self.cfg.vpn.split_ips.retain(|d| d != cidr);
                    cidrs += 1;
                }
                _ => {}
            }
            self.auto_lists.remove(&key);
            self.list_last_use.remove(&key);
            self.list_visits.remove(&key);
        }
        if domains + cidrs > 0 {
            self.vpn_key = None;
            self.save_config();
            let scope = if auto_mode {
                "режим Авто".to_string()
            } else {
                format!("не использовались {days} дн.")
            };
            self.log(
                LogLevel::Info,
                "auto",
                format!("чистка списков ({scope}): убрано доменов {domains}, подсетей {cidrs}"),
            );
        }
    }

    const KITTYTUNE_DOMAINS: &[&str] = &[
        "soundcloud.com",
        "w.soundcloud.com",
        "api.soundcloud.com",
        "sndcdn.com",
        "cf-media.sndcdn.com",
        "cf-hls-media.sndcdn.com",
        "cf-hls-opus-media.sndcdn.com",
        "api-v2.soundcloud.com",
        "api-mobile.soundcloud.com",
        "graph.soundcloud.com",
        "soundcloud.cloud",
        "wave.sndcdn.com",
        "playback.sndcdn.com",
        "i1.sndcdn.com",
        "i2.sndcdn.com",
        "i3.sndcdn.com",
        "i4.sndcdn.com",
        "a1.sndcdn.com",
        "cloudfront.net",
        "akamaized.net",
        "mzstatic.com",
        "is1-ssl.mzstatic.com",
        "itunes.apple.com",
        "audio-ssl.itunes.apple.com",
        "music.apple.com",
        "lrclib.net",
        "apic.musixmatch.com",
        "musixmatch.com",
        "amp-api.music.apple.com",
        "dzcdn.net",
        "deezer.com",
        "tidal.com",
    ];

    fn dpi_base_key(&self, strategy_id: &str) -> String {
        format!(
            "{}|quic={}|ipset={:?}|gf={:?}",
            strategy_id,
            self.cfg.dpi.block_quic,
            self.cfg.dpi.ipset_mode,
            self.cfg.dpi.game_filter
        )
    }

    fn hot_add_dpi_domains(&mut self, domains: &[String]) {
        if domains.is_empty() {
            return;
        }
        for dom in domains {
            self.add_to_dpi_hostlist(dom);
        }
        if let Some(handle) = &self.dpi_native {
            handle.add_domains(domains);
            let updated = self.dpi_domains();
            let strategy = self.choose_strategy();
            self.dpi_key = Some(format!(
                "{}|{}",
                self.dpi_base_key(&strategy.0),
                updated.join("\u{1}")
            ));
        } else {
            self.dpi_key = None;
        }
    }

    fn add_to_dpi_hostlist(&mut self, domain: &str) {
        // Свои служебные домены обход не трогает - ни по решению Авто,
        // ни по обучению: иначе Zapret бьёт фейками по агентскому API.
        if is_service_domain(domain) {
            self.cfg.dpi.hostlist_extra.retain(|d| d != domain);
            if !self.cfg.dpi.hostlist_exclude.iter().any(|x| x == domain) {
                self.cfg.dpi.hostlist_exclude.push(domain.to_string());
            }
            return;
        }
        self.stats.zapret_fixes = self.stats.zapret_fixes.saturating_add(1);
        let key = format!("d:{domain}");
        self.auto_lists.insert(key.clone());
        self.touch_list_key(key, Instant::now());
        self.cfg.dpi.hostlist_exclude.retain(|d| d != domain);
        let in_catalog = targets::services()
            .iter()
            .any(|s| s.domains.iter().any(|d| *d == domain));
        if !in_catalog && !self.cfg.dpi.hostlist_extra.iter().any(|d| d == domain) {
            self.cfg.dpi.hostlist_extra.push(domain.to_string());
        }
    }

    fn want_vpn(&self) -> bool {
        self.cfg.vpn.enabled_on_start
    }

    // ─────────────────────────────────────── DPI

    /// Синхронизирует `list-general-user.txt` и `ipset-exclude-user.txt` пакета Flowseal,
    /// чтобы музыка (KittyTune) не выпала из Zapret, а VPN-серверы не ловились `--ipset-all`.
    fn sync_flowseal_lists(&self, pack: &std::path::Path) {
        let lists_dir = pack.join("lists");
        if !lists_dir.is_dir() {
            return;
        }
        crate::components::flowseal::ensure_user_lists(pack);
        let append_missing = |file: std::path::PathBuf, needed: Vec<String>| {
            let existing = std::fs::read_to_string(&file).unwrap_or_default();
            let mut present: std::collections::HashSet<String> = existing
                .lines()
                .map(|l| l.trim().to_ascii_lowercase())
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .collect();
            let mut added = Vec::new();
            for item in needed {
                let low = item.trim().to_ascii_lowercase();
                if !low.is_empty() && present.insert(low.clone()) {
                    added.push(low);
                }
            }
            if added.is_empty() {
                return;
            }
            let mut out = existing;
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            for item in added {
                out.push_str(&item);
                out.push('\n');
            }
            let _ = std::fs::write(file, out);
        };

        let mut vpn_ips = vec!["198.18.0.0/15".to_string()];
        for srv in &self.servers {
            if let Ok(ip) = srv.parsed.host.parse::<std::net::IpAddr>() {
                let cidr = match ip {
                    std::net::IpAddr::V4(v4) => format!("{v4}/32"),
                    std::net::IpAddr::V6(v6) => format!("{v6}/128"),
                };
                vpn_ips.push(cidr);
            }
        }
        append_missing(lists_dir.join("ipset-exclude-user.txt"), vpn_ips);

        let game_exclude: Vec<String> = [
            "epicgames.com",
            "epicgames.dev",
            "epicgames.net",
            "epicgames.org",
            "epicgamescdn.com",
            "fortnite.com",
            "fortnite.gg",
            "unrealengine.com",
            "on.epicgames.com",
            "ol.epicgames.com",
            "easyanticheat.com",
            "eac-cdn.com",
            "battleye.com",
            "egdownload.fastly-edge.com",
            "fortnite-vod.akamaized.net",
            "epicgames-download1.akamaized.net",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        // Когда включён Game Filter + IPSet Any/All (фикс ошибки #5 в Fortnite),
        // игровые домены Epic/Fortnite/EAC должны проходить через Zapret,
        // поэтому не держим их в list-exclude-user.txt.
        let allow_game_bypass = !matches!(self.cfg.dpi.game_filter, GameFilter::Off)
            && matches!(self.cfg.dpi.ipset_mode, IpsetMode::Any | IpsetMode::All);
        if allow_game_bypass {
            let exclude_user = lists_dir.join("list-exclude-user.txt");
            if let Ok(text) = std::fs::read_to_string(&exclude_user) {
                let kept: Vec<&str> = text
                    .lines()
                    .filter(|l| {
                        let d = l.trim().to_ascii_lowercase();
                        !game_exclude.iter().any(|g| g.eq_ignore_ascii_case(&d))
                    })
                    .collect();
                if kept.len() != text.lines().count() {
                    let _ = std::fs::write(&exclude_user, kept.join("\n") + "\n");
                }
            }
        } else {
            append_missing(lists_dir.join("list-exclude-user.txt"), game_exclude);
        }

        let mut domains: Vec<String> = Self::KITTYTUNE_DOMAINS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for d in &self.cfg.dpi.hostlist_extra {
            if is_service_domain(d) {
                continue;
            }
            if !self
                .cfg
                .vpn
                .split_domains
                .iter()
                .any(|v| Self::domain_matches(d, v))
            {
                domains.push(d.clone());
            }
        }
        append_missing(lists_dir.join("list-general-user.txt"), domains);

        // Старые записи служебных доменов и доменов из hostlist_exclude:
        // раньше их только дописывали в list-general-user.txt и не чистили.
        let general_user = lists_dir.join("list-general-user.txt");
        if let Ok(text) = std::fs::read_to_string(&general_user) {
            let kept: Vec<&str> = text
                .lines()
                .filter(|l| {
                    let d = l.trim();
                    !is_service_domain(d)
                        && !self
                            .cfg
                            .dpi
                            .hostlist_exclude
                            .iter()
                            .any(|ex| Self::domain_matches(d, ex))
                })
                .collect();
            if kept.len() != text.lines().count() {
                let _ = std::fs::write(&general_user, kept.join("\n") + "\n");
            }
        }

        // Исключения: свои служебные домены и всё, что пользователь/Авто
        // вывели из-под обхода. В Flowseal-пакете это единственный путь -
        // встроенный движок читает hostlist_exclude сам, а winws нет.
        let stale_discord_excludes = ["updates.discord.com", "status.discord.com"];
        let exclude_user_path = lists_dir.join("list-exclude-user.txt");
        if let Ok(text) = std::fs::read_to_string(&exclude_user_path) {
            let kept: Vec<&str> = text
                .lines()
                .filter(|l| {
                    let d = l.trim().to_ascii_lowercase();
                    !(stale_discord_excludes.iter().any(|s| *s == d)
                        && !self
                            .cfg
                            .dpi
                            .hostlist_exclude
                            .iter()
                            .any(|u| u.eq_ignore_ascii_case(&d)))
                })
                .collect();
            if kept.len() != text.lines().count() {
                let _ = std::fs::write(&exclude_user_path, kept.join("\n") + "\n");
            }
        }
        let mut excludes: Vec<String> = SERVICE_DOMAINS.iter().map(|s| (*s).to_string()).collect();
        for d in ROBLOX_CDN_EXCLUDES {
            if !self
                .cfg
                .dpi
                .hostlist_extra
                .iter()
                .any(|e| Self::domain_matches(e, d))
            {
                excludes.push(d.to_string());
            }
        }
        excludes.extend(
            self.cfg
                .dpi
                .hostlist_exclude
                .iter()
                .filter(|d| !is_service_domain(d))
                .cloned(),
        );
        append_missing(lists_dir.join("list-exclude-user.txt"), excludes);
        // Те же адреса по IP: профиль «IP TLS» ловит по ipset-списку и
        // обходит доменные исключения.
        let mut service_ips: Vec<String> = Vec::new();
        for host in ["api.z.ai", "chat.z.ai", "zcode.z.ai", "open.bigmodel.cn"] {
            if let Ok(addrs) = std::net::ToSocketAddrs::to_socket_addrs(&(host, 443)) {
                for addr in addrs {
                    if addr.is_ipv4() {
                        service_ips.push(format!("{}/32", addr.ip()));
                    }
                }
            }
        }
        service_ips.sort();
        service_ips.dedup();
        append_missing(lists_dir.join("ipset-exclude-user.txt"), service_ips);
    }

    /// Режим IPSet Filter (как «IPSet Switch» в service.bat Flowseal 2.0.0):
    /// Basic/Full — список-заглушка [none], All — полный ipset-all из backup [loaded],
    /// Any — пустой ipset-all.txt [any] (обход всех IP без фильтра).
    /// Вызывается только для нашего экземпляра пакета в data-каталоге; внешний пакет не трогаем.
    fn sync_flowseal_ipset(&self, pack: &std::path::Path) {
        self.set_flowseal_ipset(pack, self.cfg.dpi.ipset_mode);
    }

    /// Переключает ipset-all между заглушкой [none], полным списком [loaded] и
    /// пустым файлом [any], не теряя загруженный список (как «IPSet Switch» в service.bat).
    fn set_flowseal_ipset(&self, pack: &std::path::Path, mode: IpsetMode) {
        let file = pack.join("lists").join("ipset-all.txt");
        let backup = pack.join("lists").join("ipset-all.txt.backup");
        let marker = "203.0.113.113/32";
        let content = std::fs::read_to_string(&file).unwrap_or_default();
        let is_empty = content.trim().is_empty();
        let is_loaded = !is_empty && !content.lines().any(|l| l.trim() == marker);
        match mode {
            IpsetMode::All => {
                if !is_loaded && backup.exists() {
                    let _ = std::fs::copy(&backup, &file);
                }
            }
            IpsetMode::Any => {
                if is_loaded && !backup.exists() {
                    let _ = std::fs::copy(&file, &backup);
                }
                if !is_empty {
                    let _ = std::fs::write(&file, "");
                }
            }
            IpsetMode::Basic | IpsetMode::Full => {
                if is_loaded {
                    // Полный список не теряем: без копии в .backup сначала убираем
                    // его туда (как `ren` в service.bat), затем пишем заглушку.
                    if backup.exists() {
                        let _ = std::fs::write(&file, format!("{marker}\n"));
                    } else {
                        let _ = std::fs::rename(&file, &backup);
                        let _ = std::fs::write(&file, format!("{marker}\n"));
                    }
                } else if is_empty {
                    let _ = std::fs::write(&file, format!("{marker}\n"));
                }
            }
        }
    }

    /// Готовит наш экземпляр пакета к запуску: пользовательские списки и
    /// режим IPSet Filter. Внешний пакет (D:\useless\zapret и т.п.) не
    /// трогаем - там рабочий конфиг пользователя.
    fn prepare_flowseal_pack(&self) {
        let Some(pack) = self.flowseal_pack.as_deref() else {
            return;
        };
        if !pack.starts_with(&self.paths.components) {
            return;
        }
        self.sync_flowseal_lists(pack);
        self.sync_flowseal_ipset(pack);
    }

    async fn ensure_dpi(&mut self) {
        // Идёт подбор или игра на паузе (`relax_dpi`): не поднимаем живой Zapret.
        if self.bench.lock().view.running || self.dpi_paused_for_game {
            return;
        }
        if !self.cfg.dpi.enabled_on_start {
            self.dpi_fail_streak = 0;
            self.dpi_hostlist_dirty = false;
            self.dpi_hostlist_reload_at = None;
            self.dpi_verified = None;
            if self.dpi_native.is_some()
                || self.dpi.child.is_some()
                || self.dpi.info.state != SubState::Off
            {
                self.stop_dpi().await;
            }
            return;
        }
        // В режиме Авто с Flowseal 2.0.0:
        // - устаревший ipset_mode = Full (который для Flowseal означал [none])
        //   автоматически переводим в Any;
        // - ручной выбор Basic (Нет) уважаем и не перезаписываем;
        // - если игра уже обнаружена, а Zapret ещё не запущен — сразу поднимаем
        //   Game Filter (TCP и UDP) + IPSet Any, не перезапуская WinDivert посреди катки.
        if self.cfg.auto.enabled && self.flowseal_pack.is_some() && !self.manual_mute_dpi {
            let mut changed = false;
            if self.cfg.dpi.ipset_mode == IpsetMode::Full {
                self.cfg.dpi.ipset_mode = IpsetMode::Any;
                changed = true;
                self.log(
                    LogLevel::Info,
                    "auto",
                    "Flowseal: устаревший IPSet Full автоматически переведён в Любой (any)",
                );
            }
            if self.in_game() && self.dpi.child.is_none() && self.dpi_native.is_none() {
                let mut game_changed = false;
                if self.cfg.dpi.game_filter != GameFilter::Both {
                    self.cfg.dpi.game_filter = GameFilter::Both;
                    game_changed = true;
                }
                if self.cfg.dpi.ipset_mode != IpsetMode::Any {
                    self.cfg.dpi.ipset_mode = IpsetMode::Any;
                    game_changed = true;
                }
                if game_changed {
                    changed = true;
                    self.set_auto_action("Игровой режим: TCP/UDP + Any");
                    self.log(
                        LogLevel::Info,
                        "auto",
                        "обнаружена игра — автоматически включены Game Filter (TCP и UDP) и IPSet Any",
                    );
                }
            }
            if changed {
                self.dpi_key = None;
                self.save_config();
            }
        }
        if self.dpi_hostlist_dirty
            && self
                .dpi_hostlist_reload_at
                .map(|at| Instant::now() >= at)
                .unwrap_or(false)
        {
            self.dpi_hostlist_dirty = false;
            self.dpi_hostlist_reload_at = None;
            if self.flowseal_pack.is_none() {
                self.dpi_key = None;
            }
        }
        // Пачка сохранений настроек применяется одним перезапуском: каждый
        // рестарт winws переоткрывает драйвер WinDivert, и быстрый повтор
        // ловит «object is referenced by other objects» (exit code 10).
        if let Some(at) = self.dpi_cfg_changed_at {
            if at.elapsed() >= Duration::from_millis(1500) {
                self.dpi_cfg_changed_at = None;
                self.dpi_key = None;
                self.dpi.retry_at = None;
            }
        }
        // Отложенная проверка запуска: не спим в тике, а на следующем
        // круге смотрим, удержался ли движок.
        if let Some(at) = self.dpi_verify_at {
            if Instant::now() < at {
                return;
            }
            self.dpi_verify_at = None;
            let use_flowseal = self.flowseal_pack.is_some() && self.dpi_native.is_none();
            if use_flowseal {
                self.dpi.check_alive();
            }
            let alive = if use_flowseal {
                self.dpi.child.is_some()
            } else {
                self.dpi_native
                    .as_ref()
                    .map(|h| !h.is_finished())
                    .unwrap_or(false)
            };
            let fallback_name = self.choose_strategy().1;
            let name = self
                .dpi_strategy
                .as_deref()
                .and_then(|id| {
                    self.dpi_profile_list()
                        .into_iter()
                        .find(|(pid, _)| pid == id)
                        .map(|(_, label)| label)
                })
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| {
                    if fallback_name.is_empty() {
                        "Alt11".to_string()
                    } else {
                        fallback_name
                    }
                });
            if alive {
                self.dpi_started_at = Some(Instant::now());
                self.dpi_fail_streak = 0;
                self.dpi_rotations = 0;
                self.dpi_recovery_streak = 0;
                self.dpi_recovery_at = None;
                self.dpi_switching = None;
                self.dpi_verified = None;
                // Проверка идёт в фоне: статус «работает», без «проверяю…»
                // поверх него (иначе зелёный индикатор выглядел как ошибка).
                self.dpi.set(SubState::Running, format!("профиль {name}"));
                crate::core::ai::flush_dns();
                if self.refresh_discord_sockets
                    || (!self.boot_discord_refreshed && self.running_apps.discord)
                {
                    self.boot_discord_refreshed = true;
                    self.refresh_discord_sockets = false;
                    self.reset_discord_stale_sockets();
                }
                tokio::task::spawn_blocking(winapi::trim_memory);
                let engine_kind = if use_flowseal { "Flowseal (winws)" } else { "встроенный обход" };
                self.log(
                    LogLevel::Info,
                    "zapret",
                    format!("включён {engine_kind} · {name} · проверяю трафик"),
                );
                // Быстрая проверка реального прохождения трафика: профиль считается
                // подтверждённым, только когда YouTube/Discord реально отвечают (с повторами
                // параллельного подъёма маршрутов sing-box TUN при холодном старте.
                self.dpi_verify_gen = self.dpi_verify_gen.wrapping_add(1);
                let gen_id = self.dpi_verify_gen;
                let tx = self.dpi_verify_tx.clone();
                let ctx = self.ctx.clone();
                tokio::spawn(async move {
                    let (ok, detail) = probe_dpi_verified().await;
                    let _ = tx.send((gen_id, ok, detail));
                    ctx.request_repaint();
                });
            } else {
                let raw = if use_flowseal {
                    self.collect_zapret_error(&self.dpi.info.detail)
                } else {
                    self.dpi_native
                        .as_ref()
                        .and_then(|h| h.error())
                        .unwrap_or_else(|| self.collect_zapret_error("поток обхода завершился"))
                };
                self.handle_dpi_failure(&raw, "Zapret остановлен").await;
            }
            return;
        }
        // Ключ профиля и домены считаем до проверки: если пользователь сменил
        // профиль или список, работающий движок нужно перезапустить.
        let strategy = self.choose_strategy();
        let domains = self.dpi_domains();
        let using_flowseal = self.flowseal_pack.is_some();
        // Для Flowseal у батников свои lists/, поэтому ключ только от профиля и QUIC;
        // для встроенного движка список доменов обновляем горячо без обрыва WinDivert.
        let base_key = if using_flowseal {
            format!("flowseal|{}|quic={}", strategy.0, self.cfg.dpi.block_quic)
        } else {
            self.dpi_base_key(&strategy.0)
        };
        let full_key = if using_flowseal {
            base_key.clone()
        } else {
            format!("{base_key}|{}", domains.join("\u{1}"))
        };
        let alive = if using_flowseal {
            self.dpi.check_alive();
            self.dpi.child.is_some()
        } else {
            self.dpi_native
                .as_ref()
                .map(|h| !h.is_finished())
                .unwrap_or(false)
        };
        if self.dpi.info.state == SubState::Running && alive {
            if self.dpi_key.as_deref() == Some(full_key.as_str()) {
                return;
            }
            let same_core = !using_flowseal
                && self
                    .dpi_key
                    .as_deref()
                    .map(|prev| {
                        let prev_base = prev.rsplit_once('|').map(|(a, _)| a).unwrap_or(prev);
                        prev_base == base_key
                    })
                    .unwrap_or(false);
            if same_core {
                if let Some(handle) = &self.dpi_native {
                    handle.update_domains(&domains);
                    self.dpi_key = Some(full_key);
                    return;
                }
            }
        }
        let key = full_key;
        // В игре (даже свёрнутой) не пересоздаём РАБОТАЮЩИЙ обход Flowseal:
        // каждый рестарт winws заново ставит службу WinDivert (событие 7045),
        // и античит роняет игру (Fortnite закрывается). Смена профиля и
        // настроек подождёт выхода из игры; первый запуск, пока обход ещё
        // не поднят, разрешаем - как обычный Flowseal, запущенный до игры.
        if using_flowseal
            && self.in_game()
            && (alive || self.dpi.info.state == SubState::Running)
        {
            return;
        }
        if self.dpi.info.state == SubState::Running && !alive {
            let raw = if using_flowseal {
                self.collect_zapret_error(&self.dpi.info.detail)
            } else {
                self.dpi_native
                    .as_ref()
                    .and_then(|h| h.error())
                    .unwrap_or_else(|| self.collect_zapret_error("поток обхода завершился"))
            };
            self.handle_dpi_failure(&raw, "Zapret остановился").await;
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

        if self.dpi_native.is_some() || self.dpi.child.is_some() {
            self.stop_dpi().await;
        }
        // Flowseal (winws.exe) открывает свой фильтр WinDivert: убираем сенсор на
        // несколько секунд до запуска, чтобы исключить гонку и FWP_E_IN_USE.
        if self.flowseal_pack.is_some() && self.sensor.is_some() {
            if let Some(s) = self.sensor.take() {
                let _ = tokio::task::spawn_blocking(move || s.stop()).await;
            }
            self.sensor_retry_at = Some(Instant::now() + Duration::from_secs(5));
        }
        // Если служба WinDivert зависла в RUNNING/DISABLED без единого живого процесса DPI
        // (например, после обновления или аварийного выхода), освобождаем
        // её ДО запуска winws.exe, чтобы не поймать `exit code: 10`. В игре не трогаем.
        if !self.in_game()
            && self.sensor.is_none()
            && self.dpi_native.is_none()
            && self.dpi.child.is_none()
        {
            let _ = tokio::task::spawn_blocking(|| {
                if winapi::is_windivert_service_stuck() {
                    winapi::stop_windivert_services();
                }
            })
            .await;
        }

        if let Some(sw) = &self.dpi_switching {
            self.dpi.set(SubState::Starting, format!("меняет листы: {sw}"));
        } else {
            self.dpi.set(SubState::Starting, format!("профиль {}", strategy.1));
        }

        self.prepare_flowseal_pack();
        let start_res: Result<(), String> = if let Some(pack) = &self.flowseal_pack {
            let bat = pack.join(format!("{}.bat", strategy.0));
            let winws = crate::components::flowseal::winws_exe(pack);
            match crate::components::flowseal::parse_args_for(
                &bat,
                self.cfg.dpi.game_filter,
                &self.cfg.dpi.youtube_ws,
                self.cfg.dpi.block_quic,
            ) {
                Ok(args) => {
                    let mut spec = process::SpawnSpec::new("zapret", winws, pack.join("bin"));
                    spec.args = args;
                    match process::spawn(spec, self.job.as_ref(), &self.line_tx) {
                        Ok(child) => {
                            self.dpi.child = Some(child);
                            Ok(())
                        }
                        Err(e) => Err(format!("не удалось запустить winws: {e}")),
                    }
                }
                Err(e) => Err(format!("ошибка батника {}: {e}", strategy.0)),
            }
        } else {
            match dpi_native::start_with_options(
                &strategy.0,
                &domains,
                dpi_native::DpiOptions {
                    drop_quic: self.cfg.dpi.block_quic,
                    ipset_mode: self.cfg.dpi.ipset_mode,
                    game_filter: self.cfg.dpi.game_filter,
                },
            ) {
                Ok(handle) => {
                    self.dpi_native = Some(handle);
                    Ok(())
                }
                Err(err) => Err(err),
            }
        };

        match start_res {
            Ok(()) => {
                self.dpi_key = Some(key);
                self.dpi_strategy = Some(strategy.0.clone());
                self.dpi_verified = None;
                self.dpi_verify_at = Some(Instant::now() + Duration::from_millis(900));
                self.settling_until = Some(Instant::now() + Duration::from_secs(4));
                self.invalidate_probes();
                if !self.pending_dpi_resets.is_empty() {
                    let resets = std::mem::take(&mut self.pending_dpi_resets);
                    if self.flowseal_pack.is_some() {
                        tokio::time::sleep(Duration::from_millis(120)).await;
                    }
                    for (local, remote) in resets {
                        let _ = sensor::close_tcp_connection(local, remote);
                    }
                }
                tokio::task::spawn_blocking(winapi::trim_memory);
            }
            Err(err) => {
                self.handle_dpi_failure(&err, "Zapret не запустился").await;
            }
        }
    }

    /// Достаёт реальную причину сбоя из последних строк stderr `winws.exe`/`zapret`,
    /// минуя служебные обёртки, чтобы никогда не терять причину ошибки WinDivert.
    fn collect_zapret_error(&self, fallback: &str) -> String {
        let stderr = self
            .logs
            .iter()
            .rev()
            .take(20)
            .find(|line| {
                line.source == "zapret"
                    && line.level != LogLevel::Info
                    && !line.text.starts_with("winws завершился")
                    && !line.text.starts_with("Zapret ")
            })
            .map(|line| line.text.trim().to_string())
            .filter(|s| !s.is_empty());
        let fb = fallback.trim();
        match stderr {
            Some(msg) if fb.is_empty() || msg.contains(fb) => msg,
            Some(msg) => format!("{msg} ({fb})"),
            None if !fb.is_empty() => fb.to_string(),
            None => "ошибка запуска обхода".to_string(),
        }
    }

    /// Единая обработка отказа Zapret (`tick`, `dpi_verify_at`, `start_res`):
    /// освобождает зависший WinDivert при конфликте WFP и быстро перезапускает без фейковой ошибки.
    async fn handle_dpi_failure(&mut self, raw_err: &str, prefix: &str) {
        if let Some(handle) = self.dpi_native.take() {
            handle.stop();
        }
        if let Some(mut child) = self.dpi.child.take() {
            child.stop().await;
        }
        self.dpi_key = None;
        self.dpi_started_at = None;
        self.dpi_verified = None;
        self.dpi_verify_at = None;

        let err = if raw_err.trim().is_empty() {
            "поток обхода завершился".to_string()
        } else {
            raw_err.trim().to_string()
        };
        let is_in_use = Self::is_windivert_in_use(&err);
        let is_driver = Self::is_dpi_driver_error(&err);
        self.stats.zapret_errors = self.stats.zapret_errors.saturating_add(1);
        let delay_backoff = self.dpi_backoff();
        let attempt = self.dpi_fail_streak;

        let (unloaded, anticheat_active) = if is_in_use {
            if let Some(s) = self.sensor.take() {
                let _ = tokio::task::spawn_blocking(move || s.stop()).await;
            }
            self.sensor_retry_at = Some(Instant::now() + Duration::from_secs(6));
            let no_own_handles =
                self.sensor.is_none() && self.dpi_native.is_none() && self.dpi.child.is_none();
            let in_game = self.in_game();
            tokio::task::spawn_blocking(move || {
                // В игре чужие процессы не трогаем: перезагрузка драйвера
                // WinDivert роняет античит.
                if !in_game {
                    winapi::kill_conflicting_dpi_processes();
                }
                let ac = winapi::is_anticheat_active();
                // Вне игры пробуем до 3 раз; при активной игре/античите выгрузку
                // ядерного драйвера не делаем вовсе - именно переоткрытие
                // WinDivert во время игры роняет Fortnite/EAC.
                let safe_to_unload = no_own_handles && !in_game && !ac && attempt <= 3;
                if safe_to_unload {
                    let clean = winapi::stop_windivert_services();
                    (clean, ac)
                } else {
                    (false, ac)
                }
            })
            .await
            .unwrap_or((false, false))
        } else {
            (false, false)
        };

        let (delay, state, detail) = if is_in_use && unloaded && attempt <= 2 {
            (
                Duration::from_secs(2),
                SubState::Starting,
                "освобождаю фильтр WinDivert - перезапуск…".to_string(),
            )
        } else if is_in_use && (self.in_game() || anticheat_active) {
            if attempt <= 1 && unloaded {
                (
                    Duration::from_secs(2),
                    SubState::Starting,
                    "перезапускаю фильтр Zapret…".to_string(),
                )
            } else {
                let blocker = winapi::anticheat_blocker_name()
                    .or_else(|| {
                        self.game
                            .active
                            .then(|| self.game.process.as_str())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or("игру");
                (
                    Duration::from_secs(30),
                    SubState::Error,
                    format!("WinDivert занят - закройте {blocker}"),
                )
            }
        } else if is_in_use {
            (
                delay_backoff.max(Duration::from_secs(30)),
                SubState::Error,
                "фильтр WinDivert занят другой программой - закройте сторонний Zapret/VPN"
                    .to_string(),
            )
        } else {
            (delay_backoff, SubState::Error, err.clone())
        };
        // В игре не долбим драйвер повторами (каждый рестарт winws заново
        // ставит службу WinDivert и роняет античит): одна попытка в 5 минут.
        let delay = if self.in_game() {
            delay.max(Duration::from_secs(300))
        } else {
            delay
        };
        self.dpi.set(state, detail);
        self.dpi.retry_at = Some(Instant::now() + delay);

        self.log(
            LogLevel::Warn,
            "zapret",
            format!(
                "{prefix}: {err} · следующая попытка через {} с",
                delay.as_secs()
            ),
        );
        if self.cfg.dpi.auto_strategy && !is_driver {
            self.rotate_strategy(delay);
        }
    }

    fn is_windivert_in_use(err: &str) -> bool {
        let lower = err.to_ascii_lowercase();
        lower.contains("-2144206838")
            || lower.contains("0x8032000a")
            || lower.contains("referenced by other objects")
            || lower.contains("error opening filter")
            || lower.contains("exit code: 10")
            || lower.contains("exit code 10")
            || lower.contains("код 10")
            || lower.contains("service marked for deletion")
            || lower.contains("marked for deletion")
            || lower.contains("cannot be deleted")
            || lower.contains("error_service_disabled")
            || lower.contains("1072")
    }

    fn is_dpi_driver_error(err: &str) -> bool {
        let lower = err.to_ascii_lowercase();
        Self::is_windivert_in_use(err)
            || lower.contains("windivert")
            || lower.contains("invalid parameter")
            || lower.contains("access is denied")
            || lower.contains("отказано в доступе")
            || lower.contains("драйвер")
            || lower.contains("driver")
            || lower.contains("администратор")
    }

    /// Следующий профиль по кругу. Возвращает true, если профиль сменился.
    /// Не перебирает дольше одного полного круга подряд в рамках серии ошибок.
    fn rotate_strategy(&mut self, delay: Duration) -> bool {
        let list = self.dpi_profile_list();
        let total = list.len();
        if total <= 1 || self.dpi_rotations as usize >= total {
            return false;
        }
        let current = self
            .cfg
            .dpi
            .strategy
            .clone()
            .or_else(|| self.dpi_strategy.clone());
        let pos = current
            .as_deref()
            .and_then(|id| list.iter().position(|(pid, _)| pid == id));
        let (next_id, next_name) = match pos {
            Some(i) => list[(i + 1) % total].clone(),
            None => list[0].clone(),
        };
        if current.as_deref() == Some(next_id.as_str()) {
            return false;
        }
        self.dpi_rotations = self.dpi_rotations.saturating_add(1);
        let prev_name = current
            .as_deref()
            .and_then(|id| list.iter().find(|(pid, _)| pid == id).map(|(_, n)| n.clone()))
            .unwrap_or_else(|| "текущий".to_string());
        self.dpi_switching = Some(format!("{prev_name} → {next_name}"));
        self.cfg.dpi.strategy = Some(next_id.clone());
        self.dpi_key = None;
        let next_retry = Instant::now() + delay;
        if self.dpi.retry_at.map(|r| next_retry > r).unwrap_or(true) {
            self.dpi.retry_at = Some(next_retry);
        }
        self.learned_mut_best(&next_id);
        self.save_config();
        self.log(
            LogLevel::Warn,
            "zapret",
            format!(
                "профиль «{prev_name}» не подошёл - пробую «{next_name}» ({}/{})",
                self.dpi_rotations,
                total
            ),
        );
        true
    }

    /// Трафик не идёт, хотя обход запущен: запускаем быстрый фоновый подбор
    /// стратегий БЕЗ остановки текущего Zapret и переключаем только на лучший
    /// вариант (если текущий уступает).
    async fn try_dpi_recovery(&mut self, names: &str) -> bool {
        if !self.admin || self.bench.lock().view.running || self.in_game() || self.dpi_paused_for_game {
            return false;
        }
        if !self.cfg.dpi.auto_strategy {
            return false;
        }
        // На встроенном движке фоновый переподбор запрещён (слишком нестабилен и рвёт сеть);
        // а во время активного Discord стараемся не запускать тяжёлый перебор Flowseal.
        if self.flowseal_pack.is_none() || self.running_apps.discord {
            return false;
        }
        let Some(started) = self.dpi_started_at else {
            return false;
        };
        if started.elapsed() < Duration::from_secs(12) {
            return false;
        }
        if self
            .dpi_recovery_at
            .map(|t| t > Instant::now())
            .unwrap_or(false)
        {
            return false;
        }
        if self.last_probe.map(|t| t < started).unwrap_or(true) {
            return false;
        }
        let current_id = self.choose_strategy().0;
        let default_id = self
            .dpi_profile_list()
            .first()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| dpi_native::default_profile_id().to_string());
        if current_id != default_id
            && self
                .dpi_bench_switched_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(45))
        {
            self.dpi_bench_switched_at = None;
            if !self.dpi_bad_strategies.contains(&current_id) {
                self.dpi_bad_strategies.push(current_id.clone());
            }
            let prev_name = self.choose_strategy().1;
            self.cfg.dpi.strategy = Some(default_id.clone());
            self.cfg.dpi.best_by_network.insert(self.network.clone(), default_id.clone());
            self.dpi_strategy = Some(default_id);
            self.dpi_key = None;
            self.dpi.retry_at = None;
            self.save_config();
            self.log(
                LogLevel::Warn,
                "zapret",
                format!("профиль «{prev_name}» не удержал реальный трафик - откат на базовый профиль"),
            );
            return true;
        }
        self.dpi_recovery_streak = self.dpi_recovery_streak.saturating_add(1);
        self.dpi_recovery_at = Some(Instant::now() + Duration::from_secs(60));
        self.cooldown_until = Some(Instant::now() + Duration::from_secs(16));
        self.log(
            LogLevel::Info,
            "zapret",
            format!("{names}: проверяю профили Flowseal"),
        );
        self.set_auto_action("Проверяю профили Zapret…");
        if self
            .last_auto_bench
            .map(|t| t.elapsed() >= Duration::from_secs(900))
            .unwrap_or(true)
        {
            self.last_auto_bench = Some(Instant::now());
            self.start_benchmark(false).await;
        }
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

    /// Текущий профиль (id, имя) с учётом движка (Flowseal или встроенный) и кэша сети.
    fn choose_strategy(&self) -> (String, String) {
        let list = self.dpi_profile_list();
        if list.is_empty() {
            return (String::new(), String::new());
        }
        let map_id = |raw: &str| -> String {
            if self.flowseal_pack.is_some() {
                if raw == "native-alt11" {
                    return "general (ALT11)".to_string();
                }
                if raw == "native-general" {
                    return "general".to_string();
                }
                if raw.starts_with("native-") {
                    return "general (ALT11)".to_string();
                }
                raw.to_string()
            } else {
                normalize_strategy_id(raw)
            }
        };
        let chosen = self
            .cfg
            .dpi
            .strategy
            .as_deref()
            .map(&map_id)
            .or_else(|| {
                self.learned
                    .network(&self.network)
                    .and_then(|n| {
                        n.best_strategy
                            .as_deref()
                            .or_else(|| n.working_strategies.first().map(|s| s.as_str()))
                            .map(&map_id)
                    })
            })
            .unwrap_or_else(|| list[0].0.clone());
        let first = list[0].clone();
        list.into_iter()
            .find(|(id, _)| *id == chosen)
            .unwrap_or(first)
    }

    /// Домены заблокированных и гео-ограниченных сервисов: маршрут по умолчанию
    /// для раздельного режима. Инфраструктурные корни (Google, Cloudflare,
    /// GitHub, Steam) сюда не входят, чтобы split VPN не забирал «весь комп».
    fn default_split_domains() -> Vec<String> {
        targets::services()
            .iter()
            .filter(|s| !matches!(s.id, "cloudflare" | "google" | "github" | "steam"))
            .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
            .filter(|d| d.parse::<std::net::IpAddr>().is_err() && !is_core_infra_domain(d))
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
        let mut out = collect_dpi_domains(
            self.cfg.dpi.ai_bypass,
            &self.cfg.dpi.hostlist_extra,
            &self.cfg.dpi.hostlist_exclude,
            learned,
        );
        if self.cfg.vpn.enabled_on_start && !self.cfg.vpn.full_tunnel {
            out.retain(|d| !Self::DISCORD_VPN_DOMAINS.iter().any(|v| Self::domain_matches(d, v)));
        }
        out
    }

    /// Домены, которые сейчас держит Zapret. В раздельном VPN их отдавать
    /// нельзя: один и тот же поток обрабатывают TUN и WinDivert, и голос
    /// Discord «подключается и отваливается». Исключение - домены, которые
    /// Auto уже отправил в VPN: значит, обход именно там не справился.
    /// Домены Discord, отвечающие за веб, шлюз, магазин, биллинг, Orbs и платежи:
    /// при включённом VPN идут через VPN (чтобы страна биллинга, цены и
    /// платёжные проверки соответствовали VPN-серверу), а голос (`discord.media`,
    /// `discordapp.net` и UDP RTP) остаётся в Zapret.
    const DISCORD_VPN_DOMAINS: &[&str] = &[
        "discord.com",
        "ptb.discord.com",
        "canary.discord.com",
        "discordapp.com",
        "discord.co",
        "discord.new",
        "dis.gd",
        "discordstatus.com",
        "status.discord.com",
        "cdn.discordapp.com",
        "media.discordapp.net",
        "dl.discordapp.net",
        "images-ext-1.discordapp.net",
        "images-ext-2.discordapp.net",
        "discord-activities.com",
        "discordmerch.com",
        "discord.gift",
        "discord.gifts",
        "stripe.com",
        "stripecdn.com",
        "stripe.network",
        "adyen.com",
        "adyenpayments.com",
        "paypal.com",
        "paypalobjects.com",
        "braintree-api.com",
        "braintreegateway.com",
        "xsolla.com",
        "hcaptcha.com",
        "arkoselabs.com",
        "forter.com",
        "sift.com",
        "siftscience.com",
        "riskified.com",
        "sentry.io",
    ];

    fn domain_matches(domain: &str, root: &str) -> bool {
        let d = domain.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase();
        let r = root.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase();
        !d.is_empty() && !r.is_empty() && (d == r || d.ends_with(&format!(".{r}")))
    }

    fn dpi_owned_domains(&self) -> Vec<String> {
        let dpi_active_or_expected = (self.cfg.dpi.enabled_on_start
            && matches!(
                self.dpi.info.state,
                SubState::Running | SubState::Starting
            ))
            || (self.cfg.auto.enabled
                && self.cfg.auto.prefer_zapret
                && self.admin
                && self.dpi_blocked_for.as_deref() != Some(self.network.as_str()));
        if !dpi_active_or_expected {
            return Vec::new();
        }
        let learned: &[String] = self
            .learned
            .network(&self.network)
            .map(|net| net.vpn_domains.as_slice())
            .unwrap_or(&[]);
        targets::services()
            .iter()
            .flat_map(|s| {
                // YouTube и голосовой/шлюзовой Discord при prefer_zapret остаются у Zapret,
                // кроме магазинных/веб/платёжных доменов Discord.
                let prefer_dpi = self.cfg.auto.prefer_zapret
                    && matches!(s.id, "youtube" | "discord" | "soundcloud" | "twitch");
                s.domains.iter().map(move |d| (*d, prefer_dpi))
            })
            .filter(|(d, _)| d.parse::<std::net::IpAddr>().is_err())
            .filter(|(d, _)| !Self::DISCORD_VPN_DOMAINS.iter().any(|v| Self::domain_matches(d, v)))
            .filter(|(d, _)| {
                !self
                    .cfg
                    .dpi
                    .hostlist_exclude
                    .iter()
                    .any(|ex| Self::domain_matches(d, ex))
                    && !learned.iter().any(|known| Self::domain_matches(known, d))
            })
            .map(|(d, _)| d.to_string())
            .collect()
    }

    async fn stop_dpi(&mut self) {
        self.dpi.set(SubState::Stopping, "остановка");
        if let Some(mut child) = self.dpi.child.take() {
            child.stop().await;
        }
        if let Some(handle) = self.dpi_native.take() {
            // Поток блокируется в recv(): будим пакетом и ждём не дольше 4 с.
            let _ = tokio::task::spawn_blocking(move || handle.stop()).await;
        }
        self.dpi_key = None;
        self.dpi_strategy = None;
        self.dpi_started_at = None;
        self.dpi_verify_at = None;
        self.dpi_verified = None;
        if !self.cfg.dpi.enabled_on_start {
            self.dpi_switching = None;
            self.dpi.set(SubState::Off, "выключено");
        } else if let Some(sw) = &self.dpi_switching {
            self.dpi.set(SubState::Starting, format!("меняет листы: {sw}"));
        } else {
            self.dpi.set(SubState::Off, "выключено");
        }
    }

    // ─────────────────────────────────────── VPN

    async fn ensure_vpn(&mut self) {
        if self.bench.lock().view.running
            || self.vpn_paused_for_game
            || (self.in_game()
                && self.cfg.auto.game_mode.enabled
                && self.cfg.auto.game_mode.pause_vpn_in_game)
        {
            return;
        }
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
            let pending_split_dns = self.vpn_pending_split_dns.take();
            self.vpn.check_alive();
            if self.vpn.child.is_some() {
                if let Some((key, name, mode, tunnel, local_port)) = pending {
                    self.vpn_key = Some(key);
                    self.vpn_engine = Some("sing-box".to_string());
                    self.vpn_started_at = Some(Instant::now());
                    self.vpn_fail_streak = 0;
                    self.proxy_ok = None;
                    self.last_proxy.clear();
                    self.vpn_dial_timeouts.clear();
                    let card_label = if mode.contains("полный") {
                        format!("{name} · полный")
                    } else if mode.contains("локальный") {
                        format!("{name} · прокси")
                    } else {
                        name.clone()
                    };
                    self.vpn.set(SubState::Running, card_label);
                    if !tunnel {
                        crate::platform::sysproxy::clear_split_dns();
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
                    } else if let Some(split_domains) = pending_split_dns {
                        crate::platform::sysproxy::apply_split_dns(&split_domains, "198.18.0.2");
                        self.sysproxy_on = true;
                        if let Some(pac_port) = self.pac_port {
                            *self.pac_body.lock() = build_pac_script(&split_domains, local_port);
                            let pac_url = format!("http://127.0.0.1:{pac_port}/split.pac");
                            let _ = crate::platform::sysproxy::apply_pac(&pac_url);
                        }
                    } else {
                        crate::platform::sysproxy::clear();
                        crate::platform::sysproxy::clear_split_dns();
                        self.sysproxy_on = false;
                    }
                    crate::core::ai::flush_dns();
                    if self.refresh_discord_sockets {
                        self.refresh_discord_sockets = false;
                        self.reset_discord_stale_sockets();
                    }
                    self.log(
                        LogLevel::Info,
                        "vpn",
                        format!("sing-box запущен · {name} · {mode}"),
                    );
                    self.direct_ok_streak = 0;
                    if !self.in_game() {
                        if let Some(child) = &self.vpn.child {
                            let pid = child.pid;
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_millis(400)).await;
                                let _ = tokio::task::spawn_blocking(move || {
                                    winapi::trim_process_memory(pid);
                                })
                                .await;
                            });
                        }
                    }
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
        // выключаем - приостанавливаем VPN и предлагаем это сделать человеку.
        // А вот WARP-прокси (WarpProxy on port N) просто слушает порт и нашим
        // маршрутам не мешает - из-за него VPN ставить на паузу нельзя.
        if self.warp_connected && self.warp_proxy.is_none() {
            if self.vpn.child.is_some() || self.vpn_native.is_some() {
                self.stop_vpn().await;
                self.log(
                    LogLevel::Info,
                    "vpn",
                    "WARP забрал маршруты - VPN приостановлен",
                );
            }
            self.vpn.set(
                SubState::Paused,
                "WARP включён - VPN приостановлен, чтобы не конфликтовали маршруты",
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
            if self.vpn.info.state == SubState::Error
                && (self.vpn.child.is_some() || self.vpn_native.is_some() || self.sysproxy_on)
            {
                // Гасим нерабочий туннель/прокси, чтобы не блокировать интернет,
                // но оставляем карточку гореть красным в SubState::Error.
                let err_detail = self.vpn.info.detail.clone();
                let until = self.vpn.retry_at;
                self.stop_vpn().await;
                self.vpn.set(SubState::Error, err_detail);
                self.vpn.retry_at = until;
            }
            return;
        }
        if self.cfg.auto.enabled && self.vpn.info.state == SubState::Error && self.vpn.info.detail == "VPN не работает" {
            // Серверы ранее не работали: проверяем доступность тихо в фоне раз в 90 с,
            // не поднимая TUN и не трогая системный прокси, пока не найдётся живой сервер.
            if !self.in_game() && !self.vpn_bg_busy {
                self.spawn_vpn_bg_check();
            }
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(90));
            return;
        }
        let Some(entry) = self.effective_server() else {
            if self.vpn.child.is_some() || self.vpn_native.is_some() || self.sysproxy_on {
                self.stop_vpn().await;
            }
            self.cfg.vpn.enabled_on_start = false;
            self.save_config();
            let detail = if self.cfg.servers.is_empty() {
                "Добавьте подписку или сервер VPN"
            } else {
                "в подписке только заглушки - обновите её"
            };
            self.vpn.set(SubState::Off, detail);
            self.log(LogLevel::Warn, "vpn", detail);
            self.vpn.retry_at = None;
            return;
        };
        let server_id = entry.id.clone();
        let outbound = entry.parsed.outbound.clone();
        // Имя уходит только в статус и журнал, поэтому сразу чистим эмодзи:
        // в Inter флагов нет, и вместо них рисовались бы чужие глифы.
        let server_name = crate::util::display_name(&entry.parsed.name);

        let mut params = singbox::ConfigParams::from_config(&self.cfg, Some(outbound.clone()));
        params.warp_proxy_port = crate::platform::warp::proxy_mode();
        // Раздельный режим без явного списка целей: ведём через VPN все
        // проблемные сервисы, иначе «включённый VPN» не влияет ни на что.
        if !params.full_tunnel
            && params.split_domains.is_empty()
            && params.split_ips.is_empty()
            && params.split_processes.is_empty()
        {
            params.split_domains = Self::default_split_domains();
        }
        // Обход ИИ и биллинг Discord: в раздельном режиме ИИ-домены (включая Gemini API/BotGuard)
        // и магазин/биллинг Discord всегда идут через VPN, если VPN включён.
        if !params.full_tunnel {
            for domain in crate::core::ai::domains() {
                if !params.split_domains.contains(&domain) {
                    params.split_domains.push(domain);
                }
            }
            for d in Self::DISCORD_VPN_DOMAINS {
                let s = (*d).to_string();
                if !params.split_domains.contains(&s) {
                    params.split_domains.push(s);
                }
            }
            // Логин-инфраструктура и прочее, работающее напрямую: слабый узел
            // не должен ломать вход в аккаунт Google и телеметрию.
            params
                .split_domains
                .retain(|d| !is_direct_only_domain(d));
        }
        // Пока Zapret работает (или должен стартовать в Auto), VPN не должен забирать
        // YouTube, голос Discord и другие DPI-домены (включая поддомены вроде www.youtube.com
        // и *.googlevideo.com): двойная обработка (TUN + WinDivert) ломает трафик.
        // Исключение - ИИ-сервисы и магазин/биллинг Discord: они всегда идут через VPN.
        if !params.full_tunnel {
            let owned = self.dpi_owned_domains();
            if !owned.is_empty() {
                let ai = crate::core::ai::domains();
                params.split_domains.retain(|domain| {
                    ai.iter().any(|d| Self::domain_matches(domain, d))
                        || Self::DISCORD_VPN_DOMAINS
                            .iter()
                            .any(|d| Self::domain_matches(domain, d))
                        || !owned.iter().any(|own| Self::domain_matches(domain, own))
                });
            }
        }
        if !self.admin {
            params.tunnel = false;
            params.full_tunnel = false;
            params.route_local_proxy = true;
        }

        // Своё ядро умеет только локальный прокси: если нужен TUN -
        // остаётся sing-box. Проверяем протокол до запуска внешнего процесса.
        let native_protocol = if self.cfg.vpn.native_core && !params.tunnel {
            vpn_native::protocol_of(&outbound)
        } else {
            None
        };

        let mut split = params.split_domains.clone();
        split.sort();
        let mut split_ips = params.split_ips.clone();
        split_ips.sort();
        let mut split_procs = params.split_processes.clone();
        split_procs.sort();
        let mut bypass_procs = params.bypass_processes.clone();
        bypass_procs.sort();
        let key_body = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}",
            server_id,
            split.join(","),
            split_ips.join(","),
            split_procs.join(","),
            bypass_procs.join(","),
            params.route_local_proxy,
            self.cfg.vpn.native_core,
            params.local_port,
            params.direct_port,
            params.proxy_port,
            params.tunnel,
            params.full_tunnel,
            params.warp_proxy_port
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
            self.vpn_start_seq += 1;
            self.vpn.set(SubState::Starting, "запуск Rust-ядра");
            match vpn_native::start_on(outbound.clone(), &[params.local_port, params.proxy_port]).await {
                Ok(proxy) => {
                    let port = proxy.port();
                    self.vpn_native = Some(proxy);
                    self.vpn_key = Some(rust_key.clone());
                    self.vpn_engine = Some(format!("Rust · {protocol}"));
                    self.vpn_started_at = Some(Instant::now());
                    self.vpn_fail_streak = 0;
                    self.proxy_ok = None;
                    self.last_proxy.clear();
                    self.vpn_dial_timeouts.clear();
                    self.vpn.set(
                        SubState::Running,
                        format!("{server_name} · прокси"),
                    );
                    crate::core::ai::flush_dns();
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
                    // Порт занят или протокол всё же не наш - честно
                    // откатываемся на sing-box, а не оставляем VPN мёртвым.
                    self.log(
                        LogLevel::Warn,
                        "vpn",
                        format!("Rust-ядро не поднялось ({err:#}) - пробую sing-box"),
                    );
                }
            }
        }

        let Some(install) = singbox::resolve(
            self.cfg.components.singbox_path.as_deref(),
            &self.paths.singbox_dir(),
        ) else {
            // VPN включён, а sing-box ещё не скачан - если протокол поддерживается
            // встроенным Rust-ядром, поднимаем локальный прокси сразу, не дожидаясь загрузки.
            self.ensure_component(download::Component::SingBox);
            if self.cfg.vpn.native_core {
                if let Some(protocol) = vpn_native::protocol_of(&outbound) {
                    if let Some(prev) = self.vpn_native.take() {
                        prev.stop();
                    }
                    if let Ok(proxy) = vpn_native::start_on(
                        outbound.clone(),
                        &[params.local_port, params.proxy_port],
                    )
                    .await
                    {
                        let port = proxy.port();
                        self.vpn_native = Some(proxy);
                        self.vpn_key = Some(rust_key.clone());
                        self.vpn_engine = Some(format!("Rust · {protocol}"));
                        self.vpn_started_at = Some(Instant::now());
                        self.vpn_fail_streak = 0;
                        self.proxy_ok = None;
                        self.last_proxy.clear();
                        self.vpn_dial_timeouts.clear();
                        self.vpn
                            .set(SubState::Running, format!("{server_name} · прокси"));
                        crate::core::ai::flush_dns();
                        let _ = crate::platform::sysproxy::apply(port).map(|()| {
                            self.sysproxy_on = true;
                        });
                        self.log(
                            LogLevel::Info,
                            "vpn",
                            format!("Rust-ядро (резерв пока качается sing-box): {protocol} · {server_name} · SOCKS5 :{port}"),
                        );
                        return;
                    }
                }
            }
            self.vpn.set(SubState::NotInstalled, "sing-box скачивается…");
            self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(30));
            return;
        };
        if params.tunnel && install.wintun.is_none() {
            self.log(
                LogLevel::Warn,
                "vpn",
                "wintun.dll не найден - TUN недоступен, работаю как локальный прокси",
            );
            params.tunnel = false;
            params.route_local_proxy = true;
        }
        let mut xray_child = None;
        if crate::components::xhttp::is_xhttp(&outbound) {
            match crate::components::xhttp::start(&outbound, &self.paths.runtime, self.job.as_ref(), &self.line_tx).await {
                Ok((child, proxy, _)) => {
                    params.outbound = Some(proxy);
                    xray_child = Some(child);
                }
                Err(err) => {
                    self.vpn.set(SubState::Error, format!("XHTTP: {err}"));
                    self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(10));
                    return;
                }
            }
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

        // Не тормозим холодный старт лишним запуском `sing-box check` (~5-6 с при загрузке
        // Windows), если ровно этот `config.json` для этого бинарника уже проверялся.
        let val_marker = dir.join("config.validated.key");
        let val_key = std::fs::read(&config_path)
            .ok()
            .map(|bytes| format!("{}|{}", install.exe.display(), crate::util::sha256_hex(&bytes)));
        let already_validated = self.vpn_fail_streak == 0
            && val_key.is_some()
            && std::fs::read_to_string(&val_marker).ok().as_deref() == val_key.as_deref();
        if !already_validated {
            self.vpn_start_seq += 1;
            self.vpn.set(SubState::Starting, "проверка конфигурации");
            if let Err(err) = singbox::validate(&install.exe, &config_path).await {
                self.log(LogLevel::Error, "vpn", format!("sing-box отверг конфиг: {err}"));
                self.vpn.set(SubState::Error, err);
                self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(20));
                return;
            }
            if let Some(key) = &val_key {
                let _ = std::fs::write(&val_marker, key);
            }
        } else {
            self.vpn_start_seq += 1;
            self.vpn.set(SubState::Starting, "запуск VPN");
        }
        if self.vpn.child.is_some() || self.vpn_native.is_some() {
            self.vpn_start_seq = self.vpn_start_seq.max(2);
            self.stop_vpn().await;
            self.vpn.set(
                SubState::Starting,
                if self.vpn_switching {
                    "переключаю сервер…"
                } else {
                    "переподключаю…"
                },
            );
        }

        let vpn_bin = singbox::prepare_vpn_binary(&install, &dir);
        // Достаточный запас кучи (32 МБ) и 4 потока Go, чтобы TUN-ретрансляция
        // игрового UDP (direct bypass) и DNS не замирали на частых Stop-The-World GC.
        let spec = process::SpawnSpec::new("sing-box", vpn_bin, dir.clone())
            .args([
                "run".to_string(),
                "-c".to_string(),
                config_path.to_string_lossy().into_owned(),
            ])
            .env("GOMEMLIMIT", "32MiB")
            .env("GOGC", "60")
            .env("GOMAXPROCS", "4")
            .env("GODEBUG", "madvdontneed=1");
        match process::spawn(spec, self.job.as_ref(), &self.line_tx) {
            Ok(child) => {
                self.vpn.child = Some(child);
                self.vpn_xray = xray_child;
                let mode = if params.tunnel {
                    if params.full_tunnel {
                        "полный туннель"
                    } else {
                        "раздельный туннель"
                    }
                } else if self.admin {
                    "локальный прокси"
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
                self.vpn_pending_split_dns = if singbox::is_selective_split(&params) {
                    Some(
                        params
                            .split_domains
                            .iter()
                            .filter(|d| {
                                !Self::domain_matches(d, "discord.media")
                                    && !Self::domain_matches(d, "discord.gg")
                            })
                            .cloned()
                            .collect(),
                    )
                } else {
                    None
                };
                self.vpn_verify_at = Some(Instant::now() + Duration::from_millis(1100));
                self.offline_since = None;
                self.settling_until = Some(Instant::now() + Duration::from_secs(6));
                self.invalidate_probes();
            }
            Err(err) => {
                self.log(LogLevel::Error, "vpn", format!("не удалось запустить sing-box: {err}"));
                self.vpn.set(SubState::Error, err.to_string());
                self.vpn.retry_at = Some(Instant::now() + Duration::from_secs(10));
            }
        }
    }

    async fn stop_vpn(&mut self) {
        self.invalidate_probes();
        self.vpn_dial_timeouts.clear();
        self.vpn_access_errors.clear();
        // Соединение было поднято: следующий старт - переподключение, а не
        // «первый запуск» (в шапке не должно мелькать «Запуск…»).
        self.vpn_reconnect = self.vpn.info.state.is_running()
            || self.vpn.info.state == SubState::Starting;
        self.vpn.set(SubState::Stopping, "остановка");
        if let Some(mut child) = self.vpn.child.take() {
            child.stop().await;
        }
        if let Some(proxy) = self.vpn_native.take() {
            proxy.stop();
        }
        if let Some(mut child) = self.vpn_xray.take() {
            child.stop().await;
        }
        self.vpn_key = None;
        self.vpn_engine = None;
        self.vpn_verify_at = None;
        self.vpn_started_at = None;
        self.vpn_fail_streak = 0;
        self.vpn_pending = None;
        self.vpn_pending_split_dns = None;
        self.vpn.set(SubState::Off, "выключено");
        // Без TUN браузер ходит через системный прокси - снимаем его, иначе
        // после остановки VPN интернет останется «мёртвым».
        crate::platform::sysproxy::clear();
        crate::platform::sysproxy::clear_split_dns();
        crate::core::ai::flush_dns();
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
                self.tg_stall_track = None;
                self.last_tg_probe = None;
                let upstream = self
                    .tg_media_vpn_until
                    .filter(|t| *t > Instant::now())
                    .and_then(|_| self.vpn_socks_addr());
                if let Some(handle) = &self.tg_native {
                    handle.set_upstream_socks(upstream);
                }
                let detail = self.tg_status_detail(upstream.is_some());
                self.tg.set(SubState::Running, detail);
                self.log(
                    LogLevel::Info,
                    "tgws",
                    format!("встроенный прокси Telegram слушает {}", self.cfg.tg.port),
                );
                return;
            }
            if !alive || Instant::now() >= deadline {
                self.tg_verify_deadline = None;
                // Настоящая причина: занятый порт (сторонний TgWsProxy) -
                // отдельная ошибка и быстрый повтор, как только порт освободится.
                let native_err = self
                    .tg_native
                    .as_ref()
                    .and_then(|h| h.error())
                    .unwrap_or_default();
                let low = native_err.to_ascii_lowercase();
                let (err, retry) = if low.contains("10048")
                    || low.contains("address already in use")
                    || low.contains("отказано в доступе к порту")
                {
                    (
                        format!(
                            "порт {} занят другой программой - выключите сторонний TgWsProxy",
                            self.cfg.tg.port
                        ),
                        Duration::from_secs(3),
                    )
                } else if !native_err.trim().is_empty() {
                    (native_err, Duration::from_secs(8))
                } else {
                    (
                        format!(
                            "не слушает порт {} - проверьте хост и секрет",
                            self.cfg.tg.port
                        ),
                        Duration::from_secs(8),
                    )
                };
                if let Some(handle) = self.tg_native.take() {
                    handle.stop().await;
                }
                self.tg_key = None;
                self.tg.set(SubState::Error, err);
                self.tg.retry_at = Some(Instant::now() + retry);
            }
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
        if self.tg.info.state == SubState::Running
            && self.tg_key.as_deref() == Some(key.as_str())
        {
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
        if self.tg_key.as_deref() == Some(key.as_str()) && self.tg_native.is_some() {
            return;
        }
        if self.tg_native.is_some() {
            self.stop_tg().await;
        }
        let killed_tg = winapi::kill_conflicting_tg_processes()
            + winapi::kill_process_listening_on_port(self.cfg.tg.port);
        if killed_tg > 0 {
            self.log(
                LogLevel::Info,
                "tgws",
                format!(
                    "остановлен сторонний TgWsProxy (освобождён порт {})",
                    self.cfg.tg.port
                ),
            );
            tokio::time::sleep(Duration::from_millis(120)).await;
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
                self.log(LogLevel::Error, "tgws", format!("TgWsProxy не запустился: {err}"));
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
        self.tg_stall_track = None;
        self.tg.set(SubState::Off, "выключено");
    }

    fn vpn_socks_addr(&self) -> Option<std::net::SocketAddr> {
        if !self.vpn.info.state.is_running() || self.proxy_ok == Some(false) {
            return None;
        }
        let port = if let Some(ref native) = self.vpn_native {
            native.port()
        } else if self.vpn.child.is_some() {
            self.cfg.vpn.socks_proxy_port
        } else {
            return None;
        };
        Some(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
    }

    /// Следит за здоровьем TgWsProxy: по умолчанию прокси работает сам напрямую /
    /// через Cloudflare без VPN. Если загрузка медиа (картинки/гифки/видео)
    /// действительно зависает, сначала обновляет каналы прокси, и только при
    /// повторном сбое временно (на 120 с) страхует медиа через VPN.
    fn poll_tg_health(&mut self) {
        while let Ok(ok) = self.tg_probe_rx.try_recv() {
            self.tg_probe_busy = false;
            self.tg_direct_ok = Some(ok);
            if !ok && self.cfg.tg.auto_mode && !self.cfg.tg.use_cfproxy {
                self.cfg.tg.use_cfproxy = true;
                self.tg_key = None;
                self.tg_direct_ok = None;
                self.last_tg_probe = None;
                self.save_config();
                self.log(
                    LogLevel::Info,
                    "tgws",
                    "прямой шлюз недоступен - включаю Cloudflare для TgWsProxy",
                );
            }
        }

        if !self.cfg.tg.enabled_on_start
            || self.tg_verify_deadline.is_some()
            || self.tg_native.is_none()
        {
            return;
        }

        let now = Instant::now();
        if self.tg_media_vpn_until.map(|t| now >= t).unwrap_or(false) {
            self.tg_media_vpn_until = None;
            self.tg_restart_done = false;
        }

        let due = self
            .last_tg_probe
            .map(|t| t.elapsed() >= Duration::from_secs(30))
            .unwrap_or(true);
        if due && !self.tg_probe_busy && self.online && !self.in_game() {
            self.tg_probe_busy = true;
            self.last_tg_probe = Some(now);
            let tx = self.tg_probe_tx.clone();
            let direct_port = if self.vpn.child.is_some() {
                Some(self.cfg.vpn.socks_direct_port)
            } else {
                None
            };
            let use_cfproxy = self.cfg.tg.use_cfproxy;
            tokio::spawn(async move {
                let _ = tx.send(tgws::upstream_direct_ok(direct_port, use_cfproxy).await);
            });
        }

        let media_via_vpn = self.tg_media_vpn_until.map(|t| now < t).unwrap_or(false);
        let socks = if media_via_vpn {
            self.vpn_socks_addr()
        } else {
            None
        };

        let changed_upstream = self
            .tg_native
            .as_ref()
            .map(|handle| {
                let changed = handle.has_upstream_socks() != socks.is_some();
                if changed {
                    handle.set_upstream_socks(socks);
                }
                changed
            })
            .unwrap_or(false);
        if changed_upstream {
            self.tg_stall_track = None;
            self.log(
                LogLevel::Info,
                "tgws",
                if socks.is_some() {
                    "TgWsProxy: временная страховка медиа через VPN (120 с)".to_string()
                } else {
                    "TgWsProxy: возврат на стандартную работу без VPN".to_string()
                },
            );
        }

        let Some(st) = self.tg_native.as_ref().map(|h| h.stats()) else {
            return;
        };
        let mut stalled = false;
        if st.active > 0 {
            match self.tg_stall_track {
                None => {
                    self.tg_stall_track = Some((st.up, st.down, now));
                }
                Some((prev_up, prev_down, since)) => {
                    // Считаем зависанием только заметную передачу/запрос (>= 8 КБ) при нулевом
                    // скачивании 15 с подряд. Одиночные keepalive-пинги сбрасывают таймер,
                    // чтобы в простое не спамить ложными перезапусками каждые 2 минуты.
                    if st.down > prev_down {
                        self.tg_stall_track = Some((st.up, st.down, now));
                    } else if st.up.saturating_sub(prev_up) >= 8192 {
                        if now.duration_since(since) >= Duration::from_secs(15) {
                            stalled = true;
                        }
                    } else if st.up > prev_up {
                        self.tg_stall_track = Some((st.up, st.down, now));
                    } else {
                        self.tg_stall_track = Some((st.up, st.down, now));
                    }
                }
            }
        } else {
            self.tg_stall_track = None;
        }

        if stalled {
            self.tg_stall_track = Some((st.up, st.down, now));
            if !self.tg_restart_done {
                self.tg_restart_done = true;
                self.tg_restart_at = Some(now);
                self.stats.tg_media_fixes = self.stats.tg_media_fixes.saturating_add(1);
                if let Some(handle) = &self.tg_native {
                    handle.refresh_media();
                }
                self.log(
                    LogLevel::Info,
                    "tgws",
                    "Обновление медиаканалов TgWsProxy",
                );
                self.set_auto_action("Обновляю медиаканалы TgWsProxy");
            } else if !media_via_vpn
                && !self.manual_mute_vpn
                && self.cfg.auto.enabled
                && self.cfg.auto.escalate_to_vpn
                && !self.servers.is_empty()
            {
                self.arm_rollback("страховка медиа Telegram через VPN");
                self.tg_media_vpn_until = Some(now + Duration::from_secs(120));
                self.vpn_demand_until = Some(now + Duration::from_secs(150));
                if !self.cfg.vpn.enabled_on_start {
                    if self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full {
                        self.cfg.vpn.full_tunnel = false;
                        self.cfg.vpn.mode = VpnMode::Split;
                    }
                    self.cfg.vpn.enabled_on_start = true;
                    self.auto_vpn_active = true;
                    self.vpn_key = None;
                    self.save_config();
                }
                self.log(
                    LogLevel::Info,
                    "tgws",
                    "медиа не пошли после перезапуска TgWsProxy - временно страхую через VPN",
                );
                self.set_auto_action("Временно страхую медиа Telegram через VPN");
            }
        } else {
            // Авто-режим TgWsProxy: мягко подстраиваем буфер и пул под нагрузку,
            // переключая буфер только в простое или при явном зависании медиа,
            // чтобы не рвать живые чаты.
            if self.cfg.tg.auto_mode {
                let due = self
                    .last_tg_tune
                    .map(|t| now.duration_since(t) >= Duration::from_secs(45))
                    .unwrap_or(false);
                if due || self.last_tg_tune.is_none() {
                    let target = if self.game.active {
                        (64u32, 2u32, "Экономный")
                    } else if self.stats.tg_media_fixes > 0 {
                        (256u32, 4u32, "Быстрый")
                    } else {
                        (128u32, 2u32, "Оптимальный")
                    };
                    let can_apply = (st.active == 0 && due) || self.last_tg_tune.is_none();
                    if can_apply
                        && (self.cfg.tg.buffer_kb != target.0 || self.cfg.tg.pool_size != target.1)
                    {
                        self.cfg.tg.buffer_kb = target.0;
                        self.cfg.tg.pool_size = target.1;
                        self.tg_key = None;
                        self.last_tg_tune = Some(now);
                        self.log(
                            LogLevel::Info,
                            "tgws",
                            format!("режим TgWsProxy: {}", target.2),
                        );
                    } else if self.last_tg_tune.is_none() {
                        self.last_tg_tune = Some(now);
                    }
                }
            }
            let label = self.tg_status_detail(socks.is_some());
            if self.tg.info.state != SubState::Running || self.tg.info.detail != label {
                self.tg.set(SubState::Running, label);
            }
        }
    }

    fn tg_status_detail(&self, media_via_vpn: bool) -> String {
        let mode = self.cfg.tg.mode_name();
        if media_via_vpn {
            format!("{mode} · медиа через VPN")
        } else if self.cfg.tg.use_cfproxy {
            format!("{mode} Cloudflare")
        } else {
            format!("{mode} · прямой")
        }
    }

    // ─────────────────────────────────────── установка компонентов

    /// Ставит компонент сам, но не чаще раза в 10 минут - чтобы при отсутствии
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
            download::Component::Flowseal => &mut self.flowseal_auto_install,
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

    fn bench_is_fresh(&self) -> bool {
        let Some(net) = self.learned.network(&self.network) else {
            return false;
        };
        if net.working_strategies.is_empty() {
            return false;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        net.benchmarked_unix
            .is_some_and(|ts| now.saturating_sub(ts) < 3600)
    }

    fn cancel_benchmark(&mut self) {
        let mut s = self.bench.lock();
        if s.view.running {
            s.cancelled = true;
            s.view.running = false;
            s.view.message = "отменяю подбор…".into();
        }
        drop(s);
        if self.bench_restore_ipset {
            self.bench_restore_ipset = false;
            if let Some(pack) = self.flowseal_pack.as_deref() {
                self.sync_flowseal_ipset(pack);
            }
        }
    }

    async fn start_benchmark(&mut self, manual: bool) {
        if self.bench.lock().view.running {
            if manual {
                self.log(LogLevel::Warn, "zapret", "подбор уже идёт");
            }
            return;
        }
        if self.cfg.vpn.enabled_on_start
            && (self.cfg.vpn.full_tunnel || self.cfg.vpn.mode == VpnMode::Full)
        {
            if manual {
                self.log(
                    LogLevel::Warn,
                    "zapret",
                    "выключите полный туннель VPN - подбор идёт по прямому каналу",
                );
            }
            return;
        }
        if !manual {
            let current = self.choose_strategy().0;
            let working = self
                .learned
                .network(&self.network)
                .map(|n| n.working_strategies.clone())
                .unwrap_or_default();
            if self.bench_is_fresh() {
                if let Some(next_id) = working.iter().find(|id| *id != &current).cloned() {
                    let name = dpi_native::profile(&next_id)
                        .map(|p| p.name.to_string())
                        .unwrap_or_else(|| next_id.clone());
                    self.log(
                        LogLevel::Info,
                        "zapret",
                        format!("быстрое переключение на рабочий профиль из кэша: {name}"),
                    );
                    self.cfg.dpi.strategy = Some(next_id.clone());
                    self.dpi_strategy = Some(next_id);
                    self.dpi_key = None;
                    self.dpi.retry_at = None;
                    self.save_config();
                }
                return;
            }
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
        let current_id = self.choose_strategy().0;
        self.prepare_flowseal_pack();
        // Как в тестере Flowseal: на время подбора IPSet ставится в «any»
        // (пустой ipset-all.txt), чтобы IP-правила не искажали проверку стратегий.
        self.bench_restore_ipset = self
            .flowseal_pack
            .as_deref()
            .map(|p| p.starts_with(&self.paths.components))
            .unwrap_or(false)
            && !matches!(self.cfg.dpi.ipset_mode, IpsetMode::Any);
        if self.bench_restore_ipset {
            if let Some(pack) = self.flowseal_pack.as_deref() {
                self.set_flowseal_ipset(pack, IpsetMode::Any);
            }
        }
        let flowseal_pack = self.flowseal_pack.clone();
        let drop_quic = self.cfg.dpi.block_quic;
        let game_filter = self.cfg.dpi.game_filter;
        let youtube_ws = self.cfg.dpi.youtube_ws.clone();
        let all_profiles = self.dpi_profile_list();
        let mut profiles: Vec<(String, String)> = all_profiles
            .iter()
            .filter(|(id, _)| !self.dpi_bad_strategies.iter().any(|bad| bad == id))
            .cloned()
            .collect();
        if profiles.is_empty() {
            self.dpi_bad_strategies.clear();
            profiles = all_profiles;
        }
        // Настоящий Flowseal (winws) занимает глобальный фильтр портов 80/443 -
        // на время его проверки ставим текущий процесс Zapret на паузу и возвращаем после.
        if flowseal_pack.is_some()
            && (self.dpi.child.is_some() || self.dpi_native.is_some())
        {
            self.bench_restore_dpi = self.cfg.dpi.enabled_on_start;
            self.stop_dpi().await;
        } else {
            self.bench_restore_dpi = false;
        }
        // VPN (sing-box TUN) заворачивает YouTube и Discord в туннель в обход
        // Zapret, а разные профили при этом ломают или не ломают сам туннель:
        // подбор с включённым VPN меряет не то. На время подбора ставим VPN
        // на паузу и возвращаем после.
        self.bench_restore_vpn = self.vpn.child.is_some() || self.vpn_native.is_some();
        if self.bench_restore_vpn {
            self.stop_vpn().await;
            self.vpn.set(SubState::Paused, "пауза на время подбора");
            self.log(
                LogLevel::Info,
                "zapret",
                "VPN приостановлен на время подбора - иначе YouTube и Discord идут через туннель, а не через Zapret",
            );
        }
        let total = profiles.len();

        {
            let mut shared = self.bench.lock();
            shared.cancelled = false;
            shared.view = BenchView {
                running: true,
                current: Some("подготовка".into()),
                done: 0,
                total,
                best: None,
                message: format!("проверяю {total} профилей"),
                working: None,
            };
            shared.error = None;
        }

        let shared = self.bench.clone();
        let notify_ui = Some(self.ctx.clone());
        self.log(
            LogLevel::Info,
            "zapret",
            if flowseal_pack.is_some() {
                format!("подбор профилей Flowseal (winws): {total} вариантов")
            } else {
                format!("изолированный фоновый подбор профиля (не прерывая обход): {total} вариантов")
            },
        );
        let profiles_tuples = profiles;
        tokio::spawn(async move {
            run_benchmark(
                shared,
                profiles_tuples,
                flowseal_pack,
                domains,
                current_id,
                drop_quic,
                game_filter,
                youtube_ws,
                notify_ui,
            )
            .await;
        });
    }

    fn apply_bench_results(&mut self) {
        let (generation, best, working, error, running, cancelled) = {
            let b = self.bench.lock();
            (
                b.generation,
                b.view.best.clone(),
                b.view.working.clone().unwrap_or_default(),
                b.error.clone(),
                b.view.running,
                b.cancelled,
            )
        };
        if running || generation == self.bench_gen_seen {
            return;
        }
        self.bench_gen_seen = generation;
        if cancelled {
            if !working.is_empty() {
                let count = working.len();
                let net = self.learned.network_mut(&self.network);
                net.working_strategies = working;
                self.learned_dirty = true;
                self.log(
                    LogLevel::Info,
                    "zapret",
                    format!("подбор отменён · сохранено проверенных рабочих профилей: {count}"),
                );
                self.set_auto_action(format!("Найдено рабочих: {count}"));
            } else {
                self.log(
                    LogLevel::Info,
                    "zapret",
                    "подбор отменён · список рабочих профилей оставлен без изменений",
                );
            }
            return;
        }
        self.last_bench_at = Some(Instant::now());
        let now = crate::util::now_rfc3339();
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        {
            let net = self.learned.network_mut(&self.network);
            net.benchmarked_at = Some(now);
            net.benchmarked_unix = Some(now_unix);
            if !working.is_empty() {
                net.working_strategies = working;
            }
            if let Some(id) = &best {
                net.best_strategy = Some(id.clone());
            }
        }
        let current_id = self.choose_strategy().0;
        let switched = match best.clone() {
            Some(id) => {
                let name = dpi_native::profile(&id)
                    .map(|p| p.name.to_string())
                    .unwrap_or_else(|| id.clone());
                let changed = id != current_id;
                if changed {
                    self.dpi_bench_switched_at = Some(Instant::now());
                    self.log(
                        LogLevel::Info,
                        "zapret",
                        format!("переключаю на лучший профиль: {name}"),
                    );
                    self.set_auto_action(format!("Профиль {name}"));
                } else {
                    self.dpi_bench_switched_at = None;
                    self.log(
                        LogLevel::Info,
                        "zapret",
                        format!("текущий профиль «{name}» не уступает другим - оставляю без смены"),
                    );
                }
                self.cfg.dpi.best_by_network.insert(self.network.clone(), id.clone());
                self.cfg.dpi.strategy = Some(id.clone());
                self.dpi_strategy = Some(id);
                changed
            }
            None => {
                let reason = error.unwrap_or_else(|| "ни один профиль не дал результата".into());
                self.log(LogLevel::Warn, "zapret", format!("подбор не удался: {reason}"));
                false
            }
        };
        self.learned_dirty = true;
        self.save_config();
        let dpi_down = self.dpi_native.is_none() && self.dpi.child.is_none();
        if switched || dpi_down || self.bench_restore_dpi {
            self.bench_restore_dpi = false;
            self.dpi_key = None;
            self.dpi.retry_at = None;
        }
        if self.bench_restore_vpn {
            self.bench_restore_vpn = false;
            self.vpn_key = None;
            self.vpn.retry_at = None;
            self.log(LogLevel::Info, "vpn", "подбор закончен - возвращаю VPN");
        }
        if self.bench_restore_ipset {
            self.bench_restore_ipset = false;
            if let Some(pack) = self.flowseal_pack.as_deref() {
                self.sync_flowseal_ipset(pack);
            }
        }
        self.last_probe = None;
        self.cooldown_until = Some(Instant::now() + Duration::from_secs(6));
        tokio::task::spawn_blocking(winapi::trim_memory);
    }

    fn cancel_vpn_benchmark(&mut self) {
        let mut s = self.vpn_bench.lock();
        if s.view.running || s.generation != self.vpn_bench_gen_seen {
            s.cancelled = true;
            s.view.message = "отменяю подбор…".into();
        }
    }

    async fn start_vpn_benchmark(&mut self) {
        if self.vpn_bench.lock().view.running {
            self.log(LogLevel::Warn, "vpn", "подбор сервера уже идёт");
            return;
        }
        let mut candidates: Vec<(String, String, String, u16, serde_json::Value, Option<u64>)> =
            self.servers
                .iter()
                .filter(|e| !e.parsed.is_placeholder())
                .map(|e| {
                    let name = crate::util::display_name(&e.parsed.name);
                    let ping = self.pings.get(&e.id).copied().flatten();
                    (
                        e.id.clone(),
                        name,
                        e.parsed.host.clone(),
                        e.parsed.port,
                        e.parsed.outbound.clone(),
                        ping,
                    )
                })
                .collect();
        if candidates.is_empty() {
            self.log(LogLevel::Warn, "vpn", "нет доступных серверов для подбора");
            return;
        }
        let cached_working: Vec<String> = self
            .learned
            .network(&self.network)
            .map(|n| n.working_vpn_servers.clone())
            .unwrap_or_default();
        // Сортируем: сначала рабочие из кэша сети, затем не-whitelist по пингу, затем whitelist.
        candidates.sort_by_key(|(id, name, _, _, _, ping)| {
            let cached_pos = cached_working
                .iter()
                .position(|w| w == id)
                .unwrap_or(usize::MAX);
            let wl = u8::from(crate::util::server_is_whitelist(name));
            (cached_pos == usize::MAX, cached_pos, wl, ping.unwrap_or(u64::MAX))
        });

        let singbox_exe = singbox::resolve(
            self.cfg.components.singbox_path.as_deref(),
            &self.paths.singbox_dir(),
        )
        .map(|inst| singbox::prepare_vpn_binary(&inst, &self.paths.runtime.join("singbox")));
        let runtime_dir = self.paths.runtime.join("singbox");
        let total = candidates.len();

        {
            let mut shared = self.vpn_bench.lock();
            shared.cancelled = false;
            shared.notes.clear();
            shared.view = BenchView {
                running: true,
                current: Some("проверка TCP…".into()),
                done: 0,
                total,
                best: None,
                message: format!("проверяю {total} серверов"),
                working: None,
            };
            shared.error = None;
        }
        let shared = self.vpn_bench.clone();
        let notify_ui = Some(self.ctx.clone());
        self.log(
            LogLevel::Info,
            "vpn",
            format!("запущен подбор лучшего VPN-сервера ({total} вариантов)"),
        );
        tokio::spawn(async move {
            run_vpn_benchmark(shared, candidates, singbox_exe, runtime_dir, notify_ui).await;
        });
    }

    fn apply_vpn_bench_results(&mut self) {
        let (generation, best, working, notes, error, cancelled) = {
            let b = self.vpn_bench.lock();
            if b.view.running || b.generation == self.vpn_bench_gen_seen {
                return;
            }
            (
                b.generation,
                b.view.best.clone(),
                b.view.working.clone().unwrap_or_default(),
                b.notes.clone(),
                b.error.clone(),
                b.cancelled,
            )
        };
        self.vpn_bench_gen_seen = generation;
        if cancelled {
            if !working.is_empty() {
                let net = self.learned.network_mut(&self.network);
                net.working_vpn_servers = working.clone();
                for (k, v) in notes {
                    net.vpn_server_notes.insert(k, v);
                }
                self.learned_dirty = true;
            }
            self.log(LogLevel::Info, "vpn", "подбор VPN-сервера отменён");
            return;
        }
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        {
            let net = self.learned.network_mut(&self.network);
            net.working_vpn_servers = working.clone();
            net.best_vpn_server = best.clone();
            net.vpn_benchmarked_unix = Some(now_unix);
            for (k, v) in notes {
                net.vpn_server_notes.insert(k, v);
            }
            self.learned_dirty = true;
        }
        if let Some(best_id) = best.filter(|id| self.servers.iter().any(|e| &e.id == id)) {
            self.vpn_bad_servers.remove(&best_id);
            self.vpn_fail_streak = 0;
            let name = self
                .servers
                .iter()
                .find(|e| e.id == best_id)
                .map(|e| crate::util::display_name(&e.parsed.name))
                .unwrap_or_else(|| best_id.clone());
            self.log(
                LogLevel::Info,
                "vpn",
                format!(
                    "подбор VPN завершён · выбран «{name}» (рабочих: {})",
                    working.len()
                ),
            );
            if self.cfg.vpn.selected_server.as_deref() != Some(best_id.as_str()) {
                self.invalidate_probes();
                self.rollback = None;
                if self.vpn.child.is_some()
                    || self.vpn_native.is_some()
                    || self.vpn.info.state.is_running()
                    || self.vpn.info.state == SubState::Error
                {
                    self.vpn_switching = true;
                    self.vpn_start_seq = self.vpn_start_seq.max(2);
                }
                self.cfg.vpn.selected_server = Some(best_id);
                self.vpn_key = None;
                self.vpn.retry_at = None;
                self.last_probe = None;
                self.save_config();
            }
        } else if let Some(err) = error {
            self.log(LogLevel::Warn, "vpn", format!("подбор VPN: {err}"));
        } else {
            self.log(
                LogLevel::Warn,
                "vpn",
                "подбор VPN завершён: ни один сервер не открыл большинство контрольных сайтов",
            );
        }
    }

    /// Фиксирует рабочую конфигурацию перед автоматическим изменением, чтобы при
    /// поломке интернета или ключевых сервисов движок сразу вернулся назад.
    fn arm_rollback(&mut self, reason: impl Into<String>) {
        if self.rollback.is_some()
            || !self.online
            || self
                .last_rollback_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(45))
        {
            return;
        }
        let was_up_targets = self
            .last_system
            .iter()
            .filter(|r| {
                r.ok && matches!(
                    r.service_id.as_str(),
                    "cloudflare" | "google" | "youtube" | "discord" | "telegram"
                )
            })
            .map(|r| r.service_id.clone())
            .collect();
        self.rollback = Some(RollbackSnapshot {
            reason: reason.into(),
            armed_at: Instant::now(),
            was_online: self.online,
            was_up_targets,
            dpi_enabled: self.cfg.dpi.enabled_on_start,
            dpi_strategy: self.cfg.dpi.strategy.clone(),
            vpn_enabled: self.cfg.vpn.enabled_on_start,
            vpn_selected_server: self.cfg.vpn.selected_server.clone(),
            vpn_full_tunnel: self.cfg.vpn.full_tunnel,
            vpn_mode: self.cfg.vpn.mode,
        });
    }

    fn verify_or_rollback(&mut self, results: &[ProbeResult], online: bool) -> bool {
        let Some(snap) = self.rollback.clone() else {
            return false;
        };
        let min_wait = if online {
            Duration::from_secs(4)
        } else {
            Duration::from_secs(2)
        };
        if snap.armed_at.elapsed() < min_wait {
            return false;
        }
        if !snap.was_online {
            self.rollback = None;
            return false;
        }
        let broken_targets = snap
            .was_up_targets
            .iter()
            .filter(|id| {
                results
                    .iter()
                    .any(|r| &r.service_id == *id && !r.ok)
            })
            .count();
        let worse = !online || (!snap.was_up_targets.is_empty() && broken_targets > 0 && broken_targets >= (snap.was_up_targets.len() + 1) / 2);
        if worse {
            self.cfg.dpi.enabled_on_start = snap.dpi_enabled;
            self.cfg.dpi.strategy = snap.dpi_strategy;
            self.cfg.vpn.enabled_on_start = snap.vpn_enabled;
            self.cfg.vpn.selected_server = snap.vpn_selected_server;
            self.cfg.vpn.full_tunnel = snap.vpn_full_tunnel;
            self.cfg.vpn.mode = snap.vpn_mode;
            self.dpi_key = None;
            self.vpn_key = None;
            self.dpi.retry_at = None;
            self.vpn.retry_at = None;
            self.last_probe = None;
            self.rollback = None;
            self.last_rollback_at = Some(Instant::now());
            self.save_config();
            self.log(
                LogLevel::Warn,
                "auto",
                format!("автооткат ({}): вернул предыдущие рабочие настройки", snap.reason),
            );
            self.set_auto_action("Откатил неудачное изменение");
            return true;
        }
        if snap.armed_at.elapsed() >= Duration::from_secs(20) {
            self.rollback = None;
        }
        false
    }

    fn resolve_conflicts(&mut self, context: &str) {
        let fixes = resolve_rule_conflicts(&mut self.cfg);
        if fixes.is_empty() {
            return;
        }
        // Если Zapret уже запущен, обновляем список доменов горячо без перезапуска WinDivert.
        if let Some(handle) = &self.dpi_native {
            let domains = self.dpi_domains();
            let strategy = self.choose_strategy();
            handle.update_domains(&domains);
            self.dpi_key = Some(format!(
                "{}|{}",
                self.dpi_base_key(&strategy.0),
                domains.join("\u{1}")
            ));
        } else {
            self.dpi_key = None;
        }
        self.vpn_key = None;
        self.log(
            LogLevel::Info,
            "auto",
            format!("разрешены конфликты правил ({context}): {}", fixes.join("; ")),
        );
    }

    fn poll_app_updates(&mut self) {
        if self
            .last_app_update_check
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        self.last_app_update_check = Some(Instant::now());
        let watched = winapi::watched_app_executables();
        if watched.is_empty() {
            return;
        }
        let mut updated_apps = Vec::new();
        for (exe, path) in watched {
            let Some(fp) = exe_fingerprint(std::path::Path::new(&path)) else {
                continue;
            };
            let prev = self.learned.app_versions.get(&exe).cloned();
            match prev {
                None => {
                    self.learned.app_versions.insert(exe, fp);
                    self.learned_dirty = true;
                }
                Some(old_fp) if old_fp != fp => {
                    self.learned.app_versions.insert(exe.clone(), fp);
                    self.learned_dirty = true;
                    updated_apps.push(exe);
                }
                Some(_) => {}
            }
        }
        if updated_apps.is_empty() {
            return;
        }
        self.dpi_blocked_for = None;
        self.sensor_strikes.clear();
        self.tg_restart_done = false;
        self.tg_restart_at = None;
        self.dpi_key = None;
        self.vpn_key = None;
        self.last_probe = None;
        if updated_apps.iter().any(|e| winapi::is_zapret_music_process(e)) {
            let cur = self.dpi_domains();
            let missing: Vec<String> = Self::KITTYTUNE_DOMAINS
                .iter()
                .filter(|d| !cur.iter().any(|c| c == *d))
                .map(|d| (*d).to_string())
                .collect();
            if !missing.is_empty() {
                self.hot_add_dpi_domains(&missing);
            }
        }
        self.resolve_conflicts("обновление программ");
        self.save_config();
        let list = updated_apps.join(", ");
        self.log(
            LogLevel::Info,
            "auto",
            format!("обнаружено обновление {list}: пересинхронизирую правила и проверку"),
        );
        self.set_auto_action(format!("Обновление {list}: проверяю правила"));
        self.probe_now();
    }

    // ─────────────────────────────────────── служебное

    fn drain_lines(&mut self) {
        let active_host = self
            .effective_server()
            .map(|e| e.parsed.host.clone());
        let mut vpn_timeout_seen = false;
        let mut vpn_access_seen = false;
        while let Ok(line) = self.line_rx.try_recv() {
            let direct_noise = line.source == "sing-box"
                && (line.text.contains("using outbound/direct[direct]")
                    || line.text.contains("inbound/tun[tun-in]: process"))
                && (line.text.contains("i/o timeout")
                    || line.text.contains("context deadline exceeded")
                    || line.text.contains("connection refused")
                    || line.text.contains("unreachable")
                    || line.text.contains("connection reset")
                    || line.text.contains("use of closed network connection"));
            if direct_noise {
                continue;
            }
            let level = if line.stderr {
                LogLevel::Warn
            } else {
                LogLevel::Info
            };
            let is_proxy_dial = line.source == "sing-box"
                && !line.text.contains("using outbound/direct[direct]")
                && (line.text.contains("[proxy]")
                    || line.text.contains("process DNS packet: dial tcp")
                    || active_host
                        .as_deref()
                        .map(|h| !h.is_empty() && line.text.contains(h))
                        .unwrap_or(false));
            if is_proxy_dial && line.text.contains("forbidden by its access permissions") {
                vpn_access_seen = true;
            } else if is_proxy_dial
                && (line.text.contains("i/o timeout")
                    || line.text.contains("context deadline exceeded")
                    || line.text.contains("connection refused")
                    || line.text.contains("no such host"))
            {
                vpn_timeout_seen = true;
            }
            self.push_log(level, &line.source, line.text);
        }
        if vpn_access_seen && self.vpn.info.state.is_running() {
            let now = Instant::now();
            self.vpn_access_errors
                .retain(|t| now.duration_since(*t) <= Duration::from_secs(6));
            self.vpn_access_errors.push(now);
            if self.vpn_access_errors.len() >= 3 {
                self.vpn_access_errors.clear();
                self.vpn_access_blocked = true;
            }
        }
        if vpn_timeout_seen
            && self.vpn.info.state.is_running()
            && self
                .vpn_started_at
                .map(|t| t.elapsed() >= Duration::from_secs(4))
                .unwrap_or(false)
        {
            let now = Instant::now();
            self.vpn_dial_timeouts
                .retain(|t| now.duration_since(*t) <= Duration::from_secs(12));
            self.vpn_dial_timeouts.push(now);
            if self.vpn_dial_timeouts.len() >= 2 {
                self.vpn_dial_timeouts.clear();
                // Ошибки отдельного сайта и DNS не доказывают отказ сервера.
                // Запрашиваем внеочередную проверку с ограничением частоты.
                if self.foreign_vpn.is_some() {
                    self.set_auto_action("Мешает другой VPN");
                } else if self.last_probe.is_some_and(|t| t.elapsed() >= Duration::from_secs(8)) {
                    self.last_probe = None;
                }
            }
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
            "sing-box завершился сразу после запуска - смотрите журнал".into()
        } else {
            parts.reverse();
            humanize_singbox_error(&parts.join(" · "))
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
        let vpn_bench_guard = self.vpn_bench.lock();
        let vpn_notes_live = vpn_bench_guard.notes.clone();
        let mut vpn_bench = vpn_bench_guard.view.clone();
        drop(vpn_bench_guard);
        let net_learned = self.learned.network(&self.network);
        if vpn_bench.working.as_ref().is_none_or(|w| w.is_empty()) {
            if let Some(net) = net_learned {
                if !net.working_vpn_servers.is_empty() {
                    vpn_bench.working = Some(net.working_vpn_servers.clone());
                }
            }
        }
        let available: HashSet<_> = self.servers.iter().map(|e| e.id.as_str()).collect();
        let servers = self
            .cfg
            .servers
            .iter()
            .filter(|s| available.contains(s.id.as_str()) && server_enabled(&self.cfg, s))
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
                bench_note: vpn_notes_live
                    .get(&s.id)
                    .cloned()
                    .or_else(|| net_learned.and_then(|n| n.vpn_server_notes.get(&s.id).cloned())),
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
        let mut bench = self.bench.lock().view.clone();
        if bench.working.as_ref().is_none_or(|w| w.is_empty()) {
            if let Some(net) = self.learned.network(&self.network) {
                if !net.working_strategies.is_empty() {
                    bench.working = Some(net.working_strategies.clone());
                }
            }
        }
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

        let now = Instant::now();
        self.recent_blocks
            .retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(45));
        let recent_sensor_blocks: Vec<String> = self
            .recent_blocks
            .iter()
            .map(|(d, _)| d.clone())
            .collect();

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
            active_server: active_id.clone(),
            network: network::friendly_name(&self.network),
            strategy: self
                .dpi_strategy
                .clone()
                .or_else(|| self.cfg.dpi.strategy.clone())
                .or_else(|| {
                    let id = self.choose_strategy().0;
                    (!id.is_empty()).then_some(id)
                }),
            split_domains: self.cfg.vpn.split_domains.clone(),
            split_ips: self.cfg.vpn.split_ips.clone(),
            split_processes: self.cfg.vpn.split_processes.clone(),
            bypass_processes: self.cfg.vpn.bypass_processes.clone(),
            hostlist_extra: self.cfg.dpi.hostlist_extra.clone(),
            hostlist_exclude: self.cfg.dpi.hostlist_exclude.clone(),
            auto_log: Arc::new(self.auto_log.iter().cloned().collect()),
            dpi_profiles: self.dpi_profile_list(),
            stats: self.stats,
            cleanup_days: self.cfg.auto.cleanup_days,
            game_active: self.game.active,
            game_text: self.game.describe(),
            running_apps: self.running_apps,
            dpi_switching: self.dpi_switching.clone(),
            dpi_verified: self.dpi_verified,
            dpi_engine: self
                .flowseal_pack
                .as_ref()
                .map(|_| "Flowseal (winws)".to_string())
                .or_else(|| Some("Встроенный (sonicdpi)".to_string())),
            recent_sensor_blocks,
            repair_notice: self.repair_notice.clone(),
            zapret_update: self.zapret_update.clone(),
            app_update: self.app_update.clone(),
            logs,
            install,
            bench,
            vpn_bench,
            auto_action: self.auto_action.as_ref().map(|(t, _)| t.clone()),
            online: self.online,
            repairing: self.repair.is_some() || self.repair_check,
            cause: self.cause,
            warp_connected: self.warp_connected,
            warp_proxy: self.warp_proxy,
            admin: self.admin,
            elevated: crate::platform::elevate::is_ready(&self.paths.runtime),
            fast_autostart_ready: crate::platform::elevate::is_fast_ready(&self.paths.runtime),
            last_probe_secs: self.last_probe.map(|t| t.elapsed().as_secs()),
            last_probe_at: self.last_probe,
            probing: self.probing,
            proxy_ok: self.proxy_ok,
            foreign_vpn: self.foreign_vpn.clone(),
            active_vpn_ping_ms: active_id
                .as_ref()
                .and_then(|id| self.pings.get(id).copied().flatten()),
            vpn_ping_busy: self.ping_busy,
            subs_busy: !self.subs_pending.is_empty(),
            // Флаг держится весь цикл пересадки (остановка + запуск), иначе
            // в окне «Останавливаю…» мелькает чужое «Запуск…».
            vpn_switching: self.vpn_switching
                && matches!(
                    self.vpn.info.state,
                    SubState::Starting | SubState::Stopping
                ),
            // Авто ищет рабочий узел: текущий не пропускает трафик, но
            // остались ещё не забракованные - красный цвет рано.
            vpn_searching: self.cfg.auto.enabled
                && self.proxy_ok == Some(false)
                && self.has_untried_vpn_server(),
            // Узел работает, но часть сайтов через него не открывается.
            vpn_partial: self.proxy_ok == Some(true) && self.vpn_sites_failing(),
            vpn_reconnecting: self.vpn_reconnect
                && matches!(
                    self.vpn.info.state,
                    SubState::Starting | SubState::Stopping
                ),
            // «Запуск…» только для самого первого старта соединения; все
            // последующие подъёмы (поиск узла, перезапуск) - «Переподключаю…».
            vpn_first_start: self.vpn_start_seq <= 1,
            vpn_dial_errors: self
                .vpn_dial_timeouts
                .iter()
                .filter(|t| t.elapsed() < Duration::from_secs(60))
                .count(),
            ai_pinned: self.ai_pinned,
            ai_busy: self.ai_busy,
            ai_error: self.ai_error.clone(),
            ai_updated: self.ai_updated.clone(),
            metrics: self.metrics.clone(),
        };
        *self.snap.lock() = Arc::new(snapshot);
        self.last_publish = Instant::now();
        self.last_publish_digest = self.publish_digest();
        if self.window_visible.load(Ordering::Relaxed) {
            self.ctx.request_repaint();
        }
    }

    fn publish_if_needed(&mut self, force: bool) {
        let visible = self.window_visible.load(Ordering::Relaxed);
        let digest = self.publish_digest();
        let active_tick = visible
            && (self.probing || self.repair.is_some() || self.repair_check)
            && self.last_publish.elapsed() >= Duration::from_millis(800);
        let slow_tick = visible
            && self.last_probe.is_some()
            && self.last_publish.elapsed() >= Duration::from_secs(3);
        if force || digest != self.last_publish_digest || active_tick || slow_tick {
            self.publish();
        }
    }

    fn publish_digest(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.cfg.auto.enabled.hash(&mut h);
        self.cfg.vpn.enabled_on_start.hash(&mut h);
        self.cfg.dpi.enabled_on_start.hash(&mut h);
        self.cfg.tg.enabled_on_start.hash(&mut h);
        std::mem::discriminant(&self.vpn.info.state).hash(&mut h);
        self.vpn.info.detail.hash(&mut h);
        std::mem::discriminant(&self.dpi.info.state).hash(&mut h);
        self.dpi.info.detail.hash(&mut h);
        std::mem::discriminant(&self.tg.info.state).hash(&mut h);
        self.tg.info.detail.hash(&mut h);
        self.vpn_engine.hash(&mut h);
        self.online.hash(&mut h);
        self.cause.map(|c| c as u8).hash(&mut h);
        self.probing.hash(&mut h);
        self.warp_connected.hash(&mut h);
        self.warp_proxy.hash(&mut h);
        self.repair.is_some().hash(&mut h);
        self.repair_check.hash(&mut h);
        self.repair_seq.hash(&mut h);
        self.ai_busy.hash(&mut h);
        self.ai_pinned.hash(&mut h);
        self.ai_error.hash(&mut h);
        self.proxy_ok.hash(&mut h);
        self.dpi_switching.hash(&mut h);
        self.dpi_verified.hash(&mut h);
        self.dpi_strategy.hash(&mut h);
        self.cfg.vpn.selected_server.hash(&mut h);
        self.cfg.vpn.split_domains.len().hash(&mut h);
        self.cfg.dpi.hostlist_extra.len().hash(&mut h);
        self.cfg.dpi.hostlist_exclude.len().hash(&mut h);
        self.cfg.tg.buffer_kb.hash(&mut h);
        self.cfg.tg.pool_size.hash(&mut h);
        self.cfg.tg.auto_mode.hash(&mut h);
        self.cfg.auto.auto_cleanup.hash(&mut h);
        self.stats.sensor_hits.hash(&mut h);
        self.stats.zapret_fixes.hash(&mut h);
        self.stats.zapret_errors.hash(&mut h);
        self.stats.vpn_redirects.hash(&mut h);
        self.stats.tg_media_fixes.hash(&mut h);
        self.stats.vpn_traffic.hash(&mut h);
        self.stats.zapret_traffic.hash(&mut h);
        self.stats.tg_traffic.hash(&mut h);
        self.auto_log.len().hash(&mut h);
        self.dpi_profile_list().len().hash(&mut h);
        self.cfg.vpn.split_ips.len().hash(&mut h);
        self.cfg.vpn.split_processes.len().hash(&mut h);
        self.cfg.vpn.bypass_processes.len().hash(&mut h);
        self.servers.len().hash(&mut h);
        self.cfg.subscriptions.len().hash(&mut h);
        self.pings.len().hash(&mut h);
        self.ping_busy.hash(&mut h);
        self.subs_pending.len().hash(&mut h);
        let ping_sum: u64 = self.pings.values().filter_map(|p| *p).sum();
        ping_sum.hash(&mut h);
        for svc in self.health.snapshot() {
            svc.id.hash(&mut h);
            (svc.level as u8).hash(&mut h);
            svc.avg_latency_ms.hash(&mut h);
        }
        self.logs.len().hash(&mut h);
        self.recent_blocks.len().hash(&mut h);
        self.auto_action.as_ref().map(|(t, _)| t).hash(&mut h);
        self.install_gen_seen.hash(&mut h);
        self.bench_gen_seen.hash(&mut h);
        {
            let b = self.bench.lock();
            b.view.running.hash(&mut h);
            b.view.done.hash(&mut h);
            b.view.current.hash(&mut h);
            b.view.working.as_ref().map(|w| w.len()).hash(&mut h);
        }
        self.vpn_bench_gen_seen.hash(&mut h);
        {
            let vb = self.vpn_bench.lock();
            vb.view.running.hash(&mut h);
            vb.view.done.hash(&mut h);
            vb.view.current.hash(&mut h);
            vb.view.working.as_ref().map(|w| w.len()).hash(&mut h);
        }
        std::mem::discriminant(&self.health.overall()).hash(&mut h);
        self.metrics_wanted.hash(&mut h);
        if self.metrics_wanted {
            self.last_metrics.map(|t| t.elapsed().as_secs()).hash(&mut h);
        }
        h.finish()
    }

    async fn shutdown(&mut self) {
        tracing::info!("движок завершает работу");
        if let Some(s) = self.sensor.take() {
            let _ = tokio::task::spawn_blocking(move || s.stop()).await;
        }
        self.stop_tg().await;
        self.stop_dpi().await;
        self.stop_vpn().await;
        crate::platform::sysproxy::clear();
        crate::platform::sysproxy::clear_split_dns();
        if self.sensor.is_none() && self.dpi_native.is_none() && self.dpi.child.is_none() {
            let _ = tokio::task::spawn_blocking(|| {
                if !winapi::has_conflicting_dpi_processes() {
                    winapi::stop_windivert_services();
                }
            })
            .await;
        }
        crate::platform::sysproxy::clear();
        crate::platform::sysproxy::clear_split_dns();
        if self.bench_restore_ipset {
            self.bench_restore_ipset = false;
            if let Some(pack) = self.flowseal_pack.as_deref() {
                self.sync_flowseal_ipset(pack);
            }
        }
        self.learned.prune(32);
        self.learned.save(&self.paths);
        self.save_config();
        self.logs.clear();
        self.shutting_down = true;
    }
}

// ─────────────────────────────────────────────── вспомогательные функции

/// Поднимает лёгкий локальный HTTP-сервер PAC (`127.0.0.1:0/split.pac`) для браузеров с DoH,
/// чтобы только домены раздельного VPN шли через `in-local`, а игры и весь остальной трафик - `DIRECT`.
fn start_pac_server(body: Arc<Mutex<String>>) -> Option<u16> {
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    std_listener.set_nonblocking(true).ok()?;
    let port = std_listener.local_addr().ok()?.port();
    let listener = tokio::net::TcpListener::from_std(std_listener).ok()?;
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        while let Ok((mut stream, _)) = listener.accept().await {
            let body = body.clone();
            tokio::spawn(async move {
                let mut req_buf = [0u8; 1024];
                let _ = tokio::time::timeout(
                    Duration::from_millis(250),
                    stream.read(&mut req_buf),
                )
                .await;
                let pac = body.lock().clone();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
                    pac.len(),
                    pac
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Some(port)
}

fn build_pac_script(domains: &[String], local_port: u16) -> String {
    let mut items: Vec<String> = domains
        .iter()
        .map(|d| {
            d.trim()
                .trim_start_matches("*.")
                .trim_start_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|d| !d.is_empty() && d.contains('.') && !d.contains('"') && !d.contains('\\'))
        .collect();
    items.sort();
    items.dedup();
    let list_js = items
        .iter()
        .map(|d| format!("\"{d}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "function FindProxyForURL(url, host) {{\n  host = host.toLowerCase();\n  if (isPlainHostName(host) || shExpMatch(host, \"127.*\") || shExpMatch(host, \"10.*\") || shExpMatch(host, \"192.168.*\")) return \"DIRECT\";\n  var d = [{list_js}];\n  for (var i = 0; i < d.length; i++) {{\n    if (host === d[i] || dnsDomainIs(host, \".\" + d[i])) return \"PROXY 127.0.0.1:{local_port}; DIRECT\";\n  }}\n  return \"DIRECT\";\n}}\n"
    )
}

/// Проверяет реальную проходимость DPI-обхода (YouTube + fallback Discord) с короткими
/// повторами, чтобы параллельный старт маршрутов `sing-box` TUN при запуске не давал ложный сбой.
async fn probe_dpi_verified() -> (bool, String) {
    let mut last_detail = "нет ответа".to_string();
    for (attempt, delay_ms) in [0u64, 1500, 2500].into_iter().enumerate() {
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        match curl_probe("https://www.youtube.com/generate_204", 4, None).await {
            Ok((code, _, time)) if code == 204 || code == 200 => {
                return (true, format!("HTTP {code} ({time:.1} с)"));
            }
            Ok((0, _, _)) => {
                last_detail = "нет ответа".to_string();
            }
            Ok((code, _, time)) => {
                last_detail = format!("HTTP {code} ({time:.1} с)");
            }
            Err(e) => {
                last_detail = e;
            }
        }
        if attempt == 2 {
            if let Ok((code, _, time)) =
                curl_probe("https://discord.com/api/v10/gateway", 4, None).await
            {
                if code == 200 {
                    return (true, format!("Discord HTTP {code} ({time:.1} с)"));
                }
            }
        }
    }
    (false, last_detail)
}

fn now_hms() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn server_enabled(cfg: &AppConfig, server: &crate::core::config::ServerEntry) -> bool {
    server.subscription_id.as_ref().is_none_or(|id| {
        cfg.subscriptions.iter().any(|sub| &sub.id == id && sub.enabled)
    })
}

/// Параллельные загрузки завершаются в произвольном порядке. В конфиге
/// сохраняем порядок подписок и порядок записей внутри каждой из них.
fn replace_subscription_servers(
    cfg: &mut AppConfig,
    id: &str,
    fresh: Vec<crate::core::config::ServerEntry>,
) {
    let order: HashMap<_, _> = cfg.subscriptions.iter().enumerate()
        .map(|(i, s)| (s.id.as_str(), i)).collect();
    let Some(&index) = order.get(id) else { return };
    if fresh.is_empty() || !cfg.subscriptions[index].enabled {
        return;
    }
    let belongs = |s: &crate::core::config::ServerEntry| s.subscription_id.as_deref() == Some(id);
    let pos = cfg.servers.iter().position(belongs).unwrap_or_else(|| {
        cfg.servers.iter().position(|s| {
            s.subscription_id.as_deref().and_then(|id| order.get(id)).is_some_and(|&i| i > index)
        }).unwrap_or(cfg.servers.len())
    });
    cfg.servers.retain(|s| !belongs(s));
    cfg.servers.splice(pos..pos, fresh);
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
        .header("User-Agent", "v2rayNG/1.9.10")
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

    if !outcome.errors.is_empty() {
        tracing::warn!(
            "подписка «{}»: пропущено записей ({}): {}",
            sub.name,
            outcome.errors.len(),
            outcome.errors.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
        );
    }

    let mut servers = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for parsed in outcome.servers.into_iter().filter(|p| !p.is_placeholder()) {
        if !seen.insert(parsed.raw_link.clone()) {
            continue;
        }
        servers.push(crate::core::config::ServerEntry {
            id: crate::util::sha256_hex(parsed.raw_link.as_bytes())[..16].to_string(),
            name: parsed.name,
            protocol: parsed.protocol.as_str().to_string(),
            host: parsed.host,
            port: parsed.port,
            raw_link: parsed.raw_link,
            subscription_id: Some(sub.id.clone()),
            added_at: crate::util::now_rfc3339(),
        });
        if servers.len() == 500 {
            break;
        }
    }
    if servers.is_empty() {
        return Err("в подписке только заглушки, прежние серверы сохранены".into());
    }
    Ok(FetchedSubscription { servers, info })
}

/// Цель проверки профиля: URL, ожидаемые коды, минимум байт и бюджет времени.
struct ProbeTarget {
    label: &'static str,
    url: &'static str,
    /// Пусто - любой код 200..500 (404 на шлюзе Discord - норма).
    want: &'static [u16],
    min_bytes: f64,
    budget: u64,
}

const PROBE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

/// Набор целей стандартного теста Flowseal (utils/targets.txt): 12 сайтов.
/// OK = «получен любой HTTP-ответ» (HEAD, curl --http1.1, таймаут 4 с) -
/// ровно как в его ANALYTICS. Победитель - максимум HTTP OK.
const PROBE_TARGETS: [ProbeTarget; 12] = [
    ProbeTarget { label: "дискорд", url: "https://discord.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "шлюз", url: "https://gateway.discord.gg", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "CDN дискорда", url: "https://cdn.discordapp.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "обновления", url: "https://updates.discord.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "ютуб", url: "https://www.youtube.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "шорт", url: "https://youtu.be", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "обложки", url: "https://i.ytimg.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "видео-редирект", url: "https://redirector.googlevideo.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "гугл", url: "https://www.google.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "gstatic", url: "https://www.gstatic.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "клаудфлер", url: "https://www.cloudflare.com", want: &[], min_bytes: 0.0, budget: 4 },
    ProbeTarget { label: "CDN клаудфлер", url: "https://cdnjs.cloudflare.com", want: &[], min_bytes: 0.0, budget: 4 },
];

/// Одна проверка системным `curl` через выделенный диапазон локальных портов
fn normalize_strategy_id(raw: &str) -> String {
    if dpi_native::profile(raw).is_some() {
        return raw.to_string();
    }
    let low = raw.trim().to_ascii_lowercase();
    if low.contains("alt11") || low == "general (alt)" {
        "native-alt11".into()
    } else if low == "general" {
        "native-general".into()
    } else if low.contains("alt12") {
        "native-aggressive".into()
    } else if low.contains("alt13") {
        "native-alt13".into()
    } else if low.contains("fake tls auto alt3") {
        "native-fake-tls-auto-alt3".into()
    } else if low.contains("fake tls auto alt2") {
        "native-fake-tls-auto-alt2".into()
    } else if low.contains("fake tls auto alt") {
        "native-fake-tls-auto-alt".into()
    } else if low.contains("fake tls auto") {
        "native-fake-tls-auto".into()
    } else if low.contains("simple fake alt2") {
        "native-simple-fake-alt2".into()
    } else if low.contains("simple fake alt") {
        "native-simple-fake-alt".into()
    } else if low.contains("simple fake") {
        "native-simple-fake".into()
    } else {
        for p in dpi_native::PROFILES {
            if p.name.eq_ignore_ascii_case(raw.trim()) {
                return p.id.to_string();
            }
        }
        dpi_native::default_profile_id().to_string()
    }
}

/// Список «рабочих» для интерфейса: сам победитель, если он есть.
fn writer_ids(winner: Option<String>) -> Vec<String> {
    winner.into_iter().collect()
}

/// Принадлежит ли IP подсети из ключа списка вида `1.2.3.0/24`.
fn ip_in_key(ip: &std::net::IpAddr, cidr: &str) -> bool {
    let Some((net, prefix)) = cidr.split_once('/') else {
        return false;
    };
    let (std::net::IpAddr::V4(addr), Ok(net), Ok(prefix)) = (
        ip,
        net.parse::<std::net::Ipv4Addr>(),
        prefix.parse::<u8>(),
    ) else {
        return false;
    };
    if prefix == 0 || prefix > 32 {
        return false;
    }
    let shift = 32 - prefix;
    (u32::from(*addr) >> shift) == (u32::from(net) >> shift)
}

fn ip_to_slash24(ip: &std::net::IpAddr) -> Option<String> {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            Some(format!("{}.{}.{}.0/24", o[0], o[1], o[2]))
        }
        std::net::IpAddr::V6(_) => Some(format!("{ip}/128")),
    }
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
        // Базовая инфраструктура (Google, Cloudflare, GitHub) открывается без
        // всякого обхода: профили на её доменах не применяются. Это и есть
        // правило «работает само - не трогаем» (жалоба: с Авто ложился Google).
        .filter(|s| (ai_on || s.group != targets::Group::Ai) && s.group != targets::Group::Core)
        .flat_map(|s| s.domains.iter().map(|d| d.to_string()))
        .filter(|d| {
            !is_excluded(d)
                && !is_core_infra_domain(d)
                && d.parse::<std::net::IpAddr>().is_err()
        })
        .collect();
    domains.extend(extra.iter().cloned());
    domains.extend(
        learned
            .iter()
            .filter(|d| !is_excluded(d) && !is_core_infra_domain(d))
            .cloned(),
    );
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

/// Приводит IP или CIDR к каноничному виду (`1.2.3.4` → `1.2.3.4/32`).
fn normalize_ip_entry(raw: &str) -> Option<String> {
    let item = raw.trim();
    match item.split_once('/') {
        Some((ip, prefix)) => {
            let addr: std::net::IpAddr = ip.parse().ok()?;
            let p: u8 = prefix.parse().ok()?;
            let max = match addr {
                std::net::IpAddr::V4(_) => 32,
                std::net::IpAddr::V6(_) => 128,
            };
            (p > 0 && p <= max).then(|| format!("{addr}/{p}"))
        }
        None => item.parse::<std::net::IpAddr>().ok().map(|addr| match addr {
            std::net::IpAddr::V4(_) => format!("{addr}/32"),
            std::net::IpAddr::V6(_) => format!("{addr}/128"),
        }),
    }
}

/// Нормализует имя процесса: отрезает путь (`C:\...\Telegram.exe` → `Telegram.exe`).
fn normalize_process_entry(raw: &str) -> Option<String> {
    let name = raw
        .trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()?
        .trim()
        .to_string();
    if name.is_empty() || name.len() > 64 || name.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    Some(name)
}

fn is_core_infra_domain(domain: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if matches!(
        d.as_str(),
        "1.1.1.1"
            | "cloudflare.com"
            | "google.com"
            | "googleapis.com"
            | "googleusercontent.com"
            | "gstatic.com"
            | "github.com"
            | "github.io"
            | "githubassets.com"
            | "githubusercontent.com"
            | "steampowered.com"
            | "steamcommunity.com"
            | "steamcontent.com"
            | "steamstatic.com"
            | "bing.com"
            | "bing.net"
    ) {
        return true;
    }
    let matches_root = |root: &str| d == root || d.ends_with(&format!(".{root}"));
    matches_root("msftconnecttest.com")
        || matches_root("msftncsi.com")
        || matches_root("windowsupdate.com")
        || matches_root("microsoft.com")
        || matches_root("live.com")
        || matches_root("ya.ru")
        || matches_root("yandex.ru")
        || matches_root("vk.com")
        || matches_root("gosuslugi.ru")
        || matches_root("sberbank.ru")
        || matches_root("tbank.ru")
        || matches_root("epicgames.com")
        || matches_root("epicgames.dev")
        || matches_root("epicgames.net")
        || matches_root("epicgames.org")
        || matches_root("epicgamescdn.com")
        || matches_root("fortnite.com")
        || matches_root("fortnite.gg")
        || matches_root("fortnite-storage-live.s3.amazonaws.com")
        || matches_root("unrealengine.com")
        || matches_root("egdownload.fastly-edge.com")
        || matches_root("epicgames-download1.akamaized.net")
        || matches_root("fortnite-vod.akamaized.net")
        || matches_root("easyanticheat.net")
        || matches_root("easyanticheat.com")
        || matches_root("eac-cdn.com")
}

/// Логин-инфраструктура и прочие адреса, которые всегда работают напрямую.
/// Через VPN их не ведём: слабый узел ломает вход в аккаунт Google во всех
/// сервисах, телеметрию и обновления, хотя сами они не заблокированы.
const DIRECT_ONLY_DOMAINS: &[&str] = &[
    "accounts.google.com",
    "myaccount.google.com",
    "accounts.youtube.com",
    "accounts.spotify.com",
    "play.google.com",
    "ogs.google.com",
    "apis.google.com",
    "payments.google.com",
    "policies.google.com",
    "update.googleapis.com",
    "www.googleapis.com",
    "oauth2.googleapis.com",
    "safebrowsing.googleapis.com",
    "fonts.googleapis.com",
    "www.gstatic.com",
    "ssl.gstatic.com",
    "encrypted-tbn0.gstatic.com",
    "encrypted-tbn1.gstatic.com",
    "encrypted-tbn2.gstatic.com",
    "encrypted-tbn3.gstatic.com",
    "lh3.googleusercontent.com",
    "lens.usercontent.google.com",
    "clients6.google.com",
    "c.pki.goog",
    "googleads.g.doubleclick.net",
    "ad.doubleclick.net",
    "pagead2.googlesyndication.com",
    "client.wns.windows.com",
    "config.edge.skype.com",
    "ecs.office.com",
    "f.c2r.ts.cdn.office.net",
    "clientconfig.akamai.steamstatic.com",
    "avatars.akamai.steamstatic.com",
    "images.steamusercontent.com",
    "api.github.com",
    "raw.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "firefox.settings.services.mozilla.com",
    "mozilla.map.fastly.net",
    "push.services.mozilla.com",
    "sync-1-us-west1-g.sync.services.mozilla.com",
    "statsig.com",
    "events.statsigapi.net",
    "featuregates.org",
    "featureassets.org",
    "prodregistryv2.org",
    "assetsconfigcdn.org",
    "cdnst.net",
    "arkoselabs.com",
    "hcaptcha.com",
    "sentry.io",
    "sift.com",
    "siftscience.com",
    "forter.com",
    "riskified.com",
    "braintree-api.com",
    "braintreegateway.com",
    "speedtest.net",
    "www.speedtest.net",
    "ooklaserver.net",
    "wttr.in",
    "example.org",
    "ublockorigin.pages.dev",
    "x2.c.lencr.org",
    "ye.c.lencr.org",
    "yr.c.lencr.org",
];

/// Домен должен ходить напрямую, даже если сервис целиком «для VPN».
fn is_direct_only_domain(domain: &str) -> bool {
    let d = domain.trim().trim_start_matches("*.").trim_end_matches('.').to_ascii_lowercase();
    DIRECT_ONLY_DOMAINS
        .iter()
        .any(|root| d == *root || d.ends_with(&format!(".{root}")))
}

/// Домены и поддомены, которые доступны напрямую в РФ и не должны
/// переноситься в VPN при редкой задержке TCP/S3 handshake.
fn is_no_vpn_escalate_domain(domain: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let matches_root = |root: &str| d == root || d.ends_with(&format!(".{root}"));
    matches_root("github.com")
        || matches_root("githubusercontent.com")
        || matches_root("githubassets.com")
        || matches_root("github.io")
        || matches_root("steampowered.com")
        || matches_root("steamcommunity.com")
        || matches_root("steamcontent.com")
        || matches_root("steamstatic.com")
}

/// Разворачивает отдельный домен в полную экосистему сервиса, чтобы
/// Zapret сразу подхватывал медиа-CDN, API и шлюзы целиком.
fn expand_ecosystem_domains(domain: &str) -> Vec<String> {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let matches_any = |roots: &[&str]| {
        roots
            .iter()
            .any(|root| d == *root || d.ends_with(&format!(".{root}")))
    };

    let mut out = Vec::new();
    for svc in targets::services() {
        if matches_any(svc.domains) {
            for item in svc.domains {
                out.push((*item).to_string());
            }
        }
    }

    const EXTRA_GROUPS: &[&[&str]] = &[
        &[
            "soundcloud.com",
            "sndcdn.com",
            "cf-media.sndcdn.com",
            "cf-hls-media.sndcdn.com",
            "cf-hls-opus-media.sndcdn.com",
            "api-v2.soundcloud.com",
            "api-mobile.soundcloud.com",
            "graph.soundcloud.com",
            "soundcloud.cloud",
            "wave.sndcdn.com",
            "playback.sndcdn.com",
            "i1.sndcdn.com",
        ],
        &["lrclib.net", "musixmatch.com", "apic.musixmatch.com"],
        &["twitch.tv", "ttvnw.net", "jtvnw.net", "twitchcdn.net"],
        &["x.com", "twitter.com", "twimg.com", "t.co"],
        &["instagram.com", "cdninstagram.com", "fbcdn.net", "facebook.com"],
        &["spotify.com", "scdn.co", "spotifycdn.com"],
        &["speedtest.net", "cdnst.net", "ooklaserver.net"],
        &["dzcdn.net", "deezer.com"],
        &["chess.com", "www.chess.com", "chesscomfiles.com"],
        &["lichess.org", "lichess1.org"],
        &["viber.com", "vb.me"],
    ];
    for group in EXTRA_GROUPS {
        if matches_any(group) {
            for item in *group {
                out.push((*item).to_string());
            }
        }
    }

    // Если сайт открыт по поддомену (например www.chess.com или images.chesscomfiles.com),
    // добавляем и родительский домен второго уровня, чтобы правило покрывало весь сайт.
    let parts: Vec<&str> = d.split('.').collect();
    if parts.len() >= 3 {
        let root = format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
        const SHARED_SUFFIXES: &[&str] = &[
            "co.uk", "org.uk", "me.uk", "com.au", "net.au", "com.br", "co.jp", "ne.jp",
            "com.tr", "com.ua", "org.ru", "net.ru", "pp.ru", "edu.ru", "gov.ru", "ac.ru",
            "com.cn", "net.cn", "org.cn", "co.kr", "co.in", "com.mx", "com.ar",
            "github.io", "gitlab.io", "pages.dev", "workers.dev", "vercel.app", "netlify.app",
            "herokuapp.com", "amazonaws.com", "cloudfront.net", "akamaized.net", "fastly.net",
            "azureedge.net", "googleapis.com", "googleusercontent.com", "gstatic.com",
            "firebaseapp.com", "web.app", "appspot.com", "azurewebsites.net",
            "edgekey.net", "edgesuite.net",
        ];
        if !SHARED_SUFFIXES.contains(&root.as_str()) && !out.iter().any(|x| x == &root) {
            out.push(root);
        }
    }

    if !out.iter().any(|x| x == &d) {
        out.push(d);
    }
    let mut dedup = Vec::with_capacity(out.len());
    for item in out {
        if !dedup.contains(&item) {
            dedup.push(item);
        }
    }
    dedup
}

fn is_chrome_random_probe(d: &str) -> bool {
    let host = d.strip_prefix("www.").unwrap_or(d);
    let Some((label, tld)) = host.split_once('.') else {
        return false;
    };
    if tld != "com" || label.len() < 4 || label.len() > 32 {
        return false;
    }
    if !label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return false;
    }
    let digits = label.bytes().filter(|b| b.is_ascii_digit()).count();
    let letters = label.len() - digits;
    if letters < 4 {
        return false;
    }
    let mut consonant_run = 0usize;
    let mut max_consonants = 0usize;
    for b in label.bytes() {
        if b.is_ascii_lowercase() && !matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y') {
            consonant_run += 1;
            max_consonants = max_consonants.max(consonant_run);
        } else {
            consonant_run = 0;
        }
    }
    if digits == 0 {
        return d.starts_with("www.") && max_consonants >= 4;
    }
    let starts_with_digit = label.as_bytes()[0].is_ascii_digit();
    let ends_with_digit = label.as_bytes()[label.len() - 1].is_ascii_digit();
    max_consonants >= 4
        || digits >= 2
        || (!starts_with_digit && ends_with_digit && letters >= 5)
        || (!starts_with_digit && max_consonants >= 3)
}

/// Проверяет, блокируется ли прямой TCP-доступ к Minecraft-серверу:
/// если TCP-рукопожатие проходит (порт открыт), а на стандартный SLP Status Request
/// ответа нет за 2.5 с — соединение дропается провайдером/анти-DDoS и нужен точечный туннель.
async fn probe_minecraft_blocked(ip: std::net::Ipv4Addr, port: u16) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let addr = std::net::SocketAddr::from((ip, port));
    let Ok(Ok(mut stream)) =
        tokio::time::timeout(Duration::from_millis(2500), tokio::net::TcpStream::connect(addr))
            .await
    else {
        return false;
    };
    let mut hs = Vec::with_capacity(32);
    hs.push(0x00); // Handshake packet ID
    // VarInt protocol 777 (0x89, 0x06)
    hs.push(0x89);
    hs.push(0x06);
    let host = ip.to_string();
    hs.push(host.len() as u8);
    hs.extend_from_slice(host.as_bytes());
    hs.extend_from_slice(&port.to_be_bytes());
    hs.push(0x01); // Next state = Status
    let mut pkt = Vec::with_capacity(hs.len() + 4);
    pkt.push(hs.len() as u8);
    pkt.extend_from_slice(&hs);
    pkt.extend_from_slice(&[0x01, 0x00]); // Status Request
    if stream.write_all(&pkt).await.is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    match tokio::time::timeout(Duration::from_millis(2500), stream.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => false, // Сервер ответил напрямую — туннель не нужен.
        Ok(Ok(_)) => false,          // Нормальный EOF (например, не-Minecraft порт).
        Ok(Err(_)) | Err(_) => true, // Таймаут или сброс после открытого TCP — сервер режут.
    }
}

/// Свои служебные домены (агентский API): Zapret их не обрабатывает,
/// обучение их не добавляет. Оператор эти адреса не блокирует.
pub(crate) fn is_service_domain(domain: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    SERVICE_DOMAINS
        .iter()
        .any(|s| d == *s || d.ends_with(&format!(".{s}")))
}

/// Служебные домены, которые Zapret не обрабатывает никогда.
const SERVICE_DOMAINS: [&str; 4] = ["z.ai", "bigmodel.cn", "zhipuai.cn", "z.ai.a1.initaa.com"];

/// Домены CDN Roblox (Akamai/CloudFront): агрессивные фейки ALT11 при IPSet=Any
/// рвут TLS-рукопожатие на Akamai-узлах и ломают загрузку иконок/аватаров.
const ROBLOX_CDN_EXCLUDES: [&str; 1] = ["rbxcdn.com"];

const STEAM_CDN_DOMAINS: [&str; 5] = [
    "steamstatic.com",
    "steamcontent.com",
    "steamusercontent.com",
    "steampowered.com",
    "steamcommunity.com",
];

fn is_steam_cdn_domain(domain: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if d.is_empty() {
        return false;
    }
    STEAM_CDN_DOMAINS
        .iter()
        .any(|root| d == *root || d.ends_with(&format!(".{root}")))
}

pub(crate) fn is_sensor_noise_domain(domain: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if (d.starts_with("kws") && d.ends_with(".co.uk")) || is_chrome_random_probe(&d) {
        return true;
    }
    if [
        "ocsp.",
        "crl.",
        "adservice.",
        "analytics.",
        "telemetry.",
        "metrics.",
        "pixel.",
        "tracking.",
    ]
    .iter()
    .any(|pref| d.starts_with(pref))
    {
        return true;
    }
    const NOISE_SUFFIXES: &[&str] = &[
        // Телеметрия, feature-flags, OCSP/CRL
        "launchdarkly.com",
        "sentry.io",
        "datadoghq.com",
        "segment.io",
        "bugsnag.com",
        "amplitude.com",
        "lencr.org",
        "digicert.com",
        "pki.goog",
        "sectigo.com",
        "comodoca.com",
        "usertrust.com",
        "globalsign.com",
        "entrust.net",
        "symcd.com",
        "symcb.com",
        "identrust.com",
        "nova-app.eu",
        // Реклама, аналитика, трекеры и consent-баннеры (мусор в журнале браузера)
        "doubleclick.net",
        "googlesyndication.com",
        "googleadservices.com",
        "googletagservices.com",
        "googletagmanager.com",
        "google-analytics.com",
        "criteo.com",
        "criteo.net",
        "pubmatic.com",
        "rubiconproject.com",
        "openx.net",
        "casalemedia.com",
        "adnxs.com",
        "taboola.com",
        "outbrain.com",
        "scorecardresearch.com",
        "quantserve.com",
        "demdex.net",
        "omtrdc.net",
        "2o7.net",
        "bidswitch.net",
        "adsrvr.org",
        "smartadserver.com",
        "sharethrough.com",
        "indexww.com",
        "33across.com",
        "triplelift.com",
        "3lift.com",
        "spotxchange.com",
        "amazon-adsystem.com",
        "media.net",
        "gumgum.com",
        "lijit.com",
        "krxd.net",
        "bluekai.com",
        "rlcdn.com",
        "tapad.com",
        "id5-sync.com",
        "teads.tv",
        "mgid.com",
        "adform.net",
        "adroll.com",
        "mathtag.com",
        "contextweb.com",
        "yieldmo.com",
        "sonobi.com",
        "sovrn.com",
        "mediavine.com",
        "adthrive.com",
        "raptive.com",
        "confiant-integrations.net",
        "doubleverify.com",
        "moatads.com",
        "adsafeprotected.com",
        "chartbeat.com",
        "chartbeat.net",
        "branch.io",
        "adjust.com",
        "appsflyer.com",
        "kochava.com",
        "singular.net",
        "mixpanel.com",
        "mxpnl.com",
        "heap.io",
        "heapanalytics.com",
        "fullstory.com",
        "logrocket.com",
        "hotjar.com",
        "hotjar.io",
        "clarity.ms",
        "mouseflow.com",
        "crazyegg.com",
        "optimizely.com",
        "vwo.com",
        "visualwebsiteoptimizer.com",
        "abtasty.com",
        "braze.com",
        "iterable.com",
        "klaviyo.com",
        "onesignal.com",
        "intercom.io",
        "intercomcdn.com",
        "connect.facebook.net",
        "ads-twitter.com",
        "analytics.twitter.com",
        "analytics.tiktok.com",
        "bat.bing.com",
        "mc.yandex.ru",
        "metrika.yandex.ru",
        "an.yandex.ru",
        "adfox.ru",
        "adriver.ru",
        "tns-counter.ru",
        "top-fwz10.mail.ru",
        "radar.imgsmail.ru",
        "cookielaw.org",
        "onetrust.com",
        "cookiebot.com",
        "trustarc.com",
        "consensu.org",
    ];
    if NOISE_SUFFIXES
        .iter()
        .any(|suf| d == *suf || d.ends_with(&format!(".{suf}")))
    {
        return true;
    }
    matches!(
        d.as_str(),
        "localhost"
            | "cloudcode-pa.googleapis.com"
            | "daily-cloudcode-pa.googleapis.com"
            | "aicode.googleapis.com"
            | "www.google.com"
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
    ) || d.ends_with(".local")
}

fn is_local_or_private(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
        }
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
    }
}

fn bump_strike(
    map: &mut HashMap<String, (u8, Instant)>,
    key: &str,
    now: Instant,
    ttl: Duration,
) -> u8 {
    map.retain(|_, (_, at)| now.duration_since(*at) < ttl);
    let entry = map.entry(key.to_string()).or_insert((0, now));
    entry.0 = entry.0.saturating_add(1);
    entry.1 = now;
    entry.0
}

/// Переводит типовые ошибки sing-box на человеческий язык. В карточке VPN
/// техническая строка вида `FATAL[0000] start service: ...` ничего не
/// объясняла; журнал по-прежнему хранит оригинал.
fn humanize_singbox_error(raw: &str) -> String {
    let low = raw.to_lowercase();
    let text = if low.contains("10048")
        || low.contains("address already in use")
        || low.contains("bind:")
    {
        "порт занят другой программой"
    } else if low.contains("access is denied")
        || low.contains("permission denied")
        || low.contains("wsaeacces")
    {
        "нужны права администратора"
    } else if low.contains("no such host") || low.contains("server not found") {
        "сервер не найден - проверьте адрес"
    } else if low.contains("timed out") || low.contains("timeout") {
        "сервер не ответил вовремя"
    } else if low.contains("certificate") || low.contains("tls:") {
        "сертификат сервера не принят"
    } else if low.contains("decode") || low.contains("parse") || low.contains("config") {
        "ошибка в конфигурации сервера"
    } else if low.contains("start service") || low.contains("fatal") {
        "sing-box не смог запустить службу"
    } else {
        return crate::util::clamp_text(raw, 120);
    };
    text.to_string()
}

/// Находит и автоматически устраняет противоречия в маршрутах и списках:
/// 1) нормализует и удаляет дубли доменов/процессов;
/// 2) если домен одновременно в обходе Zapret и в исключениях, исключение побеждает;
/// 3) если процесс одновременно в VPN и в исключениях, исключение побеждает;
/// 4) в раздельном VPN голосовые домены Discord убираются из split_domains (идут мимо VPN);
/// 5) домены из VPN split убираются из hostlist_extra, чтобы не было двойной обработки.
pub(crate) fn resolve_rule_conflicts(cfg: &mut AppConfig) -> Vec<String> {
    let mut fixes = Vec::new();

    dedup_domains(&mut cfg.dpi.hostlist_extra);
    dedup_domains(&mut cfg.dpi.hostlist_exclude);
    dedup_domains(&mut cfg.vpn.split_domains);
    dedup_case_insensitive(&mut cfg.vpn.split_processes);
    dedup_case_insensitive(&mut cfg.vpn.bypass_processes);

    // 1. Exclude побеждает Extra в Zapret.
    let before_extra = cfg.dpi.hostlist_extra.len();
    cfg.dpi.hostlist_extra.retain(|dom| {
        !cfg.dpi
            .hostlist_exclude
            .iter()
            .any(|ex| domain_matches_or_child(dom, ex))
    });
    let drop_ex = before_extra.saturating_sub(cfg.dpi.hostlist_extra.len());
    if drop_ex > 0 {
        fixes.push(format!("убрано из обхода Zapret по исключениям: {drop_ex}"));
    }

    // 2. Bypass processes побеждают Split processes в VPN.
    let before_proc = cfg.vpn.split_processes.len();
    cfg.vpn.split_processes.retain(|proc_name| {
        !cfg.vpn
            .bypass_processes
            .iter()
            .any(|bp| bp.eq_ignore_ascii_case(proc_name))
    });
    let drop_proc = before_proc.saturating_sub(cfg.vpn.split_processes.len());
    if drop_proc > 0 {
        fixes.push(format!("убрано приложений из VPN по исключениям: {drop_proc}"));
    }

    // 3. Голосовые домены Discord в Split VPN не должны идти через прокси.
    if cfg.vpn.mode == VpnMode::Split && !cfg.vpn.full_tunnel {
        let before_voice = cfg.vpn.split_domains.len();
        cfg.vpn.split_domains.retain(|d| {
            !matches!(
                d.as_str(),
                "discord.media" | "discordapp.net" | "discord.gg"
            ) && !d.ends_with(".discord.media")
        });
        let drop_voice = before_voice.saturating_sub(cfg.vpn.split_domains.len());
        if drop_voice > 0 {
            fixes.push(format!("голосовые домены Discord выведены из VPN: {drop_voice}"));
        }
    }

    // 4. Если домен явно назначен в VPN split, убираем дубль из extra Zapret.
    let before_overlap = cfg.dpi.hostlist_extra.len();
    cfg.dpi.hostlist_extra.retain(|dom| {
        !cfg.vpn
            .split_domains
            .iter()
            .any(|v| domain_matches_or_child(dom, v))
    });
    let drop_overlap = before_overlap.saturating_sub(cfg.dpi.hostlist_extra.len());
    if drop_overlap > 0 {
        fixes.push(format!("снято пересечений Zapret/VPN: {drop_overlap}"));
    }

    fixes
}

fn domain_matches_or_child(domain: &str, parent: &str) -> bool {
    domain.eq_ignore_ascii_case(parent)
        || domain
            .to_ascii_lowercase()
            .ends_with(&format!(".{}", parent.to_ascii_lowercase()))
}

fn dedup_domains(items: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for raw in items.drain(..) {
        if let Some(norm) = normalize_domain(&raw) {
            if seen.insert(norm.clone()) {
                out.push(norm);
            }
        }
    }
    *items = out;
}

fn dedup_case_insensitive(items: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for raw in items.drain(..) {
        let clean = raw.trim().to_string();
        if clean.is_empty() {
            continue;
        }
        let key = clean.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(clean);
        }
    }
    *items = out;
}

fn exe_fingerprint(path: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some(format!("{}:{modified}", meta.len()))
}

#[cfg(test)]
mod tests {
    use super::{
        bump_strike, collect_dpi_domains, exe_fingerprint, humanize_singbox_error,
        is_core_infra_domain, is_sensor_noise_domain, normalize_domain, normalize_ip_entry,
        normalize_process_entry, resolve_rule_conflicts, run_benchmark, BenchShared, Engine,
    };
    use crate::components::dpi_native;
    use crate::core::config::GameFilter;
    use parking_lot::Mutex;
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn vpn_requires_http_and_confirms_failures() {
        use super::{ProbePath, ProbeResult, vpn_probe_verdict, matching_proxy_success};
        let mut streak = 0;
        let mut r = ProbeResult {
            service_id: "discord".into(),
            service_title: "Discord".into(),
            target: "gateway ws".into(),
            path: ProbePath::Proxy,
            ok: true,
            geo_blocked: false,
            latency_ms: 10,
            status: None,
            error: None,
            at: String::new(),
        };
        assert_eq!(vpn_probe_verdict(&[], &mut streak), None);
        assert_eq!(streak, 0);
        assert_eq!(vpn_probe_verdict(&[r.clone()], &mut streak), None);
        let tcp = r.clone();
        r.target = "api gateway".into();
        r.status = Some(200);
        assert_eq!(vpn_probe_verdict(&[r.clone()], &mut streak), Some(true));
        assert_eq!(streak, 0);
        assert!(matching_proxy_success(&r, &[tcp]).is_none());
        let mut other = r.clone();
        other.service_id = "youtube".into();
        assert!(matching_proxy_success(&r, &[other]).is_none());
        assert!(matching_proxy_success(&r, &[r.clone()]).is_some());
        r.ok = false;
        assert_eq!(vpn_probe_verdict(&[r.clone()], &mut streak), None);
        assert_eq!(vpn_probe_verdict(&[r], &mut streak), Some(false));
    }

    #[test]
    fn subscriptions_keep_order_and_ignore_removed_sources() {
        use crate::core::config::{AppConfig, ServerEntry, Subscription};
        let mut cfg = AppConfig::default();
        for id in ["a", "b"] {
            cfg.subscriptions.push(Subscription { id: id.into(), ..Default::default() });
        }
        let node = |sub: &str, id: &str| ServerEntry {
            id: id.into(), subscription_id: Some(sub.into()), ..Default::default()
        };
        super::replace_subscription_servers(&mut cfg, "b", vec![node("b", "3")]);
        super::replace_subscription_servers(&mut cfg, "a", vec![node("a", "1")]);
        super::replace_subscription_servers(&mut cfg, "a", vec![node("a", "2"), node("a", "1")]);
        super::replace_subscription_servers(&mut cfg, "a", vec![]);
        super::replace_subscription_servers(&mut cfg, "removed", vec![node("removed", "4")]);
        cfg.subscriptions[1].enabled = false;
        super::replace_subscription_servers(&mut cfg, "b", vec![node("b", "5")]);
        assert_eq!(cfg.servers.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["2", "1", "3"]);
        assert!(!super::server_enabled(&cfg, &cfg.servers[2]));
        assert!(!super::server_enabled(&cfg, &node("removed", "4")));
        assert!(super::server_enabled(&cfg, &ServerEntry::default()));
    }

    #[test]
    fn ip_and_process_entries_are_normalized() {
        assert_eq!(normalize_ip_entry("149.154.167.51"), Some("149.154.167.51/32".into()));
        assert_eq!(normalize_ip_entry("149.154.160.0/20"), Some("149.154.160.0/20".into()));
        assert_eq!(normalize_ip_entry("1.2.3.4/99"), None);
        assert_eq!(normalize_ip_entry("мусор"), None);

        assert_eq!(
            normalize_process_entry(r#" "C:\Users\Test\AppData\Roaming\Telegram Desktop\Telegram.exe" "#),
            Some("Telegram.exe".into())
        );
        assert_eq!(normalize_process_entry("   "), None);
        assert_eq!(normalize_process_entry("two words.exe"), None);
    }

    #[test]
    fn default_split_domains_excludes_core_infra() {
        let split = Engine::default_split_domains();
        assert!(split.iter().any(|d| d == "chatgpt.com"));
        assert!(split.iter().any(|d| d == "spotify.com"));
        assert!(!split.iter().any(|d| d == "google.com"));
        assert!(!split.iter().any(|d| d == "cloudflare.com"));
        assert!(!split.iter().any(|d| d == "github.com"));
        assert!(!split.iter().any(|d| d == "steampowered.com"));
        assert!(!split.iter().any(|d| d == "bing.com"));
        assert!(is_core_infra_domain("Google.COM"));
        assert!(!is_core_infra_domain("gemini.google.com"));
        assert!(!is_core_infra_domain("challenges.cloudflare.com"));
        assert!(is_sensor_noise_domain("kws2.havegreatday.co.uk"));
        assert!(is_sensor_noise_domain("firefox-portal-detection.com"));
        assert!(is_sensor_noise_domain("ipv6.msftconnecttest.com"));
    }

    #[test]
    fn strike_counter_expires_by_ttl() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        assert_eq!(bump_strike(&mut map, "example.com", t0, Duration::from_secs(60)), 1);
        assert_eq!(
            bump_strike(&mut map, "example.com", t0 + Duration::from_secs(5), Duration::from_secs(60)),
            2
        );
        assert_eq!(
            bump_strike(&mut map, "example.com", t0 + Duration::from_secs(100), Duration::from_secs(60)),
            1
        );
    }

    #[test]
    fn singbox_errors_read_like_human_text() {
        assert_eq!(
            humanize_singbox_error("FATAL[0000] start service: listen tcp 127.0.0.1:1080: bind: ..."),
            "порт занят другой программой"
        );
        assert_eq!(
            humanize_singbox_error("start service: Access is denied."),
            "нужны права администратора"
        );
        assert_eq!(
            humanize_singbox_error("FATAL[0000] start service: ..."),
            "sing-box не смог запустить службу"
        );
        assert_eq!(
            humanize_singbox_error("unexpected eof"),
            "unexpected eof"
        );
    }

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

    #[test]
    fn chrome_random_probes_are_filtered() {
        assert!(is_sensor_noise_domain("www.ksdvha5w.com"));
        assert!(is_sensor_noise_domain("www.6p7veofauugxddasfm.com"));
        assert!(is_sensor_noise_domain("www.jqtzkrir267jse7fsq4iqzvpn.com"));
        assert!(is_sensor_noise_domain("www.mm5fxi5.com"));
        assert!(is_sensor_noise_domain("www.google.com"));

        assert!(!is_sensor_noise_domain("discord.com"));
        assert!(!is_sensor_noise_domain("youtube.com"));
        assert!(!is_sensor_noise_domain("1password.com"));
        assert!(!is_sensor_noise_domain("gemini.google.com"));
        assert!(!is_sensor_noise_domain("chess.com"));
        assert!(!is_sensor_noise_domain("www.chess.com"));
    }

    #[test]
    fn noise_and_ecosystem_domains_behave_correctly() {
        assert!(is_sensor_noise_domain("stats.g.doubleclick.net"));
        assert!(is_sensor_noise_domain("static.criteo.net"));
        assert!(is_sensor_noise_domain("www.google-analytics.com"));
        assert!(is_sensor_noise_domain("ocsp.digicert.com"));
        assert!(is_sensor_noise_domain("static.hotjar.com"));
        assert!(is_sensor_noise_domain("mc.yandex.ru"));
        assert!(is_sensor_noise_domain("analytics.example.org"));

        let chess = super::expand_ecosystem_domains("www.chess.com");
        assert!(chess.iter().any(|d| d == "chess.com"));
        assert!(chess.iter().any(|d| d == "www.chess.com"));
        assert!(chess.iter().any(|d| d == "chesscomfiles.com"));

        let sub = super::expand_ecosystem_domains("api.viber.com");
        assert!(sub.iter().any(|d| d == "viber.com"));
        assert!(sub.iter().any(|d| d == "vb.me"));

        let gh = super::expand_ecosystem_domains("myapp.vercel.app");
        assert!(!gh.iter().any(|d| d == "vercel.app"));
    }

    /// Полный прогон подбора профилей: два варианта, затем проверка, что обход
    /// снят и обычный TCP-коннект наружу проходит без перезапуска приложения.
    /// Ровно та регрессия, из-за которой «Zapret ломал интернет до закрытия».
    #[test]
    #[ignore = "диагностика: нужны права администратора, драйвер WinDivert и сеть"]
    fn benchmark_returns_internet() {
        if !crate::platform::winapi::is_admin() {
            eprintln!("нет прав администратора - пропуск");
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
        rt.block_on(run_benchmark(
            shared.clone(),
            profiles.into_iter().map(|p| (p.id.to_string(), p.name.to_string())).collect(),
            None,
            Vec::new(),
            "native-alt11".into(),
            false,
            GameFilter::Off,
            "ws-disorder".to_string(),
            None,
        ));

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

    #[test]
    fn resolve_rule_conflicts_removes_overlaps_and_discord_voice() {
        let mut cfg = crate::core::config::AppConfig::default();
        cfg.dpi.hostlist_extra = vec![
            "Example.com".into(),
            "Blocked.org".into(),
            "spotify.com".into(),
            "example.com".into(),
        ];
        cfg.dpi.hostlist_exclude = vec!["blocked.org".into()];
        cfg.vpn.split_domains = vec![
            "spotify.com".into(),
            "discord.media".into(),
            "discordapp.net".into(),
        ];
        cfg.vpn.split_processes = vec!["Discord.exe".into(), "chrome.exe".into()];
        cfg.vpn.bypass_processes = vec!["discord.exe".into()];

        let fixes = resolve_rule_conflicts(&mut cfg);
        assert!(!fixes.is_empty());
        assert_eq!(cfg.dpi.hostlist_extra, vec!["example.com"]);
        assert_eq!(cfg.vpn.split_domains, vec!["spotify.com"]);
        assert_eq!(cfg.vpn.split_processes, vec!["chrome.exe"]);
    }

    #[test]
    fn dpi_driver_error_detects_windivert_in_use_and_exit_code_10() {
        for msg in [
            "windivert: error opening filter: The object is referenced by other objects so cannot be deleted.",
            "exit code: 10",
            "WinDivert (-2144206838): фильтр занят",
            "0x8032000a",
        ] {
            assert!(
                Engine::is_windivert_in_use(msg),
                "is_windivert_in_use должен распознавать: {msg}"
            );
            assert!(
                Engine::is_dpi_driver_error(msg),
                "is_dpi_driver_error должен распознавать: {msg}"
            );
        }
        assert!(!Engine::is_windivert_in_use("проверка трафика не прошла"));
    }

    #[test]
    fn build_pac_script_formats_domains_cleanly() {
        let pac = super::build_pac_script(
            &[
                "ChatGPT.com".into(),
                "*.openai.com".into(),
                "bad\"quote.com".into(),
            ],
            2080,
        );
        assert!(pac.contains("\"chatgpt.com\""));
        assert!(pac.contains("\"openai.com\""));
        assert!(!pac.contains("bad\"quote"));
        assert!(pac.contains("PROXY 127.0.0.1:2080; DIRECT"));
    }

    #[test]
    fn exe_fingerprint_reads_current_exe() {
        let cur = std::env::current_exe().expect("current exe");
        let fp = exe_fingerprint(&cur);
        assert!(fp.is_some());
        assert!(fp.unwrap().contains(':'));
    }

    #[test]
    fn steam_cdn_domain_matches_root_and_subdomains() {
        use super::is_steam_cdn_domain;
        assert!(is_steam_cdn_domain("steamstatic.com"));
        assert!(is_steam_cdn_domain("shared.akamai.steamstatic.com"));
        assert!(is_steam_cdn_domain("VIDEO.AKAMAI.STEAMSTATIC.COM."));
        assert!(is_steam_cdn_domain("steamcontent.com"));
        assert!(is_steam_cdn_domain("images.steamusercontent.com"));
        assert!(is_steam_cdn_domain("store.steampowered.com"));
        assert!(is_steam_cdn_domain("steamcommunity.com"));
        assert!(!is_steam_cdn_domain("notsteamstatic.com"));
        assert!(!is_steam_cdn_domain("discord.com"));
        assert!(!is_steam_cdn_domain(""));
    }

    #[test]
    fn roblox_cdn_excludes_contain_rbxcdn() {
        assert!(super::ROBLOX_CDN_EXCLUDES.contains(&"rbxcdn.com"));
    }

    #[test]
    fn set_flowseal_ipset_switches_none_loaded_and_any() {
        use super::IpsetMode;
        let dir = std::env::temp_dir().join(format!("ipset-mode-test-{}", std::process::id()));
        let lists = dir.join("lists");
        let _ = std::fs::create_dir_all(&lists);
        let file = lists.join("ipset-all.txt");
        let backup = lists.join("ipset-all.txt.backup");
        let sample_loaded = "1.2.3.0/24\n5.6.7.0/24\n";
        std::fs::write(&file, sample_loaded).unwrap();
        let _ = std::fs::remove_file(&backup);

        let apply = |mode: IpsetMode| {
            let marker = "203.0.113.113/32";
            let content = std::fs::read_to_string(&file).unwrap_or_default();
            let is_empty = content.trim().is_empty();
            let is_loaded = !is_empty && !content.lines().any(|l| l.trim() == marker);
            match mode {
                IpsetMode::All => {
                    if !is_loaded && backup.exists() {
                        let _ = std::fs::copy(&backup, &file);
                    }
                }
                IpsetMode::Any => {
                    if is_loaded && !backup.exists() {
                        let _ = std::fs::copy(&file, &backup);
                    }
                    if !is_empty {
                        let _ = std::fs::write(&file, "");
                    }
                }
                IpsetMode::Basic | IpsetMode::Full => {
                    if is_loaded {
                        if backup.exists() {
                            let _ = std::fs::write(&file, format!("{marker}\n"));
                        } else {
                            let _ = std::fs::rename(&file, &backup);
                            let _ = std::fs::write(&file, format!("{marker}\n"));
                        }
                    } else if is_empty {
                        let _ = std::fs::write(&file, format!("{marker}\n"));
                    }
                }
            }
        };

        // loaded -> any сохраняет backup и очищает ipset-all.txt
        apply(IpsetMode::Any);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), sample_loaded);

        // any -> basic ставит заглушку 203.0.113.113/32
        apply(IpsetMode::Basic);
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "203.0.113.113/32");

        // basic -> all восстанавливает полный список из backup
        apply(IpsetMode::All);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), sample_loaded);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

