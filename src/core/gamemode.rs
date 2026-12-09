//! Игровой режим: не трогаем сеть и не гоняем пробы, пока игра на переднем плане.
//! Это убирает микроподтормаживания от перезапусков обхода DPI и частых запросов.

use crate::core::config::GameModeConfig;
use crate::platform::winapi::ForegroundInfo;

/// Процессы, которые не считаем играми даже в полноэкранном режиме.
const NOT_GAMES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
    "thorium.exe",
    "yandex.exe",
    "browser.exe",
    "zen.exe",
    "librewolf.exe",
    "floorp.exe",
    "waterfox.exe",
    "arc.exe",
    "vlc.exe",
    "mpv.exe",
    "wmplayer.exe",
    "kittytune.exe",
    "spotify.exe",
    "yandexmusic.exe",
    "foobar2000.exe",
    "telegram.exe",
    "ayugram.exe",
    "exteragram.exe",
    "kotatogram.exe",
    "unigram.exe",
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "obs64.exe",
    "obs32.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "zcode.exe",
    "code.exe",
    "antigravity.exe",
    "explorer.exe",
    "blokirovka.exe",
    "applicationframehost.exe",
    "chronosd.exe",
    "snippingtool.exe",
    "windowsterminal.exe",
    "powershell.exe",
    "cmd.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
];

#[derive(Debug, Clone, Default)]
pub struct GameStatus {
    pub active: bool,
    pub process: String,
    pub title: String,
    pub reason: Option<&'static str>,
}

impl GameStatus {
    pub fn describe(&self) -> String {
        if !self.active {
            return "игровой режим не активен".into();
        }
        if self.process.is_empty() {
            "игровой режим: полноэкранное приложение".into()
        } else {
            format!("игровой режим: {}", self.process)
        }
    }
}

pub fn evaluate(info: Option<&ForegroundInfo>, cfg: &GameModeConfig) -> GameStatus {
    if !cfg.enabled {
        return GameStatus::default();
    }
    let Some(info) = info else {
        return GameStatus::default();
    };
    let proc_lower = info.process.to_ascii_lowercase();

    if !info.fullscreen {
        return GameStatus {
            active: false,
            process: info.process.clone(),
            title: info.title.clone(),
            reason: None,
        };
    }

    if !proc_lower.is_empty()
        && cfg
            .processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&info.process))
    {
        return GameStatus {
            active: true,
            process: info.process.clone(),
            title: info.title.clone(),
            reason: Some("известная игра"),
        };
    }

    if cfg.detect_fullscreen
        && info.fullscreen
        && !proc_lower.is_empty()
        && !NOT_GAMES.contains(&proc_lower.as_str())
    {
        return GameStatus {
            active: true,
            process: info.process.clone(),
            title: info.title.clone(),
            reason: Some("полноэкранный режим"),
        };
    }

    GameStatus {
        active: false,
        process: info.process.clone(),
        title: info.title.clone(),
        reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(process: &str, fullscreen: bool) -> ForegroundInfo {
        ForegroundInfo {
            process: process.into(),
            title: "test".into(),
            fullscreen,
        }
    }

    #[test]
    fn known_game_enables_mode() {
        let cfg = GameModeConfig::default();
        let windowed = evaluate(Some(&info("cs2.exe", false)), &cfg);
        assert!(!windowed.active);
        let fullscreen = evaluate(Some(&info("cs2.exe", true)), &cfg);
        assert!(fullscreen.active);
    }

    #[test]
    fn fullscreen_browser_is_not_game() {
        let cfg = GameModeConfig::default();
        let st = evaluate(Some(&info("chrome.exe", true)), &cfg);
        assert!(!st.active);
    }

    #[test]
    fn unknown_fullscreen_is_game() {
        let cfg = GameModeConfig::default();
        let st = evaluate(Some(&info("somegame.exe", true)), &cfg);
        assert!(st.active);
    }

    #[test]
    fn disabled_never_activates() {
        let mut cfg = GameModeConfig::default();
        cfg.enabled = false;
        let st = evaluate(Some(&info("cs2.exe", true)), &cfg);
        assert!(!st.active);
    }
}
