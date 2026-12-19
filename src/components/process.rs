//! Супервизор дочерних процессов: spawn, чтение вывода, аккуратное завершение.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Context;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc::UnboundedSender;

use crate::platform::job::JobObject;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ProcLine {
    pub source: String,
    pub stderr: bool,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SpawnSpec {
    pub name: String,
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub pipe_stdin: bool,
}

impl SpawnSpec {
    pub fn new(name: impl Into<String>, exe: PathBuf, cwd: PathBuf) -> Self {
        Self {
            name: name.into(),
            exe,
            args: Vec::new(),
            cwd,
            env: Vec::new(),
            pipe_stdin: false,
        }
    }

    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn args<I, S>(mut self, items: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(items.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }
}

enum Inner {
    Tokio(Child),
    Raw(RawProcess),
}

/// Процесс, запущенный напрямую через Win32 (нужно для `lpDesktop`).
struct RawProcess {
    handle: windows_sys::Win32::Foundation::HANDLE,
    /// Рабочий стол, на котором живёт процесс. Держим дескриптор открытым,
    /// пока процесс не завершится: если закрыть его сразу после создания,
    /// процесс падает на инициализации (STATUS_DLL_INIT_FAILED).
    desktop: windows_sys::Win32::Foundation::HANDLE,
}

// HANDLE - обычный указатель, но процессом владеет один поток движка.
unsafe impl Send for RawProcess {}

impl Drop for RawProcess {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
            if !self.desktop.is_null() {
                windows_sys::Win32::System::StationsAndDesktops::CloseDesktop(self.desktop);
            }
        }
    }
}

pub struct ChildProc {
    pub spec: SpawnSpec,
    inner: Inner,
    pub pid: u32,
    pub started: Instant,
}

impl ChildProc {
    pub fn take_stdin(&mut self) -> Option<tokio::process::ChildStdin> {
        match &mut self.inner {
            Inner::Tokio(child) => child.stdin.take(),
            _ => None,
        }
    }

    pub fn is_running(&mut self) -> bool {
        match &mut self.inner {
            Inner::Tokio(child) => matches!(child.try_wait(), Ok(None)),
            Inner::Raw(raw) => raw_running(raw.handle),
        }
    }

    pub fn has_exited(&mut self) -> Option<std::process::ExitStatus> {
        match &mut self.inner {
            Inner::Tokio(child) => match child.try_wait() {
                Ok(Some(status)) => Some(status),
                _ => None,
            },
            Inner::Raw(raw) => raw_exit(raw.handle),
        }
    }

    pub async fn stop(&mut self) {
        match &mut self.inner {
            Inner::Tokio(child) => {
                let _ = child.start_kill();
                let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            }
            Inner::Raw(raw) => {
                let handle = raw.handle as usize;
                let _ = tokio::task::spawn_blocking(move || unsafe {
                    let h = handle as windows_sys::Win32::Foundation::HANDLE;
                    windows_sys::Win32::System::Threading::TerminateProcess(h, 1);
                    windows_sys::Win32::System::Threading::WaitForSingleObject(h, 5000);
                })
                .await;
            }
        }
        // PyInstaller-бинарники запускают реальный процесс дочерним: без обхода
        // дерева «остановить» значило бы оставить прокси висеть в фоне.
        crate::platform::winapi::kill_process_tree(self.pid);
    }
}

