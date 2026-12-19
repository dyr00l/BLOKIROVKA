//! Встроенный обход DPI (Zapret) - без отдельного `winws.exe`.
//!
//! Раньше приложение запускало `winws.exe` из сборки Flowseal: ещё один
//! процесс с драйвером WinDivert. Теперь движок обхода (вендор
//! [sonicdpi](https://github.com/by-sonic/sonicdpi), MIT/Apache-2.0) живёт
//! в нашем процессе на отдельном потоке: он получает пакеты через WinDivert,
//! разбирает TLS ClientHello/QUIC и подменяет/дробит их по выбранной
//! стратегии.
//!
//! Требования: права администратора (драйвер WinDivert) и файл
//! `WinDivert64.sys` рядом с `blokirovka.exe` (его кладёт `build.rs`).

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use sonicdpi_engine::profile::{
    DiscordVoicePrimeCfg, FakeMultidisorderCfg, FakeMultisplitCfg, HostFakeSplitCfg,
    QuicFakeInitialCfg, TlsMultidisorderCfg, TlsMultisplitCfg,
};
use sonicdpi_engine::{Profile, Target};
use sonicdpi_platform::{DefaultInterceptor, Interceptor, InterceptorConfig, PortRange};

use crate::core::config::{GameFilter, IpsetMode};

/// Параметры встроенного обхода DPI из настроек Zapret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DpiOptions {
    pub drop_quic: bool,
    pub ipset_mode: IpsetMode,
    pub game_filter: GameFilter,
}

/// Порт-«будильник»: нужен только чтобы разбудить блокирующий `recv()`
/// при выключении обхода. Пакет на него не переинжектируется.
const WAKE_PORT: u16 = 55_555;
/// Диапазон локальных портов для фонового параллельного подбора стратегий
/// без остановки живого Zapret (ниже динамического пула Windows 49152..=65535,
/// чтобы случайные сокеты Discord и браузеров не попадали в исключение).
pub const PROBE_PORT_START: u16 = 39_500;
pub const PROBE_PORT_END: u16 = 39_563;

#[derive(Debug, Clone, Copy)]
pub struct ProfileInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
}

