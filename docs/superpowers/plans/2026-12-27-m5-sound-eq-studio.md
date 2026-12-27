# M5 — Sound & EQ Studio Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (or subagent-driven-development) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Transform Sound & EQ into a studio-grade audio control center with per-output profiles, 18 curated presets (HD 560S, 2.1 optical speakers, genres, gaming/cinema), a 28-model offline AutoEQ catalog with PEQ+GEQ data, read-only `.txt` AutoEQ/Peace import, live interactive SVG frequency-response curve, `A | B` comparison, and one-click Auto-Preamp.

**Architecture:** Rust owns backward-compatible `profiles.json` persistence (`#[serde(default)]`), per-output active profile & DSP snapshot auto-switching, RBJ biquad math, the offline AutoEQ catalog (`autoeq.rs`), read-only `.txt` parsing, and atomic `apply_dsp_snapshot` / `auto_preamp` Tauri IPC commands. React renders an Ink & Paper monochrome `SoundView` with `eqMath.ts`, interactive `EqCurveChart.tsx`, `A | B` slots lifted to `App.tsx`, and a unified native `<dialog>` `PresetCatalogDialog` (Curated, AutoEQ, SB Command, `.txt` File).

**Tech Stack:** Rust / Tauri v2 / serde / hidapi, React 19 / TypeScript / Tailwind v4, Vitest + Testing Library, Chrome/Edge `ui-check.mjs`.

**Spec:** `docs/superpowers/specs/2026-12-27-phase2-sound-presets-advanced-dsp-design.md` (Notion: `https://app.notion.com/p/4432e6735a4181eba8a7c1ecdee72598`)

## Global Constraints

- Personal project: `Hidden-Den/g6-renovation`, Linear `PER-190`..`PER-193`, milestone `M5 — Sound & EQ Studio`.
- Zero unnecessary `()[]{}` in UI copy (`src/i18n/ru.json`, `src/i18n/en.json`), strict RU/EN key parity.
- Ink & Paper monochrome (`Light` / `Dark` / `System`), smart `rem` zoom (`70%–200%`), narrow `680×600` support.
- Zero duplication of global controls (`Наушники`/`Динамики`, `Direct Mode`, master volume remain only in `HardwareDock`).
- `profiles.json` strictly backward-compatible via `#[serde(default)]`; existing IDs `music`, `gaming`, `movie` preserved.
- Strictly read-only import for both SB Command JSON and AutoEQ/Peace `.txt` files (256 KiB cap on `.txt`, 1 MiB on JSON).
- No extra npm or Cargo dependencies (`<input type="file" accept=".txt">` + IPC avoids `@tauri-apps/plugin-dialog`).
- Self-hosted Windows CI only; no changes to `.github/workflows/ci.yml`.
- Pre-flight: `RUSTFLAGS="-D warnings" cargo test --manifest-path src-tauri/Cargo.toml`, `npm run test`, `npm run build`.

## Review Focus

- Legacy `profiles.json` missing `headphonesProfileId`, `speakersProfileId`, `category`, `parametricEq`, `headphonesDspSnapshot`, `speakersDspSnapshot` must load without losing user custom profiles and preserve `music`/`gaming`/`movie`.
- Switching `Headphones ↔ Speakers` in Direct Mode must update active profile indicator behind the bypass without turning Direct Mode off or sending DSP packets prematurely; turning Direct Mode off must flush the pending profile.
- Importing an AutoEQ model or `.txt` file with a name colliding with an existing or built-in profile must append `· Импорт` / `· Импорт N` cleanly and never mutate the source file.
- Malformed, empty, comma-decimal (`-5,4 dB`), BOM-prefixed, `GraphicEQ:`, or oversized (`> 256 KiB`) `.txt` files must either parse cleanly (BOM, comma decimals, CRLF, GraphicEQ) or return a clear error without panicking.
- `A | B` comparison, `Auto-Preamp`, and interactive SVG drag must never corrupt state when Direct Mode or Scout Mode is active, and `A | B` must apply snapshots atomically via `apply_dsp_snapshot`.

---

### Task 1 (PER-190): Per-output profiles, categories, RBJ math, and 18 curated presets

**Files:**
- Create: `src-tauri/src/autoeq.rs` (initially biquad/PEQ/GEQ math + types, extended in Task 2)
- Modify: `src-tauri/src/profiles.rs`, `src-tauri/src/state.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`

**Deliverables:**
- `ProfileCategory` (`gear`, `genres`, `gaming_cinema`, `custom`), `PeqFilterType` (`PK`, `LSC`, `HSC`), `PeqBand`, `ParametricEqPreset`, `DspOutputSnapshot`.
- `SoundProfile` extended with `#[serde(default)]` `category`, `parametric_eq`, `recommended_output`, `source`.
- `ProfileStore` extended with `#[serde(default)]` `headphones_profile_id`, `speakers_profile_id`, `headphones_dsp_snapshot`, `speakers_dsp_snapshot`.
- 18 curated presets (preserving `music`, `gaming`, `movie`): exact Oratory1990 `Sennheiser HD 560S · Harman` PEQ + biquad-derived GEQ, `HD 560S · Warm`, three `2.1` speaker presets, `Open-Back`, `Closed-Back`, `IEM`, `Monitor · Flat`, 6 genres, 3 gaming/cinema.
- Output switch (`switch_output_inner_with_source` & unsolicited `reconcile_hid_update`) saves outgoing DSP snapshot and switches to incoming output's profile/snapshot (behind bypass if Direct Mode is active).
- `AppStateSnapshot` exposes `headphones_profile_id` and `speakers_profile_id`.
- Unit tests covering legacy `profiles.json` load, HD 560S exact PEQ & derived GEQ, auto-preamp calculation, delete cleanup across both outputs, and Direct Mode output-switch overlay.

