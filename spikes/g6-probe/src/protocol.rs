//! G6 HID protocol codec (65-byte reports: Report ID 0x00 + 64-byte payload `5a [family] ...`).
//! Wire layouts derive from OSS captures (rusty-g6, linuxblaster_control, soundblaster-x-g6-cli).
//! Each command is tagged `verified = false` until confirmed on live hardware in Tasks 2-3.

use thiserror::Error;

pub const G6_VID: u16 = 0x041E;
pub const G6_PID: u16 = 0x3256;
pub const G6_CONTROL_INTERFACE: i32 = 4;
pub const HID_REPORT_LEN: usize = 65;
pub const G6_PACKET_PREFIX: u8 = 0x5A;

// Packet command families
pub const FAMILY_FIRMWARE: u8 = 0x07;
pub const FAMILY_DSP_READ: u8 = 0x11;
pub const FAMILY_DSP_WRITE: u8 = 0x12;
pub const FAMILY_GLOBAL_MODE: u8 = 0x26;
pub const FAMILY_OUTPUT: u8 = 0x2C;
pub const FAMILY_DEVICE_FLAGS: u8 = 0x39;
pub const FAMILY_LIGHTING: u8 = 0x3A;
pub const FAMILY_MIC_BOOST: u8 = 0x3C;
pub const FAMILY_DAC_FILTER: u8 = 0x6C;

// DSP parameter families
pub const DSP_FAMILY_RECORDING: u8 = 0x95;
pub const DSP_FAMILY_PLAYBACK: u8 = 0x96;
pub const DSP_FAMILY_DECODER: u8 = 0x97;

// Device flag bits (family 0x39)
pub const FLAG_DIRECT_MODE: u8 = 0x05;
pub const FLAG_SPDIF_OUT_DIRECT: u8 = 0x0D;

// Playback EQ IDs (family 0x96)
pub const EQ_TOGGLE_ID: u8 = 0x09;
pub const EQ_PREAMP_ID: u8 = 0x0A;
pub const EQ_FIRST_BAND_ID: u8 = 0x0B; // 31 Hz
pub const EQ_LAST_BAND_ID: u8 = 0x14; // 16 kHz

// Decoder ID (family 0x97)
pub const DECODER_MODE_ID: u8 = 0x02;

// Recording CrystalVoice IDs (family 0x95)
pub const MIC_AEC_ID: u8 = 0x00;
pub const MIC_NR_TOGGLE_ID: u8 = 0x04;
pub const MIC_NR_LEVEL_ID: u8 = 0x05;
pub const MIC_EQ_TOGGLE_ID: u8 = 0x13;
pub const MIC_SMART_VOL_ID: u8 = 0x2C;

// Global mode IDs (family 0x26)
pub const GLOBAL_MODE_SBX: u8 = 0x01;
pub const GLOBAL_MODE_SCOUT: u8 = 0x02;

