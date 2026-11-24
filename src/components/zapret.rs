//! Zapret/winws: поиск сборки, парсинг стратегий из .bat, запуск с нашими списками.
//!
//! Мы не запускаем батники: извлекаем argv вызова winws.exe и управляем процессом сами.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::core::config::AppConfig;

#[derive(Debug, Clone)]
pub struct Strategy {
    pub id: String,
    pub name: String,
    pub args: Vec<String>,
    pub source: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Install {
    pub root: PathBuf,
    pub winws: PathBuf,
    pub strategies: Vec<Strategy>,
    pub skipped: Vec<String>,
    pub version_file: Option<PathBuf>,
}

/// Ищет winws.exe и стратегии. `override_path` может быть папкой или самим exe.
pub fn resolve(override_path: Option<&str>, default_dir: &Path) -> Option<Install> {
    let base = match override_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => default_dir.to_path_buf(),
    };
    let winws = if base.is_file() {
        Some(base.clone())
    } else if base.is_dir() {
        find_named(&base, "winws.exe", 5)
    } else {
        None
    }?;
    let root = winws
        .parent()
        .map(|p| {
            if p.file_name().and_then(|s| s.to_str()) == Some("bin") {
                p.parent().unwrap_or(p).to_path_buf()
            } else {
                p.to_path_buf()
            }
        })
        .unwrap_or_else(|| default_dir.to_path_buf());

    let mut skipped = Vec::new();
    let mut strategies = Vec::new();
    for bat in collect_files(&root, "bat", 4) {
        match parse_bat(&bat) {
            Ok(Some(s)) => strategies.push(s),
            Ok(None) => {}
            Err(e) => skipped.push(format!("{}: {e}", bat.file_name().unwrap_or_default().to_string_lossy())),
        }
    }

    // Дедупликация по аргументам.
    let mut seen = std::collections::HashSet::new();
    strategies.retain(|s| {
        let key = s.args.join(" ").to_ascii_lowercase();
        if seen.insert(key) {
            true
        } else {
            false
        }
    });
    strategies.sort_by(|a, b| natural_key(&a.name).cmp(&natural_key(&b.name)));

    // Flowseal создаёт пользовательские списки через service.bat; при запуске
    // winws напрямую их может не быть, и он ругается «cannot access ipset file».
    // Пустые файлы безопасны: фильтр просто ничего не исключает.
    ensure_list_files(&root, &strategies);

    let version_file = ["version.txt", ".version", "VERSION"]
        .iter()
        .map(|f| root.join(f))
        .find(|p| p.exists());

    Some(Install {
        root,
        winws,
        strategies,
        skipped,
        version_file,
    })
}

/// Досоздаёт пустые файлы списков, на которые ссылаются стратегии.
/// Flowseal генерирует их в `service.bat`, а при прямом запуске winws их нет.
fn ensure_list_files(root: &std::path::Path, strategies: &[Strategy]) {
    const PREFIXES: [&str; 4] = [
        "--hostlist=",
        "--hostlist-exclude=",
        "--ipset=",
        "--ipset-exclude=",
    ];
    let mut seen = std::collections::HashSet::new();
    for strategy in strategies {
        for arg in &strategy.args {
            let Some(prefix) = PREFIXES.iter().find(|p| arg.starts_with(**p)) else {
                continue;
            };
            let raw = &arg[prefix.len()..];
            let path = std::path::Path::new(raw);
            if !path.is_absolute() || path.exists() || !seen.insert(raw.to_string()) {
                continue;
            }
            // Трогаем только файлы внутри каталога zapret.
            if !path.starts_with(root) {
                continue;
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, b"");
        }
    }
}

pub fn custom_strategy(cfg: &AppConfig) -> Option<Strategy> {
    let raw = cfg.dpi.custom_args.as_ref()?.trim();
    if raw.is_empty() {
        return None;
    }
    Some(Strategy {
        id: "custom".into(),
        name: "Пользовательская".into(),
        args: shell_split(raw),
        source: None,
    })
}

impl Install {
    pub fn find_strategy(&self, id: &str) -> Option<&Strategy> {
        self.strategies.iter().find(|s| s.id == id)
    }

    /// Итоговый argv: стратегия + наши списки и исключения.
    pub fn build_args(
        &self,
        strategy: &Strategy,
        extra_hostlist: Option<&Path>,
        exclude_ipset: Option<&Path>,
    ) -> Vec<String> {
        let mut args = strategy.args.clone();
        if let Some(h) = extra_hostlist {
            args.push(format!("--hostlist={}", h.display()));
        }
        if let Some(e) = exclude_ipset {
            args.push(format!("--ipset-exclude={}", e.display()));
        }
        args
    }
}

/// Добавляет наш hostlist к каждому фильтру, у которого уже есть `--hostlist=`.
/// Если фильтров с hostlist нет — добавляет один общий в конец.
pub fn build_effective_args(strategy: &Strategy, hostlist: &Path) -> Vec<String> {
    let ours = format!("--hostlist={}", hostlist.display());
    let mut out = Vec::with_capacity(strategy.args.len() + 4);
    let mut injected = false;
    for arg in &strategy.args {
        out.push(arg.clone());
        if arg.starts_with("--hostlist=") {
            out.push(ours.clone());
            injected = true;
        }
    }
    if !injected {
        out.push(ours);
    }
    out
}

