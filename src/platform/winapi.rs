//! Небольшие Win32-хелперы: права, активное окно, фуллскрин, показ окна.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_QUOTA, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
/// Адаптер, через который идёт маршрут по умолчанию.
pub struct DefaultRoute {
    /// Имя подключения (как в «Сетевых подключениях»), иначе описание.
    pub name: String,
    /// Туннель/VPN-адаптер: через него весь трафик гонит чужой (или наш) VPN.
    pub tunnel: bool,
}

/// Маршрут до адреса (адрес - в сетевом порядке байтов).
unsafe fn best_route_row(
    dest_net_order: u32,
) -> Option<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPFORWARDROW> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestRoute, MIB_IPFORWARDROW};
    unsafe {
        let mut route: MIB_IPFORWARDROW = std::mem::zeroed();
        (GetBestRoute(dest_net_order, 0, &mut route) == 0).then_some(route)
    }
}

/// Куда сейчас идёт интернет: адаптер маршрута по умолчанию (до 1.1.1.1).
/// Нужно, чтобы заметить чужой VPN (Happ, WireGuard и т.п.): его туннель
/// забирает весь трафик себе, и до провайдера мы просто не доходим.
pub fn default_route() -> Option<DefaultRoute> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIfEntry2, IF_TYPE_PPP, IF_TYPE_TUNNEL, MIB_IF_ROW2,
    };
    unsafe {
        let route = best_route_row(0x0101_0101)?;
        let mut row: MIB_IF_ROW2 = std::mem::zeroed();
        row.InterfaceIndex = route.dwForwardIfIndex;
        if GetIfEntry2(&mut row) != 0 {
            return None;
        }
        let text = |buf: &[u16]| {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len]).trim().to_string()
        };
        let alias = text(&row.Alias);
        let descr = text(&row.Description);
        let low = format!("{alias} {descr}").to_lowercase();
        // Тип адаптера надёжнее имени, но Wintun бывает и «Ethernet»:
        // подстраховываемся словами из имени и описания.
        let tunnel = row.Type == IF_TYPE_TUNNEL
            || row.Type == IF_TYPE_PPP
            || ["tun", "tap", "wireguard", "wintun", "vpn"]
                .iter()
                .any(|k| low.contains(k));
        Some(DefaultRoute {
            name: if alias.is_empty() { descr } else { alias },
            tunnel,
        })
    }
}

/// Маршрут до 198.18.0.1 обслуживается нашим TUN (маска /30 нашей подсети).
pub fn default_route_is_our_tun() -> bool {
    unsafe {
        best_route_row(u32::from_be_bytes([198, 18, 0, 1]))
            .map(|r| r.dwForwardMask == 0xFFFF_FFFC)
            .unwrap_or(false)
    }
}

use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GetForegroundWindow,
    GetSystemMetrics, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, ICON_BIG,
    ICON_SMALL, IMAGE_ICON, IsWindowVisible, IsZoomed, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW,
    MSG, PM_REMOVE, PeekMessageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SW_HIDE,
    SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow, TranslateMessage,
    WM_SETICON,
};

/// Прокачивает очередь сообщений текущего потока (нужно для иконки в трее).
pub fn pump_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Текст из системного буфера обмена. Нужен кнопке «Из буфера обмена»:
/// egui умеет только копировать, а читать буфер приходится через Win32.
pub fn clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT as u32) == 0 {
            return None;
        }
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT as u32);
        let mut out = None;
        if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = Some(String::from_utf16_lossy(slice));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

pub fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn is_admin() -> bool {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut std::ffi::c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct ForegroundInfo {
    pub process: String,
    pub title: String,
    pub fullscreen: bool,
}

pub fn foreground_info() -> Option<ForegroundInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = if pid != 0 {
            process_name(pid).unwrap_or_default()
        } else {
            String::new()
        };
        let title = window_text(hwnd);
        Some(ForegroundInfo {
            process,
            title,
            fullscreen: is_fullscreen(hwnd),
        })
    }
}

unsafe fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let path = OsString::from_wide(&buf[..len as usize]);
        Some(
            std::path::Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
        )
    }
}

unsafe fn window_text(hwnd: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; 512];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return String::new();
        }
        OsString::from_wide(&buf[..len as usize])
            .to_string_lossy()
            .into_owned()
    }
}

