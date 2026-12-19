<div align="center">

<a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en">
  <img src="docs/screenshots/en/banner.png" alt="BLOKIROVKA" width="100%" />
</a>

<br /><br />

<p>
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/tag/v0.2.6">
    <img src="https://img.shields.io/badge/Desktop-v0.2.6-7EE0A4?style=for-the-badge&amp;labelColor=0F1116" alt="Desktop v0.2.6" />
  </a>
  &nbsp;
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/download/android-v0.1.2/BLOKIROVKA-Android-0.1.2.apk">
    <img src="https://img.shields.io/badge/Android-APK_Beta-7EE0A4?style=for-the-badge&amp;labelColor=0F1116" alt="Android APK Beta" />
  </a>
</p>
<p>
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en">
    <img src="https://img.shields.io/badge/Website-1A7F4B?style=for-the-badge&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0ibm9uZSI%2BPHBhdGggZD0iTTggMTBWNy41YTQgNCAwIDAgMSA3LjYtMS43IiBzdHJva2U9IiNmZmYiIHN0cm9rZS13aWR0aD0iMi40IiBzdHJva2UtbGluZWNhcD0icm91bmQiLz48cmVjdCB4PSI0IiB5PSIxMCIgd2lkdGg9IjE2IiBoZWlnaHQ9IjExIiByeD0iMy4yIiBmaWxsPSIjZmZmIi8%2BPGNpcmNsZSBjeD0iMTIiIGN5PSIxNS41IiByPSIxLjYiIGZpbGw9IiMwRjExMTYiLz48L3N2Zz4%3D&labelColor=0F1116" alt="Website" />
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
  <a href="README.md">Русский</a> · <strong>English</strong>
</p>

</div>

<br />

## Why BLOKIROVKA

A single lightweight **Windows 10 / 11** tray app combining VPN, built-in DPI bypass (Zapret), and a Telegram proxy: zero black `cmd.exe` windows, split-domain routing, and zero lag in games.

The **Android 8.0+** beta includes Auto mode, VPN, Zapret, and TgWsProxy. Download the APK from the Installation section.

<div align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#compare">
    <img src="docs/screenshots/en/features.png" alt="BLOKIROVKA Features" width="100%" />
  </a>
</div>

<br />

## Installation

| Build | Description | Download |
| :--- | :--- | :--- |
| **Installer (.exe)** | Windows setup wizard with shortcuts and autostart | [BLOKIROVKA-Setup.exe](https://github.com/dyr00l/BLOKIROVKA/releases/download/v0.2.6/BLOKIROVKA-Setup.exe) |
| **Portable (.zip)** | Extract anywhere and run without installation | [BLOKIROVKA-Portable.zip](https://github.com/dyr00l/BLOKIROVKA/releases/download/v0.2.6/BLOKIROVKA-Portable.zip) |
| **Android Beta (.apk)** | Beta for Android 8.0 and newer | [Android v0.1.2 APK](https://github.com/dyr00l/BLOKIROVKA/releases/download/android-v0.1.2/BLOKIROVKA-Android-0.1.2.apk) |

Updates are checked automatically and installed in one click inside the app.

<br />

## Overview

- **Overview**: **Automatic** mode detects blocked sites and activates the right tool, while **Fix Internet** resets DNS and recovers connectivity in one click.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#overview"><img src="docs/screenshots/en/card-overview.png" alt="Overview" width="100%" /></a></p>

- **VPN**: split-tunnel `sing-box` (VLESS, Hysteria2, WireGuard, Trojan, Shadowsocks) for selected domains only, smart node picker, and automatic game bypass.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#vpn"><img src="docs/screenshots/en/card-vpn.png" alt="VPN" width="100%" /></a></p>

- **Zapret**: built-in DPI bypass with automatic profile testing and anti-cheat conflict protection.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#zapret"><img src="docs/screenshots/en/card-zapret.png" alt="Zapret" width="100%" /></a></p>

- **TgWsProxy**: built-in local WebSocket proxy for Telegram Desktop calls, media, and fast setup.
<p align="center"><a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#tgws"><img src="docs/screenshots/en/card-tgws.png" alt="TgWsProxy" width="100%" /></a></p>

<details>
<summary>Build from source (Rust / GNU)</summary>

```powershell
git clone https://github.com/dyr00l/BLOKIROVKA.git
cd BLOKIROVKA
cargo build --release
.\build.ps1 -Check -Dist
```

</details>

## Credits

[Flowseal / zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube) · [bol-van / zapret](https://github.com/bol-van/zapret) · [Flowseal / tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy) · [sing-box](https://github.com/SagerNet/sing-box) · [WinDivert](https://github.com/basil00/WinDivert) · [egui](https://github.com/emilk/egui) · [Lucide](https://lucide.dev/)

<br />

<div align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en">Website</a> ·
  <a href="https://t.me/BLOKIROVKA_APP">Telegram</a> ·
  <a href="https://discord.gg/B86BVyqn6D">Discord</a> ·
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases">Releases</a>
  <br /><br />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-7EE0A4?style=for-the-badge&labelColor=0F1116" alt="MIT License" />
  </a>
</div>
