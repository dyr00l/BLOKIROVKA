<div align="center">

<a href="https://dyr00l.github.io/BLOKIROVKA/">
  <img src="docs/screenshots/banner.png" alt="BLOKIROVKA" width="100%" />
</a>

<br /><br />

<p>
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases/latest">
    <img src="https://img.shields.io/github/v/release/dyr00l/BLOKIROVKA?style=for-the-badge&color=7EE0A4&labelColor=0F1116&label=Download" alt="Download" />
  </a>
  <a href="https://dyr00l.github.io/BLOKIROVKA/">
    <img src="https://img.shields.io/badge/Website-Live_Demo-7EE0A4?style=for-the-badge&labelColor=0F1116" alt="Website" />
  </a>
  <a href="https://t.me/BLOKIROVKA_APP">
    <img src="https://img.shields.io/badge/Telegram-Channel-26A5E4?style=for-the-badge&logo=telegram&logoColor=white&labelColor=0F1116" alt="Telegram" />
  </a>
  <a href="https://discord.gg/B86BVyqn6D">
    <img src="https://img.shields.io/badge/Discord-Community-5865F2?style=for-the-badge&logo=discord&logoColor=white&labelColor=0F1116" alt="Discord" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-7EE0A4?style=for-the-badge&labelColor=0F1116" alt="MIT License" />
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

- **Auto Mode:** Opens YouTube and Discord directly via DPI bypass at full ISP speed, while routing regional services through split-tunnel VPN without touching domestic websites or banks.
- **Game Mode:** Detects fullscreen games automatically, keeps game traffic strictly direct outside VPN, and pauses background probes until the match ends.
- **Smart Picker:** Benchmarks subscription servers (VLESS, Hysteria2, WireGuard, Shadowsocks, Trojan) and Zapret profiles in seconds, filtering out dead nodes.
- **In-App Updates:** Checks for new releases automatically on startup and updates in one click without leaving the window.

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
  <a href="https://dyr00l.github.io/BLOKIROVKA/#overview">
    <img src="docs/screenshots/card-overview.png" alt="BLOKIROVKA Overview" width="100%" />
  </a>
</p>

### VPN

Split-tunnel VPN powered by `sing-box` (VLESS, Hysteria2, WireGuard, Shadowsocks, Trojan) with one-click clipboard import, smart node benchmarking, and direct routing for games.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#vpn">
    <img src="docs/screenshots/card-vpn.png" alt="BLOKIROVKA VPN" width="100%" />
  </a>
</p>

### Zapret

Built-in DPI bypass for YouTube and Discord without `cmd.exe` console windows, featuring automated profile benchmarking and anti-cheat conflict detection.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#zapret">
    <img src="docs/screenshots/card-zapret.png" alt="BLOKIROVKA Zapret" width="100%" />
  </a>
</p>

### TgWsProxy

Local WebSocket proxy for Telegram Desktop calls, media, and fast file transfers with one-click client configuration.

<p align="center">
  <a href="https://dyr00l.github.io/BLOKIROVKA/#tgws">
    <img src="docs/screenshots/card-tgws.png" alt="BLOKIROVKA TgWsProxy" width="100%" />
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
  <a href="https://dyr00l.github.io/BLOKIROVKA/">Website</a> ·
  <a href="https://t.me/BLOKIROVKA_APP">Telegram</a> ·
  <a href="https://discord.gg/B86BVyqn6D">Discord</a> ·
  <a href="https://github.com/dyr00l/BLOKIROVKA/releases">Releases</a>
</div>
