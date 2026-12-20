//! Настоящий Zapret из пакета Flowseal: запускает `winws2.exe`/`winws.exe` с
//! аргументами выбранного `.bat` (ALT11, General, …) - тот же движок, что
//! проверяет тестер Flowseal. Встроенная reimplementация не воспроизводит
//! рецепты точно, поэтому при наличии пакета используется оригинал.
//!
//! Поддержаны оба поколения пакета:
//! - 2.0.0+ (`bin\winws2.exe`, zapret2 core, lua-рецепты, `%LUA%`,
//!   `%YoutubeWSOptions%`/`%YoutubeWSProfile%`, `--wf-*-out=`);
//! - 1.x (`bin\winws.exe`, только `%BIN%`/`%LISTS%`/`%GameFilter*%`).
//!
//! Пакет: папка с `bin\` и `*.bat` (наш экземпляр - `data\components\flowseal`).
//! Процесс скрытый, в Job Object приложения; логи - в общий журнал.

use crate::core::config::GameFilter;
use std::path::{Path, PathBuf};

/// Находит пакет Flowseal: явный путь (наш экземпляр в data) → типовые места.
pub fn find_pack(explicit: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        let path = PathBuf::from(p);
        if is_pack(&path) {
            return Some(path);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(drive) = std::env::var_os("SystemDrive") {
        // Типичное место старого пакета этого пользователя: <SystemDrive>\useless\zapret.
        candidates.push(PathBuf::from(&drive).join("useless").join("zapret"));
    }
    candidates.push(PathBuf::from(r"D:\useless\zapret"));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(&local).join("Programs").join("zapret"));
        candidates.push(PathBuf::from(&local).join("zapret"));
    }
    candidates.into_iter().find(|path| is_pack(path))
}

fn is_pack(path: &Path) -> bool {
    let bin = path.join("bin");
    bin.join("winws2.exe").exists() || bin.join("winws.exe").exists()
}

/// Какой winws запускать: у 2.0.0+ движок называется `winws2.exe`.
pub fn winws_exe(pack: &Path) -> PathBuf {
    let v2 = pack.join("bin").join("winws2.exe");
    if v2.exists() {
        v2
    } else {
        pack.join("bin").join("winws.exe")
    }
}

/// Профили = `.bat` файлы пакета (имя файла без расширения), без служебного `service.bat`.
pub fn profiles(pack: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(pack)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let low = name.to_ascii_lowercase();
            if low.ends_with(".bat") && low != "service.bat" {
                Some(name[..name.len() - 4].to_string())
            } else {
                None
            }
        })
        .collect();
    out.sort_by(|a, b| {
        let key = |n: &str| -> (u8, u32, String) {
            let up = n.to_ascii_uppercase();
            if up == "GENERAL (ALT11)" {
                (0, 0, up)
            } else if up == "GENERAL" {
                (1, 0, up)
            } else if up == "GENERAL (ALT)" {
                (2, 1, up)
            } else if let Some(rest) = up.strip_prefix("GENERAL (ALT") {
                if let Ok(num) = rest.trim_end_matches(')').parse::<u32>() {
                    return (2, num, up);
                }
                (3, 0, up)
            } else {
                (4, 0, up)
            }
        };
        key(a).cmp(&key(b))
    });
    out
}

/// Имя профиля для интерфейса - как у Flowseal: имя `.bat` без расширения
/// («general (ALT11)», «general (ALT)», «general»), без сокращений.
pub fn display_name(id: &str) -> String {
    id.trim().to_string()
}

/// Откуда узнаём о новых версиях пакета (тот же адрес, что в service.bat).
pub const VERSION_URL: &str =
    "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/main/.service/version.txt";

