# M2 — SBX Acoustic Engine, 10-Band EQ & SB Command Importer Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task inline. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver full bidirectional SBX Acoustic Engine, 10-band hardware EQ (simultaneous with SBX), Scout Mode (`firmware-exclusive`), profile storage (`%APPDATA%\G6Renovation\profiles.json`), read-only Sound Blaster Command JSON importer, and the complete Screen 2 (`Звук и EQ`) in Ink & Paper monochrome (`RU + EN`).

**Architecture:** Extend `src-tauri/src/protocol.rs` and `src-tauri/src/g6_hid.rs` for full `0x96` DSP and `0x26` global-mode read/write plus unsolicited `5a 11` sync on output switch; add `src-tauri/src/profiles.rs` for built-in/custom profiles and read-only SB Command JSON parsing (`Presets\EQ\*.json` and `Profiles\*.json`); expose typed Tauri commands in `commands.rs` and tray profile switching in `tray.rs`; build `src/views/SoundView.tsx` + `src/components/SbImportDialog.tsx` with ~35 ms slider throttling and native `<dialog closedby="any">`.

**Tech Stack:** Rust (edition 2021, Tauri v2, `hidapi`, `serde`, `serde_json`, `thiserror`), React 19, TypeScript 5, Tailwind CSS v4, Vitest, Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-26-g6-renovation-design.md`  
**Protocol Matrix:** `docs/superpowers/specs/g6-protocol-matrix.md`  
**Mockup:** `.superpowers/brainstorm/session-1/content/g6-renovation-mockup-v2.html`  
**Linear Issues:** `PER-177` (M2.1), `PER-178` (M2.2), `PER-179` (M2.3), `PER-180` (M2.4)

## Global Constraints

- Minimal App Design §0 size: **New screen or view** in an existing app — Ink & Paper monochrome (`Crisp Light`, `Pure Dark`, `System`), zero unnecessary parentheses, zero duplicate global controls (no second Direct Mode switch or volume slider), `tabular-nums`, `min-h-*` / `min-w-0` / `shrink-0`, native `<dialog closedby="any">` with light-dismiss fallback, QA across Light/Dark, `70%`/`100%`/`150%`, `680×600`, Direct Mode banner, Scout Mode, and Import dialog.
- Verified `0x96` IEEE-754 LE `f32` IDs: `00/01` Surround, `02/03` Dialog+, `04/05` Smart Volume + `06` Mode (`0.0`=Normal, `1.0`=Loud, `2.0`=Night), `07/08` Crystalizer, `09` EQ toggle, `0A` EQ Preamp (`-12.0..=12.0` dB), `0B..14` 10 EQ bands (`31 Hz – 16 kHz`, `-12.0..=12.0` dB), `17` Bass XOver (`10.0..=300.0` Hz, default `80.0`), `18/19` Bass toggle/level; `0x26`: `01` SBX Master, `02` Scout Mode.
- SBX + 10-band EQ operate simultaneously without disabling each other.
- `Scout Mode` (`0x26:02`) is `firmware-exclusive`: firmware temporarily overrides EQ/Surround while active and restores them on disable; backend/UI keep user DSP values intact and dim conflicting controls honestly.
- While `Direct Mode` is active, Screen 2 displays the banner «Direct Mode активен — SBX и аппаратный EQ обойдены» and dims SBX/EQ; switching profiles while in Direct Mode silently saves the selected profile "behind the bypass" without turning off `Direct Mode`.
- Profiles (`Музыка`, `Игры`, `Кино`, custom) store `SBX + 10-band EQ + Scout Mode` in `%APPDATA%\G6Renovation\profiles.json` without touching hardware routing (`DAC filter`, `S/PDIF`, format, channels).
- Sound Blaster Command import (`%LOCALAPPDATA%\Creative\...\Product\G6\`) is strictly read-only; name collisions append `· Импорт` (or `· Импорт N`).
- Compact placeholder card «Расширенный DSP · Этап 2» remains at the bottom of Screen 2.

## Review Focus

1. **Scout Mode overwriting user DSP state:** When Scout Mode is enabled, G6 pushes `5a 11` with `96:09=0` and `96:00=0`; `g6_hid` must not clobber the user's remembered EQ/Surround values and must restore cleanly when Scout turns off — pinned in Task 1.
2. **Direct Mode bypass safety on profile switch:** Switching profile while `Direct Mode` is active must update active profile state and persist it without sending `SetDirectMode(false)` or disrupting USB audio — pinned in Task 2.
3. **Malformed or partial SB Command JSON files & name collisions:** Importer must skip corrupt/unreadable JSON gracefully without crashing, clamp out-of-range gains/levels/xover, handle empty `Name` (falling back to `Id` / stem), handle both `Speaker`/`Headphone` and `Type: 0/1` entries, and never write to `%LOCALAPPDATA%\Creative` — pinned in Task 2.
4. **Rapid slider dragging (SBX / 10-band EQ):** Out-of-order async IPC replies must not snap sliders back to stale values; frontend throttles writes ~35 ms and backend/UI preserve optimistic values cleanly — pinned in Tasks 2 & 3.
5. **10-band EQ + Preamp layout at `70%` / `150%` / `680×600`:** 11 EQ sliders must remain legible, operable via keyboard & pointer, and free of clipping or horizontal page overflow in Light and Dark themes — pinned in Tasks 3 & 4.

---

### Task 1: Protocol & Bidirectional HID DSP Worker (`PER-177`)

**Files:**
- Modify: `src-tauri/src/protocol.rs`
- Modify: `src-tauri/src/g6_hid.rs`

**Interfaces:**
- Produces:
  - `protocol::{SbxEffect, SmartVolumeMode, SbxState, EqState, DspSnapshot, DSP_FAMILY_PLAYBACK, EQ_TOGGLE_ID, EQ_PREAMP_ID, EQ_FIRST_BAND_ID, EQ_LAST_BAND_ID, BASS_XOVER_ID, SMART_VOL_MODE_ID, GLOBAL_MODE_SBX, GLOBAL_MODE_SCOUT, build_global_mode_packets, build_dsp_read, build_dsp_write, build_dsp_write_and_read, encode_eq_gain_db, encode_percent, encode_bass_xover}`
  - `HidSnapshot` extended with `dsp: DspSnapshot` (`sbx: SbxState`, `eq: EqState`)
  - `G6Command` extended with `SetSbxMaster(bool)`, `SetScoutMode(bool)`, `SetSbxEffectEnabled(SbxEffect, bool)`, `SetSbxEffectLevel(SbxEffect, u8)`, `SetSmartVolumeMode(SmartVolumeMode)`, `SetBassXover(u16)`, `SetEqEnabled(bool)`, `SetEqPreamp(f32)`, `SetEqBand(usize, f32)`, `ApplyDspProfile { sbx_master: bool, scout_mode: bool, sbx: SbxState, eq: EqState }`

- [ ] **Step 1:** Write failing unit tests in `protocol.rs` and `g6_hid.rs` covering `0x96` packet builders, range validation (`-12..=12` dB, `0..=100%`, `10..=300` Hz), multi-block `5a 11` parsing into `DspSnapshot`, simultaneous `SBX + EQ` apply without opposing disable, and `Scout Mode` preserving user `eq.enabled` / `sbx.surround_enabled` when firmware pushes `96:09=0` / `96:00=0`.
- [ ] **Step 2:** Run `cargo test --manifest-path src-tauri/Cargo.toml` — verify new tests fail.
- [ ] **Step 3:** Implement DSP types, builders, validation, baseline/output-switch DSP reads, unsolicited `5a 11` handling, and `G6Command` handlers in `protocol.rs` and `g6_hid.rs`.
- [ ] **Step 4:** Run `cargo test --manifest-path src-tauri/Cargo.toml` — verify all tests pass.
- [ ] **Step 5:** Commit `feat(m2): extend G6 HID protocol and worker for SBX, 10-band EQ, and Scout Mode`.

### Task 2: Profiles Store, Read-Only SB Command Importer & Tauri IPC (`PER-178`)

**Files:**
- Create: `src-tauri/src/profiles.rs`
- Modify: `src-tauri/src/state.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/tray.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `protocol::{SbxState, EqState, DspSnapshot, SbxEffect, SmartVolumeMode}`, `g6_hid::{G6Command, HidSnapshot}`
- Produces:
  - `profiles::{SoundProfile, ProfileStore, SbImportCandidate, SbImportKind, ImportResult, default_profiles_path, discover_sb_command_dir, scan_sb_command_dir, parse_sb_eq_json, parse_sb_profile_json, resolve_unique_name}`
  - `AppStateSnapshot` extended with `profiles: Vec<SoundProfile>`, `active_profile_id: Option<String>`
  - Tauri commands: `set_sbx_master`, `set_scout_mode`, `set_sbx_effect`, `set_smart_volume_mode`, `set_bass_xover`, `set_eq_enabled`, `set_eq_preamp`, `set_eq_band`, `reset_eq_flat`, `apply_profile`, `save_custom_profile`, `delete_profile`, `scan_sb_command_imports`, `import_sb_command_items`