#[derive(Debug, Error, PartialEq)]
pub enum ProtocolError {
    #[error("EQ gain {0} dB out of range (-12.0..=12.0)")]
    EqGainOutOfRange(f32),
    #[error("percentage {0} out of range (0..=100)")]
    PercentOutOfRange(u8),
    #[error("invalid mic boost {0} dB (expected 0, 10, 20, or 30)")]
    InvalidMicBoost(u8),
    #[error("invalid RGB hex {0:?} (expected 6 ASCII hex digits, e.g. 00FF88)")]
    InvalidRgbHex(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputTarget {
    Headphones,
    Speakers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DacFilter {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpdifOutMode {
    Off,
    Direct,
    StereoMix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecoderMode {
    Normal,
    Full,
    Night,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightingMode {
    Off,
    Static,
    Pulsate,
    Cycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SbxEffect {
    Surround,
    DialogPlus,
    SmartVolume,
    Crystalizer,
    Bass,
}

impl SbxEffect {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicSwitch {
    EchoCancellation,
    NoiseReduction,
    Equalizer,
    SmartVolume,
}

impl MicSwitch {
    pub fn dsp_id(self) -> u8 {
        match self {
            MicSwitch::EchoCancellation => MIC_AEC_ID,
            MicSwitch::NoiseReduction => MIC_NR_TOGGLE_ID,
            MicSwitch::Equalizer => MIC_EQ_TOGGLE_ID,
            MicSwitch::SmartVolume => MIC_SMART_VOL_ID,
        }
    }
}

/// Build a 65-byte HID output report: `[0x00, 0x5A, family, payload..., 0x00...]`.
pub fn build_report(family: u8, payload: &[u8]) -> [u8; HID_REPORT_LEN] {
    let mut report = [0u8; HID_REPORT_LEN];
    report[0] = 0x00; // Report ID
    report[1] = G6_PACKET_PREFIX;
    report[2] = family;
    let copy_len = payload.len().min(HID_REPORT_LEN - 3);
    report[3..3 + copy_len].copy_from_slice(&payload[..copy_len]);
    report
}

pub fn encode_eq_gain_db(db: f32) -> Result<[u8; 4], ProtocolError> {
    if !db.is_finite() || !(-12.0..=12.0).contains(&db) {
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

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_firmware_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_FIRMWARE, &[0x01, 0x02])
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_output_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_OUTPUT, &[0x01, 0x01])
}

// verified = true (2026-12-26, fw 2.1.250903.1324): hp=0x04, speakers=0x02; pushes DSP profile on switch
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

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_device_flags_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DEVICE_FLAGS, &[0x01, 0x01])
}

// verified = true (2026-12-26, fw 2.1.250903.1324): bit 5 = DirectMode; re-enumerates briefly (~600ms)
pub fn build_direct_mode_packets(enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![build_report(
        FAMILY_DEVICE_FLAGS,
        &[0x03, 0x00, FLAG_DIRECT_MODE, u8::from(enabled)],
    )]
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_dac_filter_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DAC_FILTER, &[0x01, 0x01])
}

// verified = true (2026-12-26, fw 2.1.250903.1324): all 5 filters including NOS (0x03)
pub fn build_dac_filter_packets(filter: DacFilter) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_DAC_FILTER, &[0x03, 0x00, filter.to_wire(), 0x00]),
        build_dac_filter_read(),
    ]
}

// verified = true for Off/Direct (2026-12-26, fw 2.1.250903.1324, bit 13 = 0x2000).
// Note: StereoMix has no known MI_04 HID opcode in OSS references.
pub fn build_spdif_packets(mode: SpdifOutMode) -> Vec<[u8; HID_REPORT_LEN]> {
    match mode {
        SpdifOutMode::Off => vec![build_report(
            FAMILY_DEVICE_FLAGS,
            &[0x03, 0x00, FLAG_SPDIF_OUT_DIRECT, 0x00],
        )],
        SpdifOutMode::Direct => vec![build_report(
            FAMILY_DEVICE_FLAGS,
            &[0x03, 0x00, FLAG_SPDIF_OUT_DIRECT, 0x01],
        )],
        SpdifOutMode::StereoMix => Vec::new(),
    }
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_global_mode_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_GLOBAL_MODE, &[0x03, 0x08, 0xFF, 0xFF])
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_global_mode_packets(mode: u8, enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(
            FAMILY_GLOBAL_MODE,
            &[0x05, 0x07, mode, 0x00, u8::from(enabled), 0x00],
        ),
        build_global_mode_read(),
    ]
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_dsp_read(dsp_family: u8, id: u8) -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DSP_READ, &[0x03, 0x01, dsp_family, id])
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_dsp_write(dsp_family: u8, id: u8, value: f32) -> [u8; HID_REPORT_LEN] {
    let bytes = value.to_le_bytes();
    build_report(
        FAMILY_DSP_WRITE,
        &[
            0x07, 0x01, dsp_family, id, bytes[0], bytes[1], bytes[2], bytes[3],
        ],
    )
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_dsp_write_and_read(dsp_family: u8, id: u8, value: f32) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![build_dsp_write(dsp_family, id, value), build_dsp_read(dsp_family, id)]
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_decoder_mode_packets(mode: DecoderMode) -> Vec<[u8; HID_REPORT_LEN]> {
    let val = match mode {
        DecoderMode::Full => 1.0,
        DecoderMode::Normal => 2.0,
        DecoderMode::Night => 3.0,
    };
    build_dsp_write_and_read(DSP_FAMILY_DECODER, DECODER_MODE_ID, val)
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_lighting_reads() -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x01, 0x07]),
        build_report(FAMILY_LIGHTING, &[0x06, 0x0B, 0x01, 0x00, 0x01, 0x01, 0x01]),
    ]
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_lighting_enabled_packets(enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x02, 0x06, u8::from(enabled)]),
        build_report(FAMILY_LIGHTING, &[0x01, 0x07]),
    ]
}

