# M1 — App Shell, Tray, Self-Hosted Windows CI & Playback Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task inline. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the working Tauri v2 + React/TS/Tailwind v4 desktop application shell with Ink & Paper monochrome UI, pinned sidebar dock (per-output volume/mute memory), Output screen, destroy-on-close system tray, `Creative.SBCommand.exe` conflict banner, and self-hosted Windows CI.

**Architecture:** Rust Tauri v2 backend (`src-tauri/`) with isolated modules (`protocol`, `g6_hid`, `win_audio`, `state`, `tray`, `commands`) driving a React 19 + TypeScript + Tailwind v4 frontend (`src/`) via typed IPC and push events. Blocking HID I/O runs on a dedicated worker thread with automatic ~600 ms USB re-enumeration recovery; Windows Core Audio/WASAPI runs on blocking tasks; closing the main window destroys WebView2 while keeping the tray and HID worker alive.

**Tech Stack:** Rust (edition 2021), Tauri v2 (`tauri`, `tray-icon`), `hidapi`, `windows` 0.61 (`Win32_Media_Audio`, `Win32_System_Diagnostics_ToolHelp`), `serde`, `thiserror`; React 19, TypeScript 5, Vite 6, Tailwind CSS v4 (`@tailwindcss/vite`), Vitest.

**Spec:** `docs/superpowers/specs/2026-12-26-g6-renovation-design.md`  
**Protocol Matrix:** `docs/superpowers/specs/g6-protocol-matrix.md`  
**Mockup:** `.superpowers/brainstorm/session-1/content/g6-renovation-mockup-v2.html`

## Global Constraints

- Minimal App Design §0 size: **New app, before first release** — Ink & Paper monochrome (`Crisp Light`, `Pure Dark`, `System`), temporary monochrome `G6` monogram (final 6-variant icon gate deferred to M4), smart `rem` zoom (`70%–200%`, `app_ui_zoom`), resizable floating inset panel (`260px`, `220–420px`, `app_sidebar_width`), zero unnecessary parentheses, zero duplicate global controls.
- Strictly unelevated Windows 11 execution; zero Creative DLL dependencies.
- Open strictly `041E:3256` `MI_04` (`UsagePage >= 0xFF00`); reject `MI_03` (`0x000C`).
- `Direct Mode` (`0x39:05`) and `S/PDIF Out Direct` (`0x39:0d`) trigger ~600 ms USB re-enumeration — worker must reconnect and confirm via `5a 39 01 01`.
- Separate volume (0–100%) and mute memory per output (`Headphones` vs `Speakers`) persisted in `%APPDATA%\G6Renovation\state.json`.
- `S/PDIF Stereo Mix` has no `MI_04` HID opcode — expose `Off` / `Direct` and mark `Stereo Mix` honestly as unsupported via HID.
- `RU + EN` JSON dictionary with auto-detected system locale and manual toggle in Settings.
- Self-hosted CI only (`[self-hosted, Windows]`), `concurrency: cancel-in-progress: true`, fork PR guard for public repo, zero `actions/cache`.

## Review Focus

1. **USB re-enumeration disconnect during `Direct Mode` / `S/PDIF Direct` write:** HID worker must treat write/read disconnect during flag toggle as expected re-enumeration, retry `MI_04` open, confirm via `5a 39 01 01`, and recover state without getting stuck disconnected — pinned in Task 2.
2. **Volume jump / hearing damage when switching Headphones <-> Speakers:** switching outputs must snapshot outgoing live volume/mute, switch hardware output, and restore target output's saved volume/mute (defaulting to a safe level if never saved) — pinned in Task 3.
3. **Concurrent / overlapping channel test tones or missing G6 endpoint:** `play_channel_test` must reject overlapping playback cleanly via an atomic guard and return a typed error when G6 audio endpoint is absent — pinned in Task 2.
4. **Destroy-on-close tray lifecycle & window recreation:** closing `"main"` with `destroy_on_close = true` must prevent app exit (`RunEvent::ExitRequested` with `code.is_none()`), destroy the webview, and let tray click recreate `"main"` cleanly without panicking on duplicate label — pinned in Task 4.
5. **Zoom breakage & FOUC in Light/Dark at 70% / 100% / 150% / narrow window:** inline `<head>` script must apply theme + `--app-zoom` before first paint; layouts must use `min-w-0`, `shrink-0`, `flex-wrap`, and zero rigid clipping heights — pinned in Tasks 5–7.

