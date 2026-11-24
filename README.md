# BLOKIROVKA

Одно приложение вместо трёх: **VPN (VLESS/VMess/SS/Hysteria2/TUIC) + обход DPI (Zapret) + TgWsProxy**.
Живёт в трее, запускается с Windows, само решает, что включить для конкретного сайта или приложения.

```
ПКМ по иконке в трее  →  Auto / VPN / Zapret / TgWsProxy / Диагностика / Выход
ЛКМ по иконке         →  открыть окно
```

## Что умеет

- **Auto** — проверяет доступность сервисов (YouTube, Discord, Telegram, ChatGPT, Gemini, Grok,
  Instagram, WhatsApp, Twitch, Spotify, Steam, GitHub) и эскалирует: напрямую → Zapret → VPN.
  Решение запоминается для текущей сети (подсеть /24) и переиспользуется.
- **VPN** — sing-box как sidecar: TUN с раздельной маршрутизацией либо локальный SOCKS/HTTP-прокси
  без прав администратора. Подписки v2rayNG/v2rayTun, список серверов с пингом и автовыбор.
- **Zapret** — winws из Flowseal, 22 разобранные стратегии, автоподбор рабочей и запоминание
  выигрышной стратегии под сеть.
- **TgWsProxy** — официальный прокси для Telegram, конфиг генерируется автоматически,
  ссылка `tg://proxy?...` копируется в один клик.
- **Игровой режим** — при запущенной игре пробы приостанавливаются, чтобы не было микрофризов.

## Сборка

Нужен только Rust (GNU-тулчейн подтянется из `rust-toolchain.toml`):

```powershell
cargo build --release
# или
.\build.ps1
```

Готовый файл: `target\release\blokirovka.exe` (~8–12 МБ, без внешних DLL).

Проверка окружения без запуска интерфейса:

```powershell
.\target\release\blokirovka.exe --check   # пишет check-report.txt рядом с логом
```

## Первый запуск

1. Запустить `blokirovka.exe`. Без прав администратора доступны локальный прокси и интерфейс;
   TUN и Zapret требуют повышения — кнопка есть на «Обзоре» и в «Настройках».
2. Один раз подтвердить UAC. Приложение запомнит права: дальше его можно запускать обычным
   ярлыком из поиска Windows — без «Запуск от имени администратора» и без повторных запросов.
3. Добавить подписку или ссылку `vless://…` на экране **VPN**.
4. Оставить **Auto** включённым — дальше приложение работает само.

Данные: `%LOCALAPPDATA%\Blokirovka` (`config.toml`, `state.json`, `logs\`, `components\`, `runtime\`).

## Документация

| Файл | О чём |
|---|---|
| [docs/PRODUCT.md](docs/PRODUCT.md) | Задача, сценарии, требования |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Модули, потоки, алгоритм Auto |
| [docs/COMPONENTS.md](docs/COMPONENTS.md) | Sidecar-компоненты: что, откуда, как запускается |
| [docs/DECISIONS.md](docs/DECISIONS.md) | Принятые решения и почему |
| [docs/DESIGN.md](docs/DESIGN.md) | UI: экраны, стиль, состояния |
| [docs/SECURITY.md](docs/SECURITY.md) | Права, секреты, загрузки, риски |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Что сделано и что дальше |
| [docs/HANDOFF.md](docs/HANDOFF.md) | Передача: как продолжить работу |
| [AGENTS.md](AGENTS.md) | Правила для ИИ-агентов в этом репозитории |
