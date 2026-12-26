# M3 — Mixer/Voice, Device, Auto-Profiles & Hotkeys Plan

> **For agentic workers:** Executing inline (Native) per user request. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver Screen 3 (`Микшер и голос`), Dolby + X-logo RGB lighting on Screen 4 (`Устройство`), Screen 5 (`Автопрофили` with `SetWinEventHook` + running-process rules + configurable global hotkeys working without WebView2), and Settings additions (`Запуск с Windows`, native Windows toasts, logs/diagnostics export) in Ink & Paper monochrome (`RU + EN`).

**Architecture:** Extend `protocol.rs` and `g6_hid.rs` for CrystalVoice (`0x95:00/04/05/2c`), Mic Boost (`0x3c`), Dolby (`0x97:02`), and X-logo lighting (`0x3a:06/0a` ABGR). Extend `win_audio.rs` for per-channel L/R balance (`IAudioEndpointVolume`) and capture/monitoring endpoints with honest inactive/disabled status reporting. Add `autoprofiles.rs` (pure state machine + `autoprofiles.json`), `hotkeys.rs` (`RegisterHotKey` parser & registry), and `system.rs` (`HKCU\...\Run` autostart, Win32 hidden message-pump window hosting `SetWinEventHook` + `RegisterHotKey` + native `Shell_NotifyIconW` `NIF_INFO` toasts, and rotating diagnostic log/report/export). Wire Tauri IPC in `commands.rs` / `lib.rs` and build React views (`MixerView.tsx`, updated `DeviceView.tsx`, `AutoProfilesView.tsx`, `AutoRuleDialog.tsx`, updated `SettingsView.tsx`).

**Tech Stack:** Rust (edition 2021, Tauri v2, `hidapi`, `windows` 0.61, `serde`, `serde_json`, `thiserror`), React 19, TypeScript 5, Tailwind CSS v4, Vitest, Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-26-g6-renovation-design.md`  
**Protocol Matrix:** `docs/superpowers/specs/g6-protocol-matrix.md`  
**Mockup:** `.superpowers/brainstorm/session-1/content/g6-renovation-mockup-v2.html`  
**Linear Issues:** `PER-181` (M3.1), `PER-182` (M3.2), `PER-183` (M3.3), `PER-184` (M3.4)

## Global Constraints

- Strictly unelevated (no UAC, no Creative DLLs); zero WebView2 dependency for tray auto-profiles, hotkeys, and native Windows toast notifications.
- Confirmed M0 wire commands (`fw 2.1.250903.1324`): CrystalVoice `0x95:04/05/2c/00`, Mic Boost `0x3c` (`0/10/20/30 dB`), Dolby `0x97:02` (`1.0` Full, `2.0` Normal, `3.0` Night), Lighting On/Off `0x3a:06`, Static RGB `0x3a:0a` (**ABGR**: `ff [B] [G] [R]`). `Pulsate`/`Cycle` are unsupported natively over `MI_04` and honestly disabled.
- Minimal App Design §0: new screens/views in Ink & Paper monochrome (`Light`/`Dark`/`System`), zero unnecessary parentheses in UI copy/i18n, zero duplicate global controls (no playback master volume slider in MixerView), `tabular-nums`, `min-h-*`/`min-w-0`/`shrink-0`, native `<dialog closedby="any">` with light-dismiss fallback.
- Visual QA across Light/Dark, `70%`/`100%`/`150%`, narrow `680×600`, rule dialog, and empty/inactive endpoint states.

## Review Focus

1. **ABGR vs RGB byte order on lighting (`0x3a:0a`):** Swapping R and B produces wrong LED colors; unit-test wire bytes (`#00FF88` -> `ff 88 ff 00`) and decode round-trip — pinned in Task 1.
2. **Dolby (`0x97:02`) vs SmartVolume (`0x96:06`) enum wire values:** Dolby maps `Full=1.0, Normal=2.0, Night=3.0` (different from SmartVolume); unit-test both independently — pinned in Task 1.
3. **Inactive/disabled capture endpoints & balance at 0% volume:** On systems where G6 mic/line-in/S/PDIF-in are disabled, UI must show honest status without crashing; adjusting balance at 0% master volume must preserve desired balance cleanly — pinned in Task 1.
4. **Auto-profile priority, baseline restoration, and manual override retention:** Rule order decides priority; closing matched apps restores original baseline even across `R1 -> R2 -> None`; manual changes hold until the matched app exits or loses and regains focus — pinned in Task 2.
5. **Hotkey conflicts & invalid bare keys:** Parser must reject bare keys without modifiers and duplicate bindings across actions; `RegisterHotKey` conflict returns `ERR_HOTKEY_CONFLICT` without crashing the message pump — pinned in Task 2.

---

