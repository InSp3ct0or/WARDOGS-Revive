# WARDOGS-Revive

> 🌐 **English** | [Русскоязычная документация](README.ru.md)

[![Platform: Windows 10/11](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-E5A91A?style=flat-square)](#)
[![Built with: Rust](https://img.shields.io/badge/Built%20with-Rust-22C55E?style=flat-square)](#)
[![Anti-Cheat: Elytra Safe](https://img.shields.io/badge/Elytra-Zero%20Memory%20Access-22C55E?style=flat-square)](#anti-cheat-safety-elytra)
[![Languages: RU EN DE UK](https://img.shields.io/badge/UI-RU%20%7C%20EN%20%7C%20DE%20%7C%20UK-4B5563?style=flat-square)](#)
[![License: MIT](https://img.shields.io/badge/License-MIT-4B5563?style=flat-square)](LICENSE)

A small Windows 10/11 companion app for **WARDOGS (Bulkhead / UE5)** written in **Rust**.

When you're downed and don't feel like playing a waiting simulator staring at the sky, you can just `Alt+Tab` to YouTube or Discord. **WARDOGS-Revive** watches the background game window and lets you know as soon as a teammate starts reviving you (hands, medkit, or defib) or when match faction select loads. Everything is adjustable: leave it as a small quiet notification with a sound, or let it automatically switch the game window back and pause your video/music.

While WARDOGS is in focus, screen capture stops completely (`0%` CPU/GPU load).

<p align="center">
  <a href="https://github.com/InSp3ct0or/WARDOGS-Revive/releases/latest/download/WARDOGS-Revive.exe">
    <img src="https://img.shields.io/badge/⬇%20DOWNLOAD%20WARDOGS--Revive.exe-Ready%20to%20Run%20(Windows%20x64)-E5A91A?style=for-the-badge" alt="Download WARDOGS-Revive.exe" />
  </a>
</p>

> [!IMPORTANT]
> **Just want to use the app?** Click the yellow **Download `WARDOGS-Revive.exe`** button above (or open [**Releases**](https://github.com/InSp3ct0or/WARDOGS-Revive/releases/latest)) — do **not** click the green `Code → Download ZIP` button (that only downloads raw source code).

<p align="center">
  <img src="docs/preview_overview_en.png" alt="WARDOGS-Revive UI" width="660" />
</p>

> 💡 *Origin story:* Built with AI because the author got tired of waiting 15 minutes for teammates to revive him.

---

## Quick Start (3 Steps)

1. **[Download `WARDOGS-Revive.exe` (direct link)](https://github.com/InSp3ct0or/WARDOGS-Revive/releases/latest/download/WARDOGS-Revive.exe)** *(portable single ~4.5 MB executable, no installer needed)*. Place it in any regular writable folder (e.g. `Documents\WARDOGS-Revive` — avoid `C:\Program Files` if you want `config.toml` saved next to the `.exe`).
2. In WARDOGS graphics settings, use **`Borderless Fullscreen`**.
3. Run `WARDOGS-Revive.exe` (you can switch the UI language to **English / Deutsch / Українська / Русский** in **Settings**) and switch out of the game with **`Alt+Tab`** *(do not minimize with `Win+D`, or Windows DWM stops updating the window frames)*.

> **Windows SmartScreen & UAC notes:**
> - Because this is a free, unsigned open-source `.exe`, Windows SmartScreen may show a warning on first run — click **More info → Run anyway** (or inspect the code and build it yourself with `cargo build --release`).
> - Run WARDOGS and `WARDOGS-Revive.exe` with the **same privilege level** (normally without "Run as administrator"), otherwise Windows UIPI blocks capture (black frames) and focus switching.

---

## Supported Configurations
- **OS:** Windows 10 (1903+) & Windows 11.
- **Aspect ratio:** **`16:9`** (`1080p` / `1440p` / `4K`), **Ultrawide `21:9` / `32:9`** (`3440×1440`, `5120×1440`), and **`16:10`** (`1920×1200`, `2560×1600`) — ROI coordinates auto-adapt from the live frame resolution with zero configuration.
- **Display mode:** `Borderless Fullscreen`.
- **Game HUD language:** **Any** — detection relies on colors, geometry, `[B]` badge, `000 ♥`, top vignette, 3 faction icons, and green revive glow (no text OCR).
- **App UI languages:** English, Deutsch, Українська, Русский (instant switch in **Settings**).

---

## Anti-Cheat Safety (Elytra)
Designed from day one with zero game process interference:
- **No `OpenProcess` or `ReadProcessMemory`** — never opens or reads WARDOGS memory; finds the window via `EnumWindows`.
- **No DLL injection or DirectX / keyboard hooks** — zero DirectX overlays, zero `SetWindowsHookEx`.
- **No `SendInput` or key simulation** — even YouTube/music auto-pause uses Microsoft's official WinRT `GlobalSystemMediaTransportControls` API.
- **No `AttachThreadInput` to the game thread** — only temporarily attaches to the currently focused non-game window (browser/Discord) when restoring focus.
- **Standard Windows Graphics Capture (WGC)** — the exact same system API used by OBS Studio ("Window Capture").
- **Floating toast only appears in background** — hides instantly the moment WARDOGS gains focus, and WGC capture closes (`0%` overhead).

> **Windows 10 note:** `IsBorderRequired` is only available on Windows 11, so Windows 10 displays its standard yellow capture border while WARDOGS is in the background. As soon as you return to the game, capture stops and the border disappears immediately.

---

## Presets & Custom Mode
Every gameplay toggle is visible under **SETTINGS** and stays **two-way synced** with the presets:
- Clicking any of the 5 presets immediately updates all related switches and selectors.
- Manually editing any gameplay option automatically switches the active badge to **CUSTOM MODE**.
- App-level preferences (language, volume, autostart, close-to-tray) never break your active preset.

| Preset | Trigger | Poll | Focus | Highlights |
|---|---|---|---|---|
| **AUTO-RETURN** *(default)* | Revive start | `0.3s` | On | Instant return on hands/medkit/defib + Typing Guard + Tactical Medic chime |
| **QUIET MODE** | Revive start | `0.3s` | Off | Never steals focus; Soft Ping + WARDOGS toast + taskbar flash |
| **FULL REVIVE ONLY** | On feet / defib | `0.3s` | On | Ignores early revive progress; returns only when you're fully back up |
| **CINEMA / YOUTUBE** | Revive start | `0.3s` | Smart | Respects fullscreen video, **auto-pauses media**, respawn alert, AFK repeat |
| **ECO MODE** | Revive start | `0.6s` | On | Half background polling rate in match & `1.5s` in menu; Short Radio chime |
| **CUSTOM MODE** | Custom | Custom | Custom | Auto-saved in `config.toml` — click anytime in Overview or Tray to restore your personal setup |

---

## Smart Features
1. **Auto-Pause YouTube / Music on Return** — pauses active browser videos or music players via official WinRT `GlobalSystemMediaTransportControlsSessionManager` right before bringing WARDOGS back.
2. **Custom WARDOGS Floating Toast** — sleek dark corner banner (`WS_EX_TOPMOST | WS_EX_NOACTIVATE`) with a 4.6s countdown bar. Never swallowed by Windows Focus Assist, click to jump straight into WARDOGS, auto-hides when focused.
3. **Smart Typing Guard** — queries read-only `GetLastInputInfo`; if you were typing `< 0.9s` ago, plays the sound immediately and delays focus switch by up to `1.4s` so your Discord/Telegram text doesn't go into the game.
4. **AFK Repeat Reminder** — if WARDOGS is still in the background `3.5s` after revive, replays the alert up to 2 more times until you return.
5. **Synthesized Tactical Audio (44.1 kHz WAV via `PlaySoundW`)** — 3 themes (*Tactical Medic*, *Short Radio*, *Soft Ping*), 3 context events (**Revive**, **Quiet**, **Respawn**), `20–100%` volume slider, and instant preview buttons.
6. **Windows Startup (in Tray) + Dark Owner-Drawn Tray Menu** — `HKCU\...\Run` with `--minimized`, smart `config.toml` resolution next to the `.exe` (with `%APPDATA%\WARDOGS-Revive` fallback), session revive counter, and a dark `MF_OWNERDRAW` tray menu with section headers and cascading submenus.
7. **Saved Custom Preset & Smart Habit Highlights** — your manual setup is auto-saved in `config.toml` and restored in 1 click from Overview or Tray. Options you regularly toggle **manually** (ignoring preset switches and rapid misclicks via 15s debounce, top 3 with ≥15% activity share) get a minimal cool steel-cyan `◆` indicator — and automatically fade out after 2–3 app launches if you stop using them.
8. **Match Loaded / Faction Select Auto-Return** — detects the Blue / Red / Green faction selection screen (language-independent, zero OCR) and brings WARDOGS back from `Alt+Tab` right when a match finishes loading so you can pick your team on time.
9. **Self-Healing Status Diagnostics** — automatically detects common setup pitfalls in the status bar (`Win+D` minimized window, black frames from Exclusive Fullscreen / UAC mismatch, or Windows blocking focus switch) and tells you the exact 1-step fix.
10. **Optional In-App Update Notifier (WinHTTP)** — one quiet read-only `GET` to GitHub Releases on startup (can be disabled in Settings). Never auto-downloads or modifies the `.exe`; just shows a compact dark-gold banner with release highlights and a direct download button.
11. **In-App Feedback & Ideas Tab (`FEEDBACK`)** — pick a category (**Idea / Feature**, **Feedback / Chat**, or **Report a Bug**), type your message (with an optional anonymized tech summary), and open a pre-filled [GitHub Discussion](https://github.com/InSp3ct0or/WARDOGS-Revive/discussions) or Issue in 1 click.

---

## CLI Flags & Building from Source
```powershell
.\WARDOGS-Revive.exe                  # Launch GUI + system tray
.\WARDOGS-Revive.exe --minimized      # Start minimized to tray
.\WARDOGS-Revive.exe --probe [secs]   # WGC capture diagnostics (default 15s)
.\WARDOGS-Revive.exe --test-tray      # System tray self-test
.\WARDOGS-Revive.exe --cli            # Console-only mode
.\WARDOGS-Revive.exe --config <path>  # Custom config.toml path
.\WARDOGS-Revive.exe --help           # Show help
```

Requirements: **Rust (`x86_64-pc-windows-msvc`)**, Visual Studio Build Tools (MSVC), and Windows 10/11 SDK (`rc.exe`).
```powershell
cargo test -- --nocapture
cargo build --release
```

---

## Disclaimer & Licenses
- **Unofficial community tool.** Not affiliated with or endorsed by **Bulkhead**. All WARDOGS names and references belong to their respective owners.
- Source code is licensed under [MIT](LICENSE).
- Embedded fonts **Russo One** (© Jovanny Lemonad) and **Play** (© Jonas Hecksher) are licensed under the **SIL Open Font License 1.1** — see [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
