//! Dedicated G6 MI_04 HID worker with bidirectional listener and USB re-enumeration recovery.

use crate::protocol::{
    all_playback_dsp_read_ids, all_recording_dsp_read_ids, build_dac_filter_packets,
    build_dac_filter_read, build_decoder_mode_packets, build_decoder_mode_read,
    build_device_flags_read, build_direct_mode_packet, build_dsp_read, build_dsp_write,
    build_firmware_read, build_global_mode_packets, build_global_mode_read,
    build_lighting_color_packets, build_lighting_enabled_packets, build_lighting_reads,
    build_mic_boost_packets, build_mic_boost_read, build_output_packets, build_output_read,
    build_spdif_direct_packet, clamp_bass_xover, clamp_eq_gain_db, decode_device_flags,
    level_from_wire, parse_input_events, DacFilter, DecoderMode, DspSnapshot, EqState,
    InputEvent, LightingMode, LightingState, MicSwitch, OutputTarget, RgbColor, SbxEffect,
    SbxState, SmartVolumeMode, SpdifOutMode, VoiceState, BASS_XOVER_ID, DECODER_MODE_ID,
    DSP_FAMILY_DECODER, DSP_FAMILY_PLAYBACK, DSP_FAMILY_RECORDING, EQ_BAND_COUNT, EQ_FIRST_BAND_ID,
    EQ_LAST_BAND_ID, EQ_PREAMP_ID, EQ_TOGGLE_ID, G6_CONTROL_INTERFACE, G6_PID, G6_VID,
    GLOBAL_MODE_SBX, GLOBAL_MODE_SCOUT, HID_REPORT_LEN, MIC_AEC_ID, MIC_NR_LEVEL_ID,
    MIC_NR_TOGGLE_ID, MIC_SMART_VOL_ID, SMART_VOL_MODE_ID,
};
use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidCandidate {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: i32,
    pub usage_page: u16,
    pub path: String,
}

#[derive(Debug, Error, Clone)]
pub enum HidError {
    #[error("G6 control interface MI_04 not found")]
    ControlInterfaceNotFound,
    #[error("HID transport error: {0}")]
    Transport(String),
    #[error("S/PDIF Stereo Mix is not supported over MI_04 HID")]
    UnsupportedSpdifStereoMix,
    #[error("Lighting Pulsate and Cycle modes are not supported natively over MI_04 HID")]
    UnsupportedLightingMode,
    #[error("G6 worker thread stopped")]
    WorkerClosed,
    #[error("Timed out waiting for G6 HID reply")]
    ResponseTimeout,
    #[error("G6 did not reconnect after USB re-enumeration")]
    ReenumerationTimeout,
    #[error("Invalid DSP parameter: {0}")]
    InvalidParameter(String),
}

/// Strictly select the G6 vendor-defined control interface (`VID 0x041E`, `PID 0x3256`, `MI_04`).
/// Rejects `MI_03` consumer control (`UsagePage 0x000C`) and unrelated devices.
pub fn select_g6_control_path(candidates: &[HidCandidate]) -> Result<String, HidError> {
    candidates
        .iter()
        .find(|c| {
            c.vendor_id == G6_VID
                && c.product_id == G6_PID
                && c.interface_number == G6_CONTROL_INTERFACE
                && c.usage_page >= 0xFF00
        })
        .map(|c| c.path.clone())
        .ok_or(HidError::ControlInterfaceNotFound)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HidConnectionState {
    Connected,
    Reconnecting,
    #[default]
    Disconnected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HidSnapshot {
    pub connection: HidConnectionState,
    pub firmware: Option<String>,
    pub serial: Option<String>,
    pub output: OutputTarget,
    pub direct_mode: bool,
    pub spdif_mode: SpdifOutMode,
    pub dac_filter: DacFilter,
    pub sbx_active: bool,
    pub scout_active: bool,
    pub dsp: DspSnapshot,
    pub decoder_mode: DecoderMode,
    pub lighting: LightingState,
    pub voice: VoiceState,
}

pub trait G6HidDevice: Send {
    fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), HidError>;
    fn read_report(&self, timeout_ms: i32) -> Result<Option<Vec<u8>>, HidError>;
    fn serial_string(&self) -> Option<String> {
        None
    }
}

pub trait HidOpener: Send {
    fn open(&mut self) -> Result<Box<dyn G6HidDevice>, HidError>;
}

pub struct HidApiDevice {
    device: HidDevice,
}

impl G6HidDevice for HidApiDevice {
    fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), HidError> {
        self.device
            .write(data)
            .map_err(|e| HidError::Transport(e.to_string()))?;
        Ok(())
    }

    fn read_report(&self, timeout_ms: i32) -> Result<Option<Vec<u8>>, HidError> {
        let mut buf = [0u8; HID_REPORT_LEN];
        let n = self
            .device
            .read_timeout(&mut buf, timeout_ms)
            .map_err(|e| HidError::Transport(e.to_string()))?;
        if n == 0 {
            return Ok(None);
        }
        Ok(Some(buf[..n].to_vec()))
    }

    fn serial_string(&self) -> Option<String> {
        self.device.get_serial_number_string().ok().flatten()
    }
}

pub struct RealHidOpener;

impl HidOpener for RealHidOpener {
    fn open(&mut self) -> Result<Box<dyn G6HidDevice>, HidError> {
        let api = HidApi::new().map_err(|e| HidError::Transport(e.to_string()))?;
        let candidates: Vec<HidCandidate> = api
            .device_list()
            .filter(|info| info.vendor_id() == G6_VID && info.product_id() == G6_PID)
            .map(|info| HidCandidate {
                vendor_id: info.vendor_id(),
                product_id: info.product_id(),
                interface_number: info.interface_number(),
                usage_page: info.usage_page(),
                path: info.path().to_string_lossy().into_owned(),
            })
            .collect();
        let path = select_g6_control_path(&candidates)?;
        let c_path = CString::new(path.as_str()).map_err(|e| HidError::Transport(e.to_string()))?;
        let device = api
            .open_path(&c_path)
            .map_err(|e| HidError::Transport(e.to_string()))?;
        Ok(Box::new(HidApiDevice { device }))
    }
}

