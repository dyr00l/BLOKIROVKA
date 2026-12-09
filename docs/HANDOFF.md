# HANDOFF — как продолжить работу

  - **Восстановление зависшего `WinDivert` при активной игре/античите (`winapi.rs`, `runtime.rs`)**:
    - Найдена причина ошибки `"фильтр WinDivert заблокирован"` + `exit code: 10` (`START_TYPE: 4 DISABLED` + `STATE: RUNNING`): при выходе/перезапуске во время игры (`shutdown` / `handle_dpi_failure`) `if !in_game() && !is_anticheat_active()` полностью блокировал `stop_windivert_services()`, оставляя сервис `WinDivert` помеченным на удаление без единого живого процесса DPI.
    - Добавлен `winapi::is_windivert_service_stuck()`, `stop_windivert_services() -> bool` ждёт выгрузку до `2,5 с` и снимает `DISABLED` с повторной проверкой, `ensure_dpi` перед стартом и `handle_dpi_failure` на первой попытке (и `shutdown()` при отсутствии чужих DPI-процессов) очищают зависшую службу даже во время игры, не дёргая драйвер циклично. Исправлена и подпись `(без прав администратора)` в логе `sing-box` при `self.admin == true`.

- **Комплексный аудит и устранение багов/утечек по всему проекту (`vendor/*`, `src/{components,core,platform,ui}`, `main.rs`, `app.rs`, `setup.rs`)**:
  - **WinDivert / DPI / сенсор (`vendor/windivert`, `vendor/sonicdpi-*`, `dpi_native.rs`, `sensor.rs`, `flowseal.rs`)**:
    - В `vendor/windivert/src/divert/mod.rs` устранены утечки TLS-индекса (`TlsFree` при ошибке `WinDivertOpen` и в `close()`) и SCM/сервис-хэндлов в `uninstall()`; в `dpi_native::Handle` добавлен `Drop` через `stop_inner()`.
    - В `sonicdpi-platform/src/windows.rs` `include_inbound` добавляет `tcp.SrcPort` для `tcp_ports` (оживляет `kill-rst`) и `udp.SrcPort==53` для `DnsCache`, не затягивая входящий поток игровых диапазонов; в `dpi_native.rs` добавлен UDP-порт `53`.
    - В `sonicdpi-engine` лимит `packet_count` повышен до `12`, а смещения TCP/UDP для IPv6 считаются по реальной длине заголовка и расширений (без хардкода `40` байт).
    - В `sensor.rs` таблица `GetExtendedTcpTable` выровнена по `Vec<u32>` + `read_unaligned`, убраны `.expect` на `Mutex` и частичные утечки потоков при ошибке спавна, добавлен `syn_seen` для честного `CONNECT_TIMEOUT`; в `flowseal.rs` `re_clean` чистит все вхождения без раннего `break`, корректно отбрасывает пустые фильтры в первом блоке (сохраняя `--wf-*`) и принимает `winws.exe` без кавычек.
  - **Сеть, подписки, встроенный VPN-прокси и split-маршрутизация (`vpn_native/*`, `singbox.rs`, `subscription.rs`, `download.rs`, `browser_check.rs`, `tgws_native.rs`, `process.rs`)**:
    - В `vpn_native` снята потенциальная взаимоблокировка VLESS (отложенное снятие заголовка ответа в `VlessStream::poll_read`), добавлен 15-секундный таймаут подключения и half-close `.shutdown()`, исправлена проверка длины домена (`u8::try_from`) / CRLF в HTTP `CONNECT`, а в `ss::Writer` больше не проглатываются ошибки `flush_pending`.
    - В `singbox::build_config` в режиме `selective` добавлено правило `process_name: bypass -> direct` перед правилами `FakeIP`/IP и `action: sniff` для `in-local`; `discord.gg` больше не прибивается к `local` DNS при наличии в сплите (`discord.media` остаётся `local`).
    - В `subscription.rs` исправлен IPv6-формат WireGuard, разбор `ss://...@host:port?plugin=...`, пустые элементы `alpn` и `http(s)`-подписки с `#`; в `download::extract_zip` ограничен суммарный объём распаковки (`256 МБ`), в `browser_check.rs` добавлен таймаут `wait` + RAII-очистка профиля, в `tgws_native::Handle` добавлены `Drop` и `task.abort()` по таймауту, а `process.rs` перенёс `TerminateProcess`/`WaitForSingleObject` в `spawn_blocking`.
  - **Движок, пробы, системный прокси и UI (`probe.rs`, `runtime.rs`, `sysproxy.rs`, `winapi.rs`, `elevate.rs`, `main.rs`, `app.rs`, `ui/*`, `setup.rs`)**:
    - В `probe.rs` исправлены `TargetKind::Tcp` через `ProbePath::Direct`/`Proxy` (SOCKS5) и UTF-8-граница в `is_geo_block`.
    - В `runtime.rs` устранены: зависание `probing`, инвертированный таймер `< 900 с` в `try_dpi_recovery`, игнорирование `hostlist_exclude` в `dpi_owned_domains`, перезапись имён `.bat` в `normalize_strategy_id` при Flowseal, игнор смены `tg_key` в `ensure_tg` и недостижимые режимы в `poll_tg_health`, пропуск `self.vpn_key = None` и `auto_lists` в сенсорной эскалации, сброс `tg_auto_started` из-за порядка с `want_tg_set(true)`, устаревший порядок проверки `proxy_works` до `failover_vpn_server` в `drain_probes`, утечка `JobObject` в `BenchGuard::Flowseal`, синхронные `warp::proxy_mode()` в `tick()` и `ai::reset_proxy()` на tokio-потоке, выгрузка без `learned.prune(32)`, отстутствие backoff после падения `sing-box`, и неполная очистка `sysproxy` + `split_dns` до `stop_windivert_services()`.
    - В `sysproxy.rs` защищён `backup_if_needed` от сохранения собственного локального прокси/PAC, а `clear()` удаляет пустые `ProxyServer`/`ProxyOverride`; в `elevate.rs` проверка `schtasks /Delete` не зависит от CP866; в `winapi::is_window_maximized_by_title` добавлен фильтр по PID; в `main.rs`/`app.rs`/`settings.rs`/`home.rs` очищаются `sysproxy` + `clear_split_dns` при выходе/панике/UAC-перезапуске, убраны 3-секундный `EmptyWorkingSet` поверх открытого окна, залипание `window_visible` при `--silent`, вечный спиннер при `dpi_verified == Some(false)` и scroll-чувствительные ID/неподвижная прокрутка на Обзоре.

- **Чистый выборочный Split-VPN без захвата игр в `tun0` и исключение Epic/Fortnite из Flowseal (`singbox.rs`, `sysproxy.rs`, `runtime.rs`)**:
  - Найдено, что игры оставались привязанными к `tun0` (`198.18.0.1`) из-за `auto_route` на `0.0.0.0/0`, а в `D:\useless\zapret\lists\ipset-all.txt` (`32 126` CIDR AWS/CloudFront/Cloudflare) при пустом игровом исключении `list-exclude-user.txt` `winws.exe` (`ALT11`) применял `fake,multisplit` к TCP:443 соединениям Fortnite/Epic/EAC (`20–25 с` зависания / `FailedToConnect`).
  - В `singbox::build_config` добавлен режим `is_selective_split` (`Split` без `split_processes`): `tun-in` перехватывает **только** `FakeIP` (`198.19.0.0/16` / `fc00::/18`), `split_ips` и подсети Telegram — маршрут по умолчанию `0.0.0.0/0` остаётся на физической сети (`Ethernet`), поэтому игры никогда не заходят в `tun0` и не зависают при включении/выключении VPN.
  - Для настольных приложений без прокси добавлено правило Windows NRPT (`sysproxy::apply_split_dns` → `HKLM\...\DnsPolicyConfig\BlokirovkaSplit` на `198.18.0.2`), а для браузеров с DoH — встроенный локальный PAC-сервер (`start_pac_server`, `AutoConfigURL` на `/split.pac` через `sysproxy::apply_pac` → `in-local`), с гарантированной очисткой на старте, остановке VPN и выходе (`clear` + `clear_split_dns` + `flush_dns`).
  - В `sync_flowseal_lists` домены Epic/Fortnite/EAC/BattlEye добавляются в `list-exclude-user.txt`, а `198.18.0.0/15` — в `ipset-exclude-user.txt`.

- **Устранение ложного статуса `«запущен · цели не открываются»` на холодном старте (`src/core/runtime.rs`)**:
  - Найдено, что первичная 3-секундная проба `youtube.com/generate_204` после старта `winws.exe` (`13:02:06.102Z`) срывалась из-за одновременного подъёма маршрутов `sing-box` TUN (`13:02:07.173Z`), после чего `dpi_verified` навсегда застревал в `Some(false)` даже при открывающихся за `0,5 с` YouTube/Discord.
  - Вынесен `probe_dpi_verified` с 3 попытками (`0 / 1,5 / 2,5 с`, таймаут `4 с`, fallback Discord Gateway HTTP `200`), а в `drain_probes` добавлено автоматическое повышение `dpi_verified = Some(true)` при успешной системной пробе YouTube/Discord.

- **Ускорение bypass игр в `sing-box` TUN до глобального `sniff` (`src/components/singbox.rs`, `src/core/{config,runtime}.rs`)**:
  - В `singbox::build_config` правило `{"port": 53, "action": "sniff"}` + `hijack-dns` оставлено вверху только для DNS, а глобальное `{"action": "sniff"}` (которое в `sing-box` 1.14 имеет таймаут сниффинга и раньше буферизовало игровые UDP/TLS-потоки **до** проверки `bypass_processes`) перенесено **после** `process_name: bypass -> direct`.
  - В `default_bypass_processes` (`config.rs`) добавлены `FortniteBootstrapper.exe`, `EpicOnlineServicesUserHelper.exe`, `UnrealCEFSubProcess.exe` и `CrashReportClient.exe`; в `poll_game` (`runtime.rs`) лог `«игровой режим завершён»` привязан к переходу `in_game()`, чтобы свёрнутые окна и оверлеи не спамили переключением посреди матча.
  - Ограничение Windows Wintun: при активном `tun0` (`auto_route: true`) без перестройки Split на `FakeIP` (`198.19.0.0/16`) + системный DNS сокеты уже запущенной игры привязаны к `198.18.0.1`, поэтому ручное выключение VPN посреди матча рвёт текущие сокеты.

- **Устранение ошибки `«движок не удержался»` и залипания `WinDivert` (`FWP_E_IN_USE` / `exit code: 10`) (`src/platform/winapi.rs`, `src/core/runtime.rs`)**:
  - Найдена причина появления `«движок не удержался»` и бесконечного цикла 15→60→300 с при `windivert: error opening filter: The object is referenced by other objects so cannot be deleted.` (`exit code: 10`): `tick()` через `dpi.check_alive()` сбрасывал `dpi.child = None`, из-за чего `dpi_verify_at` в `ensure_dpi()` считал `use_flowseal = false`, подставлял заглушку `"движок не удержался"` вместо реального stderr, дважды накручивал `dpi_backoff()` и не вызывал очистку драйвера.
  - Все ветки отказа Zapret (`tick`, `dpi_verify_at`, `Running && !alive`, `start_res`) сведены в единый `Engine::handle_dpi_failure` + `collect_zapret_error`: при конфликте `WinDivert`/`FWP_E_IN_USE`/`exit code: 10` сенсор ставится на паузу (`6 с`), завершаются сторонние процессы DPI, а `winapi::stop_windivert_services()` (строго при `!in_game() && !is_anticheat_active()` и закрытых локальных дескрипторах) ждёт выгрузки драйвера до `STOPPED` (~1,5 с) и снимает залипший `START_TYPE=DISABLED` (`start= demand`), перезапуская Zapret за `2 с` без перебора профилей. Бесконечный статус `"освобождаю фильтр WinDivert — перезапуск…"` ограничен 2 попытками реальной выгрузки драйвера; при активной игре/античите сразу показывается честная ошибка ожидания выхода из игры (`30 с` пауза), а по выходу из игры `poll_game` немедленно сбрасывает таймер и запускает Zapret. В `shutdown()` вне игры драйвер также чисто выгружается. Также перед стартом Flowseal `winws.exe` при открытом сенсоре сенсор заранее сдвигается на `5 с`.

- **VPN остаётся для фона, игры всегда идут мимо VPN (через direct/Zapret), и единая защита всех музыкальных плееров (`config.rs`, `winapi.rs`, `runtime.rs`, `sensor.rs`)**:
  - `CONFIG_VERSION = 4`: `pause_vpn_in_game` переведён в `false` (не отключает VPN целиком во время игры, чтобы фоновые приложения вроде ChatGPT/Spotify продолжали работать), а все игры из `game_mode.processes` + античиты + любое новое обнаруженное полноэкранное окно игры (`poll_game`) и все музыкальные плееры из `winapi::ZAPRET_MUSIC_PROCESSES` (`kittytune.exe`, `yandexmusic.exe`, `applemusic.exe`, `itunes.exe`, `deezer.exe`, `tidal.exe`, `foobar2000.exe`, `aimp.exe`, `musicbee.exe`, `vlc.exe`, `mpv.exe`) добавляются в `vpn.bypass_processes`.
  - В `winapi.rs` добавлены единые `ZAPRET_MUSIC_PROCESSES`, `is_zapret_music_process` и `is_music_process` (+ `zen.exe`/`arc.exe`/др. в `flags.browser`); в `runtime.rs` и `sensor.rs` убраны узкие проверки только под `kittytune.exe` — все музыкальные плееры защищены единообразно (в т.ч. `Silence` больше не рвёт сокеты с уже прошедшим потоком `>= 512` байт).

- **Истинный fullscreen, компактная строка страны в VPN, чистка текста Zapret и установщик `BLOKIROVKA-Setup.exe` (`winapi.rs`, `ui/{vpn,zapret}.rs`, `src/bin/setup.rs`, `Cargo.toml`, `build.ps1`)**:
  - В `winapi::is_fullscreen` убрано срабатывание по обычному развёрнутому окну (`IsZoomed`): теперь игрой считается только окно, закрывающее весь экран `mi.rcMonitor` целиком (скрывая панель задач); `Zapret` по умолчанию не ставится на паузу (`relax_dpi = false`), приостанавливаются только фоновые пробы и сенсор.
  - В `ui/vpn.rs` (`hero_stage`) уменьшен `interact_size.y` строки до `15.0` и добавлен `-3.0` перед строкой флага/страны — «Франция» придвинута вплотную под пинг и `VLESS`. В `ui/zapret.rs` убрана серая подпись под «Блокировать QUIC (UDP 443)».
  - Добавлен автономный GUI-установщик `src/bin/setup.rs` (фича `installer`, собирается в `target\release\BLOKIROVKA-Setup.exe` и `dist\BLOKIROVKA-Setup.exe`): вшивает `blokirovka.exe`, `WinDivert.dll` и `WinDivert64.sys`, ставит в `%LOCALAPPDATA%\Programs\BLOKIROVKA`, создаёт ярлыки (Рабочий стол + Пуск) и регистрирует `Blokirovka\Launch` + `Blokirovka\FastAutostart` с UAC.

- **Zapret никогда не уходит в паузу на старте/в браузере + убрана 6,7-секундная задержка холодного старта (`config.rs`, `gamemode.rs`, `runtime.rs`)**:
  - `zen.exe` (Zen Browser) и `discordptb.exe`/`discordcanary.exe`/`obs64.exe`/`steam.exe`/`epicgameslauncher.exe` добавлены в `NOT_GAMES` (`gamemode.rs`), чтобы полноэкранный браузер не включал игровой режим и не гасил `Zapret`/сенсор.
  - `CONFIG_VERSION` поднят до `2`: `GameModeConfig::default().relax_dpi = false` и миграция `AppConfig::migrate` (`version < 2`) автоматически отключает паузу `Zapret` в игре и включает `ui.fast_autostart = true` при уже выданных правах (`always_admin && autostart`).
  - В `start_vpn` (`runtime.rs`) результат `singbox::validate` кэшируется по SHA-256 (`config.validated.key`) при `vpn_fail_streak == 0`, убирая 6,7 с задержки запуска `sing-box` после входа в Windows; `warp::status()` вынесен в `spawn_blocking` и не запускается до старта `Zapret`; при первом запуске `Zapret` также сбрасываются зависшие TCP-сокеты уже открытого Discord (`boot_discord_refreshed`).

- **Быстрый автозапуск с высоким приоритетом (`src/platform/{elevate,autostart}.rs`, `src/core/{config,runtime}.rs`, `src/ui/settings.rs`)**:
  - В `UiConfig` добавлен `fast_autostart: bool`, а в Планировщике Windows — задача `Blokirovka\FastAutostart` (`<LogonTrigger>`, `<RunLevel>HighestAvailable</RunLevel>`, `<Priority>4</Priority>`, `--elevated --silent` напрямую в 1 шаг без очереди `HKCU\Run` и двойного прыжка). При включении `fast_autostart` медленная запись из `HKCU\Run` автоматически удаляется (`autostart::ensure`); приоритет `Blokirovka\Launch` тоже поднят с `7` до `4` (`TASK_REV = "v3"`).
  - В `Настройки → Запуск и права` добавлена строка **«Высокий приоритет автозапуска»** с кнопкой **«Высокий приоритет»** (при отсутствии прав запрашивает UAC и сразу настраивает задачу, при наличии прав — применяет мгновенно; при отключении возвращает обычный автозапуск).

- **Устранение скачков пинга (70 → 300–1500 мс) в Fortnite и шторма `-2144206838` WinDivert (`src/platform/winapi.rs`, `src/core/runtime.rs`)**:
  - Исправлен баг сравнения регистра в `winapi::eq_ascii_u16_any` (`b.to_ascii_lowercase()`): раньше любые смешанно-регистровые имена (`FortniteClient-Win64-Shipping.exe`, `EasyAntiCheat_EOS.exe`, `Antigravity.exe`) никогда не находились через `running_pids_matching`. Из-за этого при `alt-tab` в Fortnite `poll_game` через 6 с решал, что игра закрылась, запускал `winws.exe` + `sensor`, тут же при возврате в окно сносил `WinDivert`, ловил `FWP_E_IN_USE` (`-2144206838`) и каждые 3 с вызывал `stop_windivert_services()` / `kill_conflicting_dpi_processes()` прямо во время матча.
  - Введён единый флаг `in_game()` (`game.active || game_proc_alive`): пока процесс игры/EAC/BE запущен (даже свёрнутым), сенсор остаётся выключенным, а пауза `relax_dpi` не дёргает `winws.exe`/`WinDivert` до реального закрытия процесса (+ задержка `10 с` при выходе и `sensor_retry_at + 5 с`, чтобы `winws` открыл фильтр до сенсора; `stop_windivert_services()` убран из циклов повтора `ensure_sensor`/`ensure_dpi` — драйвер `WinDivert64.sys` не выгружается принудительно на горячую при активных античитах `vgk.sys`/`EasyAntiCheat`, а backoff после `-2144206838` увеличен до `12 с`).
  - Остановлены лаги `sing-box` TUN (`BLOKIROVKA-VPN.exe`) на игровом UDP: отключён `EmptyWorkingSet` (`trim_memory` / `trim_process_memory`) на всё время `in_game()` (вне игры трим `BLOKIROVKA-VPN.exe` увеличен с `5 с` до `60 с`), а лимиты Go runtime подняты с `GOMEMLIMIT=10MiB / GOGC=20 / GOMAXPROCS=2` до `32MiB / 60 / 4`, чтобы GC Go не фризил ретрансляцию `tun0 -> direct`. В `is_sensor_noise_domain` добавлены телеметрия/feature-flag домены (`launchdarkly.com`, `sentry.io`, `datadoghq.com`, `segment.io`, `bugsnag.com`, `amplitude.com`), чтобы `events.launchdarkly.com` не вызывал рестарт `sing-box` во время запуска игры.

- **Выполнение задач `AGENT-TASK.md`: настоящий `winws.exe` (Flowseal), честный статус Zapret, Auto, «Починить интернет» и защита игр (`flowseal.rs`, `dpi_native.rs`, `runtime.rs`, `sensor.rs`, `ui/{home,zapret,settings,vpn}.rs`, `sonicdpi-*`)**:
  - **Flowseal как основной движок Zapret при наличии пакета**: при наличии `D:\useless\zapret\bin\winws.exe` (`flowseal_pack`) `ensure_dpi` запускает `winws.exe` с аргументами `.bat` (`flowseal::parse_args_with_quic`, в Job Object через `process::spawn`), `dpi_profile_list`/`choose_strategy` и UI вкладки `Zapret` работают со списком `.bat` профилей (`s.dpi_profiles`) и маппингом `native-alt11 → general (ALT11)`, а `run_benchmark` использует единый `start_bench_engine` (`BenchGuard::Flowseal | Builtin`). На машинах без пакета работает встроенный `sonicdpi`.
  - **Честный статус Zapret (§0A.1)**: после старта `ensure_dpi` запускает фоновую пробу `youtube.com/generate_204`; пока проверка не пройдена (`dpi_verified != Some(true)`), карточка остаётся янтарной («проверяю…» / «цели не открываются») и не красится в зелёный; при старте в журнал выводятся активный движок и пользовательский `hostlist_extra`.
  - **Auto / «Починить интернет» / стабильность (§0B.1–§0B.4, §0A.2)**:
    - `auto_enabled_set(false)` не выключает работающие VPN/Zapret/TgWsProxy;
    - `Demand` по уже известным доменам продлевает таймер тихо без спама;
    - `start_repair` начинает с неразрушающей диагностики (`Diagnose` → `DiagnoseWait`: снятие мёртвого прокси, `flush_dns`, проверка WARP, failover VPN при живой сети) и сбрасывает всё (`StopAll → VerifyRestore` с восстановлением) только при реальной поломке;
    - `net_guard` и `drain_probes` требуют `offline_streak >= 3` (и 15 с для `net_guard`); WARP использует 2-кратный гистерезис; `HANDSHAKE_TIMEOUT = 1400 мс`; сенсорное добавление в Zapret требует 2 подтверждений за 90 с (без обрыва сокетов здорового Discord), `try_dpi_recovery` не гоняет фоновый подбор на встроенном движке и во время игры/Discord; в `VPN → Исключения` добавлено предупреждение про необходимость TUN.
  - **Защита Fortnite / EAC и узкий Discord UDP (§3)**: UDP-диапазон `dpi_native` и `sonicdpi-engine` сужен с `50000..=65535` до `50000..=50200` (и `!is_non_routable` в `TargetSet`), а `poll_game` при `game.active && relax_dpi` (переключатель вынесен в `Настройки → Игровой режим`) снимает `WinDivert` и сенсор на всё время игры/античита и возвращает их после закрытия игры.

- **Защита Fortnite / Easy Anti-Cheat от лагов и вылетов (`config.rs`, `sensor.rs`, `runtime.rs`, `dpi_native.rs`)**:
  - В `is_core_infra_domain` добавлены все домены Epic Games, Fortnite, Unreal CDN и Easy Anti-Cheat (`epicgames.dev`, `epicgames.net`, `epicgames.org`, `epicgamescdn.com`, `fortnite.com`, `fortnite.gg`, `fortnite-storage-live.s3.amazonaws.com`, `unrealengine.com`, `egdownload.fastly-edge.com`, `epicgames-download1.akamaized.net`, `fortnite-vod.akamaized.net`, `easyanticheat.com`, `eac-cdn.com`): существующие записи автоматически вычищаются при старте (`sanitize_split_domains`), чтобы контент и API игры не попадали под прокси/Zapret.
  - Процессы игры и античита (`FortniteClient-Win64-Shipping.exe`, `*_EAC_EOS.exe`, `*_BE.exe`, `FortniteLauncher.exe`, `EasyAntiCheat*.exe`, `EpicGamesLauncher.exe`, `EpicWebHelper.exe`) добавлены в `default_bypass_processes` (и дописываются при старте в существующий конфиг) + в `sensor::is_ignored_process` (включая BattlEye, Vanguard `vgc.exe`, `cs2.exe`, `dota2.exe`, `valorant`).
  - В `apply_block_event` добавлен ранний выход при `self.game.active`: во время активной полноэкранной игры сенсор больше не сбрасывает сокеты и не перезапускает `sing-box` TUN (`egdownload.fastly-edge.com` в `22:55:02` ронял TUN посреди матча). Порт STUN `3478` исключён из `DiscordVoice` (`dpi_native.rs`, `profile.rs`).

