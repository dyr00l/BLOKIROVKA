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

/// Порядок важен: Auto перебирает профили сверху вниз.
pub const PROFILES: &[ProfileInfo] = &[
    ProfileInfo {
        id: "native-default",
        name: "Основная",
        hint: "fake + multidisorder, подходит большинству провайдеров",
    },
    ProfileInfo {
        id: "native-split",
        name: "Мультисплит",
        hint: "дробление ClientHello, мягче для Cloudflare",
    },
    ProfileInfo {
        id: "native-aggressive",
        name: "Агрессивная",
        hint: "добавляет серию фейков для Discord — если обычная не берёт",
    },
    ProfileInfo {
        id: "native-alt1",
        name: "Alt 1",
        hint: "перекрытие последовательности (seqovl) — как alt 1 в Zapret",
    },
    ProfileInfo {
        id: "native-alt2",
        name: "Alt 2",
        hint: "подмена хоста с раздроблением — как alt 2 в Zapret",
    },
    ProfileInfo {
        id: "native-media",
        name: "YouTube + Discord",
        hint: "набор под медиа и голосовые сервисы",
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
        "native-default" => Profile::builtin_youtube_discord(),
        "native-split" => Profile::builtin_multidisorder(),
        "native-aggressive" => Profile::builtin_aggressive(),
        "native-alt1" => Profile::builtin_alt_seqovl(),
        "native-alt2" => Profile::builtin_alt_hostfakesplit(),
        "native-media" => Profile::builtin_youtube_discord(),
        _ => Profile::builtin_youtube_discord(),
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
