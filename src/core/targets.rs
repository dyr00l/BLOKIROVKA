//! Каталог сервисов и целей проверки.
//!
//! Домены используются Auto для генерации hostlist (Zapret) и route-правил (VPN).
//! Цели - реальные endpoint'ы, по которым видно, работает ли сервис через текущий путь.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Core,
    Media,
    Social,
    Ai,
    Telegram,
    Games,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Core => "Базовое",
            Group::Media => "Медиа",
            Group::Social => "Соцсети",
            Group::Ai => "AI",
            Group::Telegram => "Telegram",
            Group::Games => "Игры",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Expect {
    Status(u16),
    AnyBelow(u16),
}

#[derive(Debug, Clone, Copy)]
pub enum TargetKind {
    Http {
        url: &'static str,
        expect: Expect,
        /// Проверять, что тело ответа не похоже на заглушку провайдера.
        reject_block_page: bool,
    },
    Tcp {
        host: &'static str,
        port: u16,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub label: &'static str,
    pub kind: TargetKind,
}

#[derive(Debug, Clone)]
pub struct Service {
    pub id: &'static str,
    pub title: &'static str,
    pub group: Group,
    pub critical: bool,
    pub domains: &'static [&'static str],
    pub targets: Vec<Target>,
}

pub fn http(label: &'static str, url: &'static str, expect: Expect, reject_block_page: bool) -> Target {
    Target {
        label,
        kind: TargetKind::Http {
            url,
            expect,
            reject_block_page,
        },
    }
}

pub fn tcp(label: &'static str, host: &'static str, port: u16) -> Target {
    Target {
        label,
        kind: TargetKind::Tcp { host, port },
    }
}