fn natural_key(s: &str) -> (String, u32) {
    let lower = s.to_ascii_lowercase();
    let num_start = lower.find(|c: char| c.is_ascii_digit());
    match num_start {
        Some(i) => {
            let (prefix, digits) = lower.split_at(i);
            let n: u32 = digits
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(0);
            (prefix.to_string(), n)
        }
        None => (lower, 0),
    }
}

fn find_named(root: &Path, name: &str, depth: usize) -> Option<PathBuf> {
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
    dirs.into_iter()
        .find_map(|d| find_named(&d, name, depth - 1))
}

fn collect_files(root: &Path, ext: &str, depth: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_files_inner(root, ext, depth, &mut out);
    out
}

fn collect_files_inner(root: &Path, ext: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // utils содержит вспомогательные батники, их не запускаем как стратегии.
            if path.file_name().and_then(|s| s.to_str()) == Some("utils") {
                continue;
            }
            collect_files_inner(&path, ext, depth - 1, out);
        } else if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case(ext))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

/// Извлекает argv winws.exe из .bat.
fn parse_bat(path: &Path) -> Result<Option<Strategy>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    let base_dir = path.parent().unwrap_or(Path::new("."));
    let mut raw: HashMap<String, String> = std::env::vars().collect();
    raw.insert(
        "~DP0".into(),
        format!("{}\\", base_dir.to_string_lossy().trim_end_matches('\\')),
    );
    raw.insert("CD".into(), base_dir.to_string_lossy().into_owned());

    for line in text.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if !lower.starts_with("set ") {
            continue;
        }
        let rest = trimmed[4..].trim();
        if rest.starts_with('/') {
            continue;
        }
        let rest = rest.trim_matches('"');
        if let Some((k, v)) = rest.split_once('=') {
            raw.insert(k.trim().to_uppercase(), v.trim().to_string());
        }
    }

    // Значения переменных могут ссылаться на другие (`set "BIN=%~dp0bin\"`).
    let mut vars = raw.clone();
    for _ in 0..4 {
        let mut changed = false;
        let keys: Vec<String> = vars.keys().cloned().collect();
        for key in keys {
            let value = vars.get(&key).cloned().unwrap_or_default();
            let expanded = expand_vars(&value, &vars);
            if expanded != value {
                vars.insert(key, expanded);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut found_line: Option<String> = None;
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("::") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let Some(pos) = lower.find("winws.exe") else {
            continue;
        };
        let tail = line[pos + "winws.exe".len()..].trim_start();
        // Закрывающая кавычка пути winws.exe попадает в остаток строки.
        let mut joined = tail.strip_prefix('"').unwrap_or(tail).to_string();
        let mut j = i;
        // Батники Flowseal переносят аргументы через `^` — склеиваем продолжения.
        while joined.trim_end().ends_with('^') && j + 1 < lines.len() {
            let trimmed = joined.trim_end();
            joined = trimmed[..trimmed.len() - 1].to_string();
            j += 1;
            joined.push(' ');
            joined.push_str(lines[j].trim());
        }
        if joined.contains("--") {
            found_line = Some(joined);
            break;
        }
    }
    let Some(after) = found_line else {
        return Ok(None);
    };

    let cut = after
        .find(" 2>")
        .or_else(|| after.find(" >"))
        .or_else(|| after.find(" |"))
        .or_else(|| after.find(" &"))
        .unwrap_or(after.len());
    let mut expanded = after[..cut].trim().to_string();
    for _ in 0..8 {
        let before = expanded.clone();
        expanded = expand_vars(&expanded, &vars);
        if expanded == before {
            break;
        }
    }

    let args = shell_split(&expanded);
    if args.is_empty() {
        return Ok(None);
    }

    // Секции, зависящие от переменных service.bat (игровой фильтр), нам не нужны:
    // игровым режимом управляет само приложение. Убираем их целиком.
    let mut segments: Vec<Vec<String>> = vec![Vec::new()];
    for arg in args {
        if arg == "--new" {
            segments.push(Vec::new());
        } else {
            segments.last_mut().expect("segment").push(arg);
        }
    }
    let mut kept: Vec<Vec<String>> = Vec::new();
    for (index, segment) in segments.into_iter().enumerate() {
        if index > 0 && segment.iter().any(|a| a.contains(UNRESOLVED)) {
            continue;
        }
        let mut cleaned = Vec::with_capacity(segment.len());
        for arg in segment {
            if arg.starts_with("--wf-tcp=") || arg.starts_with("--wf-udp=") {
                let (flag, value) = arg.split_once('=').expect("flag");
                let ports: Vec<&str> = value
                    .split(',')
                    .filter(|p| !p.contains(UNRESOLVED) && !p.trim().is_empty())
                    .collect();
                if ports.is_empty() {
                    continue;
                }
                cleaned.push(format!("{flag}={}", ports.join(",")));
                continue;
            }
            if arg.contains(UNRESOLVED) || arg.trim().is_empty() {
                continue;
            }
            cleaned.push(arg);
        }
        if cleaned.iter().any(|a| a.starts_with("--")) {
            kept.push(cleaned);
        }
    }

    let mut final_args: Vec<String> = Vec::new();
    for (index, segment) in kept.into_iter().enumerate() {
        if index > 0 {
            final_args.push("--new".into());
        }
        final_args.extend(segment);
    }
    if final_args.is_empty() || !final_args.iter().any(|a| a.starts_with("--filter")) {
        return Ok(None);
    }

    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "strategy".into());
    let id = slug(&name);
    Ok(Some(Strategy {
        id,
        name,
        args: final_args,
        source: Some(path.to_path_buf()),
    }))
}

