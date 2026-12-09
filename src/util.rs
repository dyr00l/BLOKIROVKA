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
        return "-".into();
    }
    let days = secs / 86_400;
    if days > 0 {
        format!("{days} дн.")
    } else {
        let hours = secs / 3_600;
        format!("{hours} ч.")
    }
}

/// Русское склонение: `plural(3, "сервер", "сервера", "серверов")` → «3 сервера».
pub fn plural(n: u64, one: &str, few: &str, many: &str) -> String {
    let tail = n % 100;
    let last = n % 10;
    let word = if (11..=14).contains(&tail) {
        many
    } else if last == 1 {
        one
    } else if (2..=4).contains(&last) {
        few
    } else {
        many
    };
    format!("{n} {word}")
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

/// Убрать эмодзи, не трогая пробелы и отступы: для журнала, где важно
/// выравнивание строк. Имена серверов чистятся `display_name` - он ещё и
/// схлопывает лишние пробелы.
pub fn strip_emoji(text: &str) -> String {
    text.chars().filter(|ch| !is_emoji(*ch)).collect()
}

/// Флаг-эмодзи: два символа-буквы региона. Их не пишем текстом - рисуем
/// своей иконкой (draw_flag_for_name), иначе получается пара букв в рамках.
pub fn is_flag_emoji(ch: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch)
}