/// Полный набор стратегий Flowseal (`zapret-discord-youtube`) плюс нативные варианты
/// в едином стиле именования. Первыми идут самые стабильные стратегии для РФ.
pub const PROFILES: &[ProfileInfo] = &[
    ProfileInfo {
        id: "native-alt11",
        name: "Alt11",
        hint: "Основная стратегия Flowseal: fake+multisplit 681/664 и голос Discord",
    },
    ProfileInfo {
        id: "native-general",
        name: "General",
        hint: "Базовый general Flowseal: multisplit 681 (google) и 568 (4pda.to)",
    },
    ProfileInfo {
        id: "native-fake-tls-auto",
        name: "Fake1",
        hint: "FAKE TLS AUTO: fake+multidisorder (badseq) + multisplit 681",
    },
    ProfileInfo {
        id: "native-fake-tls-auto-alt",
        name: "Fake2",
        hint: "FAKE TLS AUTO ALT: ts-фейки max.ru + multidisorder",
    },
    ProfileInfo {
        id: "native-fake-tls-auto-alt2",
        name: "Fake3",
        hint: "FAKE TLS AUTO ALT2: hostfakesplit badseq + multisplit 4pda.to",
    },
    ProfileInfo {
        id: "native-fake-tls-auto-alt3",
        name: "Fake4",
        hint: "FAKE TLS AUTO ALT3: ts,md5sig + fake_multisplit + multidisorder",
    },
    ProfileInfo {
        id: "native-simple-fake",
        name: "Fake5",
        hint: "SIMPLE FAKE: лёгкие fake-пакеты google с fooling=ts",
    },
    ProfileInfo {
        id: "native-simple-fake-alt",
        name: "Fake6",
        hint: "SIMPLE FAKE ALT: лёгкие fake-пакеты max.ru с fooling=badseq",
    },
    ProfileInfo {
        id: "native-simple-fake-alt2",
        name: "Fake7",
        hint: "SIMPLE FAKE ALT2: усиленные fake 4pda.to (ts,md5sig, 8 повторов)",
    },
    ProfileInfo {
        id: "native-aggressive",
        name: "Alt12",
        hint: "Alt11 + hostfakesplit для Discord",
    },
    ProfileInfo {
        id: "native-alt13",
        name: "Alt13",
        hint: "fake+multisplit + hostfakesplit (seqovl=664)",
    },
    ProfileInfo {
        id: "native-alt1",
        name: "Alt1",
        hint: "fake + hostfakesplit (ts)",
    },
    ProfileInfo {
        id: "native-alt2",
        name: "Alt2",
        hint: "multisplit seqovl=652",
    },
    ProfileInfo {
        id: "native-alt3",
        name: "Alt3",
        hint: "fake + hostfakesplit с пятью повторами",
    },
    ProfileInfo {
        id: "native-alt4",
        name: "Alt4",
        hint: "fake + multisplit с fooling=badseq",
    },
    ProfileInfo {
        id: "native-alt5",
        name: "Alt5",
        hint: "fake + multidisorder без syndata",
    },
    ProfileInfo {
        id: "native-alt6",
        name: "Alt6",
        hint: "multisplit seqovl=681",
    },
    ProfileInfo {
        id: "native-alt7",
        name: "Alt7",
        hint: "multisplit seqovl=679, позиция 2",
    },
    ProfileInfo {
        id: "native-alt8",
        name: "Alt8",
        hint: "fake с fooling=badseq (ozon.ru)",
    },
    ProfileInfo {
        id: "native-alt9",
        name: "Alt9",
        hint: "hostfakesplit (ozon.ru)",
    },
    ProfileInfo {
        id: "native-alt10",
        name: "Alt10",
        hint: "fake с fooling=ts",
    },
    ProfileInfo {
        id: "native-default",
        name: "Soft",
        hint: "fake+multidisorder (badseq) - мягкий режим без multisplit",
    },
    ProfileInfo {
        id: "native-split",
        name: "Split",
        hint: "дробление ClientHello без фейков - мягче для Cloudflare",
    },
];

pub fn profile(id: &str) -> Option<ProfileInfo> {
    if id == "native-media" {
        return PROFILES.first().copied();
    }
    PROFILES.iter().copied().find(|p| p.id == id)
}

pub fn default_profile_id() -> &'static str {
    PROFILES[0].id
}

/// Запущенный обход. Останавливается флагом, поток завершается сам.
pub struct Handle {
    stop: Arc<AtomicBool>,
    finished: mpsc::Receiver<()>,
    thread: Option<std::thread::JoinHandle<()>>,
    error: Arc<Mutex<Option<String>>>,
    profile: ProfileInfo,
    engine: Arc<sonicdpi_engine::Engine>,
    /// Сырой дескриптор WinDivert: позволяет прервать блокирующий `recv`
    /// даже когда сеть уже недоступна (обычный «будильник» пакетом тогда
    /// просто не отправляется).
    raw: Option<isize>,
}

impl Handle {
    pub fn profile(&self) -> ProfileInfo {
        self.profile
    }

    /// Горячее добавление доменов в уже работающий движок без перезапуска WinDivert.
    pub fn add_domains(&self, domains: &[String]) {
        self.engine.add_sni_domains(domains);
    }

    /// Полная горячая замена списка доменов без остановки WinDivert.
    pub fn update_domains(&self, domains: &[String]) {
        let profile = build_profile(self.profile.id, domains);
        self.engine.update_sni_patterns(profile.targets.sni_patterns);
    }

    /// Горячая замена SNI-исключений без остановки WinDivert.
    pub fn update_excludes(&self, excludes: &[String]) {
        self.engine.update_sni_excludes(normalize_excludes(excludes));
    }