---

### Task 1: Project Scaffolding & Self-Hosted Windows CI

**Files:**
- Create: `package.json`, `tsconfig.json`, `vite.config.ts`, `index.html`
- Create: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`
- Create: `src-tauri/icons/icon.ico`, `src-tauri/icons/32x32.png`, `src-tauri/icons/128x128.png` (temporary monochrome `G6` monogram)
- Create: `.github/workflows/ci.yml`
- Modify: `.gitignore`

**Interfaces:**
- Produces: buildable Tauri v2 + Vite + Tailwind v4 + Vitest workspace and `.github/workflows/ci.yml` (`frontend` and `rust` parallel jobs on `[self-hosted, Windows]`).

- [ ] **Step 1:** Create frontend config (`package.json`, `tsconfig.json`, `vite.config.ts`, `index.html` with FOUC-free theme & zoom bootstrap) and install npm dependencies (`npm install`).
- [ ] **Step 2:** Create `src-tauri/` scaffolding (`Cargo.toml`, `build.rs`, `tauri.conf.json` with `decorations: false`, `capabilities/default.json`, temporary monochrome `G6` icons).
- [ ] **Step 3:** Create `.github/workflows/ci.yml` strictly on `[self-hosted, Windows]` with `concurrency: cancel-in-progress: true`, public-repo fork guard, `timeout-minutes: 20`, local disk caches (`C:\ci-cache\g6-renovation\...`), and parallel `frontend` + `rust` jobs.
- [ ] **Step 4:** Verify `npm run typecheck` and `cargo check --manifest-path src-tauri/Cargo.toml` succeed with stub `main.rs`/`lib.rs`.
- [ ] **Step 5:** Commit scaffolding & CI.

### Task 2: Rust Hardware Layer (`protocol`, `g6_hid`, `win_audio`)

**Files:**
- Create: `src-tauri/src/protocol.rs`
- Create: `src-tauri/src/g6_hid.rs`
- Create: `src-tauri/src/win_audio.rs`

**Interfaces:**
- Produces:
  - `protocol::{OutputTarget, DacFilter, SpdifOutMode, InputEvent, ...}` (all 5 DAC filters incl. `Nos`)
  - `g6_hid::{G6WorkerHandle, HidConnectionState, HidSnapshot, G6Command, select_g6_control_path, reconnect_after_flag_toggle}`
  - `win_audio::{AudioFormatPreset, ChannelLayout, AudioSnapshot, AudioController, match_g6_endpoint, classify_policy_error, is_sb_command_running}`

- [ ] **Step 1:** Port verified `protocol.rs` with full serde serialization and unit tests (all 5 DAC filters, 65-byte frames, input parsing).
- [ ] **Step 2:** Implement `g6_hid.rs` with `G6HidDevice` trait, strict `MI_04` selector, dedicated worker thread, unsolicited report listener, and tested `reconnect_after_flag_toggle` logic using a mock transport simulating USB disconnect + reconnect on attempt 2.
- [ ] **Step 3:** Implement `win_audio.rs` with locale-independent G6 endpoint lookup, `IAudioEndpointVolume` get/set volume & mute, `IPolicyConfig` format/channel switching (`32/384`, `24/96`, `24/48`, `2.0`/`5.1`/`7.1`), single-flight multi-channel WASAPI test tone generator, and Win32 ToolHelp `Creative.SBCommand.exe` detector (no `tasklist.exe` spawn).
- [ ] **Step 4:** Run `cargo test --manifest-path src-tauri/Cargo.toml` — all unit tests green.
- [ ] **Step 5:** Commit hardware layer.

### Task 3: Application State & Per-Output Volume Memory (`state.rs`)

**Files:**
- Create: `src-tauri/src/state.rs`

**Interfaces:**
- Consumes: `protocol::{OutputTarget, DacFilter, SpdifOutMode}`, `win_audio::{AudioFormatPreset, ChannelLayout}`
- Produces:
  - `OutputVolumeMemory { volume: u8, muted: bool }`
  - `PersistedPrefs { headphones: OutputVolumeMemory, speakers: OutputVolumeMemory, destroy_on_close: bool }`
  - `AppStateSnapshot` (serializable DTO pushed to UI)
  - `AppStateManager` with `switch_output_memory(from, to, current_vol, current_muted) -> OutputVolumeMemory`, atomic JSON persistence (`%APPDATA%\G6Renovation\state.json`).

- [ ] **Step 1:** Write unit tests pinning per-output volume/mute save & restore (`Headphones` 30% unmuted <-> `Speakers` 70% muted), clamping `0..=100`, and round-trip JSON persistence with corrupt-file fallback.
- [ ] **Step 2:** Implement `state.rs` so tests pass.
- [ ] **Step 3:** Run `cargo test --manifest-path src-tauri/Cargo.toml state` — PASS.
- [ ] **Step 4:** Commit `state.rs`.

### Task 4: Tauri Commands, Destroy-on-Close Tray & App Wiring (`commands.rs`, `tray.rs`, `lib.rs`)

**Files:**
- Create: `src-tauri/src/commands.rs`, `src-tauri/src/tray.rs`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/src/main.rs`

