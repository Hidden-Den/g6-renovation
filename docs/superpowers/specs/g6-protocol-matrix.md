# G6 Protocol & Capability Matrix (Verified M0)

> **Verified:** 2026-12-26 on live hardware  
> **Device:** Creative Sound BlasterX G6 (`USB VID 0x041E`, `PID 0x3256`, S/N `2E006F435BX`)  
> **Firmware:** `2.1.250903.1324`  
> **Host OS:** Windows 11 (x64, Russian locale)  
> **Privilege Level:** Strictly unelevated (no UAC, no Creative DLLs)  
> **Tool:** `spikes/g6-probe` (`g6-probe.exe`)  
> **SB Command coexistence:** `Creative.SBCommand.exe` was not running during the final M0 probe runs (it was observed running earlier with PID 11684 before the live run). Coexistence warning banner remains required in M1.

## 1. HID Interfaces (`041E:3256`)

| Interface | Usage Page | Role | Handling |
| :--- | :--- | :--- | :--- |
| `MI_03` | `0x000C` (Consumer Control) | Volume wheel / media HID | **Rejected** by `select_g6_control_path` |
| `MI_04` | `0xFF00` (Vendor-defined) | G6 control protocol (`0x5A`, 65-byte reports) | **Opened** exclusively for control & queries |

All output reports are strictly **65 bytes**: `[0x00 (Report ID), 0x5A, family, payload..., 0x00...]`. Input reports strip an optional leading `0x00`.

## 2. Verified `MI_04` HID Capability Matrix

| Feature | Status | TX Frame (hex, zero-padded to 65 B) | Observed RX Reply | Notes |
| :--- | :--- | :--- | :--- | :--- |
| Firmware query (`0x07`) | `supported` | `00 5a 07 01 02` | `5a 07 10 "2.1.250903.1324"` | ASCII firmware version |
| Output read (`0x2c`) | `supported` | `00 5a 2c 01 01` | `5a 2c 05 01 [02\|04]` | `0x02` = Speakers, `0x04` = Headphones |
| Output switch (`0x2c`) | `supported` | `00 5a 2c 05 00 [02\|04]` | `5a 2c 05 01 [02\|04]` | Pushes 8-block `0x11` DSP profile on switch |
| Device flags read (`0x39`) | `supported` | `00 5a 39 01 01` | `5a 39 05 01 [u32 LE]` | Bit 5 = DirectMode, bit 13 (`0x2000`) = SpdifOutDirect |
| Direct Mode (`0x39:05`) | `supported` | `00 5a 39 03 00 05 [00\|01]` | Re-enumerates USB; read back `0x2020` / `0x2000` | Recovers on attempt 1 (~600 ms) |
| S/PDIF Out Direct (`0x39:0d`) | `supported` | `00 5a 39 03 00 0d [00\|01]` | Re-enumerates USB; read back `0x0000` / `0x2000` | Speakers output only |
| S/PDIF Out StereoMix | `unsupported` | *(none)* | — | No known `MI_04` HID opcode in OSS references |
| DAC filter read (`0x6c`) | `supported` | `00 5a 6c 01 01` | `5a 6c 03 01 [01..05]` | Matches Cirrus Logic CS43131 |
| DAC filters (`0x6c`) | `supported` | `00 5a 6c 03 00 [01..05] 00` | `Ack` + `5a 6c 03 01 [01..05]` | All 5 verified: `01` FastMin, `02` SlowMin, `03` NOS, `04` FastLin, `05` SlowLin |
| Global mode read (`0x26`) | `supported` | `00 5a 26 03 08 ff ff` | `5a 26 0b 08 ff ff [mask]` | Bit 0 = SBX, bit 1 = Scout, bit 2 = Voice Clarity |
| SBX master + Crystalizer (`0x26:01`, `0x96:07/08`) | `supported` | `00 5a 26 05 07 01 00 01`; `00 5a 12 07 01 96 07/08 [f32]` | Read back `master=true`, `cryst_on=1.0`, `lvl=0.5` | IEEE-754 LE `f32` |
| 10-band EQ (`0x96:09..14`) | `supported` | `00 5a 12 07 01 96 [09..14] [f32]` | Read back `eq_on=1.0`, `band0=2.0 dB` | Range `-12.0..=12.0` dB |
| **SBX + 10-band EQ simultaneous** | **`supported`** | Both enabled without disabling either | `sbx_active=true`, `eq_active=true` | **No firmware exclusion!** Both run together on fw `2.1.250903.1324` |
| **Scout Mode (`0x26:02`)** | **`firmware-exclusive`** | `00 5a 26 05 07 02 00 [00\|01]` | On: `0x26` mask `0x02`, pushes `96:09=0`, `96:00=0`; Off: restores all | Firmware suspends EQ/Surround while Scout is active and restores them on disable |
| Dolby Decoder (`0x97:02`) | `supported` | `00 5a 12 07 01 97 02 [f32]` | `Ack` + `5a 11 08 01 00 97 02 [f32]` | `1.0` Full, `2.0` Normal, `3.0` Night |
| Lighting On/Off (`0x3a:06`) | `supported` | `00 5a 3a 02 06 [00\|01]` | `Ack`; read `5a 3a 02 07 [00\|01]` | Confirmed live |
| Lighting Static RGB (`0x3a:0a`) | `supported` | `02 06 01` → `06 04 00 03 01 00 01` → `09 0a 00 03 01 01 ff [B] [G] [R]` | Read `5a 3a 09 0b 01 00 01 01 ff [B] [G] [R]` | Wire order is **ABGR** (`#00FF88` verified) |
| Lighting Pulsate / Cycle | `unsupported` | *(none)* | — | Uncaptured / host-driven in SB Command |
| CrystalVoice NR (`0x95:04`) | `supported` | `00 5a 12 07 01 95 04 [f32]` | `Ack` + `5a 11 08 01 00 95 04 [f32]` | Also sets `0x26` bit 2 (`VoiceClarity=true`) |
| CrystalVoice SmartVol (`0x95:2c`) | `supported` | `00 5a 12 07 01 95 2c [f32]` | `Ack` + `5a 11 08 01 00 95 2c [f32]` | Verified on/off |
| CrystalVoice AEC (`0x95:00`) | `supported` | `00 5a 12 07 01 95 00 [f32]` | `Ack` + `5a 11 08 01 00 95 00 [f32]` | Verified on/off |
| Mic Boost (`0x3c`) | `supported` | `00 5a 3c 04 00 00 02 [dB]` | `Ack` + `5a 3c 04 01 00 02 [dB]` | Steps: `0`, `10`, `20`, `30` dB |
| Input listener (`MI_04`) | `supported` | `read_timeout(200)` | 0 reports in 2s idle | Bounded loop, zero CPU spin/panic |

