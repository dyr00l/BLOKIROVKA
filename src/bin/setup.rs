#![windows_subsystem = "windows"]

//! Автономный мастер установки `BLOKIROVKA-Setup.exe` в классическом стиле Windows 11 / Inno Setup (как в Chronos):
//! 1) Диалог выбора языка («Русский» / «English»)
//! 2) Страница «Выберите дополнительные задачи» (автозапуск с Windows, ярлык на рабочем столе)
//! 3) Страница «Всё готово к установке» со сводкой выбранных параметров и кнопками «Назад» / «Установить»
//! 4) Страница прогресса установки и завершающая страница с галочкой «Запустить BLOKIROVKA».

use std::cell::{Cell, RefCell};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use base64::Engine;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, Ellipse, EndPaint, FillRect,
    GetDC, GetDeviceCaps, GetStockObject, InvalidateRect, LineTo, MoveToEx, PAINTSTRUCT, Polygon,
    ReleaseDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, DEFAULT_GUI_FONT, FW_BOLD,
    FW_NORMAL, HOLLOW_BRUSH, LOGPIXELSX, PS_SOLID, TRANSPARENT, WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    DrawIconEx, GetClientRect, GetMessageW, GetSystemMetrics, IDYES, LoadCursorW, LoadImageW,
    MessageBoxW, PostQuitMessage, RegisterClassW, SendMessageW, SetProcessDPIAware, SetTimer,
    SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX,
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    DI_NORMAL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, HICON, IDC_ARROW, IMAGE_ICON, KillTimer,
    LR_DEFAULTSIZE, LR_SHARED, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
    MSG, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN, WM_PAINT, WM_SETFONT, WM_SETICON, WM_TIMER,
    WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnableWindow(hWnd: HWND, bEnable: i32) -> i32;
    fn SetFocus(hWnd: HWND) -> HWND;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: HWND,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> isize;
}
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PAYLOAD_EXE: &[u8] = include_bytes!("../../target/release/blokirovka.exe");
const PAYLOAD_XRAY_LICENSE: &[u8] = include_bytes!("../../target/release/Xray-LICENSE.txt");
const PAYLOAD_XRAY: &[u8] = include_bytes!("../../target/release/xray.exe");
const PAYLOAD_DLL: &[u8] = include_bytes!("../../vendor/windivert/x64/WinDivert.dll");
const PAYLOAD_SYS: &[u8] = include_bytes!("../../vendor/windivert/x64/WinDivert64.sys");

const LAUNCH_TASK: &str = r"Blokirovka\Launch";
const FAST_AUTOSTART_TASK: &str = r"Blokirovka\FastAutostart";
const TASK_REV: &str = "v3";
const FAST_TASK_REV: &str = "fast-v1";

const PBM_SETRANGE32: u32 = 0x0406;
const PBM_SETPOS: u32 = 0x0402;
const VK_RETURN: usize = 0x0D;
const VK_ESCAPE: usize = 0x1B;

const ID_LANG_COMBO: usize = 101;
const ID_LANG_OK: usize = 102;
const ID_LANG_CANCEL: usize = 103;

const ID_CHK_AUTOSTART: usize = 201;
const ID_CHK_DESKTOP: usize = 202;
const ID_CHK_STARTMENU: usize = 207;
const ID_CHK_LAUNCH: usize = 203;
const ID_BTN_BACK: usize = 204;
const ID_BTN_NEXT: usize = 205;
const ID_BTN_CANCEL: usize = 206;
const ID_TIMER_INSTALL: usize = 301;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Ru,
    En,
}

#[derive(Clone)]
struct InstallOpts {
    lang: Lang,
    autostart: bool,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    launch_after: bool,
}

impl Default for InstallOpts {
    fn default() -> Self {
        Self {
            lang: Lang::Ru,
            autostart: true,
            desktop_shortcut: true,
            start_menu_shortcut: true,
            launch_after: true,
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Активирует Common Controls v6 через Activation Context, чтобы кнопки, чекбоксы,
/// выпадающий список и прогресс-бар рисовались в современном стиле Windows 11.
fn enable_visual_styles() {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct ActCtxW {
        cbSize: u32,
        dwFlags: u32,
        lpSource: *const u16,
        wProcessorArchitecture: u16,
        wLangId: u16,
        lpAssemblyDirectory: *const u16,
        lpResourceName: *const u16,
        lpApplicationName: *const u16,
        hModule: isize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateActCtxW(pActCtx: *const ActCtxW) -> isize;
        fn ActivateActCtx(hActCtx: isize, lpCookie: *mut usize) -> i32;
    }
    let manifest_path = std::env::temp_dir().join(format!(
        "blokirovka-cc6-{}.manifest",
        std::process::id()
    ));
    let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>"#;
    if std::fs::write(&manifest_path, xml).is_ok() {
        let src = wide(&manifest_path.display().to_string());
        let ctx = ActCtxW {
            cbSize: std::mem::size_of::<ActCtxW>() as u32,
            dwFlags: 0,
            lpSource: src.as_ptr(),
            wProcessorArchitecture: 0,
            wLangId: 0,
            lpAssemblyDirectory: std::ptr::null(),
            lpResourceName: std::ptr::null(),
            lpApplicationName: std::ptr::null(),
            hModule: 0,
        };
        unsafe {
            let h = CreateActCtxW(&ctx);
            if h != -1 && h != 0 {
                let mut cookie = 0usize;
                let _ = ActivateActCtx(h, &mut cookie);
            }
        }
        let _ = std::fs::remove_file(&manifest_path);
    }

    #[repr(C)]
    struct InitCommonControlsExPayload {
        size: u32,
        icc: u32,
    }
    unsafe {
        let dll = wide("comctl32.dll");
        let hmod = LoadLibraryW(dll.as_ptr());
        if !hmod.is_null() {
            if let Some(f) = GetProcAddress(hmod, b"InitCommonControlsEx\0".as_ptr()) {
                let init: unsafe extern "system" fn(*const InitCommonControlsExPayload) -> i32 =
                    std::mem::transmute(f);
                let payload = InitCommonControlsExPayload {
                    size: 8,
                    icc: 0x0000_0020 | 0x0000_4000, // ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES
                };
                let _ = init(&payload);
            }
        }
    }
}

fn get_dpi_scale() -> f32 {
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return 1.0;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX as i32);
        ReleaseDC(std::ptr::null_mut(), hdc);
        if dpi <= 0 { 1.0 } else { dpi as f32 / 96.0 }
    }
}

fn sc(px: i32, scale: f32) -> i32 {
    ((px as f32) * scale).round() as i32
}

unsafe fn make_font(pt: i32, weight: i32, scale: f32) -> *mut core::ffi::c_void {
    let height = -(((pt as f32) * 96.0 / 72.0) * scale).round() as i32;
    let face = wide("Segoe UI");
    let f = unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1, // DEFAULT_CHARSET
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            face.as_ptr(),
        )
    };
    if f.is_null() {
        unsafe { GetStockObject(DEFAULT_GUI_FONT) }
    } else {
        f
    }
}