**Interfaces:**
- Consumes: `g6_hid`, `win_audio`, `state`
- Produces: Tauri commands (`get_app_state`, `set_output`, `set_direct_mode`, `set_volume`, `set_mute`, `set_dac_filter`, `set_audio_format`, `set_channel_layout`, `play_channel_test`, `set_spdif_mode`, `set_destroy_on_close`, `refresh_state`), event `"g6-state-changed"`, tray icon with menu (Open, Headphones, Speakers, Direct Mode, Quit) and destroy-on-close lifecycle (`RunEvent::ExitRequested` + `WebviewWindowBuilder` recreate).

- [ ] **Step 1:** Write unit tests for tray menu state labels and error code formatting (`ERR_...`) in `commands.rs` / `tray.rs`.
- [ ] **Step 2:** Implement `commands.rs`, `tray.rs`, `lib.rs`, `main.rs`.
- [ ] **Step 3:** Run `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` and `cargo test --manifest-path src-tauri/Cargo.toml` — PASS.
- [ ] **Step 4:** Commit Tauri backend wiring.

### Task 5: Frontend Foundation (Design Tokens, Theme, `rem` Zoom, i18n, IPC Bridge)

**Files:**
- Create: `src/styles/app.css`
- Create: `src/i18n/ru.json`, `src/i18n/en.json`, `src/i18n/index.ts`
- Create: `src/lib/theme.ts`, `src/lib/zoom.ts`
- Create: `src/api/g6.ts`, `src/api/types.ts`
- Test: `src/lib/__tests__/zoom-theme-i18n.test.ts`

**Interfaces:**
- Produces: Ink & Paper CSS tokens (`Crisp Light`, `Pure Dark`, `System`), `UIZoomController` (`70%–200%`, `app_ui_zoom`), `ThemeController` (`light`/`dark`/`system` syncing `<meta name="color-scheme">` and `data-theme`), `useI18n()` (`RU + EN` with auto-detect), `g6Api` (Tauri invoke/listen + browser mock fallback for Visual QA).