    /// Поток завершился сам (ошибка драйвера, паника).
    pub fn is_finished(&self) -> bool {
        self.thread
            .as_ref()
            .map(|t| t.is_finished())
            .unwrap_or(true)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().clone()
    }

    /// Останавливает обход и ждёт поток. Сначала будим `recv` через
    /// `WinDivertShutdown` - это работает и без сети; пакет-«будильник»
    /// остаётся запасным вариантом для старых драйверов.
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(raw) = self.raw {
            let _ = sonicdpi_platform::shutdown(raw);
        }
        wake();
        if self.finished.recv_timeout(Duration::from_secs(1)).is_err() {
            if let Some(raw) = self.raw {
                let _ = sonicdpi_platform::shutdown(raw);
            }
            wake();
            if self.finished.recv_timeout(Duration::from_millis(500)).is_err() {
                tracing::warn!(
                    "встроенный обход DPI не остановился за 1,5 с - дескриптор останется до выхода"
                );
            }
        }
        if let Some(thread) = self.thread.take() {
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.stop_inner();
        }
    }
}

fn wake() {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        let _ = sock.send_to(&[0u8], ("1.1.1.1", WAKE_PORT));
    }
}

fn sys_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("WinDivert64.sys")))
}

/// Собирает профиль движка: встроенные цели (YouTube/Discord) плюс домены
/// наших сервисов и пользовательские исключения.
fn build_profile(id: &str, domains: &[String]) -> Profile {
    let mut profile = match profile(id).map(|p| p.id).unwrap_or_else(default_profile_id) {
        "native-alt11" => alt11(),
        "native-general" => flowseal_general(),
        "native-fake-tls-auto" => fake_tls_auto(),
        "native-fake-tls-auto-alt" => fake_tls_auto_alt(),
        "native-fake-tls-auto-alt2" => fake_tls_auto_alt2(),
        "native-fake-tls-auto-alt3" => fake_tls_auto_alt3(),
        "native-simple-fake" => simple_fake(),
        "native-simple-fake-alt" => simple_fake_alt(),
        "native-simple-fake-alt2" => simple_fake_alt2(),
        "native-default" => Profile::builtin_youtube_discord(),
        "native-split" => Profile::builtin_multidisorder(),
        "native-aggressive" => alt12(),
        "native-alt1" => alt1(),
        "native-alt2" => alt2(),
        "native-alt3" => alt3(),
        "native-alt4" => alt4(),
        "native-alt5" => alt5(),
        "native-alt6" => alt6(),
        "native-alt7" => alt7(),
        "native-alt8" => alt8(),
        "native-alt9" => alt9(),
        "native-alt10" => alt10(),
        "native-alt13" => alt13(),
        "native-media" => alt11(),
        _ => alt11(),
    };
    const KITTYTUNE_CF_DOMAINS: &[&str] = &[
        "soundcloud.com",
        "w.soundcloud.com",
        "api.soundcloud.com",
        "sndcdn.com",
        "cf-media.sndcdn.com",
        "cf-hls-media.sndcdn.com",
        "cf-hls-opus-media.sndcdn.com",
        "api-v2.soundcloud.com",
        "api-mobile.soundcloud.com",
        "graph.soundcloud.com",
        "soundcloud.cloud",
        "wave.sndcdn.com",
        "playback.sndcdn.com",
        "i1.sndcdn.com",
        "i2.sndcdn.com",
        "i3.sndcdn.com",
        "i4.sndcdn.com",
        "a1.sndcdn.com",
        "lrclib.net",
        "musixmatch.com",
    ];
    for host in KITTYTUNE_CF_DOMAINS {
        if !profile.targets.sni_patterns.iter().any(|(k, _)| k == host) {
            profile
                .targets
                .sni_patterns
                .push(((*host).to_string(), Target::DiscordCloudflare));
        }
    }
    for domain in domains {
        let host = domain
            .trim()
            .trim_start_matches("*.")
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() {
            continue;
        }
        if !profile
            .targets
            .sni_patterns
            .iter()
            .any(|(known, _)| known == &host)
        {
            let target = if host.contains("sndcdn") || host.contains("soundcloud") {
                Target::DiscordCloudflare
            } else {
                Target::YouTube
            };
            profile.targets.sni_patterns.push((host, target));
        }
    }
    // Cloudflare-зеркала TgWsProxy (cfproxy-domains) при включённом Zapret тоже
    // нуждаются в обходе SNI, чтобы TgWsProxy работал без VPN.
    let tg_cf = tg_ws_proxy_plus::routing::Domains::new(
        &tg_ws_proxy_plus::config::Config::default(),
    );
    for domain in tg_cf.list {
        let host = domain.trim().trim_end_matches('.').to_ascii_lowercase();
        if !host.is_empty()
            && !profile
                .targets
                .sni_patterns
                .iter()
                .any(|(known, _)| known == &host)
        {
            profile
                .targets
                .sni_patterns
                .push((host, Target::DiscordCloudflare));
        }
    }
    profile
}

