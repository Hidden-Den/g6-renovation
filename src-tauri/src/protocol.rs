//! Verified Creative Sound BlasterX G6 MI_04 HID protocol codec (65-byte reports).

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const G6_VID: u16 = 0x041E;
pub const G6_PID: u16 = 0x3256;
pub const G6_CONTROL_INTERFACE: i32 = 4;
pub const HID_REPORT_LEN: usize = 65;
pub const G6_PACKET_PREFIX: u8 = 0x5A;

pub const FAMILY_FIRMWARE: u8 = 0x07;
pub const FAMILY_DSP_READ: u8 = 0x11;
pub const FAMILY_DSP_WRITE: u8 = 0x12;
pub const FAMILY_GLOBAL_MODE: u8 = 0x26;
pub const FAMILY_OUTPUT: u8 = 0x2C;
pub const FAMILY_DEVICE_FLAGS: u8 = 0x39;
pub const FAMILY_LIGHTING: u8 = 0x3A;
pub const FAMILY_MIC_BOOST: u8 = 0x3C;
pub const FAMILY_DAC_FILTER: u8 = 0x6C;

pub const DSP_FAMILY_RECORDING: u8 = 0x95;
pub const DSP_FAMILY_PLAYBACK: u8 = 0x96;
pub const DSP_FAMILY_DECODER: u8 = 0x97;

// Recording CrystalVoice IDs (family 0x95)
pub const MIC_AEC_ID: u8 = 0x00;
pub const MIC_NR_TOGGLE_ID: u8 = 0x04;
pub const MIC_NR_LEVEL_ID: u8 = 0x05;
pub const MIC_SMART_VOL_ID: u8 = 0x2C;

// Decoder ID (family 0x97)
pub const DECODER_MODE_ID: u8 = 0x02;

pub const FLAG_DIRECT_MODE: u8 = 0x05;
pub const FLAG_SPDIF_OUT_DIRECT: u8 = 0x0D;

pub const GLOBAL_MODE_SBX: u8 = 0x01;
pub const GLOBAL_MODE_SCOUT: u8 = 0x02;

pub const SMART_VOL_MODE_ID: u8 = 0x06;
pub const EQ_TOGGLE_ID: u8 = 0x09;
pub const EQ_PREAMP_ID: u8 = 0x0A;
pub const EQ_FIRST_BAND_ID: u8 = 0x0B; // 31 Hz
pub const EQ_LAST_BAND_ID: u8 = 0x14; // 16 kHz
pub const EQ_BAND_COUNT: usize = 10;
pub const BASS_XOVER_ID: u8 = 0x17;
pub const BASS_XOVER_MIN_HZ: u16 = 10;
pub const BASS_XOVER_MAX_HZ: u16 = 300;
pub const BASS_XOVER_DEFAULT_HZ: u16 = 80;
pub const EQ_GAIN_MIN_DB: f32 = -12.0;
pub const EQ_GAIN_MAX_DB: f32 = 12.0;
pub const EQ_BAND_FREQUENCIES: [u16; EQ_BAND_COUNT] = [
    31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000,
];

