<div align="center">
  <img src="./docs/logo.png" width="112" height="112" alt="BLOKIROVKA" />
  <h1>BLOKIROVKA</h1>
  <p><strong>Нативное приложение для Windows в трее: VPN, обход DPI (Zapret) и TgWsProxy в одном окне.</strong></p>
  <p>
    <a href="https://dyr00l.github.io/BLOKIROVKA/">Сайт</a> ·
    <a href="https://github.com/dyr00l/BLOKIROVKA/releases/latest">Релизы</a> ·
    <a href="https://t.me/BLOKIROVKA_APP">Telegram</a> ·
    <a href="https://discord.gg/B86BVyqn6D">Discord</a>
  </p>
  <p><sub><a href="./README.md">English</a> · Русский</sub></p>
</div>

BLOKIROVKA заменяет связку из отдельного VPN-клиента, батников `winws.exe` и `TgWsProxy.exe`. Приложение работает в системном трее, само проверяет доступность сервисов и пускает каждый сайт или программу по нужному маршруту.

## Скриншоты

<p align="center">
  <a href="./docs/screenshots/overview.png"><img src="./docs/screenshots/overview.png" width="420" alt="BLOKIROVKA Обзор" /></a>
  <a href="./docs/screenshots/vpn.png"><img src="./docs/screenshots/vpn.png" width="420" alt="BLOKIROVKA VPN" /></a>
</p>
<p align="center">
  <a href="./docs/screenshots/zapret.png"><img src="./docs/screenshots/zapret.png" width="278" alt="BLOKIROVKA Zapret" /></a>
  <a href="./docs/screenshots/tgws.png"><img src="./docs/screenshots/tgws.png" width="278" alt="BLOKIROVKA TgWsProxy" /></a>
  <a href="./docs/screenshots/settings.png"><img src="./docs/screenshots/settings.png" width="278" alt="BLOKIROVKA Настройки" /></a>
</p>
<p align="center"><sub>Обзор · VPN · Zapret · TgWsProxy · Настройки (нажмите на любой скриншот для полного размера)</sub></p>

## Скачать

Актуальные сборки для Windows 10/11 (x64) доступны в разделе [Релизы](https://github.com/dyr00l/BLOKIROVKA/releases/latest):

- `BLOKIROVKA-Setup.exe` для стандартной установки в систему с ярлыками и автозапуском.
- `BLOKIROVKA-Portable.zip` для запуска из любой папки (`BLOKIROVKA.exe` + `WinDivert`).

Локальный прокси и `TgWsProxy` работают без прав администратора. Для системного TUN и драйвера `WinDivert` достаточно одного подтверждения UAC.

## Возможности

**Auto** проверяет ключевые сервисы и подключает обход только там, где он нужен: сначала напрямую, затем встроенный Zapret и только при необходимости точечный VPN. Рабочие профили и серверы запоминаются отдельно для каждой сети.

**VPN** поддерживает подписки `v2rayNG` / `v2rayTun` и отдельные ключи (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `wg://`). Доступны раздельный режим, полный туннель и локальный прокси. Параллельный подбор проверяет все серверы подписки в точном порядке на реальных сайтах и фильтрует рабочие узлы.

**Встроенные Zapret и TgWsProxy** работают прямо внутри процесса без отдельных `winws.exe` и `TgWsProxy.exe`. Движок `sonicdpi` + `WinDivert` сам подбирает рабочий профиль (поддерживаются и пакеты Flowseal), а Telegram-прокси восстанавливает зависшие медиа-потоки и копирует готовую ссылку `tg://proxy?...` в один клик.

**Игровой режим** определяет полноэкранные игры и ставит фоновые проверки на паузу, чтобы не вызывать микрофризов. Активную игру можно добавить в исключения VPN одной кнопкой на вкладке «Маршруты».

## Сборка из исходников

Требуется Windows x64 и Rust (GNU-тулчейн и путь к WinDivert уже настроены в `rust-toolchain.toml` и `.cargo/config.toml`).

```powershell
git clone https://github.com/dyr00l/BLOKIROVKA.git
cd BLOKIROVKA
cargo test
.\build.ps1 -Dist -Check
```

Готовые `BLOKIROVKA-Setup.exe` и `BLOKIROVKA-Portable.zip` появятся в папке `dist/`. Настройки и логи хранятся в `%LOCALAPPDATA%\Blokirovka`.

## Лицензия

[MIT](LICENSE)
