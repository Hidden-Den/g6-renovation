# M0 — Hardware Protocol Spike Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Verify all Creative Sound BlasterX G6 USB HID commands (`041E:3256`, `MI_04`) and Windows Core Audio APIs on live hardware via an isolated Rust CLI spike and publish the verified capability matrix.

**Architecture:** Standalone Rust CLI crate under `spikes/g6-probe/` with clean modules (`protocol.rs`, `hid_transport.rs`, `dsp_probe.rs`, `win_audio.rs`, `main.rs`) separating pure unit-tested 65-byte HID packet framing from live hardware I/O and Windows COM/WASAPI probes.

**Tech Stack:** Rust (edition 2021), `hidapi`, `windows` (`Win32_Media_Audio`, `Win32_System_Com`, `Win32_Devices_FunctionDiscovery`, `Win32_UI_Shell_PropertiesSystem`), `clap`, `serde`, `serde_json`, `thiserror`.

**Spec:** `docs/superpowers/specs/2026-12-26-g6-renovation-design.md`  
**Linear Issues:** `PER-170` (M0.1), `PER-171` (M0.2), `PER-172` (M0.3)

## Global Constraints

- Zero Creative DLL dependencies (`CTHID.dll`, `CTAudEp.dll` forbidden).
- Run strictly unelevated by default; detect and classify `E_ACCESSDENIED` explicitly instead of crashing or requesting UAC globally.
- Non-destructive against Sound Blaster Command and Creative driver `1.16.4.26`; snapshot or expose `--restore` so audio is not left muted or unexpectedly changed.
- All HID output reports are strictly 65 bytes (`Report ID 0x00` + 64-byte payload) targeting `VID 0x041E`, `PID 0x3256`, interface `MI_04` (vendor-defined usage page).
- Keep spike code strictly inside `spikes/g6-probe/` so `crates/g6-hid` and `crates/win-audio` can lift clean verified modules in `M1`.

## Review Focus

1. **Wrong HID interface opened (`MI_03` consumer control instead of `MI_04` vendor-defined):** `select_g6_control_path` must filter strictly by `VID 0x041E`, `PID 0x3256`, and `MI_04` / vendor usage page, returning a structured error when missing — pinned in Task 1.
2. **Out-of-range EQ gain (`<-12.0` / `>+12.0` dB) or SBX percent (`>100`):** packet builders must reject/clamp invalid inputs before sending bytes to hardware — pinned in Task 1.
3. **Zero-byte HID read timeout or short/malformed unsolicited input packet during `listen`:** parser and listener must handle timeouts and short frames without spinning CPU or panicking — pinned in Task 2.
4. **Localized Windows endpoint name (`Динамики (Sound BlasterX G6)` vs `Speakers (Sound BlasterX G6)`):** endpoint lookup must match by USB hardware ID (`VID_041E&PID_3256`) or case-insensitive `"sound blasterx g6"`, never hardcoded `"Speakers"` — pinned in Task 4.
5. **`IPolicyConfig` returning `E_ACCESSDENIED` when running unelevated:** Core Audio probe must classify `E_ACCESSDENIED` explicitly into the capability matrix (`requires_elevation: true`) instead of aborting — pinned in Task 4.

---
### Task 1: Packet Codec & HID Interface Selector (`PER-170` part 1)

**Files:**
- Create: `spikes/g6-probe/Cargo.toml`
- Create: `spikes/g6-probe/src/protocol.rs`
- Create: `spikes/g6-probe/src/hid_transport.rs`

**Interfaces:**
- Consumes: nothing (pure Rust + `hidapi` types).
- Produces:
  - `G6_VID: u16 = 0x041E`, `G6_PID: u16 = 0x3256`, `HID_REPORT_LEN: usize = 65`
  - Enums: `OutputTarget { Headphones, Speakers }`, `DacFilter { FastMin, SlowMin, FastLinear, SlowLinear }`, `SpdifOutMode { Off, Direct, StereoMix }`, `DecoderMode { Normal, Full, Night }`, `LightingMode { Off, Static, Pulsate, Cycle }`
  - `pub fn build_output_packets(target: OutputTarget) -> Vec<[u8; 65]>`
  - `pub fn build_direct_mode_packets(enabled: bool) -> Vec<[u8; 65]>`
  - `pub fn build_dac_filter_packets(filter: DacFilter) -> Vec<[u8; 65]>`
  - `pub fn build_spdif_packets(mode: SpdifOutMode) -> Vec<[u8; 65]>`
  - `pub fn encode_eq_gain_db(db: f32) -> Result<[u8; 4], ProtocolError>` (validates `-12.0..=12.0` dB, IEEE-754 LE)
  - `pub fn encode_percent(pct: u8) -> Result<[u8; 4], ProtocolError>` (validates `0..=100`)
  - `pub struct HidCandidate { pub vendor_id: u16, pub product_id: u16, pub interface_number: i32, pub usage_page: u16, pub path: String }`
  - `pub fn select_g6_control_path(candidates: &[HidCandidate]) -> Result<String, TransportError>`
  - `pub trait G6HidDevice { fn write_report(&self, data: &[u8; 65]) -> Result<(), TransportError>; fn read_report(&self, timeout_ms: i32) -> Result<Option<Vec<u8>>, TransportError>; }`
  - `pub struct HidApiTransport` implementing `G6HidDevice`