- **Голос Discord («Подключение») и изоляция TUN от WinDivert (`dpi_native.rs`, `sonicdpi-engine`, `sonicdpi-platform`, `singbox.rs`, `runtime.rs`)**:
  - Диапазон UDP-портов голоса Discord в `dpi_native.rs` и `sonicdpi-engine/src/profile.rs` расширен с `50000..=50100` до полного `50000..=65535` (+ STUN `3478` и ICE `19294..=19344`), а `looks_like_ip_discovery` (`target.rs`) принимает как 74-, так и 70-байтовые IP-Discovery-пакеты.
  - В `sonicdpi-platform/src/windows.rs` фильтр `WinDivert` исключает локальный интерфейс `sing-box` TUN (`198.18.0.1` и `fd00:198:18::1`): фейки `TTL=4` и `FakeMultisplit` больше не инжектятся внутрь виртуального `sing-tun` и применяются ровно один раз на физическом NIC (убирает и зависание голоса Discord в «Подключение», и тормоза YouTube при одновременно включённых VPN + Zapret).
  - В `singbox.rs` голос/медиа Discord (UDP и `process_name` `Discord.exe`/`discord.exe` и т.д.) всегда остаются в `direct` (низкий пинг без прокси), а WebSocket-сигнализация (`discord.media` / `discord.gg` TCP 443) при наличии `discord.com` в `split_domains` идёт через `proxy` (устраняет 20-секундный таймаут `did not receive OP_HELLO in time` на Cloudflare `162.159.x.x`).
  - В `runtime.rs` сенсор больше не сбрасывает голосовой WebSocket `*.discord.media` / `gateway.discord.gg` фиктивным переносом в VPN; `net_guard` проверяет `last_probe.is_some()` и `settling_until` ДО записи `offline_since` (убран срыв свежезапущенного VPN на 5-й секунде после старта); `want_dpi_set`/`want_vpn_set` дедуплицируют повторные клики и при ручном включении обхода сбрасывают зависшие TCP:443 сокеты `discord*.exe` (`sensor::reset_process_tcp_port` + `winapi::running_pids_matching`), чтобы Discord переподключался без ручного перезапуска.

- **Зелёный индикатор только при `SubState::Running`, DNS `sing-box` и Discord/YouTube (`src/core/runtime.rs`, `src/components/{singbox,sensor}.rs`, `src/ui/{home,vpn,zapret,tgws,widgets}.rs`)**:
  - На Обзоре (`home.rs`), в кнопке «Автоматически» и во всех 3 карточках `hero_stage`/`power_orb` (`vpn.rs`, `zapret.rs`, `tgws.rs`, `widgets.rs`) зелёный цвет (`theme::ok()`) включается **строго после перехода в `SubState::Running`** — в процессе `Starting`/`Stopping` крутится янтарный спиннер без зелёной подсветки.
  - Найдена причина зависания Discord на `Starting` и долгих таймаутов DNS (`5014 ms`) на YouTube/Discord: `GOMEMLIMIT=3MiB` + `GOGC=5` + `GOMAXPROCS=1` в сочетании с 2-секундным `EmptyWorkingSet` душили GC Go в `sing-box` и замораживали TUN DNS `198.18.0.2:53` (`10MiB / 20 / 2` + `5 с` интервал сохраняют `WorkingSet64 ~12–15 МБ` без фризов DNS); из `direct`-правила voice/gateway убран `discordapp.net` (чтобы `dl.discordapp.net` и `media.discordapp.net` не выпадали между Zapret и VPN); в `failover_vpn_server` убран `arm_rollback` обратно на мёртвый узел; в `auto_decide` и `apply_block_event` остановлен циклический рестарт `sing-box` из-за `soundcloud.com` и повторной эскалации доменов, уже присутствующих в `split_domains`.

- **Кнопка «Починить интернет» на старте, нижнее скругление сайдбара и обложки KittyTune в Windows SMTC (`src/ui/home.rs`, `src/app.rs`, `src/core/runtime.rs`)**:
  - В `repair_footer` (`home.rs`) жёлтый цвет включается только при подтверждённом обрыве (`!s.online && s.cause.is_some()`), а не на старте до первой пробы.
  - Нижнее скругление разделительной линии у кнопки «Свернуть» в `app.rs` развёрнуто влево к краю сайдбара (`bot_cx = bx - r`, от `(screen.left, by)` к `(bx, by - r)`).
  - Домены `SoundCloud` / `sndcdn.com` при `prefer_zapret` больше не выносятся в `vpn.split_domains`, `dpi.hostlist_exclude` и `learned.vpn_domains` (`escalate_domains_to_vpn`, `sanitize_split_domains`, `poll_running_apps`), чтобы системные процессы Windows SMTC (`ShellExperienceHost.exe` / Windhawk Fluent Flyout) загружали обложки `i1.sndcdn.com` напрямую через `WinDivert` (Zapret), не упираясь в изоляцию UWP / `sing-box` TUN.

- **ChatGPT под VPN, поп-ап `+`, нижнее скругление, симметрия карточек и переключение вкладок (`singbox.rs`, `targets.rs`, `sensor.rs`, `app.rs`, `ui/{vpn,widgets}.rs`)**:
  - В `singbox::build_config` для `Split` TUN добавлено правило `{"inbound": ["tun-in"], "network": "udp", "port": 443, "domain_suffix": domains, "action": "reject"}` — отсекает QUIC/UDP 443 для VPN-доменов (`chatgpt.com` / `openai.com`), переводя браузер на надёжный TCP/443 HTTPS; расширены домены ChatGPT в `targets.rs` и игнор OCSP/телеметрии (`lencr.org`, `digicert.com`, `pki.goog`) в `sensor.rs`, чтобы не перезапускать `sing-box` посреди сессии.
  - Для поп-апов `vpn_add_popup` и `vpn_sub_menu` добавлен `.constrain(false)` и закрытие при уходе кнопки за `clip_rect` — меню «Из буфера обмена» больше не залипает вверху страницы при прокрутке.
  - В `app.rs` убран блокирующий `std::thread::sleep` из `App::update`, в `transition_at`/`tab_transition` отключены лагающие по-кадровые фейды, а нижний левый угол границы у «Свернуть» получил встречное внутреннее скругление `r = 14`.
  - В `widgets.rs` и `vpn.rs` сбалансированы верхний и нижний отступы в `card_hero`/`power_orb` (`orb_size = 76`), выровнены центры карточек режимов (`draw_overview_card`, `cy = center.y - 1.0`) и поднята «Франция».

- **Плавный скролл без тормозов и выровненные отступы (`src/app.rs`, `src/ui/{vpn,tgws,widgets}.rs`)**:
  - В `App::update` ограничитель частоты кадров (`last_paint_at` / `33 мс`) больше не срабатывает во время прокрутки (`last_wheel_at < 450 мс`, `MouseWheel` или изменение `offset.y`) — прокрутка всегда идёт на родной частоте экрана без лагов.
  - В `app.rs` верхнее внутреннее поле контента выровнено с боковыми и нижним (`top: shape.content_pad_y`), убран сдвиг на переключении вкладок в `transition_at`/`tab_transition` и лишний `horizontal` вокруг вкладок в `tgws.rs`, а в герое VPN (`hero_stage`) заголовок «Подключено», строка с пингом/`VLESS` и «Франция» собраны через `horizontal_top` без отрицательных отступов.

- **KittyTune (песни + обложки), горячий список Zapret и защита от ложного «провайдера» (`src/core/runtime.rs`, `src/components/dpi_native.rs`)**:
  - Найдена причина сбоя при запуске `KittyTune.exe`: в `hot_add_dpi_domains` ключ `dpi_key` формировался без `|ipset=...|gf=...`, из-за чего при добавлении аудио-доменов `ensure_dpi` сбрасывал и перезапускал `WinDivert`, а при эскалации `api-mobile.soundcloud.com` в VPN `resolve_conflicts` и `poll_running_apps` входили в цикл перезапуска; всё сведено к единому `dpi_base_key()` и горячему `update_domains()`.
  - При перестроении маршрутов `start_vpn` и рестарте `ensure_dpi` выставляется `settling_until` и сдвигается `probe_epoch`; `drain_probes` и `detect_cause` больше не винят и не банят Zapret (`dpi_blocked_for`), если активен/таймаутит `sing-box` TUN или Zapret уже стабильно работал (`>= 25 с`); при ручном включении Zapret `dpi_blocked_for` сбрасывается.
  - В `KITTYTUNE_DOMAINS` и `KITTYTUNE_CF_DOMAINS` добавлены домены обложек/API (`i2..i4.sndcdn.com`, `a1.sndcdn.com`, `w.soundcloud.com`, `api.soundcloud.com`, `is1-ssl.mzstatic.com`), а эскалация аудио-доменов в VPN требует более длительного прогрева (`6 с`) и `4` сбоев, не трогая нерабочий/перестраиваемый VPN.

- **Ограничение CPU (< 1%) и памяти (~7 МБ) при быстром переключении вкладок + высота «Франции» (`src/app.rs`, `src/ui/{widgets,vpn}.rs`)**:
  - В `App::update` добавлен ограничитель частоты кадров анимаций/наведения (~30 FPS по `last_paint_at` с `33 мс` шагом при отсутствии реальных кликов/клавиш/скролла/перетаскивания) и заменены безлимитные `request_repaint()` в `transition_at`, `scroll_reset_from`, `tab_transition`, `wrap_tag_chips_close` и `16 мс` в `draw_overview_card` на `request_repaint_after(33 мс)`.
  - После смены экрана или подвкладки через `250 мс` автоматически срабатывает `trim_memory()` (`nav_trim_at`), возвращая рабочий набор к ~7–10 МБ, уменьшено число сегментов `aura_strength` (`48 → 20`), а авто-пинг при заходе на вкладку VPN увеличен с `20 с` до `90 с`.
  - В карточке героя VPN (`hero_stage`) строка с пингом/`VLESS` и страной («Франция») поднята ещё выше к «Подключено» (`add_space(-6.0)` и `-2.0`).

- **Снижение пиков памяти Zapret / `BLOKIROVKA-VPN.exe`, стартового CPU и фиксы UI (`winapi.rs`, `runtime.rs`, `app.rs`, `ui/{home,vpn,widgets}.rs`, `sonicdpi-platform`)**:
  - В `winapi::trim_process_memory(pid)` добавлен обязательный флаг `PROCESS_QUERY_LIMITED_INFORMATION` к `PROCESS_SET_QUOTA` — без него `EmptyWorkingSet` для `BLOKIROVKA-VPN.exe` молча падал с `ERROR_ACCESS_DENIED`, оставляя ~30–69 МБ; дополнительно ужаты `GOMEMLIMIT=3MiB`, `GOGC=5` и интервал трима (`2 с`, первый через `400 мс`).
  - Сглажен скачок памяти при включении Zapret и старте: `windivert-open` стек уменьшен с `8 МБ` до `2 МБ`, добавлен мгновенный фоновый `trim_memory()` после открытия/старта Zapret и завершения `drain_probes()`, интервал авто-трима в простое сокращён до `4–5 с`.
  - Убрана лишняя нагрузка CPU при первом запуске: частота перерисовки спиннеров снижена с `16–20 мс` до `33 мс`, дедуплицирован `running_app_flags()` в `Engine::new`, а фоновый `maybe_ping()` отложен на `5–15 с` после старта (вкладка VPN при открытии по-прежнему пингует сразу).
  - В `app.rs` для вкладки «Обзор» (`Screen::Home`) полностью отключена прокрутка (`ScrollSource::NONE`, `ScrollBarVisibility::AlwaysHidden`); в `vpn.rs` убрана дублирующая кнопка «Скопировать ссылку» с заголовка подписки при сохранении «Поделиться» в меню `⋮`.

- **Обход VPN для Antigravity (`ag_dns.exe`), Авто/Zapret и RAM на старте (`src/components/{singbox,sensor}.rs`, `src/core/{config,runtime}.rs`, `src/app.rs`)**:
  - Найдена причина сбоя Antigravity при включённом VPN даже при исключении `Antigravity.exe`/`language_server*.exe`: локальный прокси `ag_dns.exe` (`127.0.0.1:53129`), через который ходит `language_server.exe`, не попадал в `bypass_processes` — `ag_dns.exe` добавлен в `default_bypass_processes`, `normalize_processes`, `Engine::new` и `sensor::is_ignored_process`.
  - В `auto_enabled_set(false)` убрано выключение Zapret при отключении режима «Автоматически»; в `PROBE_TARGETS` для `gateway.discord.gg` (`шлюз`) разрешены коды `[200, 400, 404, 426]`, чтобы контрольная проверка бенчмарка не браковала рабочие стратегии.
  - В `app.rs` добавлены ранний фоновый `trim_memory()` при старте (350 мс в `App::new` + 500 мс после первого видимого кадра) и периодический trim в простое (каждые 4 с) — убирает стартовый скачок до ~63 МБ; при кручении порта `local_port` (`DragValue`) конфиг сохраняется и `sing-box` перезапускается только один раз после отпускания мыши/ввода (а не 20 раз в секунду).
- **UI и иконки (`src/ui/{icons,vpn,widgets}.rs`, `src/theme.rs`)**:
  - Для `Icon::Share` и `Icon::Sync` убрана самописная отрисовка: используются родные глифы Lucide с точным центрированием по `galley.mesh_bounds`.
  - Левая панель немного расширена до `NAV_W = 144.0` (`56.0` в свёрнутом виде); в герое VPN скрыта подсказка «Добавить подписку» при открытом меню `+` и сближена строка страны под пингом/`VLESS`; в `VPN → Маршруты` заголовок и подзаголовок «Идут напрямую» вынесены в единый вертикальный столбец рядом с кнопкой очистки, подняв подзаголовок вровень с остальными карточками.

- **Обход VPN для Antigravity и память `sing-box` (`src/components/singbox.rs`, `src/core/config.rs`, `src/core/runtime.rs`)**:
  - В `route.rules` правило `{"protocol": "dns", "action": "hijack-dns"}` перенесено **выше** `{"process_name": bypass, "outbound": "direct"}`: иначе DNS-запросы `language_server.exe` к TUN DNS уходили в `direct` в обход `hijack-dns` и зависали.
  - Адрес `tun-in` перенесён на `198.18.0.1/30` + `fd00:198:18::1/126` (убрано перекрытие с `172.16.0.0/12` и `fc00::/7` в `route_exclude_address`); `Antigravity.exe` добавлен в `default_bypass_processes`, а его API-домены при наличии исключения резолвятся через `local` DNS.
  - Бюджет Go runtime ужат до `GOMEMLIMIT=6MiB`, `GOGC=8`, `GOMAXPROCS=1` с `trim_process_memory` каждые 4 с при работающем VPN.
- **UI/анимации (`src/ui/{icons,widgets,vpn,zapret}.rs`, `src/theme.rs`)**:
  - `Icon::Share` и `Icon::Sync` рисуются векторно строго по центру; скруглены углы флагов (`CornerRadius::same(4)`).
  - Меню `⋮` открывается по центру над кнопкой (`Align2::CENTER_BOTTOM`), при обновлении подписки крутится иконка и пинг серверов (`subs_busy` + `maybe_ping` в `poll_subs`).
  - Кнопка отмены подбора получила плавную hover-анимацию (`cancel_btn_hov`); в Zapret удалена кнопка проверки сервисов (`Icon::Monitoring`); левая панель сужена до `132 px` (`52 px` свёрнутой).

- **Подбор Zapret и Авто-фильтры (`src/core/runtime.rs`, `src/components/dpi_native.rs`)**:
  - В `Fake5` / `Fake6` / `Fake7` добавлен `tls_multisplit`, чтобы фейковые профили реально дробили ClientHello, а не пропускали большие TLS 1.3 пакеты браузеров.
  - В `run_benchmark` приоритет отдаётся стабильным профилям (`Alt*`/`General`), перед принятием кандидата проводится контрольная перепроверка на 4 ключевых целях, а при сбое новой стратегии в течение 45 с включается автоматический откат на `Alt11` с чёрным списком на сессию.
  - В режиме Авто сенсор при сбоях нестандартных портов (`>= 1024`) или соединений без SNI автоматически повышает `GameFilter` (`Tcp`/`Both`) и `IPset` (`Basic -> Full`) перед эскалацией в VPN.
- **UI VPN и Zapret (`src/ui/vpn.rs`, `src/ui/widgets.rs`, `src/ui/zapret.rs`)**:
  - В карточке сервера `VLESS` перенесён под пинг и появляется одновременно с ним с анимацией (`vpn_ping_busy`); у всех флагов убрана обводка; в верхней карточке VPN страна приподнята, а у пинга и протокола убран фон и увеличен кегль.
  - Меню `⋮` открывается сверху как панель из 3 иконок (пинг, поделиться, удалить) и корректно закрывается повторным нажатием.
  - В кнопке отмены подбора убрана красная обводка и текст «Отменить» отцентрирован; в `Zapret → Настройки` убраны подзаголовки у `GameFilter` и `IPset`.

## Свежее: оптимизация sing-box, Zapret GameFilter/IPset, быстрое Авто и UI (01.12, итог)

- **Автоматически и Zapret (`src/core/runtime.rs`, `src/ui/home.rs`, `src/ui/zapret.rs`, `src/components/dpi_native.rs`, `vendor/sonicdpi-*`)**:
  - Убрано сообщение `«… оптимален»` (`set_auto_action`); авто-бенчмарк при старте запускается только если для текущей сети ещё нет сохранённых `working_strategies`. В `home.rs` спиннер «Автоматически» больше не привязан к фоновому `s.probing`.
  - В Zapret добавлена третья вкладка **«Настройки»**: управление `GameFilter` (`Off` / `Tcp` / `Udp` / `Both` — расширение WinDivert-фильтра на порты `1024..=65535`), `IPset` (`Basic` / `Full` / `All` — расширенные пресеты CDN/Discord/Google или все внешние TCP-потоки через `TargetSet::ipset_all`), а также `block_quic`, `ai_bypass` и `ai_hosts`.
- **Оптимизация RAM `sing-box` и `blokirovka.exe` (`src/components/singbox.rs`, `src/core/runtime.rs`, `src/core/probe.rs`, `src/app.rs`)**:
  - TUN-стек переведён на `"stack": "system"` (без gVisor-стека в Go), удалённый DNS переведён с DoH (`type: "https"`, загружавшего хранилище корневых сертификатов и HTTP/2) на `type: "tcp"` через `detour: "proxy"`, заданы `GOMEMLIMIT=8MiB`, `GOGC=10`, `GOMAXPROCS=1`, `GODEBUG=madvdontneed=1`.
  - В `probe.rs` отключён пул idle-сокетов (`pool_max_idle_per_host(0)`), а `trim_memory()` / `trim_process_memory(child_pid)` вызываются регулярно каждые 8–12 с (и после бенчмарка/простоя 2,5 с), убирая скачки до 60 МБ в основном процессе и удерживая Working Set `sing-box` минимальным.
- **Пинг, флаги стран и компоновка (`src/core/probe.rs`, `src/ui/vpn.rs`, `src/ui/widgets.rs`, `src/theme.rs`, `src/app.rs`, `src/util.rs`)**:
  - В `probe.rs` исправлен ранний обрыв замера для быстрых серверов (`connect_ms < 22`) и серверов, закрывающих TLS-пробник по EOF (`Ok(0)`); лимит `maybe_ping` увеличен с 30 до 120 серверов. Если пинг не найден (`None`), тире `—` больше не рисуется, а метка протокола (`VLESS` и др.) всегда остаётся на своём фиксированном месте.
  - В списке серверов VPN вместо галочки/кружка слева рисуется флаг страны (`draw_flag_for_name`), а выбранный сервер подсвечивается зелёным; в карточке «Подключено» строка с флагом и названием страны центрируется под пилюлями пинга и протокола.
  - Сужена левая боковая панель (`NAV_W = 152.0`, `NAV_W_COLLAPSED = 60.0`), а основной `ScrollArea` в `app.rs` переведён на `scroll.floating = true`, выравнивая левое и правое поля на прокручиваемых экранах («Домены»).

## Свежее: защита от поломки интернета (01.12, фикс)

- **Предохранитель `sing-box` и восстановление прямого интернета (`src/core/runtime.rs`, `src/components/singbox.rs`, `src/platform/winapi.rs`)**:
  - В `drain_lines` добавлено распознавание ошибок сокета (`forbidden by its access permissions` / `WSAEACCES`) и DNS (`no such host`, `process DNS packet: dial tcp`); `vpn_timeout_seen` и аварийный failover больше не блокируются при `self.online == false` (когда сам сломанный TUN положил проверку сети).
  - При `>= 3` ошибках доступа/таймаутах за 6 с или невозможности failover выставляется `vpn_access_blocked = true`: `net_guard` немедленно останавливает VPN, снимает `enabled_on_start` / `auto_vpn_active` и сохраняет конфиг, возвращая прямой интернет без зависшего TUN.
  - Порог автоотключения в `net_guard` снижен с 20 с до 5 с, `verify_or_rollback` при `!online` с 4 с до 2 с, а при потере сети сначала выключается VPN (TUN), потом DPI/TgWsProxy.
  - В `singbox::build_config` добавлены `route_exclude_address` для локальных/приватных/link-local сетей на `tun-in` и прямой `bypass` (`direct` + `local` DNS) для `blokirovka.exe` / `BLOKIROVKA-VPN.exe` / `sing-box.exe`.
- **Чистый старт, выход и защита критичных доменов (`src/main.rs`, `src/core/runtime.rs`, `src/platform/winapi.rs`)**:
  - `platform::sysproxy::clear()` вызывается в начале `Engine::new`, после `stop_vpn()` в `shutdown()`, при штатном выходе и в panic-hook — прокси Windows никогда не останется висеть после сбоя.
  - На старте (`Engine::new`, с правами администратора) через `winapi::kill_stale_vpn_processes()` завершаются осиротевшие `BLOKIROVKA-VPN.exe` / `sing-box.exe` от предыдущих сеансов.
  - Расширен `is_core_infra_domain` (Windows connectivity checks `msftconnecttest.com`/`msftncsi.com`, `windowsupdate.com`, `microsoft.com`, `live.com`, `ya.ru`/`yandex.ru`/`vk.com`/`gosuslugi.ru`/`sberbank.ru`/`tbank.ru`, `epicgames.com`/`easyanticheat.net`), чтобы автосписки и сенсор не затрагивали критичную инфраструктуру и системные проверки сети (пользовательские `extra` и поддомены вроде `gemini.google.com` не блокируются).

## Свежее: изолированный подбор с отменой, автозагрузка в Диспетчере задач, иконка и синхронизация профилей (01.12, ночь)

- **Изолированный подбор Zapret (`vendor/sonicdpi-platform/src/windows.rs`, `src/components/dpi_native.rs`, `src/components/sensor.rs`, `src/core/runtime.rs`)**:
  - Подбор профилей (`run_benchmark`) больше не останавливает живой `dpi_native`: кандидаты запускаются через `start_isolated_probe_range` (порты `39500..=39563`, вне динамического пула Windows `49152..=65535`, чтобы случайные сокеты Discord не попадали в исключение Zapret), а `curl_probe` использует `--local-port` в том же диапазоне. Сенсор исключает `39500..=39563` из перехвата.
  - Сброс QUIC (UDP 443) при `block_quic` применяется для `Target::YouTube`, `YouTubeQuic`, `DiscordGateway`, `DiscordCloudflare` (без затрагивания игровых UDP-портов).
  - Профили ранжируются с приоритетом Discord + YouTube; при наличии свежих сохранённых `working_strategies` (< 1 ч по `benchmarked_unix`) запуск сразу берёт рабочий профиль без фонового перебора на старте.
  - При наведении на кнопку «Подбор X/Y» в Zapret появляется «Отменить» (`Command::CancelBenchmark`), сохраняя уже найденные рабочие профили или оставляя прошлый список.
- **Синхронизация профиля и защита от ложного `NetCause::Isp` (`src/core/runtime.rs`)**:
  - `dpi_profile_list()` всегда использует встроенный `dpi_native::PROFILES` (без имён `.bat` из `flowseal_pack`), добавлена нормализация устаревших ID (`"general (ALT)"` → `"native-alt11"`). При ручном переключении `self.dpi_strategy` и `dpi.info.detail` обновляются сразу.
  - Во время подбора и на одиночном таймауте (`offline_streak < 2`) `online` и `NetCause::Isp` не выставляются.
  - На старте и при `-2144206838` (`FWP_E_IN_USE`) убиваются конфликтующие процессы (`winws*.exe`, `goodbyedpi.exe`, `byedpi.exe`, `ciadpi.exe`, `tpws.exe`) и останавливаются зависшие службы `WinDivert*`.
