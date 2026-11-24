//! Супервизор дочерних процессов: spawn, чтение вывода, аккуратное завершение.

use std::path::PathBuf;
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
}

impl SpawnSpec {
    pub fn new(name: impl Into<String>, exe: PathBuf, cwd: PathBuf) -> Self {
        Self {
            name: name.into(),
            exe,
            args: Vec::new(),
            cwd,
            env: Vec::new(),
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
}

pub struct ChildProc {
    pub spec: SpawnSpec,
    pub child: Child,
    pub pid: u32,
    pub started: Instant,
}

impl ChildProc {
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn has_exited(&mut self) -> Option<std::process::ExitStatus> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status),
            _ => None,
        }
    }

    pub async fn stop(&mut self) {
        let _ = self.child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await;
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
        .stdin(std::process::Stdio::null())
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
        child,
        pid,
        started: Instant::now(),
    })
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
            // Дублируем stderr в файл журнала: в UI строка обрезается, а разбираться
            // с ошибками winws/sing-box приходится по полному тексту.
            if stderr {
                tracing::warn!(target: "child", "{source}: {text}");
            }
            let _ = tx.send(ProcLine {
                source: source.clone(),
                stderr,
                text,
            });
        }
    });
}