/// Имя сервера для показа: флаги-эмодзи убираем (рисуем их сами), остальные
/// эмодзи остаются в имени. Лишние пробелы схлопываем. Само имя в конфиге
/// не меняем.
pub fn display_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_space = false;
    for ch in name.chars() {
        if is_flag_emoji(ch) {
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

/// Разбирает имя сервера на чистый текст без флагов/эмодзи и список уникальных эмодзи
/// для аккуратной цветной векторной отрисовки в UI (egui не умеет цветные шрифты COLR).
pub fn split_name_emojis(name: &str) -> (String, Vec<char>) {
    let mut text = String::with_capacity(name.len());
    let mut emojis = Vec::new();
    let mut prev_space = false;
    for ch in name.chars() {
        if is_flag_emoji(ch) || ch == '\u{FE0F}' || ch == '\u{200D}' {
            continue;
        }
        if is_emoji(ch) {
            if !emojis.contains(&ch) && emojis.len() < 3 {
                emojis.push(ch);
            }
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && !text.is_empty() {
                text.push(' ');
            }
            prev_space = true;
        } else {
            text.push(ch);
            prev_space = false;
        }
    }
    (text.trim().to_string(), emojis)
}

/// Короткое имя подписки из адреса: `shop.shukaha.stile` → «Shukaha».
///
/// В интерфейсе ссылку не показываем, а хост целиком выглядит технической
/// строкой. Берём осмысленную часть домена (второй уровень), отбрасываем
/// общие зоны вроде `co.uk` и приводим к читаемому виду.
pub fn friendly_host(host: &str) -> String {
    let host = host.trim().trim_end_matches('.');
    if host.is_empty() {
        return "Подписка".into();
    }
    // Имя, заданное человеком, не трогаем.
    if host.contains(char::is_whitespace) {
        return host.to_string();
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host.to_string();
    }

    let labels: Vec<&str> = host.split('.').filter(|label| !label.is_empty()).collect();
    let mut index = labels.len().saturating_sub(2);
    const COMMON_SECOND_LEVEL: [&str; 10] = [
        "co", "com", "net", "org", "gov", "edu", "ac", "or", "ne", "go",
    ];
    if index > 0
        && labels
            .get(index)
            .is_some_and(|label| COMMON_SECOND_LEVEL.contains(&label.to_ascii_lowercase().as_str()))
    {
        index -= 1;
    }

    let label = labels.get(index).copied().unwrap_or(host);
    let words: Vec<String> = label
        .split(['-', '_', '.'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();

    if words.is_empty() {
        "Подписка".into()
    } else {
        words.join(" ")
    }
}

/// Сетевая ошибка в одну строку для карточки: URL и стек не показываем.
/// Подробности остаются в подсказке при наведении.
pub fn short_network_error(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("status") || lower.contains("http:") || lower.contains("http code") {
        "Сервер ответил ошибкой".into()
    } else if lower.contains("таймаут") || lower.contains("timeout") {
        "Истекло время ожидания".into()
    } else if lower.contains("dns") || lower.contains("resolve") {
        "Не удалось найти сервер".into()
    } else {
        "Ошибка сети".into()
    }
}

/// Убирает из текста ошибки ссылки: в подсказке они не нужны, а подписка -
/// секрет, который нельзя светить даже в интерфейсе.
pub fn without_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut wrote = false;
    for word in text.split_whitespace() {
        let lower = word.to_ascii_lowercase();
        if lower.contains("http://") || lower.contains("https://") {
            continue;
        }
        if wrote {
            out.push(' ');
        }
        out.push_str(word);
        wrote = true;
    }
    if out.is_empty() {
        text.trim().to_string()
    } else {
        out
    }
}

/// ISO-код страны из имени сервера: эмодзи-флаг, двухбуквенный токен или
/// название страны по-русски/по-английски. Нужен, чтобы рисовать настоящий
/// флаг вместо квадратика из шрифта.
pub fn country_code(name: &str) -> Option<&'static str> {
    let chars: Vec<char> = name.chars().collect();
    for pair in chars.windows(2) {
        let a = pair[0] as u32;
        let b = pair[1] as u32;
        if (0x1F1E6..=0x1F1FF).contains(&a) && (0x1F1E6..=0x1F1FF).contains(&b) {
            let code: String = [
                (b'A' + (a - 0x1F1E6) as u8) as char,
                (b'A' + (b - 0x1F1E6) as u8) as char,
            ]
            .into_iter()
            .collect();
            if let Some(found) = code_from_letters(&code) {
                return Some(found);
            }
        }
    }

    for token in name.split(|c: char| !c.is_ascii_alphabetic()) {
        if token.len() == 2 {
            if let Some(code) = code_from_letters(token) {
                return Some(code);
            }
        }
    }

    let lower = name.to_lowercase();
    for (needle, code) in COUNTRY_WORDS {
        if lower.contains(needle) {
            return Some(code);
        }
    }
    None
}

fn code_from_letters(token: &str) -> Option<&'static str> {
    let upper = token.to_ascii_uppercase();
    COUNTRIES
        .iter()
        .find(|code| **code == upper.as_str())
        .copied()
}

const COUNTRIES: &[&str] = &[
    "AE", "AM", "AT", "AU", "BE", "BG", "BR", "CA", "CH", "CN", "CY", "CZ", "DE", "DK", "EE",
    "ES", "FI", "FR", "GB", "GE", "GR", "HK", "HR", "HU", "IE", "IL", "IN", "IS", "IT", "JP",
    "KR", "KZ", "LT", "LU", "LV", "MD", "MT", "NL", "NO", "PL", "PT", "RO", "RS", "RU", "SE",
    "SG", "SI", "SK", "TR", "UA", "US",
];

const COUNTRY_WORDS: &[(&str, &str)] = &[
    ("нидерланд", "NL"), ("голланд", "NL"), ("netherland", "NL"), ("holland", "NL"), ("амстердам", "NL"), ("amsterdam", "NL"),
    ("германи", "DE"), ("german", "DE"), ("deutsch", "DE"), ("франкфурт", "DE"), ("frankfurt", "DE"), ("берлин", "DE"), ("berlin", "DE"),
    ("финлянди", "FI"), ("finland", "FI"), ("хельсинки", "FI"), ("helsinki", "FI"),
    ("франци", "FR"), ("france", "FR"), ("париж", "FR"), ("paris", "FR"),
    ("швеци", "SE"), ("sweden", "SE"), ("стокгольм", "SE"), ("stockholm", "SE"),
    ("норвеги", "NO"), ("norway", "NO"), ("осло", "NO"), ("oslo", "NO"),
    ("дания", "DK"), ("denmark", "DK"), ("копенгаген", "DK"), ("copenhagen", "DK"),
    ("швейцари", "CH"), ("switzerland", "CH"), ("цюрих", "CH"), ("zurich", "CH"),
    ("австри", "AT"), ("austria", "AT"), ("вена", "AT"), ("vienna", "AT"),
    ("польш", "PL"), ("poland", "PL"), ("варшав", "PL"), ("warsaw", "PL"),
    ("чехи", "CZ"), ("czech", "CZ"), ("праг", "CZ"), ("prague", "CZ"),
    ("словаки", "SK"), ("slovak", "SK"),
    ("венгри", "HU"), ("hungary", "HU"), ("будапешт", "HU"), ("budapest", "HU"),
    ("румыни", "RO"), ("romania", "RO"), ("бухарест", "RO"), ("bucharest", "RO"),
    ("болгари", "BG"), ("bulgaria", "BG"), ("софия", "BG"), ("sofia", "BG"),
    ("серби", "RS"), ("serbia", "RS"), ("белград", "RS"), ("belgrade", "RS"),
    ("хорвати", "HR"), ("croatia", "HR"),
    ("словени", "SI"), ("slovenia", "SI"),
    ("эстони", "EE"), ("estonia", "EE"), ("таллин", "EE"), ("tallinn", "EE"),
    ("латви", "LV"), ("latvia", "LV"), ("рига", "LV"), ("riga", "LV"),
    ("литв", "LT"), ("lithuania", "LT"), ("вильнюс", "LT"), ("vilnius", "LT"),
    ("исланди", "IS"), ("iceland", "IS"),
    ("ирланди", "IE"), ("ireland", "IE"), ("дублин", "IE"), ("dublin", "IE"),
    ("великобритани", "GB"), ("британи", "GB"), ("англи", "GB"), ("united kingdom", "GB"),
    ("london", "GB"), ("лондон", "GB"),
    ("испани", "ES"), ("spain", "ES"), ("мадрид", "ES"), ("madrid", "ES"),
    ("португали", "PT"), ("portugal", "PT"),
    ("итали", "IT"), ("italy", "IT"), ("рим", "IT"), ("rome", "IT"), ("милан", "IT"), ("milan", "IT"),
    ("греци", "GR"), ("greece", "GR"),
    ("кипр", "CY"), ("cyprus", "CY"),
    ("турци", "TR"), ("turkey", "TR"), ("türkiye", "TR"), ("стамбул", "TR"), ("istanbul", "TR"),
    ("украин", "UA"), ("ukraine", "UA"), ("киев", "UA"), ("kyiv", "UA"),
    ("казахстан", "KZ"), ("kazakhstan", "KZ"), ("алматы", "KZ"), ("almaty", "KZ"),
    ("грузи", "GE"), ("georgia", "GE"), ("тбилиси", "GE"), ("tbilisi", "GE"),
    ("армени", "AM"), ("armenia", "AM"), ("ереван", "AM"), ("yerevan", "AM"),
    ("молдов", "MD"), ("moldova", "MD"), ("кишинев", "MD"), ("chisinau", "MD"),
    ("израил", "IL"), ("israel", "IL"),
    ("оаэ", "AE"), ("эмират", "AE"), ("emirates", "AE"), ("dubai", "AE"), ("дубай", "AE"),
    ("сингапур", "SG"), ("singapore", "SG"),
    ("гонконг", "HK"), ("hong kong", "HK"),
    ("япони", "JP"), ("japan", "JP"), ("tokyo", "JP"), ("токио", "JP"),
    ("коре", "KR"), ("korea", "KR"), ("seoul", "KR"), ("сеул", "KR"),
    ("китай", "CN"), ("china", "CN"),
    ("инди", "IN"), ("india", "IN"),
    ("сша", "US"), ("америк", "US"), ("united states", "US"), ("usa", "US"),
    ("нью-йорк", "US"), ("new york", "US"), ("майами", "US"), ("miami", "US"), ("ашберн", "US"), ("ashburn", "US"),
    ("канад", "CA"), ("canada", "CA"), ("торонто", "CA"), ("toronto", "CA"),
    ("бразили", "BR"), ("brazil", "BR"),
    ("австрали", "AU"), ("australia", "AU"), ("сидней", "AU"), ("sydney", "AU"),
    ("росси", "RU"), ("russia", "RU"), ("москва", "RU"), ("moscow", "RU"), ("санкт-петербург", "RU"), ("spb", "RU"),
];

/// Серверы «белых списков» и российские узлы часто показывают минимальный пинг,
/// но не открывают заблокированные сервисы. Auto не должен выбирать их первыми.
pub fn server_is_whitelist(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        "белые списки",
        "белый список",
        "whitelist",
        "white list",
        "white-list",
        "рф",
        "россия",
        "russia",
        "russian",
        "москва",
        "moscow",
        "spb",
        "санкт-петербург",
        "реклама",
        "promo",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        || country_code(name) == Some("RU")
}

/// Чем меньше число, тем предпочтительнее сервер при автовыборе.
pub fn server_rank(name: &str, ping_ms: u64) -> u64 {
    let mut score = ping_ms;
    if server_is_whitelist(name) {
        score = score.saturating_add(10_000);
    }
    score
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
    fn display_name_strips_flags_keeps_emoji() {
        // Флаги рисуются своей иконкой, остальные эмодзи остаются в имени.
        assert_eq!(display_name("🇫🇷 Франция 🔥"), "Франция 🔥");
        assert_eq!(display_name("  🇩🇪  Германия  "), "Германия");
        assert_eq!(display_name("🇺🇸"), "🇺🇸");
        assert_eq!(display_name("Финляндия ⚡"), "Финляндия ⚡");
    }

    #[test]
    fn strip_emoji_keeps_spacing() {
        assert_eq!(strip_emoji("🇫🇮  Хельсинки   🔥"), "  Хельсинки   ");
        assert_eq!(strip_emoji("без эмодзи"), "без эмодзи");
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

    #[test]
    fn russian_plural() {
        assert_eq!(plural(1, "сервер", "сервера", "серверов"), "1 сервер");
        assert_eq!(plural(3, "сервер", "сервера", "серверов"), "3 сервера");
        assert_eq!(plural(5, "сервер", "сервера", "серверов"), "5 серверов");
        assert_eq!(plural(11, "сервер", "сервера", "серверов"), "11 серверов");
        assert_eq!(plural(21, "сервер", "сервера", "серверов"), "21 сервер");
    }

    #[test]
    fn friendly_subscription_name() {
        assert_eq!(friendly_host("shop.shukaha.stile"), "Shukaha");
        assert_eq!(friendly_host("sub.example.com"), "Example");
        assert_eq!(friendly_host("example.co.uk"), "Example");
        assert_eq!(friendly_host("my-vpn.example.net"), "Example");
        assert_eq!(friendly_host("127.0.0.1"), "127.0.0.1");
        assert_eq!(friendly_host("Моя подписка"), "Моя подписка");
    }

    #[test]
    fn errors_are_short_and_without_urls() {
        assert_eq!(
            short_network_error("ошибка: error sending request for url (https://x.y/sub)"),
            "Ошибка сети"
        );
        assert_eq!(
            without_urls("connect https://secret.example/sub?token=1 failed"),
            "connect failed"
        );
    }
}
