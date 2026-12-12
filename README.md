<div align="center">

<a href="https://dyr00l.github.io/BLOKIROVKA/">
  <img src="docs/screenshots/banner.png" alt="BLOKIROVKA" width="100%" />
</a>

<br /><br />

<p>
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/latest">
    <img src="https://img.shields.io/github/v/release/dyr00l/BLOKIROVKA?style=for-the-badge&color=7EE0A4&labelColor=0F1116&label=%D0%A1%D0%BA%D0%B0%D1%87%D0%B0%D1%82%D1%8C" alt="Скачать" />
  </a>
</p>
<p>
  <a href="https://dyr00l.github.io/BLOKIROVKA/">
    <img src="https://img.shields.io/badge/%D0%A1%D0%B0%D0%B9%D1%82-1A7F4B?style=for-the-badge&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0ibm9uZSI%2BPHBhdGggZD0iTTggMTBWNy41YTQgNCAwIDAgMSA3LjYtMS43IiBzdHJva2U9IiNmZmYiIHN0cm9rZS13aWR0aD0iMi40IiBzdHJva2UtbGluZWNhcD0icm91bmQiLz48cmVjdCB4PSI0IiB5PSIxMCIgd2lkdGg9IjE2IiBoZWlnaHQ9IjExIiByeD0iMy4yIiBmaWxsPSIjZmZmIi8%2BPGNpcmNsZSBjeD0iMTIiIGN5PSIxNS41IiByPSIxLjYiIGZpbGw9IiMwRjExMTYiLz48L3N2Zz4%3D&labelColor=0F1116" alt="Сайт" />
  </a>
  &nbsp;
  <a href="https://t.me/BLOKIROVKA_APP">
    <img src="https://img.shields.io/badge/Telegram-26A5E4?style=for-the-badge&logo=telegram&logoColor=white&labelColor=0F1116" alt="Telegram" />
  </a>
  &nbsp;
  <a href="https://discord.gg/B86BVyqn6D">
    <img src="https://img.shields.io/badge/Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white&labelColor=0F1116" alt="Discord" />
  </a>
</p>

<p>
  <strong>Русский</strong> · <a href="README.en.md">English</a>
</p>

</div>

<br />

## Зачем нужна BLOKIROVKA

Обычно на Windows приходится держать сразу три разные программы: клиент VPN, папку с `.bat`-скриптами Zapret и отдельный прокси для Telegram. В итоге в панели задач висят чёрные окна `cmd.exe`, VPN перехватывает трафик игр и поднимает пинг до 200+ мс, а фильтры конфликтуют друг с другом и с античитами.

**BLOKIROVKA** объединяет всё это в одном нативном приложении в системном трее:

<div align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#compare">
    <img src="docs/screenshots/features.png" alt="Возможности BLOKIROVKA" width="100%" />
  </a>
</div>

<br />

## Установка

Скачай последний релиз для **Windows 10 / 11 (x64)** со страницы [Releases](https://github.com/dyr00l/BLOKIROVKA/releases/latest):

| Сборка | Для кого подходит | Ссылка |
| :--- | :--- | :--- |
| **Установщик (.exe)** | Привычный мастер установки Windows с выбором ярлыка и автозапуска без лишних запросов UAC | [Скачать BLOKIROVKA-Setup.exe](https://github.com/dyr00l/BLOKIROVKA/releases/latest/download/BLOKIROVKA-Setup.exe) |
| **Портативная (.zip)** | Архив без установки: распакуй в любую папку и запускай | [Скачать BLOKIROVKA-Portable.zip](https://github.com/dyr00l/BLOKIROVKA/releases/latest/download/BLOKIROVKA-Portable.zip) |

При каждом входе приложение само проверяет выход новых версий. Когда выходит обновление, прямо в окне появляется кнопка **«Загрузить»**, а затем **«Перезагрузить»**.

<br />

## Интерфейс приложения

### Главный экран

Единая панель управления всеми тремя службами и режим **Автоматически**: программа сама определяет, какие сервисы не открываются напрямую, и включает нужный модуль.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#overview">
    <img src="docs/screenshots/card-overview.png" alt="Главный экран BLOKIROVKA" width="100%" />
  </a>
</p>

### VPN

Точечный VPN на базе `sing-box` (VLESS, Hysteria2, WireGuard, Shadowsocks, Trojan): добавляйте подписки из буфера обмена, подбирайте самый быстрый узел по реальному отклику и не трогайте игры и российские сайты.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#vpn">
    <img src="docs/screenshots/card-vpn.png" alt="Раздел VPN в BLOKIROVKA" width="100%" />
  </a>
</p>

### Zapret

Встроенный обход DPI для YouTube и Discord без чёрных окон консоли `cmd.exe`: умный подбор рабочего профиля, список доменов и защита от конфликтов с античитами.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#zapret">
    <img src="docs/screenshots/card-zapret.png" alt="Раздел Zapret в BLOKIROVKA" width="100%" />
  </a>
</p>

### TgWsProxy

Локальный WebSocket-прокси для стабильной работы Telegram Desktop, звонков, кружков и быстрой загрузки медиа с настройкой подключения в один клик.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#tgws">
    <img src="docs/screenshots/card-tgws.png" alt="Раздел TgWsProxy в BLOKIROVKA" width="100%" />
  </a>
</p>

<br />

## Сборка из исходников

Проект написан на Rust (используется GNU-тулчейн `x86_64-pc-windows-gnu`):

```powershell
git clone https://github.com/dyr00l/BLOKIROVKA.git
cd BLOKIROVKA
cargo build --release
```

Для полной сборки релизного пакета вместе с установщиком `BLOKIROVKA-Setup.exe` и архивом `BLOKIROVKA-Portable.zip`:

```powershell
.\build.ps1 -Check -Dist
```

<br />

## Источники и благодарности

BLOKIROVKA развивается благодаря открытым разработкам сообщества:

- **[Flowseal / zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)** и **[bol-van / zapret](https://github.com/bol-van/zapret)**: профили, стратегии и списки обхода DPI для YouTube, Discord и голосовых каналов.
- **[Flowseal / tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy)**: идея и архитектура локального WebSocket-прокси для стабильной работы Telegram.
- **[SagerNet / sing-box](https://github.com/SagerNet/sing-box)**: сетевое ядро маршрутизации VPN (VLESS, VMess, Trojan, Shadowsocks, WireGuard, Hysteria2).
- **[basil00 / WinDivert](https://github.com/basil00/WinDivert)**: драйвер перехвата сетевых пакетов на уровне ядра Windows (LGPL-3.0).
- **[emilk / egui](https://github.com/emilk/egui)**, **[Lucide Icons](https://lucide.dev/)** и **[Inter](https://rsms.me/inter/)**: нативный графический интерфейс, иконки и типографика.

<br />

<div align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/">Официальный сайт</a> ·
  <a href="https://t.me/BLOKIROVKA_APP">Telegram</a> ·
  <a href="https://discord.gg/B86BVyqn6D">Discord</a> ·
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases">Все релизы</a>
  <br /><br />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/%D0%9B%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-MIT-7EE0A4?style=for-the-badge&labelColor=0F1116" alt="MIT" />
  </a>
</div>
