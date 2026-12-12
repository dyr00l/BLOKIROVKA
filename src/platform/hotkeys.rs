//! Глобальные горячие клавиши Windows (`RegisterHotKey` / `WM_HOTKEY`).
//! Работают в собственном фоновом потоке, поэтому срабатывают даже тогда,
//! когда окно приложения свёрнуто в трей или находится не в фокусе.

use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY,
};

use crate::core::config::{HotkeyBind, HotkeysConfig};

const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;
const MOD_NOREPEAT: u32 = 0x4000;

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(hWnd: *mut std::ffi::c_void, id: i32, fsModifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hWnd: *mut std::ffi::c_void, id: i32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleWindow,
    ToggleAuto,
    ToggleVpn,
    ToggleDpi,
    ToggleTg,
    FixInternet,
}

#[derive(Clone)]
pub struct HotkeysHandle {
    tx: Sender<HotkeysConfig>,
}

impl HotkeysHandle {
    pub fn update(&self, cfg: &HotkeysConfig) {
        let _ = self.tx.send(cfg.clone());
    }
}

pub fn spawn<F>(initial: HotkeysConfig, on_action: F) -> HotkeysHandle
where
    F: Fn(HotkeyAction) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<HotkeysConfig>();
    let _ = std::thread::Builder::new()
        .name("blokirovka-hotkeys".into())
        .spawn(move || {
            let mut active_ids: Vec<i32> = Vec::new();
            register_all(&initial, &mut active_ids);

            let mut msg: MSG = unsafe { std::mem::zeroed() };
            loop {
                while let Ok(next) = rx.try_recv() {
                    unregister_all(&mut active_ids);
                    register_all(&next, &mut active_ids);
                }

                unsafe {
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.message == WM_HOTKEY {
                            if let Some(action) = action_from_id(msg.wParam as i32) {
                                on_action(action);
                            }
                        }
                    }
                }

                std::thread::sleep(Duration::from_millis(45));
            }
        });
    HotkeysHandle { tx }
}

fn action_from_id(id: i32) -> Option<HotkeyAction> {
    match id {
        1 => Some(HotkeyAction::ToggleWindow),
        2 => Some(HotkeyAction::ToggleAuto),
        3 => Some(HotkeyAction::ToggleVpn),
        4 => Some(HotkeyAction::ToggleDpi),
        5 => Some(HotkeyAction::ToggleTg),
        6 => Some(HotkeyAction::FixInternet),
        _ => None,
    }
}

fn unregister_all(active_ids: &mut Vec<i32>) {
    for id in active_ids.drain(..) {
        unsafe {
            UnregisterHotKey(std::ptr::null_mut(), id);
        }
    }
}

fn register_all(cfg: &HotkeysConfig, active_ids: &mut Vec<i32>) {
    let slots: [(i32, Option<&HotkeyBind>); 6] = [
        (1, cfg.toggle_window.as_ref()),
        (2, cfg.toggle_auto.as_ref()),
        (3, cfg.toggle_vpn.as_ref()),
        (4, cfg.toggle_dpi.as_ref()),
        (5, cfg.toggle_tg.as_ref()),
        (6, cfg.fix_internet.as_ref()),
    ];
    for (id, bind) in slots {
        let Some(b) = bind else { continue };
        if b.vk == 0 {
            continue;
        }
        let mut mods = MOD_NOREPEAT;
        if b.ctrl {
            mods |= MOD_CONTROL;
        }
        if b.alt {
            mods |= MOD_ALT;
        }
        if b.shift {
            mods |= MOD_SHIFT;
        }
        if b.win {
            mods |= MOD_WIN;
        }
        let ok = unsafe { RegisterHotKey(std::ptr::null_mut(), id, mods, b.vk) };
        if ok != 0 {
            active_ids.push(id);
        } else {
            tracing::warn!("не удалось зарегистрировать горячую клавишу {}: {:?}", id, b.key_name);
        }
    }
}