#[derive(Debug, Error, Clone, PartialEq)]
pub enum ProtocolError {
    #[error("EQ gain {0} dB out of range (-12.0..=12.0)")]
    EqGainOutOfRange(f32),
    #[error("percentage {0} out of range (0..=100)")]
    PercentOutOfRange(u8),
    #[error("bass crossover {0} Hz out of range (10..=300)")]
    BassXoverOutOfRange(u16),
    #[error("EQ band index {0} out of range (0..10)")]
    InvalidEqBandIndex(usize),
    #[error("invalid mic boost {0} dB (expected 0, 10, 20, or 30)")]
    InvalidMicBoost(u8),
    #[error("invalid RGB hex {0:?} (expected 6 ASCII hex digits, e.g. 00FF88)")]
    InvalidRgbHex(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputTarget {
    #[default]
    Headphones,
    Speakers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DacFilter {
    #[default]
    FastMin,
    SlowMin,
    Nos,
    FastLinear,
    SlowLinear,
}

impl DacFilter {
    pub fn to_wire(self) -> u8 {
        match self {
            DacFilter::FastMin => 0x01,
            DacFilter::SlowMin => 0x02,
            DacFilter::Nos => 0x03,
            DacFilter::FastLinear => 0x04,
            DacFilter::SlowLinear => 0x05,
        }
    }

    pub fn from_wire(byte: u8) -> Option<Self> {
        match byte {
            0x01 => Some(DacFilter::FastMin),
            0x02 => Some(DacFilter::SlowMin),
            0x03 => Some(DacFilter::Nos),
            0x04 => Some(DacFilter::FastLinear),
            0x05 => Some(DacFilter::SlowLinear),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpdifOutMode {
    #[default]
    Off,
    Direct,
    StereoMix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DecoderMode {
    Full,
    #[default]
    Normal,
    Night,
}

impl DecoderMode {
    /// Verified wire values on `0x97:02` (distinct from SmartVolumeMode `0x96:06`).
    pub fn to_wire(self) -> f32 {
        match self {
            DecoderMode::Full => 1.0,
            DecoderMode::Normal => 2.0,
            DecoderMode::Night => 3.0,
        }
    }

    pub fn from_wire(val: f32) -> Option<Self> {
        if !val.is_finite() {
            return None;
        }
        match val.round() as i32 {
            1 => Some(DecoderMode::Full),
            2 => Some(DecoderMode::Normal),
            3 => Some(DecoderMode::Night),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LightingMode {
    #[default]
    Off,
    Static,
    Pulsate,
    Cycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for RgbColor {
    fn default() -> Self {
        Self {
            r: 0xFF,
            g: 0xFF,
            b: 0xFF,
        }
    }
}

impl RgbColor {
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn from_hex(input: &str) -> Result<Self, ProtocolError> {
        let trimmed = input.trim().trim_start_matches('#');
        if !trimmed.is_ascii() || trimmed.len() != 6 {
            return Err(ProtocolError::InvalidRgbHex(input.to_string()));
        }
        let r = u8::from_str_radix(&trimmed[0..2], 16)
            .map_err(|_| ProtocolError::InvalidRgbHex(input.to_string()))?;
        let g = u8::from_str_radix(&trimmed[2..4], 16)
            .map_err(|_| ProtocolError::InvalidRgbHex(input.to_string()))?;
        let b = u8::from_str_radix(&trimmed[4..6], 16)
            .map_err(|_| ProtocolError::InvalidRgbHex(input.to_string()))?;
        Ok(Self { r, g, b })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightingState {
    pub enabled: bool,
    pub mode: LightingMode,
    pub color: RgbColor,
}

impl Default for LightingState {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: LightingMode::Off,
            color: RgbColor::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicSwitch {
    EchoCancellation,
    NoiseReduction,
    SmartVolume,
}

impl MicSwitch {
    pub fn dsp_id(self) -> u8 {
        match self {
            MicSwitch::EchoCancellation => MIC_AEC_ID,
            MicSwitch::NoiseReduction => MIC_NR_TOGGLE_ID,
            MicSwitch::SmartVolume => MIC_SMART_VOL_ID,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceState {
    pub noise_reduction_enabled: bool,
    pub noise_reduction_level: u8,
    pub smart_volume_enabled: bool,
    pub aec_enabled: bool,
    pub mic_boost_db: u8,
    pub voice_clarity_active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SbxEffect {
    Surround,
    DialogPlus,
    SmartVolume,
    Crystalizer,
    Bass,
}

impl SbxEffect {
    pub const ALL: [SbxEffect; 5] = [
        SbxEffect::Surround,
        SbxEffect::Crystalizer,
        SbxEffect::Bass,
        SbxEffect::SmartVolume,
        SbxEffect::DialogPlus,
    ];

    pub fn toggle_id(self) -> u8 {
        match self {
            SbxEffect::Surround => 0x00,
            SbxEffect::DialogPlus => 0x02,
            SbxEffect::SmartVolume => 0x04,
            SbxEffect::Crystalizer => 0x07,
            SbxEffect::Bass => 0x18,
        }
    }

    pub fn level_id(self) -> u8 {
        self.toggle_id() + 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SmartVolumeMode {
    #[default]
    Normal,
    Loud,
    Night,
}

impl SmartVolumeMode {
    pub fn to_wire(self) -> f32 {
        match self {
            SmartVolumeMode::Normal => 0.0,
            SmartVolumeMode::Loud => 1.0,
            SmartVolumeMode::Night => 2.0,
        }
    }

    pub fn from_wire(val: f32) -> Self {
        if !val.is_finite() {
            return SmartVolumeMode::Normal;
        }
        match val.round() as i32 {
            1 => SmartVolumeMode::Loud,
            2 => SmartVolumeMode::Night,
            _ => SmartVolumeMode::Normal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SbxState {
    pub surround_enabled: bool,
    pub surround_level: u8,
    pub crystalizer_enabled: bool,
    pub crystalizer_level: u8,
    pub bass_enabled: bool,
    pub bass_level: u8,
    pub bass_xover: u16,
    pub smart_volume_enabled: bool,
    pub smart_volume_level: u8,
    pub smart_volume_mode: SmartVolumeMode,
    pub dialog_plus_enabled: bool,
    pub dialog_plus_level: u8,
}

impl Default for SbxState {
    fn default() -> Self {
        Self {
            surround_enabled: false,
            surround_level: 0,
            crystalizer_enabled: false,
            crystalizer_level: 0,
            bass_enabled: false,
            bass_level: 0,
            bass_xover: BASS_XOVER_DEFAULT_HZ,
            smart_volume_enabled: false,
            smart_volume_level: 0,
            smart_volume_mode: SmartVolumeMode::Normal,
            dialog_plus_enabled: false,
            dialog_plus_level: 0,
        }
    }
}

impl SbxState {
    pub fn normalized(&self) -> Self {
        Self {
            surround_enabled: self.surround_enabled,
            surround_level: self.surround_level.min(100),
            crystalizer_enabled: self.crystalizer_enabled,
            crystalizer_level: self.crystalizer_level.min(100),
            bass_enabled: self.bass_enabled,
            bass_level: self.bass_level.min(100),
            bass_xover: clamp_bass_xover(self.bass_xover),
            smart_volume_enabled: self.smart_volume_enabled,
            smart_volume_level: self.smart_volume_level.min(100),
            smart_volume_mode: self.smart_volume_mode,
            dialog_plus_enabled: self.dialog_plus_enabled,
            dialog_plus_level: self.dialog_plus_level.min(100),
        }
    }

    pub fn effect_enabled(&self, effect: SbxEffect) -> bool {
        match effect {
            SbxEffect::Surround => self.surround_enabled,
            SbxEffect::Crystalizer => self.crystalizer_enabled,
            SbxEffect::Bass => self.bass_enabled,
            SbxEffect::SmartVolume => self.smart_volume_enabled,
            SbxEffect::DialogPlus => self.dialog_plus_enabled,
        }
    }

    pub fn effect_level(&self, effect: SbxEffect) -> u8 {
        match effect {
            SbxEffect::Surround => self.surround_level,
            SbxEffect::Crystalizer => self.crystalizer_level,
            SbxEffect::Bass => self.bass_level,
            SbxEffect::SmartVolume => self.smart_volume_level,
            SbxEffect::DialogPlus => self.dialog_plus_level,
        }
    }

    pub fn set_effect_enabled(&mut self, effect: SbxEffect, enabled: bool) {
        match effect {
            SbxEffect::Surround => self.surround_enabled = enabled,
            SbxEffect::Crystalizer => self.crystalizer_enabled = enabled,
            SbxEffect::Bass => self.bass_enabled = enabled,
            SbxEffect::SmartVolume => self.smart_volume_enabled = enabled,
            SbxEffect::DialogPlus => self.dialog_plus_enabled = enabled,
        }
    }

    pub fn set_effect_level(&mut self, effect: SbxEffect, level: u8) {
        let clamped = level.min(100);
        match effect {
            SbxEffect::Surround => self.surround_level = clamped,
            SbxEffect::Crystalizer => self.crystalizer_level = clamped,
            SbxEffect::Bass => self.bass_level = clamped,
            SbxEffect::SmartVolume => self.smart_volume_level = clamped,
            SbxEffect::DialogPlus => self.dialog_plus_level = clamped,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqState {
    pub enabled: bool,
    pub preamp: f32,
    pub bands: [f32; EQ_BAND_COUNT],
}

impl Default for EqState {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp: 0.0,
            bands: [0.0; EQ_BAND_COUNT],
        }
    }
}

impl EqState {
    pub fn normalized(&self) -> Self {
        let mut bands = [0.0; EQ_BAND_COUNT];
        for (i, &v) in self.bands.iter().enumerate() {
            bands[i] = clamp_eq_gain_db(v);
        }
        Self {
            enabled: self.enabled,
            preamp: clamp_eq_gain_db(self.preamp),
            bands,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DspSnapshot {
    pub sbx: SbxState,
    pub eq: EqState,
}

pub fn clamp_eq_gain_db(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    let clamped = db.clamp(EQ_GAIN_MIN_DB, EQ_GAIN_MAX_DB);
    // Round to 0.5 dB step precision for clean wire & JSON storage
    (clamped * 2.0).round() / 2.0
}

pub fn clamp_bass_xover(hz: u16) -> u16 {
    hz.clamp(BASS_XOVER_MIN_HZ, BASS_XOVER_MAX_HZ)
}

pub fn level_from_wire(val: f32) -> u8 {
    if !val.is_finite() {
        return 0;
    }
    (val * 100.0).round().clamp(0.0, 100.0) as u8
}

pub fn encode_eq_gain_db(db: f32) -> Result<[u8; 4], ProtocolError> {
    if !db.is_finite() || !(EQ_GAIN_MIN_DB..=EQ_GAIN_MAX_DB).contains(&db) {
        return Err(ProtocolError::EqGainOutOfRange(db));
    }
    Ok(db.to_le_bytes())
}

pub fn encode_percent(pct: u8) -> Result<[u8; 4], ProtocolError> {
    if pct > 100 {
        return Err(ProtocolError::PercentOutOfRange(pct));
    }
    Ok((f32::from(pct) / 100.0).to_le_bytes())
}

pub fn encode_bass_xover(hz: u16) -> Result<[u8; 4], ProtocolError> {
    if !(BASS_XOVER_MIN_HZ..=BASS_XOVER_MAX_HZ).contains(&hz) {
        return Err(ProtocolError::BassXoverOutOfRange(hz));
    }
    Ok(f32::from(hz).to_le_bytes())
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Ack,
    Firmware(String),
    OutputChanged(OutputTarget),
    SbxModeToggled(bool),
    ScoutModeToggled(bool),
    VoiceClarityToggled(bool),
    DeviceFlags(u32),
    DacFilterChanged(DacFilter),
    LightingEnabled(bool),
    LightingColor(RgbColor),
    MicBoostDb(u8),
    DspValues(Vec<(u8, u8, f32)>),
    Unknown(Vec<u8>),
}

/// Build a 65-byte HID output report: `[0x00, 0x5A, family, payload..., 0x00...]`.
pub fn build_report(family: u8, payload: &[u8]) -> [u8; HID_REPORT_LEN] {
    let mut report = [0u8; HID_REPORT_LEN];
    report[0] = 0x00;
    report[1] = G6_PACKET_PREFIX;
    report[2] = family;
    let copy_len = payload.len().min(HID_REPORT_LEN - 3);
    report[3..3 + copy_len].copy_from_slice(&payload[..copy_len]);
    report
}

pub fn build_firmware_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_FIRMWARE, &[0x01, 0x02])
}

pub fn build_output_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_OUTPUT, &[0x01, 0x01])
}

pub fn build_output_packets(target: OutputTarget) -> Vec<[u8; HID_REPORT_LEN]> {
    let val = match target {
        OutputTarget::Speakers => 0x02,
        OutputTarget::Headphones => 0x04,
    };
    vec![
        build_report(FAMILY_OUTPUT, &[0x05, 0x00, val]),
        build_output_read(),
    ]
}

pub fn build_device_flags_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DEVICE_FLAGS, &[0x01, 0x01])
}

pub fn build_direct_mode_packet(enabled: bool) -> [u8; HID_REPORT_LEN] {
    build_report(
        FAMILY_DEVICE_FLAGS,
        &[0x03, 0x00, FLAG_DIRECT_MODE, u8::from(enabled)],
    )
}

pub fn build_spdif_direct_packet(enabled: bool) -> [u8; HID_REPORT_LEN] {
    build_report(
        FAMILY_DEVICE_FLAGS,
        &[0x03, 0x00, FLAG_SPDIF_OUT_DIRECT, u8::from(enabled)],
    )
}

pub fn build_dac_filter_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DAC_FILTER, &[0x01, 0x01])
}

pub fn build_dac_filter_packets(filter: DacFilter) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_DAC_FILTER, &[0x03, 0x00, filter.to_wire(), 0x00]),
        build_dac_filter_read(),
    ]
}

pub fn build_global_mode_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_GLOBAL_MODE, &[0x03, 0x08, 0xFF, 0xFF])
}

pub fn build_global_mode_packets(mode: u8, enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(
            FAMILY_GLOBAL_MODE,
            &[0x05, 0x07, mode, 0x00, u8::from(enabled), 0x00],
        ),
        build_global_mode_read(),
    ]
}

pub fn build_dsp_read(dsp_family: u8, id: u8) -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DSP_READ, &[0x03, 0x01, dsp_family, id])
}

pub fn build_dsp_write(dsp_family: u8, id: u8, value: f32) -> [u8; HID_REPORT_LEN] {
    let bytes = value.to_le_bytes();
    build_report(
        FAMILY_DSP_WRITE,
        &[
            0x07, 0x01, dsp_family, id, bytes[0], bytes[1], bytes[2], bytes[3],
        ],
    )
}

pub fn build_dsp_write_and_read(dsp_family: u8, id: u8, value: f32) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_dsp_write(dsp_family, id, value),
        build_dsp_read(dsp_family, id),
    ]
}

/// Ordered list of all verified `0x96` playback DSP parameter IDs queried on baseline/output sync.
pub fn all_playback_dsp_read_ids() -> Vec<u8> {
    let mut ids = vec![
        SbxEffect::Surround.toggle_id(),
        SbxEffect::Surround.level_id(),
        SbxEffect::DialogPlus.toggle_id(),
        SbxEffect::DialogPlus.level_id(),
        SbxEffect::SmartVolume.toggle_id(),
        SbxEffect::SmartVolume.level_id(),
        SMART_VOL_MODE_ID,
        SbxEffect::Crystalizer.toggle_id(),
        SbxEffect::Crystalizer.level_id(),
        EQ_TOGGLE_ID,
        EQ_PREAMP_ID,
    ];
    for id in EQ_FIRST_BAND_ID..=EQ_LAST_BAND_ID {
        ids.push(id);
    }
    ids.push(BASS_XOVER_ID);
    ids.push(SbxEffect::Bass.toggle_id());
    ids.push(SbxEffect::Bass.level_id());
    ids
}

/// Ordered list of all verified `0x95` CrystalVoice recording DSP parameter IDs.
pub fn all_recording_dsp_read_ids() -> Vec<u8> {
    vec![MIC_AEC_ID, MIC_NR_TOGGLE_ID, MIC_NR_LEVEL_ID, MIC_SMART_VOL_ID]
}

pub fn build_decoder_mode_read() -> [u8; HID_REPORT_LEN] {
    build_dsp_read(DSP_FAMILY_DECODER, DECODER_MODE_ID)
}

pub fn build_decoder_mode_packets(mode: DecoderMode) -> Vec<[u8; HID_REPORT_LEN]> {
    build_dsp_write_and_read(DSP_FAMILY_DECODER, DECODER_MODE_ID, mode.to_wire())
}

pub fn build_lighting_reads() -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x01, 0x07]),
        build_report(FAMILY_LIGHTING, &[0x06, 0x0B, 0x01, 0x00, 0x01, 0x01, 0x01]),
    ]
}

pub fn build_lighting_enabled_packets(enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x02, 0x06, u8::from(enabled)]),
        build_report(FAMILY_LIGHTING, &[0x01, 0x07]),
    ]
}

/// Wire order on `0x3a:0a` is strictly ABGR: `0xFF, b, g, r`.
pub fn build_lighting_color_packets(color: RgbColor) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x02, 0x06, 0x01]),
        build_report(FAMILY_LIGHTING, &[0x06, 0x04, 0x00, 0x03, 0x01, 0x00, 0x01]),
        build_report(
            FAMILY_LIGHTING,
            &[0x09, 0x0A, 0x00, 0x03, 0x01, 0x01, 0xFF, color.b, color.g, color.r],
        ),
        build_report(FAMILY_LIGHTING, &[0x06, 0x0B, 0x01, 0x00, 0x01, 0x01, 0x01]),
    ]
}

