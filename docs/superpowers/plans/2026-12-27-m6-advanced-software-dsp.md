# M6 — Advanced Software DSP Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver M6 (Equalizer APO bridge, 10-band parametric EQ with live RBJ biquad curve, native BS2B headphone crossfeed, Direct Mode compatibility, double-EQ guard, and optional optical software volume) end-to-end across backend, UI, tests, Visual QA, PR review, release build, Linear, and Notion.

**Architecture:** Add a dedicated `src-tauri/src/software_dsp.rs` module holding data types, Equalizer APO detection/connect/disconnect (`config.txt.bak`, idempotent `Include:`, single-step UAC only on `PermissionDenied`), atomic `dsp-active.txt` generation (`Preamp`, 10-band `PK`/`LSC`/`HSC` filters, native `Copy`+`Delay`+`Filter: ON LP` BS2B crossfeed with auto-bypass on Speakers, and optional optical `Preamp` volume/mute). Persist user settings in `PersistedState` (`state.json`, `#[serde(default)]`) and expose runtime detection status on `AppStateSnapshot`. Wire Tauri IPC + `MockG6Backend` + `SoundView` (`Hardware | PEQ` toggle, biquad curve editor, APO panel, double-EQ guard) + `HardwareDock` (optional optical dB slider).

**Tech Stack:** Rust (`serde`, `thiserror`, `windows 0.61`, Tauri v2), React 19, TypeScript 5.8, Tailwind CSS v4, Vitest, Lucide Icons.

**Spec:** `docs/superpowers/specs/2026-12-27-phase2-sound-presets-advanced-dsp-design.md` (Notion: `https://app.notion.com/p/4432e6735a4181eba8a7c1ecdee72598`)

## Global Constraints

- No custom kernel driver, no third-party VST DLLs, no silent installer downloads.
- Equalizer APO config path: `C:\Program Files\EqualizerAPO\config\config.txt`, backup `config.txt.bak` (created once, never overwritten), include line `Include: <APPDATA>\G6Renovation\dsp-active.txt` (no quotes).
- Single-step UAC (`runas`) ONLY when direct write returns `PermissionDenied`; subsequent updates write `dsp-active.txt` in `%APPDATA%` without UAC.
- PEQ limits: `PK`/`LSC`/`HSC`, `20–20000 Hz`, `-12..+12 dB`, `Q 0.1..10.0`, default preset = exact `Sennheiser HD 560S · Oratory1990 Harman`.
- BS2B crossfeed modes: `off`, `light`, `studio`, `warm`; native APO syntax (`Copy` + `Delay` + `Filter: ON LP`); auto-bypassed on `Speakers`.
- Optical software volume: optional toggle; when active on `Speakers + Optical` (or `S/PDIF Direct`), dock slider controls APO `Preamp` (`-60..0 dB` + mute).
- Backward compatible `state.json` and `profiles.json` (`#[serde(default)]`).
- Lock order invariant in `commands.rs`: `autoprofiles -> auto_engine -> profiles -> snapshot`; dedicated `apo_io_lock` never held while acquiring those locks.
- Software DSP controls work over `Direct Mode` (`32-bit / 384 kHz`) and warn/offer 1-click disable when hardware EQ and software PEQ are both active.
- `minimal-app-design`: Ink & Paper monochrome (Light/Dark/System), zero unnecessary parentheses `()[]{}` in UI copy, strict RU/EN i18n parity, no duplicate global controls from dock.
- Branch: `feat/per-194-m6-advanced-software-dsp`; self-hosted Windows CI only; `PER-194`..`PER-197` closed manually via `linear-gemini-personal` (no `delegate`).

## Review Focus

