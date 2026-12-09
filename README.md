<div align="center">
  <img src="./docs/logo.png" width="112" height="112" alt="BLOKIROVKA" />
  <h1>BLOKIROVKA</h1>
  <p><strong>Native Windows tray app uniting VPN, Zapret DPI bypass, and TgWsProxy in one place.</strong></p>
  <p>
    <a href="https://dyr00l.github.io/BLOKIROVKA/">Website</a> ·
    <a href="https://github.com/dyr00l/BLOKIROVKA/releases/latest">Releases</a> ·
    <a href="https://t.me/BLOKIROVKA_APP">Telegram</a> ·
    <a href="https://discord.gg/B86BVyqn6D">Discord</a>
  </p>
  <p><sub>English · <a href="./README.ru.md">Русский</a></sub></p>
</div>

BLOKIROVKA replaces running separate VPN clients, `winws.exe` batch scripts, and `TgWsProxy.exe`. It lives quietly in the Windows tray, checks service reachability in the background, and routes each app or domain through the fastest working path.

## Screenshots

<p align="center">
  <a href="./docs/screenshots/overview.png"><img src="./docs/screenshots/overview.png" width="420" alt="BLOKIROVKA Overview" /></a>
  <a href="./docs/screenshots/vpn.png"><img src="./docs/screenshots/vpn.png" width="420" alt="BLOKIROVKA VPN" /></a>
</p>
<p align="center">
  <a href="./docs/screenshots/zapret.png"><img src="./docs/screenshots/zapret.png" width="278" alt="BLOKIROVKA Zapret" /></a>
  <a href="./docs/screenshots/tgws.png"><img src="./docs/screenshots/tgws.png" width="278" alt="BLOKIROVKA TgWsProxy" /></a>
  <a href="./docs/screenshots/settings.png"><img src="./docs/screenshots/settings.png" width="278" alt="BLOKIROVKA Settings" /></a>
</p>
<p align="center"><sub>Overview · VPN · Zapret · TgWsProxy · Settings (click any screenshot to view full size)</sub></p>

## Download

Get the latest Windows 10/11 (x64) build from [Releases](https://github.com/dyr00l/BLOKIROVKA/releases/latest):

- `BLOKIROVKA-Setup.exe` for standard Windows installation with shortcuts and optional elevated autostart.
- `BLOKIROVKA-Portable.zip` for running directly from any folder (`BLOKIROVKA.exe` + `WinDivert`).

Local proxy mode and `TgWsProxy` work without administrator privileges. System TUN and `WinDivert` DPI bypass require a one-time UAC confirmation.

## What It Does

**Auto routing** tests key services and escalates only when needed: direct connection first, then built-in Zapret, then split VPN. Working profiles and VPN servers are cached per network so reconnects stay instant.

**VPN** supports `v2rayNG` / `v2rayTun` subscriptions and individual links (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `wg://`). Run it in Split mode (only selected domains), Full tunnel, or Local SOCKS5 proxy. The built-in parallel benchmark tests every server against real targets and lets you filter working nodes.

**Built-in Zapret and TgWsProxy** run inside the same process without spawning `winws.exe` or `TgWsProxy.exe`. The `sonicdpi` + `WinDivert` engine picks working bypass strategies automatically (with Flowseal pack support), while the Telegram proxy recovers stalled media streams and copies a ready `tg://proxy?...` link in one click.

**Game Mode** detects fullscreen games and pauses background probes to prevent micro-stutters. You can also exclude an active game from VPN in one click under the Routes tab.

## Build from Source

Requires Windows x64 and Rust (the GNU toolchain and WinDivert paths are configured via `rust-toolchain.toml` and `.cargo/config.toml`).

```powershell
git clone https://github.com/dyr00l/BLOKIROVKA.git
cd BLOKIROVKA
cargo test
.\build.ps1 -Dist -Check
```

Built artifacts (`BLOKIROVKA-Setup.exe` and `BLOKIROVKA-Portable.zip`) are written to `dist/`. Local settings and logs live in `%LOCALAPPDATA%\Blokirovka`.

## License

[MIT](LICENSE)
