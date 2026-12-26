//! Verified Creative Sound BlasterX G6 MI_04 HID protocol codec (65-byte reports).

use serde::{Deserialize, Serialize};

pub const G6_VID: u16 = 0x041E;
pub const G6_PID: u16 = 0x3256;
pub const G6_CONTROL_INTERFACE: i32 = 4;
pub const HID_REPORT_LEN: usize = 65;
pub const G6_PACKET_PREFIX: u8 = 0x5A;

pub const FAMILY_FIRMWARE: u8 = 0x07;
pub const FAMILY_DSP_READ: u8 = 0x11;
pub const FAMILY_GLOBAL_MODE: u8 = 0x26;
pub const FAMILY_OUTPUT: u8 = 0x2C;
pub const FAMILY_DEVICE_FLAGS: u8 = 0x39;
pub const FAMILY_DAC_FILTER: u8 = 0x6C;

pub const FLAG_DIRECT_MODE: u8 = 0x05;
pub const FLAG_SPDIF_OUT_DIRECT: u8 = 0x0D;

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
}