- **Автозагрузка, иконка без обводки и UI (`src/platform/autostart.rs`, `src/main.rs`, `src/platform/icon.rs`, `assets/blokirovka.ico`, `src/ui/{home,vpn,zapret,widgets,mod}.rs`)**:
  - Автозапуск переведён на `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`BLOKIROVKA --silent`) с пробросом тихого запуска через `silent.once` и уважением `StartupApproved\Run` из Диспетчера задач.
  - Убрана светло-серая обводка (`rim_strength = 0.0`) у `app_icon`, `tray_icon` и [assets/blokirovka.ico](file:///d:/BLOKIROVKA/assets/blokirovka.ico).
  - Кнопка «Автоматически» на Обзоре: спиннер при включении/работе и `Icon::Check` в простое; меню `⋮` в VPN открывается строго под кнопкой.

## Свежее: оптимизация sing-box CPU, Fortnite ПОДКЛЮЧЕНИЕ…, честный пинг VPN и полировка UI (01.12, финал)

- **Исправление утечки дескрипторов `WinDivert` и лагов в Fortnite (`vendor/sonicdpi-platform/src/windows.rs`, `src/components/sensor.rs`, `src/core/runtime.rs`)**:
  - `windivert 0.6` не реализует `Drop` для `WinDivert<L>`: `WinDivertClose` вызывается только через `WinDivert::close(CloseAction::Nothing)`. Из-за `self.handle.take()` в `WinDivertInterceptor::close()` и отсутствия `close()` в потоках `sensor-network` / `sensor-flow` все старые WFP-фильтры (включая 23+ штук после подбора профиля) оставались висеть в ядре, вызывая фризы сети/Fortnite и `os error -2144206838` (`FWP_E_IN_USE`).
  - Добавлены явный `handle.close(CloseAction::Nothing)` + `Drop` в `WinDivertInterceptor` и `Sensor` (с ожиданием до 600 мс завершения потоков при `stop()`), а также короткий ретрай (до 4×200 мс) при временном `FWP_E_IN_USE`.
  - В обработчике сенсора (`runtime.rs`) исправлен циклический спам `finland14058.discord.media: мгновенно добавлен в Zapret` каждые 2 с: `to_add` теперь исключает домены из `vpn.split_domains` / `hostlist_exclude` и проверяет покрытие по `domain_matches`.
- **Оптимизация CPU/RAM `BLOKIROVKA-VPN` (`src/components/singbox.rs`, `src/core/runtime.rs`)**:
  - Убрана секция `experimental.clash_api` (HTTP-контроллер на порту `29091` и периодический опрос `/traffic`), подняты `GOMEMLIMIT=28MiB` и `GOGC=60` (исправлен цикл GC-трэшинга при `14MiB`/`GOGC=20`), очистка рабочего набора (`trim_process_memory` / `trim_memory`) перенесена на раз в 60 с только при скрытом окне.
- **Fortnite на входе в катку (`src/components/dpi_native.rs`, `vendor/sonicdpi-engine`, `vendor/sonicdpi-platform`)**:
  - Сброс `UDP/443` QUIC перенесён из общего перехватчика в `sonicdpi-engine` строго для `Target::YouTubeQuic` (`set_drop_youtube_quic`); из `KITTYTUNE_CF_DOMAINS` убран `cloudfront.net`, из `alt11()` убран `TcpMssClampCfg`, а UDP-порт `1400` удалён из перехвата голоса Discord (оставлены `19294..=19344` и `50000..=50100`).
- **Честный пинг VPN и исключения процессов (`src/core/probe.rs`, `src/core/runtime.rs`, `src/components/singbox.rs`, `src/core/config.rs`)**:
  - `direct_tcp_ping` и `socks5_connect_ping` не принимают локальный TUN/TSPU SYN-ACK (`< 22` мс) без замера L7 RTT, а `measure_stream_rtt` отсекает мгновенные локальные отклики/сбросы (`< 8` мс и RST/EOF `< 15` мс). `maybe_ping` при запущенном `sing-box` проксирует пинг через `socks5` (`in-proxy`), если это не `0.0.0.0:0`.
  - Правило `bypass_processes` в `singbox::build_config` при поднятом `tun-in` ставится до `hijack-dns` (плюс правило DNS `local`) без фильтра `inbound` и с нормализацией вариантов регистра (`Antigravity.exe`, `antigravity.exe`, `language_server_windows_x64.exe`, `language_server.exe`).
  - Добавлен параметр `vpn.auto_ping_on_open` (по умолчанию `true`) с автозапуском `PingNow` при открытии вкладки VPN (кулдаун 20 с).
- **UI/UX полировка (`src/ui/{zapret,vpn,tgws,widgets,icons,mod}.rs`, `src/theme.rs`, `src/app.rs`)**:
  - **Zapret**: кнопка `Автоматически` переименована в `Авто`, текущий профиль всегда подсвечен, рабочие профили сортируются от лучшего к худшему (текущий первый).
  - **TgWsProxy**: иконка `Icon::Copy` с подсказкой `"Скопировать ссылку"`, упрощена вкладка настроек (оставлен домен Cloudflare Worker без подсказки и `Локальный порт прокси`).
  - **VPN**: тултип `"Добавить подписку"` на `+`; убраны рамки у пилюль пинга и протокола (`pill_plain`); протокол (`VLESS`) выровнен по фиксированной колонке; на подписке добавлено меню `⋮` (`Поделиться`, `Проверить пинг`, `Удалить подписку`); исправлено обрезание раскрытой карточки страны в `animated_reveal` при `anim >= 0.999`; выровнена ширина карточек в `Маршруты` (`right_to_left` строки ввода + отступ `side_pad` внутри `ScrollArea` со скроллбаром у правого края окна); очищены подписи и переключатели во вкладках `Маршруты` и `Параметры VPN`.
  - Взято на ручную проверку пользователю: реальный CPU/RAM `BLOKIROVKA-VPN` и вход в катку Fortnite, реальный пинг серверов VPN, обход `Antigravity` через `Исключения программ`.

## Свежее: комплексные правки сети, памяти, Fortnite/KittyTune, диспетчера задач и UX/UI (01.12)

- **Статус сети, защита от ложного `NetCause::Isp` и названия профиля (`src/core/runtime.rs`)**:
  - При выключенном интернете (`!self.online`) интервал перепроверки снижен до 4 с даже в простое (`idle`), чтобы плашка «Нет доступа к сети» снималась сразу после восстановления интернета у провайдера.
  - Добавлены `settling_until` (5 с) и `probe_epoch`: быстрые переключения VPN/Zapret/TgWsProxy отбрасывают старые пробы и не вызывают ложную плашку обрыва сети.
  - Запасное отображение имени профиля в `ensure_dpi` берёт реальное имя из `choose_strategy().1` вместо `"выбранный профиль"`.
- **Fortnite, KittyTune и подбор Zapret (`src/components/dpi_native.rs`, `vendor/sonicdpi-engine`, `vendor/sonicdpi-platform`, `src/core/targets.rs`, `src/core/runtime.rs`)**:
  - Диапазон UDP-портов для голоса Discord сужен до Flowseal-набора (`1400`, `19294..=19344`, `50000..=50100`, убраны `3478` и `50101..=65535`), а `drop_quic_udp` фильтрует только длинный заголовок QUIC (`>= 1200` байт) — игровой трафик и матчмейкинг Fortnite больше не перехватываются.
  - Домены SoundCloud / `sndcdn.com` / `cloudfront.net` маршрутизируются на Cloudflare-стратегию с `TcpMssClamp (MSS=536)` для Cloudflare-префиксов; в `targets.rs` для `soundcloud` добавлена проверка `cf-media.sndcdn.com`.
  - В `run_benchmark` исключён `маркер` (`ya.ru`) из отбора `working` и подтягиваются сохранённые `working_strategies` из `LearnedState`: нерабочие профили отсеиваются, кнопка «Показать все» / «Показать рабочие» работает стабильно.
- **Память, иконка и имена процессов в Диспетчере задач (`build.rs`, `src/components/singbox.rs`, `src/core/runtime.rs`, `vendor/sonicdpi-engine/src/flow.rs`)**:
  - В `build.rs` добавлен `VERSIONINFO` (`BLOKIROVKA` для основного exe и `vpn.res` для `BLOKIROVKA-VPN.exe`). `singbox::prepare_vpn_binary` вшивает иконку и `FileDescription = BLOKIROVKA-VPN` в копию через `UpdateResourceW`.
  - Снижены `GOMEMLIMIT=14MiB`, `GOGC=20`, сокращён период `trim_process_memory` (10 с) и `trim_memory` в трее (15 с), а `FlowTable` уменьшена с `65_536` до `4_096` с TTL-очисткой (90 с).
- **UI/UX, тултипы, анимации и чипы доменов (`src/ui/{widgets,home,zapret,vpn,tgws,mod}.rs`, `src/app.rs`)**:
  - Темнее фон карточек (`0x0D0F14`) в `draw_overview_card`, убрана нижняя полоса прогресса (`draw_bottom_strip_progress`), добавлены плавные `fade-in/fade-out` для кнопок и спиннеров (`repair_footer`, `draw_auto_button`, `power_orb`), статус выключенных карточек заменён на `"выключено"` (без `"выключить"` при клике), в заголовке Обзора при работе включённых служб пишется `"работают все службы"`, укорочены статусы под «Автоматически» без `—`.
  - Тултипы убраны с карточек, профилей, серверов, «Автоматически» и «Починить интернет», оставлены только на кнопках-иконках (с мгновенным показом сверху через `instant_tooltip`). Кнопка пинга перенесена в блок подписок/личных серверов; кнопка копирования в `TgWsProxy` использует `round_icon_button_dark`; упрощены вкладки параметров в `VPN` и `TgWsProxy`.
  - Добавлены плавное раскрытие/сворачивание подписок (`animated_reveal`), плавный сброс скролла при смене вкладок (`app.rs`), чипы доменов без круга под `×` с полной красной подсветкой и плавным исчезновением при удалении 1 домена или всей категории (+ задержка `sync_list` на 2 с при сохранении).

## Свежее: честный победитель подбора профиля (30.11, вечер 2)

- **Победитель только из прошедших ВСЕ цели** (`run_benchmark`): раньше при отсутствии
  таковых брался «лучший из сломанных» (Alt8/Alt10 с нулевым YouTube). Теперь
  `winner = None` → профиль не меняется.
- **Приоритет порядку `PROFILES`** (ALT11 первым, как в обычном Zapret); задержка —
  только тай-брейк. Если текущий профиль тоже проходит всё, меняется лишь на более
  приоритетный, а не на «быстрее на 20 мс».
- **Список «рабочие»** — только прошедшие всё, без добивки до трёх.
- **Качество проверки**: обложка YouTube качается телом (GET, ≥64 КБ), таймаут 2.0 с,
  второй тур (YouTube-страница ×2) для прошедших всё, ранний выход, когда YouTube
  не открылся, параллельность 4 → 6.
- Проверено: `cargo test` 84/84, `cargo build --release`.


## Свежее: «работает само — не трогаем» и честный подбор профиля (30.11, вечер)

- **Базовая инфраструктура вне обхода**: `collect_dpi_domains` исключил `Group::Core`
  (google, cloudflare, github) из hostlist Zapret. Именно профили на гугл-доменах
  роняли открывающийся без нас Google (белые экраны без индикатора загрузки).
- **Подбор профиля меряет только трудные цели и по-новому считает**: цели —
  youtube×3 (включая обложки/видео) + discord×2; `crit` (YouTube-семейство по хостам)
  весит ×100 000: профиль с нулевым YouTube (fake7) больше не обыгрывает ALT11.
  Флаги `crit_flags` резолвятся один раз и клонируются в задачу.
- **Discord-оверрайд**: при запущенном клиенте пробы не пишут «не отвечает»,
  даже если Zapret выключен (войс через VPN); условие `dpi Running` снято.
- Проверено: `cargo test` 84 passed / 0 failed, `cargo build --release`.


- **Свежие правки UX/UI (30.11, день — этап 2)**:
  - Сайдбар и заголовок (`app.rs`, `widgets.rs`): в `TopBottomPanel`/`SidePanel` отключены встроенные разделители `.show_separator_line(false)`, единая граница рабочей зоны рисуется со скруглённым внутренним углом (`r = 14 px`) в `CentralPanel` и плавно следует за `nav_width`; квадратные подложки `32×32` за иконками сделаны без внешней обводки, у активного пункта панели зелёный текст (`theme::accent()`), а в свёрнутом режиме тултип названия показывается мгновенно прямо над иконкой.
  - Сворачивание/ресайз без рестарта (`app.rs`, `runtime.rs`): добавлена `Command::SaveUiLayout` — `toggle_nav` и `track_window` больше не шлют полный `SaveConfig` и не перезапускают VPN/Zapret.
  - Карточки и кнопки (`home.rs`, `widgets.rs`, `settings.rs`): «Автоматически» опущена ниже (`AUTO_GAP = 34.0`) и без внешней обводки, увеличен размер иконок в «Автоматически» и «Починить интернет» (`~16 px`), у «Починить интернет» убрана обводка и затемнён фон; обновлены цвета карточек `draw_overview_card` и кнопок, в чистке списков текст сокращён до «Не пользовались».
  - Сброс вкладок (`config.rs`, `runtime.rs`, `app.rs`): убрана память последних подвкладок — при выходе из раздела или перезапуске экрана снова открывается первая вкладка.
  - Поп-ап `+` в `VPN` (`vpn.rs`): при наличии серверов клик по `+` открывает над кнопкой единую цельнокликабельную закруглённую кнопку с крупной иконкой вставки и подписью «Из буфера обмена».

## Свежее: реальный пинг VPN, автооткат, конфликты, обновления программ и редизайн Настроек/VPN (30.11, день)

- **Реальный пинг VPN-серверов (`core/probe.rs`)**:
  - В `tcp_ping_direct` резолв DNS вынесен до цикла попыток и считается медиана из 3 замеров; при локальном SOCKS `in-direct` (или быстром локальном SYN <3–5 мс для внешнего узла) `measure_stream_rtt` выполняет 1-RTT TLS ClientHello к удалённому серверу вместо измерения `~1 мс` до локального цикла `sing-box`.
- **Чистый журнал и TgWsProxy (`components/process.rs`, `core/runtime.rs`, `ui/logs.rs`)**:
  - Убран фоновый шум `sing-box` (`using outbound/direct[direct]` / `inbound/tun[tun-in]: process` таймауты/сбросы) и в `process.rs` (понижен до `debug!`), и из UI-журнала `drain_lines`.
  - В `poll_tg_health` исправлены ложные срабатывания зависания медиа при idle keepalive-пакетах (требуется реальная передача `>= 8 КБ` без ответа 15 с), а сообщение заменено на `Обновление медиаканалов TgWsProxy` (`Info`). В `ui/logs.rs` для авто-действий добавлен выделенный закруглённый бейдж `АВТО` (`widgets::auto_log_badge`) и убрана нижняя подсказка про секреты.
- **Умный главный экран, Настройки и Автооткат / Конфликты / Обновления (`ui/home.rs`, `ui/settings.rs`, `core/runtime.rs`, `core/state.rs`, `main.rs`, `platform/winapi.rs`)**:
  - В `home.rs::service_matches_open_app_or_sensor` убраны ложные «Не отвечает Grok / X, Spotify»: сервисы, требующие VPN, никогда не показывают сбой при выключенном VPN и сигнализируют только при реально открытом приложении/сервисе.
  - В `runtime.rs` добавлены:
    - **Автооткат** (`RollbackSnapshot`, `arm_rollback`, `verify_or_rollback`) — перед автоматическими изменениями запоминается рабочая конфигурация и при поломке интернета/ключевых целей происходит возврат назад;
    - **Поиск конфликтов** (`resolve_rule_conflicts`) — автоматически убирает пересечения `hostlist_extra` / `hostlist_exclude`, `split_processes` / `bypass_processes`, голосовые домены Discord из split VPN и дубли `split_domains` / `hostlist_extra`;
    - **Автообнаружение обновлений** (`LearnedState.app_versions`, `winapi::watched_app_executables`, `poll_app_updates`) — отслеживает `size:mtime` бинарников (`Discord`, `Telegram`, `AyuGram`, `Spotify`, `KittyTune`, браузеры) и при обновлении пересинхронизирует правила.
  - Переработаны `Настройки` (`Основное` и `Журнал`, без `Диагностики`): оставлены переключатели «Выдать права администратора» и «Запускать вместе с Windows» (автоматически включает `Auto`), «Чистка списков» (`Давно не пользовались`, кнопки `Авто / 1 день / 3 дня / 7 дней / 14 дней / Никогда`), «Режим Автоматически» (`Интервал проверок`, `Авто / 15 сек / 30 сек / 1 мин / 2 мин`, «Игровой режим · Не тревожит во время игры»).
- **UI/UX и домены (`ui/vpn.rs`, `ui/zapret.rs`, `ui/widgets.rs`, `theme.rs`, `app.rs`)**:
  - В `widgets::card` и `card_tinted` зафиксированы `min_width` и `max_width` по ширине колонки, выровнены правые поля в `app.rs`, а в `theme::install_style` включён видимый неплавающий скроллбар справа (`floating = false`, `foreground_color = true`).
  - В `VPN` «Франция» подтянута ближе к пингу/протоколу и флагу; в `Zapret → Домены` категории отсортированы по убыванию размера (крупнейшие сверху), а общий категоризированный список с поиском вынесен в `categorized_domains_card` и переиспользован в `VPN → Маршруты → Домены в VPN`.

## Свежее: быстрый пул CF WS для TgWsProxy, умный NetCause::Isp, мини-стык панелей и минимум 3 профиля Zapret (30.11, утро)

- **Быстрый `TgWsProxy` без H2-задержек (`tg-ws-proxy-plus/src/{pool,routing,performance}.rs`)**:
  - В `Pool` добавлен прогрев `Key::Cf(dc)` (2–4 готовых `wss://` WebSocket-канала через Cloudflare с `ws://` фолбэком): чаты, стикеры и медиа берут готовое соединение из пула мгновенно.
  - В `Routing::choose` и `Metrics` приоритет отдан прямому `CF WebSocket` (`140`) выше `H2` (`260`) и мёртвого `149.154.167.220`, чтобы избегать 2-секундного `H2 HEAD /api` preflight и RPC-задержек.
- **Умный анализ причин обрыва (`runtime.rs`, `app.rs`)**:
  - В `NetCause` добавлены `Isp` («нет выхода в интернет на стороне провайдера (роутер подключён)») и `Captive` (captive-портал / заглушка провайдера). `detect_cause` проверяет живой локальный интерфейс `current_id()`, доступность `1.1.1.1` (отделяя чистый сбой `Dns`), маркеры заглушки и внешний таймаут провайдера вместо «причина не определена».
- **Бенчмарк Zapret (`runtime.rs`)**:
  - Цели внутри одного профиля теперь проверяются последовательно с одного изолированного `local_port` (устранена гонка `WSAEADDRINUSE` на 5 сокетах сразу); в список рабочих профилей гарантированно включается минимум 3 лучших кандидата.
- **UI (`home.rs`, `app.rs`, `widgets.rs`, `vpn.rs`)**:
  - Кнопка «Починить интернет» возвращена к нижней кромке (без сдвига `Auto` вниз); убрана полоса-стык между верхней шапкой и боковой панелью (линия заголовка идёт только правее `nav_width`, линия сайдбара без вылета вверх).
  - В `VPN → Маршруты` («Домены в VPN» и др.) при 1–3 строках `ScrollArea` не создаётся, а при >3 строках задан `.min_scrolled_height(114.0)` — всегда видно минимум 3 полные строки.

## Свежее: фикс TgWsProxy без VPN (`ws://` фолбэк), голос/Orbs Discord, KittyTune и UI (30.11, ночь 6)

- **`TgWsProxy` без VPN (`tg-ws-proxy-plus`, `tgws.rs`, `runtime.rs`)**:
  - Убран сломанный TCP-сплит `SplitClientHello` в `network.rs` (мешавший `sonicdpi`/`schannel` и дававший таймаут `CF WS`/`CF H2`); сокращён таймаут подключения (`4 с` в `network.rs`, `3 с`/`150 мс`/`5 с` в `routing.rs`).
  - Добавлен автоматический фолбэк `Kind::WebSocketPlain` (`ws://kws{dc}.{cf_domain}/apiws` поверх шифрованного MTProto), приоритет `CF H2`/`CF WS` выше мёртвого `149.154.167.220` при включённом `cfproxy`, и расширена проверка `tgws::upstream_direct_ok`.
  - Убрана точка из статуса `Быстрый Cloudflare` (`tg_status_detail`).
- **Discord (голос/демка отдельно от Orbs/магазина), автоподбор Zapret на старте и `KittyTune` (`singbox.rs`, `runtime.rs`)**:
  - В `singbox::build_config` в раздельном режиме добавлены приоритетные правила `direct` для `discord.media`, `discordapp.net`, `discord.gg` и UDP-трафика `Discord*.exe`; `discord.gg`/`gateway.discord.gg` убраны из `DISCORD_VPN_DOMAINS` и вычищаются при старте `sanitize_split_domains`, поэтому голос и демка идут напрямую через Zapret, а магазин и задания Orbs — через VPN.
  - В `Engine::tick` добавлен однократный фоновый автоподбор лучшего профиля Zapret (`boot_bench_done`) через 2 с после старта Zapret в `Auto`.
  - В `runtime.rs` общие `KITTYTUNE_DOMAINS` + `hot_add_dpi_domains`: аудио-домены SoundCloud/`sndcdn`/`lyrics`/`deezer` при старте и работе `KittyTune.exe` выводятся из `hostlist_exclude` и горячо добавляются в Zapret.
- **UI и анимации (`icon.rs`, `widgets.rs`, `theme.rs`, `app.rs`, `home.rs`, `vpn.rs`, `zapret.rs`)**:
  - Убраны дубль пинга в строке сервера VPN, обводка иконки слева сверху (`rim_strength = 0.0`) и обводка/яркая квадратная подсветка кнопок сайдбара (включая `Обзор`); ширина развёрнутого сайдбара уменьшена до `180 px` с плавной cubic-анимацией.
  - В `VPN → Маршруты` исправлены `allocate_ui_with_layout` по высоте `control_height()` и `.min_scrolled_height(0.0)` (убрано огромное пустое окно в «Исключениях» и перекрытие в «Доменах», область «Домены в VPN» расширена до `240 px`); в герое VPN «Франция», пинг и протокол подняты и сближены; в `Обзор` кнопки возвращены выше (`AUTO_GAP = 18`, заголовок выключенных карточек — `включить`).
  - В `Zapret → Домены` полю «Поиск» задан постоянный `Id` и зарезервирован слот под кнопку очистки + сброс по `Esc` — фокус больше не теряется при вводе первой буквы или стирании текста.

## Свежее: TgWsProxy без VPN (TCP-сплит ClientHello), стабильный Discord, перенос чипов и анимации UI (30.11, ночь 5)

- **`TgWsProxy` без VPN на уровне TCP/Zapret (`tg-ws-proxy-plus/src/network.rs`, `dpi_native.rs`, `tgws.rs`)**:
  - В `Network::stream` и `Network::h2_stream` (`tg-ws-proxy-plus`) добавлена обёртка `SplitClientHello`, которая при `TCP_NODELAY` режет первый TLS ClientHello на 2 TCP-сегмента (`5` байт заголовка + остаток с SNI), чтобы Cloudflare-зеркала `kws2.*.co.uk` проходили ТСПУ без VPN и даже без прав администратора.
  - В `dpi_native::build_profile` домены из `cfproxy-domains.txt` автоматически добавляются в `profile.targets.sni_patterns` с типом `Target::DiscordCloudflare`, а `tgws::upstream_direct_ok` проверяет CF-зеркала через `Network::h2_stream` со сплитом вместо сырого `reqwest`.
- **Ложное «Не отвечает Discord» (`targets.rs`, `runtime.rs`)**:
  - В `targets.rs` вторая цель Discord (`gateway ws`) переведена на `tcp("gateway ws", "gateway.discord.gg", 443)`, а в `drain_probes` при запущенном `Discord.exe` под активным `Zapret` одиночные сбои HTTP-пробы при проходящем трафике или второй цели не выставляют статус падения Discord.
- **UI/UX и анимации (`widgets.rs`, `home.rs`, `vpn.rs`, `zapret.rs`, `tgws.rs`, `settings.rs`)**:
  - В `widgets.rs`: общий тёмный стиль кнопок `dark_button_colors`, плоская кнопка без обводки и градиента `flat_action_button` для «Импорт», плавная смена подвкладок `tab_transition` во всех разделах (`VPN`, `Zapret`, `TgWsProxy`, `Настройки`), серый приглушённый плейсхолдер «Поиск» (`styled_text_edit`), центрирование текста/иконки чуть ниже середины во всех обзорных карточках (`draw_overview_card`), а также детерминированный построчный перенос чипов `wrap_tag_chips_close` (используется и в «Прочие» в `Zapret → Домены`, и во всех списках `VPN → Маршруты`).
  - В `home.rs`: уменьшены иконки в «Автоматически» и «Починить интернет» (`10–11.5 px`), плашка статуса под «Автоматически» опущена чуть ниже и упрощена.
  - В `vpn.rs`: пинг и протокол вынесены аккуратной строкой прямо над страной с увеличенным отступом от «Отключено»; блок добавления по `+` раскрывается через `animated_reveal`; поля ввода в «Маршрутах» очищены от подсказок и выровнены по высоте с кнопкой `38 px`.
  - В `zapret.rs` и `tgws.rs`: категории доменов раскрываются через `animated_reveal` с ровным столбцом `×`, а меню клиентов `Добавить в Telegram` плавно выезжает вверх с fade-анимацией.