- [ ] **Step 1: Scaffold `spikes/g6-probe/Cargo.toml` and write failing unit tests**
  Include tests:
  - `test_select_control_path_rejects_mi03_and_picks_mi04` (given `MI_03` consumer control + `MI_04` vendor-defined, picks `MI_04`; given only `MI_03`, returns `Err(TransportError::ControlInterfaceNotFound)`).
  - `test_encode_clamps_and_rejects_out_of_range` (`-12.5` and `12.5` dB return `Err`; `101%` returns `Err`; `0.0` dB and `50%` encode cleanly).
  - `test_output_and_direct_packets_are_65_bytes_with_report_id_zero` (every frame starts with `0x00` and has length `65`).

- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test --manifest-path spikes/g6-probe/Cargo.toml`
  Expected: FAIL (missing implementations / unresolved items).

- [ ] **Step 3: Implement `protocol.rs` and `hid_transport.rs`**
  Implement 65-byte `DATA`/`COMMIT` packet builders using the open-source `041E:3256` `MI_04` command layout (`rusty-g6` / `soundblaster-x-g6-cli` / `linuxblaster_control`). Keep every command tagged clearly as `verified = false` in comments until confirmed live in Tasks 2–3.

- [ ] **Step 4: Run tests to verify pass**
  Run: `cargo test --manifest-path spikes/g6-probe/Cargo.toml`
  Expected: PASS (all unit tests green).

- [ ] **Step 5: Commit**
  ```bash
  git add spikes/g6-probe/Cargo.toml spikes/g6-probe/src/protocol.rs spikes/g6-probe/src/hid_transport.rs
  git commit -m "feat(m0): add G6 HID packet codec and MI_04 selector"
  ```

### Task 2: Live HID Basic Control & Input Listener (`PER-170` part 2)

**Files:**
- Create: `spikes/g6-probe/src/main.rs`
- Modify: `spikes/g6-probe/src/protocol.rs` (add `parse_input_report`)

**Interfaces:**
- Consumes: `protocol::*`, `hid_transport::*` from Task 1.
- Produces:
  - `pub enum InputEvent { VolumeDeltaOrLevel(u8), DirectModeToggled(bool), ScoutModeToggled(bool), Unknown(Vec<u8>) }`
  - `pub fn parse_input_report(raw: &[u8]) -> InputEvent`
  - CLI subcommands: `info`, `listen --seconds <u64>`, `set-output <hp|speakers>`, `set-direct <on|off>`, `set-dac-filter <fast-min|slow-min|fast-lin|slow-lin>`, `set-spdif <off|direct|stereo-mix>`

- [ ] **Step 1: Write failing test `test_parse_input_report_handles_short_and_unknown_frames`**
  Assert empty slice, 1-byte slice, and unrecognized opcodes return `InputEvent::Unknown` without panicking.

- [ ] **Step 2: Run test to verify failure**
  Run: `cargo test --manifest-path spikes/g6-probe/Cargo.toml parse_input_report`
  Expected: FAIL (`parse_input_report` not defined).

- [ ] **Step 3: Implement `parse_input_report` and `clap` CLI in `main.rs`**
  In `listen --seconds N`, call `read_report(200)` in a bounded loop; treat `Ok(None)` (timeout) quietly without busy-spinning and print hex + parsed `InputEvent`.

- [ ] **Step 4: Run unit tests and live probe against connected G6**
  Run:
  - `cargo test --manifest-path spikes/g6-probe/Cargo.toml`
  - `cargo run --manifest-path spikes/g6-probe/Cargo.toml -- info`
  - Live test `set-output`, `set-direct`, `set-dac-filter`, `set-spdif`, and `listen --seconds 10` (turning physical knob / pressing Direct/Scout buttons).
  Expected: `info` detects `041E:3256` `MI_04` cleanly; observed hardware reactions recorded for the matrix.

- [ ] **Step 5: Commit**
  ```bash
  git add spikes/g6-probe/src/protocol.rs spikes/g6-probe/src/main.rs
  git commit -m "feat(m0): add live HID basic control CLI and input listener"
  ```

### Task 3: Live HID DSP, Periphery & Simultaneous `SBX + EQ` Probe (`PER-171`)

**Files:**
- Create: `spikes/g6-probe/src/dsp_probe.rs`
- Modify: `spikes/g6-probe/src/main.rs` (wire subcommands)

**Interfaces:**
- Consumes: `protocol::*`, `hid_transport::G6HidDevice`.
- Produces:
  - `#[derive(Serialize)] pub struct CapabilityEntry { pub feature: String, pub status: String, pub notes: String }` (`status`: `"supported" | "firmware-exclusive" | "unsupported"`)
  - `pub fn probe_sbx_and_eq(dev: &dyn G6HidDevice, restore: bool) -> Result<Vec<CapabilityEntry>, TransportError>`
  - CLI subcommands: `test-sbx-eq [--restore]`, `set-scout <on|off>`, `set-decoder <normal|full|night>`, `set-lighting <off|static|pulsate|cycle> [--rgb RRGGBB]`, `set-voice --noise-reduction <on|off> --smart-vol <on|off> --aec <on|off> --mic-boost <on|off>`

