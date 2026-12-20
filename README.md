<div align="center">

<a href="https://dyr00l.github.io/BLOKIROVKA/">
  <img src="docs/screenshots/banner.png" alt="BLOKIROVKA" width="100%" />
</a>

<br /><br />

<p>
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/tag/v0.2.8">
    <img src="https://img.shields.io/badge/Desktop-v0.2.8-7EE0A4?style=for-the-badge&amp;labelColor=0F1116" alt="Desktop v0.2.8" />
  </a>
  &nbsp;
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/download/android-v0.1.4/BLOKIROVKA-Android-0.1.4.apk">
    <img src="https://img.shields.io/badge/Android-APK_Beta-7EE0A4?style=for-the-badge&amp;labelColor=0F1116" alt="Android APK Beta" />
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

Один лёгкий клиент в трее для **Windows 10 / 11** вместо связки из VPN, Zapret и отдельного прокси для Telegram: без чёрных консолей `cmd.exe`, с точечной маршрутизацией сайтов и без лагов в играх.

Для **Android 8.0 и новее** доступна бета с режимом «Авто», VPN, Zapret и TgWsProxy. APK находится в разделе «Установка».

<div align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#compare">
    <img src="docs/screenshots/features.png" alt="Возможности BLOKIROVKA" width="100%" />
  </a>
</div>

<br />

## Установка

| Сборка | Описание | Скачать |
| :--- | :--- | :--- |
| **Установщик (.exe)** | Мастер установки с ярлыками и автозапуском | [BLOKIROVKA-Setup.exe](https://github.com/dyr00l/BLOKIROVKA/releases/download/v0.2.8/BLOKIROVKA-Setup.exe) |
| **Портативная (.zip)** | Распаковка в любую папку без установки | [BLOKIROVKA-Portable.zip](https://github.com/dyr00l/BLOKIROVKA/releases/download/v0.2.8/BLOKIROVKA-Portable.zip) |
| **Android Beta (.apk)** | Бета для Android 8.0 и новее | [Android v0.1.4 APK](https://github.com/dyr00l/BLOKIROVKA/releases/download/android-v0.1.4/BLOKIROVKA-Android-0.1.4.apk) |

Обновления проверяются автоматически и устанавливаются в один клик прямо из приложения.

<br />

## Экраны

- **Обзор**: кнопка **Автоматически** сама определяет заблокированные сайты и включает нужный модуль, а **Починить интернет** сбрасывает DNS и поднимает связь в один клик.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/#overview"><img src="docs/screenshots/card-overview.png" alt="Обзор" width="100%" /></a></p>

- **VPN**: точечный `sing-box` (VLESS, Hysteria2, WireGuard, Trojan, Shadowsocks) только для выбранных доменов, умный подбор узла и исключения для игр.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/#vpn"><img src="docs/screenshots/card-vpn.png" alt="VPN" width="100%" /></a></p>

- **Zapret**: встроенный обход DPI с подбором рабочей стратегии и защитой от конфликтов с античитами.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/#zapret"><img src="docs/screenshots/card-zapret.png" alt="Zapret" width="100%" /></a></p>

- **TgWsProxy**: встроенный локальный WebSocket-прокси для стабильной работы Telegram Desktop, звонков и медиа.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/#tgws"><img src="docs/screenshots/card-tgws.png" alt="TgWsProxy" width="100%" /></a></p>

<details>
<summary>Сборка из исходников (Rust / GNU)</summary>

```powershell
git clone https://github.com/dyr00l/BLOKIROVKA.git
cd BLOKIROVKA
cargo build --release
.\build.ps1 -Check -Dist
```

</details>

## Благодарности

[Flowseal / zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube) · [bol-van / zapret](https://github.com/bol-van/zapret) · [Flowseal / tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy) · [sing-box](https://github.com/SagerNet/sing-box) · [WinDivert](https://github.com/basil00/WinDivert) · [egui](https://github.com/emilk/egui) · [Lucide](https://lucide.dev/)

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
