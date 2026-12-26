# G6 Renovation

Modern, lightweight Windows 11 control center for the **Creative Sound BlasterX G6** (`USB 041E:3256`) designed to replace the legacy Sound Blaster Command software.

> **Status:** Design Specification (`Draft`) — no application code yet. See [docs/superpowers/specs/2026-12-26-g6-renovation-design.md](docs/superpowers/specs/2026-12-26-g6-renovation-design.md).

## Planned Architecture

- **Core:** Rust (`hidapi` for direct USB HID Interface 4 packets, `windows-rs` for WASAPI / Core Audio / MMDevice)
- **Desktop Shell:** Tauri v2 with destroy-on-close WebView2 tray lifecycle (~20–30 MB idle RAM)
- **UI:** React + TypeScript + Tailwind v4 following Ink & Paper monochrome design (Light, Dark, System, elastic `rem` zoom)
- **Zero Creative DLL dependency:** Direct communication with G6 hardware while keeping the existing Creative `1.16.4.26` or Windows UAC2 audio driver untouched

## License

MIT — see [LICENSE](LICENSE).