pub fn build_mic_boost_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_MIC_BOOST, &[0x02, 0x01, 0x00])
}

pub fn build_mic_boost_packets(db: u8) -> Result<Vec<[u8; HID_REPORT_LEN]>, ProtocolError> {
    if !matches!(db, 0 | 10 | 20 | 30) {
        return Err(ProtocolError::InvalidMicBoost(db));
    }
    Ok(vec![
        build_report(FAMILY_MIC_BOOST, &[0x04, 0x00, 0x00, 0x02, db]),
        build_mic_boost_read(),
    ])
}

/// Decode `0x39` bitfield into `(direct_mode, spdif_out_direct)`.
pub fn decode_device_flags(flags: u32) -> (bool, bool) {
    (
        (flags & (1 << FLAG_DIRECT_MODE)) != 0,
        (flags & (1 << FLAG_SPDIF_OUT_DIRECT)) != 0,
    )
}

pub fn strip_report_id(raw: &[u8]) -> &[u8] {
    match raw {
        [0x00, rest @ ..] if !rest.is_empty() => rest,
        other => other,
    }
}

pub fn parse_input_events(raw: &[u8]) -> Vec<InputEvent> {
    let data = strip_report_id(raw);
    if data.len() < 3 || data[0] != G6_PACKET_PREFIX {
        return vec![InputEvent::Unknown(data.to_vec())];
    }
    match data[1] {
        0x02 => vec![InputEvent::Ack],
        FAMILY_FIRMWARE => {
            if let Some(&len) = data.get(2) {
                let end = (3 + usize::from(len)).min(data.len());
                let trimmed: Vec<u8> = data[3..end]
                    .iter()
                    .take_while(|&&b| b != 0)
                    .copied()
                    .collect();
                if !trimmed.is_empty() {
                    if let Ok(s) = String::from_utf8(trimmed) {
                        return vec![InputEvent::Firmware(s.trim().to_string())];
                    }
                }
            }
            vec![InputEvent::Unknown(data.to_vec())]
        }
        FAMILY_OUTPUT => match data.get(2..5) {
            Some([0x05, 0x01, 0x02]) => vec![InputEvent::OutputChanged(OutputTarget::Speakers)],
            Some([0x05, 0x01, 0x04]) => vec![InputEvent::OutputChanged(OutputTarget::Headphones)],
            _ => vec![InputEvent::Unknown(data.to_vec())],
        },
        FAMILY_GLOBAL_MODE => match data.get(2..7) {
            Some([0x0B, 0x08, 0xFF, 0xFF, mask]) => vec![
                InputEvent::SbxModeToggled(mask & 0x01 != 0),
                InputEvent::ScoutModeToggled(mask & 0x02 != 0),
                InputEvent::VoiceClarityToggled(mask & 0x04 != 0),
            ],
            _ => vec![InputEvent::Unknown(data.to_vec())],
        },
        FAMILY_DEVICE_FLAGS => match data.get(2..8) {
            Some([0x05, 0x01, b0, b1, b2, b3]) => {
                let flags = u32::from_le_bytes([*b0, *b1, *b2, *b3]);
                vec![InputEvent::DeviceFlags(flags)]
            }
            _ => vec![InputEvent::Unknown(data.to_vec())],
        },
        FAMILY_DAC_FILTER => match data.get(2..5) {
            Some([0x03, 0x01, byte]) => DacFilter::from_wire(*byte)
                .map(|f| vec![InputEvent::DacFilterChanged(f)])
                .unwrap_or_else(|| vec![InputEvent::Unknown(data.to_vec())]),
            _ => vec![InputEvent::Unknown(data.to_vec())],
        },
        FAMILY_LIGHTING => match data.get(2..4) {
            Some([0x02, 0x07]) => data
                .get(4)
                .map(|&v| vec![InputEvent::LightingEnabled(v != 0)])
                .unwrap_or_else(|| vec![InputEvent::Unknown(data.to_vec())]),
            Some([0x09, 0x0B]) if data.get(4..8) == Some(&[0x01, 0x00, 0x01, 0x01]) => {
                if let Some(abgr) = data.get(8..12) {
                    vec![InputEvent::LightingColor(RgbColor {
                        r: abgr[3],
                        g: abgr[2],
                        b: abgr[1],
                    })]
                } else {
                    vec![InputEvent::Unknown(data.to_vec())]
                }
            }
            _ => vec![InputEvent::Unknown(data.to_vec())],
        },
        FAMILY_MIC_BOOST => match data.get(2..7) {
            Some([0x04, 0x01, 0x00, 0x02, db]) => vec![InputEvent::MicBoostDb(*db)],
            _ => vec![InputEvent::Unknown(data.to_vec())],
        },
        FAMILY_DSP_READ => {
            let (Some(&len), Some(&count)) = (data.get(2), data.get(3)) else {
                return vec![InputEvent::Unknown(data.to_vec())];
            };
            let count = usize::from(count);
            let blocks_end = 5 + count * 6;
            if usize::from(len) != 2 + count * 6 || data.len() < blocks_end {
                return vec![InputEvent::Unknown(data.to_vec())];
            }
            let mut values = Vec::with_capacity(count);
            for chunk in data[5..blocks_end].chunks_exact(6) {
                let val = f32::from_le_bytes([chunk[2], chunk[3], chunk[4], chunk[5]]);
                values.push((chunk[0], chunk[1], val));
            }
            vec![InputEvent::DspValues(values)]
        }
        _ => vec![InputEvent::Unknown(data.to_vec())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_five_dac_filters_round_trip() {
        let all = [
            (DacFilter::FastMin, 0x01),
            (DacFilter::SlowMin, 0x02),
            (DacFilter::Nos, 0x03),
            (DacFilter::FastLinear, 0x04),
            (DacFilter::SlowLinear, 0x05),
        ];
        for (filter, wire) in all {
            assert_eq!(filter.to_wire(), wire);
            assert_eq!(DacFilter::from_wire(wire), Some(filter));
            let pkts = build_dac_filter_packets(filter);
            assert_eq!(pkts.len(), 2);
            assert_eq!(pkts[0].len(), 65);
            assert_eq!(&pkts[0][..7], &[0x00, 0x5A, 0x6C, 0x03, 0x00, wire, 0x00]);
        }
        assert_eq!(DacFilter::from_wire(0x00), None);
        assert_eq!(DacFilter::from_wire(0x06), None);
    }

    #[test]
    fn test_decode_device_flags() {
        assert_eq!(decode_device_flags(0x0000), (false, false));
        assert_eq!(decode_device_flags(0x0020), (true, false));
        assert_eq!(decode_device_flags(0x2000), (false, true));
        assert_eq!(decode_device_flags(0x2020), (true, true));
    }

    #[test]
    fn test_parse_input_events_handles_malformed_and_valid_frames() {
        assert_eq!(parse_input_events(&[]), vec![InputEvent::Unknown(vec![])]);
        assert_eq!(
            parse_input_events(&[0x00, 0x5A, 0x2C, 0x05, 0x01, 0x04]),
            vec![InputEvent::OutputChanged(OutputTarget::Headphones)]
        );
        assert_eq!(
            parse_input_events(&[0x5A, 0x39, 0x05, 0x01, 0x20, 0x20, 0x00, 0x00]),
            vec![InputEvent::DeviceFlags(0x2020)]
        );
        assert_eq!(
            parse_input_events(&[0x5A, 0x6C, 0x03, 0x01, 0x03]),
            vec![InputEvent::DacFilterChanged(DacFilter::Nos)]
        );
    }

    #[test]
    fn test_sbx_eq_and_scout_packet_builders_and_validation() {
        // Global mode: SBX master (0x01) and Scout (0x02)
        let sbx_on = build_global_mode_packets(GLOBAL_MODE_SBX, true);
        assert_eq!(sbx_on.len(), 2);
        assert_eq!(&sbx_on[0][..9], &[0x00, 0x5A, 0x26, 0x05, 0x07, 0x01, 0x00, 0x01, 0x00]);
        let scout_on = build_global_mode_packets(GLOBAL_MODE_SCOUT, true);
        assert_eq!(&scout_on[0][..9], &[0x00, 0x5A, 0x26, 0x05, 0x07, 0x02, 0x00, 0x01, 0x00]);

        // Range validation
        assert!(encode_eq_gain_db(-12.5).is_err());
        assert!(encode_eq_gain_db(12.5).is_err());
        assert!(encode_eq_gain_db(f32::NAN).is_err());
        assert_eq!(encode_eq_gain_db(3.5).unwrap(), 3.5f32.to_le_bytes());

        assert!(encode_percent(101).is_err());
        assert_eq!(encode_percent(50).unwrap(), 0.5f32.to_le_bytes());

        assert!(encode_bass_xover(9).is_err());
        assert!(encode_bass_xover(301).is_err());
        assert_eq!(encode_bass_xover(80).unwrap(), 80.0f32.to_le_bytes());

        // SBX effect IDs + Smart Volume mode + Bass XOver + EQ band IDs
        assert_eq!(SbxEffect::Surround.toggle_id(), 0x00);
        assert_eq!(SbxEffect::Surround.level_id(), 0x01);
        assert_eq!(SbxEffect::DialogPlus.toggle_id(), 0x02);
        assert_eq!(SbxEffect::SmartVolume.toggle_id(), 0x04);
        assert_eq!(SbxEffect::Crystalizer.toggle_id(), 0x07);
        assert_eq!(SbxEffect::Bass.toggle_id(), 0x18);
        assert_eq!(SbxEffect::Bass.level_id(), 0x19);
        assert_eq!(SMART_VOL_MODE_ID, 0x06);
        assert_eq!(BASS_XOVER_ID, 0x17);
        assert_eq!(EQ_TOGGLE_ID, 0x09);
        assert_eq!(EQ_PREAMP_ID, 0x0A);
        assert_eq!(EQ_FIRST_BAND_ID, 0x0B);
        assert_eq!(EQ_LAST_BAND_ID, 0x14);

        assert_eq!(SmartVolumeMode::Normal.to_wire(), 0.0);
        assert_eq!(SmartVolumeMode::Loud.to_wire(), 1.0);
        assert_eq!(SmartVolumeMode::Night.to_wire(), 2.0);
        assert_eq!(SmartVolumeMode::from_wire(2.0), SmartVolumeMode::Night);

        // DSP write frame for EQ Band 0 (31 Hz) = +2.0 dB
        let pkt = build_dsp_write(DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID, 2.0);
        assert_eq!(pkt.len(), 65);
        assert_eq!(&pkt[..7], &[0x00, 0x5A, 0x12, 0x07, 0x01, 0x96, 0x0B]);
        assert_eq!(&pkt[7..11], &2.0f32.to_le_bytes());
    }

    #[test]
    fn test_decoder_mode_wire_values_distinct_from_smart_volume() {
        assert_eq!(DecoderMode::Full.to_wire(), 1.0);
        assert_eq!(DecoderMode::Normal.to_wire(), 2.0);
        assert_eq!(DecoderMode::Night.to_wire(), 3.0);
        assert_eq!(DecoderMode::from_wire(1.0), Some(DecoderMode::Full));
        assert_eq!(DecoderMode::from_wire(2.0), Some(DecoderMode::Normal));
        assert_eq!(DecoderMode::from_wire(3.0), Some(DecoderMode::Night));
        assert_eq!(DecoderMode::from_wire(0.0), None);
        assert_eq!(DecoderMode::from_wire(f32::NAN), None);

        // Confirm SmartVolumeMode remains independent
        assert_eq!(SmartVolumeMode::Normal.to_wire(), 0.0);
        assert_eq!(SmartVolumeMode::Loud.to_wire(), 1.0);
        assert_eq!(SmartVolumeMode::Night.to_wire(), 2.0);

        let pkts = build_decoder_mode_packets(DecoderMode::Night);
        assert_eq!(pkts.len(), 2);
        assert_eq!(&pkts[0][..7], &[0x00, 0x5A, 0x12, 0x07, 0x01, 0x97, 0x02]);
        assert_eq!(&pkts[0][7..11], &3.0f32.to_le_bytes());
    }

    #[test]
    fn test_lighting_static_rgb_uses_abgr_wire_order_and_round_trips() {
        let color = RgbColor::from_hex("#00FF88").unwrap();
        assert_eq!(color, RgbColor { r: 0x00, g: 0xFF, b: 0x88 });
        assert_eq!(color.to_hex(), "#00FF88");
        assert!(RgbColor::from_hex("€123").is_err());
        assert!(RgbColor::from_hex("12345").is_err());
        assert!(RgbColor::from_hex("GGGGGG").is_err());

        let pkts = build_lighting_color_packets(color);
        assert_eq!(pkts.len(), 4);
        // Packet 2 sets static color in ABGR order: ff [B=88] [G=FF] [R=00]
        assert_eq!(
            &pkts[2][..13],
            &[0x00, 0x5A, 0x3A, 0x09, 0x0A, 0x00, 0x03, 0x01, 0x01, 0xFF, 0x88, 0xFF, 0x00]
        );

        let ev = parse_input_events(&[
            0x5A, 0x3A, 0x09, 0x0B, 0x01, 0x00, 0x01, 0x01, 0xFF, 0x88, 0xFF, 0x00,
        ]);
        assert_eq!(ev, vec![InputEvent::LightingColor(color)]);
        assert_eq!(
            parse_input_events(&[0x5A, 0x3A, 0x02, 0x07, 0x01]),
            vec![InputEvent::LightingEnabled(true)]
        );
    }

    #[test]
    fn test_mic_boost_and_crystal_voice_builders() {
        for db in [0u8, 10, 20, 30] {
            let pkts = build_mic_boost_packets(db).unwrap();
            assert_eq!(&pkts[0][..8], &[0x00, 0x5A, 0x3C, 0x04, 0x00, 0x00, 0x02, db]);
        }
        assert!(build_mic_boost_packets(5).is_err());
        assert!(build_mic_boost_packets(40).is_err());
        assert_eq!(
            parse_input_events(&[0x5A, 0x3C, 0x04, 0x01, 0x00, 0x02, 20]),
            vec![InputEvent::MicBoostDb(20)]
        );
        assert_eq!(MicSwitch::NoiseReduction.dsp_id(), MIC_NR_TOGGLE_ID);
        assert_eq!(MicSwitch::SmartVolume.dsp_id(), MIC_SMART_VOL_ID);
        assert_eq!(MicSwitch::EchoCancellation.dsp_id(), MIC_AEC_ID);
        assert_eq!(all_recording_dsp_read_ids(), vec![0x00, 0x04, 0x05, 0x2C]);
    }
}