pub fn services() -> Vec<Service> {
    vec![
        Service {
            id: "cloudflare",
            title: "Cloudflare",
            group: Group::Core,
            critical: false,
            domains: &["cloudflare.com", "1.1.1.1"],
            targets: vec![http(
                "trace",
                "https://1.1.1.1/cdn-cgi/trace",
                Expect::Status(200),
                false,
            )],
        },
        Service {
            id: "google",
            title: "Google",
            group: Group::Core,
            critical: false,
            domains: &["google.com", "gstatic.com", "googleapis.com", "googleusercontent.com"],
            targets: vec![http(
                "generate_204",
                "https://www.google.com/generate_204",
                Expect::Status(204),
                true,
            )],
        },
        Service {
            id: "youtube",
            title: "YouTube",
            group: Group::Media,
            critical: true,
            domains: &[
                "youtube.com",
                "youtu.be",
                "googlevideo.com",
                "ytimg.com",
                "ggpht.com",
                "youtube-nocookie.com",
                "youtubei.googleapis.com",
            ],
            targets: vec![
                http(
                    "generate_204",
                    "https://www.youtube.com/generate_204",
                    Expect::Status(204),
                    true,
                ),
                http(
                    "video cdn",
                    "https://redirector.googlevideo.com/generate_204",
                    Expect::Status(204),
                    true,
                ),
            ],
        },
        Service {
            id: "discord",
            title: "Discord",
            group: Group::Social,
            critical: true,
            domains: &[
                "discord.com",
                "discordapp.com",
                "discord.gg",
                "discordapp.net",
                "discord.media",
                "discordstatus.com",
                "discord.new",
                "dis.gd",
                "discord-activities.com",
            ],
            targets: vec![
                http(
                    "api gateway",
                    "https://discord.com/api/v10/gateway",
                    Expect::Status(200),
                    true,
                ),
                tcp("gateway ws", "gateway.discord.gg", 443),
            ],
        },
        Service {
            id: "telegram",
            title: "Telegram",
            group: Group::Telegram,
            critical: true,
            domains: &[
                "telegram.org",
                "t.me",
                "telegram.me",
                "telegram.dog",
                "telesco.pe",
                "tdesktop.com",
                "web.telegram.org",
            ],
            targets: vec![
                http("web", "https://web.telegram.org/", Expect::AnyBelow(500), true),
                tcp("dc4", "149.154.167.51", 443),
            ],
        },
        Service {
            id: "chatgpt",
            title: "ChatGPT",
            group: Group::Ai,
            critical: true,
            domains: &[
                "chatgpt.com",
                "openai.com",
                "oaistatic.com",
                "oaiusercontent.com",
                "auth0.com",
                "auth0.openai.com",
                "api.openai.com",
                "challenges.cloudflare.com",
                "openaiapi-site.azureedge.net",
                "featuregates.org",
                "featureassets.org",
                "assetsconfigcdn.org",
                "statsigapi.net",
                "statsig.com",
                "events.statsigapi.net",
                "prodregistryv2.org",
            ],
            targets: vec![
                http(
                    "chatgpt trace",
                    "https://chatgpt.com/cdn-cgi/trace",
                    Expect::Status(200),
                    false,
                ),
                http(
                    "api",
                    "https://api.openai.com/v1/models",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "gemini",
            title: "Gemini",
            group: Group::Ai,
            critical: false,
            domains: &[
                "gemini.google.com",
                "bard.google.com",
                "aistudio.google.com",
                "generativelanguage.googleapis.com",
                "alkalimakersuite-pa.clients6.google.com",
                "jnn-pa.googleapis.com",
                "waa-pa.clients6.google.com",
                "signaler-pa.clients6.google.com",
                "proactivebackend-pa.googleapis.com",
                "geller-pa.googleapis.com",
                "aisandbox-pa.googleapis.com",
                "clients6.google.com",
                "ogads-pa.clients6.google.com",
                "peoplestack-pa.clients6.google.com",
                "assistant-s3-pa.googleapis.com",
                "feedback-pa.clients6.google.com",
                "notifications-pa.googleapis.com",
                "ogs.google.com",
                "apis.google.com",
                "accounts.google.com",
            ],
            targets: vec![
                http("gemini", "https://gemini.google.com/", Expect::AnyBelow(500), true),
                http(
                    "aistudio",
                    "https://aistudio.google.com/",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "grok",
            title: "Grok / X",
            group: Group::Ai,
            critical: false,
            domains: &["grok.com", "x.ai", "x.com", "twitter.com", "twimg.com", "t.co"],
            targets: vec![
                http("grok", "https://grok.com/", Expect::AnyBelow(500), true),
                http("x", "https://x.com/", Expect::AnyBelow(500), true),
            ],
        },
        Service {
            id: "instagram",
            title: "Instagram",
            group: Group::Social,
            critical: false,
            domains: &["instagram.com", "cdninstagram.com", "ig.me", "fbcdn.net"],
            targets: vec![
                http("web", "https://www.instagram.com/", Expect::AnyBelow(500), true),
                http(
                    "api",
                    "https://i.instagram.com/api/v1/",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "whatsapp",
            title: "WhatsApp",
            group: Group::Social,
            critical: false,
            domains: &["whatsapp.com", "whatsapp.net", "wa.me"],
            targets: vec![
                http("web", "https://web.whatsapp.com/", Expect::AnyBelow(500), true),
                tcp("api", "g.whatsapp.net", 443),
            ],
        },
        Service {
            id: "twitch",
            title: "Twitch",
            group: Group::Media,
            critical: false,
            domains: &["twitch.tv", "ttvnw.net", "jtvnw.net", "twitchcdn.net"],
            targets: vec![http("web", "https://www.twitch.tv/", Expect::AnyBelow(500), true)],
        },
        Service {
            id: "spotify",
            title: "Spotify",
            group: Group::Media,
            critical: true,
            domains: &["spotify.com", "scdn.co", "spotifycdn.com", "spotify.link"],
            targets: vec![http("web", "https://open.spotify.com/", Expect::AnyBelow(500), true)],
        },
        Service {
            id: "soundcloud",
            title: "SoundCloud",
            group: Group::Media,
            critical: true,
            domains: &[
                "soundcloud.com",
                "sndcdn.com",
                "soundcloud.cloud",
                "api-v2.soundcloud.com",
                "api.soundcloud.com",
                "cf-media.sndcdn.com",
            ],
            targets: vec![
                http(
                    "web",
                    "https://soundcloud.com/",
                    Expect::AnyBelow(500),
                    true,
                ),
                http(
                    "api",
                    "https://api-v2.soundcloud.com/",
                    Expect::AnyBelow(500),
                    true,
                ),
                http(
                    "media cdn",
                    "https://cf-media.sndcdn.com/",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "reddit",
            title: "Reddit",
            group: Group::Social,
            critical: true,
            domains: &["reddit.com", "redd.it", "redditstatic.com", "redditmedia.com"],
            targets: vec![
                http("web", "https://www.reddit.com/", Expect::AnyBelow(500), true),
                http(
                    "static",
                    "https://www.redditstatic.com/",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "notion",
            title: "Notion",
            group: Group::Core,
            critical: false,
            domains: &["notion.so", "notion.site", "notion.com", "notionusercontent.com"],
            targets: vec![
                http("web", "https://www.notion.so/", Expect::AnyBelow(500), true),
                http("api", "https://api.notion.com/v1/", Expect::AnyBelow(500), true),
            ],
        },
        Service {
            id: "medium",
            title: "Medium",
            group: Group::Media,
            critical: false,
            domains: &["medium.com", "mediumcdn.com"],
            targets: vec![http("web", "https://medium.com/", Expect::AnyBelow(500), true)],
        },
        Service {
            id: "linkedin",
            title: "LinkedIn",
            group: Group::Social,
            critical: false,
            domains: &["linkedin.com", "licdn.com"],
            targets: vec![http(
                "web",
                "https://www.linkedin.com/",
                Expect::AnyBelow(500),
                true,
            )],
        },
        Service {
            id: "bluesky",
            title: "Bluesky",
            group: Group::Social,
            critical: false,
            domains: &["bsky.app", "bsky.social", "bsky.network", "cdn.bsky.app"],
            targets: vec![
                http("web", "https://bsky.app/", Expect::AnyBelow(500), true),
                http(
                    "api",
                    "https://public.api.bsky.app/xrpc/app.bsky.actor.getProfile?actor=bsky.app",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "netflix",
            title: "Netflix",
            group: Group::Media,
            critical: false,
            domains: &["netflix.com", "nflxvideo.net", "nflximg.net", "nflxext.com"],
            targets: vec![http(
                "web",
                "https://www.netflix.com/",
                Expect::AnyBelow(500),
                true,
            )],
        },
        Service {
            id: "claude",
            title: "Claude",
            group: Group::Ai,
            critical: false,
            domains: &["claude.ai", "claude.com", "anthropic.com"],
            targets: vec![
                http("web", "https://claude.ai/", Expect::AnyBelow(500), true),
                http(
                    "api",
                    "https://api.anthropic.com/v1/models",
                    Expect::AnyBelow(500),
                    true,
                ),
            ],
        },
        Service {
            id: "copilot",
            title: "Copilot",
            group: Group::Ai,
            critical: false,
            domains: &[
                "copilot.microsoft.com",
                "copilot.cloud.microsoft",
                "sydney.bing.com",
                "edgeservices.bing.com",
            ],
            targets: vec![http(
                "copilot",
                "https://copilot.microsoft.com/",
                Expect::AnyBelow(500),
                true,
            )],
        },
        Service {
            id: "midjourney",
            title: "Midjourney",
            group: Group::Ai,
            critical: false,
            domains: &["midjourney.com"],
            targets: vec![http(
                "web",
                "https://www.midjourney.com/",
                Expect::AnyBelow(500),
                true,
            )],
        },
        Service {
            id: "perplexity",
            title: "Perplexity",
            group: Group::Ai,
            critical: false,
            domains: &["perplexity.ai", "perplexity.com"],
            targets: vec![http(
                "web",
                "https://www.perplexity.ai/",
                Expect::AnyBelow(500),
                true,
            )],
        },
        Service {
            id: "deepseek",
            title: "DeepSeek",
            group: Group::Ai,
            critical: false,
            domains: &["deepseek.com", "deepseek.ai"],
            targets: vec![
                http("chat", "https://chat.deepseek.com/", Expect::AnyBelow(500), true),
                http("api", "https://api.deepseek.com/", Expect::AnyBelow(500), true),
            ],
        },
        Service {
            id: "steam",
            title: "Steam",
            group: Group::Games,
            critical: false,
            domains: &["steampowered.com", "steamcommunity.com", "steamstatic.com", "steamcontent.com"],
            targets: vec![
                http("store", "https://store.steampowered.com/", Expect::AnyBelow(500), true),
                http("community", "https://steamcommunity.com/", Expect::AnyBelow(500), true),
            ],
        },
        Service {
            id: "github",
            title: "GitHub",
            group: Group::Core,
            critical: false,
            domains: &["github.com", "githubusercontent.com", "githubassets.com", "github.io"],
            targets: vec![http("api", "https://api.github.com/", Expect::AnyBelow(500), true)],
        },
        Service {
            id: "speedtest",
            title: "Speedtest",
            group: Group::Core,
            critical: false,
            domains: &["speedtest.net", "cdnst.net", "ooklaserver.net"],
            targets: vec![http(
                "web",
                "https://www.speedtest.net/",
                Expect::AnyBelow(500),
                true,
            )],
        },
    ]
}

pub fn by_id(id: &str) -> Option<Service> {
    services().into_iter().find(|s| s.id == id)
}

/// Минимальный набор для проверки «интернет жив», когда все подсистемы
/// выключены: не нужно гонять весь каталог каждые полминуты.
pub fn idle_check() -> Vec<Service> {
    ["google", "cloudflare"]
        .iter()
        .filter_map(|id| by_id(id))
        .collect()
}

pub fn critical() -> Vec<Service> {
    services().into_iter().filter(|s| s.critical).collect()
}

/// Цели, по которым сравниваем стратегии Zapret (должны покрывать разные типы DPI).
pub fn benchmark() -> Vec<Service> {
    // Инфраструктура (google/cloudflare) исключена: она открывается на любом
    // профиле и ранее выбирала «пустые» стратегии, при которых YouTube был
    // нулевой. Мерием только реально заблокированные цели.
    let wanted = ["youtube", "discord", "telegram", "chatgpt", "soundcloud"];
    services()
        .into_iter()
        .filter(|s| wanted.contains(&s.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        let all = services();
        assert!(all.len() >= 12);
        for s in &all {
            assert!(!s.domains.is_empty(), "{} без доменов", s.id);
            assert!(!s.targets.is_empty(), "{} без целей", s.id);
            assert!(
                s.domains.iter().all(|d| d.contains('.') || d.parse::<std::net::IpAddr>().is_ok()),
                "{} содержит некорректный домен",
                s.id
            );
        }
        assert_eq!(by_id("youtube").unwrap().title, "YouTube");
        assert!(critical().iter().any(|s| s.id == "chatgpt"));
    }

    #[test]
    fn auto_catalog_covers_blocked_services() {
        let critical_ids: Vec<&str> = critical().iter().map(|s| s.id).collect();
        for id in ["youtube", "discord", "telegram", "chatgpt", "soundcloud", "reddit"] {
            assert!(critical_ids.contains(&id), "{id} должен быть критичным для Auto");
        }
        assert_eq!(idle_check().len(), 2);
    }
}
