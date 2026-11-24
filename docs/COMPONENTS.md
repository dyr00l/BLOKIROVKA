# Компоненты (sidecar-процессы)

Приложение не реализует протоколы само — оно **управляет проверенными бинарниками**.
Так меньше кода, выше совместимость и проще обновление.

Все компоненты лежат в `%LOCALAPPDATA%\Blokirovka\components\`:

```
components\
  singbox\   sing-box.exe, wintun.dll
  zapret\    winws.exe, WinDivert.dll, WinDivert64.sys, *.bat, lists\
  tgws\      TgWsProxy.exe
```

Путь к каждому можно переопределить в `config.toml` (`[components] singbox_path`, `zapret_path`,
`tgws_path`). Если путь не задан — используется каталог по умолчанию.

## sing-box — VPN-ядро

| | |
|---|---|
| Что | Универсальный прокси-клиент (VLESS+REALITY, VMess, Shadowsocks, Hysteria2, TUIC) |
| Откуда | GitHub `SagerNet/sing-box`, релизный zip (Windows amd64) |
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

## Zapret (winws) — обход DPI

| | |
|---|---|
| Что | `winws.exe` из сборки Flowseal (`zapret-win-bundle`) |
| Откуда | GitHub `Flowseal/zapret-discord-youtube` (zip релиза) |
| Запуск | `winws.exe <аргументы стратегии> --hostlist=<сгенерированный список>` |
| Требования | Права администратора, WinDivert (идёт в комплекте) |

Стратегии **не запускаются как .bat**. Парсер читает `.bat`, склеивает caret-переносы,
вырезает неразрешённые `%GameFilterTCP%`/`%GameFilterUDP%`, сохраняет секции `--new` и
превращает команду в argv. Затем к каждому `--hostlist=` дописывается сгенерированный
hostlist с доменами проблемных сервисов (сейчас `--ipset-exclude` пропускается).

Автоподбор: стратегии перебираются по очереди, для каждой проверяется доступность целей;
выигрышная запоминается в `config.toml` → `[dpi.best_by_network]` для текущей сети.

## TgWsProxy — Telegram

| | |
|---|---|
| Что | Официальный `TgWsProxy_windows.exe` (сохраняется как `TgWsProxy.exe`) |
| Откуда | GitHub `Flowseal/tg-ws-proxy` |
| Запуск | `TgWsProxy.exe` с `config.json` рядом (portable-режим) |
| Порт | `127.0.0.1:1443` (настраивается) |

Конфиг пишется в `TgWsProxy_data\config.json` рядом с exe: порт, secret, режим CF-прокси,
HTTP/2. Ссылка `tg://proxy?server=127.0.0.1&port=…&secret=…` формируется и копируется из UI.
Если процесс упал — супервизор поднимает его с задержкой и ограничением попыток.

## Супервизор процессов

`src/components/process.rs`:

- запуск с `CREATE_NO_WINDOW`, stdout/stderr построчно уходят в лог;
- Job Object с `KILL_ON_JOB_CLOSE` — при выходе приложения (в том числе аварийном) дочерние
  процессы гарантированно умирают, «сирот» не остаётся;
- перезапуск с backoff, счётчик падений, состояние `Off/Starting/Running/Error/NotInstalled`.

## Загрузка и проверка

`src/components/download.rs`:

- HTTPS через `reqwest` (rustls), потоковая запись, ограничение размера;
- SHA-256 для файлов, где он известен;
- безопасная распаковка zip: запрет абсолютных путей и `..`, лимит на число файлов;
- прогресс отдаётся в UI через `Arc<Mutex<…>>` (фаза, проценты, байты).

## Почему sidecar, а не своя реализация

1. VLESS/REALITY/Hysteria2/TUIC и WinDivert — большой объём тонкой работы, где ошибки стоят
   пользователю доступа в сеть.
2. Апстрим-бинарники обновляются независимо; нам достаточно подменить файл.
3. Отладка: видно ровно то, что запущено, аргументы пишутся в лог.
