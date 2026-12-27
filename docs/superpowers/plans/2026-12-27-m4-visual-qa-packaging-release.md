# M4 — Visual QA Matrix, Packaging & First Release Readiness Plan

> **For agentic workers:** Executing inline (Native) per user request. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the first public-release-ready v1 build of G6 Renovation: user-approved monochrome Ink & Paper icon assets (Light + Dark across app icons, tray, titlebar, and favicon), unelevated NSIS installer + portable executable, full Visual QA matrix across all 6 screens and states, verified self-hosted Windows CI, cross-model PR review, and synced Linear/Notion release closeout.

**Architecture:** After the user approves one of 8 Ink & Paper icon variants, render crisp Light and Dark masters from SVG and generate `src-tauri/icons/icon.ico`, `32x32.png`, `128x128.png`, plus theme-aware tray PNGs and adaptive inline SVG / favicon assets in `index.html` and `Titlebar.tsx`. Update `src-tauri/src/tray.rs` to switch the system tray icon between Light and Dark based on Windows theme preference. Enable `bundle.active: true` with `nsis` (`installMode: "currentUser"`, no UAC, no updater) in `src-tauri/tauri.conf.json`, verify `npx tauri build`, and run `minimal-app-design/scripts/ui-check.mjs` across all 6 views, dialogs, banners, Light/Dark, `70%`/`100%`/`150%`, and `680x600`.

**Tech Stack:** Tauri v2 (`tauri-cli 2.13.1`, NSIS bundler), Rust (`windows` 0.61), React 19, TypeScript 5, Tailwind CSS v4, Vitest, Headless Chrome/Edge (`ui-check.mjs`), GitHub Actions (`[self-hosted, Windows]`).

**Spec:** `docs/superpowers/specs/2026-12-26-g6-renovation-design.md`  
**Protocol Matrix:** `docs/superpowers/specs/g6-protocol-matrix.md`  
**Mockup:** `.superpowers/brainstorm/session-1/content/g6-renovation-mockup-v2.html`  
**Linear Milestone:** `M4 — Visual QA Matrix, Packaging & First Release Readiness` (`1c40098f-bcd9-4a7d-960b-42502b75a047`)  
**Linear Issues:** `PER-185` (M4.1), `PER-186` (M4.2), `PER-187` (M4.3), `PER-188` (M4.4)  
**Approved Decisions:** Icon Variant `04 — Acoustic Pulse` (Light + Dark) · Release Version `1.0.0`

## Global Constraints

