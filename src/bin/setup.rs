#![windows_subsystem = "windows"]

//! Автономный установщик `BLOKIROVKA-Setup.exe` со стандартным окном Windows 11 (`TaskDialogIndirect`).
//!
//! Вшивает `blokirovka.exe`, `WinDivert.dll` и `WinDivert64.sys`, ставит их в
//! `%LOCALAPPDATA%\Programs\BLOKIROVKA`, создаёт ярлыки и при выданных правах
//! сразу регистрирует задачи Планировщика (`Launch` + быстрый `FastAutostart`).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use base64::Engine;
use windows_sys::Win32::Foundation::{HWND, LPARAM, S_OK, WPARAM};
use windows_sys::core::BOOL;
use windows_sys::Win32::UI::Controls::{
    TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDE_CONTENT, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_CALLBACK_TIMER, TDF_SHOW_MARQUEE_PROGRESS_BAR, TDF_USE_COMMAND_LINKS,
    TDF_VERIFICATION_FLAG_CHECKED, TDM_CLICK_BUTTON, TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE,
    TDM_SET_ELEMENT_TEXT, TDM_SET_MARQUEE_PROGRESS_BAR, TDN_CREATED, TDN_TIMER,
    TDCBF_CANCEL_BUTTON, TDCBF_OK_BUTTON, TD_ERROR_ICON, TD_INFORMATION_ICON,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK, MB_OK, MessageBoxW, SendMessageW};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PAYLOAD_EXE: &[u8] = include_bytes!("../../target/release/blokirovka.exe");
const PAYLOAD_DLL: &[u8] = include_bytes!("../../vendor/windivert/x64/WinDivert.dll");
const PAYLOAD_SYS: &[u8] = include_bytes!("../../vendor/windivert/x64/WinDivert64.sys");

const LAUNCH_TASK: &str = r"Blokirovka\Launch";
const FAST_AUTOSTART_TASK: &str = r"Blokirovka\FastAutostart";
const TASK_REV: &str = "v3";
const FAST_TASK_REV: &str = "fast-v1";

const BTN_INSTALL_ADMIN: i32 = 100;
const BTN_INSTALL_USER: i32 = 101;
const BTN_RETRY: i32 = 102;

#[derive(Clone)]
struct InstallOpts {
    admin_autostart: bool,
    shortcuts: bool,
    launch_after: bool,
}

