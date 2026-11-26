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
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GetForegroundWindow, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, IsZoomed, MSG, PM_REMOVE,
    PeekMessageW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow, TranslateMessage,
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
        if IsZoomed(hwnd) == 0 {
            // Оконный режим: сравниваем с монитором.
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
            let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
            let mon_h = mi.rcMonitor.bottom - mi.rcMonitor.top;
            let win_w = rect.right - rect.left;
            let win_h = rect.bottom - rect.top;
            return win_w >= mon_w - 2 && win_h >= mon_h - 2;
        }
        true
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
/// На Windows 10 атрибуты неизвестны и вызовы просто возвращают ошибку —
/// окно остаётся прямоугольным, как и было. Цвет рамки — наш `stroke`,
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
    }
}

/// Прячет все окна процесса, не завершая его.
///
/// Резервный вариант для GUI-бинарников без headless-режима; сейчас не
/// используется — встроенные движки окон не создают.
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
/// Вызывается, когда окно скрыто в трей: у egui+OpenGL почти вся память —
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