// verified = true (2026-12-26, fw 2.1.250903.1324; note: wire order is A B G R)
pub fn build_lighting_color_packets(r: u8, g: u8, b: u8) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x02, 0x06, 0x01]),
        build_report(FAMILY_LIGHTING, &[0x06, 0x04, 0x00, 0x03, 0x01, 0x00, 0x01]),
        build_report(
            FAMILY_LIGHTING,
            &[0x09, 0x0A, 0x00, 0x03, 0x01, 0x01, 0xFF, b, g, r],
        ),
        build_report(FAMILY_LIGHTING, &[0x06, 0x0B, 0x01, 0x00, 0x01, 0x01, 0x01]),
    ]
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_mic_boost_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_MIC_BOOST, &[0x02, 0x01, 0x00])
}

// verified = true (2026-12-26, fw 2.1.250903.1324)
pub fn build_mic_boost_packets(db: u8) -> Result<Vec<[u8; HID_REPORT_LEN]>, ProtocolError> {
    if !matches!(db, 0 | 10 | 20 | 30) {
        return Err(ProtocolError::InvalidMicBoost(db));
    }
    Ok(vec![
        build_report(FAMILY_MIC_BOOST, &[0x04, 0x00, 0x00, 0x02, db]),
        build_mic_boost_read(),
    ])
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Ack,
    Firmware(String),
    OutputChanged(OutputTarget),
    SbxModeToggled(bool),
    ScoutModeToggled(bool),
    VoiceClarityToggled(bool),
    DirectModeToggled(bool),
    SpdifDirectChanged(bool),
    DeviceFlags(u32),
    DacFilterChanged(DacFilter),
    LightingEnabled(bool),
    LightingColor { r: u8, g: u8, b: u8 },
    MicBoostDb(u8),
    DspValues(Vec<(u8, u8, f32)>),
    VolumeDeltaOrLevel(u8),
    Unknown(Vec<u8>),
}

/// Strip optional leading HID report ID `0x00`.
pub fn strip_report_id(raw: &[u8]) -> &[u8] {
    match raw {
        [0x00, rest @ ..] if !rest.is_empty() => rest,
        other => other,
    }
}

/// Parse all structured events from a single G6 input report without panicking on short/malformed data.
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
                let slice = &data[3..end];
                let trimmed = slice
                    .iter()
                    .take_while(|&&b| b != 0)
                    .copied()
                    .collect::<Vec<_>>();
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
                    vec![InputEvent::LightingColor {
                        r: abgr[3],
                        g: abgr[2],
                        b: abgr[1],
                    }]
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

/// Primary single-event parser for an input report.
/// For `0x26` global mode bitmasks, prioritizes Scout change if enabled, else SBX.
pub fn parse_input_report(raw: &[u8]) -> InputEvent {
    let events = parse_input_events(raw);
    if events.len() == 3 {
        if let InputEvent::ScoutModeToggled(true) = events[1] {
            return events[1].clone();
        }
        if let InputEvent::SbxModeToggled(_) = events[0] {
            return events[0].clone();
        }
    }
    events
        .into_iter()
        .next()
        .unwrap_or_else(|| InputEvent::Unknown(strip_report_id(raw).to_vec()))
}