unsafe fn is_fullscreen(hwnd: HWND) -> bool {
    unsafe {
        // Игрой считаем только окно, закрывающее весь монитор целиком
        // (включая область панели задач), а не просто развёрнутое кнопкой «□».
        let mut rect = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return false;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return false;
        }
        rect.left <= mi.rcMonitor.left + 2
            && rect.top <= mi.rcMonitor.top + 2
            && rect.right >= mi.rcMonitor.right - 2
            && rect.bottom >= mi.rcMonitor.bottom - 2
    }
}

/// Показывает окно первого экземпляра (для second-instance).
pub fn show_window_by_title(title: &str) -> bool {
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if hwnd.is_null() {
            return false;
        }
        ShowWindow(hwnd, SW_SHOW);
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        true
    }
}

/// Синхронно скрывает главное окно по заголовку (для надёжного ухода в трей).
pub fn hide_window_by_title(title: &str) -> bool {
    unsafe {
        let wide_title = wide(title);
        let mut hwnd = FindWindowExW(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            wide_title.as_ptr(),
        );
        let mut hidden = false;
        while !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == std::process::id() {
                ShowWindow(hwnd, SW_HIDE);
                hidden = true;
            }
            hwnd = FindWindowExW(
                std::ptr::null_mut(),
                hwnd,
                std::ptr::null(),
                wide_title.as_ptr(),
            );
        }
        hidden
    }
}

/// Окно с таким заголовком сейчас на экране?
///
/// Ищем именно своё окно: рядом может жить второй экземпляр с тем же
/// заголовком (например, `--multi` при отладке).
pub fn window_visible_by_title(title: &str) -> bool {
    unsafe {
        let mut hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        while !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == std::process::id() {
                return IsWindowVisible(hwnd) != 0;
            }
            hwnd = FindWindowExW(
                std::ptr::null_mut(),
                hwnd,
                std::ptr::null(),
                wide(title).as_ptr(),
            );
        }
        false
    }
}

/// Скругление и тонкая рамка окна средствами DWM (Windows 11).
///
/// На Windows 10 атрибуты неизвестны и вызовы просто возвращают ошибку -
/// окно остаётся прямоугольным, как и было. Цвет рамки - наш `stroke`,
/// чтобы окно не спорило с палитрой приложения.
pub fn apply_window_frame(light: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    unsafe {
        let mut hwnd = FindWindowW(std::ptr::null(), wide("BLOKIROVKA").as_ptr());
        while !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == std::process::id() {
                break;
            }
            hwnd = FindWindowExW(
                std::ptr::null_mut(),
                hwnd,
                std::ptr::null(),
                wide("BLOKIROVKA").as_ptr(),
            );
        }
        if hwnd.is_null() {
            return;
        }
        let corner: i32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let dark: i32 = if light { 0 } else { 1 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        // COLORREF: 0x00BBGGRR.
        let stroke = crate::theme::stroke_strong();
        let color: u32 = stroke.r() as u32
            | ((stroke.g() as u32) << 8)
            | ((stroke.b() as u32) << 16);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &color as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        // Принудительно ставим иконку окна из ресурса exe (IDI_ICON1 = 1), чтобы
        // на панели задач Windows, Alt+Tab и в поиске она 100% совпадала с логотипом.
        let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        if !module.is_null() {
            let big_w = GetSystemMetrics(SM_CXICON).max(32);
            let big_h = GetSystemMetrics(SM_CYICON).max(32);
            let small_w = GetSystemMetrics(SM_CXSMICON).max(16);
            let small_h = GetSystemMetrics(SM_CYSMICON).max(16);
            let hicon_big = LoadImageW(
                module,
                1usize as *const u16,
                IMAGE_ICON,
                big_w,
                big_h,
                LR_DEFAULTCOLOR | LR_SHARED,
            );
            if !hicon_big.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, hicon_big as isize);
            }
            let hicon_small = LoadImageW(
                module,
                1usize as *const u16,
                IMAGE_ICON,
                small_w,
                small_h,
                LR_DEFAULTCOLOR | LR_SHARED,
            );
            if !hicon_small.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, hicon_small as isize);
            }
        }
    }
}

/// Прячет все окна процесса, не завершая его.
///
/// Резервный вариант для GUI-бинарников без headless-режима; сейчас не
/// используется - встроенные движки окон не создают.
pub fn hide_process_windows(pid: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        EnumWindows(Some(hide_window_cb), pid as isize);
    }
}

