//! Фоновый подбор лучшего VPN-сервера и профиля обхода Zapret.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::components::{dpi_native, process, singbox, vpn_native};
use crate::core::config::GameFilter;
use crate::core::probe::{ProbePath, Prober};
use crate::platform::job::JobObject;

use super::{BenchShared, CREATE_NO_WINDOW, PROBE_USER_AGENT, ProbeTarget, PROBE_TARGETS};

/// Даже при отмене задачи удаляем конфиг с параметрами сервера.
struct BenchConfig(PathBuf);

impl Drop for BenchConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn bench_ports() -> std::io::Result<[u16; 3]> {
    // Удерживаем все три порта до конца выбора, иначе Windows может выдать один дважды.
    let bind = || std::net::TcpListener::bind("127.0.0.1:0");
    let sockets = [bind()?, bind()?, bind()?];
    Ok([sockets[0].local_addr()?.port(), sockets[1].local_addr()?.port(), sockets[2].local_addr()?.port()])
}

fn score_services(
    services: &[crate::core::targets::Service],
    results: &[crate::core::probe::ProbeResult],
) -> (usize, Vec<&'static str>) {
    let mut passed = 0;
    let mut missed = Vec::new();
    let mut useful = false;
    for svc in services {
        // Учитываем сервис один раз. Открытый порт и один Google не доказывают
        // доступность целевых сайтов через сервер.
        if results.iter().any(|r| r.service_id == svc.id && r.ok && r.status.is_some()) {
            passed += 1;
            useful |= svc.id != "google";
        } else {
            missed.push(svc.id);
        }
    }
    (if useful { passed } else { 0 }, missed)
}

