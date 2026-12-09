#![windows_subsystem = "windows"]

//! Автономный установщик `BLOKIROVKA-Setup.exe` (один файл для передачи другу).
//!
//! Вшивает `blokirovka.exe`, `WinDivert.dll` и `WinDivert64.sys`, ставит их в
//! `%LOCALAPPDATA%\Programs\BLOKIROVKA`, создаёт ярлыки и при выданных правах
//! сразу регистрирует задачи Планировщика (`Launch` + быстрый `FastAutostart`).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use base64::Engine;
use eframe::egui;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PAYLOAD_EXE: &[u8] = include_bytes!("../../target/release/blokirovka.exe");
const PAYLOAD_DLL: &[u8] = include_bytes!("../../vendor/windivert/x64/WinDivert.dll");
const PAYLOAD_SYS: &[u8] = include_bytes!("../../vendor/windivert/x64/WinDivert64.sys");
const FONT_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const FONT_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium.ttf");
const FONT_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

const LAUNCH_TASK: &str = r"Blokirovka\Launch";
const FAST_AUTOSTART_TASK: &str = r"Blokirovka\FastAutostart";
const TASK_REV: &str = "v3";
const FAST_TASK_REV: &str = "fast-v1";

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

#[derive(Clone)]
enum Stage {
    Ready,
    Installing(String),
    Done(PathBuf),
    Error(String),
}

struct SetupApp {
    opts: InstallOpts,
    stage: Arc<Mutex<Stage>>,
    is_admin: bool,
    install_dir: PathBuf,
    auto_started: bool,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>, opts: InstallOpts, auto_install: bool) -> Self {
        apply_style(&cc.egui_ctx);
        let install_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Programs")
            .join("BLOKIROVKA");
        let app = Self {
            opts,
            stage: Arc::new(Mutex::new(Stage::Ready)),
            is_admin: is_admin(),
            install_dir,
            auto_started: false,
        };
        if auto_install {
            app.start_install(cc.egui_ctx.clone());
        }
        app
    }

    fn start_install(&self, ctx: egui::Context) {
        if self.opts.admin_autostart && !self.is_admin {
            if let Err(err) = relaunch_as_admin(&self.opts) {
                *self.stage.lock().unwrap_or_else(|e| e.into_inner()) =
                    Stage::Error(format!("Не удалось запросить права: {err}"));
                return;
            }
            std::process::exit(0);
        }

        let stage = self.stage.clone();
        let opts = self.opts.clone();
        let install_dir = self.install_dir.clone();
        let admin = self.is_admin;
        *stage.lock().unwrap_or_else(|e| e.into_inner()) =
            Stage::Installing("Подготовка файлов…".into());
        std::thread::spawn(move || {
            let res = run_install(&install_dir, &opts, admin, |msg| {
                *stage.lock().unwrap_or_else(|e| e.into_inner()) = Stage::Installing(msg.into());
                ctx.request_repaint();
            });
            *stage.lock().unwrap_or_else(|e| e.into_inner()) = match res {
                Ok(exe) => Stage::Done(exe),
                Err(err) => Stage::Error(format!("{err:#}")),
            };
            ctx.request_repaint();
        });
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.auto_started {
            self.auto_started = true;
        }
        let stage = self.stage.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let panel = egui::CentralPanel::default().frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(8, 9, 12))
                .inner_margin(egui::Margin::same(24)),
        );
        panel.show(ctx, |ui| {
            ui.label(
                egui::RichText::new("УСТАНОВКА")
                    .size(10.5)
                    .color(egui::Color32::from_rgb(140, 147, 162)),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("BLOKIROVKA")
                    .size(26.0)
                    .color(egui::Color32::from_rgb(242, 244, 248)),
            );
            ui.label(
                egui::RichText::new("VPN + Zapret + TgWsProxy в одном приложении")
                    .size(12.5)
                    .color(egui::Color32::from_rgb(140, 147, 162)),
            );
            ui.add_space(16.0);

            let card = egui::Frame::new()
                .fill(egui::Color32::from_rgb(16, 18, 23))
                .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(29, 33, 40)))
                .corner_radius(egui::CornerRadius::same(16))
                .inner_margin(egui::Margin::same(16));
            card.show(ui, |ui| {
                ui.set_width(ui.available_width());
                let editable = matches!(stage, Stage::Ready | Stage::Error(_));
                ui.add_enabled_ui(editable, |ui| {
                    ui.checkbox(
                        &mut self.opts.admin_autostart,
                        "Выдать права администратора и быстрый автозапуск",
                    );
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.opts.shortcuts,
                        "Создать ярлыки в меню «Пуск» и на Рабочем столе",
                    );
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.opts.launch_after,
                        "Запустить BLOKIROVKA сразу после установки",
                    );
                });
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!("Папка: {}", self.install_dir.display()))
                        .size(11.5)
                        .color(egui::Color32::from_rgb(140, 147, 162)),
                );
            });

            ui.add_space(16.0);

            match stage {
                Stage::Ready => {
                    let text = if self.opts.admin_autostart && !self.is_admin {
                        "Установить (запросит UAC)"
                    } else {
                        "Установить"
                    };
                    if pill_button(ui, text, egui::Color32::from_rgb(170, 184, 255), true) {
                        self.start_install(ctx.clone());
                    }
                }
                Stage::Installing(msg) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(msg)
                                .size(13.0)
                                .color(egui::Color32::from_rgb(236, 197, 102)),
                        );
                    });
                }
                Stage::Done(exe) => {
                    ui.label(
                        egui::RichText::new(format!("Готово! Установлено в {}", exe.display()))
                            .size(13.0)
                            .color(egui::Color32::from_rgb(116, 214, 150)),
                    );
                    ui.add_space(10.0);
                    if pill_button(ui, "Готово", egui::Color32::from_rgb(116, 214, 150), true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Stage::Error(err) => {
                    ui.label(
                        egui::RichText::new(format!("Ошибка: {err}"))
                            .size(12.5)
                            .color(egui::Color32::from_rgb(255, 146, 159)),
                    );
                    ui.add_space(10.0);
                    if pill_button(
                        ui,
                        "Повторить установку",
                        egui::Color32::from_rgb(170, 184, 255),
                        true,
                    ) {
                        self.start_install(ctx.clone());
                    }
                }
            }
        });
    }
}