unsafe fn load_app_icon(size: i32) -> HICON {
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let flags = LR_SHARED | if size == 0 { LR_DEFAULTSIZE } else { 0 };
    let by_name = wide("IDI_ICON1");
    let h1 = unsafe { LoadImageW(hinst, by_name.as_ptr(), IMAGE_ICON, size, size, flags) as HICON };
    if !h1.is_null() {
        return h1;
    }
    unsafe { LoadImageW(hinst, 1usize as *const u16, IMAGE_ICON, size, size, flags) as HICON }
}

unsafe fn create_centered_window(
    class_name: &[u16],
    title: &[u16],
    style: u32,
    client_w: i32,
    client_h: i32,
) -> HWND {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    unsafe { AdjustWindowRectEx(&mut rc, style, 0, 0) };
    let win_w = rc.right - rc.left;
    let win_h = rc.bottom - rc.top;
    let scr_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let scr_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((scr_w - win_w) / 2).max(20);
    let y = ((scr_h - win_h) / 2).max(20);
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    }
}

// ============================================================================
// 1. ДИАЛОГ ВЫБОРА ЯЗЫКА («Выберите язык установки», как в Chronos)
// ============================================================================

struct LangState {
    combo: HWND,
    result: Option<Lang>,
    scale: f32,
    icon32: HICON,
    footer_brush: *mut core::ffi::c_void,
    white_brush: *mut core::ffi::c_void,
}

thread_local! {
    static LANG_STATE: RefCell<Option<LangState>> = const { RefCell::new(None) };
}