/// Метка нераскрытой переменной: такие аргументы/секции отбрасываются.
const UNRESOLVED: &str = "\u{1}";

fn expand_vars(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' {
            // %~dp0 — особый случай.
            if i + 5 <= chars.len() && chars[i..i + 5].iter().collect::<String>().eq_ignore_ascii_case("%~dp0") {
                out.push_str(vars.get("~DP0").map(String::as_str).unwrap_or(".\\"));
                i += 5;
                continue;
            }
            if let Some(end) = chars[i + 1..].iter().position(|ch| *ch == '%') {
                let key: String = chars[i + 1..i + 1 + end].iter().collect();
                if let Some(v) = vars.get(&key.to_uppercase()) {
                    out.push_str(v);
                } else {
                    out.push_str(UNRESOLVED);
                }
                i += end + 2;
                continue;
            }
        } else if c == '!' {
            if let Some(end) = chars[i + 1..].iter().position(|ch| *ch == '!') {
                let key: String = chars[i + 1..i + 1 + end].iter().collect();
                if let Some(v) = vars.get(&key.to_uppercase()) {
                    out.push_str(v);
                } else {
                    out.push_str(UNRESOLVED);
                }
                i += end + 2;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Разбивает строку на аргументы как cmd.exe: кавычки, ^-экранирование.
pub fn shell_split(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '^' if !in_quotes => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c.is_whitespace() || c == '-' || c == '_' {
            if !out.ends_with('-') {
                out.push('-');
            }
        }
    }
    out.trim_matches('-').to_string()
}

/// Пишет hostlist (по одному домену в строке), убирая дубликаты.
pub fn write_hostlist(path: &Path, domains: &[String]) -> anyhow::Result<()> {
    let mut list: Vec<String> = domains
        .iter()
        .map(|d| d.trim().trim_start_matches("*.").to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    list.sort();
    list.dedup();
    crate::util::atomic_write(path, list.join("\n").as_bytes())
}

/// Пишет ipset-исключения (IP/CIDR).
pub fn write_ipset(path: &Path, ips: &[String]) -> anyhow::Result<()> {
    let mut list: Vec<String> = ips
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    list.sort();
    list.dedup();
    crate::util::atomic_write(path, list.join("\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_windows_args() {
        let args = shell_split(r#"--wf-tcp=80,443 --hostlist="C:\some dir\list.txt" --dpi-desync=fake,split2"#);
        assert_eq!(args.len(), 3);
        assert_eq!(args[1], r"--hostlist=C:\some dir\list.txt");
    }

    #[test]
    fn parses_flowseal_bat() {
        let dir = std::env::temp_dir().join(format!("blok-zapret-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bat = dir.join("general (ALT).bat");
        let text = r#"@echo off
set "BIN=%~dp0bin\"
set "LISTS=%~dp0lists\"
start "zapret" /min "%BIN%winws.exe" --wf-tcp=80,443,%GameFilterTCP% --wf-udp=443,%GameFilterUDP% ^
--filter-udp=443 --hostlist="%LISTS%list-general.txt" --dpi-desync=fake --new ^
--filter-tcp=2053 --hostlist-domains=discord.media --dpi-desync=multisplit
"#;
        std::fs::write(&bat, text).unwrap();
        let strategy = parse_bat(&bat).unwrap().expect("strategy");
        assert_eq!(strategy.name, "general (ALT)");
        assert!(strategy.args.iter().any(|a| a == "--wf-tcp=80,443"));
        assert!(
            strategy
                .args
                .iter()
                .any(|a| a.ends_with("lists\\list-general.txt"))
        );
        assert_eq!(strategy.args.iter().filter(|a| *a == "--new").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expands_batch_vars() {
        let mut vars = HashMap::new();
        vars.insert("BIN".to_string(), "C:\\z\\bin\\".to_string());
        vars.insert("~DP0".to_string(), "C:\\z\\".to_string());
        let out = expand_vars("\"%~dp0bin\\winws.exe\" --wf-tcp=80,443", &vars);
        assert_eq!(out, "\"C:\\z\\bin\\winws.exe\" --wf-tcp=80,443");
        let out = expand_vars("%BIN%x.exe", &vars);
        assert_eq!(out, "C:\\z\\bin\\x.exe");
    }
}