fn tls_targets() -> Vec<Target> {
    vec![
        Target::YouTube,
        Target::DiscordGateway,
        Target::DiscordCloudflare,
    ]
}

/// ALT11 из Flowseal: `fake,multisplit` с seqovl 681 для YouTube/Discord-
/// gateway, 664 (max.ru) для Cloudflare-фронтов, QUIC fake repeats=11 и
/// голос Discord на ACTIVE_DISCORD_UDP. Именно этот набор проверен вручную
/// на живом Zapret 26.11.2026.
fn alt11() -> Profile {
    let mut profile = Profile::builtin_youtube_discord();
    profile.name = "ALT11".into();
    profile.strategies.fake_multidisorder = None;
    profile.strategies.tls_multisplit.clear();
    profile.strategies.host_fake_split.clear();
    profile.strategies.fake_multisplit = vec![
        FakeMultisplitCfg {
            fooling: "ts".into(),
            repeats: 8,
            decoy_host: "www.google.com".into(),
            split_pos: 1,
            seqovl: 681,
            targets: vec![Target::YouTube, Target::DiscordGateway],
        },
        FakeMultisplitCfg {
            fooling: "ts".into(),
            repeats: 8,
            decoy_host: "max.ru".into(),
            split_pos: 1,
            seqovl: 664,
            targets: vec![Target::DiscordCloudflare],
        },
    ];
    profile.strategies.quic_fake_initial = Some(QuicFakeInitialCfg {
        repeats: 11,
        fake_initial_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile.strategies.discord_voice_prime = Some(DiscordVoicePrimeCfg {
        repeats: 6,
        cutoff: 4,
        fake_stun_path: None,
        fake_discord_path: None,
    });
    profile
}

fn alt1() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT1".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile.strategies.host_fake_split = vec![HostFakeSplitCfg {
        fake_host: "www.google.com".into(),
        targets: tls_targets(),
        repeats: 6,
        fooling: "ts".into(),
    }];
    profile
}

fn alt2() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT2".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 2,
        seqovl: 652,
        seqovl_decoy_host: Some("www.google.com".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn alt3() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT3".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts".into(),
        repeats: 5,
        fake_payload_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile.strategies.host_fake_split = vec![HostFakeSplitCfg {
        fake_host: "www.google.com".into(),
        targets: tls_targets(),
        repeats: 5,
        fooling: "ts".into(),
    }];
    profile
}

fn alt4() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT4".into();
    profile.strategies.fake_multisplit = vec![
        FakeMultisplitCfg {
            fooling: "badseq".into(),
            repeats: 6,
            decoy_host: "www.google.com".into(),
            split_pos: 1,
            seqovl: 681,
            targets: vec![Target::YouTube, Target::DiscordGateway],
        },
        FakeMultisplitCfg {
            fooling: "badseq".into(),
            repeats: 6,
            decoy_host: "max.ru".into(),
            split_pos: 1,
            seqovl: 664,
            targets: vec![Target::DiscordCloudflare],
        },
    ];
    profile
}

