//! Системный прокси Windows (WinINET).
//!
//! Без прав администратора у BLOKIROVKA нет TUN: VPN живёт как локальный
//! mixed-прокси на `127.0.0.1:<порт>`. Пока системный прокси не выставлен,
//! браузер про него не знает - и «включённый VPN» не влияет ни на что.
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
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD,
    REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW,
    RegDeleteValueW, RegQueryValueExW, RegSetValueExW,
};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const STATE_KEY: &str = r"Software\BLOKIROVKA\proxy";
const NRPT_ROOT: &str = r"SYSTEM\CurrentControlSet\Services\Dnscache\Parameters\DnsPolicyConfig";
const NRPT_KEY: &str =
    r"SYSTEM\CurrentControlSet\Services\Dnscache\Parameters\DnsPolicyConfig\BlokirovkaSplit";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_key_root(root: HKEY, path: &str, write: bool) -> Option<HKEY> {
    let mut key: HKEY = std::ptr::null_mut();
    let mut disposition = 0u32;
    let access = if write {
        KEY_SET_VALUE | KEY_QUERY_VALUE
    } else {
        KEY_QUERY_VALUE
    };
    let rc = unsafe {
        RegCreateKeyExW(
            root,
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

fn open_key(path: &str, write: bool) -> Option<HKEY> {
    open_key_root(HKEY_CURRENT_USER, path, write)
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

fn set_dword_root(root: HKEY, path: &str, name: &str, value: u32) -> bool {
    let Some(key) = open_key_root(root, path, true) else {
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

fn set_dword(path: &str, name: &str, value: u32) -> bool {
    set_dword_root(HKEY_CURRENT_USER, path, name, value)
}

fn set_string_root(root: HKEY, path: &str, name: &str, value: &str) -> bool {
    let Some(key) = open_key_root(root, path, true) else {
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

fn set_string(path: &str, name: &str, value: &str) -> bool {
    set_string_root(HKEY_CURRENT_USER, path, name, value)
}

fn set_multi_sz_root(root: HKEY, path: &str, name: &str, values: &[String]) -> bool {
    let Some(key) = open_key_root(root, path, true) else {
        return false;
    };
    let mut units: Vec<u16> = Vec::new();
    for v in values {
        if !v.is_empty() {
            units.extend(v.encode_utf16());
            units.push(0);
        }
    }
    units.push(0);
    let bytes = units.len() * std::mem::size_of::<u16>();
    let rc = unsafe {
        RegSetValueExW(
            key,
            wide(name).as_ptr(),
            0,
            REG_MULTI_SZ,
            units.as_ptr() as *const u8,
            bytes as u32,
        )
    };
    unsafe { RegCloseKey(key) };
    rc == ERROR_SUCCESS
}

fn delete_value(path: &str, name: &str) {
    if let Some(key) = open_key(path, true) {
        unsafe {
            RegDeleteValueW(key, wide(name).as_ptr());
            RegCloseKey(key);
        }
    }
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

fn backup_if_needed() {
    let ours = get_dword(STATE_KEY, "active").unwrap_or(0) == 1;
    if !ours {
        let mut prev_enable = get_dword(KEY, "ProxyEnable").unwrap_or(0);
        let mut prev_server = get_string(KEY, "ProxyServer").unwrap_or_default();
        let mut prev_override = get_string(KEY, "ProxyOverride").unwrap_or_default();
        let mut prev_autoconfig = get_string(KEY, "AutoConfigURL").unwrap_or_default();
        if is_local_port(&prev_server) {
            prev_enable = 0;
            prev_server.clear();
            prev_override.clear();
        }
        if is_local_port(&prev_autoconfig) {
            prev_autoconfig.clear();
        }
        set_dword(STATE_KEY, "prev_enable", prev_enable);
        set_string(STATE_KEY, "prev_server", &prev_server);
        set_string(STATE_KEY, "prev_override", &prev_override);
        set_string(STATE_KEY, "prev_autoconfig", &prev_autoconfig);
        set_dword(STATE_KEY, "active", 1);
    }
}

/// Включает системный прокси на локальный порт VPN.
pub fn apply(port: u16) -> Result<(), String> {
    backup_if_needed();
    delete_value(KEY, "AutoConfigURL");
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

/// Подключает локальный PAC-файл для точечного сплит-туннеля в браузерах
/// (не трогая системные игры и трафик за пределами split_domains).
pub fn apply_pac(pac_url: &str) -> Result<(), String> {
    backup_if_needed();
    let ok = set_dword(KEY, "ProxyEnable", 0) && set_string(KEY, "AutoConfigURL", pac_url);
    if !ok {
        return Err("не удалось записать AutoConfigURL в реестр".into());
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
        let mut changed = false;
        let server = get_string(KEY, "ProxyServer").unwrap_or_default();
        if is_local_port(&server) && get_dword(KEY, "ProxyEnable").unwrap_or(0) == 1 {
            set_dword(KEY, "ProxyEnable", 0);
            changed = true;
        }
        let pac = get_string(KEY, "AutoConfigURL").unwrap_or_default();
        if is_local_port(&pac) {
            delete_value(KEY, "AutoConfigURL");
            changed = true;
        }
        if changed {
            notify();
        }
        return;
    }
    let enable = get_dword(STATE_KEY, "prev_enable").unwrap_or(0);
    let server = get_string(STATE_KEY, "prev_server").unwrap_or_default();
    let bypass = get_string(STATE_KEY, "prev_override").unwrap_or_default();
    let autoconfig = get_string(STATE_KEY, "prev_autoconfig").unwrap_or_default();
    if server.trim().is_empty() {
        delete_value(KEY, "ProxyServer");
    } else {
        set_string(KEY, "ProxyServer", &server);
    }
    if bypass.trim().is_empty() {
        delete_value(KEY, "ProxyOverride");
    } else {
        set_string(KEY, "ProxyOverride", &bypass);
    }
    if autoconfig.trim().is_empty() {
        delete_value(KEY, "AutoConfigURL");
    } else {
        set_string(KEY, "AutoConfigURL", &autoconfig);
    }
    set_dword(KEY, "ProxyEnable", enable);
    set_dword(STATE_KEY, "active", 0);
    notify();
}

/// Записывает правило Windows NRPT для доменов раздельного VPN, чтобы
/// Windows Dnscache отправлял их строго на `dns_server` (`198.18.0.2`), минуя гонку SMHNR.
pub fn apply_split_dns(domains: &[String], dns_server: &str) -> bool {
    let names: Vec<String> = domains
        .iter()
        .filter_map(|d| {
            let clean = d.trim().trim_start_matches("*.").trim_start_matches('.');
            (!clean.is_empty()).then(|| format!(".{clean}"))
        })
        .collect();
    if names.is_empty() {
        clear_split_dns();
        return true;
    }
    set_dword_root(HKEY_LOCAL_MACHINE, NRPT_KEY, "Version", 2)
        && set_dword_root(HKEY_LOCAL_MACHINE, NRPT_KEY, "ConfigOptions", 0x8)
        && set_string_root(HKEY_LOCAL_MACHINE, NRPT_KEY, "IPSECCARestriction", "")
        && set_string_root(HKEY_LOCAL_MACHINE, NRPT_KEY, "GenericDNSServers", dns_server)
        && set_string_root(
            HKEY_LOCAL_MACHINE,
            NRPT_KEY,
            "DisplayName",
            "BLOKIROVKA Split DNS",
        )
        && set_string_root(
            HKEY_LOCAL_MACHINE,
            NRPT_KEY,
            "Comment",
            "BLOKIROVKA_SPLIT_NRPT",
        )
        && set_multi_sz_root(HKEY_LOCAL_MACHINE, NRPT_KEY, "Name", &names)
}

/// Удаляет правило Windows NRPT при выключении VPN / выходе.
pub fn clear_split_dns() {
    if let Some(root) = open_key_root(HKEY_LOCAL_MACHINE, NRPT_ROOT, true) {
        unsafe {
            RegDeleteKeyW(root, wide("BlokirovkaSplit").as_ptr());
            RegCloseKey(root);
        }
    }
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

/// Включает зашифрованный DNS over HTTPS (1.1.1.1 / 8.8.8.8) на активном
/// IPv4-интерфейсе Windows (с шлюзом по умолчанию) и сбрасывает DNS-кэш.
/// Требует прав администратора.
pub fn enable_windows_doh() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
$ErrorActionPreference = 'Stop'
$idx = (Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction Stop | Sort-Object RouteMetric, InterfaceMetric | Select-Object -First 1).InterfaceIndex
$alias = (Get-NetAdapter -InterfaceIndex $idx -ErrorAction Stop).Name
Set-DnsClientServerAddress -InterfaceIndex $idx -ServerAddresses @('1.1.1.1','8.8.8.8')
foreach ($ip in @('1.1.1.1','8.8.8.8')) {
    $tpl = if ($ip -eq '1.1.1.1') { 'https://cloudflare-dns.com/dns-query' } else { 'https://dns.google/dns-query' }
    if (Get-DnsClientDohServerAddress -ServerAddress $ip -ErrorAction SilentlyContinue) {
        Set-DnsClientDohServerAddress -ServerAddress $ip -DohTemplate $tpl -AllowFallbackToUdp $true -AutoUpgrade $true
    } else {
        Add-DnsClientDohServerAddress -ServerAddress $ip -DohTemplate $tpl -AllowFallbackToUdp $true -AutoUpgrade $true
    }
}
ipconfig /flushdns | Out-Null
Write-Output $alias
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("не удалось запустить PowerShell: {e}"))?;
    if out.status.success() {
        let alias = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if alias.is_empty() {
            Ok("DoH включён (1.1.1.1 / 8.8.8.8)".into())
        } else {
            Ok(format!("DoH включён на «{alias}» (1.1.1.1 / 8.8.8.8)"))
        }
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "не удалось включить DoH (нужны права администратора)".into()
        } else {
            err.lines().next().unwrap_or("ошибка настройки DoH").to_string()
        })
    }
}

