//! Модель настроек, пути, загрузка/сохранение, миграции.

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::util::{atomic_write, random_hex};

pub const CONFIG_VERSION: u32 = 4;

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub components: PathBuf,
    pub state: PathBuf,
    pub runtime: PathBuf,
    pub logs: PathBuf,
    pub config: PathBuf,
}

impl Paths {
    pub fn discover() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let portable = exe_dir
            .as_ref()
            .map(|d| d.join("portable.flag").exists())
            .unwrap_or(false);
        let root = if portable {
            exe_dir.expect("exe dir").join("data")
        } else {
            dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("Blokirovka")
        };
        Self::from_root(root)
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self {
            components: root.join("components"),
            state: root.join("state"),
            runtime: root.join("runtime"),
            logs: root.join("logs"),
            config: root.join("config.toml"),
            root,
        }
    }

    pub fn ensure(&self) -> anyhow::Result<()> {
        for dir in [
            &self.root,
            &self.components,
            &self.state,
            &self.runtime,
            &self.logs,
        ] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("не удалось создать {}", dir.display()))?;
        }
        Ok(())
    }

    pub fn zapret_dir(&self) -> PathBuf {
        self.components.join("zapret")
    }

    pub fn singbox_dir(&self) -> PathBuf {
        self.components.join("singbox")
    }

    pub fn tgws_dir(&self) -> PathBuf {
        self.components.join("tgws")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub version: u32,
    pub ui: UiConfig,
    pub vpn: VpnConfig,
    pub dpi: DpiConfig,
    pub tg: TgConfig,
    pub auto: AutoConfig,
    pub components: ComponentsConfig,
    pub servers: Vec<ServerEntry>,
    pub subscriptions: Vec<Subscription>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            ui: UiConfig::default(),
            vpn: VpnConfig::default(),
            dpi: DpiConfig::default(),
            tg: TgConfig::default(),
            auto: AutoConfig::default(),
            components: ComponentsConfig::default(),
            servers: Vec::new(),
            subscriptions: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn load_or_create(paths: &Paths) -> anyhow::Result<Self> {
        paths.ensure()?;
        if paths.config.try_exists()? {
            let text = std::fs::read_to_string(&paths.config)
                .with_context(|| format!("чтение {}", paths.config.display()))?;
            // Блокнот и PowerShell сохраняют UTF-8 с BOM - TOML его не ждёт.
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            // Ошибка TOML содержит исходную строку, в том числе ссылку подписки
            // или секрет. Сообщаем только номер строки и не перезаписываем файл.
            anyhow::ensure!(!text.trim().is_empty(), "файл настроек пуст");
            let mut cfg: Self = toml::from_str(text).map_err(|err: toml::de::Error| {
                let offset = err.span().map_or(0, |span| span.start);
                let line = text.bytes().take(offset).filter(|b| *b == b'\n').count() + 1;
                anyhow::anyhow!("не удалось прочитать настройки в строке {line}")
            })?;
            anyhow::ensure!(cfg.version <= CONFIG_VERSION, "настройки созданы более новой версией приложения");
            let migrated = cfg.migrate();
            if migrated {
                cfg.save(paths)?;
            }
            Ok(cfg)
        } else {
            let cfg = Self::default();
            cfg.save(paths)?;
            Ok(cfg)
        }
    }

    pub fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        let text = toml::to_string_pretty(self)?;
        atomic_write(&paths.config, text.as_bytes())
    }

    fn migrate(&mut self) -> bool {
        let mut changed = false;
        if self.version < 2 {
            // Запрет больше не ставится на паузу по умолчанию;
            // при уже выданных правах включаем быстрый автозапуск без очереди HKCU\Run.
            self.auto.game_mode.relax_dpi = false;
            if self.ui.autostart && self.ui.always_admin {
                self.ui.fast_autostart = true;
            }
            changed = true;
        }
        if self.version < 3 {
            self.auto.game_mode.relax_dpi = false;
            changed = true;
        }
        if self.version < 4 {
            // Не выключаем весь VPN во время игры (фоновые приложения/ИИ могут
            // использовать VPN); игры сами идут напрямую через bypass_processes + Zapret.
            self.auto.game_mode.pause_vpn_in_game = false;
            changed = true;
        }
        if self.version < CONFIG_VERSION {
            self.version = CONFIG_VERSION;
            changed = true;
        }
        if self.tg.secret.len() != 32 || !self.tg.secret.chars().all(|c| c.is_ascii_hexdigit()) {
            self.tg.secret = random_hex(16);
            changed = true;
        }
        for s in &mut self.servers {
            if s.id.is_empty() {
                s.id = uuid::Uuid::new_v4().to_string();
                changed = true;
            }
        }
        changed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub language: Language,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub autostart: bool,
    /// Что включать при запуске приложения.
    #[serde(default)]
    pub start_mode: StartMode,
    pub show_advanced: bool,
    pub confirm_quit: bool,
    /// Запускать с правами администратора без запроса UAC (задача Планировщика).
    pub always_admin: bool,
    /// Быстрый автозапуск через задачу Планировщика с высоким приоритетом
    /// (`LogonTrigger`, без ожидания очереди `HKCU\Run`).
    pub fast_autostart: bool,
    /// Размер и состояние окна, чтобы при следующем запуске всё было как было.
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
    /// Левая панель свёрнута до иконок.
    pub nav_collapsed: bool,
    /// Ширина левой панели в пикселях: тянется за правый край.
    pub nav_width: f32,
    /// Глобальные горячие клавиши (изначально не назначены).
    #[serde(default)]
    pub hotkeys: HotkeysConfig,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: Language::En,
            start_minimized: false,
            close_to_tray: true,
            autostart: true,
            start_mode: StartMode::Last,
            show_advanced: false,
            confirm_quit: false,
            always_admin: true,
            fast_autostart: false,
            window_width: 1100.0,
            window_height: 780.0,
            window_maximized: false,
            nav_collapsed: false,
            nav_width: 144.0,
            hotkeys: HotkeysConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBind {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    #[serde(default)]
    pub win: bool,
    pub vk: u32,
    pub key_name: String,
}

impl HotkeyBind {
    pub fn format_label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.win {
            parts.push("Win");
        }
        parts.push(&self.key_name);
        parts.join(" + ")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    pub toggle_window: Option<HotkeyBind>,
    pub toggle_auto: Option<HotkeyBind>,
    pub toggle_vpn: Option<HotkeyBind>,
    pub toggle_dpi: Option<HotkeyBind>,
    pub toggle_tg: Option<HotkeyBind>,
    pub fix_internet: Option<HotkeyBind>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    System,
    Ru,
    #[default]
    En,
}

/// Что включать при старте приложения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartMode {
    /// Как было перед закрытием (поведение по умолчанию).
    #[default]
    Last,
    /// Всегда включать VPN, Zapret и TgWsProxy.
    All,
    /// Ничего не включать.
    Nothing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VpnConfig {
    pub enabled_on_start: bool,
    pub mode: VpnMode,
    pub selected_server: Option<String>,
    pub local_port: u16,
    pub socks_direct_port: u16,
    pub socks_proxy_port: u16,
    pub allow_lan: bool,
    pub auto_select_best: bool,
    /// Автоматически проверять пинг при переходе на вкладку VPN.
    #[serde(default = "default_true")]
    pub auto_ping_on_open: bool,
    /// Домены, которые Auto отправил в VPN (split-tunnel).
    pub split_domains: Vec<String>,
    /// IP и подсети для точечного VPN (`1.2.3.4/32`, `10.0.0.0/24`): когда у
    /// цели нет SNI - дата-центры Telegram, игровые серверы.
    pub split_ips: Vec<String>,
    /// Приложения, чей трафик целиком уходит в VPN (имя процесса, как его
    /// видит Windows: `Telegram.exe`). Точечно: остальная система - мимо VPN.
    pub split_processes: Vec<String>,
    /// Приложения, которые всегда идут напрямую мимо VPN (например, Antigravity),
    /// чтобы включённый VPN не ломал другие локальные или чувствительные программы.
    #[serde(default = "default_bypass_processes")]
    pub bypass_processes: Vec<String>,
    pub full_tunnel: bool,
    /// Использовать TUN (иначе только локальный прокси).
    pub use_tun: bool,
    /// Своё ядро на Rust для режима «только прокси»: VLESS, Trojan, Shadowsocks.
    pub native_core: bool,
}

pub(crate) fn default_bypass_processes() -> Vec<String> {
    vec![
        "Antigravity.exe".to_string(),
        "ag_dns.exe".to_string(),
        "language_server.exe".to_string(),
        "language_server_windows_x64.exe".to_string(),
        "FortniteClient-Win64-Shipping.exe".to_string(),
        "FortniteClient-Win64-Shipping_EAC_EOS.exe".to_string(),
        "FortniteClient-Win64-Shipping_BE.exe".to_string(),
        "FortniteLauncher.exe".to_string(),
        "FortniteBootstrapper.exe".to_string(),
        "EasyAntiCheat_EOS.exe".to_string(),
        "EasyAntiCheat.exe".to_string(),
        "EpicGamesLauncher.exe".to_string(),
        "EpicWebHelper.exe".to_string(),
        "EpicOnlineServicesUserHelper.exe".to_string(),
        "UnrealCEFSubProcess.exe".to_string(),
        "CrashReportClient.exe".to_string(),
        "cs2.exe".to_string(),
        "csgo.exe".to_string(),
        "dota2.exe".to_string(),
        "valorant.exe".to_string(),
        "RiotClientServices.exe".to_string(),
        "GTA5.exe".to_string(),
        "RDR2.exe".to_string(),
        "Warzone.exe".to_string(),
        "tslgame.exe".to_string(),
        "r5apex.exe".to_string(),
        "Minecraft.exe".to_string(),
        "javaw.exe".to_string(),
        "RobloxPlayerBeta.exe".to_string(),
        "BEService.exe".to_string(),
        "kittytune.exe".to_string(),
        "yandexmusic.exe".to_string(),
        "applemusic.exe".to_string(),
        "itunes.exe".to_string(),
        "deezer.exe".to_string(),
        "tidal.exe".to_string(),
        "foobar2000.exe".to_string(),
        "aimp.exe".to_string(),
        "musicbee.exe".to_string(),
    ]
}

impl Default for VpnConfig {
    fn default() -> Self {
        Self {
            enabled_on_start: false,
            mode: VpnMode::Split,
            selected_server: None,
            local_port: 2080,
            socks_direct_port: 21081,
            socks_proxy_port: 21082,
            allow_lan: false,
            auto_select_best: true,
            auto_ping_on_open: true,
            split_domains: Vec::new(),
            split_ips: Vec::new(),
            split_processes: Vec::new(),
            bypass_processes: default_bypass_processes(),
            full_tunnel: false,
            use_tun: true,
            native_core: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum VpnMode {
    #[default]
    Split,
    Full,
    ProxyOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DpiConfig {
    pub enabled_on_start: bool,
    pub strategy: Option<String>,
    pub custom_args: Option<String>,
    pub auto_strategy: bool,
    pub game_filter: GameFilter,
    pub ipset_mode: IpsetMode,
    pub hostlist_extra: Vec<String>,
    /// Домены, убранные из авто-списка вручную: в hostlist они не попадают.
    pub hostlist_exclude: Vec<String>,
    /// Обход ИИ-сервисов через Zapret (домены группы AI в hostlist).
    pub ai_bypass: bool,
    /// Закреплять IP ИИ-сервисов в системном hosts (как RUnlock).
    pub ai_hosts: bool,
    /// Блокировать QUIC (исходящий UDP 443): браузеры сразу падают на TCP,
    /// который обход чинит надёжнее, и не зависают на HTTP/3.
    pub block_quic: bool,
    /// Режим YouTube WS пакета Flowseal 2.0.0 (блок GooglevideoWS):
    /// disabled / ws-fake / ws-disorder / ws-disorder2. По умолчанию -
    /// как у Flowseal (ws-disorder).
    pub youtube_ws: String,
    /// Лучшие стратегии по network_id: network -> strategy name.
    pub best_by_network: std::collections::BTreeMap<String, String>,
}

impl Default for DpiConfig {
    fn default() -> Self {
        Self {
            enabled_on_start: false,
            strategy: None,
            custom_args: None,
            auto_strategy: true,
            game_filter: GameFilter::Off,
            ipset_mode: IpsetMode::Basic,
            hostlist_extra: Vec::new(),
            hostlist_exclude: Vec::new(),
            ai_bypass: true,
            ai_hosts: false,
            block_quic: false,
            youtube_ws: "ws-disorder".to_string(),
            best_by_network: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum GameFilter {
    #[default]
    Off,
    Tcp,
    Udp,
    Both,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum IpsetMode {
    #[default]
    Basic,
    Full,
    All,
    Any,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TgConfig {
    pub enabled_on_start: bool,
    /// Автоматически подбирать режим работы («Экономный» / «Оптимальный» / «Быстрый»).
    #[serde(default = "default_true")]
    pub auto_mode: bool,
    pub host: String,
    pub port: u16,
    pub secret: String,
    pub worker_domain: Option<String>,
    pub use_cfproxy: bool,
    pub use_h2: bool,
    /// Размер буфера одного соединения, КБ.
    pub buffer_kb: u32,
    /// Сколько WebSocket-соединений держать в пуле.
    pub pool_size: u32,
    /// Отключить TLS-обёртку (только для отладки).
    pub no_secure: bool,
    /// Принудительно использовать тестовые DC Telegram.
    pub force_test_dc: bool,
}

impl Default for TgConfig {
    fn default() -> Self {
        Self {
            enabled_on_start: false,
            auto_mode: true,
            host: "127.0.0.1".into(),
            port: 1443,
            secret: random_hex(16),
            worker_domain: None,
            use_cfproxy: true,
            use_h2: true,
            // Как у проверенного TgWsProxy (Flowseal): просторные буферы и пул.
            buffer_kb: 256,
            pool_size: 4,
            no_secure: false,
            force_test_dc: false,
        }
    }
}

impl TgConfig {
    pub fn link(&self) -> String {
        format!(
            "tg://proxy?server={}&port={}&secret=dd{}",
            self.host, self.port, self.secret
        )
    }

    pub fn mode_name(&self) -> &'static str {
        match (self.buffer_kb, self.pool_size) {
            (0..=96, 1..=2) => "Экономный",
            (97..=192, 1..=3) => "Оптимальный",
            _ if self.buffer_kb >= 193 || self.pool_size >= 4 => "Быстрый",
            _ => "Оптимальный",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoConfig {
    pub enabled: bool,
    /// Интервал проверок в секундах; `0` - автоматический адаптивный режим.
    pub interval_secs: u64,
    pub prefer_zapret: bool,
    pub escalate_to_vpn: bool,
    pub learn_domains: bool,
    /// Умная авто-чистка списков (Auto сам удаляет разовые неиспользуемые домены).
    #[serde(default = "default_true")]
    pub auto_cleanup: bool,
    /// Фиксированная авто-чистка неиспользуемых списков (дней; 0 - никогда при выкл auto_cleanup).
    pub cleanup_days: u32,
    pub game_mode: GameModeConfig,
    pub last_network: Option<String>,
}

impl Default for AutoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: 0,
            prefer_zapret: true,
            escalate_to_vpn: true,
            learn_domains: true,
            auto_cleanup: true,
            cleanup_days: 0,
            game_mode: GameModeConfig::default(),
            last_network: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GameModeConfig {
    pub enabled: bool,
    pub pause_probes: bool,
    pub detect_fullscreen: bool,
    pub processes: Vec<String>,
    pub relax_dpi: bool,
    /// Отключать VPN (TUN) во время игры - оставлять только Zapret.
    pub pause_vpn_in_game: bool,
}

impl Default for GameModeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            pause_probes: true,
            detect_fullscreen: true,
            processes: vec![
                "cs2.exe".into(),
                "csgo.exe".into(),
                "dota2.exe".into(),
                "valorant.exe".into(),
                "RiotClientServices.exe".into(),
                "GTA5.exe".into(),
                "RDR2.exe".into(),
                "fortnite.exe".into(),
                "FortniteClient-Win64-Shipping.exe".into(),
                "FortniteClient-Win64-Shipping_EAC_EOS.exe".into(),
                "Warzone.exe".into(),
                "tslgame.exe".into(),
                "r5apex.exe".into(),
                "Minecraft.exe".into(),
                "javaw.exe".into(),
            ],
            relax_dpi: false,
            pause_vpn_in_game: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ComponentsConfig {
    pub zapret_path: Option<String>,
    pub singbox_path: Option<String>,
    pub tgws_path: Option<String>,
    pub auto_update: bool,
    pub last_check: Option<String>,
}

impl Default for ComponentsConfig {
    fn default() -> Self {
        Self {
            zapret_path: None,
            singbox_path: None,
            tgws_path: None,
            auto_update: false,
            last_check: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub raw_link: String,
    pub subscription_id: Option<String>,
    pub added_at: String,
}

impl Default for ServerEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            protocol: String::new(),
            host: String::new(),
            port: 0,
            raw_link: String::new(),
            subscription_id: None,
            added_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Subscription {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub updated_at: Option<String>,
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire_unix: i64,
    pub last_error: Option<String>,
}

impl Default for Subscription {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            url: String::new(),
            enabled: true,
            updated_at: None,
            upload: 0,
            download: 0,
            total: 0,
            expire_unix: 0,
            last_error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_errors_preserve_file_and_hide_values() {
        let paths = Paths::from_root(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
        paths.ensure().unwrap();
        for text in ["", "[tg]\nsecret = 'test-secret", "version = 99999"] {
            std::fs::write(&paths.config, text).unwrap();
            let err = AppConfig::load_or_create(&paths).unwrap_err();
            assert!(!format!("{err:#}").contains("test-secret"));
            assert_eq!(std::fs::read_to_string(&paths.config).unwrap(), text);
        }
        std::fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn roundtrip_config() {
        let cfg = AppConfig::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.version, CONFIG_VERSION);
        assert!(back.auto.enabled);
        assert!(back.ui.always_admin);
        assert_eq!(back.tg.secret.len(), 32);
    }

    #[test]
    fn partial_config_uses_defaults() {
        let cfg: AppConfig = toml::from_str("[auto]\nenabled = false\n").unwrap();
        assert!(!cfg.auto.enabled);
        assert_eq!(cfg.vpn.local_port, 2080);
    }
}