1. `config.txt` containing spaces in `<APPDATA>` user profile path, BOM, CRLF, or an already-present `Include:` line -> must preserve original encoding/lines, never quote path, never duplicate `Include:`, and remove cleanly on disconnect even with case differences.
2. Reconnecting when `config.txt.bak` already exists -> must NOT overwrite the original `config.txt.bak`.
3. `dsp-active.txt` when switching `Headphones` <-> `Speakers`, `Line-Out` <-> `Optical`, or `S/PDIF Direct` -> crossfeed must auto-bypass on Speakers and optical `Preamp` must engage only when optical is active and toggle is on.
4. Double-EQ warning suppression -> must NOT warn when `Direct Mode` is on, when `S/PDIF Direct` is on, when hardware EQ is off, when software DSP is disabled/disconnected, or when software PEQ is off.
5. `apply_profile` with `parametricEq: Some(...)` while `Direct Mode` is active or inactive -> syncs `software_dsp.peq` and updates `dsp-active.txt` without breaking Direct Mode; invalid/NaN PEQ fields are clamped cleanly.

---

### Task 1: M6.1 & M6.2 Backend Core (`src-tauri/src/software_dsp.rs` & `state.rs`)

**Files:**
- Create: `src-tauri/src/software_dsp.rs`
- Modify: `src-tauri/src/state.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Produces types:
  - `CrossfeedMode` (`Off`, `Light`, `Studio`, `Warm` — `snake_case`)
  - `SoftwareDspSettings` (`enabled: bool`, `peq_enabled: bool`, `peq: ParametricEqPreset`, `crossfeed: CrossfeedMode`, `optical_volume_enabled: bool`, `optical_volume_db: f32`, `optical_volume_muted: bool`)
  - `SoftwareDspStatus` (`apo_installed: bool`, `apo_connected: bool`, `config_path: String`, `active_dsp_path: String`, `backup_exists: bool`, `optical_volume_active: bool`)
  - `ApoError` (`NotInstalled`, `PermissionDenied`, `UacCancelled`, `Io(String)`, `InvalidPath`)
- Produces functions:
  - `default_apo_config_path() -> PathBuf`
  - `default_active_dsp_path() -> PathBuf`
  - `detect_apo_status(config_path: &Path, active_dsp_path: &Path, settings: &SoftwareDspSettings, optical_active: bool) -> SoftwareDspStatus`
  - `config_has_include(content: &str, active_dsp_path: &Path) -> bool`
  - `add_include_line(content: &str, active_dsp_path: &Path) -> String`
  - `remove_include_lines(content: &str, active_dsp_path: &Path) -> String`
  - `connect_apo_files(config_path: &Path, active_dsp_path: &Path) -> Result<bool, ApoError>` (returns `backup_created`, tries direct write first, never overwrites existing `.bak`)
  - `disconnect_apo_files(config_path: &Path, active_dsp_path: &Path) -> Result<(), ApoError>` (removes `Include:` line, clears `dsp-active.txt`)
  - `connect_apo_with_uac_fallback(config_path: &Path, active_dsp_path: &Path) -> Result<bool, ApoError>`
  - `disconnect_apo_with_uac_fallback(config_path: &Path, active_dsp_path: &Path) -> Result<(), ApoError>`
  - `compute_peq_auto_preamp_db(peq: &ParametricEqPreset) -> f32`
  - `render_dsp_config(settings: &SoftwareDspSettings, output: OutputTarget, optical_active: bool) -> String`
  - `write_active_dsp_atomic(active_dsp_path: &Path, content: &str) -> Result<(), ApoError>`
- Adds `#[serde(default)] pub software_dsp: SoftwareDspSettings` to `PersistedState` and `#[serde(default)] pub software_dsp_status: SoftwareDspStatus` to `AppStateSnapshot`.

- [ ] **Step 1: Write failing unit tests in `src-tauri/src/software_dsp.rs` and `state.rs`** covering:
  - `Include:` detection/addition/removal with spaces, BOM, CRLF, case-insensitivity, and idempotency
  - Backup creation once without overwriting existing `config.txt.bak`
  - `render_dsp_config` for disabled state, exact HD 560S Oratory1990 Harman PEQ (`Preamp: -5.4 dB`, `PK`/`LSC`/`HSC`), BS2B crossfeed (`Light`/`Studio`/`Warm`) on Headphones, auto-bypass on Speakers, optical volume `Preamp` (`-60..0 dB` + mute `-150.0 dB`), zero dot-decimal invariant
  - `compute_peq_auto_preamp_db` and normalization clamping (`20..20000 Hz`, `-12..+12 dB`, `Q 0.1..10.0`, NaN guard)
  - `state.json` legacy deserialization defaulting `software_dsp` cleanly
- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml`** to verify RED.
- [ ] **Step 3: Implement `software_dsp.rs`, update `state.rs` and `lib.rs`**. On Windows `PermissionDenied`, build single-shot UTF-16LE `-EncodedCommand` script executed via `ShellExecuteExW` (`"runas"`, `SEE_MASK_NOCLOSEPROCESS`, wait + check exit code) with single-quoted literal path escaping.
- [ ] **Step 4: Run `RUSTFLAGS="-D warnings" cargo test --manifest-path src-tauri/Cargo.toml`** to verify GREEN.
- [ ] **Step 5: Commit M6.1 + M6.2 core.**

### Task 2: Tauri IPC Commands, Backend Wiring & Sync (`src-tauri/src/commands.rs`, `lib.rs`, `system.rs`)

**Files:**
- Modify: `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/system.rs`

**Interfaces:**
- `BackendState` gains `apo_config_path: PathBuf`, `apo_active_path: PathBuf`, `apo_io_lock: Mutex<()>`.
- Helper `sync_software_dsp_file(&self)` snapshots `(settings, output, optical_active)` under `snapshot`, drops `snapshot`, locks `apo_io_lock`, refreshes `status` and writes `dsp-active.txt` if connected.
- New IPC commands (none call `ensure_dsp_editable()`, all work over `Direct Mode`):
  - `refresh_software_dsp_status`
  - `connect_equalizer_apo`
  - `disconnect_equalizer_apo`
  - `open_equalizer_apo_site` (opens hardcoded `https://sourceforge.net/projects/equalizerapo/`)
  - `set_software_dsp_enabled(enabled: bool)`
  - `set_software_peq_enabled(enabled: bool)`
  - `set_software_peq_preamp(db: f32)`
  - `set_software_peq_band(band_index: usize, band: PeqBand)`
  - `reset_software_peq_flat`
  - `auto_software_peq_preamp`
  - `load_software_peq_from_profile(profile_id: String)`
  - `set_crossfeed_mode(mode: CrossfeedMode)`
  - `set_optical_volume_enabled(enabled: bool)`
  - `set_optical_volume_level(db: f32, muted: Option<bool>)`
- Hook `sync_software_dsp_file()` on startup, output switch (both manual and unsolicited), `set_speaker_connection`, `set_spdif_mode`, and `apply_profile` (when profile carries `parametric_eq: Some(peq)`).
- Diagnostic report includes APO installed/connected, crossfeed, and optical software volume flags.

- [ ] **Step 1: Add backend unit test for `sync_software_dsp_status_and_render`** verifying state clamping & `optical_volume_active` truth table.
- [ ] **Step 2: Wire `BackendState` fields, commands, startup sync, and hooks.**
- [ ] **Step 3: Run `RUSTFLAGS="-D warnings" cargo check --manifest-path src-tauri/Cargo.toml --all-targets && RUSTFLAGS="-D warnings" cargo test --manifest-path src-tauri/Cargo.toml`**.
- [ ] **Step 4: Commit IPC wiring.**

### Task 3: Frontend Types, API/Mock, i18n & UI (`src/`)

**Files:**
- Modify: `src/api/types.ts`, `src/api/g6.ts`, `src/lib/eqMath.ts`, `src/i18n/ru.json`, `src/i18n/en.json`
- Modify: `src/components/EqCurveChart.tsx` (add `PeqCurveChart` or `mode="peq"` RBJ biquad curve support)
- Modify: `src/components/HardwareDock.tsx`, `src/views/SoundView.tsx`, `src/App.tsx`
- Test: `src/__tests__/app.test.tsx`