fn alt5() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT5".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts".into(),
        repeats: 4,
        fake_payload_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile.strategies.tls_multidisorder = Some(TlsMultidisorderCfg { split_pos: 1 });
    profile
}

fn alt6() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT6".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 1,
        seqovl: 681,
        seqovl_decoy_host: Some("www.google.com".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn alt7() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT7".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 2,
        seqovl: 679,
        seqovl_decoy_host: Some("www.google.com".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn alt8() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT8".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "badseq".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "ozon.ru".into(),
    });
    profile
}

fn alt9() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT9".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.host_fake_split = vec![HostFakeSplitCfg {
        fake_host: "ozon.ru".into(),
        targets: tls_targets(),
        repeats: 4,
        fooling: "ts".into(),
    }];
    profile
}

fn alt10() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT10".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile
}

fn alt12() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT12".into();
    profile.strategies.host_fake_split = vec![HostFakeSplitCfg {
        fake_host: "www.google.com".into(),
        targets: vec![Target::DiscordGateway],
        repeats: 5,
        fooling: "ts".into(),
    }];
    profile
}

fn alt13() -> Profile {
    let mut profile = alt11();
    profile.name = "ALT13".into();
    profile.strategies.fake_multisplit[0].repeats = 7;
    profile.strategies.fake_multisplit[1].repeats = 7;
    profile.strategies.host_fake_split = vec![HostFakeSplitCfg {
        fake_host: "max.ru".into(),
        targets: vec![Target::DiscordCloudflare],
        repeats: 5,
        fooling: "ts".into(),
    }];
    profile
}

fn flowseal_general() -> Profile {
    let mut profile = alt11();
    profile.name = "General".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.tls_multisplit = vec![
        TlsMultisplitCfg {
            split_pos: 1,
            seqovl: 681,
            seqovl_decoy_host: Some("www.google.com".into()),
            fake_filler_byte: 0,
            targets: vec![Target::YouTube, Target::DiscordGateway],
        },
        TlsMultisplitCfg {
            split_pos: 1,
            seqovl: 568,
            seqovl_decoy_host: Some("4pda.to".into()),
            fake_filler_byte: 0,
            targets: vec![Target::DiscordCloudflare],
        },
    ];
    profile
}

fn fake_tls_auto() -> Profile {
    let mut profile = alt11();
    profile.name = "FAKE TLS AUTO".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "badseq".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 1,
        seqovl: 681,
        seqovl_decoy_host: Some("www.google.com".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn fake_tls_auto_alt() -> Profile {
    let mut profile = alt11();
    profile.name = "FAKE TLS AUTO ALT".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "max.ru".into(),
    });
    profile.strategies.tls_multidisorder = Some(TlsMultidisorderCfg { split_pos: 2 });
    profile
}

