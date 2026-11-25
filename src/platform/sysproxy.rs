//! Системный прокси Windows (WinINET).
//!
//! Без прав администратора у BLOKIROVKA нет TUN: VPN живёт как локальный
//! mixed-прокси на `127.0.0.1:<порт>`. Пока системный прокси не выставлен,
//! браузер про него не знает — и «включённый VPN» не влияет ни на что.
//!
//! Поэтому при запуске VPN в режиме прокси мы прописываем WinINET
//! `ProxyServer`/`ProxyEnable`, а при остановке возвращаем прежние значения.
//! Прежние значения кладём в `HKCU\Software\BLOKIROVKA\proxy`, чтобы после
//! падения приложения прокси можно было вернуть (иначе весь интернет умрёт:
//! браузер будет ходить в мёртвый порт).

use std::ffi::c_void;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Networking::WinInet::{
    INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegQueryValueExW, RegSetValueExW,
};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const STATE_KEY: &str = r"Software\BLOKIROVKA\proxy";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_key(path: &str, write: bool) -> Option<HKEY> {
    let mut key: HKEY = std::ptr::null_mut();
    let mut disposition = 0u32;
    let access = if write {
        KEY_SET_VALUE | KEY_QUERY_VALUE
    } else {
        KEY_QUERY_VALUE
    };
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(path).as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            access,
            std::ptr::null(),
            &mut key,
            &mut disposition,
        )
    };
    (rc == ERROR_SUCCESS).then_some(key)
}

fn get_dword(path: &str, name: &str) -> Option<u32> {
    let key = open_key(path, false)?;
    let name = wide(name);
    let mut kind = 0u32;
    let mut data = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            &mut data as *mut u32 as *mut u8,
            &mut len,
        )
    };
    unsafe { RegCloseKey(key) };
    (rc == ERROR_SUCCESS && kind == REG_DWORD).then_some(data)
}

fn get_string(path: &str, name: &str) -> Option<String> {
    let key = open_key(path, false)?;
    let name = wide(name);
    let mut kind = 0u32;
    let mut len = 0u32;
    let rc = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut len,
        )
    };
    if rc != ERROR_SUCCESS || len == 0 {
        unsafe { RegCloseKey(key) };
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    let rc = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    unsafe { RegCloseKey(key) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let units: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn set_dword(path: &str, name: &str, value: u32) -> bool {
    let Some(key) = open_key(path, true) else {
        return false;
    };
    let rc = unsafe {
        RegSetValueExW(
            key,
            wide(name).as_ptr(),
            0,
            REG_DWORD,
            &value as *const u32 as *const u8,
            std::mem::size_of::<u32>() as u32,
        )
    };
    unsafe { RegCloseKey(key) };
    rc == ERROR_SUCCESS
}

fn set_string(path: &str, name: &str, value: &str) -> bool {
    let Some(key) = open_key(path, true) else {
        return false;
    };
    let data = wide(value);
    let bytes = data.len() * std::mem::size_of::<u16>();
    let rc = unsafe {
        RegSetValueExW(
            key,
            wide(name).as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            bytes as u32,
        )
    };
    unsafe { RegCloseKey(key) };
    rc == ERROR_SUCCESS
}

/// Сообщаем WinINET, что настройки изменились: без этого уже открытые
/// приложения продолжат ходить по старым правилам.
fn notify() {
    unsafe {
        InternetSetOptionW(
            std::ptr::null_mut::<c_void>(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            std::ptr::null::<c_void>(),
            0,
        );
        InternetSetOptionW(
            std::ptr::null_mut::<c_void>(),
            INTERNET_OPTION_REFRESH,
            std::ptr::null::<c_void>(),
            0,
        );
    }
}

fn looks_like_ours(server: &str, port: u16) -> bool {
    server
        .split(';')
        .any(|part| part.ends_with(&format!(":127.0.0.1:{port}")))
        || server.trim() == format!("127.0.0.1:{port}")
}

/// Включает системный прокси на локальный порт VPN.
pub fn apply(port: u16) -> Result<(), String> {
    // Запоминаем прежние настройки только один раз: повторный apply не должен
    // затереть резервную копию нашим же прокси.
    let ours = get_dword(STATE_KEY, "active").unwrap_or(0) == 1;
    if !ours {
        let prev_enable = get_dword(KEY, "ProxyEnable").unwrap_or(0);
        let prev_server = get_string(KEY, "ProxyServer").unwrap_or_default();
        let prev_override = get_string(KEY, "ProxyOverride").unwrap_or_default();
        set_dword(STATE_KEY, "prev_enable", prev_enable);
        set_string(STATE_KEY, "prev_server", &prev_server);
        set_string(STATE_KEY, "prev_override", &prev_override);
        set_dword(STATE_KEY, "active", 1);
    }
    let server = format!("http=127.0.0.1:{port};https=127.0.0.1:{port}");
    let bypass = "<local>;localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;\
                    172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;\
                    172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*";
    let ok = set_string(KEY, "ProxyServer", &server)
        && set_string(KEY, "ProxyOverride", bypass)
        && set_dword(KEY, "ProxyEnable", 1);
    if !ok {
        return Err("не удалось записать настройки прокси в реестр".into());
    }
    notify();
    Ok(())
}

/// Возвращает прежние настройки прокси. Безопасно вызывать всегда.
pub fn clear() {
    let ours = get_dword(STATE_KEY, "active").unwrap_or(0) == 1;
    if !ours {
        // Приложения прошлых версий и падения: если прокси указывает на наш
        // локальный порт, но VPN не запущен, выключаем его в любом случае.
        let server = get_string(KEY, "ProxyServer").unwrap_or_default();
        if is_local_port(&server) && get_dword(KEY, "ProxyEnable").unwrap_or(0) == 1 {
            set_dword(KEY, "ProxyEnable", 0);
            notify();
        }
        return;
    }
    let enable = get_dword(STATE_KEY, "prev_enable").unwrap_or(0);
    let server = get_string(STATE_KEY, "prev_server").unwrap_or_default();
    let bypass = get_string(STATE_KEY, "prev_override").unwrap_or_default();
    set_string(KEY, "ProxyServer", &server);
    set_string(KEY, "ProxyOverride", &bypass);
    set_dword(KEY, "ProxyEnable", enable);
    set_dword(STATE_KEY, "active", 0);
    notify();
}

/// Указывает ли сохранённый прокси на локальный порт (наш случай).
fn is_local_port(server: &str) -> bool {
    let lower = server.to_ascii_lowercase();
    ["127.0.0.1:", "localhost:"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// Прокси нашего локального порта сейчас включён?
pub fn active_port() -> Option<u16> {
    if get_dword(KEY, "ProxyEnable").unwrap_or(0) != 1 {
        return None;
    }
    let server = get_string(KEY, "ProxyServer")?;
    let lower = server.to_ascii_lowercase();
    let pos = lower.find("127.0.0.1:")? + "127.0.0.1:".len();
    let port: String = lower[pos..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    port.parse().ok()
}