fn apply_dsp_value(snapshot: &mut HidSnapshot, family: u8, id: u8, val: f32) -> bool {
    if !val.is_finite() {
        return false;
    }

    if family == DSP_FAMILY_DECODER {
        if id == DECODER_MODE_ID {
            if let Some(mode) = DecoderMode::from_wire(val) {
                if snapshot.decoder_mode != mode {
                    snapshot.decoder_mode = mode;
                    return true;
                }
            }
        }
        return false;
    }

    if family == DSP_FAMILY_RECORDING {
        let voice = &mut snapshot.voice;
        match id {
            MIC_AEC_ID => {
                let next = val >= 0.5;
                if voice.aec_enabled != next {
                    voice.aec_enabled = next;
                    return true;
                }
            }
            MIC_NR_TOGGLE_ID => {
                let next = val >= 0.5;
                if voice.noise_reduction_enabled != next {
                    voice.noise_reduction_enabled = next;
                    return true;
                }
            }
            MIC_NR_LEVEL_ID => {
                let next = level_from_wire(val);
                if voice.noise_reduction_level != next {
                    voice.noise_reduction_level = next;
                    return true;
                }
            }
            MIC_SMART_VOL_ID => {
                let next = val >= 0.5;
                if voice.smart_volume_enabled != next {
                    voice.smart_volume_enabled = next;
                    return true;
                }
            }
            _ => {}
        }
        return false;
    }

    if family != DSP_FAMILY_PLAYBACK {
        return false;
    }

    // Scout Mode (0x26:02) is firmware-exclusive: G6 temporarily pushes EQ=0 and Surround=0
    // while Scout is active and restores them when Scout turns off. Never erase user values.
    if snapshot.scout_active
        && val < 0.5
        && (id == EQ_TOGGLE_ID || id == SbxEffect::Surround.toggle_id())
    {
        return false;
    }

    let sbx = &mut snapshot.dsp.sbx;
    let eq = &mut snapshot.dsp.eq;

    match id {
        0x00 => {
            let next = val >= 0.5;
            if sbx.surround_enabled != next {
                sbx.surround_enabled = next;
                return true;
            }
        }
        0x01 => {
            let next = level_from_wire(val);
            if sbx.surround_level != next {
                sbx.surround_level = next;
                return true;
            }
        }
        0x02 => {
            let next = val >= 0.5;
            if sbx.dialog_plus_enabled != next {
                sbx.dialog_plus_enabled = next;
                return true;
            }
        }
        0x03 => {
            let next = level_from_wire(val);
            if sbx.dialog_plus_level != next {
                sbx.dialog_plus_level = next;
                return true;
            }
        }
        0x04 => {
            let next = val >= 0.5;
            if sbx.smart_volume_enabled != next {
                sbx.smart_volume_enabled = next;
                return true;
            }
        }
        0x05 => {
            let next = level_from_wire(val);
            if sbx.smart_volume_level != next {
                sbx.smart_volume_level = next;
                return true;
            }
        }
        SMART_VOL_MODE_ID => {
            let next = SmartVolumeMode::from_wire(val);
            if sbx.smart_volume_mode != next {
                sbx.smart_volume_mode = next;
                return true;
            }
        }
        0x07 => {
            let next = val >= 0.5;
            if sbx.crystalizer_enabled != next {
                sbx.crystalizer_enabled = next;
                return true;
            }
        }
        0x08 => {
            let next = level_from_wire(val);
            if sbx.crystalizer_level != next {
                sbx.crystalizer_level = next;
                return true;
            }
        }
        EQ_TOGGLE_ID => {
            let next = val >= 0.5;
            if eq.enabled != next {
                eq.enabled = next;
                return true;
            }
        }
        EQ_PREAMP_ID => {
            let next = clamp_eq_gain_db(val);
            if (eq.preamp - next).abs() > 0.001 {
                eq.preamp = next;
                return true;
            }
        }
        id if (EQ_FIRST_BAND_ID..=EQ_LAST_BAND_ID).contains(&id) => {
            let idx = usize::from(id - EQ_FIRST_BAND_ID);
            let next = clamp_eq_gain_db(val);
            if (eq.bands[idx] - next).abs() > 0.001 {
                eq.bands[idx] = next;
                return true;
            }
        }
        BASS_XOVER_ID => {
            if val >= 0.0 {
                let next = clamp_bass_xover(val.round() as u16);
                if sbx.bass_xover != next {
                    sbx.bass_xover = next;
                    return true;
                }
            }
        }
        0x18 => {
            let next = val >= 0.5;
            if sbx.bass_enabled != next {
                sbx.bass_enabled = next;
                return true;
            }
        }
        0x19 => {
            let next = level_from_wire(val);
            if sbx.bass_level != next {
                sbx.bass_level = next;
                return true;
            }
        }
        _ => {}
    }
    false
}

pub fn apply_input_events(snapshot: &mut HidSnapshot, events: &[InputEvent]) -> bool {
    let mut changed = false;
    let batch_enables_scout = events
        .iter()
        .any(|ev| matches!(ev, InputEvent::ScoutModeToggled(true)));

    // Apply Scout status first so subsequent SBX/DSP events in the same frame respect firmware-exclusive state.
    for ev in events {
        if let InputEvent::ScoutModeToggled(v) = ev {
            if snapshot.scout_active != *v {
                snapshot.scout_active = *v;
                changed = true;
            }
        }
    }

    for ev in events {
        match ev {
            InputEvent::Firmware(fw) if snapshot.firmware.as_deref() != Some(fw.as_str()) => {
                snapshot.firmware = Some(fw.clone());
                changed = true;
            }
            InputEvent::OutputChanged(target) if snapshot.output != *target => {
                snapshot.output = *target;
                changed = true;
            }
            InputEvent::DeviceFlags(flags) => {
                let (direct, spdif_direct) = decode_device_flags(*flags);
                let spdif = if spdif_direct {
                    SpdifOutMode::Direct
                } else {
                    SpdifOutMode::Off
                };
                if snapshot.direct_mode != direct || snapshot.spdif_mode != spdif {
                    snapshot.direct_mode = direct;
                    snapshot.spdif_mode = spdif;
                    changed = true;
                }
            }
            InputEvent::DacFilterChanged(f) if snapshot.dac_filter != *f => {
                snapshot.dac_filter = *f;
                changed = true;
            }
            InputEvent::SbxModeToggled(v) => {
                // Firmware clears bit 0 in 0x26 when Scout Mode is active; keep user's SBX master state.
                if !(batch_enables_scout || snapshot.scout_active) && snapshot.sbx_active != *v {
                    snapshot.sbx_active = *v;
                    changed = true;
                }
            }
            InputEvent::VoiceClarityToggled(v) => {
                if snapshot.voice.voice_clarity_active != *v {
                    snapshot.voice.voice_clarity_active = *v;
                    changed = true;
                }
            }
            InputEvent::LightingEnabled(v) => {
                let next_mode = if *v {
                    LightingMode::Static
                } else {
                    LightingMode::Off
                };
                if snapshot.lighting.enabled != *v || snapshot.lighting.mode != next_mode {
                    snapshot.lighting.enabled = *v;
                    snapshot.lighting.mode = next_mode;
                    changed = true;
                }
            }
            InputEvent::LightingColor(color) => {
                if snapshot.lighting.color != *color {
                    snapshot.lighting.color = *color;
                    changed = true;
                }
            }
            InputEvent::MicBoostDb(db) => {
                if snapshot.voice.mic_boost_db != *db {
                    snapshot.voice.mic_boost_db = *db;
                    changed = true;
                }
            }
            InputEvent::DspValues(vals) => {
                for &(family, id, val) in vals {
                    if apply_dsp_value(snapshot, family, id, val) {
                        changed = true;
                    }
                }
            }
            _ => {}
        }
    }
    changed
}