impl Default for InstallOpts {
    fn default() -> Self {
        Self {
            admin_autostart: true,
            shortcuts: true,
            launch_after: true,
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Активирует Common Controls v6 через Activation Context, чтобы `TaskDialogIndirect`
/// всегда открывался в нативном стиле Windows 11 без конфликтов манифестов линкера.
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
    let manifest_path = std::env::temp_dir().join("blokirovka-comctl6.manifest");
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
}

/// Вызывает `TaskDialogIndirect` через `LoadLibraryW` + `GetProcAddress` ПОСЛЕ
/// активации Common Controls v6 (`enable_visual_styles`). Если разрешать символ
/// через статический импорт, загрузчик Windows падает до `main()` с ошибкой
/// `Entry Point Not Found` на системах без встроенного манифеста v6.
unsafe fn call_task_dialog(
    cfg: *const TASKDIALOGCONFIG,
    button: *mut i32,
    radio_button: *mut i32,
    verification: *mut BOOL,
) -> i32 {
    type FnTaskDialogIndirect = unsafe extern "system" fn(
        *const TASKDIALOGCONFIG,
        *mut i32,
        *mut i32,
        *mut BOOL,
    ) -> i32;

    let dll = wide("comctl32.dll");
    let module = unsafe { LoadLibraryW(dll.as_ptr()) };
    if !module.is_null() {
        let sym = b"TaskDialogIndirect\0";
        if let Some(proc_addr) = unsafe { GetProcAddress(module, sym.as_ptr()) } {
            let func: FnTaskDialogIndirect = unsafe { std::mem::transmute(proc_addr) };
            return unsafe { func(cfg, button, radio_button, verification) };
        }
    }

    let title = wide("BLOKIROVKA");
    let msg = wide("Не удалось загрузить интерфейс установки (comctl32 v6).");
    unsafe { MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title.as_ptr(), MB_OK) };
    -1
}

struct ProgressState {
    status: String,
    done: Option<Result<PathBuf, String>>,
    closed: bool,
}

unsafe extern "system" fn welcome_callback(
    hwnd: HWND,
    msg: u32,
    _wparam: WPARAM,
    _lparam: LPARAM,
    lp_ref_data: isize,
) -> windows_sys::core::HRESULT {
    if msg == TDN_CREATED as u32 && lp_ref_data == 0 {
        unsafe {
            SendMessageW(
                hwnd,
                TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE as u32,
                BTN_INSTALL_ADMIN as WPARAM,
                1,
            );
        }
    }
    S_OK
}

unsafe extern "system" fn progress_callback(
    hwnd: HWND,
    msg: u32,
    _wparam: WPARAM,
    _lparam: LPARAM,
    lp_ref_data: isize,
) -> windows_sys::core::HRESULT {
    let state_ptr = lp_ref_data as *const Mutex<ProgressState>;
    if state_ptr.is_null() {
        return S_OK;
    }
    let state = unsafe { &*state_ptr };
    if msg == TDN_CREATED as u32 {
        unsafe {
            SendMessageW(hwnd, TDM_SET_MARQUEE_PROGRESS_BAR as u32, 1, 0);
        }
    } else if msg == TDN_TIMER as u32 {
        let (status, finished) = {
            let mut g = state.lock().unwrap_or_else(|e| e.into_inner());
            let fin = g.done.is_some() && !g.closed;
            if fin {
                g.closed = true;
            }
            (g.status.clone(), fin)
        };
        let w = wide(&status);
        unsafe {
            SendMessageW(
                hwnd,
                TDM_SET_ELEMENT_TEXT as u32,
                TDE_CONTENT as WPARAM,
                w.as_ptr() as LPARAM,
            );
            if finished {
                SendMessageW(hwnd, TDM_CLICK_BUTTON as u32, IDCANCEL as WPARAM, 0);
            }
        }
    }
    S_OK
}

fn show_welcome_dialog(install_dir: &Path, admin: bool) -> Option<InstallOpts> {
    let title = wide("Установка BLOKIROVKA");
    let main_inst = wide("Установить BLOKIROVKA");
    let content = wide(&format!(
        "VPN, Zapret и TgWsProxy в одном приложении.\nПапка установки: {}",
        install_dir.display()
    ));
    let verify = wide("Создать ярлыки в меню «Пуск» и на Рабочем столе");
    let lbl_admin = wide("Установить (рекомендуется)\nДля системного TUN (VPN), Zapret и автозапуска");
    let lbl_user = wide("Установить без прав администратора\nТолько локальный прокси и TgWsProxy");

    let buttons = [
        TASKDIALOG_BUTTON {
            nButtonID: BTN_INSTALL_ADMIN,
            pszButtonText: lbl_admin.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: BTN_INSTALL_USER,
            pszButtonText: lbl_user.as_ptr(),
        },
    ];

    let mut cfg: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.dwFlags = TDF_USE_COMMAND_LINKS
        | TDF_ALLOW_DIALOG_CANCELLATION
        | TDF_VERIFICATION_FLAG_CHECKED;
    cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    cfg.pszWindowTitle = title.as_ptr();
    cfg.pszMainInstruction = main_inst.as_ptr();
    cfg.pszContent = content.as_ptr();
    cfg.pszVerificationText = verify.as_ptr();
    cfg.cButtons = buttons.len() as u32;
    cfg.pButtons = buttons.as_ptr();
    cfg.nDefaultButton = BTN_INSTALL_ADMIN;
    cfg.pfCallback = Some(welcome_callback);
    cfg.lpCallbackData = if admin { 1 } else { 0 };

    let mut clicked: i32 = 0;
    let mut verified: BOOL = 0;
    let hr = unsafe {
        call_task_dialog(
            &cfg,
            &mut clicked,
            std::ptr::null_mut(),
            &mut verified,
        )
    };
    if hr != S_OK || clicked == IDCANCEL {
        return None;
    }
    Some(InstallOpts {
        admin_autostart: clicked == BTN_INSTALL_ADMIN,
        shortcuts: verified != 0,
        launch_after: false,
    })
}

fn run_install_with_dialog(
    install_dir: &Path,
    opts: &InstallOpts,
    admin: bool,
) -> Result<PathBuf, String> {
    let state = Arc::new(Mutex::new(ProgressState {
        status: "Подготовка файлов…".into(),
        done: None,
        closed: false,
    }));
    let state_bg = state.clone();
    let dir_bg = install_dir.to_path_buf();
    let opts_bg = opts.clone();
    std::thread::spawn(move || {
        let res = run_install(&dir_bg, &opts_bg, admin, |msg| {
            state_bg.lock().unwrap_or_else(|e| e.into_inner()).status = msg.to_string();
        })
        .map_err(|e| format!("{e:#}"));
        state_bg.lock().unwrap_or_else(|e| e.into_inner()).done = Some(res);
    });

    let title = wide("Установка BLOKIROVKA");
    let main_inst = wide("Устанавливаю BLOKIROVKA…");
    let content = wide("Подождите несколько секунд.");
    let mut cfg: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.dwFlags = TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER;
    cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    cfg.pszWindowTitle = title.as_ptr();
    cfg.pszMainInstruction = main_inst.as_ptr();
    cfg.pszContent = content.as_ptr();
    cfg.pfCallback = Some(progress_callback);
    cfg.lpCallbackData = Arc::as_ptr(&state) as isize;

    unsafe {
        call_task_dialog(
            &cfg,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }

    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .done
        .clone()
        .unwrap_or_else(|| Err("Установка прервана".into()))
}

fn show_done_dialog(exe: &Path, auto_launch: bool) {
    let title = wide("Установка BLOKIROVKA");
    let main_inst = wide("BLOKIROVKA установлена");
    let dir = exe.parent().unwrap_or(Path::new(".")).display().to_string();
    let content = wide(&format!("Файлы установлены в:\n{dir}"));
    let verify = wide("Запустить BLOKIROVKA сейчас");

    let mut cfg: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.dwFlags = if auto_launch {
        TDF_VERIFICATION_FLAG_CHECKED
    } else {
        0
    };
    cfg.dwCommonButtons = TDCBF_OK_BUTTON;
    cfg.Anonymous1.pszMainIcon = TD_INFORMATION_ICON;
    cfg.pszWindowTitle = title.as_ptr();
    cfg.pszMainInstruction = main_inst.as_ptr();
    cfg.pszContent = content.as_ptr();
    cfg.pszVerificationText = verify.as_ptr();

    let mut clicked: i32 = 0;
    let mut verified: BOOL = 0;
    let hr = unsafe {
        call_task_dialog(
            &cfg,
            &mut clicked,
            std::ptr::null_mut(),
            &mut verified,
        )
    };
    if hr == S_OK && clicked == IDOK && verified != 0 {
        if let Some(dir) = exe.parent() {
            let mut cmd = Command::new(exe);
            if is_admin() {
                cmd.arg("--elevated");
            }
            let _ = cmd.current_dir(dir).spawn();
        }
    }
}

fn show_error_dialog(err: &str) -> bool {
    let title = wide("Установка BLOKIROVKA");
    let main_inst = wide("Не удалось завершить установку");
    let content = wide(err);
    let retry_lbl = wide("Повторить установку");
    let buttons = [TASKDIALOG_BUTTON {
        nButtonID: BTN_RETRY,
        pszButtonText: retry_lbl.as_ptr(),
    }];

    let mut cfg: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
    cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    cfg.Anonymous1.pszMainIcon = TD_ERROR_ICON;
    cfg.pszWindowTitle = title.as_ptr();
    cfg.pszMainInstruction = main_inst.as_ptr();
    cfg.pszContent = content.as_ptr();
    cfg.cButtons = buttons.len() as u32;
    cfg.pButtons = buttons.as_ptr();

    let mut clicked: i32 = 0;
    let _ = unsafe {
        call_task_dialog(
            &cfg,
            &mut clicked,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    clicked == BTN_RETRY
}

fn run_install(
    install_dir: &Path,
    opts: &InstallOpts,
    admin: bool,
    mut progress: impl FnMut(&str),
) -> anyhow::Result<PathBuf> {
    progress("Останавливаю запущенные экземпляры…");
    for proc_name in ["blokirovka.exe", "BLOKIROVKA-VPN.exe", "sing-box.exe", "winws.exe"] {
        let _ = Command::new("taskkill")
            .args(["/F", "/IM", proc_name])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));

    progress("Копирую файлы BLOKIROVKA и WinDivert…");
    std::fs::create_dir_all(install_dir)?;
    let exe_dst = install_dir.join("blokirovka.exe");
    write_payload_over(&exe_dst, PAYLOAD_EXE)?;
    write_payload_over(&install_dir.join("WinDivert.dll"), PAYLOAD_DLL)?;
    write_payload_over(&install_dir.join("WinDivert64.sys"), PAYLOAD_SYS)?;

    let data_root = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Blokirovka");
    let runtime_dir = data_root.join("runtime");
    std::fs::create_dir_all(&runtime_dir)?;

    let cfg_path = data_root.join("config.toml");
    if !cfg_path.exists() {
        let initial_cfg = format!(
            "version = 2\n\n[ui]\nautostart = true\nalways_admin = {}\nfast_autostart = {}\n\n[auto.game_mode]\nrelax_dpi = false\n",
            opts.admin_autostart,
            opts.admin_autostart && admin
        );
        let _ = std::fs::write(&cfg_path, initial_cfg);
    }

    if opts.shortcuts {
        progress("Создаю ярлыки…");
        let _ = create_shortcuts(&exe_dst);
    }

    if opts.admin_autostart && admin {
        progress("Настраиваю права администратора и быстрый автозапуск…");
        if let Some(sid) = current_sid() {
            let launch_xml = build_task_xml(
                &exe_dst,
                &sid,
                "BLOKIROVKA: запуск с правами администратора без запроса UAC",
                "<Triggers />",
                "Parallel",
                "--elevated",
            );
            register_task(LAUNCH_TASK, &launch_xml)?;
            let _ = std::fs::write(
                runtime_dir.join("elevated.ready"),
                format!("{TASK_REV}\n{}", exe_dst.display()),
            );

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
            register_task(FAST_AUTOSTART_TASK, &fast_xml)?;
            let _ = std::fs::write(
                runtime_dir.join("fast_autostart.ready"),
                format!("{FAST_TASK_REV}\n{}", exe_dst.display()),
            );
            remove_hkcu_run();
        }
    }

    if opts.launch_after {
        progress("Запускаю BLOKIROVKA…");
        let mut cmd = Command::new(&exe_dst);
        if opts.admin_autostart && admin {
            cmd.arg("--elevated");
        }
        cmd.current_dir(install_dir).spawn()?;
    }

    Ok(exe_dst)
}

fn write_payload_over(dst: &Path, data: &[u8]) -> std::io::Result<()> {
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

fn create_shortcuts(exe: &Path) -> anyhow::Result<()> {
    let mut targets = Vec::new();
    if let Some(roaming) = dirs::config_dir() {
        targets.push(
            roaming
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join("BLOKIROVKA.lnk"),
        );
    }
    if let Some(desktop) = dirs::desktop_dir() {
        targets.push(desktop.join("BLOKIROVKA.lnk"));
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

fn relaunch_as_admin(opts: &InstallOpts) -> anyhow::Result<()> {
    let self_exe = std::env::current_exe()?;
    let mut args = vec!["--auto-install"];
    if !opts.shortcuts {
        args.push("--no-shortcuts");
    }
    if !opts.launch_after {
        args.push("--no-launch");
    }
    let script = format!(
        "Start-Process -FilePath '{}' -ArgumentList '{}' -Verb RunAs",
        quote(&self_exe.display().to_string()),
        args.join(" ")
    );
    run_encoded_ps(&script)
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
    enable_visual_styles();
    let install_dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join("BLOKIROVKA");
    let admin = is_admin();
    let auto_install = args.iter().any(|a| a == "--auto-install");
    let opts = if auto_install {
        InstallOpts {
            admin_autostart: true,
            shortcuts: !args.iter().any(|a| a == "--no-shortcuts"),
            launch_after: false,
        }
    } else {
        let Some(chosen) = show_welcome_dialog(&install_dir, admin) else {
            return;
        };
        if chosen.admin_autostart && !admin {
            if let Err(err) = relaunch_as_admin(&chosen) {
                let _ = show_error_dialog(&format!("Не удалось запросить права администратора: {err}"));
            }
            return;
        }
        chosen
    };

    let auto_launch = !args.iter().any(|a| a == "--no-launch");
    loop {
        match run_install_with_dialog(&install_dir, &opts, admin) {
            Ok(exe) => {
                show_done_dialog(&exe, auto_launch);
                break;
            }
            Err(err) => {
                if !show_error_dialog(&err) {
                    break;
                }
            }
        }
    }
}