unsafe extern "system" fn hide_window_cb(hwnd: HWND, lparam: isize) -> i32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != lparam as u32 {
            return 1;
        }
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
    1
}

/// Завершает процесс и всё его дерево (PyInstaller запускает настоящий
/// процесс дочерним, поэтому одного `TerminateProcess` недостаточно).
pub fn kill_process_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return;
    }
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }

    let mut pids = vec![pid];
    let mut grew = true;
    while grew {
        grew = false;
        for (child, parent) in &pairs {
            if pids.contains(parent) && !pids.contains(child) {
                pids.push(*child);
                grew = true;
            }
        }
    }

    // Сначала дети, потом родитель: так прокси не успевает перезапуститься.
    for target in pids.iter().rev() {
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, *target);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }
}

/// Подключается к консоли родителя, чтобы `--check` и `--version` печатали
/// текст при сборке с `windows_subsystem = "windows"`.
pub fn attach_parent_console() {
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        AllocConsole, AttachConsole, SetStdHandle, ATTACH_PARENT_PROCESS,
        STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            let _ = AllocConsole();
        }
        let name = wide("CONOUT$");
        let handle = CreateFileW(
            name.as_ptr(),
            FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            SetStdHandle(STD_OUTPUT_HANDLE, handle);
            SetStdHandle(STD_ERROR_HANDLE, handle);
        }
    }
}

/// Отдаёт ОС рабочие страницы процесса, которые сейчас не нужны.
///
/// Вызывается, когда окно скрыто в трей: у egui+OpenGL почти вся память -
/// это куча драйвера видеокарты, и держать её резидентной в фоне незачем.
/// При следующем показе окна страницы вернутся с диска (первый кадр чуть
/// медленнее, дальше всё как обычно).
pub fn trim_memory() {
    use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Отдаёт ОС неиспользуемые страницы рабочего набора стороннего (дочернего) процесса.
pub fn trim_process_memory(pid: u32) {
    use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
    if pid == 0 {
        return;
    }
    unsafe {
        // EmptyWorkingSet требует PROCESS_QUERY_(LIMITED_)INFORMATION вместе с PROCESS_SET_QUOTA;
        // без него OpenProcess давал хендл, но вызов молча отклонялся с ERROR_ACCESS_DENIED.
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
        if !handle.is_null() {
            let _ = EmptyWorkingSet(handle);
            CloseHandle(handle);
        }
    }
}


/// Какие целевые приложения открыты прямо сейчас (для мгновенного Auto и статуса).
/// Один проход Toolhelp без аллокаций в куче.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AppFlags {
    pub telegram: bool,
    pub discord: bool,
    pub browser: bool,
    pub kittytune: bool,
}

pub const ZAPRET_MUSIC_PROCESSES: &[&str] = &[
    "kittytune.exe",
    "yandexmusic.exe",
    "applemusic.exe",
    "itunes.exe",
    "deezer.exe",
    "tidal.exe",
    "foobar2000.exe",
    "aimp.exe",
    "musicbee.exe",
    "vlc.exe",
    "mpv.exe",
];

pub fn is_zapret_music_process(name: &str) -> bool {
    ZAPRET_MUSIC_PROCESSES
        .iter()
        .any(|p| p.eq_ignore_ascii_case(name))
}

pub fn is_music_process(name: &str) -> bool {
    is_zapret_music_process(name) || name.eq_ignore_ascii_case("spotify.exe")
}