fn pill_button(ui: &mut egui::Ui, text: &str, color: egui::Color32, primary: bool) -> bool {
    let fill = if primary {
        color
    } else {
        egui::Color32::from_rgb(22, 25, 32)
    };
    let fg = if primary {
        egui::Color32::from_rgb(10, 12, 16)
    } else {
        color
    };
    let btn = egui::Button::new(egui::RichText::new(text).size(13.5).color(fg))
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(255))
        .min_size(egui::vec2(ui.available_width(), 40.0));
    ui.add(btn).clicked()
}

fn apply_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter_reg".into(),
        egui::FontData::from_static(FONT_REGULAR).into(),
    );
    fonts.font_data.insert(
        "inter_med".into(),
        egui::FontData::from_static(FONT_MEDIUM).into(),
    );
    fonts.font_data.insert(
        "inter_semi".into(),
        egui::FontData::from_static(FONT_SEMIBOLD).into(),
    );
    if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        fam.insert(0, "inter_reg".into());
        fam.insert(1, "inter_med".into());
        fam.insert(2, "inter_semi".into());
    }
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(8, 9, 12);
    visuals.panel_fill = egui::Color32::from_rgb(8, 9, 12);
    visuals.override_text_color = Some(egui::Color32::from_rgb(242, 244, 248));
    ctx.set_visuals(visuals);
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

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--check") {
        println!(
            "BLOKIROVKA Setup {} · exe={} B · dll={} B · sys={} B",
            env!("CARGO_PKG_VERSION"),
            PAYLOAD_EXE.len(),
            PAYLOAD_DLL.len(),
            PAYLOAD_SYS.len()
        );
        return Ok(());
    }
    let auto_install = args.iter().any(|a| a == "--auto-install");
    let opts = InstallOpts {
        admin_autostart: true,
        shortcuts: !args.iter().any(|a| a == "--no-shortcuts"),
        launch_after: !args.iter().any(|a| a == "--no-launch"),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([480.0, 360.0])
            .with_resizable(false)
            .with_title("Установка BLOKIROVKA"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Установка BLOKIROVKA",
        options,
        Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, opts, auto_install)))),
    )
}