- Strictly unelevated: NSIS `installMode: "currentUser"`, no UAC prompt, no Creative DLLs, no auto-updater in v1.
- Icon Approval Gate (`minimal-app-design` §7): stop and obtain explicit user sign-off on one of the 8 Light+Dark variants before generating or wiring assets into the build.
- Self-hosted Windows CI only (`[self-hosted, Windows]`), `concurrency: cancel-in-progress: true`, local disk caches only (`C:\ci-cache\`), zero public GitHub runners.
- Full Visual QA Release Gate (`minimal-app-design` §0 & §8): all 6 views, both `<dialog>` modals, `Ctrl+K` palette, conflict banner, `Direct Mode`, `Scout Mode`, disconnected/empty states, error toast, Light + Dark, `70%`/`100%`/`150%`, narrow `680x600`, approved icon in both themes; zero open visual bugs.
- Do not write to `linear-gemini` or `linear_linear`; personal workspace `linear-gemini-personal` only (no `delegate`).

## Review Focus

1. **Multi-size Windows ICO & tray icon crispness:** `icon.ico` must embed 16, 24, 32, 48, 64, and 256 px PNG/BMP frames and match the approved theme mark; Dark tray icon must remain legible on dark Windows taskbar (`#FAFAFA` glyph) and Light tray icon on light taskbar (`#0A0A0A` glyph).
2. **Unelevated NSIS installation & autostart path:** `bundle.windows.nsis.installMode: "currentUser"` installs under `%LOCALAPPDATA%` without UAC, and `HKCU\...\Run` launches the installed exe cleanly.
3. **Theme switching without flash & live tray sync:** Adaptive SVG favicon (`prefers-color-scheme`), `Titlebar` brand mark (`data-theme` + system), and `tray.rs` icon must update accurately for Light, Dark, and System modes without invisible dark-on-dark or glaring white boxes.
4. **Full Visual QA containment across extreme states:** `680x600` narrow window and `150%` zoom across all 6 screens, `SbImportDialog`, `AutoRuleDialog`, `CommandPalette`, `ConflictBanner`, `ErrorToast`, and disconnected/empty states must have zero overflow, clipping, contrast failures, or duplicate controls.
5. **Version & release metadata consistency:** `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and `README.md` must report consistent v1 metadata, and `cargo test` / `ci.yml` must remain green with `RUSTFLAGS=-D warnings`.

---

### Task 1: Icon Approval Gate & Light/Dark Asset Generation (`PER-185`)
- Present 8 distinct Ink & Paper variants (Light + Dark side by side, hero + 32px + 16px + Windows tray strip) and **STOP** for explicit user selection.
- After approval:
  - Create branch `feat/per-185-m4-release` from `main`.
  - Render Light and Dark SVG masters (`assets/icon-light.svg`, `assets/icon-dark.svg` + adaptive `public/favicon.svg` using `prefers-color-scheme` CSS inside SVG).
  - Generate `src-tauri/icons/32x32.png`, `128x128.png`, `icon.ico` (16/24/32/48/64/256), plus `src-tauri/icons/tray-light.png` & `tray-dark.png` (32x32 RGBA).
  - Update `src/components/Titlebar.tsx` (theme-aware SVG brand mark), `index.html` (adaptive `<link rel="icon">`), and `src-tauri/src/tray.rs` + `src-tauri/src/system.rs` (read Windows `AppsUseLightTheme` / `SystemUsesLightTheme` registry value for tray icon, falling back safely).
  - Add Rust unit test verifying tray theme detection fallback & PNG icon decoding (`image` bytes valid), plus Vitest assertion for Titlebar brand mark.
  - Commit `feat(m4): add approved Light/Dark app icons, tray icons, and adaptive UI mark`.

### Task 2: v1 Packaging (NSIS + Portable Exe), Docs & CI (`PER-186`)
- Modify: `src-tauri/tauri.conf.json`, `README.md`, `.github/workflows/ci.yml` (verify bundling step / optional artifact without slowing normal PR runs).
- Enable `bundle.active: true`, `targets: ["nsis"]`, `windows.nsis.installMode: "currentUser"`, `languages: ["Russian", "English"]` (or `["English", "Russian"]`), `displayLanguageSelector: true`, crisp `shortDescription` / `copyright` / `licenseFile: "../LICENSE"`.
- Keep `bundle.icon` pointing to the approved `32x32.png`, `128x128.png`, `icon.ico`.
- Run `npx tauri build` (unelevated, no updater) and verify both the NSIS installer (`*-setup.exe`) and standalone portable executable (`target/release/g6-renovation.exe`) are produced and launch without admin rights.
- Update `README.md` with v1 status (M0–M4 complete), install instructions (NSIS + portable), features, and test commands.
- Check `.github/workflows/ci.yml` stays strictly `[self-hosted, Windows]` with `concurrency: cancel-in-progress: true` and local disk cache.
- Commit `feat(m4): enable unelevated NSIS packaging and update v1 docs`.

### Task 3: Full Visual QA Matrix & Defect Fixes (`PER-187`)
- Run Vite dev server locally and execute `minimal-app-design/scripts/ui-check.mjs` covering:
  - All 6 screens: `output`, `sound`, `mixer`, `device`, `auto`, `settings`
  - States & modals: `sb_conflict=1`, `direct=1`, `scout=1`, `disconnected=1`, `inactive_inputs=1`, `empty_rules=1`, `import=1` (`SbImportDialog`), `rule_modal=1` (`AutoRuleDialog`), `CommandPalette` (`Ctrl+K`), `ErrorToast` (triggering S/PDIF Stereo Mix error), and approved icon mark
  - Matrix: `light` + `dark`, `70%` / `100%` / `150%`, narrow window `680x600`
- Inspect every generated `sheet.png` directly via `read_file`.
- Fix every visual defect found (layout, overflow, contrast, outlines, clipping, duplicate controls, microcopy, icon crispness), rebuild, and capture fresh confirmation screenshots proving 0 defects.
- Commit any fixes `fix(m4): resolve visual QA defects across views and zoom matrix`.

### Task 4: Pre-flight, Self-Hosted CI, Cross-Model Review, Merge & Closeout (`PER-188`)
- Run full local pre-flight: `npm run typecheck`, `npm run test`, `npm run build`, `RUSTFLAGS="-D warnings" cargo check/test` (`src-tauri` + `spikes/g6-probe`), `npx tauri build`.
- Push branch, open non-draft PR targeting `main`, attach PR URL to `PER-185..188` via `linear-gemini-personal`.
- Wait for `[self-hosted, Windows]` CI green.
- Run `~/.agents/skills/product-lifecycle/scripts/agy-review.py --model claude-opus-5-5-high` (fallback `gemini-4-neon-high` if Claude quota exhausted).
- Verify and fix all real findings, re-check substantial fixes with `--conversation <id>`, post single summary table comment via `gh pr comment`.
- Squash-merge PR (`--delete-branch`).
- Close `PER-185..188` with completion comments, publish `Project Status Update` in `linear-gemini-personal`, update Notion (`Status: Live`, acceptance criteria checked, PR link, commit hash).
