//! Экраны и виджеты интерфейса.

pub mod home;
pub mod icons;
pub mod logs;
pub mod services;
pub mod settings;
pub mod tgws;
pub mod vpn;
pub mod widgets;
pub mod zapret;

use std::time::Instant;

use crate::core::config::{AppConfig, Paths};
use crate::core::runtime::{Command, Handle, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Vpn,
    Zapret,
    Tgws,
    Services,
    Settings,
    Logs,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Home => "Обзор",
            Screen::Vpn => "VPN",
            Screen::Zapret => "Zapret",
            Screen::Tgws => "TgWsProxy",
            Screen::Services => "Сервисы",
            Screen::Settings => "Настройки",
            Screen::Logs => "Журнал",
        }
    }

    pub fn icon(self) -> widgets::Icon {
        match self {
            Screen::Home => widgets::Icon::Compass,
            Screen::Vpn => widgets::Icon::Globe,
            Screen::Zapret => widgets::Icon::Shield,
            Screen::Tgws => widgets::Icon::Link,
            Screen::Services => widgets::Icon::Grid,
            Screen::Settings => widgets::Icon::Gear,
            Screen::Logs => widgets::Icon::List,
        }
    }

    pub const ALL: [Screen; 4] = [
        Screen::Home,
        Screen::Vpn,
        Screen::Zapret,
        Screen::Tgws,
    ];

    /// Разбор `--page` для отладочного запуска: сразу открыть нужный экран.
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "home" | "обзор" => Some(Self::Home),
            "vpn" => Some(Self::Vpn),
            "zapret" | "dpi" => Some(Self::Zapret),
            "tg" | "tgws" | "tgwsproxy" => Some(Self::Tgws),
            "services" | "сервисы" => Some(Self::Services),
            "settings" | "настройки" => Some(Self::Settings),
            "logs" | "журнал" => Some(Self::Logs),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Inputs {
    pub server_link: String,
    pub sub_url: String,
    pub vpn_domain: String,
    pub vpn_domain_search: String,
    pub vpn_expanded_cats: std::collections::BTreeSet<String>,
    pub vpn_ip: String,
    pub vpn_process: String,
    pub vpn_bypass_process: String,
    pub vpn_tab: usize,
    /// Какая подписка раскрыта: id или `None`.
    pub vpn_expanded: Option<String>,
    /// Карточка добавления подписки открыта кнопкой «+».
    pub vpn_add_open: bool,
    /// Раскрыта подсказка «Подробнее» в карточке добавления.
    pub vpn_help_open: bool,
    /// Раскрыто поле для отдельного ключа (vmess/trojan/ss).
    pub vpn_link_open: bool,
    /// Вкладка Zapret: 0 - обход, 1 - домены.
    pub zapret_tab: usize,
    /// Вкладка TgWsProxy: 0 - подключение, 1 - настройка.
    pub tg_tab: usize,
    pub zapret_domain: String,
    pub zapret_domain_search: String,
    pub zapret_show_all_profiles: bool,
    pub vpn_show_all_servers: bool,
    pub zapret_expanded_cats: std::collections::BTreeSet<String>,
    /// Вкладка настроек: 0 - параметры, 1 - горячие клавиши, 2 - журнал.
    pub settings_tab: usize,
    pub hotkey_capture: Option<usize>,
    pub errors_only: bool,
    /// В журнале показывать только решения Auto.
    pub auto_only: bool,
    pub logs_verbose: bool,
    pub autoscroll: bool,
    pub confirm_delete_sub: Option<String>,
    pub confirm_delete_server: Option<String>,
    pub vpn_sub_menu: Option<String>,
    pub vpn_last_auto_ping: Option<Instant>,
    pub vpn_advanced_open: bool,
    pub tg_advanced_open: bool,
    pub tg_picker_open: bool,
    pub tg_clients: Vec<(String, String)>,
    pub settings_advanced_open: bool,
    pub zapret_auto_domains_open: bool,
    pub dpi_sync_hold_until: Option<Instant>,
    pub vpn_sync_hold_until: Option<Instant>,
    pub auto_spin_until: Option<Instant>,
}

impl Inputs {
    pub fn new() -> Self {
        Self {
            autoscroll: true,
            ..Default::default()
        }
    }
}

pub struct UiCtx<'a> {
    pub snap: &'a Snapshot,
    pub cfg: &'a mut AppConfig,
    pub handle: &'a Handle,
    pub inputs: &'a mut Inputs,
    pub paths: &'a Paths,
    pub nav: &'a mut Screen,
    pub toast: &'a mut Option<(String, Instant)>,
}

impl UiCtx<'_> {
    pub fn send(&self, cmd: Command) {
        self.handle.send(cmd);
    }

    pub fn save(&self) {
        self.handle
            .send(Command::SaveConfig(Box::new(self.cfg.clone())));
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        let raw = text.into();
        let tr_text = crate::i18n::tr_dyn(&raw).into_owned();
        *self.toast = Some((tr_text, Instant::now()));
    }

    pub fn go(&mut self, screen: Screen) {
        *self.nav = screen;
    }
}