### Task 1: Protocol, HID Worker & Core Audio Extensions (`PER-181`)
- Modify: `src-tauri/src/protocol.rs`, `src-tauri/src/g6_hid.rs`, `src-tauri/src/win_audio.rs`, `src-tauri/src/state.rs`
- [ ] Write failing unit tests for CrystalVoice (`0x95`), Mic Boost (`0x3c`), Dolby (`0x97:02`), Lighting ABGR (`0x3a:06/0a`), `apply_dsp_value` recording/decoder families, balance math (`-100..=100`), and capture endpoint kind matching (`RU + EN`).
- [ ] Implement codec, worker handlers, baseline/reenum reads, balance L/R via `IAudioEndpointVolume` channels, and capture/monitoring enumeration with honest `active`/`disabled`/`unplugged`/`unavailable` status.
- [ ] Run `cargo test --manifest-path src-tauri/Cargo.toml` — PASS.
- [ ] Commit `feat(m3): extend HID protocol, worker, and Core Audio for CrystalVoice, Dolby, lighting, and balance`.

### Task 2: Auto-Profiles, Global Hotkeys, Autostart, Toasts, Diagnostics & IPC (`PER-182`)
- Create: `src-tauri/src/autoprofiles.rs`, `src-tauri/src/hotkeys.rs`, `src-tauri/src/system.rs`
- Modify: `src-tauri/Cargo.toml`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/state.rs`, `src-tauri/src/win_audio.rs`
- [ ] Write failing unit tests for `AutoProfileEngine` (priority, `R1 -> R2 -> None` restore, `ForegroundWindow` vs `RunningProcess`, manual override hold/release, corrupt JSON fallback, exe normalization), hotkey parser/validator (modifiers required, duplicates rejected), log rotation cap, and diagnostic report formatting.
- [ ] Implement `autoprofiles.rs`, `hotkeys.rs`, `system.rs` (hidden Win32 message-pump thread for `SetWinEventHook` + `RegisterHotKey` + `Shell_NotifyIconW` `NIF_INFO` toasts, `HKCU\...\Run` autostart, rotating file logger, Explorer open, diagnostic summary & export), and wire Tauri IPC in `commands.rs` / `lib.rs` (plus `g6-system-sync` running-process check).
- [ ] Run `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo check --all-targets` — PASS.
- [ ] Commit `feat(m3): add auto-profiles hook, global hotkeys, autostart, native toasts, and diagnostics`.

### Task 3: Frontend Screens — Mixer/Voice, Device, Auto-Profiles & Settings (`PER-183`)
- Create: `src/views/MixerView.tsx`, `src/views/AutoProfilesView.tsx`, `src/components/AutoRuleDialog.tsx`
- Modify: `src/views/DeviceView.tsx`, `src/views/SettingsView.tsx`, `src/api/types.ts`, `src/api/g6.ts`, `src/i18n/ru.json`, `src/i18n/en.json`, `src/App.tsx`, `src/__tests__/app.test.tsx`
- [ ] Write failing Vitest tests for `MixerView` (no playback volume duplicate, balance L/R, inactive inputs status, CrystalVoice + Mic Boost), `DeviceView` (Dolby modes, lighting on/off + RGB + disabled Pulsate/Cycle), `AutoProfilesView` + rule dialog + hotkey recorder, `SettingsView` (autostart, toasts toggle, open/copy/export logs), and zero parentheses across `ru.json`/`en.json`.
- [ ] Implement API types, `MockG6Backend` (with `?inactive_inputs=1` / `?empty_rules=1` / `?disconnected=1` QA query flags), i18n, UI components, and `App.tsx` / `Ctrl+K` wiring.
- [ ] Run `npm run test`, `npm run typecheck`, `npm run build` — PASS.
- [ ] Commit `feat(m3): implement Mixer/Voice, Device, Auto-Profiles, and Settings additions`.

### Task 4: Visual QA, Pre-Flight, PR, Self-Hosted CI, Cross-Model Review & Closeout (`PER-184`)
- [ ] Capture and inspect Visual QA screenshots via `minimal-app-design/scripts/ui-check.mjs` for `mixer`, `device`, `auto`, `settings`, rule modal, empty rules, and inactive inputs across Light/Dark, `70%`/`100%`/`150%`, and `680×600`; fix any visual issues immediately and re-verify.
- [ ] Run full local pre-flight (`npm run typecheck`, `npm run test`, `npm run build`, `cargo check --all-targets`, `cargo test` for `src-tauri` & `spikes/g6-probe` with `RUSTFLAGS=-D warnings`).
- [ ] Push branch, open PR via `gh pr create`, attach PR URL to `PER-181..184`, wait for green `[self-hosted, Windows]` CI, run cross-model review via `agy-review.py`, fix findings, post PR comment, merge `--squash --delete-branch`.
- [ ] Close `PER-181..184` with comments, post Linear Project Status Update, and update Notion `G6 Renovation` Living Docs.