pub fn running_app_flags() -> AppFlags {
    let mut flags = AppFlags::default();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return flags;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = &entry.szExeFile[..len];
            if eq_ascii_u16_any(
                exe,
                &[
                    "telegram.exe",
                    "ayugram.exe",
                    "exteragram.exe",
                    "kotatogram.exe",
                    "unigram.exe",
                ],
            ) {
                flags.telegram = true;
            } else if eq_ascii_u16_any(exe, &["discord.exe", "discordptb.exe", "discordcanary.exe"])
            {
                flags.discord = true;
            } else if eq_ascii_u16_any(exe, ZAPRET_MUSIC_PROCESSES) {
                flags.kittytune = true;
            } else if eq_ascii_u16_any(
                exe,
                &[
                    "chrome.exe",
                    "firefox.exe",
                    "msedge.exe",
                    "opera.exe",
                    "opera_gx.exe",
                    "brave.exe",
                    "browser.exe",
                    "vivaldi.exe",
                    "zen.exe",
                    "librewolf.exe",
                    "floorp.exe",
                    "waterfox.exe",
                    "arc.exe",
                ],
            ) {
                flags.browser = true;
            }
            if flags.telegram && flags.discord && flags.browser && flags.kittytune {
                break;
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    flags
}

/// Возвращает PID запущенных процессов, чьё имя совпадает с одним из `names` (без учёта регистра).
pub fn running_pids_matching(names: &[&str]) -> Vec<u32> {
    let mut pids = Vec::new();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return pids;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if eq_ascii_u16_any(&entry.szExeFile[..len], names) {
                pids.push(entry.th32ProcessID);
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    pids
}

fn process_exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn tg_client_label(path: &str) -> &'static str {
    let low = path.to_ascii_lowercase();
    if low.ends_with("ayugram.exe") {
        "AyuGram"
    } else if low.ends_with("exteragram.exe") {
        "ExteraGram"
    } else if low.ends_with("kotatogram.exe") {
        "Kotatogram"
    } else if low.ends_with("unigram.exe") {
        "Unigram"
    } else {
        "Telegram"
    }
}

/// Ищет установленные и запущенные клиенты Telegram (Telegram, ExteraGram,
/// AyuGram, Kotatogram, Unigram), чтобы пользователь сам выбрал, куда добавить прокси.
pub fn detect_telegram_clients() -> Vec<(String, String)> {
    let mut seen_labels = std::collections::HashSet::<&'static str>::new();
    let mut found = Vec::<(String, String)>::new();
    let mut push_path = |path: String| {
        if !std::path::Path::new(&path).is_file() {
            return;
        }
        let label = tg_client_label(&path);
        if seen_labels.insert(label) {
            found.push((label.to_string(), path));
        }
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        unsafe {
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snapshot, &mut entry);
            while ok != 0 {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = &entry.szExeFile[..len];
                if eq_ascii_u16_any(
                    exe,
                    &[
                        "telegram.exe",
                        "ayugram.exe",
                        "exteragram.exe",
                        "kotatogram.exe",
                        "unigram.exe",
                    ],
                ) {
                    if let Some(full) = process_exe_path(entry.th32ProcessID) {
                        push_path(full);
                    }
                }
                ok = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        }
    }

    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let localappdata = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let userprofile = std::env::var("USERPROFILE").unwrap_or_default();
    let programfiles = std::env::var("ProgramFiles").unwrap_or_default();
    let candidates = [
        format!(r"{appdata}\Telegram Desktop\Telegram.exe"),
        format!(r"{localappdata}\Programs\Telegram Desktop\Telegram.exe"),
        format!(r"{userprofile}\Downloads\Telegram\Telegram.exe"),
        format!(r"{userprofile}\Downloads\Telegram Desktop\Telegram.exe"),
        format!(r"{localappdata}\Programs\ExteraGram\ExteraGram.exe"),
        format!(r"{localappdata}\ExteraGram\ExteraGram.exe"),
        format!(r"{appdata}\ExteraGram\ExteraGram.exe"),
        format!(r"{localappdata}\Programs\AyuGram\AyuGram.exe"),
        format!(r"{localappdata}\AyuGram\AyuGram.exe"),
        format!(r"{appdata}\AyuGram Desktop\AyuGram.exe"),
        format!(r"{localappdata}\Programs\Kotatogram\Kotatogram.exe"),
        format!(r"{programfiles}\Telegram Desktop\Telegram.exe"),
        format!(r"{userprofile}\Downloads\ExteraGram\ExteraGram.exe"),
        format!(r"{userprofile}\Downloads\AyuGram\AyuGram.exe"),
        r"D:\Telegram\Telegram.exe".to_string(),
        r"D:\Telegram Desktop\Telegram.exe".to_string(),
        r"D:\ExteraGram\ExteraGram.exe".to_string(),
        r"D:\AyuGram\AyuGram.exe".to_string(),
        r"C:\Telegram Desktop\Telegram.exe".to_string(),
    ];
    for c in candidates {
        push_path(c);
    }

    // Быстрый добор из первого уровня популярных папок, если клиент распакован в нестандартное имя папки.
    let roots = [
        format!(r"{userprofile}\Downloads"),
        format!(r"{localappdata}\Programs"),
        r"D:\".to_string(),
    ];
    let exe_names = [
        "Telegram.exe",
        "AyuGram.exe",
        "ExteraGram.exe",
        "Kotatogram.exe",
        "Unigram.exe",
    ];
    for root in roots {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    for name in exe_names {
                        let cand = p.join(name);
                        if cand.is_file() {
                            push_path(cand.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
    }

    found
}

/// Открывает ссылку `tg://...` в выбранном клиенте (или через системный обработчик).
pub fn open_telegram_link_with(exe_path: Option<&str>, link: &str) {
    if let Some(exe) = exe_path {
        if std::process::Command::new(exe).arg(link).spawn().is_ok() {
            return;
        }
    }
    let _ = open::that(link);
}

/// Возвращает пути к запущенным отслеживаемым программам (`(exe_lower, path)`),
/// чтобы движок мог замечать их обновление и пересинхронизировать правила.
pub fn watched_app_executables() -> Vec<(String, String)> {
    const WATCHED: &[&str] = &[
        "discord.exe",
        "discordptb.exe",
        "discordcanary.exe",
        "telegram.exe",
        "ayugram.exe",
        "exteragram.exe",
        "kotatogram.exe",
        "spotify.exe",
        "kittytune.exe",
        "yandexmusic.exe",
        "applemusic.exe",
        "itunes.exe",
        "deezer.exe",
        "tidal.exe",
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "opera.exe",
        "opera_gx.exe",
        "brave.exe",
        "browser.exe",
        "vivaldi.exe",
    ];
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return found;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = &entry.szExeFile[..len];
            if eq_ascii_u16_any(exe, WATCHED) {
                let name = String::from_utf16_lossy(exe).to_ascii_lowercase();
                if seen.insert(name.clone()) {
                    if let Some(path) = process_exe_path(entry.th32ProcessID) {
                        found.push((name, path));
                    }
                }
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    found
}

/// Проверяет по Win32 `IsZoomed`, развёрнуто ли окно нашего процесса на весь экран.
pub fn is_window_maximized_by_title(title: &str) -> Option<bool> {
    let wtitle = wide(title);
    let me = std::process::id();
    unsafe {
        let mut hwnd = FindWindowExW(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            wtitle.as_ptr(),
        );
        while !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == me {
                return Some(IsZoomed(hwnd) != 0);
            }
            hwnd = FindWindowExW(
                std::ptr::null_mut(),
                hwnd,
                std::ptr::null(),
                wtitle.as_ptr(),
            );
        }
        None
    }
}

fn eq_ascii_u16_any(wide: &[u16], names: &[&str]) -> bool {
    names.iter().any(|name| {
        if wide.len() != name.len() {
            return false;
        }
        wide.iter()
            .zip(name.as_bytes())
            .all(|(&w, &b)| (w as u8).to_ascii_lowercase() == b.to_ascii_lowercase() && w < 128)
    })
}

/// Переключает тему системных всплывающих меню Windows (контекстное меню трея),
/// чтобы в тёмной теме фон меню ПКМ тоже был тёмным (uxtheme ordinals 135/136).
pub fn apply_tray_menu_theme(light: bool) {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let lib_name = wide("uxtheme.dll");
        let module = LoadLibraryW(lib_name.as_ptr());
        if module.is_null() {
            return;
        }
        let set_mode = GetProcAddress(module, 135usize as *const u8);
        if let Some(func) = set_mode {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(func);
            // 2 = ForceDark, 3 = ForceLight (Windows 10 1903+ / Windows 11).
            let _ = f(if light { 3 } else { 2 });
        }
        let flush = GetProcAddress(module, 136usize as *const u8);
        if let Some(func) = flush {
            let f: unsafe extern "system" fn() = std::mem::transmute(func);
            f();
        }
        FreeLibrary(module);
    }
}

const DPI_CONFLICT_PROCS: &[&str] = &[
    "winws.exe",
    "winws2.exe",
    "goodbyedpi.exe",
    "byedpi.exe",
    "ciadpi.exe",
    "tpws.exe",
];

const TG_CONFLICT_PROCS: &[&str] = &[
    "tgwsproxy.exe",
    "tg-ws-proxy.exe",
    "tg-ws-proxy-plus.exe",
    "tgws.exe",
    "tgproxy.exe",
    "tg-proxy.exe",
];

const SYSTEM_PROTECTED_PROCS: &[&str] = &[
    "system",
    "svchost.exe",
    "services.exe",
    "lsass.exe",
    "csrss.exe",
    "wininit.exe",
];

/// Есть ли в системе живые процессы стороннего Zapret/GoodbyeDPI/ByeDPI.
pub fn has_conflicting_dpi_processes() -> bool {
    !running_pids_matching(DPI_CONFLICT_PROCS).is_empty()
}

fn terminate_pid(pid: u32) -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 1) != 0;
        if ok {
            let _ = windows_sys::Win32::System::Threading::WaitForSingleObject(h, 1000);
        }
        CloseHandle(h);
        ok
    }
}