unsafe extern "system" fn lang_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as *mut core::ffi::c_void;
            unsafe {
                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, rgb(18, 18, 18));
            }
            return LANG_STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    st.white_brush as LRESULT
                } else {
                    unsafe { GetStockObject(WHITE_BRUSH) as LRESULT }
                }
            });
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetClientRect(hwnd, &mut rc) };

            LANG_STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    let footer_h = sc(52, st.scale);
                    let top_rc = RECT {
                        left: 0,
                        top: 0,
                        right: rc.right,
                        bottom: rc.bottom - footer_h,
                    };
                    let bot_rc = RECT {
                        left: 0,
                        top: rc.bottom - footer_h,
                        right: rc.right,
                        bottom: rc.bottom,
                    };
                    unsafe {
                        FillRect(hdc, &top_rc, st.white_brush);
                        FillRect(hdc, &bot_rc, st.footer_brush);

                        let pen = CreatePen(PS_SOLID, 1, rgb(223, 223, 223));
                        let old_pen = SelectObject(hdc, pen);
                        MoveToEx(hdc, 0, rc.bottom - footer_h, std::ptr::null_mut());
                        LineTo(hdc, rc.right, rc.bottom - footer_h);
                        SelectObject(hdc, old_pen);
                        DeleteObject(pen);

                        if !st.icon32.is_null() {
                            let isz = sc(32, st.scale);
                            DrawIconEx(
                                hdc,
                                sc(18, st.scale),
                                sc(18, st.scale),
                                st.icon32,
                                isz,
                                isz,
                                0,
                                std::ptr::null_mut(),
                                DI_NORMAL,
                            );
                        }
                    }
                }
            });
            unsafe { EndPaint(hwnd, &ps) };
            return 0;
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if id == ID_LANG_OK {
                LANG_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let sel = unsafe { SendMessageW(st.combo, CB_GETCURSEL, 0, 0) };
                        st.result = Some(if sel == 1 { Lang::En } else { Lang::Ru });
                    }
                });
                unsafe { DestroyWindow(hwnd) };
                return 0;
            } else if id == ID_LANG_CANCEL {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
        }
        WM_KEYDOWN => {
            if wparam == VK_RETURN {
                unsafe { SendMessageW(hwnd, WM_COMMAND, ID_LANG_OK, 0) };
                return 0;
            } else if wparam == VK_ESCAPE {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            return 0;
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn show_language_dialog(scale: f32) -> Option<Lang> {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let cls_name = wide("BlokirovkaSetupLangCls");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(lang_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: load_app_icon(sc(16, scale)),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetStockObject(WHITE_BRUSH),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = wide("Выберите язык установки");
        let hwnd = create_centered_window(
            &cls_name,
            &title,
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            sc(356, scale),
            sc(176, scale),
        );
        if hwnd.is_null() {
            return Some(Lang::Ru);
        }

        let font = make_font(9, FW_NORMAL as i32, scale);
        let static_cls = wide("STATIC");
        let combo_cls = wide("COMBOBOX");
        let btn_cls = wide("BUTTON");

        let prompt = wide("Выберите язык, который будет использован в процессе установки.");
        let lbl = CreateWindowExW(
            0,
            static_cls.as_ptr(),
            prompt.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            sc(64, scale),
            sc(16, scale),
            sc(274, scale),
            sc(42, scale),
            hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(lbl, WM_SETFONT, font as WPARAM, 1);

        let combo = CreateWindowExW(
            0,
            combo_cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (CBS_DROPDOWNLIST as u32),
            sc(64, scale),
            sc(66, scale),
            sc(274, scale),
            sc(120, scale),
            hwnd,
            ID_LANG_COMBO as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(combo, WM_SETFONT, font as WPARAM, 1);
        let ru = wide("Русский");
        let en = wide("English");
        SendMessageW(combo, CB_ADDSTRING, 0, ru.as_ptr() as LPARAM);
        SendMessageW(combo, CB_ADDSTRING, 0, en.as_ptr() as LPARAM);
        SendMessageW(combo, CB_SETCURSEL, 0, 0);

        let ok_txt = wide("OK");
        let btn_ok = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            ok_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_DEFPUSHBUTTON as u32),
            sc(190, scale),
            sc(138, scale),
            sc(75, scale),
            sc(26, scale),
            hwnd,
            ID_LANG_OK as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(btn_ok, WM_SETFONT, font as WPARAM, 1);

        let cancel_txt = wide("Отмена");
        let btn_cancel = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            cancel_txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
            sc(272, scale),
            sc(138, scale),
            sc(75, scale),
            sc(26, scale),
            hwnd,
            ID_LANG_CANCEL as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(btn_cancel, WM_SETFONT, font as WPARAM, 1);

        let footer_brush = CreateSolidBrush(rgb(240, 240, 240));
        let white_brush = CreateSolidBrush(rgb(255, 255, 255));
        let icon32 = load_app_icon(sc(32, scale));

        LANG_STATE.with(|cell| {
            *cell.borrow_mut() = Some(LangState {
                combo,
                result: None,
                scale,
                icon32,
                footer_brush,
                white_brush,
            });
        });

        ShowWindow(hwnd, SW_SHOW);
        SetFocus(btn_ok);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN {
                SendMessageW(hwnd, WM_COMMAND, ID_LANG_OK, 0);
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE {
                DestroyWindow(hwnd);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        DeleteObject(footer_brush);
        DeleteObject(white_brush);
        DeleteObject(font);

        LANG_STATE.with(|cell| cell.borrow_mut().take().and_then(|s| s.result))
    }
}

// ============================================================================
// 2. ОСНОВНОЙ МАСТЕР УСТАНОВКИ (ЗАДАЧИ -> ГОТОВО К УСТАНОВКЕ -> ПРОГРЕСС -> ГОТОВО)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum WizardPage {
    Tasks,
    Ready,
    Installing,
    Finished,
}

struct InstallBgProgress {
    pct: i32,
    status: String,
    done: Option<Result<PathBuf, String>>,
}

struct WizardState {
    page: WizardPage,
    opts: InstallOpts,
    install_dir: PathBuf,
    is_update: bool,
    admin: bool,
    scale: f32,
    white_brush: *mut core::ffi::c_void,
    footer_brush: *mut core::ffi::c_void,
    summary_brush: *mut core::ffi::c_void,
    lbl_title: HWND,
    lbl_sub: HWND,
    lbl_desc: HWND,
    lbl_group: HWND,
    chk_autostart: HWND,
    chk_desktop: HWND,
    chk_startmenu: HWND,
    edit_summary: HWND,
    lbl_progress: HWND,
    bar_progress: HWND,
    chk_launch: HWND,
    btn_back: HWND,
    btn_next: HWND,
    btn_cancel: HWND,
    bg: Option<Arc<Mutex<InstallBgProgress>>>,
    installed_exe: Option<PathBuf>,
}

thread_local! {
    static WIZ_PTR: Cell<*mut WizardState> = const { Cell::new(std::ptr::null_mut()) };
}

unsafe fn with_wiz<R>(f: impl FnOnce(&mut WizardState) -> R) -> Option<R> {
    let ptr = WIZ_PTR.with(|c| c.get());
    if ptr.is_null() {
        None
    } else {
        Some(f(unsafe { &mut *ptr }))
    }
}

fn tr(lang: Lang, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

unsafe fn set_text(hwnd: HWND, s: &str) {
    let w = wide(s);
    unsafe { SetWindowTextW(hwnd, w.as_ptr()) };
}

/// Рисует фирменную иллюстрацию коробки с диском/курсором в правом верхнем углу мастера (как в Chronos / Inno Setup).
unsafe fn draw_package_illustration(hdc: *mut core::ffi::c_void, right_x: i32, scale: f32) {
    let bx = right_x - sc(58, scale);
    let by = sc(14, scale);

    unsafe {
        let pen_blue = CreatePen(PS_SOLID, sc(2, scale).max(1), rgb(34, 130, 226));
        let pen_gray = CreatePen(PS_SOLID, sc(2, scale).max(1), rgb(118, 122, 128));
        let hollow = GetStockObject(HOLLOW_BRUSH);
        let white_br = CreateSolidBrush(rgb(255, 255, 255));

        let old_pen = SelectObject(hdc, pen_blue);
        let old_br = SelectObject(hdc, hollow);

        // Коробка в изометрии
        let top_flap = [
            windows_sys::Win32::Foundation::POINT { x: bx + sc(6, scale), y: by + sc(8, scale) },
            windows_sys::Win32::Foundation::POINT { x: bx + sc(28, scale), y: by + sc(3, scale) },
            windows_sys::Win32::Foundation::POINT { x: bx + sc(44, scale), y: by + sc(10, scale) },
            windows_sys::Win32::Foundation::POINT { x: bx + sc(22, scale), y: by + sc(15, scale) },
        ];
        Polygon(hdc, top_flap.as_ptr(), 4);

        MoveToEx(hdc, bx + sc(10, scale), by + sc(12, scale), std::ptr::null_mut());
        LineTo(hdc, bx + sc(10, scale), by + sc(38, scale));
        LineTo(hdc, bx + sc(28, scale), by + sc(43, scale));
        LineTo(hdc, bx + sc(42, scale), by + sc(37, scale));
        LineTo(hdc, bx + sc(42, scale), by + sc(10, scale));
        MoveToEx(hdc, bx + sc(28, scale), by + sc(14, scale), std::ptr::null_mut());
        LineTo(hdc, bx + sc(28, scale), by + sc(43, scale));

        // Круглый значок диска/курсора поверх угла коробки
        SelectObject(hdc, pen_gray);
        SelectObject(hdc, white_br);
        Ellipse(
            hdc,
            bx + sc(4, scale),
            by + sc(17, scale),
            bx + sc(28, scale),
            by + sc(41, scale),
        );
        SelectObject(hdc, hollow);
        Ellipse(
            hdc,
            bx + sc(7, scale),
            by + sc(20, scale),
            bx + sc(25, scale),
            by + sc(38, scale),
        );

        // Маленький курсор-стрелка внутри круга
        let arrow = [
            windows_sys::Win32::Foundation::POINT { x: bx + sc(13, scale), y: by + sc(23, scale) },
            windows_sys::Win32::Foundation::POINT { x: bx + sc(13, scale), y: by + sc(34, scale) },
            windows_sys::Win32::Foundation::POINT { x: bx + sc(16, scale), y: by + sc(31, scale) },
            windows_sys::Win32::Foundation::POINT { x: bx + sc(20, scale), y: by + sc(31, scale) },
        ];
        Polygon(hdc, arrow.as_ptr(), 4);

        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_br);
        DeleteObject(pen_blue);
        DeleteObject(pen_gray);
        DeleteObject(white_br);
    }
}

unsafe fn apply_wizard_page(hwnd: HWND, st: &mut WizardState) {
    let lang = st.opts.lang;
    let show = |h: HWND, vis: bool| unsafe {
        ShowWindow(h, if vis { SW_SHOW } else { SW_HIDE });
    };

    show(st.lbl_desc, matches!(st.page, WizardPage::Tasks | WizardPage::Ready | WizardPage::Finished));
    show(st.lbl_group, st.page == WizardPage::Tasks);
    show(st.chk_autostart, st.page == WizardPage::Tasks);
    show(st.chk_desktop, st.page == WizardPage::Tasks);
    show(st.chk_startmenu, st.page == WizardPage::Tasks);
    show(st.edit_summary, st.page == WizardPage::Ready);
    show(st.lbl_progress, st.page == WizardPage::Installing);
    show(st.bar_progress, st.page == WizardPage::Installing);
    show(st.chk_launch, st.page == WizardPage::Finished);

    match st.page {
        WizardPage::Tasks => unsafe {
            set_text(
                st.lbl_title,
                tr(lang, "Выберите дополнительные задачи", "Select Additional Tasks"),
            );
            set_text(
                st.lbl_sub,
                tr(
                    lang,
                    "Какие дополнительные задачи необходимо выполнить?",
                    "Which additional tasks should be performed?",
                ),
            );
            set_text(
                st.lbl_desc,
                tr(
                    lang,
                    "Выберите дополнительные задачи, которые должны выполняться при установке BLOKIROVKA, после этого нажмите «Далее»:",
                    "Select the additional tasks you would like Setup to perform while installing BLOKIROVKA, then click Next:",
                ),
            );
            set_text(st.lbl_group, tr(lang, "Дополнительно:", "Additional tasks:"));
            show(st.btn_back, false);
            show(st.btn_next, true);
            show(st.btn_cancel, true);
            EnableWindow(st.btn_cancel, 1);
            set_text(st.btn_next, tr(lang, "Далее", "Next"));
            SetFocus(st.btn_next);
        },
        WizardPage::Ready => unsafe {
            let upd = st.is_update;
            set_text(
                st.lbl_title,
                if upd {
                    tr(lang, "Обновление BLOKIROVKA", "Update BLOKIROVKA")
                } else {
                    tr(lang, "Всё готово к установке", "Ready to Install")
                },
            );
            set_text(
                st.lbl_sub,
                if upd {
                    tr(
                        lang,
                        "BLOKIROVKA уже установлена на вашем компьютере.",
                        "BLOKIROVKA is already installed on your computer.",
                    )
                } else {
                    tr(
                        lang,
                        "Программа установки готова начать установку BLOKIROVKA на ваш компьютер.",
                        "Setup is now ready to begin installing BLOKIROVKA on your computer.",
                    )
                },
            );
            set_text(
                st.lbl_desc,
                if upd {
                    tr(
                        lang,
                        "Нажмите «Обновить», чтобы заменить файлы приложения (настройки и подписки сохранятся).",
                        "Click Update to replace the app files (your settings and subscriptions will be kept).",
                    )
                } else {
                    tr(
                        lang,
                        "Нажмите «Установить», чтобы продолжить, или «Назад», если вы хотите просмотреть или изменить опции установки.",
                        "Click Install to continue with the installation, or click Back if you want to review or change any settings.",
                    )
                },
            );

            let mut summary = String::new();
            summary.push_str(tr(lang, "Папка установки:\r\n      ", "Destination location:\r\n      "));
            summary.push_str(&st.install_dir.display().to_string());
            if st.opts.autostart || st.opts.desktop_shortcut || st.opts.start_menu_shortcut {
                summary.push_str(tr(
                    lang,
                    "\r\n\r\nДополнительные задачи:\r\n      Дополнительно:",
                    "\r\n\r\nAdditional tasks:\r\n      Additional tasks:",
                ));
                if st.opts.autostart {
                    summary.push_str(tr(
                        lang,
                        "\r\n            Запускать вместе с Windows",
                        "\r\n            Launch at Windows startup",
                    ));
                }
                if st.opts.desktop_shortcut {
                    summary.push_str(tr(
                        lang,
                        "\r\n            Ярлык на рабочем столе",
                        "\r\n            Create a desktop shortcut",
                    ));
                }
                if st.opts.start_menu_shortcut {
                    summary.push_str(tr(
                        lang,
                        "\r\n            Закрепить в меню «Пуск»",
                        "\r\n            Create a Start Menu shortcut",
                    ));
                }
            }
            set_text(st.edit_summary, &summary);

            show(st.btn_back, true);
            show(st.btn_next, true);
            show(st.btn_cancel, true);
            EnableWindow(st.btn_cancel, 1);
            set_text(st.btn_back, tr(lang, "Назад", "Back"));
            set_text(
                st.btn_next,
                if upd {
                    tr(lang, "Обновить", "Update")
                } else {
                    tr(lang, "Установить", "Install")
                },
            );
            SetFocus(st.btn_next);
        },
        WizardPage::Installing => unsafe {
            let upd = st.is_update;
            set_text(
                st.lbl_title,
                if upd {
                    tr(lang, "Обновление", "Updating")
                } else {
                    tr(lang, "Установка", "Installing")
                },
            );
            set_text(
                st.lbl_sub,
                if upd {
                    tr(
                        lang,
                        "Пожалуйста, подождите, пока BLOKIROVKA обновляется на вашем компьютере.",
                        "Please wait while Setup updates BLOKIROVKA on your computer.",
                    )
                } else {
                    tr(
                        lang,
                        "Пожалуйста, подождите, пока BLOKIROVKA устанавливается на ваш компьютер.",
                        "Please wait while Setup installs BLOKIROVKA on your computer.",
                    )
                },
            );
            show(st.btn_back, false);
            show(st.btn_next, false);
            show(st.btn_cancel, true);
            EnableWindow(st.btn_cancel, 0);

            let bg = Arc::new(Mutex::new(InstallBgProgress {
                pct: 5,
                status: tr(lang, "Подготовка файлов...", "Preparing files...").to_string(),
                done: None,
            }));
            st.bg = Some(bg.clone());
            let dir_bg = st.install_dir.clone();
            let opts_bg = st.opts.clone();
            let is_adm = st.admin;

            std::thread::spawn(move || {
                let res = run_install(&dir_bg, &opts_bg, is_adm, |pct, msg| {
                    let mut g = bg.lock().unwrap_or_else(|e| e.into_inner());
                    g.pct = pct;
                    g.status = msg.to_string();
                })
                .map_err(|e| format!("{e:#}"));
                bg.lock().unwrap_or_else(|e| e.into_inner()).done = Some(res);
            });
            SetTimer(hwnd, ID_TIMER_INSTALL, 60, None);
        },
        WizardPage::Finished => unsafe {
            let upd = st.is_update;
            set_text(
                st.lbl_title,
                if upd {
                    tr(
                        lang,
                        "Обновление BLOKIROVKA завершено",
                        "Completing the BLOKIROVKA Update",
                    )
                } else {
                    tr(
                        lang,
                        "Завершение мастера установки BLOKIROVKA",
                        "Completing the BLOKIROVKA Setup Wizard",
                    )
                },
            );
            set_text(
                st.lbl_sub,
                if upd {
                    tr(
                        lang,
                        "Обновление BLOKIROVKA завершено.",
                        "Setup has finished updating BLOKIROVKA.",
                    )
                } else {
                    tr(
                        lang,
                        "Установка BLOKIROVKA завершена.",
                        "Setup has finished installing BLOKIROVKA.",
                    )
                },
            );
            set_text(
                st.lbl_desc,
                tr(
                    lang,
                    "Программа установлена на ваш компьютер. Нажмите «Завершить», чтобы выйти из программы установки.",
                    "The application has been installed on your computer. Click Finish to exit Setup.",
                ),
            );
            show(st.btn_back, false);
            show(st.btn_cancel, false);
            show(st.btn_next, true);
            set_text(st.btn_next, tr(lang, "Завершить", "Finish"));
            SetFocus(st.btn_next);
        },
    }

    unsafe { InvalidateRect(hwnd, std::ptr::null(), 1) };
}

unsafe extern "system" fn wizard_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as *mut core::ffi::c_void;
            let ctrl = lparam as HWND;
            if let Some(brush) = unsafe {
                with_wiz(|st| {
                    if ctrl == st.edit_summary {
                        SetBkMode(hdc, 2); // OPAQUE
                        SetBkColor(hdc, rgb(242, 242, 242));
                        SetTextColor(hdc, rgb(20, 20, 20));
                        st.summary_brush as LRESULT
                    } else {
                        SetBkMode(hdc, TRANSPARENT as i32);
                        SetTextColor(hdc, rgb(18, 18, 18));
                        st.white_brush as LRESULT
                    }
                })
            } {
                return brush;
            }
            return unsafe { GetStockObject(WHITE_BRUSH) as LRESULT };
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetClientRect(hwnd, &mut rc) };

            unsafe {
                with_wiz(|st| {
                    let footer_h = sc(52, st.scale);
                    let top_rc = RECT {
                        left: 0,
                        top: 0,
                        right: rc.right,
                        bottom: rc.bottom - footer_h,
                    };
                    let bot_rc = RECT {
                        left: 0,
                        top: rc.bottom - footer_h,
                        right: rc.right,
                        bottom: rc.bottom,
                    };
                    FillRect(hdc, &top_rc, st.white_brush);
                    FillRect(hdc, &bot_rc, st.footer_brush);

                    let pen = CreatePen(PS_SOLID, 1, rgb(222, 222, 222));
                    let old_pen = SelectObject(hdc, pen);
                    MoveToEx(hdc, 0, rc.bottom - footer_h, std::ptr::null_mut());
                    LineTo(hdc, rc.right, rc.bottom - footer_h);
                    SelectObject(hdc, old_pen);
                    DeleteObject(pen);

                    draw_package_illustration(hdc, rc.right, st.scale);
                });
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        WM_TIMER => {
            if wparam == ID_TIMER_INSTALL {
                let mut finished_res: Option<Result<PathBuf, String>> = None;
                unsafe {
                    with_wiz(|st| {
                        if let Some(bg) = &st.bg {
                            let (pct, status, done) = {
                                let g = bg.lock().unwrap_or_else(|e| e.into_inner());
                                (g.pct, g.status.clone(), g.done.clone())
                            };
                            set_text(st.lbl_progress, &status);
                            SendMessageW(st.bar_progress, PBM_SETPOS, pct as WPARAM, 0);
                            if done.is_some() {
                                finished_res = done;
                            }
                        }
                    });
                }
                if let Some(res) = finished_res {
                    unsafe { KillTimer(hwnd, ID_TIMER_INSTALL) };
                    match res {
                        Ok(exe_path) => {
                            unsafe {
                                with_wiz(|st| {
                                    st.installed_exe = Some(exe_path);
                                    st.page = WizardPage::Finished;
                                    apply_wizard_page(hwnd, st);
                                });
                            }
                        }
                        Err(err) => {
                            let t = wide("BLOKIROVKA Setup");
                            let m = wide(&format!("Ошибка установки:\n{err}"));
                            unsafe {
                                MessageBoxW(hwnd, m.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
                                DestroyWindow(hwnd);
                            }
                        }
                    }
                }
            }
            return 0;
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if id == ID_BTN_BACK {
                unsafe {
                    with_wiz(|st| {
                        if st.page == WizardPage::Ready {
                            st.page = WizardPage::Tasks;
                            apply_wizard_page(hwnd, st);
                        }
                    });
                }
                return 0;
            } else if id == ID_BTN_NEXT {
                let mut should_close = false;
                let mut launch_exe: Option<(PathBuf, bool)> = None;
                let mut try_elevate: Option<InstallOpts> = None;

                unsafe {
                    with_wiz(|st| match st.page {
                        WizardPage::Tasks => {
                            st.opts.autostart =
                                SendMessageW(st.chk_autostart, BM_GETCHECK, 0, 0) != 0;
                            st.opts.desktop_shortcut =
                                SendMessageW(st.chk_desktop, BM_GETCHECK, 0, 0) != 0;
                            st.opts.start_menu_shortcut =
                                SendMessageW(st.chk_startmenu, BM_GETCHECK, 0, 0) != 0;
                            st.page = WizardPage::Ready;
                            apply_wizard_page(hwnd, st);
                        }
                        WizardPage::Ready => {
                            if !st.admin {
                                try_elevate = Some(st.opts.clone());
                            } else {
                                st.page = WizardPage::Installing;
                                apply_wizard_page(hwnd, st);
                            }
                        }
                        WizardPage::Finished => {
                            let want_run = SendMessageW(st.chk_launch, BM_GETCHECK, 0, 0) != 0;
                            if want_run {
                                if let Some(exe) = &st.installed_exe {
                                    launch_exe = Some((exe.clone(), st.admin));
                                }
                            }
                            should_close = true;
                        }
                        WizardPage::Installing => {}
                    });
                }

                if let Some(opts_for_uac) = try_elevate {
                    if relaunch_wizard_as_admin(hwnd, &opts_for_uac).is_ok() {
                        should_close = true;
                    } else {
                        unsafe {
                            with_wiz(|st| {
                                st.page = WizardPage::Installing;
                                apply_wizard_page(hwnd, st);
                            });
                        }
                    }
                }

                if let Some((exe, is_adm)) = launch_exe {
                    if let Some(dir) = exe.parent() {
                        let mut cmd = Command::new(&exe);
                        if is_adm {
                            cmd.arg("--elevated");
                        }
                        let _ = cmd.current_dir(dir).spawn();
                    }
                }
                if should_close {
                    unsafe { DestroyWindow(hwnd) };
                }
                return 0;
            } else if id == ID_BTN_CANCEL {
                let can_cancel = unsafe {
                    with_wiz(|s| s.page != WizardPage::Installing)
                }
                .unwrap_or(true);
                if can_cancel {
                    unsafe { DestroyWindow(hwnd) };
                }
                return 0;
            }
        }
        WM_CLOSE => {
            let can_cancel = unsafe {
                with_wiz(|s| s.page != WizardPage::Installing)
            }
            .unwrap_or(true);
            if can_cancel {
                unsafe { DestroyWindow(hwnd) };
            }
            return 0;
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn run_setup_wizard(
    install_dir: PathBuf,
    initial_opts: InstallOpts,
    start_page: WizardPage,
    admin: bool,
    scale: f32,
) {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let cls_name = wide("BlokirovkaSetupWizardCls");
        let icon16 = load_app_icon(sc(16, scale));
        let icon32 = load_app_icon(sc(32, scale));

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wizard_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon32,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetStockObject(WHITE_BRUSH),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let win_title = match initial_opts.lang {
            Lang::Ru => format!("Установка - BLOKIROVKA, версия {}", env!("CARGO_PKG_VERSION")),
            Lang::En => format!("Setup - BLOKIROVKA, version {}", env!("CARGO_PKG_VERSION")),
        };
        let win_title_w = wide(&win_title);

        let hwnd = create_centered_window(
            &cls_name,
            &win_title_w,
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            sc(510, scale),
            sc(372, scale),
        );
        if hwnd.is_null() {
            return;
        }
        if !icon16.is_null() {
            SendMessageW(hwnd, WM_SETICON, 0, icon16 as LPARAM);
        }
        if !icon32.is_null() {
            SendMessageW(hwnd, WM_SETICON, 1, icon32 as LPARAM);
        }

        let font_reg = make_font(9, FW_NORMAL as i32, scale);
        let font_bold = make_font(9, FW_BOLD as i32, scale);

        let static_cls = wide("STATIC");
        let btn_cls = wide("BUTTON");
        let edit_cls = wide("EDIT");
        let prog_cls = wide("msctls_progress32");

        let mk_static = |x: i32, y: i32, w: i32, h: i32, bold: bool| -> HWND {
            let c = CreateWindowExW(
                0,
                static_cls.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE,
                sc(x, scale),
                sc(y, scale),
                sc(w, scale),
                sc(h, scale),
                hwnd,
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            SendMessageW(c, WM_SETFONT, (if bold { font_bold } else { font_reg }) as WPARAM, 1);
            c
        };

        let lbl_title = mk_static(20, 14, 415, 20, true);
        let lbl_sub = mk_static(34, 34, 405, 22, false);
        let lbl_desc = mk_static(34, 74, 435, 38, false);
        let lbl_group = mk_static(34, 120, 380, 20, false);

        let auto_lbl = wide(tr(
            initial_opts.lang,
            "Запускать вместе с Windows",
            "Launch at Windows startup",
        ));
        let chk_autostart = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            auto_lbl.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_AUTOCHECKBOX as u32),
            sc(38, scale),
            sc(144, scale),
            sc(380, scale),
            sc(22, scale),
            hwnd,
            ID_CHK_AUTOSTART as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(chk_autostart, WM_SETFONT, font_reg as WPARAM, 1);
        SendMessageW(
            chk_autostart,
            BM_SETCHECK,
            if initial_opts.autostart { 1 } else { 0 },
            0,
        );

        let desk_lbl = wide(tr(
            initial_opts.lang,
            "Ярлык на рабочем столе",
            "Create a desktop shortcut",
        ));
        let chk_desktop = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            desk_lbl.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_AUTOCHECKBOX as u32),
            sc(38, scale),
            sc(170, scale),
            sc(380, scale),
            sc(22, scale),
            hwnd,
            ID_CHK_DESKTOP as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(chk_desktop, WM_SETFONT, font_reg as WPARAM, 1);
        SendMessageW(
            chk_desktop,
            BM_SETCHECK,
            if initial_opts.desktop_shortcut { 1 } else { 0 },
            0,
        );

        let start_lbl = wide(tr(
            initial_opts.lang,
            "Закрепить в меню «Пуск»",
            "Create a Start Menu shortcut",
        ));
        let chk_startmenu = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            start_lbl.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_AUTOCHECKBOX as u32),
            sc(38, scale),
            sc(196, scale),
            sc(380, scale),
            sc(22, scale),
            hwnd,
            ID_CHK_STARTMENU as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(chk_startmenu, WM_SETFONT, font_reg as WPARAM, 1);
        SendMessageW(
            chk_startmenu,
            BM_SETCHECK,
            if initial_opts.start_menu_shortcut { 1 } else { 0 },
            0,
        );

        let edit_summary = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD
                | WS_BORDER
                | (ES_MULTILINE as u32)
                | (ES_READONLY as u32)
                | (ES_AUTOVSCROLL as u32),
            sc(34, scale),
            sc(116, scale),
            sc(440, scale),
            sc(182, scale),
            hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(edit_summary, WM_SETFONT, font_reg as WPARAM, 1);

        let lbl_progress = mk_static(34, 120, 440, 22, false);
        let bar_progress = CreateWindowExW(
            0,
            prog_cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD,
            sc(34, scale),
            sc(146, scale),
            sc(440, scale),
            sc(20, scale),
            hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(bar_progress, PBM_SETRANGE32, 0, 100);

        let launch_lbl = wide(tr(
            initial_opts.lang,
            "Запустить BLOKIROVKA",
            "Launch BLOKIROVKA",
        ));
        let chk_launch = CreateWindowExW(
            0,
            btn_cls.as_ptr(),
            launch_lbl.as_ptr(),
            WS_CHILD | WS_TABSTOP | (BS_AUTOCHECKBOX as u32),
            sc(38, scale),
            sc(132, scale),
            sc(360, scale),
            sc(22, scale),
            hwnd,
            ID_CHK_LAUNCH as *mut _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(chk_launch, WM_SETFONT, font_reg as WPARAM, 1);
        SendMessageW(chk_launch, BM_SETCHECK, 1, 0);

        let mk_btn = |id: usize, x: i32, text: &str, def: bool| -> HWND {
            let t = wide(text);
            let b = CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                t.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | (if def { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON } as u32),
                sc(x, scale),
                sc(333, scale),
                sc(78, scale),
                sc(25, scale),
                hwnd,
                id as *mut _,
                hinst,
                std::ptr::null(),
            );
            SendMessageW(b, WM_SETFONT, font_reg as WPARAM, 1);
            b
        };

        let btn_back = mk_btn(ID_BTN_BACK, 252, tr(initial_opts.lang, "Назад", "Back"), false);
        let btn_next = mk_btn(ID_BTN_NEXT, 336, tr(initial_opts.lang, "Далее", "Next"), true);
        let btn_cancel = mk_btn(
            ID_BTN_CANCEL,
            420,
            tr(initial_opts.lang, "Отмена", "Cancel"),
            false,
        );

        let white_brush = CreateSolidBrush(rgb(255, 255, 255));
        let footer_brush = CreateSolidBrush(rgb(240, 240, 240));
        let summary_brush = CreateSolidBrush(rgb(242, 242, 242));

        let is_update = install_dir.join("blokirovka.exe").exists();
        let wiz = WizardState {
            page: start_page,
            opts: initial_opts,
            install_dir,
            is_update,
            admin,
            scale,
            white_brush,
            footer_brush,
            summary_brush,
            lbl_title,
            lbl_sub,
            lbl_desc,
            lbl_group,
            chk_autostart,
            chk_desktop,
            chk_startmenu,
            edit_summary,
            lbl_progress,
            bar_progress,
            chk_launch,
            btn_back,
            btn_next,
            btn_cancel,
            bg: None,
            installed_exe: None,
        };
        let wiz_box = Box::into_raw(Box::new(wiz));
        WIZ_PTR.with(|c| c.set(wiz_box));
        apply_wizard_page(hwnd, &mut *wiz_box);

        ShowWindow(hwnd, SW_SHOW);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN {
                SendMessageW(hwnd, WM_COMMAND, ID_BTN_NEXT, 0);
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE {
                SendMessageW(hwnd, WM_COMMAND, ID_BTN_CANCEL, 0);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let ptr = WIZ_PTR.with(|c| c.replace(std::ptr::null_mut()));
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
        }

        DeleteObject(white_brush);
        DeleteObject(footer_brush);
        DeleteObject(summary_brush);
        DeleteObject(font_reg);
        DeleteObject(font_bold);
    }
}

// ============================================================================
// 3. УСТАНОВКА ФАЙЛОВ, ЯРЛЫКОВ И ЗАДАЧ ПЛАНИРОВЩИКА
// ============================================================================

fn run_install(
    install_dir: &Path,
    opts: &InstallOpts,
    admin: bool,
    mut progress: impl FnMut(i32, &str),
) -> anyhow::Result<PathBuf> {
    let lang = opts.lang;
    progress(
        10,
        tr(
            lang,
            "Остановка запущенных экземпляров...",
            "Stopping running instances...",
        ),
    );
    for proc_name in ["blokirovka.exe", "BLOKIROVKA-VPN.exe", "sing-box.exe", "winws.exe"] {
        let _ = Command::new("taskkill")
            .args(["/F", "/IM", proc_name])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    if admin {
        let _ = Command::new("sc")
            .args(["stop", "WinDivert"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(250));

    progress(
        35,
        tr(
            lang,
            "Распаковка файлов BLOKIROVKA и драйвера WinDivert...",
            "Extracting BLOKIROVKA and WinDivert files...",
        ),
    );
    std::fs::create_dir_all(install_dir)?;
    let exe_dst = install_dir.join("blokirovka.exe");
    write_payload_over(&exe_dst, PAYLOAD_EXE)?;
    write_payload_over(&install_dir.join("xray.exe"), PAYLOAD_XRAY)?;
    write_payload_over(&install_dir.join("Xray-LICENSE.txt"), PAYLOAD_XRAY_LICENSE)?;
    let _ = write_payload_over(&install_dir.join("WinDivert.dll"), PAYLOAD_DLL)
        .or_else(|e| if install_dir.join("WinDivert.dll").exists() { Ok(()) } else { Err(e) });
    let _ = write_payload_over(&install_dir.join("WinDivert64.sys"), PAYLOAD_SYS)
        .or_else(|e| if install_dir.join("WinDivert64.sys").exists() { Ok(()) } else { Err(e) });

    progress(
        60,
        tr(
            lang,
            "Подготовка конфигурации...",
            "Preparing configuration...",
        ),
    );
    let data_root = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Blokirovka");
    let runtime_dir = data_root.join("runtime");
    std::fs::create_dir_all(&runtime_dir)?;

    let cfg_path = data_root.join("config.toml");
    if !cfg_path.exists() {
        let initial_cfg = format!(
            "version = 4\n\n[ui]\nautostart = {}\nalways_admin = {}\nfast_autostart = {}\n\n[auto.game_mode]\nrelax_dpi = false\npause_vpn_in_game = false\n",
            opts.autostart,
            admin,
            opts.autostart && admin
        );
        let _ = std::fs::write(&cfg_path, initial_cfg);
    }

    progress(
        78,
        tr(lang, "Создание ярлыков...", "Creating shortcuts..."),
    );
    let _ = create_shortcuts(&exe_dst, opts.desktop_shortcut, opts.start_menu_shortcut);

    if admin {
        progress(
            92,
            tr(
                lang,
                "Настройка запуска без запроса UAC...",
                "Configuring elevated launch...",
            ),
        );
        if let Some(sid) = current_sid() {
            let launch_xml = build_task_xml(
                &exe_dst,
                &sid,
                "BLOKIROVKA: запуск с правами администратора без запроса UAC",
                "<Triggers />",
                "Parallel",
                "--elevated",
            );
            let _ = register_task(LAUNCH_TASK, &launch_xml);
            let _ = std::fs::write(
                runtime_dir.join("elevated.ready"),
                format!("{TASK_REV}\n{}", exe_dst.display()),
            );

            if opts.autostart {
                let fast_triggers = format!(
                    "<Triggers>\n    <LogonTrigger>\n      <Enabled>true</Enabled>\n      <UserId>{sid}</UserId>\n    </LogonTrigger>\n  </Triggers>"
                );
                let fast_xml = build_task_xml(
                    &exe_dst,
                    &sid,
                    "BLOKIROVKA: быстрый автозапуск при входе с высоким приоритетом",
                    &fast_triggers,
                    "IgnoreNew",
                    "--elevated --silent",
                );
                let _ = register_task(FAST_AUTOSTART_TASK, &fast_xml);
                let _ = std::fs::write(
                    runtime_dir.join("fast_autostart.ready"),
                    format!("{FAST_TASK_REV}\n{}", exe_dst.display()),
                );
                remove_hkcu_run();
            }
        }
    }

    let uninstall_dst = install_dir.join("uninstall.exe");
    if let Ok(self_exe) = std::env::current_exe() {
        if let Ok(bytes) = std::fs::read(&self_exe) {
            let _ = write_payload_over(&uninstall_dst, &bytes);
        } else {
            let _ = std::fs::copy(&self_exe, &uninstall_dst);
        }
    }
    register_uninstall_entry(install_dir, &exe_dst);

    progress(100, tr(lang, "Готово!", "Done!"));
    std::thread::sleep(std::time::Duration::from_millis(200));
    Ok(exe_dst)
}

fn write_payload_over(dst: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Ok(meta) = std::fs::metadata(dst) {
        if meta.len() == data.len() as u64 {
            if let Ok(existing) = std::fs::read(dst) {
                if existing == data {
                    return Ok(());
                }
            }
        }
    }
    if std::fs::write(dst, data).is_ok() {
        return Ok(());
    }
    let prev = dst.with_extension("prev");
    let _ = std::fs::remove_file(&prev);
    std::fs::rename(dst, &prev)?;
    match std::fs::write(dst, data) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::rename(&prev, dst);
            Err(err)
        }
    }
}

fn create_shortcuts(exe: &Path, include_desktop: bool, include_start_menu: bool) -> anyhow::Result<()> {
    let mut targets = Vec::new();
    if include_start_menu {
        if let Some(roaming) = dirs::config_dir() {
            targets.push(
                roaming
                    .join(r"Microsoft\Windows\Start Menu\Programs")
                    .join("BLOKIROVKA.lnk"),
            );
        }
    }
    if include_desktop {
        if let Some(desktop) = dirs::desktop_dir() {
            targets.push(desktop.join("BLOKIROVKA.lnk"));
        }
    }
    if targets.is_empty() {
        return Ok(());
    }
    let dir_exe = exe.parent().unwrap_or(Path::new(".")).display().to_string();
    let exe_str = exe.display().to_string();
    let mut lines = String::from("$w=New-Object -ComObject WScript.Shell;");
    for link in targets {
        if let Some(p) = link.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        lines.push_str(&format!(
            "$s=$w.CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Description='BLOKIROVKA';$s.Save();",
            quote(&link.display().to_string()),
            quote(&exe_str),
            quote(&dir_exe),
            quote(&exe_str)
        ));
    }
    run_encoded_ps(&lines)
}

fn quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn relaunch_wizard_as_admin(hwnd: HWND, opts: &InstallOpts) -> anyhow::Result<()> {
    let self_exe = std::env::current_exe()?;
    let lang_arg = if opts.lang == Lang::En { "--lang-en" } else { "--lang-ru" };
    let auto_arg = if opts.autostart { "--autostart" } else { "--no-autostart" };
    let desk_arg = if opts.desktop_shortcut { "--desktop" } else { "--no-desktop" };
    let start_arg = if opts.start_menu_shortcut { "--start-menu" } else { "--no-start-menu" };
    let args = format!("--wizard-install {lang_arg} {auto_arg} {desk_arg} {start_arg}");

    let op_w = wide("runas");
    let exe_w = wide(&self_exe.display().to_string());
    let args_w = wide(&args);
    let rc = unsafe {
        ShellExecuteW(
            hwnd,
            op_w.as_ptr(),
            exe_w.as_ptr(),
            args_w.as_ptr(),
            std::ptr::null(),
            SW_SHOW as i32,
        )
    };
    if rc <= 32 {
        anyhow::bail!("ShellExecuteW runas вернул {rc}");
    }
    Ok(())
}

fn run_encoded_ps(script: &str) -> anyhow::Result<()> {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !out.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

fn remove_hkcu_run() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_SET_VALUE,
    ) {
        let _ = key.delete_value("BLOKIROVKA");
        let _ = key.delete_value("Blokirovka");
    }
}

fn register_uninstall_entry(install_dir: &Path, exe_dst: &Path) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let subkey = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BLOKIROVKA";
    if let Ok((key, _)) = hkcu.create_subkey(subkey) {
        let uninstall_exe = install_dir.join("uninstall.exe");
        let uninstall_cmd = format!("\"{}\" --uninstall", uninstall_exe.display());
        let quiet_cmd = format!("\"{}\" --uninstall --silent", uninstall_exe.display());
        let icon = format!("{},0", exe_dst.display());
        let size_kb = ((PAYLOAD_EXE.len() + PAYLOAD_DLL.len() + PAYLOAD_SYS.len()) / 1024) as u32;

        let _ = key.set_value("DisplayName", &"BLOKIROVKA");
        let _ = key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"));
        let _ = key.set_value("Publisher", &"dyr00l");
        let _ = key.set_value("DisplayIcon", &icon);
        let _ = key.set_value("InstallLocation", &install_dir.display().to_string());
        let _ = key.set_value("UninstallString", &uninstall_cmd);
        let _ = key.set_value("QuietUninstallString", &quiet_cmd);
        let _ = key.set_value("URLInfoAbout", &"https://dyr00l.github.io/BLOKIROVKA/");
        let _ = key.set_value("NoModify", &1u32);
        let _ = key.set_value("NoRepair", &1u32);
        let _ = key.set_value("EstimatedSize", &size_kb);
    }
}

fn system_lang() -> Lang {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    if (lang_id & 0x03FF) == 0x19 {
        Lang::Ru
    } else {
        Lang::En
    }
}

fn run_uninstall(install_dir: &Path, silent: bool) -> anyhow::Result<()> {
    let lang = system_lang();
    if !silent {
        let title = wide("BLOKIROVKA");
        let msg = wide(tr(
            lang,
            "Удалить BLOKIROVKA и все установленные файлы программы?",
            "Uninstall BLOKIROVKA and remove all installed program files?",
        ));
        let res = unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                msg.as_ptr(),
                title.as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if res != IDYES {
            return Ok(());
        }
    }

    for img in ["blokirovka.exe", "blokirovka-vpn.exe", "winws.exe"] {
        let _ = Command::new("taskkill")
            .args(["/F", "/IM", img])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    let _ = Command::new("sc")
        .args(["stop", "WinDivert"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("sc")
        .args(["delete", "WinDivert"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    for task in [LAUNCH_TASK, FAST_AUTOSTART_TASK] {
        let _ = Command::new("schtasks")
            .args(["/Delete", "/TN", task, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }

    remove_hkcu_run();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BLOKIROVKA");

    if let Some(desktop) = dirs::desktop_dir() {
        let _ = std::fs::remove_file(desktop.join("BLOKIROVKA.lnk"));
    }
    if let Some(roaming) = dirs::config_dir() {
        let _ = std::fs::remove_file(
            roaming
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join("BLOKIROVKA.lnk"),
        );
    }

    for file in [
        "blokirovka.exe",
        "blokirovka.exe.prev",
        "xray.exe",
        "xray.exe.prev",
        "Xray-LICENSE.txt",
        "Xray-LICENSE.txt.prev",
        "WinDivert.dll",
        "WinDivert.dll.prev",
        "WinDivert64.sys",
        "WinDivert64.sys.prev",
        "sing-box.exe",
    ] {
        let _ = std::fs::remove_file(install_dir.join(file));
    }

    if let Ok(self_exe) = std::env::current_exe() {
        let cmd = format!(
            "ping 127.0.0.1 -n 2 >nul & del /f /q \"{}\" & rmdir /s /q \"{}\"",
            self_exe.display(),
            install_dir.display()
        );
        let _ = Command::new("cmd")
            .args(["/C", &cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }

    if !silent {
        let title = wide("BLOKIROVKA");
        let msg = wide(tr(
            lang,
            "BLOKIROVKA успешно удалена.",
            "BLOKIROVKA has been uninstalled.",
        ));
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                msg.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
    Ok(())
}

fn register_task(task_name: &str, xml: &str) -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(format!("blokirovka-setup-{}.xml", std::process::id()));
    let mut bytes = Vec::with_capacity(xml.len() * 2 + 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&path, bytes)?;
    let out = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            task_name,
            "/XML",
            &path.display().to_string(),
            "/F",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = std::fs::remove_file(&path);
    let out = out?;
    if !out.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

fn current_sid() -> Option<String> {
    let out = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?.trim().trim_end_matches(',');
    let sid = line.rsplit(',').next()?.trim().trim_matches('"');
    sid.starts_with("S-1-").then(|| sid.to_string())
}

fn build_task_xml(
    exe: &Path,
    sid: &str,
    description: &str,
    triggers: &str,
    instances_policy: &str,
    arguments: &str,
) -> String {
    let esc = exe
        .display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{description}</Description>
  </RegistrationInfo>
  {triggers}
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>{instances_policy}</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{esc}"</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn is_admin() -> bool {
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev: TOKEN_ELEVATION = std::mem::zeroed();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elev).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        windows_sys::Win32::Foundation::CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--check") {
        println!(
            "BLOKIROVKA Setup {} · exe={} B · dll={} B · sys={} B",
            env!("CARGO_PKG_VERSION"),
            PAYLOAD_EXE.len(),
            PAYLOAD_DLL.len(),
            PAYLOAD_SYS.len()
        );
        return;
    }

    unsafe {
        SetProcessDPIAware();
    }
    enable_visual_styles();

    let install_dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join("BLOKIROVKA");
    let admin = is_admin();

    if args.iter().any(|a| a == "--uninstall") {
        let silent = args.iter().any(|a| a == "--silent");
        if let Err(err) = run_uninstall(&install_dir, silent) {
            if !silent {
                let t = wide("BLOKIROVKA");
                let m = wide(&format!("{err:#}"));
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        m.as_ptr(),
                        t.as_ptr(),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
            std::process::exit(1);
        }
        return;
    }

    // Режим тихой установки (--silent / --auto-install).
    if args.iter().any(|a| a == "--silent" || a == "--auto-install") {
        let opts = InstallOpts {
            lang: Lang::Ru,
            autostart: !args.iter().any(|a| a == "--no-autostart"),
            desktop_shortcut: !args.iter().any(|a| a == "--no-shortcuts"),
            start_menu_shortcut: !args.iter().any(|a| a == "--no-shortcuts"),
            launch_after: !args.iter().any(|a| a == "--no-launch"),
        };
        if let Ok(exe) = run_install(&install_dir, &opts, admin, |_, _| {}) {
            if opts.launch_after {
                if let Some(dir) = exe.parent() {
                    let mut cmd = Command::new(&exe);
                    if admin {
                        cmd.arg("--elevated");
                    }
                    let _ = cmd.current_dir(dir).spawn();
                }
            }
        }
        return;
    }

    let scale = get_dpi_scale();

    // Продолжение мастера сразу со страницы прогресса после подтверждения UAC.
    if args.iter().any(|a| a == "--wizard-install") {
        let opts = InstallOpts {
            lang: if args.iter().any(|a| a == "--lang-en") {
                Lang::En
            } else {
                Lang::Ru
            },
            autostart: !args.iter().any(|a| a == "--no-autostart"),
            desktop_shortcut: !args.iter().any(|a| a == "--no-desktop"),
            start_menu_shortcut: !args.iter().any(|a| a == "--no-start-menu"),
            launch_after: true,
        };
        run_setup_wizard(install_dir, opts, WizardPage::Installing, admin, scale);
        return;
    }

    let Some(chosen_lang) = show_language_dialog(scale) else {
        return;
    };
    let opts = InstallOpts {
        lang: chosen_lang,
        ..InstallOpts::default()
    };
    let start_page = if install_dir.join("blokirovka.exe").exists() {
        WizardPage::Ready
    } else {
        WizardPage::Tasks
    };
    run_setup_wizard(install_dir, opts, start_page, admin, scale);
}
