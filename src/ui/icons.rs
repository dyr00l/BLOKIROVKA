//! Кодовые точки иконок.
//!
//! Основной шрифт — системный Segoe Fluent Icons (Windows 11) или Segoe MDL2
//! Assets (Windows 10): он выглядит родным для системы. Если системного
//! шрифта нет, используется встроенное подмножество Material Symbols Rounded
//! (`assets/fonts/icons.ttf`, Apache 2.0) — кодовые точки ниже.

use std::sync::atomic::{AtomicBool, Ordering};

static SEOE: AtomicBool = AtomicBool::new(true);

/// Какой набор кодовых точек сейчас активен.
pub fn set_segoe(value: bool) {
    SEOE.store(value, Ordering::Relaxed);
}

pub fn is_segoe() -> bool {
    SEOE.load(Ordering::Relaxed)
}

pub const HOME: char = '\u{e9b2}';
pub const LIST_ALT: char = '\u{e0ee}';
pub const LIST: char = '\u{e896}';
pub const VPN_KEY: char = '\u{e0da}';
pub const BOLT: char = '\u{ea0b}';
pub const SEND: char = '\u{e163}';
pub const SETTINGS: char = '\u{e8b8}';
pub const GRID_VIEW: char = '\u{e9b0}';
pub const PUBLIC: char = '\u{e80b}';
pub const DNS: char = '\u{e875}';
pub const SPEED: char = '\u{e9e4}';
pub const BUILD: char = '\u{f8cd}';
pub const SYNC: char = '\u{e627}';
pub const WIFI: char = '\u{e63e}';
pub const WIFI_OFF: char = '\u{e648}';
pub const CHECK_CIRCLE: char = '\u{f0be}';
pub const ERROR: char = '\u{f8b6}';
pub const WARNING: char = '\u{f083}';
pub const INFO: char = '\u{e88e}';
pub const EXPAND_MORE: char = '\u{e5cf}';
pub const CHEVRON_RIGHT: char = '\u{e5cc}';
pub const CHEVRON_LEFT: char = '\u{e5cb}';
pub const ADD: char = '\u{e145}';
pub const DELETE: char = '\u{e92e}';
pub const EDIT: char = '\u{f097}';
pub const REFRESH: char = '\u{e5d5}';
pub const POWER_SETTINGS_NEW: char = '\u{f8c7}';
pub const KEY: char = '\u{e73c}';
pub const CLOUD: char = '\u{f15c}';
pub const MEMORY: char = '\u{e322}';
pub const NETWORK_CHECK: char = '\u{e640}';
pub const MONITOR_HEART: char = '\u{eaa2}';
pub const TRAVEL_EXPLORE: char = '\u{e2db}';
pub const PSYCHOLOGY: char = '\u{ea4a}';
pub const AUTO_AWESOME: char = '\u{e65f}';
pub const SHIELD: char = '\u{e9e0}';
pub const LOCK: char = '\u{e899}';
pub const OPEN_IN_NEW: char = '\u{e89e}';
pub const CONTENT_COPY: char = '\u{e14d}';
pub const VISIBILITY: char = '\u{e8f4}';
pub const VISIBILITY_OFF: char = '\u{e8f5}';
pub const SEARCH: char = '\u{ef7a}';
pub const TUNE: char = '\u{e429}';
pub const RULE: char = '\u{f1c2}';
pub const TERMINAL: char = '\u{eb8e}';
pub const ARTICLE: char = '\u{ef42}';
pub const HISTORY: char = '\u{e8b3}';
pub const ARROW_BACK: char = '\u{e5c4}';
pub const ARROW_FORWARD: char = '\u{e5c8}';
pub const DOWNLOAD: char = '\u{f090}';
pub const UPLOAD: char = '\u{f09b}';
pub const LINK: char = '\u{e250}';
pub const LAN: char = '\u{eb2f}';
pub const SWAP_VERT: char = '\u{e8d5}';
pub const FILTER_ALT: char = '\u{ef4f}';
pub const PLAY_ARROW: char = '\u{e037}';
pub const STOP_CIRCLE: char = '\u{ef71}';
pub const RESTART_ALT: char = '\u{f053}';
pub const HELP: char = '\u{e8fd}';
pub const VERIFIED: char = '\u{ef76}';
pub const LOCATION_ON: char = '\u{f1db}';
pub const ROCKET_LAUNCH: char = '\u{eb9b}';
pub const LANGUAGE: char = '\u{ea07}';
pub const DEVICES: char = '\u{e326}';
pub const DATA_USAGE: char = '\u{eff2}';
pub const TIMER: char = '\u{e425}';
pub const SECURITY: char = '\u{e32a}';
pub const BUG_REPORT: char = '\u{e868}';
pub const CONSTRUCTION: char = '\u{ea3c}';
pub const HEALING: char = '\u{e3f3}';
pub const SMART_TOY: char = '\u{f06c}';
pub const WORKSPACE_PREMIUM: char = '\u{e7af}';
pub const FOLDER: char = '\u{e2c7}';
pub const DESCRIPTION: char = '\u{e873}';
pub const CLOSE: char = '\u{e5cd}';
pub const MINIMIZE: char = '\u{e931}';
pub const MAXIMIZE: char = '\u{e930}';
pub const BLOCK: char = '\u{f08c}';
pub const PERSON: char = '\u{f0d3}';
pub const NOTIFICATIONS: char = '\u{e7f5}';
pub const SCHEDULE: char = '\u{efd6}';
pub const CLOUD_DOWNLOAD: char = '\u{e2c0}';
pub const CLOUD_OFF: char = '\u{e2c1}';
pub const INSTALL_DESKTOP: char = '\u{eb71}';
pub const ADMIN_PANEL_SETTINGS: char = '\u{ef3d}';
pub const MANAGE_ACCOUNTS: char = '\u{f02e}';
pub const DASHBOARD: char = '\u{e871}';
pub const INSIGHTS: char = '\u{f092}';
pub const MONITORING: char = '\u{f190}';
pub const RADIO_CHECKED: char = '\u{e837}';
pub const RADIO_UNCHECKED: char = '\u{e836}';
pub const CHECK: char = '\u{e668}';
pub const SHARE: char = '\u{e80d}';
pub const CONTENT_PASTE: char = '\u{e14f}';
pub const FILTER_NONE: char = '\u{e3e0}';
pub const CROP_SQUARE: char = '\u{e3c6}';
pub const MORE_VERT: char = '\u{e5d4}';
pub const EXPAND_LESS: char = '\u{e5ce}';
pub const ADD_CIRCLE: char = '\u{e990}';