fn kill_processes_matching(names: &[&str]) -> usize {
    let mut killed = 0usize;
    let me = std::process::id();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return 0;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != me {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = &entry.szExeFile[..len];
                if eq_ascii_u16_any(exe, names) && terminate_pid(pid) {
                    killed += 1;
                }
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    killed
}

/// Завершает сторонние или зависшие процессы обхода DPI (`winws.exe`,
/// `goodbyedpi.exe`, `byedpi.exe`, `ciadpi.exe` и т.п.), которые держат
/// драйвер WinDivert / фильтры WFP и вызывают ошибку `-2144206838`.
pub fn kill_conflicting_dpi_processes() -> usize {
    kill_processes_matching(DPI_CONFLICT_PROCS)
}

/// Завершает сторонние процессы TgWsProxy (`TgWsProxy.exe`, `tg-ws-proxy.exe` и т.п.).
pub fn kill_conflicting_tg_processes() -> usize {
    kill_processes_matching(TG_CONFLICT_PROCS)
}

/// Находит и завершает сторонний процесс, который слушает локальный TCP-порт `port`
/// (например, другой экземпляр TgWsProxy на порту 1443).
pub fn kill_process_listening_on_port(port: u16) -> usize {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };

    if port == 0 {
        return 0;
    }

    const AF_INET_V4: u32 = 2;
    let mut size: u32 = 0;
    unsafe {
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET_V4,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
    }
    if size == 0 {
        return 0;
    }

    let mut buf = vec![0u8; size as usize + 64];
    let rc = unsafe {
        GetExtendedTcpTable(
            buf.as_mut_ptr().cast(),
            &mut size,
            0,
            AF_INET_V4,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        )
    };
    if rc != 0 {
        return 0;
    }

    let me = std::process::id();
    let table = unsafe { &*(buf.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>()) };
    let count = table.dwNumEntries as usize;
    let rows_ptr = table.table.as_ptr();
    let mut pids = Vec::new();
    for i in 0..count {
        let row = unsafe { &*rows_ptr.add(i) };
        let local_port = u16::from_be(row.dwLocalPort as u16);
        let pid = row.dwOwningPid;
        if local_port == port && pid != 0 && pid != me && !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    if pids.is_empty() {
        return 0;
    }

    // Проверяем имя процесса, чтобы никогда не тронуть системные службы Windows.
    let mut killed = 0usize;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return 0;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let pid = entry.th32ProcessID;
            if pids.contains(&pid) {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = &entry.szExeFile[..len];
                if !eq_ascii_u16_any(exe, SYSTEM_PROTECTED_PROCS) && terminate_pid(pid) {
                    killed += 1;
                }
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    killed
}

/// Имена процессов античитов и защищённых игр, при которых нельзя
/// циклично выгружать ядерный драйвер WinDivert на горячую.
const ANTICHEAT_PROCS: &[&str] = &[
    "EasyAntiCheat.exe",
    "EasyAntiCheat_EOS.exe",
    "BEService.exe",
    "vgc.exe",
    "vgtray.exe",
    "faceitclient.exe",
    "faceit.exe",
    "FortniteClient-Win64-Shipping.exe",
    "FortniteClient-Win64-Shipping_EAC_EOS.exe",
    "FortniteClient-Win64-Shipping_BE.exe",
];

/// Возвращает понятное имя запущенного античита/игры, удерживающего WinDivert.
pub fn anticheat_blocker_name() -> Option<&'static str> {
    let pids = running_pids_matching(ANTICHEAT_PROCS);
    if pids.is_empty() {
        return None;
    }
    if !running_pids_matching(&[
        "FortniteClient-Win64-Shipping.exe",
        "FortniteClient-Win64-Shipping_EAC_EOS.exe",
        "FortniteClient-Win64-Shipping_BE.exe",
    ])
    .is_empty()
    {
        return Some("Fortnite");
    }
    if !running_pids_matching(&["EasyAntiCheat.exe", "EasyAntiCheat_EOS.exe"]).is_empty() {
        return Some("EasyAntiCheat");
    }
    if !running_pids_matching(&["BEService.exe"]).is_empty() {
        return Some("BattlEye");
    }
    if !running_pids_matching(&["vgc.exe", "vgtray.exe"]).is_empty() {
        return Some("Vanguard");
    }
    if !running_pids_matching(&["faceitclient.exe", "faceit.exe"]).is_empty() {
        return Some("FACEIT");
    }
    Some("античит")
}

/// Проверяет, активен ли сейчас процесс античита или защищённой игры.
pub fn is_anticheat_active() -> bool {
    anticheat_blocker_name().is_some()
}

fn sc_output(args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("sc")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
}

/// Проверяет, застряла ли служба WinDivert (`DISABLED`/помечена к удалению или
/// висит `RUNNING`/`STOP_PENDING` при отсутствии живых DPI-процессов).
pub fn is_windivert_service_stuck() -> bool {
    if has_conflicting_dpi_processes() {
        return false;
    }
    for svc in ["WinDivert", "WinDivert1.4", "WinDivert14"] {
        if let Some(q) = sc_output(&["query", svc]) {
            if q.status.success() {
                let text = String::from_utf8_lossy(&q.stdout);
                if text.contains("RUNNING") || text.contains("STOP_PENDING") {
                    return true;
                }
            }
        }
        if let Some(qc) = sc_output(&["qc", svc]) {
            if qc.status.success() && String::from_utf8_lossy(&qc.stdout).contains("DISABLED") {
                return true;
            }
        }
    }
    false
}

/// Останавливает зависшие службы драйвера WinDivert (после стороннего Zapret
/// или аварийного завершения), если их фильтры удерживают WFP (`FWP_E_IN_USE`),
/// и ждёт фактической выгрузки драйвера. Возвращает `true`, если ни одна служба
/// больше не висит в `RUNNING`/`STOP_PENDING`/`DISABLED`.
pub fn stop_windivert_services() -> bool {
    let mut all_clean = true;
    for svc in ["WinDivert", "WinDivert1.4", "WinDivert14"] {
        let exists_active = sc_output(&["query", svc])
            .map(|out| {
                out.status.success() && !String::from_utf8_lossy(&out.stdout).contains("STOPPED")
            })
            .unwrap_or(false);
        if exists_active {
            let _ = sc_output(&["stop", svc]);
        }
        // Ждём завершения выгрузки до ~2,5 с: иначе winws/WinDivertOpen сразу словит
        // ERROR_SERVICE_MARKED_FOR_DELETE / FWP_E_IN_USE, пока старый фильтр ещё жив.
        let mut stopped = !exists_active;
        if !stopped {
            for _ in 0..25 {
                let Some(out) = sc_output(&["query", svc]) else {
                    stopped = true;
                    break;
                };
                let text = String::from_utf8_lossy(&out.stdout);
                if !out.status.success() || text.contains("STOPPED") {
                    stopped = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        if !stopped {
            all_clean = false;
        }
        // Если служба осталась в состоянии DISABLED (после прерванного удаления),
        // возвращаем DEMAND_START, иначе следующий запуск драйвера не пройдёт.
        if let Some(qc) = sc_output(&["qc", svc]) {
            if qc.status.success() && String::from_utf8_lossy(&qc.stdout).contains("DISABLED") {
                let _ = sc_output(&["config", svc, "start=", "demand"]);
                // При ERROR_SERVICE_MARKED_FOR_DELETE сервис может исчезнуть через мгновение
                // после остановки последнего хэндла - проверяем повторно.
                for _ in 0..5 {
                    let Some(qc2) = sc_output(&["qc", svc]) else {
                        break;
                    };
                    if !qc2.status.success()
                        || !String::from_utf8_lossy(&qc2.stdout).contains("DISABLED")
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    let _ = sc_output(&["config", svc, "start=", "demand"]);
                }
                if let Some(qc_final) = sc_output(&["qc", svc]) {
                    if qc_final.status.success()
                        && String::from_utf8_lossy(&qc_final.stdout).contains("DISABLED")
                    {
                        all_clean = false;
                    }
                }
            }
        }
    }
    all_clean
}

/// Завершает осиротевшие процессы `BLOKIROVKA-VPN.exe` / `sing-box.exe`
/// от предыдущего аварийного завершения, чтобы зависший TUN-адаптер Wintun
/// и маршруты не ломали сеть при новом запуске.
/// Отключить чужой VPN-клиент (Happ, WireGuard, v2rayN и т.п.), который
/// забрал маршрут по умолчанию. Наши процессы не трогаем: `exclude` - их pid.
pub fn kill_foreign_vpn_processes(exclude_pid: Option<u32>) -> usize {
    const FOREIGN: &[&str] = &[
        "Happ.exe",
        "happd.exe",
        "xray.exe",
        "sing-box.exe",
        "v2rayN.exe",
        "v2rayn.exe",
        "nekobox.exe",
        "nekoray.exe",
        "clash-verge.exe",
        "clash-verge-service.exe",
        "verge-mihomo.exe",
        "Clash for Windows.exe",
        "clash-win64.exe",
        "mihomo.exe",
        "WireGuard.exe",
        "tun2socks.exe",
        "warp-svc.exe",
    ];
    let mut exclude: Vec<u32> = vec![std::process::id()];
    if let Some(pid) = exclude_pid {
        exclude.push(pid);
    }
    let mut killed = 0usize;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return 0;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let pid = entry.th32ProcessID;
            if pid != 0 && !exclude.contains(&pid) {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = &entry.szExeFile[..len];
                if eq_ascii_u16_any(exe, FOREIGN) {
                    let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                    if !h.is_null() {
                        if TerminateProcess(h, 1) != 0 {
                            killed += 1;
                        }
                        CloseHandle(h);
                    }
                }
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    killed
}

pub fn kill_stale_vpn_processes() -> usize {
    let mut killed = 0usize;
    let me = std::process::id();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return 0;
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != me {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = &entry.szExeFile[..len];
                if eq_ascii_u16_any(exe, &["blokirovka-vpn.exe", "sing-box.exe"]) {
                    let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                    if !h.is_null() {
                        if TerminateProcess(h, 1) != 0 {
                            killed += 1;
                        }
                        CloseHandle(h);
                    }
                }
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    killed
}

/// Сворачивает окно нашего процесса в панель задач через Win32 `ShowWindow(SW_MINIMIZE)`.
pub fn minimize_window_by_title(title: &str) {
    let wtitle = wide(title);
    let me = std::process::id();
    unsafe {
        let mut hwnd = FindWindowExW(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            wtitle.as_ptr(),
        );
        while !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == me {
                windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                    hwnd,
                    windows_sys::Win32::UI::WindowsAndMessaging::SW_MINIMIZE,
                );
                return;
            }
            hwnd = FindWindowExW(
                std::ptr::null_mut(),
                hwnd,
                std::ptr::null(),
                wtitle.as_ptr(),
            );
        }
    }
}

/// Возвращает `true`, если системный язык Windows - русский (`ru-*`).
pub fn is_system_russian() -> bool {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey(r"Control Panel\International") {
        if let Ok(locale_name) = key.get_value::<String, _>("LocaleName") {
            let low = locale_name.trim().to_ascii_lowercase();
            return low == "ru" || low.starts_with("ru-");
        }
        if let Ok(locale_id) = key.get_value::<String, _>("Locale") {
            return locale_id.trim().ends_with("0419");
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::eq_ascii_u16_any;

    #[test]
    fn eq_ascii_u16_any_matches_mixed_case_process_names() {
        let wide: Vec<u16> = "FortniteClient-Win64-Shipping.exe".encode_utf16().collect();
        assert!(eq_ascii_u16_any(
            &wide,
            &["EasyAntiCheat_EOS.exe", "FortniteClient-Win64-Shipping.exe"]
        ));
        assert!(eq_ascii_u16_any(&wide, &["fortniteclient-win64-shipping.exe"]));
        assert!(eq_ascii_u16_any(&wide, &["FORTNITECLIENT-WIN64-SHIPPING.EXE"]));
        assert!(!eq_ascii_u16_any(&wide, &["FortniteClient.exe"]));

        let non_ascii: Vec<u16> = "игровой.exe".encode_utf16().collect();
        assert!(!eq_ascii_u16_any(&non_ascii, &["test.exe"]));
    }
}
