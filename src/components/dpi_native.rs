//! Встроенный обход DPI (Zapret) — без отдельного `winws.exe`.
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

/// Порт-«будильник»: нужен только чтобы разбудить блокирующий `recv()`
/// при выключении обхода. Пакет на него не переинжектируется.
const WAKE_PORT: u16 = 55_555;

#[derive(Debug, Clone, Copy)]
pub struct ProfileInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
}

/// Порядок важен: Auto перебирает профили сверху вниз. Первым идёт ALT11 —
/// именно он проверен на живом Zapret (fake+multisplit 681/664 + голос
/// Discord). Остальные ALT перенесены из `general (ALTn).bat`, чтобы Auto
/// мог перебрать их без ручного выбора.
pub const PROFILES: &[ProfileInfo] = &[
    ProfileInfo {
        id: "native-alt11",
        name: "ALT11 (основная)",
        hint: "fake+multisplit 681/664 и голос Discord — как ALT11 в Zapret",
    },
    ProfileInfo {
        id: "native-default",
        name: "Мягкая",
        hint: "fake+multidisorder (badseq) — если ALT11 режется провайдером",
    },
    ProfileInfo {
        id: "native-split",
        name: "Мультисплит",
        hint: "дробление ClientHello без фейков — мягче для Cloudflare",
    },
    ProfileInfo {
        id: "native-aggressive",
        name: "Alt 12 (агрессия)",
        hint: "ALT11 + hostfakesplit для Discord — как ALT12",
    },
    ProfileInfo {
        id: "native-alt1",
        name: "Alt 1",
        hint: "fake + hostfakesplit — как alt 1 в Zapret",
    },
    ProfileInfo {
        id: "native-alt2",
        name: "Alt 2",
        hint: "multisplit seqovl=652 — как alt 2 в Zapret",
    },
    ProfileInfo {
        id: "native-alt3",
        name: "Alt 3",
        hint: "fake + hostfakesplit с пятью повторами",
    },
    ProfileInfo {
        id: "native-alt4",
        name: "Alt 4",
        hint: "fake + multisplit с fooling=badseq",
    },
    ProfileInfo {
        id: "native-alt5",
        name: "Alt 5",
        hint: "fake + multidisorder (без syndata)",
    },
    ProfileInfo {
        id: "native-alt6",
        name: "Alt 6",
        hint: "multisplit seqovl=681",
    },
    ProfileInfo {
        id: "native-alt7",
        name: "Alt 7",
        hint: "multisplit seqovl=679, позиция 2",
    },
    ProfileInfo {
        id: "native-alt8",
        name: "Alt 8",
        hint: "fake с fooling=badseq",
    },
    ProfileInfo {
        id: "native-alt9",
        name: "Alt 9",
        hint: "hostfakesplit — как alt 9 в Zapret",
    },
    ProfileInfo {
        id: "native-alt10",
        name: "Alt 10",
        hint: "fake с fooling=ts",
    },
    ProfileInfo {
        id: "native-alt13",
        name: "Alt 13",
        hint: "fake+multisplit + hostfakesplit (seqovl=664)",
    },
    ProfileInfo {
        id: "native-media",
        name: "YouTube + Discord",
        hint: "то же, что ALT11 — для медиа и голосовых сервисов",
    },
];

pub fn profile(id: &str) -> Option<ProfileInfo> {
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
    /// Сырой дескриптор WinDivert: позволяет прервать блокирующий `recv`
    /// даже когда сеть уже недоступна (обычный «будильник» пакетом тогда
    /// просто не отправляется).
    raw: Option<isize>,
}

impl Handle {
    pub fn profile(&self) -> ProfileInfo {
        self.profile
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
    /// `WinDivertShutdown` — это работает и без сети; пакет-«будильник»
    /// остаётся запасным вариантом для старых драйверов.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(raw) = self.raw {
            let _ = sonicdpi_platform::shutdown(raw);
        }
        wake();
        if self.finished.recv_timeout(Duration::from_secs(3)).is_err() {
            // Драйвер не ответил на первый shutdown — повторяем и ждём ещё.
            if let Some(raw) = self.raw {
                let _ = sonicdpi_platform::shutdown(raw);
            }
            wake();
            if self.finished.recv_timeout(Duration::from_secs(2)).is_err() {
                tracing::warn!(
                    "встроенный обход DPI не остановился за 5 с — дескриптор останется до выхода"
                );
            }
        }
        if let Some(thread) = self.thread.take() {
            if thread.is_finished() {
                let _ = thread.join();
            }
            // Поток всё ещё жив: не блокируем движок. `WinDivertShutdown` уже
            // вызван, поэтому `recv` вернётся с ошибкой и цикл завершится.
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
            // Все наши домены обрабатываем как обычный TLS-целевой поток.
            profile.targets.sni_patterns.push((host, Target::YouTube));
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

/// Запускает обход. Вызывать из tokio-потока: сама функция не блокирует.
pub fn start(profile_id: &str, domains: &[String]) -> Result<Handle, String> {
    let Some(sys) = sys_path() else {
        return Err("не удалось определить каталог приложения".into());
    };
    if !sys.exists() {
        return Err(format!(
            "нет {} — встроенный обход не сможет загрузить драйвер",
            sys.display()
        ));
    }

    let info = profile(profile_id)
        .or_else(|| profile(default_profile_id()))
        .expect("профиль по умолчанию");
    let engine = Arc::new(sonicdpi_engine::Engine::new(build_profile(
        info.id, domains,
    )));
    let cfg = InterceptorConfig {
        tcp_ports: vec![80, 443, 2053, 2083, 2087, 2096, 8443],
        udp_ports: vec![
            PortRange::single(443),
            PortRange::single(WAKE_PORT),
            PortRange {
                lo: 19_294,
                hi: 19_344,
            },
            PortRange {
                lo: 50_000,
                hi: 50_100,
            },
        ],
        include_inbound: true,
    };

    let mut interceptor = DefaultInterceptor::open(&cfg).map_err(|err| format!("{err:#}"))?;
    let raw = interceptor.raw_handle();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let error = Arc::new(Mutex::new(None));
    let slot = error.clone();

    let thread = std::thread::Builder::new()
        .name("dpi-native".into())
        .spawn(move || {
            let checker: Arc<dyn Fn() -> bool + Send + Sync> =
                Arc::new(move || stop_flag.load(Ordering::SeqCst));
            let result = interceptor.run(engine, checker);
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
    /// не трогает — именно так «профиль есть, а обхода нет».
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
            eprintln!("нет прав администратора — пропуск");
            return;
        }
        let handle = match start("native-default", &[]) {
            Ok(handle) => handle,
            Err(err) => {
                eprintln!("не удалось запустить обход: {err} — пропуск");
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
