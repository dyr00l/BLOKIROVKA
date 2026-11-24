//! Экраны и виджеты интерфейса.

pub mod home;
pub mod logs;
pub mod services;
pub mod settings;
pub mod subs;
pub mod vpn;
pub mod widgets;

use std::time::Instant;

use crate::core::config::{AppConfig, Paths};
use crate::core::runtime::{Command, Handle, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Vpn,
    Subscriptions,
    Services,
    Settings,
    Logs,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Home => "Обзор",
            Screen::Vpn => "VPN",
            Screen::Subscriptions => "Подписки",
            Screen::Services => "Сервисы",
            Screen::Settings => "Настройки",
            Screen::Logs => "Журнал",
        }
    }

    pub const ALL: [Screen; 6] = [
        Screen::Home,
        Screen::Vpn,
        Screen::Subscriptions,
        Screen::Services,
        Screen::Settings,
        Screen::Logs,
    ];
}

#[derive(Default)]
pub struct Inputs {
    pub server_link: String,
    pub sub_url: String,
    pub settings: Option<settings::SettingsDraft>,
    pub errors_only: bool,
    pub autoscroll: bool,
    pub confirm_delete_sub: Option<String>,
    pub confirm_delete_server: Option<String>,
    pub settings_error: Option<String>,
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
        *self.toast = Some((text.into(), Instant::now()));
    }

    pub fn go(&mut self, screen: Screen) {
        *self.nav = screen;
    }
}
