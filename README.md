# G6 Renovation

Modern, lightweight Windows 11 control center for the **Creative Sound BlasterX G6** (`USB 041E:3256`) designed to replace the legacy Sound Blaster Command software without Creative DLLs, administrator privileges, or auto-updater bloat.

> **Status:** **v1.0.0** — `M0`–`M4` complete (`PER-170..188`).  
> See [Specification](docs/superpowers/specs/2026-12-26-g6-renovation-design.md) and [Verified Protocol Matrix](docs/superpowers/specs/g6-protocol-matrix.md).

## Features

- **Pinned Hardware Dock (zero duplication):** connection status, `Headphones / Speakers` switch with independent per-output volume & mute memory, `Direct Mode` toggle, and master volume slider.
- **Output:** all 5 Cirrus Logic CS43131 DAC filters (including `NOS`), Windows shared audio format (`32-bit/384 kHz`, `24-bit/96 kHz`, `24-bit/48 kHz`), `2.0 / 5.1 / 7.1` channel layout + WASAPI channel test tone, and optical `S/PDIF` (`Off` / `Direct`).
- **Sound & EQ:** simultaneous `SBX Acoustic Engine` and 10-band hardware EQ without mutual resets, `Scout Mode` (honest firmware-exclusive state), built-in & custom profiles, and strictly read-only **Sound Blaster Command** JSON importer (`· Импорт` suffix on collisions).
- **Mixer & Voice:** L/R channel balance, capture/monitoring input levels with honest status badges, and `CrystalVoice` (`Noise Reduction`, `Smart Volume`, `Acoustic Echo Cancellation`, `Mic Boost`).
- **Device:** `Dolby Decoder` (`Full` / `Normal` / `Night`), `X-Logo` static RGB lighting (`ABGR` wire order), hardware diagnostics, and state refresh.
- **Auto-Profiles & Hotkeys:** priority `.exe` rules (`SetWinEventHook` + running-process option), global hotkeys (`Ctrl+Alt+O`, `Ctrl+Alt+D`, `Ctrl+Alt+M`) working even with WebView2 unloaded in tray, and native Windows toast notifications.
- **Settings:** `Light / Dark / System` Ink & Paper monochrome theme (no flash on boot), `RU / EN` localization, elastic `rem` zoom (`70%–200%`), `Destroy-on-close` tray (~20–30 MB idle RAM), unelevated `HKCU` autostart, and local diagnostic logs export.

## Installation & Rollback

G6 Renovation runs **strictly unelevated** (no UAC prompts, no Creative driver or file changes) and ships **without auto-updates** in v1.

- **Installer (NSIS):** `src-tauri/target/release/bundle/nsis/G6 Renovation_1.0.0_x64-setup.exe` (`installMode: "currentUser"`, installs to `%LOCALAPPDATA%` with English/Russian selector).
- **Portable executable:** `src-tauri/target/release/g6-renovation.exe`.
- **Rollback:** simply close G6 Renovation and launch Sound Blaster Command — Creative files, drivers, and `%LOCALAPPDATA%\Creative\...` presets are never modified.

## Development & Build

```bash
npm ci
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path spikes/g6-probe/Cargo.toml
npx tauri build
```

## Architecture

- **`src-tauri/`:** `protocol.rs` & `g6_hid.rs` (`MI_04` `0xFF00` 65-byte HID worker with ~600 ms USB re-enum recovery), `win_audio.rs` (`IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IPolicyConfig`, WASAPI test tone, `Creative.SBCommand.exe` detector), `profiles.rs` (read-only SB Command scanner/importer), `autoprofiles.rs`, `hotkeys.rs`, `system.rs` (`SetWinEventHook`, `RegisterHotKey`, `NIF_INFO` toasts, rotating logs, `HKCU` autostart, taskbar theme detection), and `tray.rs` (Light/Dark tray icon switching + destroy-on-close).
- **`src/`:** React 19 + TypeScript + Tailwind CSS v4, resizable inset split sidebar with cursor-tracking ink glow, native `<dialog>` modals and `Ctrl+K` command palette.
- **CI (`.github/workflows/ci.yml`):** `[self-hosted, Windows]` runners only, `concurrency: cancel-in-progress: true`, local disk caches (`C:\ci-cache\`).

## License

MIT — see [LICENSE](LICENSE).