## Свежее: быстрые пробы на старте, единый стиль тёмных кнопок, выездная плашка и домены Zapret (30.11, ночь 4)

- **Быстрые пробы на старте и прогрев VPN для ChatGPT / Gemini (`probe.rs`, `runtime.rs`)**:
  - Уменьшены таймауты HTTP/TCP в `probe.rs` (`connect_timeout = 2 с`, `timeout = 3 с`), а в `spawn_probe` пути `System` / `Proxy` / `Direct` выполняются параллельно через `tokio::join!`.
  - На самом первом запуске `maybe_probe` проверяет только быстрые базовые/критичные цели (~1–2 с) вместо полного каталога из 17 сервисов, а `Engine::new` при активном `Auto` и открытом браузере (или AI-доменах в `split_domains`) сразу поднимает split VPN с `vpn_demand_until = 240 с`.
  - Строка статуса при перезапуске TgWsProxy заменена на «Перезапускаю TgWsProxy».
- **Обзор, сайдбар, VPN, Zapret, TgWsProxy и домены (`widgets.rs`, `home.rs`, `tgws.rs`, `vpn.rs`, `zapret.rs`, `app.rs`, `ui/mod.rs`)**:
  - Убраны градиенты с карточек «Подключено» (`card_hero`) и кнопки «Автоматически» (`draw_auto_button`).
  - Иконки всех разделов левой панели (`nav_item_animated`) заключены в мягкие квадраты `32×32`, а иконкам карточек Обзора, VPN и TgWsProxy (`draw_overview_card`) возвращён чистый вид без квадратов.
  - Из-под кнопки «Автоматически» плавно выезжает вниз и задвигается обратно тёмный прямоугольник статуса; кнопка «Починить интернет» уменьшена (`236×40`), опущена к низу, без стрелки справа, с иконкой слева по центру и текстом ровно по центру.
  - Тёмные кнопки в `TgWsProxy` («Добавить в Telegram» + копирование `38×38`), `Zapret` («Подобрать лучший» + диагностика `38×38`) и `VPN` (`+` и пинг `38×38`) выровнены к одному стилю (`theme::field()` + `theme::stroke()`). Убраны подпись `Cloudflare` в `TgWsProxy` и подсеть в `Zapret`.
  - В `Zapret → Домены`: поиск с серой подсказкой «Поиск» вынесен справа от счётчика без наезда на «По умолчанию»; все категории по умолчанию свёрнуты, слева от имени — стрелка раскрытия, крестик удаления стоит сразу за количеством доменов, чипы доменов скруглены (`RADIUS_PILL`) без выделения текста (`selectable(false)`) и с переносом на новые строки; вертикальное перетаскивание окна ЛКМ убрано.

## Свежее: Discord демка/войс, авто-домены KittyTune, чистый sing-box, пинг и UI (30.11, ночь 3)

- **Discord войс/демка и `KittyTune.exe` (`sonicdpi-engine`, `sonicdpi-platform`, `dpi_native.rs`, `sensor.rs`, `runtime.rs`)**:
  - В `sonicdpi-engine/src/target.rs` (`looks_like_discord_rtp`) добавлено распознавание видео- и screen-share RTP (`PT 96..=127`), `RTCP` (`200..=209`) и `STUN` (`0x2112A442`), а диапазон UDP-портов расширен до `50000..=65535` (+ `3478`, `19294..=19344`). В `sonicdpi-platform/src/windows.rs` UDP-перехват ограничен только `outbound`, чтобы входящий голосовой/видео поток не тормозил через user-space.
  - Для `KittyTune.exe` (`sensor.rs`, `runtime.rs`): ускорен таймаут стагнации запроса (`1400 ms`), события `BlockKind::Demand` не отбрасываются во время `settling`, а любые новые домены, которые требует `KittyTune.exe` (или `Discord`), мгновенно добавляются в Zapret с горячей инъекцией (`add_domains`) и сбросом необработанного сокета.
- **`sing-box` без лишних ошибок и прямой пинг при TUN (`singbox.rs`, `probe.rs`, `runtime.rs`)**:
  - TUN MTU снижен до `1400`; рутинные таймауты `outbound/direct[direct]` понижены до `LogLevel::Info` в `drain_lines`, а реальные таймауты `[proxy]` инициируют автопереключение сервера (`failover_vpn_server`).
  - В `probe::tcp_ping_direct` и `Engine::maybe_ping` при активном `sing-box` TUN пинг измеряется напрямую через локальный SOCKS `in-direct` (`outbound/direct`), а не очищается в «—».
- **UI Обзора, сайдбара, VPN, Zapret, TgWsProxy и Настроек (`widgets.rs`, `home.rs`, `vpn.rs`, `zapret.rs`, `app.rs`)**:
  - **Обзор и сайдбар**: убраны заголовок «СОСТОЯНИЕ СЕТИ» и точка `·` после «все службы работают» (заменена широким пробелом); кнопка «Автоматически» опущена ниже (`AUTO_GAP = 30`), высота `40 px` с иконкой по левому краю (`11 px` отступы сверху/слева/снизу) и точным центром текста; карточки Обзора сделаны монотонными (без градиента) с уменьшенными иконками внутри квадратов (`34×34`); иконки «Настройки» и «Свернуть/Развернуть» тоже в квадратах.
  - **VPN**: убраны надпись `sing-box` рядом с «Подключено» и дублирующий блок «Режим работы» во вкладке «Маршруты»; кнопки `+` и пинг (`round_icon_button_dark` с чёрным фоном) перенесены в правый верхний угол «Подключено»; пинг показывается сразу справа от страны; в списке серверов увеличен левый отступ иконки и текста (`22 / 44 px`).
  - **TgWsProxy**: кнопка «Добавить в Telegram» получила чистый чёрный фон и белый текст (`widgets::dark_action_button`).
  - **Zapret → Домены**: поиск перенесён справа от счётчика `101` без текста-заглушки; все однострочные поля ввода (`styled_text_edit`) выровнены по высоте кнопок; блок «Прочие» прокручивается горизонтально колёсиком и зажатой ЛКМ с инерцией без прокрутки страницы.
  - **Настройки**: флажки `widgets::check` используют `Icon::Check` без круга.

## Свежее: IPv4-first для TgWsProxy, потоковый честный подбор Zapret, мгновенный Auto и UI-полировка (30.11, ночь 2)

- **`TgWsProxy` без бесконечной загрузки и ложного VPN (`tg-ws-proxy-plus/src/network.rs`, `routing.rs`, `src/components/tgws.rs`, `src/core/runtime.rs`)**:
  - Найдена причина зависания Cloudflare-транспорта без VPN: мёртвый IPv6 у провайдера вызывал 21-секундное ожидание на `TcpStream::connect` до 5–8 с таймаута. Добавлен IPv4-first `connect_tcp_happy` (`1800 ms` на адрес, IPv4 перед IPv6) в `Network::tcp` и `tcp_via_upstream`; увеличен срез зеркал Cloudflare (`6 → 10`); в `tgws::upstream_direct_ok` зонд идёт по IPv4 на `https://kws2.{domain}/apiws`.
  - В `Engine::ensure_tg` убран устаревший перевод на VPN по `tg_direct_ok == Some(false)` (осталась только временная 120 с страховка медиа при реальном зависании после `refresh_media()`).
- **Быстрый старт Zapret / Discord / Telegram / KittyTune и чистый GitHub (`runtime.rs`, `sensor.rs`)**:
  - В `Engine::new` при активном `Auto` и запущенном браузере / Discord / KittyTune (или Telegram) сразу прогревается Zapret / TgWsProxy ещё до первых проб.
  - Опрос `poll_running_apps` и тикер движка ускорены до `350 ms`, при появлении Telegram/Discord/KittyTune сбрасываются `retry_at`, `tg_verify_deadline` и `cooldown_until`. Расширен набор доменов KittyTune (`cf-media.sndcdn.com`, `api-v2.soundcloud.com`, `soundcloud.cloud`, `lrclib.net`, `musixmatch.com`, `dzcdn.net`, `deezer.com`).
  - Сенсор (`apply_block_event`) разворачивает одиночный домен в полную экосистему (`expand_ecosystem_domains`) и добавляет всю группу в Zapret; добавлена защита `is_no_vpn_escalate_domain` для `github*` / `githubusercontent*` / `steam*` + мягкие пороги `sensor.rs` (`HANDSHAKE_TIMEOUT = 1350 ms`, `REQUEST_STALL_TIMEOUT = 3500 ms`), чтобы GitHub не улетал в VPN.
- **Честный потоковый подбор Zapret и фильтрация нерабочих профилей (`runtime.rs`, `zapret.rs`)**:
  - `run_benchmark` использует `FuturesUnordered` и обновляет `BenchView.done` и `working` в реальном времени **по одному профилю**.
  - Проверка расширена на `redirector.googlevideo.com/generate_204`, `www.youtube.com/generate_204`, `i.ytimg.com` с проверкой `HTTP/`-ответа; победителем выбирается профиль только среди прошедших **все** цели.
  - Нерабочие профили скрываются автоматически после теста (доступна кнопка «Показать все (23)» / «Только рабочие»).
- **UI Обзора, Zapret, TgWsProxy и прокрутка (`widgets.rs`, `home.rs`, `zapret.rs`, `tgws.rs`, `app.rs`, `ui/mod.rs`)**:
  - В `widgets::card_hero` применён точный горизонтальный градиент с кнопки «Автоматически» (`0.04 → 0.26`), а с самой кнопки «Автоматически» убрана обводка.
  - На «Обзоре» правый клик по карточкам `VPN` / `Zapret` / `TgWsProxy` открывает соответствующий раздел.
  - В `TgWsProxy` кнопка «Добавить в Telegram» стилизована как тёмная кнопка без обводки (`widgets::dark_action_button`) в пару к копированию.
  - В `Zapret` иконка диагностики (`Icon::Monitoring`) перенесена в героя справа от «Подобрать лучший»; в `Домены` добавлен живой поиск по категориям и доменам, карточка «Добавить домен» с пустым полем ввода, единая категория `SoundCloud` и отдельная категория `Тексты песен` (`lrclib.net`, `musixmatch.com`).
  - В `app.rs` добавлена плавная прокрутка зажатой ЛКМ с инерционным замедлением (кинетический скролл) без перехвата кликов и текстового ввода.

## Свежее: зелёная палитра + градиент, единые карточки, TgWsProxy без VPN, KittyTune и категории (30.11, ночь)

- **Точный логотип, кнопка максимизации и палитра (`src/platform/icon.rs`, `src/platform/winapi.rs`, `src/app.rs`, `src/theme.rs`)**:
  - Левый верхний знак окна (`icon::draw_logo`) рисует кешированную текстуру GPU прямо из `render_logo` — 1-в-1 копию иконки панели задач.
  - Синхронизация `maximized` через Win32 `IsZoomed` (`winapi::is_window_maximized_by_title`), значок «восстановить» рисует два перекрывающихся квадрата; закрытие окна использует Lucide `Icon::Close`.
  - Единый зелёный акцент `#74D696` (тёмная тема) / `#14743B` (светлая) в тон «Обзору».
- **Градиент без пикселизации, единые карточки «Обзора» для VPN/TgWsProxy и меню Telegram (`widgets.rs`, `home.rs`, `vpn.rs`, `zapret.rs`, `tgws.rs`)**:
  - В `widgets::build_gradient_mesh` добавлена внешняя `0.85 px` полупрозрачная AA-кайма — исчезли «лесенки» на кнопках (`Добавить в Telegram`) и карточках `card_hero` (горизонтальный градиент слева тёмный → справа мягкий зелёный для плашек «Подключено» и кнопки «Автоматически»).
  - Общий примитив `widgets::draw_overview_card` (дизайн без рамок, с верхней кромкой, крупной иконкой слева и значком `Check` справа сверху) используется в `Обзор`, `VPN` («Раздельный / Полный туннель / Только прокси») и `TgWsProxy` («Экономный / Оптимальный / Быстрый»).
  - В `VPN` убрана кнопка «Подписка активна», `Icon::Cloud` заменён на `Icon::Globe`.
  - В `Zapret`: все профили переведены на единый английский (`Alt11`, `General`, `Fake1…7`, `Alt12`, `Alt13`, `Alt1…10`, `Soft`, `Split` + «Автоматически»), сетка в 4 колонки, убраны нижний блок «Проверка сервисов» и пилюли «Автоподбор / Вручную». В `Домены` классифицируются домены AI (`Midjourney`, `ChatGPT`, `DeepSeek` и т. д.), сервисов, `KittyTune`, `Telegram/ExteraGram`, `Alibaba/Apple` — плюс усилена чистка мусорных стартовых проб Chrome в `sanitize_split_domains`.
  - В `TgWsProxy`: убраны пилюли «Авто / Cloudflare»; при нажатии «Добавить в Telegram» компактный поп-ап над кнопкой показывает найденные установленные клиенты (`Telegram`, `ExteraGram`, `AyuGram`, `Kotatogram`, `Unigram`).
- **Починка `KittyTune.exe` и `TgWsProxy` без постоянного VPN (`gamemode.rs`, `tg-ws-proxy-plus`, `runtime.rs`)**:
  - `KittyTune.exe`, `Spotify.exe`, `AyuGram/ExteraGram/Kotatogram` добавлены в `gamemode::NOT_GAMES`, чтобы полноэкранный/безрамочный плеер не усыплял `Auto` и сенсор под предлогом «игрового режима»; при запуске `KittyTune.exe` автоматически добавляются домены SoundCloud/CloudFront/Lyrics и активируется Zapret.
  - В `tg-ws-proxy-plus` (`network.rs`, `routing.rs`) `upstream_socks` используется только как запасной маршрут для `media`-потоков (`!init.media` и Cloudflare H2/WS не выключаются), а в `poll_tg_health` прокси работает штатно без VPN; при реальном зависании медиа сперва вызывается `refresh_media()`, и только при повторном сбое ставится временная страховка `tg_media_vpn_until` (120 с) с автоматическим возвратом.

## Свежее: бирюзовый акцент, логотип, единые чипы, выбор клиента Telegram, KittyTune и TgWsProxy без VPN (29.11, ночь 4)

- **Акцент и анимация («Обзор» и тема) (`src/theme.rs`, `src/platform/icon.rs`, `src/app.rs`, `src/ui/home.rs`)**:
  - Убран фиолетовый акцент (`#AAB8FF` / `#4B5BD6`): замещён на гармонирующий с зелёным `#74D696` мягкий изумрудно-бирюзовый акцент (`#5EDFC6` в тёмной теме, `#0E7666` в светлой; тесты контрастности WCAG AA `theme::tests` проходят).
  - Перерисован `icon::draw_logo` в `20×20` шапки (`app.rs`): симметричный корпус, прямое левое плечо дужки и ровная скважина по центру.
  - Статус под кнопкой «Автоматически» в `home.rs` теперь плавно появляется и затухает (`animate_bool_with_time` + кеш последнего текста/цвета).
  - Клик по карточкам Обзора и выключение отдельного модуля во вкладках больше не выключают режим «Автоматически»; в `Engine` добавлены ручные флаги паузы `manual_mute_vpn/dpi/tg` (сбрасываются при ручном включении модуля или перевключении `Авто`).
- **`TgWsProxy`, `sing-box` RAM, `Zapret` и `KittyTune` (`tgws.rs`, `runtime.rs`, `dpi_native.rs`, `winapi.rs`, `sensor.rs`)**:
  - `tgws::upstream_direct_ok(direct_port, use_cfproxy)`: при включённом `use_cfproxy` проверяются не только `149.154.167.220:443`, но и Cloudflare WS-зеркала из `tg_ws_proxy_plus::routing::Domains`, чтобы прокси не падал в «Через VPN», пока Cloudflare доступен напрямую.
  - `sing-box` (`blokirovka-vpn.exe`): снижен `GOMEMLIMIT` (`48MiB → 26MiB`), `GOGC` (`50 → 35`) и добавлен периодический `trim_process_memory(vpn_pid)` каждые 25 с даже при открытом окне.
  - Все 23 профиля Zapret (`dpi_native::PROFILES`) приведены к единому русскому именованию (`Альт 1…13`, `Базовый`, `TLS Авто 1…4`, `Фейк 1…3`, `Мягкий`, `Мультисплит`).
  - В `winapi::AppFlags`, `sensor.rs` и `runtime.rs` добавлено распознавание `KittyTune.exe`: снижение порога запроса стагнации до `48` байт (`4 КБ` ответа для сброса таймера), авто-добавление `soundcloud.com`, `sndcdn.com`, `cloudfront.net` и пробуждение Zapret/VPN при проблемах аудиопотока.
- **Экраны `VPN`, `Zapret`, `TgWsProxy` (`widgets.rs`, `vpn.rs`, `zapret.rs`, `tgws.rs`)**:
  - Общий виджет `widgets::tag_chip_close` (без запятых, с крестиком `×`) использован и в `Zapret → Домены`, и в `VPN → Маршруты`; в `Zapret → Домены` некатегорийные домены больше не висят над категориями, а группируются по известным сервисам (`CloudFront`, `VK`, `Firefox`, `CDN`) и в `Прочие`.
  - В `Zapret` заголовок профилей упрощён до `Профили` (убран подзаголовок), а кнопка `Сброс QUIC (UDP 443)` убрана из пилюль героя.
  - В `TgWsProxy` кнопка `Icon::Share` убрана из вкладок, кнопка «Добавить в Telegram» и круглая кнопка копирования (`Icon::Paste`) вынесены в героя, при нажатии «Добавить в Telegram» показывается выбор найденных клиентов (`AyuGram`, `Telegram Desktop`, `Kotatogram`, `Unigram` или `tg://`), а под героем размещены три карточки режимов (`Экономный`, `Оптимальный`, `Быстрый`) как на «Обзоре».
  - Сокращены строки статистики в шапках (`Целей: {} · Трафик: {}`, `Ошибок: {} · Трафик: {}`, `Восстановлено: {} · Трафик: {}`).

## Свежее: оптимизация sing-box CPU, кнопка крестика, статистика в шапке, единый список доменов и TgWsProxy (29.11, ночь 3)

- **Оптимизация `blokirovka-vpn.exe` (`sing-box`) (`src/core/runtime.rs`)**:
  - Причина ~30% нагрузки ЦП в простое — жёсткий лимит `GOMEMLIMIT=10MiB` / `GOGC=10` при живом heap ~30–50 МБ (вечный цикл сборки мусора Go) и переоткрытие HTTP-стрима `clash-api :29091/traffic` каждые 6 с. Исправлено на `GOMEMLIMIT=48MiB`, `GOGC=50` и одно постоянное соединение `/traffic`.
  - Встроенное Rust-ядро (`vpn_native`) работает для локального прокси (`Только прокси`, без TUN/REALITY/WS/WireGuard); `Раздельный` / `Полный туннель` (TUN) и VLESS+REALITY используют `sing-box` (`blokirovka-vpn.exe`).
- **Надёжное закрытие по крестику в трей и тримминг RAM (`src/app.rs`, `src/platform/winapi.rs`)**:
  - Добавлен синхронный `winapi::hide_window_by_title` + `hide_frames = 3` при нажатии крестика (решает гонку `winit` с асинхронным `Visible(false)`); пауза `schedule_trim` сокращена до 350 мс (`5 с` бездействия в окне).
- **Единая кнопка-орб, статистика в шапке и чистые счётчики (`widgets.rs`, `vpn.rs`, `zapret.rs`, `tgws.rs`)**:
  - Кнопка `widgets::power_orb` вынесена в общий примитив и добавлена в `TgWsProxy`; `stats_strip` убраны — одна строка статистики вынесена прямо в подзаголовок `screen_header`.
  - В `Zapret` и `TgWsProxy` убран общий мусорный счётчик `sensor_hits` («700/800»): Zapret показывает только реальные `stats.zapret_errors`, TgWsProxy — `stats.tg_media_fixes`.
  - В `Zapret → Домены` удалена отдельная группа «Свои домены»: домены из `hostlist_extra` распределяются по подходящим категориям или идут прямо в общем списке «Домены».
- **Понятный режим TgWsProxy, точный 1с-таймер Обзора, адаптивный «Авто» и анимация вкладок (`config.rs`, `home.rs`, `settings.rs`, `app.rs`, `runtime.rs`)**:
  - `TgWsProxy` показывает и авто-подстраивает понятный режим (`Экономный` / `Оптимальный` / `Быстрый`) при `tg.auto_mode = true` вместо «порт 1443».
  - В `Snapshot` добавлен `last_probe_at: Option<Instant>`: счётчик «проверено X с назад» в `home.rs` тикает ровно по секундным границам.
  - Для интервала проверок (`interval_secs = 0`, адаптивно 15/45 с) и авто-чистки списков (`auto.auto_cleanup = true`, разовые сайты чистятся через сутки, редкие 3 дня, частые 7 дней) добавлен режим **«Авто»** в Настройках.
  - В `App::content` добавлена плавная 140 мс анимация смены вкладок (лёгкий сдвиг + прозрачность).

## Свежее: правки поверх «Авто по требованию» (29.11, ночь 2)

- **Синхронизация списков UI ↔ движок** (`app.rs::content`, `runtime::Snapshot`): черновик
  интерфейса теперь каждый кадр обновляется из снимка по движковым спискам
  (`split_*`, `bypass_*`, `hostlist_*`, в снимок добавлены `hostlist_extra/exclude`).
  Раньше сохранение настроек затирало домены, добавленные сенсором, а вкладка их не показывала.
- **Сенсор дешевле**: пустые ACK отсечены в самом фильтре WinDivert
  (`tcp.PayloadLength > 0 or tcp.Rst or tcp.Syn or tcp.Fin`; имена полей сверены с
  `windivert-sys`, тест `windivert_compiles_network_and_flow_filters` проверяет компиляцию).
- **Счётчики байтов сенсора**: `FlowTable` копит payload в `Arc<AtomicU64>`, движок
  забирает в `stats.zapret_traffic` (`sensor::start` принял второй параметр).
- **Статистика сеанса** (`SessionStats` в снимке): полоска `stats_strip` в шапках
  VPN («целей переведено», «прошло через VPN»), Zapret («блокировок поймано»,
  «доменов добавлено», «прошло через обход») и TgWsProxy («зависаний поймано»,
  «загрузок восстановлено», «через прокси»). Трафик VPN — из clash-api sing-box
  (`experimental.clash_api :29091`, задача `ensure_vpn_traffic_task`, гасится поколением);
  трафик TgWsProxy — дельты `Handle::stats()`.
- **Хронология Auto**: `set_auto_action` (заменил 24+10 присваиваний `auto_action`)
  пишет в `auto_log` (80 записей, в снимке); карточка «Хронология Auto» в
  Диагностике (`services.rs`); в журнале фильтр «только действия Авто» и метка
  «АВТО» вместо источников auto/sensor.
- **Авто-чистка списков**: `cfg.auto.cleanup_days` (0 = выкл, по умолчанию выкл),
  комбо в Настройках; `sweep_lists` удаляет из `hostlist_extra`/`split_domains`/
  `split_ips` только то, что Auto добавил сам (`auto_lists`, метки использования
  по Demand-доменам и IP-событиям).
- **Undo доменов Zapret**: удаление и так обратимо (домен уходит в «скрытые»);
  добавлен тост-подсказка с числом убранных.
- **Мёртвый код**: из `widgets.rs` удалены `dim, mode_label, nav_item, nav_section,
  page_header, pill_button, power_button`.
- Проверено: `cargo check` без предупреждений, `cargo test` 80 passed / 0 failed,
  `cargo build --release`, `--check` (sing-box check ок).
- Грабли: при массовых заменах в Rust через sed/python — edition 2024 reserves `gen`,
  `impl Into<String>` не принимает `"...".into()` (неоднозначность), у WinDivert-фильтра
  поля `tcp.Syn/Fin/Rst/PayloadLength` (не `FlagSyn`). Бэкап рабочей версии до правок:
  `%TEMP%/blokirovka-backup-*/worktree.patch`.


Доводка для следующей модели/разработчика. Здесь только то, что нельзя быстро понять из кода.

## Свежее: Happ-стиль Zapret, чистые категории доменов без запятых и удаление вкладки «ИИ» (29.11, ночь)

