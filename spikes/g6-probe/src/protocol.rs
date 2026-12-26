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

// verified = false: pending Task 2 live check
pub fn build_firmware_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_FIRMWARE, &[0x01, 0x02])
}

// verified = false: pending Task 2 live check
pub fn build_output_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_OUTPUT, &[0x01, 0x01])
}

// verified = false: pending Task 2 live check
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

// verified = false: pending Task 2 live check
pub fn build_device_flags_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DEVICE_FLAGS, &[0x01, 0x01])
}

// verified = false: pending Task 2 live check (note: G6 re-enumerates on USB after write)
pub fn build_direct_mode_packets(enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![build_report(
        FAMILY_DEVICE_FLAGS,
        &[0x03, 0x00, FLAG_DIRECT_MODE, u8::from(enabled)],
    )]
}

// verified = false: pending Task 2 live check
pub fn build_dac_filter_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DAC_FILTER, &[0x01, 0x01])
}

// verified = false: pending Task 2 live check
pub fn build_dac_filter_packets(filter: DacFilter) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_DAC_FILTER, &[0x03, 0x00, filter.to_wire(), 0x00]),
        build_dac_filter_read(),
    ]
}

// verified = false: pending Task 2 live check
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

// verified = false: pending Task 3 live check
pub fn build_global_mode_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_GLOBAL_MODE, &[0x03, 0x08, 0xFF, 0xFF])
}

// verified = false: pending Task 3 live check
pub fn build_global_mode_packets(mode: u8, enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(
            FAMILY_GLOBAL_MODE,
            &[0x05, 0x07, mode, 0x00, u8::from(enabled), 0x00],
        ),
        build_global_mode_read(),
    ]
}

// verified = false: pending Task 3 live check
pub fn build_dsp_read(dsp_family: u8, id: u8) -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_DSP_READ, &[0x03, 0x01, dsp_family, id])
}

// verified = false: pending Task 3 live check
pub fn build_dsp_write(dsp_family: u8, id: u8, value: f32) -> [u8; HID_REPORT_LEN] {
    let bytes = value.to_le_bytes();
    build_report(
        FAMILY_DSP_WRITE,
        &[
            0x07, 0x01, dsp_family, id, bytes[0], bytes[1], bytes[2], bytes[3],
        ],
    )
}

// verified = false: pending Task 3 live check
pub fn build_dsp_write_and_read(dsp_family: u8, id: u8, value: f32) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![build_dsp_write(dsp_family, id, value), build_dsp_read(dsp_family, id)]
}

// verified = false: pending Task 3 live check
pub fn build_decoder_mode_packets(mode: DecoderMode) -> Vec<[u8; HID_REPORT_LEN]> {
    let val = match mode {
        DecoderMode::Full => 1.0,
        DecoderMode::Normal => 2.0,
        DecoderMode::Night => 3.0,
    };
    build_dsp_write_and_read(DSP_FAMILY_DECODER, DECODER_MODE_ID, val)
}

// verified = false: pending Task 3 live check
pub fn build_lighting_reads() -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x01, 0x07]),
        build_report(FAMILY_LIGHTING, &[0x06, 0x0B, 0x01, 0x00, 0x01, 0x01, 0x01]),
    ]
}

// verified = false: pending Task 3 live check
pub fn build_lighting_enabled_packets(enabled: bool) -> Vec<[u8; HID_REPORT_LEN]> {
    vec![
        build_report(FAMILY_LIGHTING, &[0x02, 0x06, u8::from(enabled)]),
        build_report(FAMILY_LIGHTING, &[0x01, 0x07]),
    ]
}

// verified = false: pending Task 3 live check (note: wire order is A B G R)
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

// verified = false: pending Task 3 live check
pub fn build_mic_boost_read() -> [u8; HID_REPORT_LEN] {
    build_report(FAMILY_MIC_BOOST, &[0x02, 0x01, 0x00])
}

// verified = false: pending Task 3 live check
pub fn build_mic_boost_packets(db: u8) -> Result<Vec<[u8; HID_REPORT_LEN]>, ProtocolError> {
    if !matches!(db, 0 | 10 | 20 | 30) {
        return Err(ProtocolError::InvalidMicBoost(db));
    }
    Ok(vec![
        build_report(FAMILY_MIC_BOOST, &[0x04, 0x00, 0x00, 0x02, db]),
        build_mic_boost_read(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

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
