//! Мелкие утилиты: хеши, атомарная запись, форматирование, редакция секретов.

use std::io::Write;
use std::path::Path;

use sha2::{Digest, Sha256};

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn random_hex(n_bytes: usize) -> String {
    let mut buf = Vec::with_capacity(n_bytes);
    for _ in 0..n_bytes {
        buf.push(rand::random::<u8>());
    }
    hex::encode(buf)
}

/// Атомарная запись: temp-файл рядом + переименование.
pub fn atomic_write(path: &Path, data: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("dat")
    ));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn now_rfc3339() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn now_unix() -> i64 {
    chrono::Local::now().timestamp()
}

pub fn format_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

pub fn format_eta_secs(secs: i64) -> String {
    if secs <= 0 {
        return "—".into();
    }
    let days = secs / 86_400;
    if days > 0 {
        format!("{days} дн.")
    } else {
        let hours = secs / 3_600;
        format!("{hours} ч.")
    }
}

/// Маскирует секрет: оставляет первые и последние символы.
pub fn mask_secret(s: &str) -> String {
    let n = s.chars().count();
    if n <= 8 {
        return "•".repeat(n.max(1));
    }
    let first: String = s.chars().take(4).collect();
    let last: String = s.chars().skip(n.saturating_sub(2)).collect();
    format!("{first}…{last}")
}

/// Убирает ANSI-последовательности цвета: дочерние процессы (sing-box, winws)
/// пишут их даже при `NO_COLOR=1`, а в журнале нужен чистый текст.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                while let Some(n) = chars.next() {
                    if ('\u{40}'..='\u{7e}').contains(&n) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(n) = chars.next() {
                    if n == '\u{7}' {
                        break;
                    }
                    if n == '\u{1b}' {
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Убирает из строки потенциальные секреты (uuid/hex/base64-подобные токены).
pub fn redact_log_line(line: &str) -> String {
    let line = strip_ansi(line);
    let mut out = String::with_capacity(line.len());
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String| {
        if token.len() >= 24
            && token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/=_-".contains(c))
        {
            out.push_str(&mask_secret(token));
        } else {
            out.push_str(token);
        }
        token.clear();
    };
    for ch in line.chars() {
        if ch.is_whitespace() {
            flush(&mut token, &mut out);
            out.push(ch);
        } else {
            token.push(ch);
        }
    }
    flush(&mut token, &mut out);
    out
}

pub fn median(values: &mut [u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

pub fn clamp_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// Имя сервера для показа: убираем эмодзи (Windows рисует флаги как пару букв
/// в рамках, а огонь/молнию — блёклым монохромным глифом) и лишние пробелы.
/// Само имя в конфиге не меняем.
pub fn display_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_space = false;
    for ch in name.chars() {
        if is_emoji(ch) {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        name.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_emoji(ch: char) -> bool {
    matches!(
        ch as u32,
        0x1F000..=0x1FAFF // пиктограммы, флаги, смайлы, skin tones
            | 0x2600..=0x27BF // разные символы и dingbats
            | 0x2B00..=0x2BFF
            | 0xFE00..=0xFE0F // variation selectors
            | 0x200D // zero-width joiner
            | 0x20E3 // keycap
            | 0xE0020..=0xE007F // tag characters
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha_is_stable() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn masks_secret() {
        assert_eq!(mask_secret("0123456789abcdef"), "0123…ef");
        assert_eq!(mask_secret("short"), "•••••");
    }

    #[test]
    fn display_name_strips_flags() {
        assert_eq!(display_name("🇫🇷 Франция 🔥"), "Франция");
        assert_eq!(display_name("  🇩🇪  Германия  "), "Германия");
        assert_eq!(display_name("🇺🇸"), "🇺🇸");
        assert_eq!(display_name("Финляндия ⚡"), "Финляндия");
    }

    #[test]
    fn ansi_is_stripped() {
        assert_eq!(strip_ansi("\u{1b}[31mERROR\u{1b}[0m: тест"), "ERROR: тест");
        assert_eq!(strip_ansi("без цвета"), "без цвета");
    }

    #[test]
    fn bytes_human() {
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
    }
}