- **UI Zapret (`src/ui/zapret.rs`, `src/ui/mod.rs`)**:
  - На вкладке `Обход` добавлена круглая кнопка-орб питания в стиле Happ (как в `VPN`) со статусом `Подключено`/`Отключено`, текущим профилем (`Alt 9` и т.д.) под статусом и встроенными пилюлями (`Автоподбор`, `Вручную`, `Сброс QUIC`).
  - Убрана вкладка `ИИ` в `Zapret` (остались `Обход` и `Домены`).
  - Вкладка `Домены` переработана: сверху `Добавить домен в Zapret`, ниже единая карточка `Домены` с категориями (справа крестик `Icon::Close` удаляет всю категорию), под ними домены без запятых со своим крестиком `Icon::Close` на каждый домен; карточка `Исключённые домены` удалена.

## Свежее: медиа в Telegram (CF H2), Speedtest (:8080/live-обновление) и Antigravity bypass (29.11, ночь)

- **Telegram-медиа (видео/стикеры/GIF/голосовые) и защита сокетов (`tg-ws-proxy-plus`, `tgws_native.rs`, `sensor.rs`, `runtime.rs`)**:
  - Исправлен `h2_max_connections = 3` (ранее значение `4` не проходило `Config::validate()`, допустимо `1..=3`, и `TgWsProxy` не поднимался на `:1443`), окна `h2_stream_window_kb=1024`, `h2_connection_window_kb=4096`, `max_connections=512`; добавлен тест `tgws_native::tests::default_config_validates` и логирование ошибок старта `ensure_tg`.
  - В `tg-ws-proxy-plus/src/routing.rs` для потоков `init.media == true` при активном CFProxy без upstream SOCKS приоритет отдан Cloudflare H2/WS перед прямым DC IP (TSPU часто режет именно скорость медиа, пропуская мелкие чаты).
  - Сброс DC-сокетов `Telegram` в `runtime.rs` теперь выполняется только для подтверждённого Telegram-клиента (`sensor::is_telegram_process`), чтобы гонка `pid=0` не обрывала соединения `blokirovka-vpn.exe` и `TgWsProxy`.
- **Speedtest и живое обновление доменов (`targets.rs`, `sensor.rs`, `sonicdpi-engine`, `runtime.rs`)**:
  - В каталог добавлен сервис `speedtest` (`speedtest.net`, `cdnst.net`, `ooklaserver.net`), в `sonicdpi-engine::TargetSet` добавлен разбор HTTP `Host:` (порт `8080`), в `sensor.rs` добавлено снятие суффикса `.cdn.cloudflare.net` (`normalize_sensor_domain`).
  - В `ensure_dpi` смена списка доменов (добавление/эскалация) вызывает горячее `handle.update_domains(&domains)` без перезапуска WinDivert; `QuicStall` при включённом `block_quic` больше не триггерит эскалацию в VPN.
- **Antigravity под VPN (`config.rs`, `singbox.rs`, `sensor.rs`, `runtime.rs`)**:
  - В `bypass_processes` добавлен реальный бэкенд-процесс `language_server.exe` (с миграцией на старте), правило `process_name -> direct` поставлено **до** `hijack-dns`, а `antigravity*` и `language_server*` добавлены в `sensor::is_ignored_process`.

## Свежее: исправление WinDivert-фильтра (Invalid parameter) и цикла профилей Zapret (29.11, ночь)

- **Валидный WinDivert-фильтр (`vendor/sonicdpi-platform/src/windows.rs`)**:
  - Убрано отрицание составного выражения `!((outbound ...))` (вызывало `Invalid parameter (поз. 102)` в WinDivert 2.2) — исключение портов `61500..=61563` переписано через диапазоны внутри TCP/UDP-веток и покрыто тестом `windivert::validate_filter`.
- **Защита от вечного перебора профилей (`src/core/runtime.rs`)**:
  - При ошибке открытия WinDivert (`is_dpi_driver_error`) стратегии больше не перебираются; `rotate_strategy` ограничен одним кругом (`PROFILES.len()`) и не сбрасывает backoff `retry_at`.
  - При выключении Авто (`cmd_set_auto(false)`) авто-поднятые Zapret/VPN останавливаются сразу; на старте `auto_*_active` подхватывает состояние Авто из `config.toml`, чтобы неиспользуемые модули засыпали.

## Свежее: Авто по требованию, быстрый сенсор (Kotlin/8080/TgCalls), Happ-UI VPN и домены Zapret (29.11, вечер)

- **Авто строго по требованию (`runtime.rs`)**:
  - Включение режима «Авто» больше не держит Zapret и VPN постоянно включёнными на пустом рабочем столе.
  - Движок держит лёгкий пассивный сенсор и поднимает **Zapret** или **VPN** только при реальной активности сайтов/приложений, которым нужен обход (`dpi_demand_until`, `vpn_demand_until`), уводя неиспользуемый компонент обратно в сон после простоя (сохраняя ручные оверрайды и подпитку трафиком `ActiveConnSnapshot`).
- **Фоновый подбор Zapret без обрыва сети и без лишних скачков ALT (`dpi_native.rs`, `sonicdpi-platform`, `runtime.rs`)**:
  - Живой WinDivert исключает диапазон локальных портов `61500..=61563` (`exclude_local_port_range`); фоновый бенчмарк проверяет профили параллельно через `start_isolated_probe` на уникальных локальных портах `61500 + i`, не выключая активный Zapret.
  - Введён порог прироста / сохранение текущего профиля при эквивалентных результатах, чтобы стратегия не прыгала напрасно (`ALT4 → ALT5 → ...`).
- **Детект блокировок не-браузерных/Kotlin-приложений, порт `8080` и мгновенный Speedtest (`sensor.rs`, `sonicdpi-engine`, `runtime.rs`)**:
  - В `sensor.rs` и `dpi_native.rs` добавлен порт `8080` (Speedtest transfer), UDP `3478/1400/596..620` (Telegram/Discord STUN), пассивный разбор DNS-ответов `UDP:53` в `FlowTable`, быстрые таймауты (`HANDSHAKE_TIMEOUT=900ms`, `CONNECT_TIMEOUT=2000ms`, `REQUEST_STALL_TIMEOUT=3000ms`), детект `BlockKind::Demand` и зависаний стриминга без TLS SNI.
  - Убран 15-секундный дебаунс для авто-доменов: live-обновление списка SNI в `sonicdpi-engine` через `Engine::add_sni_domains` (`RwLock<TargetSet>`) за `<1ms` без рестарта WinDivert + немедленный сброс зависшего TCP-сокета (`close_tcp_connection`).
- **Диагностика ChatGPT и изоляция сторонних приложений (`singbox.rs`, `probe.rs`, `config.rs`, `targets.rs`)**:
  - Убрано правило принудительного обхода TUN для `blokirovka.exe` и заменён бот-UA пробы на десктопный Chrome User-Agent — проверка ChatGPT в `Сервисах` теперь видит реальный маршрут.
  - Добавлен список `vpn.bypass_processes` (по умолчанию `Antigravity.exe`, `language_server_windows_x64.exe`), а `cloudcode-pa.googleapis.com` и IDE-домены исключены из принудительного VPN-маршрута.
- **Имя процесса VPN в Диспетчере задач (`singbox.rs`, `runtime.rs`, `metrics.rs`)**:
  - `sing-box.exe` подготавливается через hardlink `runtime/singbox/blokirovka-vpn.exe` (рядом с `wintun.dll`), запускается в том же `JobObject` и виден в поиске по `blokirovka` (переход на встроенный `libbox` потребует Go-компилятора, которого на машине сейчас нет).
- **TgWsProxy: выборочный сброс только медиа/звонков (`tg-ws-proxy-plus`, `tgws_native.rs`, `tgws.rs`, `runtime.rs`)**:
  - Добавлены `LanePool::clear`, `Pool::invalidate_media`, `Routing::invalidate_media` и `Handle::refresh_media` — при `TelegramCallStall` или залипании медиа обновляются только каналы `init.media == true`, не разрывая активные чаты; прямые проверки учитывают `in-direct` SOCKS.
- **UI: быстрый скролл, Happ-стиль VPN и теги Zapret (`app.rs`, `vpn.rs`, `zapret.rs`, `ui/mod.rs`)**:
  - Ускорена прокрутка колёсиком (`2.8x` в `App::update`).
  - Вкладка `VPN`: круглая кнопка-орб питания, активная нода, встроенные пилюли режимов, 2-колоночная сетка серверов и редактируемый список `bypass_processes`.
  - Вкладка `Zapret`: все `16` встроенных профилей Flowseal/native и вкладка `Домены` с жирными категориями, удалением всей категории в 1 клик и доменами через запятую в виде чипов с корзиной.
- **Проверка**: `cargo check --all-targets` без предупреждений, vendor-тесты (`sonicdpi-engine`: 21 passed, `sonicdpi-platform`: 1 passed, `tg-ws-proxy-plus`: 2 passed), `cargo test` (`79 passed; 0 failed; 4 ignored`), `cargo build --release`, `--check` (`sing-box check: ок`, профилей Zapret: `16`) и smoke-запуск `blokirovka.exe --silent --multi` пройдены.

## Свежее: нейтрально-серая иконка с рамкой, удаление ручного свитчера, экономия RAM и редизайн вкладок (29.11, ночь)

- **Единая нейтрально-серая иконка с рамкой (`assets/blokirovka.ico`, `icon.rs`, `winapi.rs`, `shortcut.rs`)**:
  - Убран синеватый оттенок `#212531`: фон выровнен в нейтральный графит `#242527` (`#F6F7F9` замок, заметная светлая обводка `rim_strength = 0.38` / `rim_w = max(1.35, n * 0.058)`).
  - `assets/blokirovka.ico` перегенерирован с 9 размерами (`16..256`), вшивается через `build.rs`, а `winapi::apply_window_frame` дополнительно шлёт `WM_SETICON` (`ICON_BIG`/`ICON_SMALL`) из ресурса `#1` EXE, чтобы панель задач и Alt+Tab не подхватывали старую кэшированную иконку.
  - `shortcut.rs`: штамп повышен до `shortcut_v2.txt` + `ie4uinit.exe -ClearIconCache` и `-show` для обновления иконки в меню «Пуск» и поиске Windows.
- **Убран ручной выбор сервера на Главной и ускорен авто-failover (`ui/home.rs`, `core/runtime.rs`)**:
  - С карточки VPN на Главной удалена кнопка смены сервера (`SwapVert` и всплывающий пикер) — выбор и переключение полностью на совести Auto.
  - В `drain_lines` добавлен немедленный failover VPN при `>= 2` таймаутах dial (`failover_vpn_server()`).
- **Снижение потребления RAM (`app.rs`, `runtime.rs`, `winapi.rs`, `tgws_native.rs`, `probe.rs`, `theme.rs`, `sonicdpi-platform`)**:
  - `winapi::trim_process_memory(pid)` + `EmptyWorkingSet` вызываются при сворачивании на панель задач, уходе в трей, через 10 с простоя видимого окна и каждые 45 с в трее (для себя и активного `sing-box`).
  - `Engine::publish_if_needed` (dirty-digest + `window_visible: AtomicBool`): фоновые тики в трее больше не аллоцируют `Snapshot` и не будят UI.
  - `LOG_LIMIT` снижен с 400 до 150, `pings` очищаются при всех выключенных службах.
  - `sing-box` запускается с `GOMEMLIMIT=10MiB`, `GOGC=10`, `GODEBUG=madvdontneed=1` + отложенный trim через 2 с после поднятия; буферы `tgws_native` и `TgConfig` урезаны (по умолчанию `buffer_kb = 64`, `pool_size = 2`, `max_connections = 128`), стек временного потока WinDivert снижен с 64 МБ до 8 МБ, моноширинный фолбэк переключён на `consola.ttf`.
  - В живом замере `--silent`: `WorkingSet64` составил `6.4 МБ` через 2 с и `9.3 МБ` через 14 с.
- **Редизайн вкладок (`ui/widgets.rs`, `ui/vpn.rs`, `ui/zapret.rs`, `ui/tgws.rs`, `ui/settings.rs`)**:
  - В `widgets.rs` добавлен `choice_pill`; в `Settings` убран ручной черновик `Сохранить/Отмена` — переключатели и пресеты интервала применяются сразу, без потери внутренних полей движка.
  - `VPN`: 3 вкладки (`Подключение`, `Маршруты`, `Параметры`), верхняя карточка активного узла, кликабельные строки серверов без лишних бейджей, сворачиваемый блок `Дополнительно`.
  - `Zapret`: 3 вкладки (`Обход`, `Домены`, `ИИ`) вместо 4, статус+подбор стратегии в hero-карточке, сетка `choice_pill` вместо `ComboBox`, сворачиваемый список автодоменов.
  - `TgWsProxy`: 2 вкладки (`Подключение`, `Настройка`), карточка быстрого открытия в Telegram + 3 пресета режима (`Экономный`, `Оптимальный`, `Быстрый`) и сворачиваемые расширенные параметры.

## Свежее: фикс YouTube/Gemini/Discord-магазина, иконка EXE, цвет трея и Auto (29.11, доработка)

- **Единая иконка везде в Windows и реализованные советы**:
  - `icon.rs` (`draw_logo`, `app_icon`, `tray_icon`) и `assets/blokirovka.ico` синхронизированы: серый графитовый фон `#212531`, чёткая светлая обводка по краю и белый разомкнутый замок `#F5F7FA`; `shortcut.rs` хранит `len|mtime` в штампе и при обновлении `.exe` пересоздаёт ярлык и вызывает `ie4uinit.exe -show` для обновления иконки в меню «Пуск» и панели задач.
  - В `home.rs` на карточке VPN добавлен быстрый выбор сервера (`Icon::SwapVert` → всплывающий список серверов с пингом).
  - В `settings.rs` убрано дублирование настроек VPN/Zapret/TgWsProxy и затирание их полей при «Сохранить» — добавлены кнопки перехода к профильным разделам.
  - В `runtime.rs::is_sensor_noise_domain` добавлен фильтр случайных DNS-проб браузера (`is_chrome_random_probe`) и `www.google.com` + тест `chrome_random_probes_are_filtered`.
- **Шапка, иконка и биллинг Discord (доп. правки)**:
  - Из шапки (`app.rs::titlebar`) убрана правая статусная строка активности.
  - `render_logo` и `assets/blokirovka.ico` приведены к точному совпадению с `draw_logo` (`#13161F`, тонкая светлая кромка, та же геометрия дужки замка).
  - В `DISCORD_VPN_DOMAINS` добавлены `discord.gg`, `gateway.discord.gg` и платёжные/антифрод шлюзы (`adyen.com`, `stripecdn.com`, `stripe.network`, `paypal.com`, `braintree-api.com`, `hcaptcha.com`, `arkoselabs.com`, `forter.com`, `sift.com`, `riskified.com`, `sentry.io`).

- **Discord-магазин / Orbs и YouTube (`core/runtime.rs`)**:
  - `DISCORD_VPN_DOMAINS` расширен до веб/биллинга/платежей (`discord.com`, `ptb/canary.discord.com`, `discordapp.com`, `cdn/media`, `discord-activities.com`, `discordmerch.com`, `discord.gift*`, `stripe.com`, `xsolla.com`, `braintreegateway.com`): при включённом VPN они уходят в VPN (чтобы страна и валюта биллинга брались с VPN-сервера) и убираются из `dpi_domains()`, а голос (`discord.media`, `discordapp.net`, `discord.gg`) остаётся в Zapret.
  - В `ensure_vpn` добавлено сопоставление доменов с учётом поддоменов (`domain_matches`): `www.youtube.com`, `redirector.googlevideo.com`, `rr*---*.googlevideo.com` и `accounts.youtube.com` гарантированно вычищаются из `split_domains` в пользу Zapret.
- **Gemini (`core/targets.rs`, `core/runtime.rs`)**:
  - В каталог Gemini добавлены API/BotGuard/RPC домены (`jnn-pa.googleapis.com`, `waa-pa.clients6.google.com`, `signaler-pa.clients6.google.com`, `proactivebackend-pa.googleapis.com`, `geller-pa.googleapis.com`, `aisandbox-pa.googleapis.com`, `clients6.google.com`, `ogads-pa.clients6.google.com`, `peoplestack-pa.clients6.google.com`, `assistant-s3-pa.googleapis.com`, `feedback-pa.clients6.google.com`, `notifications-pa.googleapis.com`, `ogs.google.com`, `apis.google.com`, `accounts.google.com`), и `ai::domains()` в split-VPN добавляется независимо от `ai_bypass`.
- **UI, логотип Windows и трей (`assets/blokirovka.ico`, `ui/home.rs`, `app.rs`, `platform/tray.rs`)**:
  - Перегенерирован мультиразмерный `assets/blokirovka.ico` (16–256 px) в стиле нового белого разомкнутого замка на тёмном фоне; `build.rs` вшивает его в EXE для Проводника/ярлыков/Диспетчера задач.
  - Кнопка «Автоматически» переведена на спокойный приглушённый оттенок на базе `card + ok` с тонкой обводкой; галочка на карточках уменьшена до `13×13` внутри прежнего круга `11 px`.
  - Индикация «проверяю…» + спиннер перенесена из правого верхнего угла шапки в подзаголовок «Состояния сети» (`home.rs`).
  - В трее красная точка ставится только при потере интернета или ошибке подсистемы (а не при фоновом `HealthLevel::Down`), чтобы в `Auto` горел синий цвет, а в ручном режиме — зелёный.
  - При работающем `TgWsProxy` (`SubState::Running`) ложный сбой «Не отвечает Telegram» в «Состоянии сети» и ложный откат в `drain_probes` больше не срабатывают.

## Свежее: маршрутизация Zapret/Discord, оптимизация RAM, редизайн трея и полировка UI (29.11, финал)

- **YouTube и Discord через Zapret + разделение Discord-магазина в VPN (`core/runtime.rs`)**:
  - `dpi_owned_domains` при включённом `auto.prefer_zapret` держит домены YouTube и основного Discord (голос `discord.media`/`discordapp.net`, шлюз/чат `discord.gg`/`discord.com`) в Zapret даже если они раньше попадали в `learned.vpn_domains`.
  - Домены магазина, Orbs, активностей и вложений (`DISCORD_VPN_DOMAINS`: `cdn.discordapp.com`, `media.discordapp.net`, `discord-activities.com`, `discordmerch.com`, `discord.gift`, `discord.gifts`) исключены из `dpi_owned_domains` и добавляются в split VPN при включённом VPN.
- **Память `sing-box` и собственные процессы (`core/runtime.rs`, `components/singbox.rs`, `core/metrics.rs`, `ui/services.rs`)**:
  - `sing-box` запускается с `GOMEMLIMIT=20MiB`, `GOGC=25` и `"log": {"level": "error", "timestamp": false}`.
  - При отсутствии `sing-box.exe` (пока он качается) `ensure_vpn` поднимает встроенное Rust-ядро резервным локальным прокси, если протокол поддерживается.
  - В `Metrics` добавлено поле `app_processes` (`blokirovka.exe`, `sing-box.exe`), выводится отдельным блоком «Процессы BLOKIROVKA» с суммарным RAM в «Сервисах».
- **Трей, логотип и интерфейс (`platform/tray.rs`, `platform/icon.rs`, `theme.rs`, `app.rs`, `ui/home.rs`, `ui/*.rs`)**:
  - В меню трея порядок: `VPN → Zapret → TgWsProxy → (сепаратор) → Авто → (сепаратор) → Закрыть BLOKIROVKA`; при включённом `Авто` пункты служб серые (`set_enabled(false)`), убраны «Открыть BLOKIROVKA» и «Диагностика».
  - Логотип и иконки приложения/трея переведены на белый минималистичный разомкнутый/сломанный замок на тёмном скруглённом фоне (`#141720` / `#0C0E14`).
  - Заголовок окна уменьшен до `38 px` (`theme.rs` + `app.rs`), на карточках обзора вместо текстовых бейджей рисуются иконки (✓, ✗, вращающийся спиннер), убран предел ширины `CARD_MAX_W` и жёсткий `clip_rect` за «Работает вручную», скруглена нижняя кнопка до 20 px, смягчён цвет кнопки «Автоматически», `Alt 12` без суффикса «(агрессия)».
  - В `Snapshot` добавлены `active_vpn_ping_ms` и `vpn_dial_errors`: в «Состоянии сети» появляется предупреждение о плохом/перегруженном VPN; под карточкой TgWsProxy показывается порт и путь (`порт N · через VPN` / `прямой`).
  - Вкладки `Zapret`, `TgWsProxy`, `VPN` и `Настройки` приведены к единым примитивам (`card_tinted`, `action_button`, `radius_control`).

## Свежее: фикс TgWsProxy, WireGuard/SOCKS5/HTTP, редизайн VPN и отклик интерфейса (29.11, вечер)

- **Зависание Telegram (`TgWsProxy` крутится, хотя статус «работает»)**:
  - В `vendor/tg-ws-proxy-plus/src/pool.rs` укорочен idle-таймаут пула сокетов (`100s` → `20s`, `30s/120s` → `15s/45s`), чтобы мёртвые полуоткрытые WebSocket-соединения не зависали до ручного рестарта.
  - В `sensor.rs` и `singbox.rs` добавлен DC203 CIDR `91.105.192.0/23` (`91.105.192.100:443`).
  - В `core/runtime.rs`: убрана слепая подмена `telegram.ok = true` при включённом прокси; `tg_restart_done` теперь сбрасывается только раз в 90 с и срабатывает **только** на реальное `TelegramStall` (зависание загрузки фото/файлов на 0 МБ), а прямые `Silence`/`Reset` мимо прокси и переключения профилей Zapret/VPN больше не перезагружают живой `TgWsProxy`.
- **Ложные предупреждения в «Состоянии сети», текст статуса и шум Zapret**:
  - `sub_expired_or_exhausted` в `home.rs` срабатывает только при `proxy_ok == Some(false)` — рабочая подписка/сервер больше не пишет «Не работает: закончилась подписка VPN».
  - Внизу героя на Главной вместо непонятного `защита активна (N из 3)` теперь перечисляются конкретные активные модули (`работают VPN, Zapret, TgWsProxy`).
  - `service_matches_open_app_or_sensor` игнорирует блокировки при `proxy_ok == Some(true)` (когда VPN активен и открывает сайты).
  - `auto_decide` запускает `try_dpi_recovery` только при падении критичных (`critical`) DPI-сервисов — фоновый WhatsApp больше не крутит профили Zapret.
  - Из `auto_action` убраны префикс `Auto:` и технические CIDR, на карточках заменены старые бегущие точки на нижнюю полоску прогресса (`draw_bottom_progress`) и пилюлю статуса в правом верхнем углу; в заголовке окна hover кнопок `46×32` теперь строго прямоугольный.
- **Протоколы VPN, Rust-ядро и экран VPN (`subscription.rs`, `vpn_native/protocol.rs`, `singbox.rs`, `ui/vpn.rs`)**:
  - Rust-ядро (`vpn_native`) расширено: помимо `VLESS`, `Trojan` и `Shadowsocks` добавлены `SOCKS5` и `HTTP CONNECT` (с TLS и Basic-авторизацией).
  - В `subscription.rs` добавлены разбор `WireGuard`/`AmneziaWG` INI `.conf` (`parse_wireguard_conf`), `wg://`, `socks5://`, `http://` и пакетный импорт (`parse_batch`, `Command::AddBatch`), плюс кнопка замера пинга (`Command::PingNow`).
  - Для `sing-box` 1.14 `wireguard` автоматически кладётся в верхнеуровневый `endpoints` вместо `outbounds` (проверено `sing-box check`). Ванильный `sing-box 1.14.4` отклоняет AmneziaWG-поля `junk_packet_count` и т. д., поэтому AmneziaWG `.conf` импортируется и подключается как стандартный WireGuard без обфускации.
  - В `ui/vpn.rs` восстановлены 14 повреждённых строк (`???` на вкладке маршрутизации) и переработаны вкладки «Подключение» (пакетный импорт, бейдж протокола, кнопка пинга) и «Настройка» (выбор движка, матрица протоколов, порты и `allow_lan`).

## Свежее: сенсор блокировок, точечный VPN по IP/процессу, QUIC-дроп и доводка UI (29.11)

- **Сенсор блокировок (`src/components/sensor.rs`, `src/core/runtime.rs`)**:
  при включённом Auto и правах администратора поднимаются два WinDivert-хендла
  (`sniff + recv_only`), которые не искажают трафик. Сенсор ловит:
  - TCP RST после TLS ClientHello / HTTP `Host:` (`Reset`),
  - тишину > 1,5 с после ClientHello (`Silence`),
  - 3 исходящих UDP 443 без ответа за 1,5 с (`QuicStall`),
  - зависание скачивания Telegram на 0 МБ: < 5 КБ входящих за 2,5 с при >= 1 КБ
    исходящих на подсетях DC (`TelegramStall`, работает и для сырого MTProto без TLS).