- [ ] Implement Task 1 & run `RUSTFLAGS="-D warnings" cargo test --manifest-path src-tauri/Cargo.toml`
- [ ] Commit Task 1

### Task 2 (PER-191): 28-model offline AutoEQ catalog, read-only `.txt` parser, and Tauri IPC

**Files:**
- Modify: `src-tauri/src/autoeq.rs`, `src-tauri/src/profiles.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`
- Modify: `src/api/types.ts`, `src/api/g6.ts`

**Deliverables:**
- 28 offline AutoEQ entries with real PEQ bands + RBJ-derived 10-band GEQ (`Sennheiser HD 560S/600/650/660S/800S`, `Beyerdynamic DT 770 80/250, 990, 1990 Pro`, `Audio-Technica M50x/R70x`, `Sony WH-1000XM4/XM5/MDR-7506`, `HiFiMAN Sundara/Edition XS`, `AKG K702/K371`, `Philips SHP9500/X2HR`, `HyperX Cloud II/Alpha`, `Moondrop Chu II/Aria/Blessing 3`, `Koss Porta Pro`, `Apple AirPods Pro 2`, `Truthear Zero Red`).
- Strictly read-only `parse_autoeq_txt(name, content)` supporting AutoEQ/Peace `Preamp:` + `Filter:` (`PK`/`LSC`/`HSC`, `OFF` skipped, comma decimals, UTF-8 BOM, CRLF), `GraphicEQ:` interpolation, and `256 KiB` size cap.
- Tauri IPC commands registered in `lib.rs`: `get_autoeq_catalog`, `import_autoeq_profile`, `preview_eq_txt`, `import_eq_txt`, `auto_preamp`, `apply_dsp_snapshot`.
- Matching TS types and `MockG6Backend` implementation (sharing a small catalog mirror or deterministic mock entries for browser Visual QA & Vitest).
- Rust unit tests for all 28 catalog entries, AutoEQ/Peace `.txt` parsing, `GraphicEQ:` parsing, comma decimals, BOM, `OFF` filters, oversized/malformed inputs.

- [ ] Implement Task 2 & run `RUSTFLAGS="-D warnings" cargo test --manifest-path src-tauri/Cargo.toml`
- [ ] Commit Task 2

### Task 3 (PER-192): Sound & EQ Studio UI, SVG curve, `A | B`, Auto-Preamp, and unified catalog dialog

**Files:**
- Create: `src/lib/eqMath.ts`, `src/components/EqCurveChart.tsx`, `src/components/PresetCatalogDialog.tsx`
- Modify: `src/components/SbImportDialog.tsx` (export reusable `SbImportPanel`), `src/views/SoundView.tsx`, `src/App.tsx`, `src/i18n/ru.json`, `src/i18n/en.json`, `src/styles/app.css`
- Modify: `src/__tests__/app.test.tsx`

**Deliverables:**
- `src/lib/eqMath.ts`: RBJ peaking/shelf magnitude math, 10-band GEQ curve evaluation, PEQ curve evaluation, `computeAutoPreampDb`, SVG path generator.
- `EqCurveChart.tsx`: Ink & Paper monochrome SVG chart (`viewBox="0 0 420 116"`, circular dots, dashed `0 dB`, subtle grid, optional clipping indicator if `preamp + peak > 0 dB`, pointer-drag band editing + hover readout).
- `PresetCatalogDialog.tsx`: native `<dialog closedby="any">` with `closedBy` fallback, 4 tabs (`Curated`, `AutoEQ`, `SB Command`, `.txt File`), search, category/form-factor pills, mini curve sparklines, 1-click apply/import, read-only `.txt` upload/paste preview.
- `SoundView.tsx`: output-aware active profile subtitle, `[Catalog] [Import] [A | B] [Scout]` toolbar, output-aware quick preset chips + custom delete + inline save (`Escape` closes), SVG curve above preamp+10-band sliders, `Auto-Preamp` button, updated `Equalizer APO · M6` stub.
- `A | B` snapshot state lifted into `App.tsx` with atomic `applyDspSnapshot`.
- Strict RU/EN parity, zero `()[]{}` in UI copy, zero duplicate global dock controls.
- Vitest tests covering per-output profile switching, AutoEQ catalog search/import, `.txt` parsing/preview/import, `A | B` comparison, `Auto-Preamp`, SVG curve updates, RU/EN parity & zero parentheses.

- [ ] Implement Task 3 & run `npm run test && npm run build`
- [ ] Commit Task 3

### Task 4 (PER-193): Visual QA matrix, pre-flight, PR, cross-model review, CI, merge, rebuild & closeout

- [ ] Run Visual QA via `ui-check.mjs` across `Sound & EQ` and `PresetCatalogDialog` (all tabs) in Light & Dark, `70%` / `100%` / `150%`, and `680×600`; inspect `sheet.png` images directly, fix any defect, and re-verify.
- [ ] Run full pre-flight (`RUSTFLAGS="-D warnings" cargo test`, `npm run typecheck`, `npm run test`, `npm run build`).
- [ ] Push branch, open PR via `gh pr create`, run cross-model review via `agy-review.py` (`claude-opus-5-5-high`, fallback `gemini-4-neon-high` with note if Claude quota exhausted), address real findings, post PR comment with table.
- [ ] Wait for green self-hosted Windows CI, squash-merge PR with `--delete-branch`.
- [ ] Rebuild & restart release `src-tauri\target\release\g6-renovation.exe`.
- [ ] Attach PR link, close `PER-190`..`PER-193` with comments, publish Linear `Project Status Update`, update Notion spec Living Doc.