fn send_and_wait<P>(
    dev: &dyn G6HidDevice,
    report: &[u8; HID_REPORT_LEN],
    snapshot: &mut HidSnapshot,
    timeout_ms: u64,
    expected: P,
    require_match: bool,
) -> Result<(), HidError>
where
    P: Fn(&InputEvent) -> bool,
{
    dev.write_report(report)?;
    let start = Instant::now();
    let mut matched = false;
    while start.elapsed() < Duration::from_millis(timeout_ms) {
        match dev.read_report(120)? {
            Some(buf) => {
                let evs = parse_input_events(&buf);
                apply_input_events(snapshot, &evs);
                if evs.iter().any(&expected) {
                    matched = true;
                    break;
                }
            }
            None => {
                if !require_match {
                    break;
                }
            }
        }
    }
    if require_match && !matched {
        return Err(HidError::ResponseTimeout);
    }
    Ok(())
}

fn send_dsp_write_for_family(
    dev: &dyn G6HidDevice,
    family: u8,
    id: u8,
    value: f32,
    snapshot: &mut HidSnapshot,
) -> Result<(), HidError> {
    let pkt = build_dsp_write(family, id, value);
    send_and_wait(
        dev,
        &pkt,
        snapshot,
        220,
        |ev| {
            matches!(ev, InputEvent::Ack)
                || matches!(
                    ev,
                    InputEvent::DspValues(vals)
                        if vals.iter().any(|&(f, p, _)| f == family && p == id)
                )
        },
        false,
    )
}

fn send_dsp_write(
    dev: &dyn G6HidDevice,
    id: u8,
    value: f32,
    snapshot: &mut HidSnapshot,
) -> Result<(), HidError> {
    send_dsp_write_for_family(dev, DSP_FAMILY_PLAYBACK, id, value, snapshot)
}

pub fn query_device_extras(dev: &dyn G6HidDevice, snapshot: &mut HidSnapshot) -> Result<(), HidError> {
    for id in all_recording_dsp_read_ids() {
        let pkt = build_dsp_read(DSP_FAMILY_RECORDING, id);
        send_and_wait(
            dev,
            &pkt,
            snapshot,
            180,
            |ev| {
                matches!(
                    ev,
                    InputEvent::DspValues(vals)
                        if vals.iter().any(|&(f, p, _)| f == DSP_FAMILY_RECORDING && p == id)
                )
            },
            false,
        )?;
    }
    send_and_wait(
        dev,
        &build_decoder_mode_read(),
        snapshot,
        200,
        |ev| {
            matches!(
                ev,
                InputEvent::DspValues(vals)
                    if vals.iter().any(|&(f, p, _)| f == DSP_FAMILY_DECODER && p == DECODER_MODE_ID)
            )
        },
        false,
    )?;
    send_and_wait(
        dev,
        &build_mic_boost_read(),
        snapshot,
        200,
        |ev| matches!(ev, InputEvent::MicBoostDb(_)),
        false,
    )?;
    for (i, pkt) in build_lighting_reads().into_iter().enumerate() {
        send_and_wait(
            dev,
            &pkt,
            snapshot,
            200,
            |ev| {
                if i == 0 {
                    matches!(ev, InputEvent::LightingEnabled(_))
                } else {
                    matches!(ev, InputEvent::LightingColor(_))
                }
            },
            false,
        )?;
    }
    Ok(())
}

pub fn query_dsp_state(dev: &dyn G6HidDevice, snapshot: &mut HidSnapshot) -> Result<(), HidError> {
    for id in all_playback_dsp_read_ids() {
        let pkt = build_dsp_read(DSP_FAMILY_PLAYBACK, id);
        send_and_wait(
            dev,
            &pkt,
            snapshot,
            180,
            |ev| matches!(ev, InputEvent::DspValues(vals) if vals.iter().any(|&(f, p, _)| f == DSP_FAMILY_PLAYBACK && p == id)),
            false,
        )?;
    }
    Ok(())
}

fn drain_pending_reports(dev: &dyn G6HidDevice, snapshot: &mut HidSnapshot, max_reports: usize) {
    for _ in 0..max_reports {
        match dev.read_report(35) {
            Ok(Some(buf)) => {
                let evs = parse_input_events(&buf);
                apply_input_events(snapshot, &evs);
            }
            _ => break,
        }
    }
}

pub fn query_baseline(dev: &dyn G6HidDevice, snapshot: &mut HidSnapshot) -> Result<(), HidError> {
    snapshot.serial = dev.serial_string();
    send_and_wait(
        dev,
        &build_firmware_read(),
        snapshot,
        500,
        |ev| matches!(ev, InputEvent::Firmware(_)),
        false,
    )?;
    send_and_wait(
        dev,
        &build_output_read(),
        snapshot,
        500,
        |ev| matches!(ev, InputEvent::OutputChanged(_)),
        true,
    )?;
    send_and_wait(
        dev,
        &build_device_flags_read(),
        snapshot,
        500,
        |ev| matches!(ev, InputEvent::DeviceFlags(_)),
        true,
    )?;
    send_and_wait(
        dev,
        &build_dac_filter_read(),
        snapshot,
        500,
        |ev| matches!(ev, InputEvent::DacFilterChanged(_)),
        false,
    )?;
    send_and_wait(
        dev,
        &build_global_mode_read(),
        snapshot,
        500,
        |ev| matches!(ev, InputEvent::SbxModeToggled(_)),
        false,
    )?;
    let _ = query_dsp_state(dev, snapshot);
    let _ = query_device_extras(dev, snapshot);
    Ok(())
}

/// Write a `0x39` flag packet (`Direct Mode` or `S/PDIF Out Direct`), handle the expected ~600 ms
/// USB re-enumeration by dropping the handle and re-opening `MI_04`, and confirm via `5a 39 01 01`
/// that the hardware reflects the requested flag state.
pub fn write_flag_with_reenum<C>(
    opener: &mut dyn HidOpener,
    current_dev: &mut Option<Box<dyn G6HidDevice>>,
    pkt: &[u8; HID_REPORT_LEN],
    snapshot: &mut HidSnapshot,
    retry_delay: Duration,
    max_attempts: usize,
    confirm_flag: C,
) -> Result<(), HidError>
where
    C: Fn(&HidSnapshot) -> bool,
{
    let dev = current_dev
        .as_ref()
        .ok_or(HidError::ControlInterfaceNotFound)?;
    // Firmware disconnects USB right after accepting 0x39 flag writes; write/read errors here are expected.
    if dev.write_report(pkt).is_ok() {
        let _ = dev.read_report(200);
    }
    *current_dev = None;
    snapshot.connection = HidConnectionState::Reconnecting;

    for _ in 0..max_attempts {
        if !retry_delay.is_zero() {
            thread::sleep(retry_delay);
        }
        let Ok(reopened) = opener.open() else {
            continue;
        };
        let mut probe_snap = snapshot.clone();
        if send_and_wait(
            reopened.as_ref(),
            &build_device_flags_read(),
            &mut probe_snap,
            700,
            |ev| matches!(ev, InputEvent::DeviceFlags(_)),
            true,
        )
        .is_err()
        {
            continue;
        }
        if !confirm_flag(&probe_snap) {
            continue;
        }
        let _ = send_and_wait(
            reopened.as_ref(),
            &build_output_read(),
            &mut probe_snap,
            400,
            |ev| matches!(ev, InputEvent::OutputChanged(_)),
            false,
        );
        let _ = send_and_wait(
            reopened.as_ref(),
            &build_dac_filter_read(),
            &mut probe_snap,
            400,
            |ev| matches!(ev, InputEvent::DacFilterChanged(_)),
            false,
        );
        let _ = send_and_wait(
            reopened.as_ref(),
            &build_global_mode_read(),
            &mut probe_snap,
            400,
            |ev| matches!(ev, InputEvent::SbxModeToggled(_)),
            false,
        );
        let _ = query_dsp_state(reopened.as_ref(), &mut probe_snap);
        let _ = query_device_extras(reopened.as_ref(), &mut probe_snap);
        *snapshot = probe_snap;
        snapshot.connection = HidConnectionState::Connected;
        *current_dev = Some(reopened);
        return Ok(());
    }
    snapshot.connection = HidConnectionState::Disconnected;
    Err(HidError::ReenumerationTimeout)
}