- **Каскад в движке (`runtime::apply_block_event`)**:
  - Обычный домен → `hostlist_extra` + запуск Zapret; после 2 повторов уже под
    прогретым Zapret → исключение из Zapret и перенос в `vpn.split_domains` + запуск VPN.
  - Повторный `QuicStall` (без SNI) при включённом Zapret → включает `dpi.block_quic`.
  - `TelegramStall` → закрывает зависший сокет через `SetTcpEntry` (`DELETE_TCB`),
    включает/перезапускает `tg_native`, при повторе заводит подсеть DC в
    `vpn.split_ips` и поднимает точечный VPN.
- **Сброс QUIC (UDP 443)**: `dpi.block_quic` дропает исходящий UDP 443 до движка
  (`vendor/sonicdpi-platform/src/windows.rs`); переключатель добавлен в
  `Zapret → Настройка` и `Настройки`.
- **Точечный VPN по IP/подсетям и процессам (`singbox.rs`, `runtime.rs`, `ui/vpn.rs`)**:
  `vpn.split_ips` (`ip_cidr`, голые IP нормализуются в `/32` и `/128`) и
  `vpn.split_processes` (`process_name` в TUN-режиме), команды `AddSplitIp`/
  `AddSplitProcess`, списки в `VPN → Маршрутизация`, `apply_settings` их не затирает.
- **Фикс ложного «нет интернета», WARP и старта Auto (29.11, позже)**:
  - В `target\release\` нельзя оставлять `portable.flag`: из-за него `elevate::install_exe`
    считал сборку портативной и не обновлял `%LOCALAPPDATA%\Programs\BLOKIROVKA\blokirovka.exe`.
    `main.rs` теперь вызывает `install_exe()` до проверки `is_admin()`.
  - `maybe_probe` и `drain_probes` всегда включают `targets::idle_check()` (`google`,
    `cloudflare`) при проверке `online`, чтобы блокировка `critical`-сервисов (YouTube,
    Discord, SoundCloud) не давала ложный статус «Нет доступа к сети» и не срабатывал
    `net_guard` с баном Zapret.
  - `warp::parse_status` требует успешный exit code и точный маркер подключения
    (`status update: connected`), чтобы ошибка `Unable to connect to the CloudflareWARP daemon`
    не ставила Auto на паузу.
  - При `SetAuto(true)` сразу включаются сенсор (с `Notify` для мгновенного
    пробуждения движка), Zapret (если `prefer_zapret` и есть права) и проба; в `auto_decide`
    рестарт `TgWsProxy` больше не оставляет его выключенным и не тормозит включение Zapret.
- **AI Unlock (`targets.rs`, `probe.rs`, `singbox.rs`, `runtime.rs`)**:
  добавлены `auth0.com`, `alkalimakersuite-pa.clients6.google.com`, `sydney.bing.com`,
  `edgeservices.bing.com`, `midjourney.com`; в полном туннеле `dns.final = "remote"`
  (DoH через `proxy`); пробы помечают HTTP 403 по региону / редирект
  `unsupported_country` флагом `geo_blocked`, и `auto_decide` сразу ведёт такие
  сервисы в VPN в обход Zapret.
- **Доводка UI и синхронизация exe (`home.rs`, `app.rs`, `elevate.rs`, `shortcut.rs`)**:
  у карточек убран фон под иконками и увеличены сами иконки, `rounded_path`
  переведён на равномерную выборку по длине дуги (плавная комета без рывков на
  прямых сторонах), добавлены плавные переходы состояния карточек и кнопки
  «Автоматически» (`StrokeKind::Middle`), убраны «РАЗДЕЛЫ» и версия в сайдбаре,
  точка и «работает» вынесены в `status_footer`, логотип и `BLOKIROVKA` увеличены,
  `install_exe` + `shortcut.rs` синхронизируют новую сборку в `%LOCALAPPDATA%\Programs\BLOKIROVKA`.
- **Грабли `PrintWindow` / `CopyFromScreen` в безэкранной сессии**: из неинтерактивной
  консоли без активного десктопного HDC `CopyFromScreen` падает с `The handle is invalid`,
  а `PrintWindow(..., 2)` для OpenGL (`glow`) отдаёт чёрный кадр — живой вид UI
  проверяется человеком на рабочем столе.

## Свежее: редизайн (27.11, ночь)

Полная смена визуального языка. Ориентиры — mowa.studio, ai.cheesedesign.kr и Raycast:
почти чёрный холст, крупная редакционная типографика, волосяные линии, одно слабое
свечение сцены и один лавандово-синий акцент. Подробности — `docs/DESIGN.md`.

- `src/theme.rs` переписан: палитры `DARK`/`LIGHT` (`bg #08090C`, `card #101217`,
  `accent #AAB8FF`), геометрия `radius_card 20`, `radius_control 12`,
  `button_radius 255`, `control_h 38`, `title_h 52`, `nav 232/68`. Акцент больше не
  берётся из персонализации Windows. Шрифты — Inter (Regular/Medium/SemiBold) из
  `assets/fonts`; Segoe — только запасной.
- `src/ui/icons.rs` — **Lucide** (ISC): шрифт `assets/fonts/Lucide.ttf` вшит в
  бинарник, в подмножестве 80 используемых глифов (~30 КБ). `Icon::glyph()` хранит
  кодовую точку, `icons::draw(painter, rect, icon, color)` рисует её кеглем
  `size × 1.2` (компенсация поля 24×24). Своих `Pen`-рисунков больше нет.
  Лицензия — `assets/fonts/LICENSE-Lucide.txt`; семейство `icons` держит Inter
  запасным, иначе epaint ругается на отсутствие символа-замены.
  Новая иконка — вариант `Icon` + строка в `glyph()`; имя сверяйте на lucide.dev.
- Новые примитивы в `widgets.rs`: `aura_strength` (радиальный меш, alpha 9–12),
  `vertical_gradient`, `gradient_pill`, `top_highlight`, `nav_section`.
  `card()` рисует верхний блик; `action_button` с заливкой — градиентная пилюля;
  `tabs` — текст с акцентной чертой; `nav_item_state` в свёрнутом виде без черты.
- Оболочка (`app.rs`): шапка 52 px без второй панели, знак + `BLOKIROVKA` + название
  экрана, статус-точка справа, кнопки окна; сайдбар с надписью «РАЗДЕЛЫ» и версией
  внизу; контент — центрированная колонка ≤ 1000 px, поля 32/24.
- «Обзор» (`home.rs`) переписан: герой 126 px (надзаголовок, строка 40 px, подпись),
  три карточки 158 px, пилюля Auto, строка «Починить интернет» у нижней кромки.
  Раскладка фиксированная, на 940×660 всё помещается.
- Доработка по замечаниям (27.11): из шапки убраны точка и название экрана; с героя
  убрана пилюля «Auto включён / Ручной режим»; с карточек — номера 01–03 и рамки;
  линии к Auto убраны совсем (ветви читались как схема); у больших кнопок нет
  обводки; градиент — один меш вместо полосок (не «пикселит» при нажатии); точка
  состояния карточки выровнена по центру подписи; стрелки-шевроны со скруглёнными
  изломами; плашка ограниченного режима — без рамки, с залитым щитом и новым текстом.
- Доработка (28.11): все иконки — Lucide (24 px в сайдбаре вместо 19); «Починить
  интернет» отодвинута к низу окна; состояния героя говорят по делу — «Часть сайтов
  не открывается» с названиями сервисов, «TgWsProxy не запустился» при ошибке
  подсистемы; «Проверяю сеть» показывается только до первой пробы, а не каждые
  30 секунд; счётчик «включено N из 3» считается по фактическим состояниям; имена
  серверов и строки журнала очищаются от эмодзи-флагов (`util::display_name`).
- Скриншоты снимались в физических 1175×825 при масштабе Windows 125 % — это
  940×660 логических; при 940×660 физических окно меньше минимума и низ обрезается.
- Шапки `screen_header` добавлены на VPN/Zapret/TgWsProxy/Настройки/Сервисы/Журнал.
- Проверено вживую: `cargo check`, 53 теста, скриншоты всех экранов в тёмной и
  «Обзора» в светлой теме (940×660). Светлая тема включается только через
  `AppsUseLightTheme` в реестре — после проверки значение возвращено в 0.

## Свежее: DPI, Discord и split-VPN (27.11)

- Профили Zapret: в `components::dpi_native::PROFILES` теперь полный список ALT1…ALT13
  плюс `native-*`; первый и по умолчанию — `native-alt11` (fake+multisplit, seqovl
  681/664, повторы 8, `fooling=ts`, QUIC fake 11, Discord UDP
  `19294-19344,50000-50100`). Тест `alt11_matches_live_zapret_recipe` сверяет рецепт с
  живым `winws`; `every_profile_builds_a_real_strategy` собирает каждый профиль.
- В движке (`vendor/sonicdpi-engine`) фейковый UDP-пакет для Discord — реальный
  захваченный `ACTIVE_DISCORD_UDP.bin` (`vendor/fakes/`), а не Google-QUIC.
- Автовосстановление: если пробы трафика красные, а движок жив, `auto_decide` вызывает
  `try_dpi_recovery` — ротация профиля с кулдауном 45 с (Auto — 20 с) и потолком
  `PROFILES.len()`; серия сбрасывается на зелёной пробе. Логи — `dpi_recovery_streak`.
- VPN больше не затягивает то, что обходит DPI: `dpi_owned_domains()` вычитается из
  `split_domains` в `ensure_vpn`; Auto при эскалации в VPN добавляет падающий домен в
  `dpi.hostlist_exclude`, кроме доменов из `learned.vpn_domains`.
- sing-box: TUN `strict_route=false` (иначе Discord рвался при split), `sniff` вынесен
  в route-rule `{"action":"sniff"}`, у TUN есть IPv6-адрес. Проверять split только
  `curl.exe --noproxy "*"` — иначе системный прокси из окружения даёт ложный «ок».
- **Почему встроенный обход «работал», но ничего не открывал.** В
  `vendor/sonicdpi-engine/src/builder.rs::craft_multisplit_with_pattern` два сегмента
  ClientHello уходили в порядке «перекрывающий (паттерн + хвост) → первый байт».
  Перекрывающий сегмент начинается на `seqovl` байт раньше, и его последний байт
  паттерна занимает позицию первого байта TLS-записи. Сервер принимал этот байт,
  реальный `0x16` отбрасывал как дубликат и отвечал TLS alert. Симптом: TCP
  соединяется, handshake падает (`SEC_E_ILLEGAL_MESSAGE`), YouTube не открывается,
  а «незаблокированные» сайты работают — то есть десинк выглядел рабочим.
  Исправление: первым идёт сегмент с первым байтом CH, вторым — перекрывающий.
  Проверено вживую с `native-alt11`: youtube 200 (0,65 с), google 200, discord 200,
  twitch 200. Это и был главный баг «Zapret включён, а толку нет».
- Диагностика движка: `blokirovka.exe --verbose` теперь включает debug-логи
  `sonicdpi_engine`/`sonicdpi_platform` (добавлены в фильтр `platform/logging.rs`).
  В журнале видно `flow classified by SNI/QUIC/RTP target=…`. Запускать с `--verbose`
  надо напрямую с правами: задача Планировщика аргументы не передаёт.
- `x.com`, `rutracker.org`, `instagram.com` с ALT11 по-прежнему не открываются: их нет
  в наборе целей профиля (YouTube/Discord + домены из hostlist), а instagram у
  провайдера резолвится в 127.0.0.1. Это расширение целей, а не регрессия.

## Свежее: оптимизация (26.11, день)

Главное правило после этого прохода: **не просить кадр без причины**. В `App::update`
нет `request_repaint_after`; кадр появляется от события ввода, снимка движка
(`publish` → `request_repaint`) или анимации. Скрытое в трее окно не рисуется вовсе.
Если добавляете анимацию — просите кадр не чаще 33 мс и не бесконечно.

- Тяжёлая диагностика (процессы, GPU) собирается только при открытом экране
  «Сервисы»: `App::update` шлёт `Command::WatchMetrics`, движок ставит флаг.
- `warp-cli` опрашивается раз в 30 с и только когда WARP важен (Auto / VPN / уже
  подключён). Не возвращайте опрос «на всякий случай» — это два процесса на ровном месте.
- Журнал в снимке — `Arc<Vec<LogLine>>`; кэш (`logs_cache`) сбрасывается в `push_log`
  и `ClearLogs`. Не клонируйте логи в `publish`.
- `schtasks` для автозапуска и задачи прав вызывается только при смене пути к exe
  (маркеры `runtime/autostart.stamp` и `runtime/elevated.ready` хранят путь и ревизию).
- Замеры на копии в `%TEMP%\blok-real`: старт до окна ~0,4 с, ~0,9 с CPU до простоя,
  простой с открытым окном 0–31 мс/с, в трее 0 мс/5 с, WS после скрытия 4–12 МБ.

Проверка внешнего вида: `cargo build --release`, затем запуск с `--page home|vpn|zapret|tgws|settings`
и скриншот окна. Для изоляции от рабочего конфига используется `target/release/portable.flag`
и `target/release/data/config.toml`.

## Точка остановки (26.11, ночь)

Проход по 22 пунктам пользователя завершён. Что сделано поверх `02a960d`:

1. **Оболочка**: нижней полосы больше нет — состояние и текущая операция
   («запускаю Zapret…», «проверяю сервисы…», прогресс установки) живут в
   заголовке окна обычным шрифтом 11.5. Левая панель сворачивается
   перетаскиванием края (64…320 px, ширина пишется в `ui.nav_width` после
   паузы 600 мс), кнопки «Разделы» и шеврона нет. Полоса прокрутки прижата к
   правому краю (`inner_margin.right = 4`).
2. **Заголовки экранов** — одна строка 15 px semibold + подпись 11.5; крупные
   заголовки и длинные подписи убраны на VPN/Zapret/TgWsProxy/Настройках.
   Кнопка питания — иконка, а не длинная подпись.
3. **Обзор**: карточки VPN/Zapret/TgWsProxy кликабельны и в Auto (клик
   выключает Auto и переключает вручную). В Auto карточка выглядит активной,
   подпись «работает» синяя. Ветви Auto — три статические линии без анимации.
4. **«Починить интернет»** — новая `Command::RepairInternet`: выключает VPN,
   Zapret, TgWsProxy, Auto и автозапуск, снимает системный прокси
   (`ai::reset_proxy`), сбрасывает DNS-кэш, ждёт 1.6 с и заново проверяет
   сервисы. Результат — в `auto_action`. Раньше кнопка только включала защиту.
5. **Auto v2**: при пропаже доступа после включения обхода DPI он выключается,
   а сеть запоминается в `dpi_blocked_for` — Auto больше не включает Zapret на
   этой сети. При пропаже доступа после включения VPN — выключается VPN.
   Если прямой путь снова работает 3 пробы подряд, авто-VPN снимается.
6. **Обход ИИ**: галочка «Обходить через Zapret» теперь сразу включает Zapret
   и (при правах) закрепление IP в hosts. Если AI-сервисы всё равно лежат —
   карточка прямо говорит, что это блокировка по IP, и предлагает кнопку
   «Включить VPN» (или подписку, если серверов нет). При включённом VPN
   домены ИИ принудительно попадают в `split_domains`.
7. **Метрики** — `src/core/metrics.rs`: CPU (`GetSystemTimes`), RAM
   (`GlobalMemoryStatusEx`), GPU (`PDH \GPU Engine(*)\Utilization Percentage`),
   список процессов (Toolhelp + `K32GetProcessMemoryInfo`, топ-12 по памяти).
   Опрос раз в 2 с в tokio-потоке, карточка «Нагрузка на систему» в
   «Настройки → Диагностика». Добавлены features `windows-sys`:
   `Win32_System_SystemInformation`, `Win32_System_Performance`.
8. **Домены**: в VPN-маршрутизации список строками с переносом, кнопками
   «Добавить» и «Убрать» (`Command::AddSplitDomain`, `normalize_domain`).
   В Zapret свои домены тоже списком с удалением. В TgWsProxy подписи пресетов
   сокращены, чтобы не обрезались.
9. **Zapret → Настройка** реально влияет на движок: профиль вручную или
   автоподбор, «Подобрать профиль», проверка сервисов; профиль называется
   «Основная» (было «Универсальная»).
10. **Трей**: монохромная иконка по теме панели задач — светлый знак на тёмной,
    тёмный на светлой; перерисовывается при смене темы Windows.
11. **Шрифты**: убраны встроенные шрифты egui (Hack/Ubuntu/NotoEmoji) — интерфейс
    на Segoe UI, атлас меньше. `Monospace` тоже указывает на Segoe.

### Про RAM — важное

Замер на этой машине: `Working Set - Private` = **74 МБ** (Task Manager), при
этом пустое приложение eframe 0.32 + glow на этой же машине — около 75 МБ.
Разница ~3–4 МБ — это наши данные. Потолок задаёт драйвер NVIDIA OpenGL
(`nvoglv64.dll`), который резервирует память на каждый процесс с GL-контекстом.
**20 МБ с egui/glow недостижимы в принципе**; чтобы реально уйти ниже, нужен
другой GUI-стек (Win32 + Direct2D, без egui), а не оптимизация текущего.

Замер `wgpu` (DX12) на этой же машине: **275 МБ** private WS — втрое хуже glow,
сборка откачена. Так что «дёшево проверить wgpu» не сработало: у wgpu на этой
машине большой оверхед (аллокаторы, буферы, staging), и он не конкурент glow.

Зато окно в трее теперь почти ничего не занимает:
`EmptyWorkingSet` при скрытии отдаёт ОС рабочие страницы драйвера, и в трее
остаётся **2,6–3,6 МБ** private WS (было 74 МБ), CPU ~0,8% ядра (было 100% —
см. патч eframe ниже). При возврате окна страницы подгружаются обратно по мере
отрисовки (первый кадр может быть чуть медленнее).

### Патч eframe: скрытое окно больше не жжёт ядро

eframe 0.32 в `check_redraw_requests` под ближайший `request_repaint_after`
включает `ControlFlow::Poll` и просит перерисовку. Скрытому окну Windows
`RedrawRequested` не присылает, поэтому цикл событий остаётся в Poll без сна и
съедает целое ядро (проверено: 100% CPU в трее, `update` при этом не вызывается
ни разу). Патч в `vendor/eframe` (подключён через `[patch.crates-io]`): если
окно невидимо, дедлайн просто снимается и цикл остаётся в `Wait`; будит его
трей (`egui_ctx.request_repaint()` после показа окна). При обновлении eframe
патч нужно перенести — в 0.33+ проверить, не исправлено ли это у них.

Renderer wgpu не поможет: замер выше — 275 МБ.

### Почему из поиска Windows запускалась старая сборка

Симптом: ярлык «BLOKIROVKA» в «Пуске» указывает на новую сборку, а запускается
старая, и в трее висит 70 МБ + 8% CPU.

Причина: приложение прописывало в задачи Планировщика (`Blokirovka\Launch`,
`Blokirovka\Autostart`) свой `current_exe()`. Однажды оно было запущено из
`%TEMP%\blok-ui` — и задачи навсегда привязались к временной копии. Ярлык при
этом вёл на новую сборку: она стартовала без прав, видела маркер
`runtime\elevated.ready` и передавала запуск задаче, а та поднимала старую
копию из Temp (она же и падала с `0xc0000409`).

Исправление (`platform/elevate.rs::install_exe`, общий с автозапуском):
- из временной папки задачи не ставятся — берётся постоянная
  `%LOCALAPPDATA%\Programs\BLOKIROVKA\blokirovka.exe`;
- копия обновляется только если запущенный файл новее, иначе старая сборка из
  Temp затирала бы новую установленную.

Вторая мина: **без `WinDivert.dll` рядом с exe приложение молча не стартует**
(`0xC0000135`, ни окна, ни записи в журнале — DLL нужна на этапе загрузки).
Ставить надо всю папку из `.\build.ps1 -Dist` (exe + `WinDivert.dll` +
`WinDivert64.sys`), а не один exe.

### Что проверить человеку

- Клик по карточкам на «Обзоре» и «Починить интернет» — живьём, с правами.
- ChatGPT/Gemini с включённой галочкой: если DPI не берёт — кнопка «Включить
  VPN» и проверка, что домены ИИ реально пошли через туннель.
- Перетаскивание края сайдбара и сохранение ширины после перезапуска.
- Трей на светлой и тёмной теме.

### Проверено 26.11

- `cargo check` без предупреждений, `cargo test` — 49 passed / 4 ignored,
  `--check` — exit 0, `check-report.txt` без ошибок.
- Память (private WS, Task Manager): видимое окно — **74 МБ**, в трее —
  **2,6–3,6 МБ**, CPU в трее ~0,8% ядра; старт с `--silent` — 2,6 МБ.
  Для сравнения: сборка на wgpu — **275 МБ**, откачена.
- Снимки экранов: Обзор, VPN (Подключение/Маршрутизация), Zapret
  (Профили/Домены), TgWsProxy (Профили/Настройка), Настройки (Настройки/Журнал/
  Диагностика), Сервисы. Вёрстка без наездов, сайдбар, полоса прокрутки справа.
- Единый стиль и иконки: снимки всех семи экранов на Segoe Fluent Icons; логотип
  в шапке — разомкнутый замок; углы окна скруглены DWM (проверено пикселями).
- Остановка обхода DPI проверена отдельным elevated-тестом
  `components::dpi_native::tests::stop_interrupts_blocked_recv`: `Handle::stop`
  возвращается за ~1,5 мс через `WinDivertShutdown`, интернет после теста
  отвечает 204 — регрессия «интернет не вернулся после Zapret» закрыта.
- Полный подбор профилей проверен elevated-тестом
  `core::runtime::tests::benchmark_returns_internet`: два профиля, лучший
  `native-split`, после прогона TCP-коннект наружу проходит без перезапуска
  приложения (7,9 с).
- Список процессов в «Диагностике» — топ-8 без вложенной прокрутки: раньше
  последняя строка обрезалась краем карточки.
- На этой сети `chatgpt.com` отдаёт **403** даже с браузерным User-Agent, при
  этом DNS (системный и DoH) совпадает, а `gemini.google.com` и `claude.ai`
  отвечают 302. Это блокировка по IP/ASN на стороне Cloudflare, а не DPI:
  обход DPI её не лечит, помогает только VPN — ровно то, что теперь написано
  в карточке обхода ИИ.

### Разбор 26.11: почему ИИ не открывался и что падало

**1. Браузер не ходил через VPN.** Приложение запускалось без прав
администратора: TUN недоступен, VPN поднимался как локальный mixed-прокси на
`127.0.0.1:2080`, но системный прокси никто не включал — браузер про порт не
знал и шёл напрямую. Провайдерский DNS отдаёт для `chatgpt.com` адреса
`8.6.112.0` / `8.47.69.0`, которые просто не отвечают, а с нашими пинами в
hosts Cloudflare отдаёт 403-заглушку «blocked» (проверено по HTML). Вывод:
без TUN или системного прокси «включённый VPN» ни на что не влияет.

Решение — новый `src/platform/sysproxy.rs`: при запуске VPN в режиме прокси
включается WinINET-прокси на локальный порт, при остановке возвращаются
прежние значения. Прежние настройки лежат в `HKCU\Software\BLOKIROVKA\proxy`,
а `Engine::new` снимает «зависший» прокси после падения — иначе браузер ходит
в мёртвый порт и кажется, что пропал интернет. Проверено вживую:
`chatgpt.com` через `127.0.0.1:2080` → **200**, `gemini.google.com` → 302
(норма), `youtube.com` → 200.

**2. WARP в режиме прокси больше не ставит VPN на паузу.** У пользователя
Cloudflare WARP работает как `WarpProxy on port 40000` (проверено
`warp-cli settings`), то есть маршруты не забирает. Раньше одного
«connected» хватало, чтобы VPN вообще не запускался. Теперь
`platform::warp::proxy_mode()` разбирает режим: туннель — VPN на паузе и
баннер; локальный прокси — VPN работает.

**3. Краш при проверке сервисов.** В журнале Windows — `Application Error`,
код `0xc0000409` (abort), а в журнале приложения — `panicked at
vendor/sonicdpi-engine/src/tls.rs:70:71`: разбор SNI читал `payload[p]` за
границей обрезанного ClientHello. Release собран с `panic = "abort"`, поэтому
падал весь процесс, а не поток обхода. Исправлено: границы проверяются через
`payload.get()` и `min(payload.len())`, вызов движка обёрнут в
`catch_unwind` (`sonicdpi-platform::dispatch`), в профиле release теперь
`panic = "unwind"`. Добавлен регрессионный тест `truncated_sni_extension_does_not_panic`.

## Среда этой машины

- Windows 10/11 x64, DPI 96, экран 1920×1080.
- **Только GNU-тулчейн**: MSVC `link.exe` отсутствует. `rust-toolchain.toml` пинит
  `stable-x86_64-pc-windows-gnu` — не удалять и не переключать на MSVC.