fn fake_tls_auto_alt2() -> Profile {
    let mut profile = alt11();
    profile.name = "FAKE TLS AUTO ALT2".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.host_fake_split = vec![HostFakeSplitCfg {
        fake_host: "www.google.com".into(),
        targets: tls_targets(),
        repeats: 6,
        fooling: "badseq".into(),
    }];
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 1,
        seqovl: 568,
        seqovl_decoy_host: Some("4pda.to".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn fake_tls_auto_alt3() -> Profile {
    let mut profile = alt11();
    profile.name = "FAKE TLS AUTO ALT3".into();
    profile.strategies.fake_multisplit = vec![
        FakeMultisplitCfg {
            fooling: "ts,md5sig".into(),
            repeats: 6,
            decoy_host: "max.ru".into(),
            split_pos: 1,
            seqovl: 664,
            targets: tls_targets(),
        },
    ];
    profile.strategies.tls_multidisorder = Some(TlsMultidisorderCfg { split_pos: 1 });
    profile
}

fn simple_fake() -> Profile {
    let mut profile = alt11();
    profile.name = "SIMPLE FAKE".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "www.google.com".into(),
    });
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 1,
        seqovl: 681,
        seqovl_decoy_host: Some("www.google.com".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn simple_fake_alt() -> Profile {
    let mut profile = alt11();
    profile.name = "SIMPLE FAKE ALT".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "badseq".into(),
        repeats: 6,
        fake_payload_path: None,
        decoy_host: "max.ru".into(),
    });
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 1,
        seqovl: 664,
        seqovl_decoy_host: Some("max.ru".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn simple_fake_alt2() -> Profile {
    let mut profile = alt11();
    profile.name = "SIMPLE FAKE ALT2".into();
    profile.strategies.fake_multisplit.clear();
    profile.strategies.fake_multidisorder = Some(FakeMultidisorderCfg {
        fooling: "ts,md5sig".into(),
        repeats: 8,
        fake_payload_path: None,
        decoy_host: "4pda.to".into(),
    });
    profile.strategies.tls_multisplit = vec![TlsMultisplitCfg {
        split_pos: 1,
        seqovl: 568,
        seqovl_decoy_host: Some("4pda.to".into()),
        fake_filler_byte: 0,
        targets: tls_targets(),
    }];
    profile
}

fn normalize_excludes(excludes: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in excludes {
        let host = raw
            .trim()
            .trim_start_matches("*.")
            .trim_start_matches('.')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() {
            continue;
        }
        if !out.contains(&host) {
            out.push(host);
        }
    }
    out
}

/// Запускает изолированный экземпляр обхода для диапазона локальных портов
/// (параллельный фоновый подбор стратегий без остановки живого Zapret).
pub fn start_isolated_probe_range(
    profile_id: &str,
    domains: &[String],
    port_range: (u16, u16),
    drop_quic: bool,
) -> Result<Handle, String> {
    start_inner(
        profile_id,
        domains,
        &[],
        DpiOptions {
            drop_quic,
            ..DpiOptions::default()
        },
        None,
        Some(port_range),
    )
}

/// Запускает обход. Вызывать из tokio-потока: сама функция не блокирует.
pub fn start(profile_id: &str, domains: &[String], drop_quic: bool) -> Result<Handle, String> {
    start_with_options(
        profile_id,
        domains,
        DpiOptions {
            drop_quic,
            ..DpiOptions::default()
        },
    )
}

/// Запускает обход с настройками ipset, GameFilter и блокировки QUIC.
pub fn start_with_options(
    profile_id: &str,
    domains: &[String],
    opts: DpiOptions,
) -> Result<Handle, String> {
    start_inner(profile_id, domains, &[], opts, None, None)
}

/// Запускает обход с настройками и явным списком SNI-исключений.
pub fn start_with_options_and_excludes(
    profile_id: &str,
    domains: &[String],
    excludes: &[String],
    opts: DpiOptions,
) -> Result<Handle, String> {
    start_inner(profile_id, domains, excludes, opts, None, None)
}

/// Запускает изолированный экземпляр обхода для одного локального порта
/// (параллельный фоновый подбор стратегий без остановки живого Zapret).
pub fn start_isolated_probe(
    profile_id: &str,
    domains: &[String],
    local_port: u16,
    drop_quic: bool,
) -> Result<Handle, String> {
    start_inner(
        profile_id,
        domains,
        &[],
        DpiOptions {
            drop_quic,
            ..DpiOptions::default()
        },
        Some(local_port),
        None,
    )
}

fn start_inner(
    profile_id: &str,
    domains: &[String],
    excludes: &[String],
    opts: DpiOptions,
    probe_local_port: Option<u16>,
    probe_local_port_range: Option<(u16, u16)>,
) -> Result<Handle, String> {
    let Some(sys) = sys_path() else {
        return Err("не удалось определить каталог приложения".into());
    };
    if !sys.exists() {
        return Err(format!(
            "нет {} - встроенный обход не сможет загрузить драйвер",
            sys.display()
        ));
    }

    let info = profile(profile_id)
        .or_else(|| profile(default_profile_id()))
        .expect("профиль по умолчанию");
    let mut built = build_profile(info.id, domains);
    built.targets.sni_excludes = normalize_excludes(excludes);
    let mut ex_set = built.targets.sni_excludes.clone();
    // Не трогаем исключённые домены даже через sni_patterns.
    if !ex_set.is_empty() {
        ex_set.sort();
        ex_set.dedup();
        built.targets.sni_patterns.retain(|(pat, _)| {
            !ex_set.iter().any(|ex| {
                pat == ex
                    || (pat.len() > ex.len()
                        && pat.ends_with(ex.as_str())
                        && pat.as_bytes()[pat.len() - ex.len() - 1] == b'.')
            })
        });
    }
    match opts.ipset_mode {
        IpsetMode::Basic => {}
        IpsetMode::Full => built.targets.add_full_ipset_presets(),
        IpsetMode::All | IpsetMode::Any => {
            built.targets.add_full_ipset_presets();
            built.targets.ipset_all = true;
        }
    }
    let mut raw_engine = sonicdpi_engine::Engine::new(built);
    raw_engine.set_drop_youtube_quic(opts.drop_quic);
    let engine = Arc::new(raw_engine);
    let cfg = if probe_local_port.is_some() || probe_local_port_range.is_some() {
        InterceptorConfig {
            tcp_ports: vec![443, 80, 8080],
            tcp_port_ranges: Vec::new(),
            udp_ports: Vec::new(),
            include_inbound: true,
            drop_quic_udp: false,
            priority: 5,
            exclude_local_port_range: None,
            probe_local_port,
            probe_local_port_range,
        }
    } else {
        let tcp_port_ranges = match opts.game_filter {
            GameFilter::Tcp | GameFilter::Both => vec![PortRange {
                lo: 1024,
                hi: 65_535,
            }],
            GameFilter::Off | GameFilter::Udp => Vec::new(),
        };
        let mut udp_ports = vec![
            PortRange::single(53),
            PortRange::single(443),
            PortRange::single(WAKE_PORT),
            PortRange {
                lo: 19_294,
                hi: 19_344,
            },
            // Узкий диапазон UDP-портов голоса Discord (как в Flowseal + небольшой запас
            // для ICE/RTC): не перехватываем высокий эфемерный пул Windows и порты игр.
            PortRange {
                lo: 50_000,
                hi: 50_200,
            },
        ];
        if matches!(opts.game_filter, GameFilter::Udp | GameFilter::Both) {
            udp_ports.push(PortRange {
                lo: 1024,
                hi: 65_535,
            });
        }
        InterceptorConfig {
            tcp_ports: vec![80, 443, 2053, 2083, 2087, 2096, 8080, 8443],
            tcp_port_ranges,
            udp_ports,
            include_inbound: true,
            drop_quic_udp: false,
            priority: 0,
            exclude_local_port_range: Some((PROBE_PORT_START, PROBE_PORT_END)),
            probe_local_port: None,
            probe_local_port_range: None,
        }
    };

    let mut interceptor = DefaultInterceptor::open(&cfg).map_err(|err| format!("{err:#}"))?;
    let raw = interceptor.raw_handle();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let error = Arc::new(Mutex::new(None));
    let slot = error.clone();
    let engine_run = engine.clone();

    let thread = std::thread::Builder::new()
        .name(if probe_local_port.is_some() {
            "dpi-probe".into()
        } else {
            "dpi-native".into()
        })
        .spawn(move || {
            let checker: Arc<dyn Fn() -> bool + Send + Sync> =
                Arc::new(move || stop_flag.load(Ordering::SeqCst));
            let result = interceptor.run(engine_run, checker);
            let _ = interceptor.close();
            if let Err(err) = result {
                let text = format!("{err:#}");
                tracing::warn!("встроенный обход DPI остановился: {text}");
                *slot.lock() = Some(text);
            }
            let _ = done_tx.send(());
        })
        .map_err(|err| format!("не удалось создать поток обхода: {err}"))?;

    Ok(Handle {
        stop,
        finished: done_rx,
        thread: Some(thread),
        error,
        profile: info,
        engine,
        raw,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_domains_are_added() {
        let profile = build_profile(
            default_profile_id(),
            &[
                "*.Example.COM.".to_string(),
                "1.2.3.4".to_string(),
                "example.com".to_string(),
                String::new(),
            ],
        );
        let ours = profile
            .targets
            .sni_patterns
            .iter()
            .filter(|(host, _)| host == "example.com")
            .count();
        assert_eq!(ours, 1, "домен должен добавиться ровно один раз");
        assert!(profile
            .targets
            .sni_patterns
            .iter()
            .all(|(host, _)| host != "1.2.3.4"));
    }

    #[test]
    fn profiles_are_unique() {
        let mut ids: Vec<&str> = PROFILES.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PROFILES.len());
        assert!(profile("native-split").is_some());
        assert!(profile("net-такого-профиля").is_none());
    }

    /// Каждый профиль из списка должен собираться и содержать хотя бы одну
    /// рабочую TCP-стратегию: пустой профиль выглядит в UI рабочим, но трафик
    /// не трогает - именно так «профиль есть, а обхода нет».
    #[test]
    fn every_profile_builds_a_real_strategy() {
        for info in PROFILES {
            let p = build_profile(info.id, &[]);
            let s = &p.strategies;
            let has_tcp = s.tcp_mss_clamp.is_some()
                || !s.tls_multisplit.is_empty()
                || s.tls_multidisorder.is_some()
                || s.fake_multidisorder.is_some()
                || !s.fake_multisplit.is_empty()
                || !s.host_fake_split.is_empty();
            assert!(has_tcp, "профиль {} не содержит TCP-стратегии", info.id);
            assert!(
                s.discord_voice_prime.is_some(),
                "профиль {} не обходит голос Discord",
                info.id
            );
        }
    }

    /// ALT11 повторяет живой `general (ALT11).bat`: seqovl 681 для
    /// YouTube/Discord-gateway, 664 для Cloudflare-фронтов, повтор 8 и голос
    /// Discord на ACTIVE_DISCORD_UDP с повтором 6.
    #[test]
    fn alt11_matches_live_zapret_recipe() {
        let p = build_profile("native-alt11", &[]);
        let split = &p.strategies.fake_multisplit;
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].seqovl, 681);
        assert_eq!(split[0].repeats, 8);
        assert_eq!(split[0].fooling, "ts");
        assert_eq!(split[1].seqovl, 664);
        assert_eq!(split[1].repeats, 8);
        assert_eq!(split[1].decoy_host, "max.ru");
        let voice = p.strategies.discord_voice_prime.expect("голос Discord");
        assert_eq!(voice.repeats, 6);
        assert!(p.strategies.quic_fake_initial.is_some(), "QUIC fake");
        assert_eq!(default_profile_id(), "native-alt11");
    }

    /// Главная проверка починки «интернет не возвращается после Zapret»:
    /// `recv()` должен прерываться через `WinDivertShutdown`, а не ждать
    /// пакет-будильник, который при упавшей сети никуда не уходит.
    #[test]
    #[ignore = "диагностика: нужны права администратора и драйвер WinDivert"]
    fn stop_interrupts_blocked_recv() {
        if !crate::platform::winapi::is_admin() {
            eprintln!("нет прав администратора - пропуск");
            return;
        }
        let handle = match start("native-default", &[], false) {
            Ok(handle) => handle,
            Err(err) => {
                eprintln!("не удалось запустить обход: {err} - пропуск");
                return;
            }
        };
        std::thread::sleep(Duration::from_millis(400));
        let began = std::time::Instant::now();
        handle.stop();
        let elapsed = began.elapsed();
        eprintln!("остановка заняла {elapsed:?}");
        assert!(
            elapsed < Duration::from_secs(4),
            "остановка зависла: {elapsed:?}"
        );
    }
}
