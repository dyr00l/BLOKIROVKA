# Компоненты

Приложение состоит из собственных движков и одного внешнего бинарника:

- **VPN** — внешний `sing-box.exe` (sidecar, управляется супервизором);
- **обход DPI** — встроенный движок sonicdpi + WinDivert в нашем процессе;
- **Telegram** — встроенное ядро TgWsProxy+ в нашем процессе.

Встроенные движки — это вендоренные Rust-пакеты в `vendor/`, а не отдельные процессы.
Их обновление = обновить исходники и пересобрать приложение.

## sing-box — VPN-ядро

| | |
|---|---|
| Что | Универсальный прокси-клиент (VLESS+REALITY, VMess, Shadowsocks, Hysteria2, TUIC) |
| Откуда | GitHub `SagerNet/sing-box`, релизный zip (Windows amd64) |
| Где лежит | `%LOCALAPPDATA%\Blokirovka\components\singbox\` |
| Запуск | `sing-box run -c runtime\singbox\config.json` |
| Проверка | `sing-box check -c …` перед каждым стартом |

Конфиг генерируется в `runtime\singbox\config.json` из выбранного сервера:

- **TUN-режим** (нужны права администратора): интерфейс `blokirovka`, DNS-hijack на внутренний
  DNS, правила маршрутизации по `split_domains` + geosite-подобным спискам;
- **полный туннель** — весь трафик в прокси;
- **локальный прокси** (без прав): SOCKS `127.0.0.1:2080`, прямые/прокси-порты `21081/21082`
  для проб.

`wintun.dll` нужен только для TUN. Установщик скачивает `wintun-0.14.1.zip` с wintun.net и
распаковывает `wintun/bin/amd64/wintun.dll`. Если DLL нет — TUN отключается автоматически,
приложение продолжает работать как локальный прокси.

Путь можно переопределить в `config.toml` (`[components] singbox_path`).

## Zapret — встроенный обход DPI

| | |
|---|---|
| Что | Движок sonicdpi (разбор TLS ClientHello/QUIC, desync) + WinDivert |
| Откуда | `vendor/sonicdpi-engine`, `vendor/sonicdpi-platform` (MIT/Apache-2.0) |
| Запуск | поток `dpi-native` внутри `blokirovka.exe` |
| Требования | Права администратора, `WinDivert.dll` + `WinDivert64.sys` рядом с exe |

`build.rs` копирует WinDivert из `vendor/windivert/x64` в `target\<profile>\`, `build.ps1 -Dist`
кладёт их в `dist`. WinDivert распространяется по LGPLv3 — тексты лицензий в `vendor/`.

Профили (`src/components/dpi_native.rs`):

1. **Универсальная** — fake + multidisorder, подходит большинству провайдеров;
2. **Мультисплит** — дробление ClientHello, мягче для Cloudflare;
3. **Агрессивная** — серия фейков для Discord, если обычная не берёт.

Домены сервисов и пользовательские «свои домены» собираются в `TargetSet.sni_patterns`;
IP-адреса и пустые строки отбрасываются. Автоподбор перебирает профили, выигрышный
запоминается в `config.toml` → `[dpi.best_by_network]` для текущей сети.

## TgWsProxy — встроенный прокси для Telegram

| | |
|---|---|
| Что | Ядро TgWsProxy+ (Rust, MIT) |
| Откуда | `vendor/tg-ws-proxy-plus` |
| Запуск | tokio-задача внутри `blokirovka.exe` |
| Порт | `127.0.0.1:1443` (настраивается в `[tg]`) |

Конфиг собирается из секции `[tg]`: хост, порт, secret, режим CF-прокси, HTTP/2, буфер, пул,
тестовые DC. Ссылка `tg://proxy?server=127.0.0.1&port=…&secret=…` формируется и копируется из UI.
Если задача завершилась — движок покажет причину и перезапустит её с задержкой.

## Супервизор процессов

`src/components/process.rs` — только для sing-box:

- запуск с `CREATE_NO_WINDOW`, stdout/stderr построчно уходят в лог;
- Job Object с `KILL_ON_JOB_CLOSE` — при выходе приложения (в том числе аварийном) дочерний
  процесс гарантированно умирает, «сирот» не остаётся;
- перезапуск с backoff, счётчик падений, состояние `Off/Starting/Running/Error/NotInstalled`.

Встроенные движки останавливаются через свой `Handle`: у Telegram — отмена tokio-задачи,
у обхода DPI — флаг + «будильник» на UDP-порт 55555, потому что `recv()` WinDivert блокирующий.

## Загрузка и проверка

`src/components/download.rs` (сейчас только sing-box):

- HTTPS через `reqwest` (rustls), потоковая запись, ограничение размера;
- SHA-256 для файлов, где он известен;
- безопасная распаковка zip: запрет абсолютных путей и `..`, лимит на число файлов;
- прогресс отдаётся в UI через `Arc<Mutex<…>>` (фаза, проценты, байты).

## Лицензии вендоренных движков

| Пакет | Лицензия | Файлы |
|---|---|---|
| sonicdpi | MIT OR Apache-2.0 | `vendor/sonicdpi-LICENSE-MIT`, `-APACHE`, `-THIRD-PARTY.md` |
| TgWsProxy+ | MIT | `vendor/tg-ws-proxy-plus/LICENSE`, `NOTICE.md` |
| WinDivert | LGPL-3.0 | `vendor/windivert/LICENSE` |
| Inter (UI) | OFL-1.1 | `assets/fonts/OFL-Inter.txt` |
| Lucide (иконки) | ISC | `assets/fonts/LICENSE-Lucide.txt` |

При обновлении вендора лицензии и `NOTICE`-файлы обновлять вместе с кодом.