- [ ] **Step 1:** Write failing unit tests in `profiles.rs` and `commands.rs`: built-in defaults (`Музыка`, `Игры`, `Кино`), round-trip persistence + corrupt fallback, parsing real SB Command EQ JSON (`Speaker`/`Headphone`, `PreAmp`, 10 `Bands`) & SBX Profile JSON (`Type: 0/1`, `SVM.Mode`, `Bass.XOver`, empty `Name` fallback, UUID custom profiles), collision suffix `· Импорт` / `· Импорт 2`, invalid JSON resilience, and silent profile switch while `Direct Mode` is active.
- [ ] **Step 2:** Run `cargo test --manifest-path src-tauri/Cargo.toml` — verify failure.
- [ ] **Step 3:** Implement `profiles.rs`, wire `ProfileStore` into `state.rs` / `commands.rs` / `lib.rs` / `tray.rs` (quick profile switching in tray).
- [ ] **Step 4:** Run `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — PASS.
- [ ] **Step 5:** Commit `feat(m2): add profiles store, read-only SB Command importer, and DSP IPC commands`.

### Task 3: Frontend Screen 2 (`Звук и EQ`) & SB Command Import Dialog (`PER-179`)

**Files:**
- Create: `src/views/SoundView.tsx`, `src/components/SbImportDialog.tsx`
- Modify: `src/api/types.ts`, `src/api/g6.ts`, `src/i18n/ru.json`, `src/i18n/en.json`, `src/styles/app.css`, `src/App.tsx`, `src/__tests__/app.test.tsx`

**Interfaces:**
- Consumes: typed IPC methods on `g6Api` + `MockG6Backend` with realistic SBX/EQ/Scout/profile/import simulation (plus URL flags `?tab=sound&direct=1`, `?tab=sound&scout=1`, `?tab=sound&import=1` for Visual QA).
- Produces: full `SoundView` (profiles bar, Scout Mode switch & exclusive status pill, Direct Mode bypass banner + dimming, SBX Acoustic Engine card, 10-band EQ card with vertical/compact sliders + Preamp + Reset Flat, «Расширенный DSP · Этап 2» card) and native `<dialog closedby="any">` `SbImportDialog`.

- [ ] **Step 1:** Write failing Vitest tests in `src/__tests__/app.test.tsx`: RU/EN parity & zero forbidden parentheses, simultaneous SBX + EQ controls without duplicate Direct Mode/volume controls, Direct Mode bypass banner & dimmed grid, Scout Mode exclusive status & dimmed conflicting controls without resetting values, profile switching + saving custom profile, and SB Command import dialog open/select/import flow.
- [ ] **Step 2:** Run `npm run test` — verify new tests fail.
- [ ] **Step 3:** Implement types, `g6Api` / `MockG6Backend`, i18n (`ru.json`/`en.json`), slider CSS, `SoundView.tsx`, `SbImportDialog.tsx`, and wire into `App.tsx` (including `Ctrl+K` actions for Scout Mode / profiles / SB Command import).
- [ ] **Step 4:** Run `npm run test`, `npm run typecheck`, `npm run build` — PASS.
- [ ] **Step 5:** Commit `feat(m2): implement Sound & EQ screen and SB Command import dialog`.

### Task 4: Visual QA, Pre-Flight, PR, Self-Hosted CI, Cross-Model Review & Closeout (`PER-180`)

**Files:**
- Modify: any UI/backend polish discovered during Visual QA or PR review.
- Update: Notion `G6 Renovation` page & Linear `PER-177..180` + Project Status Update.

- [ ] **Step 1:** Run `minimal-app-design/scripts/ui-check.mjs` against live Vite server for `?tab=sound` across Light/Dark, `70%`/`100%`/`150%`, `680×600`, Direct Mode (`?tab=sound&direct=1`), Scout Mode (`?tab=sound&scout=1`), and Import dialog (`?tab=sound&import=1`). Inspect every screenshot and fix any visual defect immediately.
- [ ] **Step 2:** Run full local pre-flight: `npm run test`, `npm run typecheck`, `npm run build`, `cargo test --manifest-path src-tauri/Cargo.toml`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path spikes/g6-probe/Cargo.toml`.
- [ ] **Step 3:** Push branch, open PR via `gh pr create`, attach PR URL to `PER-177..180`, wait for green `[self-hosted, Windows]` CI, run review via `agy-review.py`, fix any real findings, post PR review summary comment, merge PR with `--squash --delete-branch`.
- [ ] **Step 4:** Close `PER-177..180` with completion comments, publish Linear Project Status Update, and update Notion `G6 Renovation` Living Docs.