#[derive(Debug)]
pub enum G6Command {
    GetSnapshot,
    Refresh,
    SetOutput(OutputTarget),
    SetDirectMode(bool),
    SetDacFilter(DacFilter),
    SetSpdifMode(SpdifOutMode),
    SetSbxMaster(bool),
    SetScoutMode(bool),
    SetSbxEffectEnabled(SbxEffect, bool),
    SetSbxEffectLevel(SbxEffect, u8),
    SetSmartVolumeMode(SmartVolumeMode),
    SetBassXover(u16),
    SetEqEnabled(bool),
    SetEqPreamp(f32),
    SetEqBand(usize, f32),
    ResetEqFlat,
    ApplyDspProfile {
        sbx_master: bool,
        scout_mode: bool,
        sbx: SbxState,
        eq: EqState,
    },
    SetVoiceSwitch(MicSwitch, bool),
    SetNoiseReductionLevel(u8),
    SetMicBoostDb(u8),
    SetDecoderMode(DecoderMode),
    SetLightingEnabled(bool),
    SetLightingColor(RgbColor),
    SetLightingMode(LightingMode),
}

struct WorkerRequest {
    cmd: G6Command,
    reply: Sender<Result<HidSnapshot, HidError>>,
}

#[derive(Clone)]
pub struct G6WorkerHandle {
    tx: Sender<WorkerRequest>,
}

impl G6WorkerHandle {
    /// Spawn the blocking HID worker thread. `on_change(snapshot, is_unsolicited)` is called on
    /// every state change, with `is_unsolicited = true` only for spontaneous incoming HID reports.
    pub fn spawn<F>(on_change: F) -> Self
    where
        F: Fn(HidSnapshot, bool) + Send + 'static,
    {
        Self::spawn_with_opener(Box::new(RealHidOpener), on_change)
    }

    pub fn spawn_with_opener<F>(opener: Box<dyn HidOpener>, on_change: F) -> Self
    where
        F: Fn(HidSnapshot, bool) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<WorkerRequest>();
        let _ = thread::Builder::new()
            .name("g6-hid-worker".to_string())
            .spawn(move || run_worker(opener, rx, on_change));
        Self { tx }
    }

    pub fn send(&self, cmd: G6Command) -> Result<HidSnapshot, HidError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(WorkerRequest {
                cmd,
                reply: reply_tx,
            })
            .map_err(|_| HidError::WorkerClosed)?;
        reply_rx.recv().map_err(|_| HidError::WorkerClosed)?
    }
}

fn try_connect(opener: &mut dyn HidOpener, snapshot: &mut HidSnapshot) -> Option<Box<dyn G6HidDevice>> {
    match opener.open() {
        Ok(dev) => {
            if query_baseline(dev.as_ref(), snapshot).is_ok() {
                snapshot.connection = HidConnectionState::Connected;
                return Some(dev);
            }
            snapshot.connection = HidConnectionState::Disconnected;
            None
        }
        Err(_) => {
            snapshot.connection = HidConnectionState::Disconnected;
            None
        }
    }
}