## 3. Windows Core Audio / `IPolicyConfig` Matrix (Unelevated)

| Capability | Status | Live Result | Notes |
| :--- | :--- | :--- | :--- |
| Locale-independent G6 render lookup | `supported` | Matched `Динамики (Sound BlasterX G6)` | ID `{0.0.0.00000000}.{736cf0c1-da78-4fe2-bc1d-3a47944d17f8}` |
| Capture endpoints enumeration | `supported` | Only `Microphone (Razer Seiren V2 Pro)` active | G6 mic/line-in/S/PDIF-in/What U Hear inactive/disabled |
| `IAudioEndpointVolume` (volume/mute/L-R) | `supported` | `master=0.26`, `muted=false`, `channels=2` (`[0.26, 0.26]`) | Exact per-channel scalar access |
| `IPolicyConfig::GetDeviceFormat` | `supported` | `2ch / 48000 Hz / 24-bit / mask=0x3 / 0xFFFE` | Saved raw `WAVEFORMATEXTENSIBLE` bytes |
| `SetDeviceFormat` `32-bit · 384 kHz` (2.0) | `supported` | `ok: true`, `requires_elevation: false` | No UAC required |
| `SetDeviceFormat` `24-bit · 96 kHz` (2.0) | `supported` | `ok: true`, `requires_elevation: false` | No UAC required |
| `SetDeviceFormat` `24-bit · 48 kHz` (2.0) | `supported` | `ok: true`, `requires_elevation: false` | No UAC required |
| `SetDeviceFormat` `24-bit · 48 kHz` (5.1, `0x3F`) | `supported` | `ok: true`, `requires_elevation: false` | No UAC required |
| `SetDeviceFormat` `24-bit · 48 kHz` (7.1, `0x63F`) | `supported` | `ok: true`, `requires_elevation: false` | No UAC required |
| Original format restore | `supported` | `original_format_restored: true` | Restored cleanly on exit |

## 4. Architectural Implications for M1–M3

1. **No UAC helper needed in M1:** All `IPolicyConfig::SetDeviceFormat` transitions (`32/384`, `24/96`, `24/48`, `2.0`, `5.1`, `7.1`) succeeded strictly unelevated on this Windows 11 system. Keep `E_ACCESSDENIED` classification as a graceful fallback banner just in case another system's policy differs.
2. **USB re-enumeration handling in `g6-hid` (M1):** Writing `0x39` flags (`Direct Mode`, `S/PDIF Out Direct`) causes a brief (~600 ms) USB reconnect. The HID worker thread must treat a post-write disconnect as expected, poll-reopen `MI_04`, and confirm via `5a 39 01 01`.
3. **Independent `SBX + 10-band EQ` confirmed (M2):** Both remain active simultaneously on firmware `2.1.250903.1324` — no Creative DLL or software workaround needed for v1.
4. **Scout Mode UI state (M2):** Firmware temporarily overrides EQ/Surround when `Scout Mode` is on and restores them on disable; UI should display a subtle status badge rather than overwriting user DSP sliders.
5. **Output switch pushes DSP profile (M1/M2):** Switching between Headphones and Speakers triggers unsolicited `5a 11` multi-block reports; the `g6-hid` listener should parse and apply them to cached state so per-output settings stay truthful.
6. **Lighting modes (M3):** Ship Off + Static RGB (using `ABGR` byte order). Defer Pulsate/Cycle until either captured or implemented as an optional low-CPU timer.
7. **S/PDIF Out StereoMix (M1):** No `MI_04` HID opcode exists; M1 UI exposes `Выкл` / `Direct` (`0x39:0d`) and clearly marks `Stereo Mix` as unsupported via HID.