/// Подбор лучшего VPN-сервера: параллельный TCP-предфильтр, затем пакетная проверка
/// контрольных сайтов через изолированный локальный SOCKS5-прокси (без TUN).
pub(super) async fn run_vpn_benchmark(
    shared: Arc<Mutex<BenchShared>>,
    candidates: Vec<(String, String, String, u16, serde_json::Value, Option<u64>)>,
    singbox_exe: Option<PathBuf>,
    runtime_dir: PathBuf,
    notify: Option<egui::Context>,
) {
    let total = candidates.len();
    let test_services: Arc<Vec<crate::core::targets::Service>> = Arc::new(
        crate::core::targets::services()
            .into_iter()
            .filter(|s| matches!(s.id, "chatgpt" | "gemini" | "spotify" | "google"
                | "youtube" | "discord" | "telegram"))
            .collect(),
    );
    let target_count = test_services.len().max(1);

    // 1. Быстрый параллельный TCP-предфильтр всех серверов (~1.5 с на весь список).
    let tcp_sem = Arc::new(tokio::sync::Semaphore::new(24));
    let mut tcp_set = tokio::task::JoinSet::new();
    for (idx, item) in candidates.into_iter().enumerate() {
        let sem = tcp_sem.clone();
        tcp_set.spawn(async move {
            let _permit = sem.acquire_owned().await;
            let start = Instant::now();
            // Для QUIC отсутствие TCP на том же порту нормально.
            let udp = matches!(item.4["type"].as_str(), Some("hysteria" | "hysteria2" | "tuic" | "wireguard"));
            let ok = udp || tokio::time::timeout(
                Duration::from_millis(1500),
                tokio::net::TcpStream::connect((item.2.as_str(), item.3)),
            )
            .await
            .is_ok_and(|r| r.is_ok());
            let rtt = start.elapsed().as_millis() as u64;
            (idx, item, ok, rtt)
        });
    }

    let mut reachable = Vec::new();
    let mut done_count = 0usize;
    while let Some(res) = tcp_set.join_next().await {
        if shared.lock().cancelled {
            tcp_set.abort_all();
            break;
        }
        if let Ok((idx, item, ok, rtt)) = res {
            if ok {
                reachable.push((idx, item, rtt));
            } else {
                done_count += 1;
                let mut s = shared.lock();
                s.notes.insert(item.0.clone(), "таймаут TCP".into());
                s.view.done = done_count.min(total);
            }
        }
    }
    reachable.sort_by_key(|(idx, _, rtt)| (*idx, *rtt));

    if let Some(ctx) = &notify {
        ctx.request_repaint();
    }

    // 2. Параллельная проверка до 3 прокси одновременно (на отдельных эфемерных портах).
    let proxy_sem = Arc::new(tokio::sync::Semaphore::new(3));
    let mut proxy_set = tokio::task::JoinSet::new();
    for (_, (id, name, _host, _port, outbound, _known_ping), tcp_rtt) in reachable {
        if shared.lock().cancelled {
            break;
        }
        let sem = proxy_sem.clone();
        let shared_c = shared.clone();
        let singbox_c = singbox_exe.clone();
        let runtime_c = runtime_dir.clone();
        let services_c = test_services.clone();
        let notify_c = notify.clone();

        proxy_set.spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return None;
            };
            if shared_c.lock().cancelled {
                return None;
            }
            {
                let mut s = shared_c.lock();
                s.view.current = Some(name.clone());
                s.view.message = format!("проверяю {name}");
            }
            if let Some(ctx) = &notify_c {
                ctx.request_repaint();
            }

            let run_id = uuid::Uuid::new_v4();
            let temp_cfg = BenchConfig(runtime_c.join(format!("singbox-bench-{run_id}.json")));
            let mut native_proxy: Option<vpn_native::Proxy> = None;
            let mut sb_child: Option<process::ChildProc> = None;
            let mut sb_job: Option<crate::platform::job::JobObject> = None;

            let (outbound, _xray_child, _xray_job) = if crate::components::xhttp::is_xhttp(&outbound) {
                let job = JobObject::new(&format!("Blokirovka.XhttpBench.{run_id}")).ok()?;
                let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
                let (child, proxy, _) = crate::components::xhttp::start(&outbound, &runtime_c, Some(&job), &tx).await.ok()?;
                (proxy, Some(child), Some(job))
            } else {
                (outbound, None, None)
            };
            let proxy_port: Option<u16> = if vpn_native::protocol_of(&outbound).is_some() {
                vpn_native::start_on(outbound.clone(), &[0])
                    .await
                    .ok()
                    .map(|p| {
                        let port = p.port();
                        native_proxy = Some(p);
                        port
                    })
            } else if let Some(exe) = &singbox_c {
                if let Ok([local_port, direct_port, proxy_port]) = bench_ports() {
                    let _ = std::fs::create_dir_all(&runtime_c);
                    let params = singbox::ConfigParams {
                        outbound: Some(outbound.clone()),
                        tunnel: false,
                        full_tunnel: false,
                        route_local_proxy: true,
                        split_domains: Vec::new(),
                        split_ips: Vec::new(),
                        split_processes: Vec::new(),
                        bypass_processes: Vec::new(),
                        local_port,
                        direct_port,
                        proxy_port,
                        warp_proxy_port: None,
                    };
                    let cfg = singbox::build_config(&params);
                    let job = JobObject::new(&format!("Blokirovka.VpnBench.{run_id}")).ok()?;
                    singbox::write_config(&temp_cfg.0, &cfg).ok()?;
                    let spec = process::SpawnSpec::new("vpn-bench", exe.clone(), runtime_c.clone())
                        .args(["run", "-c"]).arg(temp_cfg.0.to_string_lossy());
                    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
                    if let Ok(mut child) = process::spawn(spec, Some(&job), &tx) {
                        let mut ready = false;
                        let deadline = Instant::now() + Duration::from_secs(4);
                        while Instant::now() < deadline && child.is_running() && !shared_c.lock().cancelled {
                            if tokio::time::timeout(Duration::from_millis(100),
                                tokio::net::TcpStream::connect(("127.0.0.1", proxy_port))
                            ).await.is_ok_and(|r| r.is_ok()) {
                                ready = true;
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                        sb_job = Some(job);
                        sb_child = Some(child);
                        ready.then_some(proxy_port)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            let outcome = if let Some(port) = proxy_port {
                let prober = Prober::new(0, port);
                let results = prober.probe_many(&services_c, ProbePath::Proxy).await;
                let (passed, missed) = score_services(&services_c, &results);
                if passed > 0 {
                    let mut times: Vec<_> = results.iter()
                        .filter(|r| r.ok && r.status.is_some()).map(|r| r.latency_ms).collect();
                    times.sort_unstable();
                    let median_ms = times[times.len() / 2].max(1);
                    let note = if missed.is_empty() {
                        format!("{passed}/{target_count} · {median_ms} мс")
                    } else {
                        format!("{passed}/{target_count} · без {}", missed.join(", "))
                    };
                    Some((id, passed, median_ms, note))
                } else {
                    Some((id, 0, tcp_rtt, "не открыл сайты".to_string()))
                }
            } else {
                Some((id, 0, tcp_rtt, "прокси не стартовал".to_string()))
            };

            drop(native_proxy);
            if let Some(mut child) = sb_child.take() {
                child.stop().await;
            }
            drop(sb_job);
            drop(temp_cfg);
            outcome
        });
    }

    let mut ranked: Vec<(String, usize, u64)> = Vec::new();
    while let Some(res) = proxy_set.join_next().await {
        if shared.lock().cancelled {
            proxy_set.shutdown().await;
            break;
        }
        done_count += 1;
        if let Ok(Some((id, passed, median_ms, note))) = res {
            let mut s = shared.lock();
            // Слабый узел остаётся в списке для ручного выбора. В резерв
            // отправляем только узлы, открывшие большинство сервисов.
            let usable = passed > target_count / 2;
            let note = if passed > 0 && !usable {
                format!("частично · {note}")
            } else {
                note
            };
            s.notes.insert(id.clone(), note);
            s.view.done = done_count.min(total);
            if usable {
                ranked.push((id, passed, median_ms));
                ranked.sort_by_key(|(_, p, ms)| (std::cmp::Reverse(*p), *ms));
                let best_now = ranked.first().map(|(bid, _, _)| bid.clone());
                let working_now: Vec<String> = ranked.iter().map(|(wid, _, _)| wid.clone()).collect();
                s.view.best = best_now;
                s.view.working = Some(working_now);
            }
        } else {
            shared.lock().view.done = done_count.min(total);
        }
        if let Some(ctx) = &notify {
            ctx.request_repaint();
        }
    }

    ranked.sort_by_key(|(_, p, ms)| (std::cmp::Reverse(*p), *ms));
    let best_id = ranked.first().map(|(id, _, _)| id.clone());
    let working_ids: Vec<String> = ranked.into_iter().map(|(id, _, _)| id).collect();
    {
        let mut s = shared.lock();
        let was_cancelled = s.cancelled;
        s.generation += 1;
        s.view.running = false;
        if !was_cancelled {
            s.view.done = total;
        }
        s.view.current = None;
        s.view.best = best_id.clone();
        s.view.working = Some(working_ids.clone());
        s.view.message = if was_cancelled {
            "отменено".into()
        } else if best_id.is_some() {
            format!("найдено рабочих: {}", working_ids.len())
        } else {
            "рабочих серверов не найдено".into()
        };
    }
    if let Some(ctx) = &notify {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{config, targets};

    #[test]
    fn distinct_ports_and_cancel_cleanup() {
        let [a, b, c] = bench_ports().unwrap();
        assert!(a != b && b != c && a != c);
        let path = std::env::temp_dir().join(format!("bench-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, "{}").unwrap();
        drop(BenchConfig(path.clone()));
        assert!(!path.exists());
    }

    #[test]
    fn benchmark_counts_services_once_and_requires_useful_http() {
        let services = [targets::by_id("google").unwrap(), targets::by_id("youtube").unwrap()];
        let mut results = vec![crate::core::probe::ProbeResult {
            service_id: "google".into(), service_title: "Google".into(), target: "черновик".into(),
            path: ProbePath::Proxy, ok: true, status: Some(204), error: None,
            geo_blocked: false, latency_ms: 10, at: String::new(),
        }];
        assert_eq!(score_services(&services, &results), (0, vec!["youtube"]));
        let mut youtube = results[0].clone();
        youtube.service_id = "youtube".into();
        results.extend([youtube.clone(), youtube]);
        assert_eq!(score_services(&services, &results), (2, vec![]));
    }

    #[tokio::test]
    #[ignore = "живая проверка системного маршрута, нужны сеть и curl"]
    async fn live_system_paths() {
        let services: Vec<_> = targets::critical().into_iter()
            .filter(|s| matches!(s.id, "youtube" | "discord" | "telegram"))
            .collect();
        let prober = Prober::new(0, 0);
        let results = prober.probe_many(&services, ProbePath::System).await;
        for r in &results {
            println!("{} · {} · {:?} · {}", r.service_id, r.target, r.status, r.ok);
        }
        let (code, _, _) = curl_probe("https://www.youtube.com/generate_204", 4, None).await.unwrap();
        println!("Проверка Zapret · HTTP {code}");
        assert_eq!(code, 204);
        assert_eq!(score_services(&services, &results).0, services.len());
    }

    #[tokio::test]
    #[ignore = "живая проверка сохранённых узлов без изменения настроек и TUN"]
    async fn live_vpn_benchmark() {
        let paths = config::Paths::discover();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        let cfg: config::AppConfig = toml::from_str(text.trim_start_matches('\u{feff}'))
            .ok().expect("не удалось прочитать настройки");
        let exe = singbox::resolve(cfg.components.singbox_path.as_deref(), &paths.singbox_dir())
            .expect("нет sing-box").exe;
        let candidates: Vec<_> = cfg.servers.iter()
            .filter(|s| super::super::server_enabled(&cfg, s))
            .filter_map(|s| crate::components::subscription::parse_link(&s.raw_link).ok())
            .filter(|p| !p.is_placeholder())
            .enumerate()
            .map(|(i, p)| (i.to_string(), "тест".to_string(), p.host, p.port, p.outbound, None))
            .collect();
        let dir = paths.runtime.join(format!("live-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let shared = Arc::new(Mutex::new(BenchShared::default()));
        run_vpn_benchmark(shared.clone(), candidates, Some(exe), dir.clone(), None).await;
        std::fs::remove_dir(&dir).expect("остались временные файлы");
        let s = shared.lock();
        for (i, note) in &s.notes {
            println!("Узел {i} · {note}");
        }
        assert!(s.view.best.is_some(), "подходящих узлов не найдено");
    }
}

/// `39500..=39563`, чтобы изолированный подбор не трогал живой интернет.
pub(super) async fn curl_probe(
    url: &str,
    budget: u64,
    port_range: Option<(u16, u16)>,
) -> Result<(u16, f64, f64), String> {
    let started = Instant::now();
    let first = curl_attempt(url, budget, port_range, false).await?;
    let left = Duration::from_secs(budget).saturating_sub(started.elapsed()).as_secs();
    if first.0 != 0 || left == 0 {
        return Ok(first);
    }
    // При сбросе TLS по IPv6 перепроверяем профиль по IPv4. Ответ HTTP
    // (включая 403) уже является результатом, его не подменяем повтором.
    let (code, size, _) = curl_attempt(url, left, port_range, true).await?;
    Ok((code, size, started.elapsed().as_secs_f64()))
}

async fn curl_attempt(
    url: &str,
    budget: u64,
    port_range: Option<(u16, u16)>,
    ipv4: bool,
) -> Result<(u16, f64, f64), String> {
    let exe = std::env::var_os("SystemRoot")
        .map(|root| {
            std::path::PathBuf::from(root)
                .join("System32")
                .join("curl.exe")
        })
        .filter(|path| path.exists())
        .unwrap_or_else(|| std::path::PathBuf::from("curl.exe"));
    let mut cmd = tokio::process::Command::new(&exe);
    if ipv4 {
        cmd.arg("-4");
    }
    cmd.args([
        "-s",
        "-S",
        "-I",
        "--http1.1",
        "--noproxy",
        "*",
        "-o",
        "NUL",
        "-w",
        "%{http_code};%{size_download};%{time_total}",
        "--connect-timeout",
        "2",
        "-A",
        PROBE_USER_AGENT,
    ]);
    // Привязка к диапазону локальных портов нужна ТОЛЬКО изолированному
    // подбору встроенного движка (пробы обходят живой фильтр). Для настоящего
    // winws она вредна: порты сидят в TIME_WAIT и curl мгновенно падает -
    // профиль получал 4/12 вместо честных 12/12.
    if let Some((lo, hi)) = port_range {
        cmd.arg("--local-port").arg(format!("{lo}-{hi}"));
    }
    cmd.arg("--max-time")
        .arg(budget.to_string())
    .arg(url)
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .creation_flags(CREATE_NO_WINDOW)
    .kill_on_drop(true);
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Err(format!("curl не запустился: {e}")),
    };
    let job = crate::platform::job::JobObject::new("Blokirovka.CurlProbe").ok();
    if let (Some(job), Some(raw)) = (&job, child.raw_handle()) {
        let _ = job.assign_raw(raw as *mut std::ffi::c_void);
    }
    let waited = tokio::time::timeout(
        Duration::from_secs(budget + 3),
        child.wait_with_output(),
    )
    .await;
    drop(job);
    let output = match waited {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => return Err(format!("curl: {e}")),
        Err(_) => return Err("таймаут".into()),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split(';');
    let code: u16 = parts
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let size: f64 = parts
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0.0);
    let time: f64 = parts
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0.0);
    Ok((code, size, time))
}

/// Проверяет одну цель: (прошла, деталь для журнала).
async fn check_probe_target(
    target: &ProbeTarget,
    idx: usize,
    use_ports: bool,
) -> (bool, String) {
    // Для встроенного движка пробы ходят с выделенных портов, мимо живого
    // фильтра; для Flowseal - с обычных.
    let port_range = use_ports.then(|| {
        let base = dpi_native::PROBE_PORT_START + (idx as u16) * 5;
        (base, (base + 4).min(dpi_native::PROBE_PORT_END))
    });
    match curl_probe(target.url, target.budget, port_range).await {
        Ok((code, size, time)) => {
            let code_ok = if target.want.is_empty() {
                (200..500).contains(&code)
            } else {
                target.want.contains(&code)
            };
            let ok = code_ok && size >= target.min_bytes;
            let detail = if code == 0 {
                format!("нет ответа за {} с", target.budget)
            } else if size >= 1024.0 {
                format!("HTTP {code} · {:.0} КБ · {time:.1} с", size / 1024.0)
            } else {
                format!("HTTP {code} · {size:.0} Б · {time:.1} с")
            };
            (ok, detail)
        }
        Err(e) => (false, e),
    }
}

enum BenchGuard {
    Builtin(Option<dpi_native::Handle>),
    Flowseal(Option<tokio::process::Child>, Option<JobObject>),
}

impl BenchGuard {
    async fn stop(mut self) {
        match &mut self {
            Self::Builtin(slot) => {
                if let Some(h) = slot.take() {
                    let _ = tokio::task::spawn_blocking(move || h.stop()).await;
                }
            }
            Self::Flowseal(slot, job) => {
                if let Some(mut child) = slot.take() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
                drop(job.take());
            }
        }
    }
}

impl Drop for BenchGuard {
    fn drop(&mut self) {
        match self {
            Self::Builtin(slot) => {
                if let Some(h) = slot.take() {
                    h.stop();
                }
            }
            Self::Flowseal(slot, job) => {
                if let Some(mut child) = slot.take() {
                    let _ = child.start_kill();
                }
                drop(job.take());
            }
        }
    }
}

/// Запускает движок обхода для проверки профиля: Flowseal (winws) или встроенный.
async fn start_bench_engine(
    flowseal_pack: Option<&std::path::Path>,
    profile_id: &str,
    domains: &[String],
    probe_range: (u16, u16),
    drop_quic: bool,
    game_filter: GameFilter,
    youtube_ws: &str,
) -> Result<(bool, BenchGuard), String> {
    if let Some(pack) = flowseal_pack {
        let bat = pack.join(format!("{profile_id}.bat"));
        let args = crate::components::flowseal::parse_args_for(
            &bat,
            game_filter,
            youtube_ws,
            drop_quic,
        )?;
        let winws = crate::components::flowseal::winws_exe(pack);
        let child = tokio::process::Command::new(&winws)
            .args(&args)
            .current_dir(pack.join("bin"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("не удалось запустить winws.exe: {e}"))?;
        let job = crate::platform::job::JobObject::new("Blokirovka.BenchWinws").ok();
        if let (Some(job), Some(raw)) = (&job, child.raw_handle()) {
            let _ = job.assign_raw(raw as *mut std::ffi::c_void);
        }
        Ok((true, BenchGuard::Flowseal(Some(child), job)))
    } else {
        let handle = dpi_native::start_isolated_probe_range(
            profile_id,
            domains,
            probe_range,
            drop_quic,
        )?;
        Ok((true, BenchGuard::Builtin(Some(handle))))
    }
}

pub(super) async fn run_benchmark(
    shared: Arc<Mutex<BenchShared>>,
    profiles: Vec<(String, String)>,
    flowseal_pack: Option<PathBuf>,
    domains: Vec<String>,
    current_id: String,
    drop_quic: bool,
    game_filter: GameFilter,
    youtube_ws: String,
    notify_ui: Option<egui::Context>,
) {
    let total = profiles.len();

    /// Результат профиля: приоритет у тех, где работают и Discord, и YouTube.
    struct Candidate {
        id: String,
        name: String,
        ok: usize,
        blocked_ok: usize,
        discord_ok: bool,
        youtube_ok: bool,
        err: usize,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    // Все 12 целей «блокированные»: идеальный профиль - 12 OK, как у тестера.
    let blocked_total = PROBE_TARGETS.len();
    let probe_range = (dpi_native::PROBE_PORT_START, dpi_native::PROBE_PORT_END);

    for (idx, (profile_id, profile_name)) in profiles.iter().enumerate() {
        if !shared.lock().view.running || shared.lock().cancelled {
            break;
        }
        let name: String = profile_name.clone();
        {
            let mut s = shared.lock();
            // Прогресс идёт по одному: 1/23, 2/23, 3/23.
            s.view.done = idx;
            s.view.current = Some(name.clone());
            s.view.message = format!("проверяю {}: {}/{}", name, idx + 1, total);
        }
        if let Some(ctx) = &notify_ui {
            ctx.request_repaint();
        }

        let guard = match start_bench_engine(
            flowseal_pack.as_deref(),
            profile_id,
            &domains,
            probe_range,
            drop_quic,
            game_filter,
            &youtube_ws,
        )
        .await
        {
            Ok((_, g)) => g,
            Err(err) => {
                tracing::warn!(target: "engine", "zapret: подбор {}: не запустился - {err}", profile_name);
                continue;
            }
        };
        let name: &str = profile_name;
        // Движку нужно время поднять фильтр.
        tokio::time::sleep(Duration::from_millis(250)).await;
        if shared.lock().cancelled || !shared.lock().view.running {
            guard.stop().await;
            break;
        }

        // Цели параллельно; для встроенного движка - по выделенным портам
        // 39500..=39559 (мимо живого фильтра), опрос отмены каждые 150 мс.
        let use_ports = flowseal_pack.is_none();
        let checks_fut = futures_util::future::join_all(
            PROBE_TARGETS
                .iter()
                .enumerate()
                .map(|(i, target)| check_probe_target(target, i, use_ports)),
        );
        tokio::pin!(checks_fut);
        let checks = loop {
            tokio::select! {
                res = &mut checks_fut => break Some(res),
                _ = tokio::time::sleep(Duration::from_millis(150)) => {
                    if shared.lock().cancelled || !shared.lock().view.running {
                        break None;
                    }
                }
            }
        };
        guard.stop().await;
        let Some(checks) = checks else {
            break;
        };

        let mut parts: Vec<String> = Vec::with_capacity(PROBE_TARGETS.len());
        let mut ok_count = 0usize;
        let mut blocked_ok = 0usize;
        let mut err_count = 0usize;
        let mut discord_ok = true;
        let mut youtube_ok = true;
        // Какие ключевые цели не прошли - в обычный журнал: без этого причина
        // отсева профиля видна только на уровне debug.
        let mut failed: Vec<&str> = Vec::new();
        for (target, (ok, detail)) in PROBE_TARGETS.iter().zip(checks) {
            parts.push(format!("{} {detail}", target.label));
            if ok {
                ok_count += 1;
                blocked_ok += 1;
            } else {
                err_count += 1;
                failed.push(target.label);
                if matches!(target.label, "дискорд" | "шлюз" | "CDN дискорда") {
                    discord_ok = false;
                }
                if matches!(target.label, "ютуб" | "обложки" | "видео-редирект") {
                    youtube_ok = false;
                }
            }
        }
        // Сохраняем идеально работающие профили на лету, в том числе на случай отмены.
        if blocked_ok == blocked_total && blocked_total > 0 {
            let mut s = shared.lock();
            s.view.done = idx + 1;
            s.view
                .working
                .get_or_insert_with(Vec::new)
                .push(profile_id.clone());
        }
        tracing::info!(
            target: "engine",
            "zapret: подбор {name:<24}: HTTP OK: {ok_count:>3}, ERR: {err_count:>3}"
        );
        tracing::debug!(target: "engine", "zapret: подбор {name}: {}", parts.join(" · "));
        if !failed.is_empty() {
            tracing::info!(
                target: "engine",
                "zapret: подбор {name}: не прошли: {}",
                failed.join(", ")
            );
        }

        candidates.push(Candidate {
            id: profile_id.clone(),
            name: profile_name.clone(),
            ok: ok_count,
            blocked_ok,
            discord_ok,
            youtube_ok,
            err: err_count,
        });
        if shared.lock().cancelled || !shared.lock().view.running {
            break;
        }
        // Пауза между профилями: состоянию DPI нужно время «забыть» фейки.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let pos_of = |id: &str| {
        profiles
            .iter()
            .position(|p| p.0 == id)
            .unwrap_or(profiles.len())
    };
    let is_soft_fake = |id: &str| {
        matches!(
            id,
            "native-simple-fake"
                | "native-simple-fake-alt"
                | "native-simple-fake-alt2"
                | "native-fake-tls-auto-alt"
        )
    };
    let mut sorted: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.blocked_ok > 0)
        .collect();
    sorted.sort_by(|a, b| {
        let a_both = a.discord_ok && a.youtube_ok;
        let b_both = b.discord_ok && b.youtube_ok;
        b_both
            .cmp(&a_both)
            .then_with(|| b.discord_ok.cmp(&a.discord_ok))
            .then_with(|| b.blocked_ok.cmp(&a.blocked_ok))
            .then_with(|| is_soft_fake(&a.id).cmp(&is_soft_fake(&b.id)))
            .then_with(|| pos_of(&a.id).cmp(&pos_of(&b.id)))
    });

    // Контрольной перепроверки нет: она требовала повторно пройти цели,
    // которые кандидат уже срезал в основном прогоне (например «твитч»),
    // поэтому проваливала всех подряд и оставляла в «рабочих» один текущий
    // профиль. Основного прогона из 11 целей достаточно - так же считает
    // и тестер Flowseal (Best config = максимум HTTP OK).
    let mut winner: Option<String> = sorted.first().map(|c| c.id.clone());
    // Текущий профиль не меняем, если он не хуже лидера по Discord+YouTube и общему счёту.
    if let (Some(top), Some(cur)) = (
        sorted.first(),
        candidates.iter().find(|c| c.id == current_id),
    ) {
        if cur.blocked_ok > 0
            && (cur.discord_ok && cur.youtube_ok) >= (top.discord_ok && top.youtube_ok)
            && cur.discord_ok >= top.discord_ok
            && cur.blocked_ok >= top.blocked_ok
        {
            winner = Some(current_id.clone());
        }
    }

    let perfect: Vec<String> = sorted
        .iter()
        .filter(|c| c.blocked_ok == blocked_total && blocked_total > 0 && !is_soft_fake(&c.id))
        .map(|c| c.id.clone())
        .collect();
    // «Рабочие» - профили, у которых в основном прогоне открылись и Discord,
    // и YouTube (сердцевина проверки). Так в списке оказывается все, кто
    // работает не хуже победителя, а не только он один.
    let core_working: Vec<String> = sorted
        .iter()
        .filter(|c| c.discord_ok && c.youtube_ok)
        .map(|c| c.id.clone())
        .collect();
    let max_blocked = sorted.first().map(|c| c.blocked_ok).unwrap_or(0);
    let working_list: Vec<String> = if !perfect.is_empty() {
        perfect
    } else if !core_working.is_empty() {
        core_working
    } else if max_blocked > 0 {
        // Ни у кого не открылось всё важное - берём ближайших к лидеру.
        let threshold = max_blocked.saturating_sub(1).max(1);
        sorted
            .iter()
            .filter(|c| c.blocked_ok >= threshold && (!sorted[0].discord_ok || c.discord_ok))
            .map(|c| c.id.clone())
            .collect()
    } else {
        Vec::new()
    };

    let mut s = shared.lock();
    let cancelled = s.cancelled;
    s.view.running = false;
    s.view.current = None;
    if cancelled {
        s.view.working = (!working_list.is_empty()).then_some(working_list);
        s.view.best = None;
        s.view.message = "подбор отменён".into();
    } else {
        s.view.best = winner.clone();
        s.view.working = (!working_list.is_empty()).then_some(working_list);
        s.view.message = match &s.view.best {
            Some(id) => {
                let name = dpi_native::profile(id).map(|p| p.name).unwrap_or(id.as_str());
                format!("Best config: {name}")
            }
            None => format!(
                "ни один профиль ничего не открыл - остался «{}»",
                dpi_native::profile(&current_id)
                    .map(|p| p.name)
                    .unwrap_or(&current_id)
            ),
        };
        s.view.done = total;
    }
    s.generation = s.generation.wrapping_add(1);
    if let Some(ctx) = &notify_ui {
        ctx.request_repaint();
    }
}