- Обычная сессия — **без прав администратора** → TUN и встроенный обход DPI на ней не
  стартуют. Для живой проверки Zapret запускать приложение повышенным (`schtasks /Run
  /TN "\Blokirovka\Launch"` или `Start-Process -Verb RunAs`). Это не баг.
- Текущая сеть (на последней проверке): `172.16.0.0/24`. YouTube, Discord и Telegram в ней
  **не режутся** (baseline без обхода — 200 OK), поэтому эффективность обхода DPI здесь
  доказать нельзя: проверяется только то, что профили не ломают трафик. Для реальной
  проверки Auto нужна сеть с блокировками.
- `cargo build` ≈ 8 с инкрементально, `cargo test` — 49 тестов, проходят.

## Быстрые команды

```powershell
cd D:\BLOKIROVKA
cargo check                     # быстрая проверка типов
cargo test                      # 49 тестов
cargo build                     # debug, с консолью (удобно видеть логи)
cargo build --release           # целевой бинарник: target\release\blokirovka.exe
.\target\debug\blokirovka.exe --check    # самодиагностика, пишет check-report.txt
.\target\debug\blokirovka.exe --silent   # старт скрыто, как при автозапуске
.\target-check\debug\blokirovka.exe --multi  # рядом с занятым экземпляром (отладка)
```

Логи: `%LOCALAPPDATA%\Blokirovka\logs\blokirovka.log.YYYY-MM-DD` (UTF-8).
PowerShell в консоли показывает кириллицу как `?` — читать файл через `Get-Content -Encoding UTF8`
или `[IO.File]::ReadAllText`, это не проблема приложения.

## Данные на этой машине

```
%LOCALAPPDATA%\Blokirovka\
  config.toml
  state.json
  check-report.txt
  logs\
  components\singbox\   sing-box 1.14.4 + wintun.dll
  runtime\singbox\config.json
```

Старые `components\zapret` (Flowseal) и `components\tgws` (TgWsProxy.exe) удалены:
приложение их больше не использует. Из автозапуска убран `HKCU\…\Run\TgWsProxy`
(`D:\useless\tgwsproxy\TgWsProxy_windows.exe`) — он поднимал отдельный процесс в обход
приложения. Сам каталог `D:\useless\zapret` — ручная сборка пользователя, приложением не
управляется.

## Как проверять UI без рук (PowerShell + user32)

Окно называется `BLOKIROVKA`. Полезные приёмы, уже проверенные:

```powershell
# rect окна
Add-Type @"
using System;using System.Runtime.InteropServices;
public class W { [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
 public struct R { public int L,T,Rt,B; } }
"@
$p = Get-Process blokirovka; $r = New-Object W+R
[void][W]::GetWindowRect($p.MainWindowHandle, [ref]$r); "$($r.L),$($r.T),$($r.Rt),$($r.B)"
```

- Скриншот области: `Graphics.CopyFromScreen` в `Bitmap` и `Save(..., Png)`.
- Клик: `SetCursorPos` + `mouse_event(0x0002/0x0004)`.
- **Перед кликом** вызвать `SetForegroundWindow`, иначе клик уйдёт другому окну.
- Скрытие/показ окна видно через `IsWindowVisible` (перечислять окна процесса через
  `EnumWindows`, `GetWindowThreadProcessId`, `GetWindowTextW`; `MainWindowHandle` иногда 0).
- Второй экземпляр проверять так: запустить `--silent`, затем обычный запуск → окно должно
  стать видимым, а процессов остаться один.
- `--page <id>` работает только вместе с `--multi` (или `--silent`): обычный запуск
  перезапускает себя через Планировщик с `--elevated`, и аргументы теряются. Для
  скриншотов: `target\release\blokirovka.exe --multi --page vpn`.
- Окно, запущенное с правами, нельзя поднять поверх других из обычного PowerShell
  (UIPI): скриншот снимет чужое окно. Либо запускать приложение с `--multi`, либо
  запускать сам скрипт скриншота elevated.
- Буфер обмена читается через Win32 (`OpenClipboard` / `GetClipboardData`), потому что
  egui умеет только копировать. Нужны фичи `windows-sys`: `Win32_System_DataExchange`,
  `Win32_System_Memory`, `Win32_System_Ole`.

## Что уже проверено вживую

- Окно рисуется 1100×780, заголовок `BLOKIROVKA`, иконка трея создаётся.
- Закрытие по «×» прячет окно в трей (`close_to_tray = true`), процесс живёт.
- `--silent` стартует скрыто; повторный запуск показывает окно, экземпляр один.
- `--check` → «итог: всё готово», «проверка схемы: ок» на sing-box 1.14.4.
- Auto без прав: пишет «нет прав администратора для Zapret», не зацикливается.
- Пробы не блокируют UI: снапшот публикуется сразу, затем `probing = true` → результаты.
- Fluent-интерфейс снят скриншотами при 1100×780 на всех экранах (главная, VPN, подписки,
  сервисы, настройки, журнал): карточки одной ширины, настройки прокручиваются,
  VPN-список не обрезает «Добавить сервер» и split-домены.
- Журнал после `strip_ansi` показывает чистый текст без `[31mERROR[0m`.
- `display_name` убирает эмодзи-флаги, которые Segoe UI Variable рисует как рамки.
- Изменение размера без системной рамки проверено мышью: правый и левый край, углы;
  двойной клик по заголовку разворачивает и восстанавливает окно.
- Обзор проверен скриншотами при 1100×780, 980×780 и минимальных 940×780: контент
  не смещается по горизонтали, подписи не залезают под кнопки.
- Telegram-прокси работает внутри `blokirovka.exe`: отдельного `TgWsProxy.exe` нет, порт
  `127.0.0.1:1443` держит сам процесс (проверено: в диспетчере задач только BLOKIROVKA,
  4 входящих соединения от Telegram и исходящие к Cloudflare/DC идут из того же PID).
- Встроенный Zapret собран и запускается без `winws.exe`: движок sonicdpi + WinDivert
  живут в потоке `dpi-native`. Повышенный запуск проверен вживую: в диспетчере задач нет
  `winws`/`TgWsProxy`, драйвер `sc query WinDivert` — `RUNNING`, статус Zapret «работает»,
  YouTube/Discord после включения отдают 200. Что DPI реально обходится, на этой сети
  доказать нельзя: она не режет перечисленные сервисы.
- WARP-конфликт проверен вживую: при подключённом WARP нажатие «Включить VPN» переводит
  статус в «пауза» и показывает баннер «WARP включён · VPN на паузе» с кнопкой
  «Выключить WARP»; выключение VPN возвращает «выключено» и не меняет `enabled_on_start`.
- Журнал и «Исправить всё» проверены мышью в release-сборке: строки больше не разъезжаются,
  «Очистить» очищает список, у «Сервисов» новая плитка-иконка.
- Каталог Auto содержит SoundCloud и Reddit; `--check` проходит, 49 тестов зелёные.
- Ярлык в меню «Пуск» создаётся при первом запуске (проверено: `BLOKIROVKA.lnk` указывает на
  exe, `shortcut.txt` обновляется при смене пути).
- Маркер `runtime/elevated.ready` заставляет обычный запуск просить задачу Планировщика;
  при отсутствии задачи `schtasks /Run` возвращает ошибку, приложение продолжает запуск
  в ограниченном режиме (проверено по журналу).
- Механизм `schtasks /Run` из обычной сессии проверен на существующей задаче
  `\Blokirovka\Autostart` (`HighestAvailable`): команда вернула успех, повышенный экземпляр
  стартовал и показал окно уже запущенного приложения.
- XML задачи `\Blokirovka\Launch` принят `schtasks` (без прав ответ «Access is denied»,
  а не ошибка разбора), но само создание и запуск без UAC требуют живой проверки админом.

## Что НЕ проверено (нужен человек)

1. **Меню трея**: ЛКМ открывает окно, ПКМ показывает Auto/VPN/Zapret/TgWsProxy/Диагностика/Выход,
   пункты реально переключают состояние. Трей теперь живёт в отдельном потоке
   (`platform::tray::spawn` + `winapi::pump_messages`), но живой клик по иконке не выполнялся.
2. **Запуск от администратора**: TUN и встроенный обход DPI (драйвер WinDivert), задача
   Планировщика с `/RL HIGHEST`.
3. **Постоянные права**: первый запуск с правами должен создать `\Blokirovka\Launch`, после
   чего обычный ярлык из поиска Windows обязан открывать приложение сразу с правами и без
   UAC. Проверить также выключение опции в Настройках (задача удаляется).
4. **Реальный VPN**: нужна подписка или `vless://`-ссылка. Проверить TUN-split, полный туннель,
   локальный прокси, переключение серверов, пинг. Отдельно — **Rust-ядро**: VLESS/Trojan/
   Shadowsocks в режиме «только прокси» (без прав) должны реально открывать сайты через
   локальный SOCKS5; при ошибке движок обязан откатиться на sing-box.
5. **Встроенный Zapret** на сети, где DPI действительно режет трафик: профили должны
   поднимать YouTube/Discord, автоподбор — запоминать рабочий профиль по сети.
6. **Telegram через встроенный прокси**: в области уведомлений и диспетчере задач нет
   «TgWsProxy»; порт `127.0.0.1:1443` слушает `blokirovka.exe`, Telegram работает.
7. **WARP + VPN**: включить VPN при подключённом WARP — должна появиться плашка «VPN на
   паузе» и кнопка «Выключить WARP»; после нажатия VPN обязан подняться сам.
8. **Обход ИИ и hosts**: на elevated-копии включить «Закрепить IP в системном hosts»,
   убедиться, что в `C:\Windows\System32\drivers\etc\hosts` появился блок
   `# BLOKIROVKA AI BEGIN … END`, сайты открываются, выключение удаляет только этот блок,
   а `hosts.blokirovka.bak` остаётся нетронутым. Отдельно проверить отказ без прав.

## Грабли

- **Запущенный экземпляр блокирует `target\debug\blokirovka.exe`.** Если приложение было
  запущено от администратора, обычная консоль не сможет его ни остановить, ни перезаписать:
  сначала «Выход» в трее, потом сборка. Для проверки кода без остановки используйте
  `cargo build --target-dir target-check`.
- egui 0.32: `CornerRadius::same(u8)`, `Stroke::new(1.0_f32, …)`,
  `Visuals.weak_text_color: Option<Color32>`; `ScrollStyle::foreground_color` включает цвет
  скроллбара из `widgets` (иначе он берёт цвет текста и выглядит ярко).
- UI: `Frame::show` не растягивает карточку — только `widgets::card`; `Button` не тянется
  на всю ширину через `add_sized`, нужен `min_size`. Стиль — `docs/DESIGN.md`.
- Segoe UI Variable не содержит `✕` (U+2715) и эмодзи-флагов: получаются квадраты.
  Для закрытия — `×`, флаги вырезаются `util::display_name`.
- eframe 0.32 показывает окно после первого кадра даже при `with_visible(false)` — поэтому в
  `App::update` есть счётчик `hide_frames`, который прячет окно ещё раз.
- tray-icon 0.26: иконка должна жить в потоке с циклом сообщений Windows. В `App` её держать
  нельзя — окно может быть скрыто, и сообщения не прокачиваются.
- Встроенный обход DPI живёт в `components::dpi_native`: WinDivert открывается на потоке
  `dpi-native`, `recv()` блокирующий. Остановка — через `WinDivertShutdown` по сырому
  дескриптору (`vendor/windivert` + `sonicdpi_platform::shutdown`): это работает, даже
  когда сеть уже недоступна. UDP-пакет на `WAKE_PORT` (55555) остаётся запасным путём,
  поэтому порт обязан быть в `udp_ports` фильтра. В цикле `recv` ошибка после shutdown
  проверяет флаг `stop` и выходит — раньше был `continue`, поток не завершался и держал
  порты 80/443, из-за чего интернет не возвращался до закрытия приложения.
- `build.rs` копирует `WinDivert.dll` и `WinDivert64.sys` из `vendor/windivert/x64` в
  `target/<profile>`; драйвер грузится из каталога exe. `build.ps1 -Dist` копирует их в `dist`.
  Без этих двух файлов встроенный обход не стартует (в `--check` будет ошибка).
- Служба `WinDivert` запоминает путь к `.sys` навсегда. Если раньше драйвер грузился из
  старой папки Zapret, после её удаления нужно `sc stop WinDivert` + `sc delete WinDivert`,
  иначе следующий запуск попытается поднять несуществующий файл. При старте приложения
  WinDivert сам создаёт службу уже из каталога exe (проверено: `BINARY_PATH_NAME` указывает
  на `target\release\WinDivert64.sys`).
- WinDivert — LGPLv3, движок sonicdpi — MIT/Apache-2.0; тексты лицензий лежат в `vendor/`
  (`sonicdpi-LICENSE-*`, `windivert/LICENSE`). Не удалять при обновлении вендора.
- `Profile::builtin_*` применяют desync только к `Target::{YouTube, DiscordGateway,
  DiscordCloudflare}`; свои домены нужно добавлять в `TargetSet.sni_patterns`, иначе движок
  их пропустит. IP-адреса и пустые строки в профиль не добавляются.
- Своё VPN-ядро (`components::vpn_native`) поднимает SOCKS5 на `vpn.local_port`
  и на `vpn.socks_proxy_port` (второй порт нужен пробам `proxy_ok`; если он
  занят, ядро работает только на основном). Только когда не нужен TUN:
  VLESS (TCP+TLS), Trojan (TLS), Shadowsocks (legacy AEAD). Всё остальное —
  REALITY, WebSocket, gRPC, XTLS, Hysteria2, TUIC, TUN — по-прежнему sing-box.
  Не включать Rust-ядро для TUN: оно не умеет маршрутизировать приложения,
  только локальный прокси. `vpn_key` хранит фактический движок (`rust|…` или
  `sing-box|…`), чтобы после отката не пробовать Rust каждый тик.
- Shadowsocks: соль ответа сервер присылает первой, поэтому `ss::Reader`
  читает её лениво при первом `poll_read`. Если прочитать соль сразу после
  отправки адреса, получится дедлок (сервер ждёт данных клиента). Конец
  потока на границе кадра — нормальное закрытие, а не ошибка.
- Для Shadowsocks нужен MD5 (`EVP_BytesToKey`), а в `aws-lc-rs` его нет:
  MD5 реализован в `vpn_native::crypto` и покрыт тест-векторами RFC 1321.
  Не заменять на `ring`/`md-5` без пересборки GNU-тулчейном.
- TLS для Rust-ядра: обычные сертификаты проверяются через
  `rustls-platform-verifier`, `insecure` — через собственный `NoVerify`.
  ALPN не выставляется: для сырого TCP согласование `h2` ломает туннель.
- Обход ИИ (`core/ai.rs`): домены берутся из `targets::Group::Ai`, поэтому новый
  сервис достаточно добавить в каталог. `dpi.ai_bypass` управляет их попаданием в
  hostlist, `dpi.ai_hosts` — записью в системный hosts между маркерами
  `# BLOKIROVKA AI BEGIN/END`. Перед первой записью создаётся
  `hosts.blokirovka.bak`; без прав администратора запись запрещена в UI и движке.
  `DnsFlushResolverCache` в `windows-sys` не забинден — вызываем через свой
  `extern "system"` из `dnsapi`.
- `sing-box` 1.14: убраны `set_system_proxy`, `dns` outbound, `independent_cache`, TUN `sniff`;
  DNS перехватывается правилом `hijack-dns`. При правках конфига — сразу `--check`.
- Debug-сборка имеет консольное окно; release — `windows_subsystem = "windows"`.
- Job Object обязателен для внешнего `sing-box`: без него после падения приложения остаётся
  живой процесс и висящий VPN-адаптер. Встроенные движки (обход DPI, Telegram) живут в нашем
  процессе и останавливаются через свой `Handle`.
- `with_decorations(false)` убирает системные зоны resize — они нарисованы вручную в
  `app.rs::handle_resize` (6 px, `ViewportCommand::BeginResize`). Не уменьшать зоны и не
  перекрывать их интерактивными виджетами у краёв.
- В `CentralPanel` полоса прокрутки — `ScrollBarVisibility::VisibleWhenNeeded`, но
  `auto_shrink([false, false])` держит ширину контента постоянной: скроллбар
  накладывается справа и не «дёргает» экран. На «Обзоре» его быть не должно.
- Полный автоподбор профилей на несколько секунд снимает обход и выглядит как «Zapret сам
  выключился». Auto его больше не запускает; перебор — только вручную, а при падениях
  движка профиль меняется по кругу в `ensure_dpi`.
- `SaveConfig` не владеет включённостью подсистем: `apply_settings` берёт
  `auto/vpn/dpi/tg.enabled_on_start` из движка, иначе любое сохранение настроек гасит
  поднятый Auto обход.
- Telegram-прокси теперь нативный: ядро TgWsProxy+ (MIT) лежит в
  `vendor/tg-ws-proxy-plus` и запускается tokio-задачей (`components::tgws_native`).
  Никаких дочерних процессов, скрытых столов и Job Object для него больше не нужно.
  Конфиг собирается из `[tg]` (`build_config`); не добавлять туда поля, которых нет в
  `tg_ws_proxy_plus::config::Config`.
- `tracing`-фильтр обязан пропускать `target = "engine"`: движок пишет журнал через
  `tracing::info!(target: "engine", …)`, и при фильтре только `blokirovka=info` эти строки
  молча терялись в файле. Сейчас в фильтре `blokirovka=<level>,engine=<level>,warn`.
- Старый скрытый стол (`CreateDesktopW` + `STARTUPINFO.lpDesktop`) остался в
  `components::process` для внешнего sing-box, но для Telegram и обхода DPI больше не
  используется.
- Постоянные права (`platform::elevate`): задача `\Blokirovka\Launch` создаётся только из
  XML в UTF-16 LE с BOM (у `schtasks` есть требование к кодировке), в XML **нет триггеров** —
  она запускается только по `schtasks /Run`. Не добавлять ей расписание: она не должна
  срабатывать сама. Маркер `runtime/elevated.ready` — единственный признак, что задача есть;
  при неудачном удалении из-под непривилегированного процесса маркер остаётся, иначе
  ярлык перестал бы работать без видимой причины.
- Делегирование запуска делается до захвата мьютекса и только для обычного (`--silent`
  и `--multi` пропускают его). Задача запускает exe с `--elevated` — этот флаг запрещает
  повторное делегирование, иначе получится цикл. Повышенный экземпляр ждёт мьютекс до
  1,5 с: он может стартовать раньше, чем завершится процесс, который его запустил.
- Ярлык в меню «Пуск» создаётся через PowerShell + WScript.Shell и кэшируется в
  `runtime/shortcut.txt`; при переносе exe ярлык пересоздаётся. Без ярлыка Windows Search
  не находит приложение.
- WARP (Cloudflare) забирает маршруты (`0.0.0.0/5`, `128.0.0.0/3` через `192.0.2.1`) и
  ставит WFP-фильтры: при включённом WARP `sing-box` не может открыть ни один сокет
  (`access permissions`, WSAEACCES) даже без TUN. Проверено: с `auto_detect_interface`
  падает всё, без него работает только direct, VLESS через WARP не поднимается. Поэтому
  VPN при WARP переводится в `SubState::Paused` с баннером «Выключить WARP»; сам WARP
  приложение не отключает. Auto в это время спит, чтобы не воевать с чужим туннелем.

- `pill` рисуется вручную по галлее, а не через `Frame`: `Frame` внутри
  `horizontal_wrapped` не переносится целиком и растягивает карточку за правый край.
  Для кликабельной версии остаётся `pill_button`.
- Отладочный флаг `--page <экран>[:вкладка]` открывает нужный экран при старте
  (`--page zapret:1` — вкладка «Домены»). Так проверяются экраны снимком, когда
  клик по повышенному окну недоступен.

- `FLOW`-слой WinDivert (`components::sensor`): в фильтре `WinDivertLayer::Flow`
  нельзя использовать пакетные поля `tcp.DstPort`/`udp.DstPort` (`Invalid parameter`),
  нужны `tcp`/`udp` с `remotePort`. В тестах добавлена проверка обоих фильтров через
  `WinDivertHelperCompileFilter` (`windivert::validate_filter`).
- Автовыбор/живучесть VPN: `tcp_ping` видит только SYN+ACK и не ловит мёртвый VLESS,
  поэтому движок при `proxy_ok == Some(false)` через 7+ с работы бракует узел на
  5 минут (`vpn_bad_servers`) и автоматически переключается на живой не-RU сервер.
  Широкие корни инфраструктуры (`google.com`, `cloudflare.com`, `github.com`,
  `steampowered.com`, `bing.com`) и шум сенсора (`kws*.co.uk` от TgWsProxy,
  captive-portal, голые IPv6/ECH без SNI) не попадают в `split_domains`/`hostlist_extra`
  и не вызывают каскадных перезапусков движков. При старте/переключении VPN/Zapret
  сбрасывается локальный кэш DNS (`flush_dns`), а `sing-box` DNS использует `ipv4_only`
  в сплит-режиме против таймаутов битого IPv6 у провайдеров.

- Сайдбар (`app.rs` + `widgets::nav_item_animated`): ширина анимируется через
  `animate_bool_with_time`, а координата X иконки зафиксирована по центру
  свёрнутой колонки, чтобы иконки не скакали при сворачивании/разворачивании.