fn run_worker<F>(mut opener: Box<dyn HidOpener>, rx: Receiver<WorkerRequest>, on_change: F)
where
    F: Fn(HidSnapshot, bool) + Send + 'static,
{
    let mut snapshot = HidSnapshot::default();
    let mut dev = try_connect(opener.as_mut(), &mut snapshot);
    on_change(snapshot.clone(), false);
    let mut last_reconnect_attempt = Instant::now();

    loop {
        if let Ok(req) = rx.try_recv() {
            let res = handle_command(
                opener.as_mut(),
                &mut dev,
                &mut snapshot,
                req.cmd,
                &on_change,
            );
            let _ = req.reply.send(res);
            continue;
        }

        if let Some(active) = dev.as_ref() {
            match active.read_report(100) {
                Ok(Some(buf)) => {
                    let evs = parse_input_events(&buf);
                    if apply_input_events(&mut snapshot, &evs) {
                        on_change(snapshot.clone(), true);
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    dev = None;
                    snapshot.connection = HidConnectionState::Disconnected;
                    last_reconnect_attempt = Instant::now();
                    on_change(snapshot.clone(), false);
                }
            }
        } else {
            if last_reconnect_attempt.elapsed() >= Duration::from_secs(2) {
                last_reconnect_attempt = Instant::now();
                dev = try_connect(opener.as_mut(), &mut snapshot);
                if dev.is_some() {
                    on_change(snapshot.clone(), false);
                }
            }
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(req) => {
                    let res = handle_command(
                        opener.as_mut(),
                        &mut dev,
                        &mut snapshot,
                        req.cmd,
                        &on_change,
                    );
                    let _ = req.reply.send(res);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

fn handle_command<F>(
    opener: &mut dyn HidOpener,
    dev: &mut Option<Box<dyn G6HidDevice>>,
    snapshot: &mut HidSnapshot,
    cmd: G6Command,
    on_change: &F,
) -> Result<HidSnapshot, HidError>
where
    F: Fn(HidSnapshot, bool),
{
    match cmd {
        G6Command::GetSnapshot => Ok(snapshot.clone()),
        G6Command::Refresh => {
            if dev.is_none() {
                *dev = try_connect(opener, snapshot);
            } else if let Some(active) = dev.as_ref() {
                if query_baseline(active.as_ref(), snapshot).is_err() {
                    *dev = None;
                    snapshot.connection = HidConnectionState::Disconnected;
                }
            }
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetOutput(target) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let pkts = build_output_packets(target);
            active.write_report(&pkts[0])?;
            send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                900,
                |ev| matches!(ev, InputEvent::OutputChanged(out) if *out == target),
                true,
            )?;
            // G6 pushes multi-block 5a 11 DSP profile when switching outputs; drain & sync.
            drain_pending_reports(active.as_ref(), snapshot, 16);
            let _ = send_and_wait(
                active.as_ref(),
                &build_global_mode_read(),
                snapshot,
                300,
                |ev| matches!(ev, InputEvent::SbxModeToggled(_)),
                false,
            );
            let _ = query_dsp_state(active.as_ref(), snapshot);
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetDirectMode(enabled) => {
            if dev.is_none() {
                return Err(HidError::ControlInterfaceNotFound);
            }
            if snapshot.direct_mode == enabled {
                return Ok(snapshot.clone());
            }
            snapshot.connection = HidConnectionState::Reconnecting;
            on_change(snapshot.clone(), false);
            let pkt = build_direct_mode_packet(enabled);
            let res = write_flag_with_reenum(
                opener,
                dev,
                &pkt,
                snapshot,
                Duration::from_millis(600),
                10,
                |snap| snap.direct_mode == enabled,
            );
            on_change(snapshot.clone(), false);
            res.map(|()| snapshot.clone())
        }
        G6Command::SetDacFilter(filter) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            if snapshot.dac_filter == filter {
                return Ok(snapshot.clone());
            }
            let pkts = build_dac_filter_packets(filter);
            active.write_report(&pkts[0])?;
            send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                700,
                |ev| matches!(ev, InputEvent::DacFilterChanged(f) if *f == filter),
                true,
            )?;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetSpdifMode(mode) => {
            if mode == SpdifOutMode::StereoMix {
                return Err(HidError::UnsupportedSpdifStereoMix);
            }
            if dev.is_none() {
                return Err(HidError::ControlInterfaceNotFound);
            }
            if snapshot.spdif_mode == mode {
                return Ok(snapshot.clone());
            }
            snapshot.connection = HidConnectionState::Reconnecting;
            on_change(snapshot.clone(), false);
            let pkt = build_spdif_direct_packet(mode == SpdifOutMode::Direct);
            let res = write_flag_with_reenum(
                opener,
                dev,
                &pkt,
                snapshot,
                Duration::from_millis(600),
                10,
                |snap| snap.spdif_mode == mode,
            );
            on_change(snapshot.clone(), false);
            res.map(|()| snapshot.clone())
        }
        G6Command::SetSbxMaster(enabled) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            if enabled && snapshot.scout_active {
                let off_pkts = build_global_mode_packets(GLOBAL_MODE_SCOUT, false);
                active.write_report(&off_pkts[0])?;
                snapshot.scout_active = false;
                drain_pending_reports(active.as_ref(), snapshot, 4);
            }
            let pkts = build_global_mode_packets(GLOBAL_MODE_SBX, enabled);
            active.write_report(&pkts[0])?;
            let _ = send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                400,
                |ev| matches!(ev, InputEvent::SbxModeToggled(_)),
                false,
            );
            snapshot.sbx_active = enabled;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetScoutMode(enabled) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let pkts = build_global_mode_packets(GLOBAL_MODE_SCOUT, enabled);
            active.write_report(&pkts[0])?;
            snapshot.scout_active = enabled;
            let _ = send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                400,
                |ev| matches!(ev, InputEvent::ScoutModeToggled(_)),
                false,
            );
            drain_pending_reports(active.as_ref(), snapshot, 8);
            if !enabled {
                // Firmware restores EQ/Surround when Scout turns off; refresh DSP truth.
                let _ = query_dsp_state(active.as_ref(), snapshot);
            }
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetSbxEffectEnabled(effect, enabled) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            send_dsp_write(
                active.as_ref(),
                effect.toggle_id(),
                if enabled { 1.0 } else { 0.0 },
                snapshot,
            )?;
            snapshot.dsp.sbx.set_effect_enabled(effect, enabled);
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetSbxEffectLevel(effect, level) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let clamped = level.min(100);
            send_dsp_write(
                active.as_ref(),
                effect.level_id(),
                f32::from(clamped) / 100.0,
                snapshot,
            )?;
            snapshot.dsp.sbx.set_effect_level(effect, clamped);
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetSmartVolumeMode(mode) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            send_dsp_write(active.as_ref(), SMART_VOL_MODE_ID, mode.to_wire(), snapshot)?;
            snapshot.dsp.sbx.smart_volume_mode = mode;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetBassXover(hz) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let clamped = clamp_bass_xover(hz);
            send_dsp_write(active.as_ref(), BASS_XOVER_ID, f32::from(clamped), snapshot)?;
            snapshot.dsp.sbx.bass_xover = clamped;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetEqEnabled(enabled) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            send_dsp_write(
                active.as_ref(),
                EQ_TOGGLE_ID,
                if enabled { 1.0 } else { 0.0 },
                snapshot,
            )?;
            snapshot.dsp.eq.enabled = enabled;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetEqPreamp(db) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let clamped = clamp_eq_gain_db(db);
            send_dsp_write(active.as_ref(), EQ_PREAMP_ID, clamped, snapshot)?;
            snapshot.dsp.eq.preamp = clamped;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetEqBand(index, db) => {
            if index >= EQ_BAND_COUNT {
                return Err(HidError::InvalidParameter(format!(
                    "EQ band index {index} out of range"
                )));
            }
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let clamped = clamp_eq_gain_db(db);
            let id = EQ_FIRST_BAND_ID + index as u8;
            send_dsp_write(active.as_ref(), id, clamped, snapshot)?;
            snapshot.dsp.eq.bands[index] = clamped;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::ResetEqFlat => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            send_dsp_write(active.as_ref(), EQ_PREAMP_ID, 0.0, snapshot)?;
            for i in 0..EQ_BAND_COUNT {
                send_dsp_write(active.as_ref(), EQ_FIRST_BAND_ID + i as u8, 0.0, snapshot)?;
            }
            snapshot.dsp.eq.preamp = 0.0;
            snapshot.dsp.eq.bands = [0.0; EQ_BAND_COUNT];
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::ApplyDspProfile {
            sbx_master,
            scout_mode,
            sbx,
            eq,
        } => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let norm_sbx = sbx.normalized();
            let norm_eq = eq.normalized();

            // Always disable Scout Mode before writing 0x96 DSP parameters so firmware does not
            // suppress Surround/EQ writes while Scout is active; re-engage Scout afterward if requested.
            if snapshot.scout_active {
                let off_pkts = build_global_mode_packets(GLOBAL_MODE_SCOUT, false);
                active.write_report(&off_pkts[0])?;
                snapshot.scout_active = false;
                drain_pending_reports(active.as_ref(), snapshot, 4);
            }

            // Enable/disable SBX master and write all SBX sub-parameters without disabling EQ.
            let sbx_pkts = build_global_mode_packets(GLOBAL_MODE_SBX, sbx_master);
            active.write_report(&sbx_pkts[0])?;
            for effect in SbxEffect::ALL {
                send_dsp_write(
                    active.as_ref(),
                    effect.toggle_id(),
                    if norm_sbx.effect_enabled(effect) { 1.0 } else { 0.0 },
                    snapshot,
                )?;
                send_dsp_write(
                    active.as_ref(),
                    effect.level_id(),
                    f32::from(norm_sbx.effect_level(effect)) / 100.0,
                    snapshot,
                )?;
            }
            send_dsp_write(
                active.as_ref(),
                SMART_VOL_MODE_ID,
                norm_sbx.smart_volume_mode.to_wire(),
                snapshot,
            )?;
            send_dsp_write(
                active.as_ref(),
                BASS_XOVER_ID,
                f32::from(norm_sbx.bass_xover),
                snapshot,
            )?;

            // Write 10-band EQ independently (coexists simultaneously with SBX on G6 fw 2.1.250903.1324).
            send_dsp_write(
                active.as_ref(),
                EQ_TOGGLE_ID,
                if norm_eq.enabled { 1.0 } else { 0.0 },
                snapshot,
            )?;
            send_dsp_write(active.as_ref(), EQ_PREAMP_ID, norm_eq.preamp, snapshot)?;
            for (i, &gain) in norm_eq.bands.iter().enumerate() {
                send_dsp_write(active.as_ref(), EQ_FIRST_BAND_ID + i as u8, gain, snapshot)?;
            }

            // If target profile enables Scout Mode, engage it last so firmware caches user EQ/Surround behind it.
            if scout_mode {
                let on_pkts = build_global_mode_packets(GLOBAL_MODE_SCOUT, true);
                active.write_report(&on_pkts[0])?;
                drain_pending_reports(active.as_ref(), snapshot, 4);
            }

            snapshot.sbx_active = sbx_master;
            snapshot.scout_active = scout_mode;
            snapshot.dsp.sbx = norm_sbx;
            snapshot.dsp.eq = norm_eq;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetVoiceSwitch(sw, enabled) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            send_dsp_write_for_family(
                active.as_ref(),
                DSP_FAMILY_RECORDING,
                sw.dsp_id(),
                if enabled { 1.0 } else { 0.0 },
                snapshot,
            )?;
            match sw {
                MicSwitch::EchoCancellation => snapshot.voice.aec_enabled = enabled,
                MicSwitch::NoiseReduction => snapshot.voice.noise_reduction_enabled = enabled,
                MicSwitch::SmartVolume => snapshot.voice.smart_volume_enabled = enabled,
            }
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetNoiseReductionLevel(level) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let clamped = level.min(100);
            send_dsp_write_for_family(
                active.as_ref(),
                DSP_FAMILY_RECORDING,
                MIC_NR_LEVEL_ID,
                f32::from(clamped) / 100.0,
                snapshot,
            )?;
            snapshot.voice.noise_reduction_level = clamped;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetMicBoostDb(db) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let pkts = build_mic_boost_packets(db)
                .map_err(|e| HidError::InvalidParameter(e.to_string()))?;
            active.write_report(&pkts[0])?;
            let _ = send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                400,
                |ev| matches!(ev, InputEvent::MicBoostDb(_)),
                false,
            );
            snapshot.voice.mic_boost_db = db;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetDecoderMode(mode) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let pkts = build_decoder_mode_packets(mode);
            active.write_report(&pkts[0])?;
            let _ = send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                400,
                |ev| {
                    matches!(
                        ev,
                        InputEvent::DspValues(vals)
                            if vals.iter().any(|&(f, p, _)| f == DSP_FAMILY_DECODER && p == DECODER_MODE_ID)
                    )
                },
                false,
            );
            snapshot.decoder_mode = mode;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetLightingEnabled(enabled) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let pkts = build_lighting_enabled_packets(enabled);
            active.write_report(&pkts[0])?;
            let _ = send_and_wait(
                active.as_ref(),
                &pkts[1],
                snapshot,
                400,
                |ev| matches!(ev, InputEvent::LightingEnabled(_)),
                false,
            );
            snapshot.lighting.enabled = enabled;
            snapshot.lighting.mode = if enabled {
                LightingMode::Static
            } else {
                LightingMode::Off
            };
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetLightingColor(color) => {
            let active = dev.as_ref().ok_or(HidError::ControlInterfaceNotFound)?;
            let pkts = build_lighting_color_packets(color);
            for pkt in &pkts[..3] {
                active.write_report(pkt)?;
            }
            let _ = send_and_wait(
                active.as_ref(),
                &pkts[3],
                snapshot,
                400,
                |ev| matches!(ev, InputEvent::LightingColor(_)),
                false,
            );
            snapshot.lighting.enabled = true;
            snapshot.lighting.mode = LightingMode::Static;
            snapshot.lighting.color = color;
            on_change(snapshot.clone(), false);
            Ok(snapshot.clone())
        }
        G6Command::SetLightingMode(mode) => match mode {
            LightingMode::Off => handle_command(
                opener,
                dev,
                snapshot,
                G6Command::SetLightingEnabled(false),
                on_change,
            ),
            LightingMode::Static => {
                let color = snapshot.lighting.color;
                handle_command(
                    opener,
                    dev,
                    snapshot,
                    G6Command::SetLightingColor(color),
                    on_change,
                )
            }
            LightingMode::Pulsate | LightingMode::Cycle => {
                Err(HidError::UnsupportedLightingMode)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct MockDevice {
        fail_write: bool,
        reads: Mutex<VecDeque<Result<Option<Vec<u8>>, HidError>>>,
    }

    impl G6HidDevice for MockDevice {
        fn write_report(&self, _data: &[u8; HID_REPORT_LEN]) -> Result<(), HidError> {
            if self.fail_write {
                Err(HidError::Transport("USB disconnected during re-enum".into()))
            } else {
                Ok(())
            }
        }

        fn read_report(&self, _timeout_ms: i32) -> Result<Option<Vec<u8>>, HidError> {
            self.reads
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(None))
        }
    }

    struct MockOpener {
        attempts: usize,
        outcomes: VecDeque<Result<Box<dyn G6HidDevice>, HidError>>,
    }

    impl HidOpener for MockOpener {
        fn open(&mut self) -> Result<Box<dyn G6HidDevice>, HidError> {
            self.attempts += 1;
            self.outcomes
                .pop_front()
                .unwrap_or(Err(HidError::ControlInterfaceNotFound))
        }
    }

    #[test]
    fn test_select_control_path_rejects_mi03_and_picks_mi04() {
        let mi03 = HidCandidate {
            vendor_id: G6_VID,
            product_id: G6_PID,
            interface_number: 3,
            usage_page: 0x000C,
            path: r"\\?\hid#vid_041e&pid_3256&mi_03#a".into(),
        };
        let mi04 = HidCandidate {
            vendor_id: G6_VID,
            product_id: G6_PID,
            interface_number: 4,
            usage_page: 0xFF00,
            path: r"\\?\hid#vid_041e&pid_3256&mi_04#a".into(),
        };
        assert_eq!(
            select_g6_control_path(&[mi03.clone(), mi04.clone()]).unwrap(),
            mi04.path
        );
        assert!(matches!(
            select_g6_control_path(&[mi03]),
            Err(HidError::ControlInterfaceNotFound)
        ));
    }

    #[test]
    fn test_direct_mode_retries_transient_read_error_and_verifies_flag() {
        let mut current: Option<Box<dyn G6HidDevice>> = Some(Box::new(MockDevice {
            fail_write: true,
            reads: Mutex::new(VecDeque::new()),
        }));
        // Attempt 1: device not found yet
        // Attempt 2: opens dying handle -> transient read error
        // Attempt 3: opens device with stale flags (DirectMode=false)
        // Attempt 4: opens re-enumerated device with DirectMode=true
        let dying = Box::new(MockDevice {
            fail_write: false,
            reads: Mutex::new(VecDeque::from([Err(HidError::Transport("gone".into()))])),
        });
        let stale = Box::new(MockDevice {
            fail_write: false,
            reads: Mutex::new(VecDeque::from([Ok(Some(vec![
                0x5A, 0x39, 0x05, 0x01, 0x00, 0x00, 0x00, 0x00,
            ]))])),
        });
        let ready = Box::new(MockDevice {
            fail_write: false,
            reads: Mutex::new(VecDeque::from([
                Ok(Some(vec![0x5A, 0x39, 0x05, 0x01, 0x20, 0x00, 0x00, 0x00])),
                Ok(Some(vec![0x5A, 0x2C, 0x05, 0x01, 0x04])),
                Ok(Some(vec![0x5A, 0x6C, 0x03, 0x01, 0x03])),
            ])),
        });
        let mut opener = MockOpener {
            attempts: 0,
            outcomes: VecDeque::from([
                Err(HidError::ControlInterfaceNotFound),
                Ok(dying as Box<dyn G6HidDevice>),
                Ok(stale as Box<dyn G6HidDevice>),
                Ok(ready as Box<dyn G6HidDevice>),
            ]),
        };
        let mut snap = HidSnapshot {
            connection: HidConnectionState::Connected,
            ..Default::default()
        };

        let pkt = build_direct_mode_packet(true);
        write_flag_with_reenum(
            &mut opener,
            &mut current,
            &pkt,
            &mut snap,
            Duration::ZERO,
            6,
            |s| s.direct_mode,
        )
        .unwrap();

        assert_eq!(opener.attempts, 4);
        assert_eq!(snap.connection, HidConnectionState::Connected);
        assert!(snap.direct_mode);
        assert_eq!(snap.output, OutputTarget::Headphones);
        assert_eq!(snap.dac_filter, DacFilter::Nos);
        assert!(current.is_some());
    }

    #[test]
    fn test_set_output_waits_past_unsolicited_dsp_frames_for_output_confirmation() {
        let dev = MockDevice {
            fail_write: false,
            reads: Mutex::new(VecDeque::from([
                // Unsolicited 0x11 DSP profile pushed by G6 on output switch
                Ok(Some(vec![
                    0x5A, 0x11, 0x08, 0x01, 0x00, 0x96, 0x07, 0x00, 0x00, 0x80, 0x3F,
                ])),
                // Actual 0x2C confirmation
                Ok(Some(vec![0x5A, 0x2C, 0x05, 0x01, 0x02])),
            ])),
        };
        let mut snap = HidSnapshot {
            connection: HidConnectionState::Connected,
            output: OutputTarget::Headphones,
            ..Default::default()
        };
        send_and_wait(
            &dev,
            &build_output_read(),
            &mut snap,
            500,
            |ev| matches!(ev, InputEvent::OutputChanged(OutputTarget::Speakers)),
            true,
        )
        .unwrap();
        assert_eq!(snap.output, OutputTarget::Speakers);
    }

    #[test]
    fn test_direct_mode_when_disconnected_does_not_stick_reconnecting() {
        let mut opener = MockOpener {
            attempts: 0,
            outcomes: VecDeque::new(),
        };
        let mut dev: Option<Box<dyn G6HidDevice>> = None;
        let mut snap = HidSnapshot::default();
        let err = handle_command(
            &mut opener,
            &mut dev,
            &mut snap,
            G6Command::SetDirectMode(true),
            &|_, _| {},
        )
        .unwrap_err();
        assert!(matches!(err, HidError::ControlInterfaceNotFound));
        assert_eq!(snap.connection, HidConnectionState::Disconnected);
    }

    #[test]
    fn test_apply_input_events_parses_multiblock_dsp_and_preserves_user_state_in_scout_mode() {
        let mut snap = HidSnapshot {
            connection: HidConnectionState::Connected,
            sbx_active: true,
            ..Default::default()
        };

        // Multi-block 5a 11: Surround on=1.0, Surround lvl=0.40, EQ on=1.0, Preamp=1.5, Band0=3.0, SmartVolMode=2.0 (Night), BassXOver=100.0
        let evs = vec![InputEvent::DspValues(vec![
            (0x96, 0x00, 1.0),
            (0x96, 0x01, 0.40),
            (0x96, 0x06, 2.0),
            (0x96, 0x09, 1.0),
            (0x96, 0x0A, 1.5),
            (0x96, 0x0B, 3.0),
            (0x96, 0x17, 100.0),
        ])];
        assert!(apply_input_events(&mut snap, &evs));
        assert!(snap.dsp.sbx.surround_enabled);
        assert_eq!(snap.dsp.sbx.surround_level, 40);
        assert_eq!(snap.dsp.sbx.smart_volume_mode, crate::protocol::SmartVolumeMode::Night);
        assert!(snap.dsp.eq.enabled);
        assert!((snap.dsp.eq.preamp - 1.5).abs() < 0.01);
        assert!((snap.dsp.eq.bands[0] - 3.0).abs() < 0.01);
        assert_eq!(snap.dsp.sbx.bass_xover, 100);

        // Firmware enables Scout Mode (0x26 mask 0x02) and pushes 96:09=0.0 & 96:00=0.0
        let scout_mask = parse_input_events(&[0x5A, 0x26, 0x0B, 0x08, 0xFF, 0xFF, 0x02]);
        assert!(apply_input_events(&mut snap, &scout_mask));
        assert!(snap.scout_active);
        assert!(snap.sbx_active, "Scout override must preserve user sbx_active");

        let scout_override = vec![InputEvent::DspValues(vec![
            (0x96, 0x09, 0.0),
            (0x96, 0x00, 0.0),
        ])];
        let _ = apply_input_events(&mut snap, &scout_override);
        assert!(snap.dsp.eq.enabled, "Scout firmware override must not erase user EQ enabled");
        assert!(
            snap.dsp.sbx.surround_enabled,
            "Scout firmware override must not erase user Surround enabled"
        );
    }

    #[test]
    fn test_apply_dsp_profile_enables_sbx_and_eq_simultaneously_without_opposing_disable() {
        use std::sync::Arc;

        struct RecordingDevice {
            writes: Arc<Mutex<Vec<[u8; HID_REPORT_LEN]>>>,
        }
        impl G6HidDevice for RecordingDevice {
            fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), HidError> {
                self.writes.lock().unwrap().push(*data);
                Ok(())
            }
            fn read_report(&self, _timeout_ms: i32) -> Result<Option<Vec<u8>>, HidError> {
                Ok(None)
            }
        }

        let writes = Arc::new(Mutex::new(Vec::new()));
        let rec = RecordingDevice {
            writes: Arc::clone(&writes),
        };
        let mut dev: Option<Box<dyn G6HidDevice>> = Some(Box::new(rec));
        let mut opener = MockOpener {
            attempts: 0,
            outcomes: VecDeque::new(),
        };
        let mut snap = HidSnapshot {
            connection: HidConnectionState::Connected,
            ..Default::default()
        };

        let mut sbx = crate::protocol::SbxState::default();
        sbx.crystalizer_enabled = true;
        sbx.crystalizer_level = 55;
        let mut eq = crate::protocol::EqState::default();
        eq.enabled = true;
        eq.bands[0] = 2.5;

        let res = handle_command(
            &mut opener,
            &mut dev,
            &mut snap,
            G6Command::ApplyDspProfile {
                sbx_master: true,
                scout_mode: false,
                sbx: sbx.clone(),
                eq: eq.clone(),
            },
            &|_, _| {},
        )
        .unwrap();

        assert!(res.sbx_active);
        assert!(!res.scout_active);
        assert!(res.dsp.sbx.crystalizer_enabled);
        assert_eq!(res.dsp.sbx.crystalizer_level, 55);
        assert!(res.dsp.eq.enabled);
        assert!((res.dsp.eq.bands[0] - 2.5).abs() < 0.01);

        let sent = writes.lock().unwrap();
        let sbx_on_pos = sent
            .iter()
            .position(|p| p[2] == 0x26 && p[5] == GLOBAL_MODE_SBX && p[7] == 0x01)
            .expect("SBX master enable frame");
        let eq_on_pos = sent
            .iter()
            .position(|p| {
                p[2] == 0x12
                    && p[5] == DSP_FAMILY_PLAYBACK
                    && p[6] == EQ_TOGGLE_ID
                    && f32::from_le_bytes([p[7], p[8], p[9], p[10]]) == 1.0
            })
            .expect("EQ enable frame");
        assert!(
            !sent[sbx_on_pos..eq_on_pos]
                .iter()
                .any(|p| p[2] == 0x26 && p[5] == GLOBAL_MODE_SBX && p[7] == 0x00),
            "must never send opposing SBX disable before enabling EQ"
        );
    }

    #[test]
    fn test_send_dsp_write_returns_immediately_on_ack_without_extra_reads() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct AckCountingDevice {
            reads: AtomicUsize,
        }
        impl G6HidDevice for AckCountingDevice {
            fn write_report(&self, _data: &[u8; HID_REPORT_LEN]) -> Result<(), HidError> {
                Ok(())
            }
            fn read_report(&self, _timeout_ms: i32) -> Result<Option<Vec<u8>>, HidError> {
                let n = self.reads.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Ok(Some(vec![0x5A, 0x02, 0x0A, 0x12]))
                } else {
                    Ok(None)
                }
            }
        }

        let dev = AckCountingDevice {
            reads: AtomicUsize::new(0),
        };
        let mut snap = HidSnapshot::default();
        send_dsp_write(&dev, EQ_FIRST_BAND_ID, 2.0, &mut snap).unwrap();
        assert_eq!(
            dev.reads.load(Ordering::SeqCst),
            1,
            "send_dsp_write must finish on first Ack reply without stalling for timeout"
        );
    }

    #[test]
    fn test_apply_dsp_profile_disables_scout_before_writing_dsp_even_when_target_uses_scout() {
        use std::sync::Arc;

        struct RecordingDevice {
            writes: Arc<Mutex<Vec<[u8; HID_REPORT_LEN]>>>,
        }
        impl G6HidDevice for RecordingDevice {
            fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), HidError> {
                self.writes.lock().unwrap().push(*data);
                Ok(())
            }
            fn read_report(&self, _timeout_ms: i32) -> Result<Option<Vec<u8>>, HidError> {
                Ok(None)
            }
        }

        let writes = Arc::new(Mutex::new(Vec::new()));
        let mut dev: Option<Box<dyn G6HidDevice>> = Some(Box::new(RecordingDevice {
            writes: Arc::clone(&writes),
        }));
        let mut opener = MockOpener {
            attempts: 0,
            outcomes: VecDeque::new(),
        };
        let mut snap = HidSnapshot {
            connection: HidConnectionState::Connected,
            scout_active: true,
            ..Default::default()
        };

        handle_command(
            &mut opener,
            &mut dev,
            &mut snap,
            G6Command::ApplyDspProfile {
                sbx_master: true,
                scout_mode: true,
                sbx: SbxState::default(),
                eq: EqState::default(),
            },
            &|_, _| {},
        )
        .unwrap();

        let sent = writes.lock().unwrap();
        let scout_off = sent
            .iter()
            .position(|p| p[2] == 0x26 && p[5] == GLOBAL_MODE_SCOUT && p[7] == 0x00)
            .expect("must disable Scout before writing DSP");
        let first_dsp = sent
            .iter()
            .position(|p| p[2] == 0x12 && p[5] == DSP_FAMILY_PLAYBACK)
            .expect("DSP write");
        let scout_on = sent
            .iter()
            .rposition(|p| p[2] == 0x26 && p[5] == GLOBAL_MODE_SCOUT && p[7] == 0x01)
            .expect("must re-enable Scout after writing DSP");
        assert!(scout_off < first_dsp && first_dsp < scout_on);
    }

    #[test]
    fn test_apply_input_events_handles_crystal_voice_decoder_lighting_and_mic_boost() {
        let mut snap = HidSnapshot {
            connection: HidConnectionState::Connected,
            ..Default::default()
        };
        let evs = vec![
            InputEvent::VoiceClarityToggled(true),
            InputEvent::DspValues(vec![
                (DSP_FAMILY_RECORDING, MIC_NR_TOGGLE_ID, 1.0),
                (DSP_FAMILY_RECORDING, MIC_NR_LEVEL_ID, 0.65),
                (DSP_FAMILY_RECORDING, MIC_SMART_VOL_ID, 1.0),
                (DSP_FAMILY_RECORDING, MIC_AEC_ID, 1.0),
                (DSP_FAMILY_DECODER, DECODER_MODE_ID, 3.0),
            ]),
            InputEvent::MicBoostDb(20),
            InputEvent::LightingEnabled(true),
            InputEvent::LightingColor(RgbColor {
                r: 0x00,
                g: 0xFF,
                b: 0x88,
            }),
        ];
        assert!(apply_input_events(&mut snap, &evs));
        assert!(snap.voice.voice_clarity_active);
        assert!(snap.voice.noise_reduction_enabled);
        assert_eq!(snap.voice.noise_reduction_level, 65);
        assert!(snap.voice.smart_volume_enabled);
        assert!(snap.voice.aec_enabled);
        assert_eq!(snap.voice.mic_boost_db, 20);
        assert_eq!(snap.decoder_mode, DecoderMode::Night);
        assert!(snap.lighting.enabled);
        assert_eq!(snap.lighting.mode, LightingMode::Static);
        assert_eq!(
            snap.lighting.color,
            RgbColor {
                r: 0x00,
                g: 0xFF,
                b: 0x88
            }
        );
    }

    #[test]
    fn test_set_lighting_mode_rejects_pulsate_and_cycle() {
        let mut opener = MockOpener {
            attempts: 0,
            outcomes: VecDeque::new(),
        };
        let mut dev: Option<Box<dyn G6HidDevice>> = None;
        let mut snap = HidSnapshot::default();
        for mode in [LightingMode::Pulsate, LightingMode::Cycle] {
            let err = handle_command(
                &mut opener,
                &mut dev,
                &mut snap,
                G6Command::SetLightingMode(mode),
                &|_, _| {},
            )
            .unwrap_err();
            assert!(matches!(err, HidError::UnsupportedLightingMode));
        }
    }
}