pub fn format_hex(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .rposition(|&b| b != 0)
        .map_or(0, |last| last + 1);
    let shown = end.max(4.min(bytes.len()));
    bytes[..shown]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_rgb_hex(input: &str) -> Result<(u8, u8, u8), ProtocolError> {
    let trimmed = input.trim_start_matches('#');
    if !trimmed.is_ascii() || trimmed.len() != 6 {
        return Err(ProtocolError::InvalidRgbHex(input.to_string()));
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16)
        .map_err(|_| ProtocolError::InvalidRgbHex(input.to_string()))?;
    let g = u8::from_str_radix(&trimmed[2..4], 16)
        .map_err(|_| ProtocolError::InvalidRgbHex(input.to_string()))?;
    let b = u8::from_str_radix(&trimmed[4..6], 16)
        .map_err(|_| ProtocolError::InvalidRgbHex(input.to_string()))?;
    Ok((r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_rgb_hex_rejects_non_ascii_without_panicking() {
        assert_eq!(parse_rgb_hex("#00FF88").unwrap(), (0x00, 0xFF, 0x88));
        assert_eq!(parse_rgb_hex("FFFFFF").unwrap(), (0xFF, 0xFF, 0xFF));
        assert!(parse_rgb_hex("€123").is_err());
        assert!(parse_rgb_hex("GGGGGG").is_err());
        assert!(parse_rgb_hex("123").is_err());
    }

    #[test]
    fn test_parse_input_report_handles_short_and_unknown_frames() {
        assert_eq!(parse_input_report(&[]), InputEvent::Unknown(vec![]));
        assert_eq!(parse_input_report(&[0x00]), InputEvent::Unknown(vec![0x00]));
        assert_eq!(
            parse_input_report(&[0x5A, 0xFE, 0x01]),
            InputEvent::Unknown(vec![0x5A, 0xFE, 0x01])
        );

        // Leading 0x00 report ID should be stripped transparently
        assert_eq!(
            parse_input_report(&[0x00, 0x5A, 0x2C, 0x05, 0x01, 0x02, 0x00, 0x00]),
            InputEvent::OutputChanged(OutputTarget::Speakers)
        );
        assert_eq!(
            parse_input_report(&[0x5A, 0x2C, 0x05, 0x01, 0x04]),
            InputEvent::OutputChanged(OutputTarget::Headphones)
        );
        // Device flags: DirectMode (bit 5 = 0x20), SpdifOutDirect (bit 13 = 0x2000)
        assert_eq!(
            parse_input_report(&[0x5A, 0x39, 0x05, 0x01, 0x20, 0x00, 0x00, 0x00]),
            InputEvent::DeviceFlags(0x20)
        );
        // Global mode bitmask: bit 1 = Scout
        assert_eq!(
            parse_input_report(&[0x5A, 0x26, 0x0B, 0x08, 0xFF, 0xFF, 0x02]),
            InputEvent::ScoutModeToggled(true)
        );
        // DAC filter: 0x04 = FastLinear
        assert_eq!(
            parse_input_report(&[0x5A, 0x6C, 0x03, 0x01, 0x04, 0x00]),
            InputEvent::DacFilterChanged(DacFilter::FastLinear)
        );
        // Single DSP report: 96:07 = 1.0 (Crystalizer on)
        assert_eq!(
            parse_input_report(&[0x5A, 0x11, 0x08, 0x01, 0x00, 0x96, 0x07, 0x00, 0x00, 0x80, 0x3F]),
            InputEvent::DspValues(vec![(0x96, 0x07, 1.0)])
        );
    }

    #[test]
    fn test_encode_clamps_and_rejects_out_of_range() {
        assert!(encode_eq_gain_db(-12.5).is_err());
        assert!(encode_eq_gain_db(12.5).is_err());
        assert!(encode_eq_gain_db(f32::NAN).is_err());
        assert!(encode_percent(101).is_err());

        assert_eq!(encode_eq_gain_db(0.0).unwrap(), 0.0f32.to_le_bytes());
        assert_eq!(encode_eq_gain_db(2.5).unwrap(), 2.5f32.to_le_bytes());
        assert_eq!(encode_percent(0).unwrap(), 0.0f32.to_le_bytes());
        assert_eq!(encode_percent(50).unwrap(), 0.5f32.to_le_bytes());
        assert_eq!(encode_percent(100).unwrap(), 1.0f32.to_le_bytes());
    }

    #[test]
    fn test_output_and_direct_packets_are_65_bytes_with_report_id_zero() {
        for pkt in build_output_packets(OutputTarget::Headphones)
            .into_iter()
            .chain(build_output_packets(OutputTarget::Speakers))
            .chain(build_direct_mode_packets(true))
            .chain(build_direct_mode_packets(false))
        {
            assert_eq!(pkt.len(), 65);
            assert_eq!(pkt[0], 0x00);
            assert_eq!(pkt[1], 0x5A);
        }

        let spk = build_output_packets(OutputTarget::Speakers);
        assert_eq!(&spk[0][..6], &[0x00, 0x5A, 0x2C, 0x05, 0x00, 0x02]);
        let direct = build_direct_mode_packets(true);
        assert_eq!(&direct[0][..7], &[0x00, 0x5A, 0x39, 0x03, 0x00, 0x05, 0x01]);
    }
}
