//! Загрузка и установка компонентов с GitHub Releases: проверка SHA-256,
//! безопасная распаковка zip, прогресс.

use std::path::{Path, PathBuf};

use anyhow::Context;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc::UnboundedSender;

use crate::core::config::Paths;
use crate::util::sha256_hex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    Zapret,
    SingBox,
    TgWs,
}

impl Component {
    pub fn key(self) -> &'static str {
        match self {
            Component::Zapret => "zapret",
            Component::SingBox => "singbox",
            Component::TgWs => "tgws",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Component::Zapret => "Zapret (winws)",
            Component::SingBox => "sing-box",
            Component::TgWs => "TgWsProxy",
        }
    }

    pub fn repo(self) -> &'static str {
        match self {
            Component::Zapret => "Flowseal/zapret-discord-youtube",
            Component::SingBox => "SagerNet/sing-box",
            Component::TgWs => "Flowseal/tg-ws-proxy",
        }
    }

    pub fn default_dir(self, paths: &Paths) -> PathBuf {
        match self {
            Component::Zapret => paths.zapret_dir(),
            Component::SingBox => paths.singbox_dir(),
            Component::TgWs => paths.tgws_dir(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum InstallStage {
    Resolving,
    Downloading,
    Verifying,
    Extracting,
    Done,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct InstallProgress {
    pub component: Component,
    pub stage: InstallStage,
    pub downloaded: u64,
    pub total: u64,
    pub message: String,
}

#[derive(Debug, serde::Deserialize)]
struct GhRelease {
    tag_name: String,
    assets: Vec<GhAsset>,
}

#[derive(Debug, serde::Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

pub async fn install(
    component: Component,
    paths: &Paths,
    tx: UnboundedSender<InstallProgress>,
) -> anyhow::Result<PathBuf> {
    let send = |stage: InstallStage, downloaded: u64, total: u64, message: String| {
        let _ = tx.send(InstallProgress {
            component,
            stage,
            downloaded,
            total,
            message,
        });
    };
    send(InstallStage::Resolving, 0, 0, "запрос GitHub".into());

    let client = reqwest::Client::builder()
        .user_agent("BLOKIROVKA/0.1")
        .timeout(std::time::Duration::from_secs(30))
        .build()?;

    let release: GhRelease = client
        .get(format!(
            "https://api.github.com/repos/{}/releases/latest",
            component.repo()
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
        .context("не удалось прочитать релиз GitHub")?;

    let asset = release
        .assets
        .iter()
        .find(|a| asset_matches(component, &a.name))
        .with_context(|| {
            format!(
                "в релизе {} ({}) нет подходящего файла",
                component.title(),
                release.tag_name
            )
        })?;

    std::fs::create_dir_all(&paths.runtime)?;
    let download_path = paths
        .runtime
        .join(format!("{}-{}.download", component.key(), release.tag_name.replace('/', "_")));

    send(
        InstallStage::Downloading,
        0,
        asset.size,
        format!("{} {}", release.tag_name, asset.name),
    );

    let mut resp = client.get(&asset.browser_download_url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(asset.size);
    let mut file = tokio::fs::File::create(&download_path).await?;
    let mut downloaded = 0u64;
    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        send(
            InstallStage::Downloading,
            downloaded,
            total,
            format!("{:.1} МБ / {:.1} МБ", downloaded as f64 / 1_048_576.0, total as f64 / 1_048_576.0),
        );
    }
    file.flush().await?;
    drop(file);

    if let Some(digest) = &asset.digest {
        if let Some(expected) = digest.strip_prefix("sha256:") {
            send(InstallStage::Verifying, downloaded, total, "SHA-256".into());
            let path = download_path.clone();
            let actual = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
                let bytes = std::fs::read(&path)?;
                Ok(sha256_hex(&bytes))
            })
            .await??;
            if !actual.eq_ignore_ascii_case(expected) {
                let _ = std::fs::remove_file(&download_path);
                anyhow::bail!("SHA-256 не совпал: ожидался {expected}, получен {actual}");
            }
        }
    }

    let target = component.default_dir(paths);
    send(InstallStage::Extracting, downloaded, total, "распаковка".into());
    let tag = release.tag_name.clone();
    let name = asset.name.clone();
    let path_clone = download_path.clone();
    let target_clone = target.clone();
    let exe = tokio::task::spawn_blocking(move || {
        install_blocking(component, &path_clone, &target_clone, &name, &tag)
    })
    .await??;

    if component == Component::SingBox {
        send(
            InstallStage::Extracting,
            downloaded,
            total,
            "wintun.dll для TUN".into(),
        );
        let dir = exe.parent().unwrap_or(&target).to_path_buf();
        if let Err(err) = ensure_wintun(&client, &dir).await {
            tracing::warn!("wintun.dll не установлен, TUN будет недоступен: {err:#}");
        }
    }

    let _ = std::fs::remove_file(&download_path);
    send(InstallStage::Done, downloaded, total, "готово".into());
    Ok(exe)
}

/// TUN в sing-box требует wintun.dll рядом с бинарником.
async fn ensure_wintun(client: &reqwest::Client, dir: &Path) -> anyhow::Result<()> {
    if dir.join("wintun.dll").exists() || dir.join("WinTun.dll").exists() {
        return Ok(());
    }
    const URL: &str = "https://www.wintun.net/builds/wintun-0.14.1.zip";
    let bytes = client
        .get(URL)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name()?.replace('\\', "/").to_ascii_lowercase();
        if name.ends_with("amd64/wintun.dll") {
            let path = dir.join("wintun.dll");
            let mut file = std::fs::File::create(&path)?;
            std::io::copy(&mut entry, &mut file)?;
            tracing::info!("wintun.dll установлен: {}", path.display());
            return Ok(());
        }
    }
    anyhow::bail!("в архиве wintun нет amd64/wintun.dll")
}

fn install_blocking(
    component: Component,
    download: &Path,
    target: &Path,
    asset_name: &str,
    _tag: &str,
) -> anyhow::Result<PathBuf> {
    if component == Component::TgWs {
        std::fs::create_dir_all(target)?;
        let exe = target.join("TgWsProxy.exe");
        std::fs::copy(download, &exe)?;
        return Ok(exe);
    }

    let staging = target.with_extension("staging");
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    extract_zip(download, &staging)?;

    // Распаковываем один верхний каталог, если он есть.
    flatten_single_dir(&staging)?;

    let backup = target.with_extension("old");
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    if target.exists() {
        std::fs::rename(target, &backup).ok();
    }
    std::fs::create_dir_all(target)?;
    move_dir_contents(&staging, target)?;
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_dir_all(&backup);

    let exe = match component {
        Component::Zapret => find_file(target, "winws.exe", 5),
        Component::SingBox => find_file(target, "sing-box.exe", 5),
        Component::TgWs => unreachable!(),
    };
    exe.with_context(|| format!("после распаковки {asset_name} не найден исполняемый файл"))
}

fn asset_matches(component: Component, name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    match component {
        Component::Zapret => n.ends_with(".zip"),
        Component::SingBox => n.contains("windows-amd64") && n.ends_with(".zip"),
        Component::TgWs => {
            n.ends_with(".exe") && n.contains("windows") && !n.contains("32bit") && !n.contains("arm")
        }
    }
}

fn extract_zip(zip_path: &Path, dest: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut f)?;
    }
    Ok(())
}

fn flatten_single_dir(dir: &Path) -> anyhow::Result<()> {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() {
        let sub = &entries[0];
        let tmp = dir.join("__flatten");
        std::fs::rename(sub, &tmp)?;
        move_dir_contents(&tmp, dir)?;
        let _ = std::fs::remove_dir_all(&tmp);
    }
    Ok(())
}

fn move_dir_contents(from: &Path, to: &Path) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(from)?.flatten() {
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if dst.exists() {
            if dst.is_dir() {
                let _ = std::fs::remove_dir_all(&dst);
            } else {
                let _ = std::fs::remove_file(&dst);
            }
        }
        std::fs::rename(&src, &dst)
            .with_context(|| format!("перемещение {} → {}", src.display(), dst.display()))?;
    }
    Ok(())
}

fn find_file(root: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|s| s.to_str()) == Some(name) {
            return Some(path);
        }
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.into_iter().find_map(|d| find_file(&d, name, depth - 1))
}