- [ ] **Step 1:** Write Vitest unit tests covering zoom clamping/steps (`0.70..=2.00`), theme persistence/system fallback, RU/EN key parity (every key in `ru.json` exists in `en.json` and contains zero forbidden parentheses), and mock per-output volume memory.
- [ ] **Step 2:** Implement CSS tokens, `zoom.ts`, `theme.ts`, `i18n/`, and `api/g6.ts`.
- [ ] **Step 3:** Run `npm run test` and `npm run typecheck` — PASS.
- [ ] **Step 4:** Commit frontend foundation.

### Task 6: App Shell, Resizable Sidebar, Pinned Dock, Output Screen & Settings

**Files:**
- Create: `src/components/Titlebar.tsx`
- Create: `src/components/Sidebar.tsx`, `src/components/HardwareDock.tsx`
- Create: `src/components/ConflictBanner.tsx`, `src/components/ErrorToast.tsx`, `src/components/CommandPalette.tsx`
- Create: `src/views/OutputView.tsx`, `src/views/DeviceView.tsx`, `src/views/SettingsView.tsx`, `src/views/PlaceholderView.tsx`
- Create: `src/App.tsx`, `src/main.tsx`

**Interfaces:**
- Consumes: `g6Api`, `useI18n`, `ThemeController`, `UIZoomController`.
- Produces: Complete Option A v2 Studio Split UI matching mockup with zero duplicate controls, resizable sidebar (`220–420px`, `app_sidebar_width`, ink edge glow), pinned dock (status, Headphones/Speakers, Direct Mode, throttled volume + mute), Screen 1 `Output` (5 DAC filters, 3 audio formats, 2.0/5.1/7.1 + Test, S/PDIF Off/Direct + Stereo Mix unsupported), Screen 4 live hardware info, Screen 6 Settings (Theme, Language, Zoom, Unload UI on close), `Creative.SBCommand.exe` banner, `<dialog>` `Ctrl+K` palette, and diagnostic error toast.

- [ ] **Step 1:** Implement `Titlebar`, `Sidebar` + `HardwareDock` (with resizable split seam & edge glow), `ConflictBanner`, `ErrorToast`, and native `<dialog>` `CommandPalette`.
- [ ] **Step 2:** Implement `OutputView`, `DeviceView`, `SettingsView`, `PlaceholderView`, and wire `App.tsx` + `main.tsx`.
- [ ] **Step 3:** Add component tests verifying zero duplicate controls on `OutputView`, `S/PDIF Stereo Mix` disabled state, `Direct Mode` banner on Sound tab, and `Creative.SBCommand.exe` banner rendering.
- [ ] **Step 4:** Run `npm run test`, `npm run typecheck`, `npm run build` — PASS.
- [ ] **Step 5:** Commit UI implementation.

### Task 7: Visual QA, Live Smoke Check, Local Pre-Flight, PR & Cross-Model Review

**Files:**
- Modify: `README.md` (update status from Draft to M1 in progress/complete)
- Update: Notion pages (`G6 Renovation`, `Разработка`) after PR

- [ ] **Step 1:** Run Vite dev server and capture real screenshots in Light and Dark themes at `70%`, `100%`, `150%`, narrow window (~680px), with `Creative.SBCommand.exe` conflict banner + `Ctrl+K` dialog + Settings view; visually inspect every screenshot via `read_file` against mockup v2 and fix any visual defect immediately with fresh confirmation screenshots.
- [ ] **Step 2:** Run full local pre-flight: `npm run typecheck`, `npm run test`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (both `src-tauri` and `spikes/g6-probe`), and `cargo build --manifest-path src-tauri/Cargo.toml`.
- [ ] **Step 3:** Push branch `feat/m1-app-shell-tray-playback`, open PR against `main`, confirm self-hosted Windows CI is green, run PR review via `agy-review.py`, address any real findings, and post the review summary comment on the PR.
