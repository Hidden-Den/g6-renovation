# G6 Renovation

Modern, lightweight Windows 11 control center for the **Creative Sound BlasterX G6** (`USB 041E:3256`) designed to replace the legacy Sound Blaster Command software without Creative DLLs or administrator privileges.

> **Status:** `M0` complete (verified hardware protocol matrix) · `M1` App Shell, Tray, Self-Hosted Windows CI & Playback implemented.  
> See [Specification](docs/superpowers/specs/2026-12-26-g6-renovation-design.md) and [Verified Protocol Matrix](docs/superpowers/specs/g6-protocol-matrix.md).

## Architecture

- **Core (`src-tauri/`):**
  - `protocol.rs` & `g6_hid.rs` — Direct 65-byte `MI_04` (`0xFF00`) USB HID worker with automatic ~600 ms USB re-enumeration recovery for `Direct Mode` / `S/PDIF Direct` and bidirectional input listener.
  - `win_audio.rs` — Unelevated Windows Core Audio (`IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IPolicyConfig`, WASAPI multi-channel test tone, and Win32 ToolHelp `Creative.SBCommand.exe` conflict detector).
  - `state.rs` — Per-output volume & mute memory (`Headphones` vs `Speakers`) persisted in `%APPDATA%\G6Renovation\state.json`.
  - `tray.rs` — Native Windows system tray with destroy-on-close WebView2 lifecycle (~20–30 MB idle RAM).
- **UI (`src/`):** React 19 + TypeScript + Tailwind CSS v4 following Ink & Paper monochrome (`Light`, `Dark`, `System`), elastic `rem` zoom (`70%–200%`), resizable split sidebar, and `RU + EN` localization.
- **CI (`.github/workflows/ci.yml`):** Self-hosted Windows runners (`[self-hosted, Windows]`) with `concurrency: cancel-in-progress: true` and local disk caches.

## Development

```bash
npm ci
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path spikes/g6-probe/Cargo.toml
```

## License

MIT — see [LICENSE](LICENSE).
