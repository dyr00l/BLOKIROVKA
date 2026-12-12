<div align="center">

<a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en">
  <img src="docs/screenshots/en/banner.png" alt="BLOKIROVKA" width="100%" />
</a>

<br /><br />

<p>
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/latest">
    <img src="https://img.shields.io/github/v/release/dyr00l/BLOKIROVKA?style=for-the-badge&color=7EE0A4&labelColor=0F1116&label=Download" alt="Download" />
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

Running a VPN client, a folder of Zapret `.bat` scripts, and a separate Telegram proxy at the same time on Windows usually means black `cmd.exe` windows on the taskbar, 200+ ms ping spikes when games get routed into a global TUN adapter, and driver conflicts with anti-cheat software.

**BLOKIROVKA** brings VPN routing, built-in DPI bypass, and a local Telegram WebSocket proxy together into a single native tray app for Windows 10 and 11:

<div align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#compare">
    <img src="docs/screenshots/en/features.png" alt="BLOKIROVKA Features" width="100%" />
  </a>
</div>

<br />

## Download

Get the latest **Windows 10 / 11 (x64)** build from [Releases](https://github.com/dyr00l/BLOKIROVKA/releases/latest):

| Package | Description | Link |
| :--- | :--- | :--- |
| **Installer (.exe)** | Standard Windows setup wizard with desktop shortcut and elevated autostart | [Download BLOKIROVKA-Setup.exe](https://github.com/dyr00l/BLOKIROVKA/releases/latest/download/BLOKIROVKA-Setup.exe) |
| **Portable (.zip)** | No installation needed: extract anywhere and run | [Download BLOKIROVKA-Portable.zip](https://github.com/dyr00l/BLOKIROVKA/releases/latest/download/BLOKIROVKA-Portable.zip) |

<br />

## App Interface

### Overview

Unified control panel for all three modules with **Auto Mode**: BLOKIROVKA automatically detects what needs bypass and activates only the required service.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#overview">
    <img src="docs/screenshots/en/card-overview.png" alt="BLOKIROVKA Overview" width="100%" />
  </a>
</p>

### VPN

Split-tunnel VPN powered by `sing-box` (VLESS, Hysteria2, WireGuard, Shadowsocks, Trojan) with one-click clipboard import, smart node benchmarking, and direct routing for games.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#vpn">
    <img src="docs/screenshots/en/card-vpn.png" alt="BLOKIROVKA VPN" width="100%" />
  </a>
</p>

### Zapret

Built-in DPI bypass for YouTube and Discord without `cmd.exe` console windows, featuring automated profile benchmarking and anti-cheat conflict detection.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#zapret">
    <img src="docs/screenshots/en/card-zapret.png" alt="BLOKIROVKA Zapret" width="100%" />
  </a>
</p>

### TgWsProxy

Local WebSocket proxy for Telegram Desktop calls, media, and fast file transfers with one-click client configuration.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/?lang=en#tgws">
    <img src="docs/screenshots/en/card-tgws.png" alt="BLOKIROVKA TgWsProxy" width="100%" />
  </a>
</p>

<br />

## Build from Source

Requires Rust (`x86_64-pc-windows-gnu` toolchain):

```powershell
git clone https://github.com/dyr00l/BLOKIROVKA.git
cd BLOKIROVKA
cargo build --release
```

To build the full release bundle (`BLOKIROVKA-Setup.exe` + `BLOKIROVKA-Portable.zip`):

```powershell
.\build.ps1 -Check -Dist
```

<br />

## Credits & Upstream Projects

BLOKIROVKA builds upon open-source projects from the community:

- **[Flowseal / zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)** & **[bol-van / zapret](https://github.com/bol-van/zapret)**: DPI bypass profiles, strategies, and domain lists for YouTube and Discord.
- **[Flowseal / tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy)**: local WebSocket MTProto proxy concept and protocol for Telegram.
- **[SagerNet / sing-box](https://github.com/SagerNet/sing-box)**: universal VPN routing core (VLESS, VMess, Trojan, Shadowsocks, WireGuard, Hysteria2).
- **[basil00 / WinDivert](https://github.com/basil00/WinDivert)**: Windows packet capture and diversion driver (LGPL-3.0).
- **[emilk / egui](https://github.com/emilk/egui)**, **[Lucide Icons](https://lucide.dev/)**, and **[Inter](https://rsms.me/inter/)**: native immediate-mode GUI, iconography, and typography.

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