- [ ] **Step 1: Write failing unit test `test_probe_sbx_and_eq_sends_both_and_restores`**
  Use a mock `G6HidDevice` recording all written 65-byte frames; assert both SBX and EQ packets are transmitted without issuing an opposing disable frame, and `restore = true` appends baseline restore frames.

- [ ] **Step 2: Run test to verify failure**
  Run: `cargo test --manifest-path spikes/g6-probe/Cargo.toml test_probe_sbx_and_eq`
  Expected: FAIL (`probe_sbx_and_eq` not defined).

- [ ] **Step 3: Implement `dsp_probe.rs` and wire subcommands in `main.rs`**
  Build commands for SBX (Master, Surround, Crystalizer, Bass, Smart Vol, Dialog+), 10-band EQ + Preamp, Scout Mode, Dolby Decoder, X-logo RGB lighting, and CrystalVoice flags.

- [ ] **Step 4: Run unit tests and live DSP probe against connected G6**
  Run:
  - `cargo test --manifest-path spikes/g6-probe/Cargo.toml`
  - `cargo run --manifest-path spikes/g6-probe/Cargo.toml -- test-sbx-eq --restore`
  - Live-check `set-scout`, `set-decoder`, `set-lighting`, `set-voice`.
  Expected: PASS on unit tests; clear empirical verdict on whether G6 firmware keeps SBX + 10-band EQ active simultaneously.

- [ ] **Step 5: Commit**
  ```bash
  git add spikes/g6-probe/src/dsp_probe.rs spikes/g6-probe/src/main.rs
  git commit -m "feat(m0): add DSP and periphery HID probe"
  ```

### Task 4: Windows Core Audio Probe & Verified Matrix Report (`PER-172`)

**Files:**
- Create: `spikes/g6-probe/src/win_audio.rs`
- Modify: `spikes/g6-probe/src/main.rs` (add `audio-probe` subcommand)
- Create: `docs/superpowers/specs/g6-protocol-matrix.md`

**Interfaces:**
- Consumes: Windows COM/WASAPI/MMDevice/`IPolicyConfig` via `windows` crate.
- Produces:
  - `pub struct AudioEndpointCandidate { pub id: String, pub friendly_name: String }`
  - `pub fn match_g6_endpoint(candidates: &[AudioEndpointCandidate]) -> Option<&AudioEndpointCandidate>`
  - `pub enum PolicyErrorKind { AccessDeniedRequiresElevation, UnsupportedFormat, Other(i32) }`
  - `pub fn classify_policy_error(hresult: i32) -> PolicyErrorKind`
  - CLI subcommand: `audio-probe [--test-tone]`

- [ ] **Step 1: Write failing unit tests for locale-independent endpoint matching and `E_ACCESSDENIED` classification**
  - `test_match_g6_endpoint_by_hw_id_or_name_locale_independent` (matches `"Динамики (Sound BlasterX G6)"`, `"Speakers (Sound BlasterX G6)"`, and `VID_041E&PID_3256` endpoint ID; ignores Razer/Realtek endpoints).
  - `test_classify_policy_error_marks_elevation_required` (`0x80070005u32 as i32` maps to `PolicyErrorKind::AccessDeniedRequiresElevation`).

- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test --manifest-path spikes/g6-probe/Cargo.toml win_audio`
  Expected: FAIL (`win_audio` module not defined).

- [ ] **Step 3: Implement `win_audio.rs` and wire `audio-probe`**
  Use `IMMDeviceEnumerator` to locate G6, `IAudioEndpointVolume` to read/test volume/mute/L-R channel balance, `IPolicyConfig` to test shared-mode format (`32-bit/384 kHz`, `24-bit/96 kHz`, `24-bit/48 kHz`) and speaker layout (`2.0`/`5.1`/`7.1`) with explicit `classify_policy_error`, and optional short low-volume WASAPI L/R sine ping (`--test-tone`).

- [ ] **Step 4: Run tests, live `audio-probe`, and write `docs/superpowers/specs/g6-protocol-matrix.md`**
  Run:
  - `cargo test --manifest-path spikes/g6-probe/Cargo.toml`
  - `cargo run --manifest-path spikes/g6-probe/Cargo.toml -- audio-probe`
  Record every verified HID command, firmware exclusion, Core Audio behavior, and privilege requirement in `docs/superpowers/specs/g6-protocol-matrix.md` and sync `Решения и сверка` in Notion.

- [ ] **Step 5: Commit**
  ```bash
  git add spikes/g6-probe/src/win_audio.rs spikes/g6-probe/src/main.rs docs/superpowers/specs/g6-protocol-matrix.md
  git commit -m "feat(m0): add Windows Core Audio probe and verified protocol matrix"
  ```