pub fn spawn(
    spec: SpawnSpec,
    job: Option<&JobObject>,
    line_tx: &UnboundedSender<ProcLine>,
) -> anyhow::Result<ChildProc> {
    if !spec.exe.exists() {
        anyhow::bail!("не найден исполняемый файл {}", spec.exe.display());
    }
    std::fs::create_dir_all(&spec.cwd).ok();

    let mut cmd = Command::new(&spec.exe);
    cmd.args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(if spec.pipe_stdin { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .kill_on_drop(spec.pipe_stdin)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    cmd.env("NO_COLOR", "1");
    cmd.env("PYTHONUNBUFFERED", "1");
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("запуск {}", spec.exe.display()))?;
    let pid = child.id().unwrap_or(0);

    if let Some(handle) = child.raw_handle() {
        if let Some(job) = job {
            if let Err(err) = job.assign_raw(handle) {
                tracing::warn!("не удалось поместить процесс {pid} в Job Object: {err}");
            }
        }
    }

    if let Some(stdout) = child.stdout.take() {
        spawn_reader(spec.name.clone(), false, stdout, line_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_reader(spec.name.clone(), true, stderr, line_tx.clone());
    }

    tracing::info!(
        "запущен {} (pid {pid}) c {} аргументами",
        spec.name,
        spec.args.len()
    );
    tracing::debug!("argv[{}]: {:?}", spec.name, spec.args);

    Ok(ChildProc {
        spec,
        inner: Inner::Tokio(child),
        pid,
        started: Instant::now(),
    })
}

/// Запускает процесс на отдельном невидимом рабочем столе Windows.
///
/// Резервный путь для GUI-бинарников без headless-режима. Сейчас не используется:
/// Telegram и обход DPI встроены в процесс, а sing-box работает без окна.
pub fn spawn_on_hidden_desktop(
    spec: SpawnSpec,
    job: Option<&JobObject>,
) -> anyhow::Result<ChildProc> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW};
    use windows_sys::Win32::System::Threading::{
        CREATE_SUSPENDED, CreateProcessW, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
    };

    if !spec.exe.exists() {
        anyhow::bail!("не найден исполняемый файл {}", spec.exe.display());
    }
    std::fs::create_dir_all(&spec.cwd).ok();

    let desktop = format!("BlokirovkaHidden{}", std::process::id());
    let desktop_w = crate::platform::winapi::wide(&desktop);
    let desk = unsafe {
        CreateDesktopW(
            desktop_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
            0x1000_0000, // GENERIC_ALL
            std::ptr::null(),
        )
    };
    if desk.is_null() {
        anyhow::bail!(
            "не удалось создать рабочий стол: {}",
            std::io::Error::last_os_error()
        );
    }

    let mut cmdline = build_cmdline(&spec.exe, &spec.args);
    let exe_w = crate::platform::winapi::wide_os(spec.exe.as_os_str());
    let cwd_w = crate::platform::winapi::wide_os(spec.cwd.as_os_str());
    let desktop_ptr = desktop_w.as_ptr() as *mut u16;

    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = size_of::<STARTUPINFOW>() as u32;
    si.lpDesktop = desktop_ptr;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

    let ok = unsafe {
        CreateProcessW(
            exe_w.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_NO_WINDOW | CREATE_SUSPENDED,
            std::ptr::null(),
            cwd_w.as_ptr(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        unsafe { CloseDesktop(desk) };
        anyhow::bail!(
            "не удалось запустить {}: {}",
            spec.exe.display(),
            std::io::Error::last_os_error()
        );
    }
    // Процесс создан приостановленным: сначала Job Object, потом ResumeThread,
    // чтобы ни один дочерний процесс не успел выйти из-под контроля.
    if let Some(job) = job {
        if let Err(err) = job.assign_raw(pi.hProcess as *mut _) {
            tracing::warn!(
                "не удалось поместить {} в Job Object: {err}",
                spec.name
            );
        }
    }
    unsafe {
        ResumeThread(pi.hThread);
        CloseHandle(pi.hThread);
    }

    tracing::info!(
        "запущен {} (pid {}) на скрытом рабочем столе",
        spec.name,
        pi.dwProcessId
    );

    Ok(ChildProc {
        spec,
        inner: Inner::Raw(RawProcess {
            handle: pi.hProcess,
            desktop: desk,
        }),
        pid: pi.dwProcessId,
        started: Instant::now(),
    })
}

fn raw_running(handle: windows_sys::Win32::Foundation::HANDLE) -> bool {
    // 0x102 - WAIT_TIMEOUT: процесс ещё жив.
    unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(handle, 0) == 0x102 }
}

fn raw_exit(
    handle: windows_sys::Win32::Foundation::HANDLE,
) -> Option<std::process::ExitStatus> {
    use std::os::windows::process::ExitStatusExt;
    let mut code: u32 = 0;
    let ok = unsafe {
        windows_sys::Win32::System::Threading::GetExitCodeProcess(handle, &mut code)
    };
    if ok == 0 || code == 259 {
        // 259 - STILL_ACTIVE.
        return None;
    }
    Some(std::process::ExitStatus::from_raw(code))
}

fn build_cmdline(exe: &Path, args: &[String]) -> Vec<u16> {
    let mut line = quote_arg(&exe.to_string_lossy());
    for arg in args {
        line.push(' ');
        line.push_str(&quote_arg(arg));
    }
    crate::platform::winapi::wide(&line)
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(ch);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

fn spawn_reader<R>(
    source: String,
    stderr: bool,
    stream: R,
    tx: UnboundedSender<ProcLine>,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let text = crate::util::redact_log_line(line.trim_end());
            if text.is_empty() {
                continue;
            }
            // Дублируем stderr в файл журнала, но единичные прямые таймауты sing-box
            // опускаем в debug, чтобы не засорять логи фоновым шумом закрытых соединений.
            let singbox_direct_noise = source == "sing-box"
                && (text.contains("using outbound/direct[direct]")
                    || text.contains("inbound/tun[tun-in]: process")
                        && (text.contains("i/o timeout")
                            || text.contains("connection refused")
                            || text.contains("unreachable")
                            || text.contains("connection reset")
                            || text.contains("use of closed network connection")));
            if stderr {
                if singbox_direct_noise {
                    tracing::debug!(target: "child", "{source}: {text}");
                } else {
                    tracing::warn!(target: "child", "{source}: {text}");
                }
            }
            let _ = tx.send(ProcLine {
                source: source.clone(),
                stderr,
                text,
            });
        }
    });
}
