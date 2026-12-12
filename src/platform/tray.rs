//! Трей: иконка, контекстное меню, события.
//! Живёт в отдельном потоке со своим циклом сообщений Windows, поэтому
//! продолжает работать, когда окно приложения скрыто.

use std::time::Duration;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrayState {
    pub auto: bool,
    pub vpn: bool,
    pub dpi: bool,
    pub tg: bool,
    /// 0 - ok, 1 - degraded, 2 - error
    pub health: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    ToggleAuto,
    ToggleVpn,
    ToggleDpi,
    ToggleTg,
    Diagnostics,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    auto: CheckMenuItem,
    vpn: CheckMenuItem,
    dpi: CheckMenuItem,
    tg: CheckMenuItem,
    quit: MenuItem,
    state: TrayState,
    last_tooltip: String,
    light: bool,
    en: bool,
}

impl Tray {
    pub fn new(state: TrayState) -> anyhow::Result<Self> {
        let light = crate::theme::is_light();
        let en = crate::i18n::is_en();
        crate::platform::winapi::apply_tray_menu_theme(light);
        let menu = Menu::new();
        let vpn = CheckMenuItem::with_id("vpn", "VPN", !state.auto, state.vpn, None);
        let dpi = CheckMenuItem::with_id("dpi", crate::i18n::tr("Zapret (обход DPI)"), !state.auto, state.dpi, None);
        let tg = CheckMenuItem::with_id("tg", "TgWsProxy", !state.auto, state.tg, None);
        let sep1 = PredefinedMenuItem::separator();
        let auto = CheckMenuItem::with_id("auto", crate::i18n::tr("Авто"), true, state.auto, None);
        let sep2 = PredefinedMenuItem::separator();
        let quit = MenuItem::with_id("quit", crate::i18n::tr("Закрыть BLOKIROVKA"), true, None);

        menu.append_items(&[
            &vpn,
            &dpi,
            &tg,
            &sep1,
            &auto,
            &sep2,
            &quit,
        ])?;

        let icon = TrayIconBuilder::new()
            .with_id("main")
            .with_icon(crate::platform::icon::tray_icon(32, status_color(&state)))
            .with_tooltip(tooltip(&state))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        Ok(Self {
            icon,
            auto,
            vpn,
            dpi,
            tg,
            quit,
            state,
            last_tooltip: tooltip(&state),
            light,
            en,
        })
    }

    pub fn sync(&mut self, state: TrayState) {
        let light = crate::theme::is_light();
        let en = crate::i18n::is_en();
        if en != self.en {
            self.en = en;
            self.dpi.set_text(crate::i18n::tr("Zapret (обход DPI)"));
            self.auto.set_text(crate::i18n::tr("Авто"));
            self.quit.set_text(crate::i18n::tr("Закрыть BLOKIROVKA"));
            let tip = tooltip(&state);
            let _ = self.icon.set_tooltip(Some(&tip));
            self.last_tooltip = tip;
        }
        if light != self.light {
            self.light = light;
            crate::platform::winapi::apply_tray_menu_theme(light);
            let _ = self
                .icon
                .set_icon(Some(crate::platform::icon::tray_icon(32, status_color(&state))));
        }
        if state == self.state {
            return;
        }
        if state.auto != self.state.auto {
            self.auto.set_checked(state.auto);
            self.vpn.set_enabled(!state.auto);
            self.dpi.set_enabled(!state.auto);
            self.tg.set_enabled(!state.auto);
        }
        if state.vpn != self.state.vpn {
            self.vpn.set_checked(state.vpn);
        }
        if state.dpi != self.state.dpi {
            self.dpi.set_checked(state.dpi);
        }
        if state.tg != self.state.tg {
            self.tg.set_checked(state.tg);
        }
        let _ = self
            .icon
            .set_icon(Some(crate::platform::icon::tray_icon(32, status_color(&state))));
        let tip = tooltip(&state);
        if tip != self.last_tooltip {
            let _ = self.icon.set_tooltip(Some(&tip));
            self.last_tooltip = tip;
        }
        self.state = state;
    }

    /// Забирает накопленные события трея.
    pub fn poll(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            let action = match ev.id.0.as_str() {
                "open" => Some(TrayAction::Show),
                "auto" => Some(TrayAction::ToggleAuto),
                "vpn" => Some(TrayAction::ToggleVpn),
                "dpi" => Some(TrayAction::ToggleDpi),
                "tg" => Some(TrayAction::ToggleTg),
                "diag" => Some(TrayAction::Diagnostics),
                "quit" => Some(TrayAction::Quit),
                _ => None,
            };
            if let Some(a) = action {
                out.push(a);
            }
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            match ev {
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                } => out.push(TrayAction::Show),
                _ => {}
            }
        }
        out
    }
}

/// Запускает отдельный поток трея: свой цикл сообщений Windows, синхронизация
/// состояния и обработка действий не зависят от цикла отрисовки окна.
pub fn spawn<S, F>(initial: TrayState, state: S, on_action: F)
where
    S: Fn() -> TrayState + Send + 'static,
    F: Fn(TrayAction) + Send + 'static,
{
    let result = std::thread::Builder::new()
        .name("blokirovka-tray".into())
        .spawn(move || {
            let mut tray = match Tray::new(initial) {
                Ok(tray) => tray,
                Err(err) => {
                    tracing::error!("трей не создан: {err:#}");
                    return;
                }
            };
            loop {
                crate::platform::winapi::pump_messages();
                for action in tray.poll() {
                    on_action(action);
                }
                tray.sync(state());
                std::thread::sleep(Duration::from_millis(120));
            }
        });
    if let Err(err) = result {
        tracing::error!("поток трея не запущен: {err}");
    }
}

fn status_color(s: &TrayState) -> Option<[u8; 3]> {
    // Сначала - реальная ошибка сети или падение подсистемы,
    // потом режим: Auto (синий), ручной (зелёный), выключено (серый).
    if s.health >= 2 {
        return Some([255, 107, 107]);
    }
    if s.auto {
        return Some([0x4C, 0x9A, 0xE0]);
    }
    if s.vpn || s.dpi || s.tg {
        return Some([71, 224, 160]);
    }
    Some([0x8E, 0x8E, 0x97])
}

fn tooltip(s: &TrayState) -> String {
    let auto_lbl = if crate::i18n::is_en() { "Auto" } else { "Авто" };
    format!(
        "BLOKIROVKA · {} {} · VPN {} · DPI {} · TG {}",
        auto_lbl,
        onoff(s.auto),
        onoff(s.vpn),
        onoff(s.dpi),
        onoff(s.tg)
    )
}

fn onoff(v: bool) -> &'static str {
    if crate::i18n::is_en() {
        if v { "on" } else { "off" }
    } else if v {
        "вкл"
    } else {
        "выкл"
    }
}