**UI Requirements (`minimal-app-design`):**
- Zero `()[]{}` in all i18n strings; exact RU/EN key parity.
- `SoundView`:
  - `Аппаратный | PEQ` segmented switch in EQ card header.
  - Header master switch toggles hardware EQ in `Аппаратный` mode and software PEQ in `PEQ` mode.
  - Double-EQ warning banner with 1-click button disabling hardware EQ G6.
  - `PEQ` mode renders live mathematical RBJ biquad SVG curve (`20 Hz..20 kHz`) with draggable band nodes, Preamp slider (`-12..+12 dB`), `Авто-Preamp`, `Сброс`, and compact 10-band editor (`PK`/`LSC`/`HSC`, `Freq 20–20000`, `Gain -12..+12`, `Q 0.1..10.0`).
  - Bottom `Расширенный DSP · Equalizer APO` panel replaces M6 stub:
    - Not installed -> official link button + `Проверить`
    - Installed, not connected -> `Подключить` (primary `ink` button) + `Проверить`
    - Connected -> enable switch, Direct Mode status line when active, BS2B crossfeed `Выкл | Лёгкий | Студийный | Тёплый` (with `Обход на динамиках` indicator on Speakers), `Программная громкость оптики` toggle, and `Отключить от Equalizer APO` action with short hint `< 8` words.
- `HardwareDock`:
  - When `opticalActive && softwareDspStatus.opticalVolumeActive`, unlock slider & mute button to drive `-60..0 dB` APO `Preamp` + mute.
  - Keep existing locked behavior when toggle is off or APO is disconnected.
- `MockG6Backend`:
  - Support query params `?apo=missing`, `?apo=ready`, `?apo=connected`, `?optical=1`, `?opt_vol=1`, `?peq=1`, `?double_eq=1` for Visual QA matrix!

- [ ] **Step 1: Write failing Vitest tests** in `src/__tests__/app.test.tsx` for:
  - RU/EN parity & zero parentheses (existing test automatically enforces new keys)
  - `MockG6Backend` APO connect/disconnect, PEQ editing & auto-preamp, crossfeed bypass on Speakers, optical software volume (`-60..0 dB` + mute)
  - `SoundView` `Аппаратный | PEQ` switching, RBJ curve rendering, APO states (not installed / ready / connected), Direct Mode compatibility, double-EQ warning + 1-click hardware EQ disable
  - `HardwareDock` optical software volume unlocked vs locked
- [ ] **Step 2: Run `npm run test`** to verify RED.
- [ ] **Step 3: Implement types, `eqMath.ts` helper, `g6.ts` IPC + mock, i18n keys, `EqCurveChart` PEQ mode, `HardwareDock`, `SoundView`, and `App.tsx`.**
- [ ] **Step 4: Run `npm run typecheck && npm run test && npm run build`** to verify GREEN.
- [ ] **Step 5: Commit frontend implementation.**

### Task 4: Visual QA, Pre-flight, PR Review, CI, Release Build & Closeout (`PER-197`)

- [ ] **Step 1: Run `ui-check.mjs` Visual QA matrix** against Vite dev server across:
  - `/?tab=sound&apo=connected&peq=1` (PEQ mode + connected APO panel)
  - `/?tab=sound&apo=connected&peq=1&double_eq=1` (double-EQ warning)
  - `/?tab=sound&apo=connected&direct=1&peq=1` (PEQ over Direct Mode)
  - `/?tab=sound&apo=missing` (not found state)
  - `/?tab=sound&apo=ready` (detected, not connected)
  - `/?tab=sound&apo=connected&optical=1&opt_vol=1` (optical software volume in dock)
  in Light & Dark themes at `70%`, `100%`, `150%`, and `680×600`.
- [ ] **Step 2: Inspect screenshots (`sheet.png`), fix any visual/contrast/clipping defects, re-verify.**
- [ ] **Step 3: Run full local pre-flight** (`RUSTFLAGS="-D warnings" cargo test --manifest-path src-tauri/Cargo.toml`, `npm run typecheck`, `npm run test`, `npm run build`).
- [ ] **Step 4: Push branch, open PR via `gh pr create`, run cross-model review (`agy-review.py --model claude-opus-5-5-high`, fallback to `gemini-4-neon-high` on quota error with note), fix real findings, post PR review comment, wait for green self-hosted Windows CI, squash-merge PR.**
- [ ] **Step 5: Rebuild release binary (`npm run tauri build -- --no-bundle`) and restart `src-tauri\target\release\g6-renovation.exe`.**
- [ ] **Step 6: Close `PER-194`–`PER-197` (without `delegate`, attach PR URL + completion comment), post `CreateProjectUpdate` in Linear, update Notion spec to `Status: Shipped`.**
