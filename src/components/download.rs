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
    SingBox,
    /// Пакет Zapret от Flowseal (`zapret-discord-youtube`): настоящий winws2,
    /// батники профилей, lua и списки.
    Flowseal,
}

impl Component {
    pub fn key(self) -> &'static str {
        match self {
            Component::SingBox => "singbox",
            Component::Flowseal => "flowseal",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Component::SingBox => "sing-box",
            Component::Flowseal => "Zapret (Flowseal)",
        }
    }

    pub fn repo(self) -> &'static str {
        match self {
            Component::SingBox => "SagerNet/sing-box",
            Component::Flowseal => "Flowseal/zapret-discord-youtube",
        }
    }

    pub fn default_dir(self, paths: &Paths) -> PathBuf {
        match self {
            Component::SingBox => paths.singbox_dir(),
            Component::Flowseal => paths.zapret_dir(),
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
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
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
    _component: Component,
    download: &Path,
    target: &Path,
    asset_name: &str,
    _tag: &str,
) -> anyhow::Result<PathBuf> {
    let staging = target.with_extension("staging");
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    extract_zip(download, &staging)?;

    // Распаковываем один верхний каталог, если он есть.
    flatten_single_dir(&staging)?;

    match _component {
        Component::SingBox => {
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
            find_file(target, "sing-box.exe", 5)
                .with_context(|| format!("после распаковки {asset_name} не найден исполняемый файл"))
        }
        // Пакет Zapret обновляем «на месте»: пользовательские списки и режим
        // IPSet живут в lists/ и должны пережить обновление.
        Component::Flowseal => {
            std::fs::create_dir_all(target)?;
            let old_lists = target.join("lists");
            let new_lists = staging.join("lists");
            let _ = std::fs::create_dir_all(&new_lists);
            for name in [
                "list-general-user.txt",
                "list-exclude-user.txt",
                "ipset-exclude-user.txt",
            ] {
                let src = old_lists.join(name);
                if src.exists() {
                    let _ = std::fs::copy(&src, new_lists.join(name));
                }
            }
            move_dir_contents(&staging, target)?;
            let _ = std::fs::remove_dir_all(&staging);
            let exe = crate::components::flowseal::winws_exe(target);
            if !exe.exists() {
                anyhow::bail!("после распаковки {asset_name} не найден winws");
            }
            Ok(exe)
        }
    }
}

fn asset_matches(component: Component, name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    match component {
        Component::SingBox => n.contains("windows-amd64") && n.ends_with(".zip"),
        Component::Flowseal => n.starts_with("zapret-discord-youtube-") && n.ends_with(".zip"),
    }
}

fn extract_zip(zip_path: &Path, dest: &Path) -> anyhow::Result<()> {
    use std::io::Read as _;
    const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut total_bytes: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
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
        let remaining = MAX_TOTAL_BYTES.saturating_sub(total_bytes);
        if remaining == 0 {
            anyhow::bail!("архив превышает лимит распаковки 256 МБ");
        }
        let mut f = std::fs::File::create(&out)?;
        let mut limited = entry.take(remaining.saturating_add(1));
        let copied = std::io::copy(&mut limited, &mut f)?;
        total_bytes = total_bytes.saturating_add(copied);
        if total_bytes > MAX_TOTAL_BYTES {
            anyhow::bail!("архив превышает лимит распаковки 256 МБ");
        }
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

#[derive(Debug, Clone)]
pub struct AppUpdateRelease {
    pub version: String,
    pub download_url: String,
    pub sha256: Option<String>,
}

fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let clean = s.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next().unwrap_or(clean);
    let mut parts = core.split('.');
    let maj = parts.next()?.parse().ok()?;
    let min = parts.next().unwrap_or("0").parse().ok()?;
    let pat = parts.next().unwrap_or("0").parse().ok()?;
    Some((maj, min, pat))
}

pub fn is_newer_semver(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn latest_desktop_release(releases: &[GhRelease]) -> Option<(&GhRelease, &GhAsset)> {
    releases.iter()
        .filter(|release| !release.draft && !release.prerelease && release.tag_name.starts_with('v'))
        .filter_map(|release| {
            let version = parse_semver(&release.tag_name)?;
            let asset = release.assets.iter().find(|asset| {
                asset.name.eq_ignore_ascii_case("BLOKIROVKA-Portable.zip")
            })?;
            Some((version, release, asset))
        })
        .max_by_key(|(version, _, _)| *version)
        .map(|(_, release, asset)| (release, asset))
}

/// Проверяет последний стабильный выпуск Desktop, даже если на GitHub первым стоит Android.
pub async fn check_app_update_result(
    current_version: &str,
) -> anyhow::Result<Option<AppUpdateRelease>> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("BLOKIROVKA/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(12))
        .build()?;
    let releases: Vec<GhRelease> = client
        .get("https://api.github.com/repos/dyr00l/BLOKIROVKA/releases?per_page=30")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let Some((release, asset)) = latest_desktop_release(&releases) else {
        return Ok(None);
    };
    if !is_newer_semver(&release.tag_name, current_version) {
        return Ok(None);
    }

    Ok(Some(AppUpdateRelease {
        version: release.tag_name.trim_start_matches(['v', 'V']).to_string(),
        download_url: asset.browser_download_url.clone(),
        sha256: asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .map(str::to_string),
    }))
}

/// Проверяет последний релиз `dyr00l/BLOKIROVKA` на GitHub.
pub async fn check_app_update(current_version: &str) -> Option<AppUpdateRelease> {
    check_app_update_result(current_version).await.ok().flatten()
}

/// Скачивает `BLOKIROVKA-Portable.zip`, проверяет SHA-256 и извлекает `blokirovka.exe`.
pub async fn download_app_update(
    url: &str,
    expected_sha256: Option<&str>,
    paths: &Paths,
    mut on_progress: impl FnMut(u8),
) -> anyhow::Result<PathBuf> {
    let client = reqwest::Client::builder()
        .user_agent("BLOKIROVKA/0.1")
        .timeout(std::time::Duration::from_secs(120))
        .build()?;

    std::fs::create_dir_all(&paths.runtime)?;
    let zip_path = paths.runtime.join("app-update.zip");
    let out_exe = paths.runtime.join("blokirovka-new.exe");
    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_file(&out_exe);

    let mut resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&zip_path).await?;
    let mut downloaded = 0u64;
    let mut last_pct = 255u8;

    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        if total > 0 {
            let pct = ((downloaded.saturating_mul(100)) / total).min(99) as u8;
            if pct != last_pct {
                last_pct = pct;
                on_progress(pct);
            }
        }
    }
    file.flush().await?;
    drop(file);

    if let Some(expected) = expected_sha256 {
        let p = zip_path.clone();
        let actual = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
            let bytes = std::fs::read(&p)?;
            Ok(sha256_hex(&bytes))
        })
        .await??;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&zip_path);
            anyhow::bail!("SHA-256 обновления не совпал");
        }
    }

    let z = zip_path.clone();
    let dst = out_exe.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let f = std::fs::File::open(&z)?;
        let mut archive = zip::ZipArchive::new(f)?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let name = entry.name()?.replace('\\', "/").to_ascii_lowercase();
            if name == "blokirovka.exe" || name.ends_with("/blokirovka.exe") {
                let mut out = std::fs::File::create(&dst)?;
                std::io::copy(&mut entry, &mut out)?;
                return Ok(());
            }
        }
        anyhow::bail!("в архиве обновления нет blokirovka.exe")
    })
    .await??;

    let _ = std::fs::remove_file(&zip_path);
    on_progress(100);
    Ok(out_exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_semver("v0.1.2", "0.1.1"));
        assert!(is_newer_semver("0.2.0", "0.1.9"));
        assert!(!is_newer_semver("v0.1.1", "0.1.1"));
        assert!(!is_newer_semver("v0.1.0", "0.1.1"));
    }
}