/// Локальная версия пакета: `set "LOCAL_VERSION=x.y.z"` из service.bat.
pub fn pack_version(pack: &Path) -> Option<String> {
    let text = std::fs::read_to_string(pack.join("service.bat")).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("set \"LOCAL_VERSION=") {
            let end = rest.trim_end().trim_end_matches('"');
            let value = end.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Версия `a` новее `b`? Сравнение по числовым частям («2.10.0» > «2.9.3»).
pub fn version_newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.trim().parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(a), parse(b));
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// «Выключенный» GameFilter в service.bat Flowseal подставляет порт-заглушку 12:
/// фильтр формально валиден, но такого трафика не бывает. Включённый - весь
/// диапазон игровых портов 1024-65535 (как GameFilterRange по умолчанию).
const GF_OFF: &str = "12";
const GF_FULL: &str = "1024-65535";

/// Значения `%GameFilterTCP%`/`%GameFilterUDP%`/`%GameFilter%` (поколение 2.0.0+),
/// повторяет `:game_switch_status` в service.bat.
fn game_filter_env(gf: GameFilter) -> (String, String, String) {
    let (tcp, udp) = match gf {
        GameFilter::Off => (GF_OFF, GF_OFF),
        GameFilter::Tcp => (GF_FULL, GF_OFF),
        GameFilter::Udp => (GF_OFF, GF_FULL),
        GameFilter::Both => (GF_FULL, GF_FULL),
    };
    let single = if gf == GameFilter::Udp { udp } else { tcp };
    (tcp.to_string(), udp.to_string(), single.to_string())
}

/// (глобальные опции, блок GooglevideoWS) - как `:youtube_ws_status` в service.bat.
/// Пути в опциях относительные (`..\lua\...`): winws всегда запускается с cwd = bin.
fn youtube_ws_env(mode: &str) -> (String, String) {
    const OPTIONS: &str = "--wf-tcp-empty=1 --ipcache-hostname=1 --lua-init=@\"..\\lua\\wssize-compensate.lua\" --lua-init=@\"..\\lua\\wssize-retry.lua\"";
    const PROFILE: &str = "--name=GooglevideoWS --filter-tcp=443 --hostlist-domains=googlevideo.com --payload=all --in-range=-s1 --lua-desync=wssize_first_retry --lua-desync=wssize_compensate --in-range=x --lua-desync=wssize:wsize=1:scale=1 --payload=tls_client_hello";
    match mode {
        "ws-fake" => (
            format!("{OPTIONS} --blob=gz:0x00000000"),
            format!(
                "{PROFILE} --lua-desync=fake:blob=gz:tcp_seq=-10000:tcp_ack=-66000:ip_id=zero:repeats=5 \
                 --lua-desync=multidisorder:pos=1,midsld:ip_id=zero --new"
            ),
        ),
        "ws-disorder" => (
            OPTIONS.to_string(),
            format!("{PROFILE} --lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero --new"),
        ),
        "ws-disorder2" => (
            OPTIONS.to_string(),
            format!(
                "{PROFILE} --lua-desync=multidisorder:pos=1,sld+2,midsld+2,endhost-3:ip_id=zero --new"
            ),
        ),
        // disabled - режим по умолчанию у Flowseal, если флаг-файла нет.
        _ => (String::new(), String::new()),
    }
}

/// Извлекает аргументы winws из `.bat` с подстановкой настроек приложения:
/// Game Filter, YouTube WS (как в меню Flowseal) и режим QUIC.
pub fn parse_args_for(
    bat: &Path,
    game_filter: GameFilter,
    youtube_ws: &str,
    block_quic: bool,
) -> Result<Vec<String>, String> {
    let raw = std::fs::read(bat).map_err(|e| format!("{}: {e}", bat.display()))?;
    // Батники Flowseal - UTF-8/ANSI; аргументы ASCII, битые байты просто выкидываем.
    let text = String::from_utf8_lossy(&raw);
    // Поколение пакета определяем по бинарнику: у 2.0.0+ это winws2.exe, и
    // service.bat подставляет в GameFilter заглушку «12». В старом пакете
    // переменные оставались пустыми - там прежнее поведение (чистка блоков).
    let new_gen = bat
        .parent()
        .unwrap_or(Path::new("."))
        .join("bin")
        .join("winws2.exe")
        .exists();
    let (gf_tcp, gf_udp, gf_single) = if new_gen {
        game_filter_env(game_filter)
    } else {
        (String::new(), String::new(), String::new())
    };
    let (ws_options, ws_profile) = if new_gen {
        youtube_ws_env(youtube_ws)
    } else {
        (String::new(), String::new())
    };

    // Сбор блока запуска: первый `start … winws` с многострочными `^`.
    // В батниках 2.0.0 строки разделяются ПУСТЫМИ строками: cmd строку из одного
    // `^`+CRLF склеивает со следующей (пустая строка «съедается»), поэтому
    // продолжение ищем в первой же непустой строке.
    let mut block: Vec<&str> = Vec::new();
    let mut collecting = false;
    for line in text.lines() {
        let line = line.trim();
        if !collecting {
            if line.to_ascii_lowercase().starts_with("start ") && line.contains("winws") {
                collecting = true;
                block.push(line);
                // Однострочный запуск - уже собран.
                if !line.ends_with('^') {
                    break;
                }
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        block.push(line);
        if !line.ends_with('^') {
            break;
        }
    }
    if block.is_empty() {
        return Err("в батнике нет запуска winws".into());
    }
    let joined = block
        .iter()
        .map(|l| l.trim_end_matches('^').trim())
        .collect::<Vec<_>>()
        .join(" ");
    // winws.exe или winws2.exe: ищем общую часть и перепрыгиваем имя файла.
    let lower = joined.to_ascii_lowercase();
    let idx = lower.find("winws").ok_or("не найден winws в строке запуска")?;
    let after = &joined[idx..];
    let exe_end = after
        .to_ascii_lowercase()
        .find(".exe")
        .map(|p| p + 4)
        .ok_or("не найден .exe после winws")?;
    let mut args_str = &after[exe_end..];
    if let Some(rest) = args_str.strip_prefix('"') {
        args_str = rest;
    }

    let dir = bat.parent().unwrap_or(Path::new("."));
    let bin = dir.join("bin");
    let lists = dir.join("lists");
    let lua = dir.join("lua");
    let expanded = args_str
        .replace("%YoutubeWSOptions%", &ws_options)
        .replace("%YoutubeWSProfile%", &ws_profile)
        .replace("%~dp0", &format!("{}\\", dir.display()))
        .replace("%BIN%", &format!("{}\\", bin.display()))
        .replace("%LISTS%", &format!("{}\\", lists.display()))
        .replace("%LUA%", &format!("{}\\", lua.display()))
        .replace("%GameFilterTCP%", &gf_tcp)
        .replace("%GameFilterUDP%", &gf_udp)
        .replace("%GameFilter%", &gf_single);
    // Подчистить следы пустых подстановок в списках портов.
    let re_clean = |s: String| -> String {
        let mut out = s;
        while out.contains(",,") {
            out = out.replace(",,", ",");
        }
        for key in [
            "--wf-tcp=",
            "--wf-udp=",
            "--wf-tcp-out=",
            "--wf-udp-out=",
            "--filter-udp=",
            "--filter-tcp=",
        ] {
            // Убираем висячие и ведущие запятые во всех вхождениях.
            let mut cursor = 0usize;
            while let Some(rel) = out[cursor..].find(key) {
                let val_start = cursor + rel + key.len();
                let rest = &out[val_start..];
                let val_len = rest.find(' ').unwrap_or(rest.len());
                let value = &rest[..val_len];
                let trimmed = value.trim_matches(',').to_string();
                if trimmed.len() != value.len() {
                    out.replace_range(val_start..val_start + val_len, &trimmed);
                    cursor = val_start + trimmed.len();
                } else {
                    cursor = val_start + val_len;
                }
            }
        }
        out
    };
    let expanded = re_clean(expanded);
    // Токенизация с учётом кавычек.
    let mut args = Vec::new();
    let mut cur = String::new();
    // Кавычки только группируют: значение с пробелом остаётся одним токеном,
    // но сами кавычки снимаются. winws получает `--name=Discord Voice` и
    // `--lua-init=@..\luaile.lua` без кавычек; их сохранение ломало пути
    // («bad file '\..\lua\...'»).
    let mut quoted = false;
    for ch in expanded.chars() {
        match ch {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    if args.is_empty() {
        return Err("пустые аргументы winws".into());
    }

    // Блоковая чистка: «игровые» блоки-правила зависят от %GameFilterTCP/UDP%.
    // Без подстановки у блока остаётся --filter-tcp= с ПУСТЫМ значением - winws
    // падает с «Invalid port filter :». Такие блоки выбрасываем ЦЕЛИКОМ (иначе
    // правило с фейком max.ru начало бы ловить весь трафик), пустые токены-
    // фильтры в глобальной части - просто удаляем.
    let is_empty_filter = |tok: &str| {
        (tok.starts_with("--filter-tcp=")
            || tok.starts_with("--filter-udp=")
            || tok.starts_with("--filter-l7="))
            && tok[tok.find('=').map(|i| i + 1).unwrap_or(0)..].is_empty()
    };
    let mut blocks: Vec<Vec<String>> = vec![Vec::new()];
    for tok in args {
        if tok == "--new" {
            blocks.push(Vec::new());
        } else {
            blocks.last_mut().expect("есть хотя бы один блок").push(tok);
        }
    }
    let is_any_filter = |tok: &str| {
        tok.starts_with("--filter-tcp=")
            || tok.starts_with("--filter-udp=")
            || tok.starts_with("--filter-l7=")
    };
    let mut cleaned: Vec<String> = Vec::new();
    for (idx, block) in blocks.into_iter().enumerate() {
        let had_empty_filter = block.iter().any(|tok| is_empty_filter(tok));
        if had_empty_filter {
            if idx == 0 {
                // В нулевом блоке до первого --filter-* идут глобальные --wf-* опции.
                let cutoff = block
                    .iter()
                    .position(|tok| is_any_filter(tok))
                    .unwrap_or(block.len());
                cleaned.extend(block.into_iter().take(cutoff));
            }
            continue;
        }
        if !cleaned.is_empty() {
            cleaned.push("--new".to_string());
        }
        cleaned.extend(block);
    }
    let args = strip_game_unknown_tcp_payload(cleaned);
    if args.is_empty() {
        return Err("после чистки игровых блоков не осталось аргументов".into());
    }
    if block_quic {
        return Ok(args);
    }
    Ok(strip_quic_blocks(args))
}

/// Убирает `--payload=unknown` из блока `GameFilter TCP` (`--filter-tcp=1024-...`):
/// при `IPSet = Any` фейки и `multisplit` на неизвестный бинарный TCP ломают
/// рукопожатие Minecraft (например, MineGuard `185.9.145.103:31591`) и других игр.
/// Правила `tls_client_hello`, `http_req` и `GameFilter UDP` остаются нетронутыми.
fn strip_game_unknown_tcp_payload(args: Vec<String>) -> Vec<String> {
    let mut blocks: Vec<Vec<String>> = vec![Vec::new()];
    for tok in args {
        if tok == "--new" {
            blocks.push(Vec::new());
        } else {
            blocks.last_mut().expect("есть хотя бы один блок").push(tok);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for (idx, block) in blocks.into_iter().enumerate() {
        let is_game_tcp = block.iter().any(|t| t == "--name=GameFilter TCP")
            || block.iter().any(|t| t.starts_with("--filter-tcp=1024-"));
        if idx > 0 {
            out.push("--new".to_string());
        }
        if !is_game_tcp {
            out.extend(block);
            continue;
        }
        let mut skipping = false;
        for tok in block {
            if tok.starts_with("--payload=") {
                skipping = tok == "--payload=unknown";
                if skipping {
                    continue;
                }
            } else if skipping {
                continue;
            }
            out.push(tok);
        }
    }
    out
}

/// Убирает перехват UDP 443, НЕ меняя порядок остальных аргументов:
/// порт 443 вычёркивается из `--wf-udp=`/`--wf-udp-out=` (глобальная опция
/// остаётся на месте), блоки с `--filter-udp=443` выбрасываются целиком.
/// Голос Discord и игровые UDP-порты не трогаем.
fn strip_quic_blocks(args: Vec<String>) -> Vec<String> {
    let is_wf_udp = |tok: &str| tok.starts_with("--wf-udp=") || tok.starts_with("--wf-udp-out=");
    let mut blocks: Vec<Vec<String>> = vec![Vec::new()];
    for tok in args {
        if tok == "--new" {
            blocks.push(Vec::new());
        } else {
            blocks.last_mut().expect("есть хотя бы один блок").push(tok);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for (idx, mut block) in blocks.into_iter().enumerate() {
        for tok in block.iter_mut().filter(|t| is_wf_udp(t)) {
            let eq = tok.find('=').expect("в опции есть =");
            let ports = tok[eq + 1..]
                .split(',')
                .filter(|p| *p != "443")
                .collect::<Vec<_>>()
                .join(",");
            *tok = format!("{}{ports}", &tok[..=eq]);
        }
        // В нулевом блоке до первого фильтра идут глобальные опции
        // (--wf-*, --lua-init, --template): их сохраняем всегда.
        let filter_pos = if idx == 0 {
            block
                .iter()
                .position(|t| t.starts_with("--filter-") || t.starts_with("--name="))
                .unwrap_or(block.len())
        } else {
            0
        };
        let is_quic = block[filter_pos..].iter().any(|t| t == "--filter-udp=443");
        let keep = if is_quic { filter_pos } else { block.len() };
        if keep > 0 && idx > 0 && !out.is_empty() {
            out.push("--new".to_string());
        }
        out.extend(block.into_iter().take(keep));
    }
    out
}

/// Создаёт отсутствующие пользовательские списки пакета (`*-user.txt`).
/// Батники 2.0.0 ссылаются на них напрямую; оригинальный service.bat
/// делает то же самое при каждом запуске (`load_user_lists`).
pub fn ensure_user_lists(pack: &Path) {
    let lists = pack.join("lists");
    if std::fs::create_dir_all(&lists).is_err() {
        return;
    }
    for (name, placeholder) in [
        ("list-general-user.txt", "# Never leave this file empty
domain.example.abc
"),
        ("list-exclude-user.txt", "domain.example.abc
"),
        ("ipset-exclude-user.txt", "203.0.113.113/32
"),
    ] {
        let file = lists.join(name);
        if !file.exists() {
            let _ = std::fs::write(&file, placeholder);
        }
    }
}

/// Старый вход для тестов: выключенный GameFilter и YouTube WS по умолчанию.
pub fn parse_args(bat: &Path) -> Result<Vec<String>, String> {
    parse_args_for(bat, GameFilter::Off, "ws-disorder", true)
}

/// Совместимость: `drop_quic=true` оставляет QUIC-блоки, `false` - выкидывает.
pub fn parse_args_with_quic(bat: &Path, drop_quic: bool) -> Result<Vec<String>, String> {
    parse_args_for(bat, GameFilter::Off, "ws-disorder", drop_quic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_replaces_and_cleans_ports() {
        let dir = std::env::temp_dir().join(format!("fs-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let bat = dir.join("general (ALT11).bat");
        std::fs::write(
            &bat,
            "set \"BIN=%~dp0bin\\\"\r\n\
             start \"zapret: t\" /min \"%BIN%winws.exe\" --wf-tcp=80,443,%GameFilterTCP% ^\r\n\
             --filter-udp=443 --hostlist=\"%LISTS%list-general.txt\" --dpi-desync=fake --dpi-desync-repeats=11\r\n",
        )
        .unwrap();
        let args = parse_args(&bat).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains(&format!("{}\\list-general.txt", dir.join("lists").display())));

        assert!(joined.contains("--wf-tcp=80,443"), "{joined}");
        assert!(!joined.contains(",,"));
        assert!(!joined.contains('%'), "нет неполных подстановок: {joined}");

        // «Игровой» блок с --filter-tcp=%GameFilterTCP% (пусто в старом пакете)
        // выбрасывается целиком, а его --new не склеивает соседние блоки.
        let bat2 = dir.join("general (EXP).bat");
        std::fs::write(
            &bat2,
            "start \"zapret: t\" /min \"%BIN%winws.exe\" --wf-udp=443 ^
             --filter-udp=443 --hostlist=\"%LISTS%a.txt\" --dpi-desync=fake --new ^
             --filter-tcp=%GameFilterTCP% --ipset=\"%LISTS%ipset-all.txt\" --dpi-desync=fake --new ^
             --filter-tcp=443 --hostlist=\"%LISTS%b.txt\" --dpi-desync=fake
",
        )
        .unwrap();
        let args2 = parse_args(&bat2).unwrap();
        let joined2 = args2.join(" ");
        assert!(
            !args2.iter().any(|a| a == "--filter-tcp=") && !joined2.contains("ipset-all"),
            "игровой блок должен исчезнуть целиком: {joined2}"
        );
        assert!(
            args2.iter().any(|a| a == "--filter-tcp=443"),
            "валидный фильтр последнего блока сохранён: {joined2}"
        );
        assert!(joined2.contains("--hostlist"), "нормальные блоки остаются: {joined2}");

        assert_eq!(
            joined2.matches("--new").count(),
            1,
            "один --new между двумя живыми блоками: {joined2}"
        );

        assert_eq!(
            profiles(&dir),
            vec!["general (ALT11)".to_string(), "general (EXP)".to_string()]
        );
        assert!(profiles(&dir.join("bin")).is_empty(), "нет батников - пусто");
        assert_eq!(display_name("general (ALT11)"), "general (ALT11)");
        assert!(version_newer("2.0.1", "2.0.0"));
        assert!(version_newer("2.10.0", "2.9.9"));
        assert!(!version_newer("2.0.0", "2.0.0"));
        assert!(!version_newer("1.9", "2.0"));
        // Без QUIC в старом пакете: глобальные --wf-* остаются на месте.
        let no_quic = parse_args_with_quic(&bat, false).unwrap().join(" ");
        assert!(no_quic.starts_with("--wf-tcp=80,443"), "{no_quic}");
        assert!(!no_quic.contains("--filter-udp=443"), "{no_quic}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parse_flowseal_200_winws2_lua_and_youtube_ws() {
        let dir = std::env::temp_dir().join(format!("fs2k-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        // Поколение 2.0.0 определяется наличием winws2.exe.
        std::fs::write(dir.join("bin").join("winws2.exe"), b"").unwrap();
        let bat = dir.join("general (ALT11).bat");
        std::fs::write(
            &bat,
            "@echo off\r\n\
             set \"BIN=%~dp0bin\\\"\r\n\
             set \"LISTS=%~dp0lists\\\"\r\n\
             set \"LUA=%~dp0lua\\\"\r\n\
             start \"zapret: %~n0\" /min \"%BIN%winws2.exe\" --wf-tcp-out=80,443,%GameFilterTCP% --wf-udp-out=443,50000-50100,%GameFilterUDP% %YoutubeWSOptions% ^\r\n\
             \r\n\
             --lua-init=@\"%LUA%blobs.lua\" ^\r\n\
             \r\n\
             --template=i --new ^\r\n\
             \r\n\
             %YoutubeWSProfile% ^\r\n\
             --name=\"Domain Quic\" --filter-udp=443 --hostlist=\"%LISTS%list-general.txt\" --new ^\r\n\
             --name=\"Domain TLS\" --filter-tcp=443 --hostlist=\"%LISTS%list-google.txt\"\r\n",
        )
        .unwrap();
        // GameFilter выключен (подстановка «12»), YouTube WS - ws-disorder, QUIC не трогаем.
        let args = parse_args_for(&bat, GameFilter::Off, "ws-disorder", true).unwrap();
        let joined = args.join(" ");
        assert!(
            joined.contains(&format!("{}\\blobs.lua", dir.join("lua").display())),
            "путь lua раскрыт: {joined}"
        );
        assert!(joined.contains("--wf-tcp-out=80,443,12"), "{joined}");
        assert!(joined.contains("--wf-udp-out=443,50000-50100,12"), "{joined}");
        assert!(
            joined.contains("--lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero"),
            "блок GooglevideoWS подставлен: {joined}"
        );
        assert!(
            joined.contains("--filter-udp=443"),
            "QUIC-блоки сохранены при block_quic: {joined}"
        );
        assert!(!joined.contains('%'), "нет неполных подстановок: {joined}");
        assert_eq!(winws_exe(&dir), dir.join("bin").join("winws2.exe"));

        // Без QUIC: блоки UDP 443 выкинуты, порт 443 убран и из --wf-udp-out.
        let no_quic = parse_args_for(&bat, GameFilter::Off, "ws-disorder", false).unwrap();
        let joined2 = no_quic.join(" ");
        assert!(!no_quic.iter().any(|a| a == "--filter-udp=443"), "{joined2}");
        assert!(
            joined2.contains("--wf-udp-out=50000-50100,12"),
            "443 выкинут из wf-udp-out: {joined2}"
        );
        assert!(
            joined2.contains("--filter-tcp=443"),
            "TCP-блоки не тронуты: {joined2}"
        );
        // Порядок как в батнике: глобальные опции → шаблоны → GooglevideoWS → Domain TLS.
        let pos = |needle: &str| joined2.find(needle).unwrap_or_else(|| panic!("нет {needle}: {joined2}"));
        assert!(pos("--ipcache-hostname=1") < pos("--template=i"), "{joined2}");
        assert!(pos("--template=i") < pos("--name=GooglevideoWS"), "{joined2}");
        assert!(pos("--name=GooglevideoWS") < pos("--name=Domain TLS"), "{joined2}");
        // Кавычки в аргументы не попадают: с ними winws не находит файлы lua.
        assert!(
            no_quic.iter().all(|a| !a.contains('"')),
            "в аргументах не должно быть кавычек: {joined2}"
        );
        assert!(!joined2.contains("Domain Quic"), "{joined2}");

        // Game Filter включён на TCP и UDP; YouTube WS выключен.
        let both = parse_args_for(&bat, GameFilter::Both, "disabled", true).unwrap();
        let joined3 = both.join(" ");
        assert!(joined3.contains("--wf-tcp-out=80,443,1024-65535"), "{joined3}");
        assert!(
            joined3.contains("--wf-udp-out=443,50000-50100,1024-65535"),
            "{joined3}"
        );
        assert!(!joined3.contains("GooglevideoWS"), "WS выключен: {joined3}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn strip_game_unknown_tcp_keeps_tls_http_and_udp() {
        let args: Vec<String> = [
            "--name=GameFilter TCP",
            "--filter-tcp=1024-65535",
            "--ipset=ipset-all.txt",
            "--payload=tls_client_hello",
            "--lua-desync=fake:blob=stun2",
            "--payload=http_req",
            "--lua-desync=multisplit:pos=1",
            "--payload=unknown",
            "--lua-desync=fake:blob=stun2:payload=all",
            "--lua-desync=multisplit:pos=1:payload=all",
            "--new",
            "--name=GameFilter UDP",
            "--filter-udp=1024-65535",
            "--payload=all",
            "--lua-desync=fake:blob=ACTIVE_GAME",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let out = strip_game_unknown_tcp_payload(args);
        let joined = out.join(" ");
        assert!(joined.contains("--payload=tls_client_hello"), "{joined}");
        assert!(joined.contains("--payload=http_req"), "{joined}");
        assert!(joined.contains("--lua-desync=fake:blob=stun2"), "{joined}");
        assert!(!joined.contains("--payload=unknown"), "{joined}");
        assert!(!joined.contains(":payload=all"), "{joined}");
        assert!(joined.contains("--name=GameFilter UDP"), "{joined}");
        assert!(joined.contains("ACTIVE_GAME"), "{joined}");
    }

    /// Живой пакет Flowseal: все батники разбираются во всех режимах, и все
    /// файлы списков и lua на месте. Запуск:
    /// `FS_PACK=<папка пакета> cargo test real_pack -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_pack_parses_in_every_mode() {
        let Ok(pack) = std::env::var("FS_PACK") else {
            return;
        };
        let pack = PathBuf::from(pack);
        ensure_user_lists(&pack);
        for (gf, ws, quic) in [
            (GameFilter::Off, "disabled", false),
            (GameFilter::Off, "ws-disorder", true),
            (GameFilter::Both, "ws-fake", true),
            (GameFilter::Udp, "ws-disorder2", false),
        ] {
            for id in profiles(&pack) {
                let args = parse_args_for(&pack.join(format!("{id}.bat")), gf, ws, quic)
                    .unwrap_or_else(|e| panic!("{id}: {e}"));
                let joined = args.join(" ");
                assert!(!joined.contains('%'), "{id}: неполная подстановка");
                assert!(!joined.contains(",,"), "{id}: пустой порт в списке");
                for tok in &args {
                    let Some(eq) = tok.find('=') else { continue };
                    let val = tok[eq + 1..].trim_start_matches('@').trim_matches('"');
                    let is_file = val.len() > 3 && val.as_bytes()[1] == b':' && val.ends_with(".txt")
                        || val.ends_with(".lua");
                    if is_file {
                        // Относительные пути (..\lua\...) считаются от папки bin.
                        let path = Path::new(val);
                        let full = if path.is_absolute() { path.to_path_buf() } else { pack.join("bin").join(path) };
                        assert!(full.exists(), "{id}: нет файла {val}");
                    }
                }
            }
        }
        // ALT11 целиком. У 2.0.0 - 9 именованных блоков из батника плюс
        // GooglevideoWS; имена с пробелами остаются в кавычках.
        let alt = parse_args_for(&pack.join("general (ALT11).bat"), GameFilter::Off, "ws-disorder", true)
            .expect("ALT11");
        let names = alt.iter().filter(|t| t.starts_with("--name=")).count();
        if pack.join("bin").join("winws2.exe").exists() {
            assert_eq!(names, 10, "блоков ALT11: {names}");
            assert!(
                alt.iter().any(|t| t == "--name=Discord Voice"),
                "имя с пробелом - один аргумент без кавычек"
            );
        } else {
            assert!(alt.iter().any(|t| t == "--dpi-desync=fake"), "старый ALT11 на месте");
        }
    }
}