- Меню трея (`platform::tray` + `winapi::apply_tray_menu_theme`): для тёмной темы
  вызываются `SetPreferredAppMode` (#135) и `FlushMenuThemes` (#136) из `uxtheme.dll`
  на потоке трея и при смене системной темы.
- Диагностика памяти: `GpuQuery` в `core::metrics` закрывает PDH-хэндл в `Drop` и при
  ошибке добавления счётчика; `Engine` освобождает `Sampler` сразу при уходе с экрана
  «Сервисы», а `sensor.rs` ограничивает `proc_cache` (1024) и `MAX_FLOWS` (2048).

## Снимки интерфейса без кликов по повышенному окну

- Приложение запускается с правами администратора, а обычный PowerShell — нет. UIPI
  блокирует и `mouse_event`, и `PostMessage` в такое окно, поэтому «кликнуть по скриншоту»
  из непривилегированного скрипта нельзя: клики уходят в окно под курсором.
- Чтобы снять экран без прав, собирается отдельный экземпляр: скопировать
  `target\release\blokirovka.exe` **вместе с `WinDivert.dll` и `WinDivert64.sys`** в
  временную папку, положить рядом пустой `portable.flag` (данные уйдут в `data\`) и
  запустить `blokirovka.exe --multi` — флаг `--multi` пропускает делегирование в задачу
  Планировщика, процесс остаётся непривилегированным.
- Без `WinDivert.dll` рядом с exe загрузчик показывает модальное «code execution cannot
  proceed because WinDivert.dll was not found» — это не баг сборки.
- Захват делать с `SetProcessDPIAware()` и `CopyFromScreen` по `GetWindowRect`; окно
  поднимать через `SetWindowPos(HWND_TOPMOST)` (без фокуса), иначе снимок ловит чужие окна.
- `cargo build --release` падает с «Отказано в доступе», если приложение запущено: exe
  занят. Windows разрешает **переименовать** работающий файл, поэтому
  `Rename-Item target\release\blokirovka.exe blokirovka.old.exe` освобождает имя;
  после закрытия приложения `blokirovka.old.exe` нужно удалить.

## Иконочный шрифт

- Набор — **Lucide** (ISC, https://lucide.dev/icons). В `assets/fonts/Lucide.ttf`
  лежит подмножество только используемых глифов (80 шт., ~30 КБ); файл вшит в
  бинарник через `include_bytes!`. Лицензия — `assets/fonts/LICENSE-Lucide.txt`.
- Кодовые точки — в `Icon::glyph()` (`src/ui/icons.rs`), имена Lucide — в комментариях
  рядом. `icons::draw` рисует глиф кеглем `size × 1.2`: Lucide занимает квадрат 24×24
  с полем 2 px, коэффициент возвращает видимый размер к `rect`.
- Добавить иконку: скачать `lucide.ttf` и `lucide.css` с unpkg
  (`lucide-static@latest/font/`), взять код из CSS, добавить вариант `Icon` и строку
  `cp(0x…)` в `glyph()`, затем пересобрать подмножество:
  `python tools/make_lucide.py <lucide.ttf>` (скрипт сам читает коды из `icons.rs`).
  Проверить `cargo test` и экран.
- Семейство `icons` обязательно содержит Inter вторым шрифтом: epaint ищет символ-
  замену `?` в каждом семействе, а в Lucide его нет. Без Inter каждый старт пишет
  `WARN Failed to find replacement characters` и неизвестный код рисуется пустым.
- Иконка exe/трея по-прежнему рисуется кодом (`platform/icon.rs`), `.ico`
  генерируется `python tools/make_ico.py` и встраивается `build.rs` через `windres`.

## Zapret на движке Flowseal (winws2, 2.0.0)

- Приложение запускает настоящий `winws2.exe` из пакета Flowseal 2.0.0
  (zapret2 core, lua-рецепты), а не встроенную reimplementацию. Пакет ищется
  в порядке: `data\components\flowseal` (наш экземпляр, управляемый) →
  `D:\useless\zapret` и другие типовые места (только чтение).
- Аргументы берутся из `.bat`-профиля: парсер в `components/flowseal.rs`
  собирает многострочный `start … ^` (пустые строки между строками - норма
  для 2.0.0, cmd их «съедает»), подставляет `%BIN%/%LISTS%/%LUA%`,
  `%GameFilterTCP/UDP%` (наша карта Game Filter, «12» = выключен) и
  `%YoutubeWSOptions%/%YoutubeWSProfile%` (наша настройка YouTube WS).
  Блоки с пустым `--filter-tcp=` (старый пакет без GameFilter) выбрасываются
  целиком - иначе winws падает с «Invalid port filter».
- Пользовательские списки `*-user.txt` создаёт `ensure_user_lists` (как
  `load_user_lists` в service.bat): батники 2.0.0 ссылаются на них напрямую.
  Наши домены (KittyTune + `hostlist_extra`) дописываются в
  `list-general-user.txt`, VPN-серверы - в `ipset-exclude-user.txt`,
  игровые домены - в `list-exclude-user.txt` (античит вне Zapret).
- IPSet Filter: «Нет» = заглушка `203.0.113.113/32`, «По списку» = полный
  `ipset-all.txt` из `.backup` (как «IPSet Switch»). Переключение только для
  управляемого пакета в data; внешний пакет пользователя не трогается.
- Блокировка QUIC (`block_quic=false` по умолчанию) вычёркивает 443 из
  `--wf-udp-out=` и выбрасывает блоки с `--filter-udp=443`, сохраняя порядок
  аргументов (zapret2 чувствителен к порядку шаблонов `--template/--import`).
- Живой тест пакета (оба поколения): `FS_PACK=<папка пакета> cargo test
  flowseal -- --include-ignored`.

## Игра и драйвер WinDivert (починено)

- Каждый рестарт winws заново ставит службу WinDivert (событие 7045 в
  системном журнале; ~270 раз за неделю). Пока игра/античит активны, это
  роняло Fortnite: серии `referenced by other objects (exit code: 10)`.
- Правила теперь такие: в игре (даже свёрнутой) работающий winws не
  перезапускается (смена профиля/настроек ждёт выхода), повторы после сбоя
  не чаще раза в 5 минут, чужие winws не убиваются, драйвер не выгружается.
  Первый запуск winws при уже запущенной игре разрешён (как у обычного
  Flowseal, запущенного до игры).
- Пачки «настройки сохранены» применяются одним перезапуском через 1,5 с
  тишины (`dpi_cfg_changed_at`), а не на каждый тумблер.
- Сенсор блокировок при движке Flowseal не стартует вовсе: его хэндлы
  WinDivert только провоцировали конфликт при перезапусках.
- Служба WinDivert может висеть в состоянии RUNNING без ключа в реестре
  («помечена на удаление») - это норма после остановки; ключ исчезает до
  перезагрузки, новый запуск ставит службу заново.

## Подбор профилей = тестер Flowseal

- Прогон подбора повторяет стандартный тест его тестера (`utils/test
  zapret.ps1`): 12 HTTP-целей из `utils/targets.txt`, HEAD `curl -I
  --http1.1 --noproxy *`, `-m 4 --connect-timeout 2`, OK = exit 0
  («получен любой HTTP-ответ»), Best = максимум OK. Цели - в `PROBE_TARGETS`
  (`src/core/runtime.rs`).
- Отличия от тестера: TLS1.2/1.3-варианты и пинги не повторяем (на выбор не
  влияют, время утраивают); VPN на время подбора ставится на паузу и
  возвращается автоматически (`bench_restore_vpn`) - иначе YouTube и Discord
  идут через туннель, а не через Zapret; IPSet ставится в «any»
  (`bench_restore_ipset`) и возвращается после, как у тестера.
- Привязка `--local-port 39500+` в пробах - ТОЛЬКО для изолированного
  подбора встроенного движка (`flowseal_pack.is_none()`). Для настоящего
  winws привязка врёт результаты: порты сидят в TIME_WAIT и curl мгновенно
  падает - профиль получал 4/12 вместо 12/12 (замер 08.12: без привязки
  стабильно 12/12, с ней 9-11/12).
- YouTube WS не влияет на пробу сайтов (12/12 и с ним, и без); с WS у ALT11
  googlevideo хуже - режим стоит менять только если видео реально не грузится.
- Журнал per-профиль: `HTTP OK / ERR` + строка «не прошли: …» с именами
  срезанных целей. «Рабочие» = Discord (дискорд/шлюз/CDN) и YouTube
  (ютуб/обложки/видео-редирект) открылись одновременно.

## Обновление Zapret (Flowseal) в один клик

- Раз в 6 часов движок тихо сверяет `LOCAL_VERSION` из service.bat нашего
  пакета с `version.txt` Flowseal на GitHub (`flowseal::VERSION_URL`).
  Внешний пакет (D:\useless\zapret) не проверяется и не трогается.
- Если вышла новее - плашка «Доступно обновление Zapret (Flowseal) X.Y.Z»
  во вкладке Zapret с кнопкой «Обновить»: останавливается winws, пакет
  качается через общий конвейер установок (GitHub API, SHA-256,
  безопасный zip, прогресс в UI), пользовательские списки
  `lists/*-user.txt` переносятся в новый пакет, Zapret перезапускается сам
  (apply_install_results сбрасывает ключи подсистем).
- Компонент `Component::Flowseal` в `components/download.rs`; install в
  целевую папку идёт «поверх» (без backup-переименования, как у sing-box).
- НЕ ПРОВЕРЕНО вживую: реальное обновление на новую версию. Проверка версии
  и загрузчик покрыты только компиляцией; первая настоящая проверка - когда
  Flowseal выпустит версию новее 2.0.0.

## Заметки UI (08.12)

- Переключение VPN-серверов при потере узла и при обрыве работает только
  при включённом «Авто»; вручную выбранный сервер не подменяется.
- Шапки вкладок VPN / Zapret / TgWsProxy: при выключенной подсистеме под
  статусом пусто; имя сервера, протокол, режим и профиль появляются с
  плавным появлением при запуске.
- «Telegram не работает» объясняется состоянием TgWsProxy: выключен - так и
  пишется; упал - причина из `tg.detail`.
- Занятый порт TgWsProxy (сторонний клиент, WSAEADDRINUSE / 10048) теперь
  отдельная ошибка с повтором раз в 3 с. Распознавание идёт по тексту
  ошибки встроенного прокси: если формулировка другая, сработает общий путь.
- «Поделиться» добавляет в ссылку фрагмент `#BLOKIROVKA`, чтобы v2raytun
  показывал подписку по-нашему, а не именем хоста.
- Карточка подписки: лого приложения вместо глобуса; «N серверов», трафик и
  «до даты» - без точек-разделителей.

## Конфликт с другим VPN (Happ) - 08.12

- Причина «VPN не работает вообще» (Италия, все режимы, Google не грузится):
  у пользователя параллельно запущен Happ. Его туннель (happ-tun) держит
  маршрут по умолчанию (RouteMetric 0), наш sing-box видит «default interface
  Ethernet», но dial до узла уходит в чужой туннель и умирает по таймауту
  (context deadline exceeded 15 с). Happ при этом работает - его core в своём
  же списке direct-процессов.
- Проверено вживую: Happ подключён к тому же узлу Италии
  (195.133.82.211:443, 7 соединений); наш sing-box в изоляции с этим же
  outbound - таймаут только пока Happ включён; покетмон показывает, что SYN
  нашего sing-box уходит на 172.18.0.1 (адаптер happ-tun), а не в сеть.
- Решение в коде: движок раз в 2 с смотрит, чей адаптер держит маршрут по
  умолчанию (GetBestRoute + GetIfEntry, winapi::default_route_adapter_description).
  Если это чужой TUN/TAP/WireGuard-адаптер (а не наш sing-tun при работающем
  TUN-режиме) и VPN включён - в Snapshot попадает foreign_vpn, Обзор показывает
  «Другой VPN мешает» и объяснение «выключите его и переподключите VPN здесь»,
  во вкладке VPN под метаданными сервера - красная строка с именем адаптера.
  В журнал пишется «включён другой VPN (...)». «Работает вручную» в этой
  ситуации больше не показывается.
- НЕ ПРОВЕРЕНО вживую: строка в Обзоре/VPN при включённом Happ - нужен
  работающий VPN рядом с Happ (детект сработал в логике, но пользователь ещё
  не включал VPN после обновления). Также не проверено: работает ли наш VPN
  при выключенном Happ - предполагаем да (узел жив, outbound совпадает с
  сырой ссылкой), проверить пользователю.

## Прочие правки 08.12

- Статус Zapret: «профиль general (ALT11)» без хвоста «· проверено».
- --check больше не считает Flowseal-профиль ошибкой: с пакетом профиль
  проверяется по списку батников (раньше падал на «general (ALT11)»).
- Шапка VPN выровнена по TgWsProxy (вертикальное центрирование, отступ 3 px).
- Убрана строка-подсказка под карточками режимов VPN.
- Карточка «Локальный прокси»: подпись «Только настроенные программы».
- Журнал: длинные строки обрезаются с «…» по фактической ширине
  (моноширинная метрика), переноса на новую строку больше нет.

## Финальный диагноз узлов VPN (08.12, вечер) - уточнение

Уточнение к «Конфликт с другим VPN»: Happ - часть картины, но главная причина
глубже. Замеры при выключенном Happ (туннелей нет вообще):
- Все узлы подписки на порту 443 (7 шт. + новый 91.215.43.168) - TCP
  подключается мгновенно, но НИКТО не проходит: ни наш клиент, ни OpenSSL с
  любым SNI, ни настоящий Chrome, ни резка ClientHello на части (1 байт, 5
  байт, пополам, по 16/64 байта). Операторский фильтр принимает TCP и глотает
  данные к этим адресам. Обычные зарубежные сайты на 443 работают.
- Единственный рабочий для нашего клиента узел - «Белые списки»
  178.248.232.105:56443 (не 443). Проверено вживую: наш sing-box через него,
  google -> 204.
- Провайдер подписки отдаёт нашему UA то же, что v2rayNG/v2rayTun (ключи
  совпадают). Список Happ совсем другой (86 КБ, зашифрованный формат Happ) и
  выдаётся только с X-HWID (без него HTTP 400 «Enable HWID»). Т.е. рабочие
  зарубежные узлы у провайдера есть, но только в HWID-выдаче. Парсить
  Happ-формат не стали (проприетарный).
- Пинг в probe.rs считал узел живым по факту TCP-подключения (мёртвые узлы
  получали «9 мс»), из-за этого Авто выбирал мёртвые узлы и циклил:
  переключение -> probe fail -> другой узел -> через 5 мин снова. Исправлено:
  живость подтверждается ответом сервера на ClientHello
  (measure_stream_rtt), без отката к времени TCP-подключения.
- Авто при чужом VPN больше не перебирает узлы и не выключает VPN (guards в
  failover_vpn_server и местах вызова).
- Карточка VPN в Обзоре желтеет (warn), когда чужой VPN мешает или узел
  мёртв; заголовок VPN-шапки выровнен по Zapret/TgWsProxy (кнопка «+» в ряду
  заголовка).
- НЕ ПРОВЕРЕНО вживую: как Авто ведёт себя теперь (нужно включить Авто и
  посмотреть, что он садится на 56443 и держит), жёлтая карточка и новая
  шапка на экране.

## Авто и служебные домены (08.12, ночь)

- Авто включал VPN только «по требованию» (сигнал сенсора), а в режиме
  Flowseal сенсор отключён - chatgpt/spotify не открывались, а VPN не
  поднимался; и наоборот: как только пробы зеленели, VPN выключался «за
  ненадобностью». Исправлено: доказанный пробами сбой (vpn_only_failing)
  сам является основанием включить VPN; пока сайты не отвечают, VPN не
  выключается (исключение - Telegram, ему нужен TgWsProxy, а не VPN).
- Служебные домены агентского API (z.ai, bigmodel.cn, zhipuai.cn) при старте
  гарантированно добавляются в исключения Zapret (hostlist_exclude): его
  фейки ломали TLS до API, оператор эти адреса не блокирует.
- НЕ ПРОВЕРЕНО вживую: сценарий «включил Авто - открыл chatgpt - VPN поднялся
  и держится»; стабильность соединения агентского API при включённом Zapret.

## Удержание VPN после эскалации (08.12, ночь)

- Причина «VPN сам выключился при включённом Авто»: без сенсора (режим
  Flowseal) vpn_demanded никогда не обновляется, а Авто гасил VPN по двум
  веткам: «VPN-сайты не используются» и «прямой путь снова работает»
  (direct_ok_streak считается по базовым сайтам Google/Cloudflare, которые
  работают всегда). Цикл из журнала: 13:55:34 вкл -> 13:55:45 выкл ->
  13:55:51 вкл -> 13:56:06 выкл.
- Исправлено: vpn_hold_until = 30 мин после каждой эскалации доменов в VPN
  (escalate_domains_to_vpn); обе ветки выключения уважают удержание.
  Ручное выключение VPN и переключение Авто снимают удержание.
- Строка действий Авто приведена к единому виду: «Включаю Zapret для …»,
  «Включаю VPN для …» (раньше вперемешку «Zapret для Discord», «VPN для …»).
- НЕ ПРОВЕРЕНО вживую: цикл исчез (нужен сеанс с Авто, chatgpt и Zapret).

## Вечерняя пачка (08.12): запуск, жёлтые состояния, эмодзи, чужой VPN

- Настройка «При запуске приложения» (Настройки, основные): Последнее
  включённое / Включать всё / Ничего. Режим применяется в Engine::new до
  boot-логики Авто (config::StartMode).
- Смена узла при живом VPN: заголовок шапки VPN «Переподключаю…» (жёлтым),
  карточка в Обзоре жёлтая со спиннером вместо галочки, деталь «Переподключаю
  сервер…» / «Запуск…» (Snapshot.vpn_switching; ставится в SelectServer и
  failover, сбрасывается, когда VPN снова Running).
- Эмодзи в именах серверов: display_name больше не режет не-флаговые эмодзи
  (🔥 и т.п.), в шрифты добавлен запасной Segoe UI Emoji (seguiemj.ttf).
  Флаги по-прежнему убираются из текста и рисуются иконкой.
- Чужой VPN (Happ и т.п.) при ВЫКЛЮЧЕННОМ нашем VPN теперь тоже виден:
  winapi::default_route() (GetIfEntry2, тип адаптера + имя), свой TUN
  отсекается по маске /30 подсети 198.18.0.0/30. Причина обрыва -
  NetCause::ForeignVpn («интернет забрал себе другой VPN»), а не «провайдер».
  «Починить» убивает чужие VPN-процессы (winapi::kill_foreign_vpn_processes,
  список Happ/WireGuard/v2rayN/Clash/…, свой sing-box исключён по pid) и
  останавливает службу happd. НЕ ПРОВЕРЕНО вживую: убийство Happ кнопкой.
- ChatGPT через единственный рабочий узел (Белые списки 56443): туннель
  работает (api.openai.com отвечает 401 без ключа), но chatgpt.com и
  spotify через него не открылись в замере. Похоже, выход узла не подходит
  для ChatGPT. Это ограничение подписки, не баг приложения.

## Пачка 6 (08.12, ночь): эмодзи, монограмма, шапка, Zapret и наш API

- Эмодзи-шрифт (Segoe UI Emoji) добавлен и в семейства medium/semibold -
  до этого имена серверов рисовались знаками вопроса.
- Карточка подписки: монограмма сервиса (первая буква) вместо лого
  приложения; строка «N серверов · трафик · до даты» поднята к названию.
- Шапка VPN: пинг/протокол/страна справа от заголовка (карточка больше не
  растёт вниз), мёртвый узел - «Нет связи» красным.
- Карточка VPN в Обзоре: запуск/пересадка - жёлтая с спиннером; VPN поднят,
  но трафик не идёт - красная, крестик, «не отвечает».
- Zapret и агентский API: в Flowseal-пакете исключения из настроек теперь
  реально пишутся в list-exclude-user.txt (раньше их читал только встроенный
  движок), служебные домены (z.ai, bigmodel.cn, zhipuai.cn, зеркало
  z.ai.a1.initaa.com) навсегда вне списков: boot-чистка list-general-user,
  защита от возврата через обучение (is_service_domain), при старте Zapret -
  их IP в ipset-exclude-user.txt (профиль «IP TLS» ловит по ipset).
  Проверено вживую: после перезапуска в списке обхода 0 служебных записей,
  в исключениях - все четыре. Рукопожатие api.z.ai при работающем Zapret с
  общими списками не ломалось и до этого (5/5 ОК в тесте с общим списком) -
  финальную проверку делает пользователь под своей нагрузкой.
- НЕ ПРОВЕРЕНО вживую: эмодзи и новая шапка на экране (нужен взгляд
  пользователя), монограмма, красная карточка при мёртвом узле.

## Пачка 7 (08.12, ночь): единый стиль

- Обводки карточек убраны глобально (theme SHAPE.border = 0) + журнал без
  рамки. Затронуто всё: VPN/Zapret/TgWsProxy, Настройки, подписка, поля.
- Наведение: карточки Обзора/TG-режимов заливаются целиком (top-highlight
  полоса осталась только у активной); левая панель - overlay(7); профили
  Zapret и чипы доменов - то же выделение, что везде (без красного ховера
  чипов и без egui-кнопок).
- Кнопки-действия (action_button): скругление как у карточек (radius_control),
  а не пилюли. Круглые кнопки меню подписки - фон card_hover (светлее).
- Настройки: шапка без «ПРИЛОЖЕНИЕ» и подписи; блок «Запускать сервисы:» -
  подпись сверху, кнопки под ней.
- Эмодзи: display_name снова убирает все эмодзи из текста (монохромные
  глифы Segoe UI Emoji признаны плохими), вместо них у флага сервера
  рисуются цветные точки-значки (draw_emoji_dots: 🔥⚡💧🧶🧣💎✨).
  Честное ограничение: egui не умеет цветные эмодзи-шрифты вовсе.
- Кнопка разворота серверов: тултип «Развернуть»/«Свернуть».
- Шапка VPN: метаданные (пинг/протокол/страна) подняты выше (add_space 2,
  межстрочный зазор 5).
- НЕ ПРОВЕРЕНО вживую: весь визуал (нужен взгляд пользователя).

## Пачка 8 (08.12, ночь): линии, статусы VPN, смайлики

- «Кусочки сверху» убраны полностью: top_highlight больше не рисуется нигде
  (card, action_card, draw_overview_card, gradient_pill).
- Статусы VPN по правилу «зелёный = 100% подтверждено»: пробы прошли -
  «Подключено» зелёным; sing-box жив, но трафик не подтверждён - жёлтый
  «Проверяю…»; пересадка узла - жёлтый «Переключаю сервер…» (больше не
  «Запуск»); узел не пропускает трафик - красный «Не отвечает». Орб и
  карточка в Обзоре следуют той же схеме.
- display_name снова оставляет не-флаговые эмодзи в именах (пользователь
  отверг точки-значки); Segoe UI Emoji рисует их монохромом - известное
  ограничение egui, цветные шрифты не поддерживаются в принципе.
- Карточка подписки VPN: монограмма-«S» убрана, название прижато влево.
- Шапка VPN: строки метаданных ужаты до 12 px с зазором 2 - низ блока
  совпадает с низом «Подключено», «подбородка» нет.
- НЕ ПРОВЕРЕНО вживую: весь визуал.

## Пачка 9 (08.12, ночь): «VPN забирает рабочие домены»

- Корень жалобы «с BLOKIROVKA перестаёт работать то, что работает без него»:
  при старте VPN в раздельный список попадали домены ИИ-сервисов, среди них
  логин-инфраструктура Google (accounts/myaccount/play/ogs/apis.google.com,
  gstatic, fonts.googleapis и т.д.) - через слабый узел ломался вход в
  аккаунт во всех сервисах Google.
- Исправлено: DIRECT_ONLY_DOMAINS (логин-инфраструктура Google/Microsoft/
  GitHub-raw, телеметрия statsig/featuregates, антибот hcaptcha/arkose/
  sift/forter, CRL, speedtest) вычеркивается из раздельного списка при
  сборке конфига и из всех путей эскалации Авто (is_direct_only_domain).
  Проверено вживую: в маршруте VPN больше нет accounts.google.com и прочих
  (211 доменов вместо 289).
- Статусы: карточка в Обзоре при запуске/пересадке - жёлтая целиком
  (заголовок и подпись цветом состояния); в шапке VPN «Не отвечает» и
  «Отключено» - белый текст при красном орбе.
- Тултип instant_tooltip - без переноса строк (было «Разверн/уть» у края).
- НЕ ПРОВЕРЕНО вживую: «Управление аккаунтом» Google при включённом VPN,
  жёлтая карточка в Обзоре при первом запуске.

## Пачка 10 (08.12, ночь): статусы доведены до конца

- Причина «загорается сразу зелёным»: пачка 9 упала на середине (тултип -
  другой якорь), правка карточки Обзора и шапки не применилась; зелёный
  горел по факту «sing-box запущен», а не по подтверждению проб.
- Доделано: карточка Обзора - зелёный только при proxy_ok = true; пока
  не подтверждено - жёлтый «проверяю…»; новое состояние vpn_searching:
  Авто перебирает узлы (текущий мёртв, но остались незабракованные) -
  жёлтый «Проверяю серверы…» и в шапке, и в Обзоре; красный «Не отвечает» -
  только когда пробовать больше нечего. Тултип без переноса и цветные
  подписи занятой карточки применены (не применились в пачке 9).
- НЕ ПРОВЕРЕНО вживую: полный цикл (запуск -> жёлтый поиск -> красный ->
  зелёный) на глазах пользователя.

## Пачка 11 (08.12, ночь): пересадка сервера без «Запуск…»

- Во время пересадки sing-box проходит фазу Stopping, и флаг переключения
  в снапшоте (state == Starting) сбрасывался - в шапке мелькало «Запуск…».
  Теперь флаг держится весь цикл (Starting + Stopping) и в шапке всё это
  время «Переключаю сервер…» жёлтым; ручное выключение показывает
  «Отключаю…» (раньше тоже падало в «Запуск…»).
- НЕ ПРОВЕРЕНО вживую: переключение сервера на глазах пользователя.

## Пачка 12 (08.12, ночь): «зелёный, но сайты не открываются»

- Узел «Белые списки» горел зелёным: proxy-пробы (Google и т.п.) проходили,
  а ChatGPT/Spotify/Gemini через него не открывались. Добавлено vpn_partial:
  узел жив, но ИИ/Spotify/Instagram/Netflix по health Down/Degraded - не
  зелёный. Шапка VPN: жёлтый «Открывается не всё»; Обзор - жёлтая карточка
  с подписью «открывается не всё».
- В Авто такой узел через 20 с бракуется и пробуется следующий, пока есть
  незабракованные (журнал: «часть сайтов через узел не открывается»).
- Надписи в карточках больше не перекрашиваются (только иконка, фон,
  бейдж); подпись занятой карточки - text_dim, как строка профиля Zapret.
- Перезапуск соединения (после stop_vpn, если VPN был поднят) -
  «Переподключаю…» в шапке и «переподключаю…» в Обзоре, не «Запуск…».
- НЕ ПРОВЕРЕНО вживую: все четыре состояния на глазах пользователя.

## Пачка 14 (08.12, ночь): «Запуск…» только один раз за сессию

- Мелькание «Запуск…» при поиске серверов давали пути перезапуска соединения,
  не проходящие через stop_vpn (ретрай ensure_vpn, валидация конфига) -
  их невозможно перечислить по одному.
- Решение: счётчик vpn_start_seq (растёт на каждом входе в Starting,
  сбрасывается в 0 при ручном включении). «Запуск…» в шапке и «запуск…»
  в Обзоре - только когда счётчик <= 1; все последующие подъёмы -
  «Переподключаю…».
- НЕ ПРОВЕРЕНО вживую: цикл Авто с несколькими сменами узлов.

## Следующие шаги (по приоритету)

1. Ручной чек-лист выше: трей → админ → VPN (включая Rust-ядро) → Zapret → hosts ИИ.
2. Маршрутизация по приложениям (`process_name`) в `singbox::build_config`.
3. Подпись/установщик, затем автообновление.
4. Держать `docs/ROADMAP.md` в актуальном состоянии при каждом изменении объёма работ.

## Стиль работы

- Комментарии и пользовательские строки — по-русски, код и имена — по-английски.
- Перед коммитом: `cargo check`, `cargo test`, `--check`.
- Не добавлять тяжёлые зависимости: цель — минимальное потребление памяти и быстрый старт.
