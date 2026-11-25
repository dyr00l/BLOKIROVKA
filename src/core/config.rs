//! Модель настроек, пути, загрузка/сохранение, миграции.

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::util::{atomic_write, random_hex};

pub const CONFIG_VERSION: u32 = 1;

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
        if paths.config.exists() {
            let text = std::fs::read_to_string(&paths.config)
                .with_context(|| format!("чтение {}", paths.config.display()))?;
            // Блокнот и PowerShell сохраняют UTF-8 с BOM — TOML его не ждёт.
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let mut cfg: Self = toml::from_str(text).unwrap_or_else(|err| {
                tracing::warn!("конфиг повреждён, беру значения по умолчанию: {err}");
                Self::default()
            });
            cfg.migrate();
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

    fn migrate(&mut self) {
        if self.version < CONFIG_VERSION {
            self.version = CONFIG_VERSION;
        }
        if self.tg.secret.len() != 32 || !self.tg.secret.chars().all(|c| c.is_ascii_hexdigit()) {
            self.tg.secret = random_hex(16);
        }
        for s in &mut self.servers {
            if s.id.is_empty() {
                s.id = uuid::Uuid::new_v4().to_string();
            }
        }
    }
}

/// Визуальный стиль интерфейса. Тёмная и светлая сторона каждой темы
/// по-прежнему следует системной настройке Windows.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeStyle {
    /// Текущая спокойная тема приложения.
    #[default]
    Standard,
    /// Windows 11 / Microsoft Store: нейтральные поверхности, синий акцент.
    Fluent,
    /// Material 3: фиолетовый акцент, мягкие поверхности.
    Material,
    /// Apple HIG: графитовые поверхности, системный синий.
    Apple,
}

impl ThemeStyle {
    pub const ALL: [ThemeStyle; 4] = [
        ThemeStyle::Standard,
        ThemeStyle::Fluent,
        ThemeStyle::Material,
        ThemeStyle::Apple,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeStyle::Standard => "Стандартная",
            ThemeStyle::Fluent => "Fluent",
            ThemeStyle::Material => "Material",
            ThemeStyle::Apple => "Apple",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            ThemeStyle::Standard => "как сейчас: нейтрально и тихо",
            ThemeStyle::Fluent => "как в Microsoft Store",
            ThemeStyle::Material => "как в Android: Material",
            ThemeStyle::Apple => "как в macOS: HIG",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub language: Language,
    /// Стиль оформления; светлая/тёмная сторона — из системы.
    pub theme: ThemeStyle,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub show_advanced: bool,
    pub confirm_quit: bool,
    /// Запускать с правами администратора без запроса UAC (задача Планировщика).
    pub always_admin: bool,
    /// Размер и состояние окна, чтобы при следующем запуске всё было как было.
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
    /// Левая панель свёрнута до иконок.
    pub nav_collapsed: bool,
    /// Ширина левой панели в пикселях: тянется за правый край.
    pub nav_width: f32,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: Language::Ru,
            theme: ThemeStyle::Standard,
            start_minimized: false,
            close_to_tray: true,
            autostart: true,
            show_advanced: false,
            confirm_quit: false,
            always_admin: true,
            window_width: 1100.0,
            window_height: 780.0,
            window_maximized: false,
            nav_collapsed: false,
            nav_width: 220.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Ru,
    En,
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
    /// Домены, которые Auto отправил в VPN (split-tunnel).
    pub split_domains: Vec<String>,
    pub full_tunnel: bool,
    /// Использовать TUN (иначе только локальный прокси).
    pub use_tun: bool,
    /// Своё ядро на Rust для режима «только прокси»: VLESS, Trojan, Shadowsocks.
    pub native_core: bool,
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
            split_domains: Vec::new(),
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
    /// Обход ИИ-сервисов через Zapret (домены группы AI в hostlist).
    pub ai_bypass: bool,
    /// Закреплять IP ИИ-сервисов в системном hosts (как RUnlock).
    pub ai_hosts: bool,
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
            ai_bypass: true,
            ai_hosts: false,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TgConfig {
    pub enabled_on_start: bool,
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
            host: "127.0.0.1".into(),
            port: 1443,
            secret: random_hex(16),
            worker_domain: None,
            use_cfproxy: true,
            use_h2: true,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoConfig {
    pub enabled: bool,
    pub interval_secs: u64,
    pub prefer_zapret: bool,
    pub escalate_to_vpn: bool,
    pub learn_domains: bool,
    pub game_mode: GameModeConfig,
    pub last_network: Option<String>,
}

impl Default for AutoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: 30,
            prefer_zapret: true,
            escalate_to_vpn: true,
            learn_domains: true,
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
                "Warzone.exe".into(),
                "tslgame.exe".into(),
                "r5apex.exe".into(),
                "Minecraft.exe".into(),
                "javaw.exe".into(),
            ],
            relax_dpi: true,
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
