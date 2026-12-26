//! DSP, periphery, and simultaneous `SBX + 10-band EQ` hardware probe.

use crate::hid_transport::{G6HidDevice, TransportError};
use crate::protocol::{
    build_dsp_read, build_dsp_write, build_global_mode_packets, build_global_mode_read,
    parse_input_events, DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID, EQ_TOGGLE_ID, GLOBAL_MODE_SBX,
    HID_REPORT_LEN, SbxEffect,
};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct CapabilityEntry {
    pub feature: String,
    pub status: String,
    pub notes: String,
}

fn send_read(
    dev: &dyn G6HidDevice,
    pkt: &[u8; HID_REPORT_LEN],
) -> Result<Vec<crate::protocol::InputEvent>, TransportError> {
    dev.write_report(pkt)?;
    let mut events = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) {
        match dev.read_report(100)? {
            Some(buf) => {
                let parsed = parse_input_events(&buf);
                let ack_only = parsed.len() == 1
                    && matches!(parsed[0], crate::protocol::InputEvent::Ack);
                events.extend(parsed);
                if !ack_only {
                    break;
                }
            }
            None => break,
        }
    }
    Ok(events)
}

fn send_wait_matching<T, F>(
    dev: &dyn G6HidDevice,
    pkt: &[u8; HID_REPORT_LEN],
    mut matcher: F,
) -> Result<Option<T>, TransportError>
where
    F: FnMut(&crate::protocol::InputEvent) -> Option<T>,
{
    dev.write_report(pkt)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) {
        match dev.read_report(100)? {
            Some(buf) => {
                for ev in parse_input_events(&buf) {
                    if let Some(found) = matcher(&ev) {
                        return Ok(Some(found));
                    }
                }
            }
            None => break,
        }
    }
    Ok(None)
}

fn read_dsp_f32(dev: &dyn G6HidDevice, family: u8, id: u8) -> Result<Option<f32>, TransportError> {
    send_wait_matching(dev, &build_dsp_read(family, id), |ev| {
        if let crate::protocol::InputEvent::DspValues(vals) = ev {
            for &(fam, param, val) in vals {
                if fam == family && param == id {
                    return Some(val);
                }
            }
        }
        None
    })
}

fn read_sbx_master(dev: &dyn G6HidDevice) -> Result<Option<bool>, TransportError> {
    send_wait_matching(dev, &build_global_mode_read(), |ev| {
        if let crate::protocol::InputEvent::SbxModeToggled(on) = *ev {
            return Some(on);
        }
        None
    })
}

/// Probe whether G6 firmware keeps SBX (master + Crystalizer) and 10-band EQ active simultaneously.
/// Never sends an opposing disable frame between enabling SBX and EQ.
/// When `restore == true`, restores the snapshotted baseline values after probing.
pub fn probe_sbx_and_eq(
    dev: &dyn G6HidDevice,
    restore: bool,
) -> Result<Vec<CapabilityEntry>, TransportError> {
    let cryst_toggle = SbxEffect::Crystalizer.toggle_id();
    let cryst_level = SbxEffect::Crystalizer.level_id();

    // 1. Snapshot baseline
    let orig_sbx = read_sbx_master(dev)?;
    let orig_cryst_on = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, cryst_toggle)?;
    let orig_cryst_lvl = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, cryst_level)?;
    let orig_eq_on = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, EQ_TOGGLE_ID)?;
    let orig_eq_b0 = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID)?;

    // 2. Enable SBX master + Crystalizer 50%
    let sbx_on_pkts = build_global_mode_packets(GLOBAL_MODE_SBX, true);
    let _ = send_read(dev, &sbx_on_pkts[0])?;
    let _ = send_read(dev, &build_dsp_write(DSP_FAMILY_PLAYBACK, cryst_toggle, 1.0))?;
    let _ = send_read(dev, &build_dsp_write(DSP_FAMILY_PLAYBACK, cryst_level, 0.5))?;

    // 3. Enable 10-band EQ + set Band 0 (31 Hz) to +2.0 dB without disabling SBX
    let _ = send_read(dev, &build_dsp_write(DSP_FAMILY_PLAYBACK, EQ_TOGGLE_ID, 1.0))?;
    let _ = send_read(dev, &build_dsp_write(DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID, 2.0))?;

    // 4. Read back all parameters to check coexistence
    let got_sbx = read_sbx_master(dev)?;
    let got_cryst_on = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, cryst_toggle)?;
    let got_cryst_lvl = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, cryst_level)?;
    let got_eq_on = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, EQ_TOGGLE_ID)?;
    let got_eq_b0 = read_dsp_f32(dev, DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID)?;

    let sbx_active = got_sbx == Some(true)
        && got_cryst_on.is_some_and(|v| v > 0.5);
    let eq_active = got_eq_on.is_some_and(|v| v > 0.5)
        && got_eq_b0.is_some_and(|v| (v - 2.0).abs() < 0.05);

    let simultaneous_status = if sbx_active && eq_active {
        "supported"
    } else if sbx_active || eq_active {
        "firmware-exclusive"
    } else {
        "unsupported"
    };

    let entries = vec![
        CapabilityEntry {
            feature: "sbx_master_and_crystalizer".to_string(),
            status: if sbx_active { "supported" } else { "unsupported" }.to_string(),
            notes: format!(
                "master={got_sbx:?}, crystalizer_on={got_cryst_on:?}, crystalizer_level={got_cryst_lvl:?}"
            ),
        },
        CapabilityEntry {
            feature: "eq_10band_toggle_and_band0".to_string(),
            status: if eq_active { "supported" } else { "unsupported" }.to_string(),
            notes: format!("eq_on={got_eq_on:?}, band0_db={got_eq_b0:?}"),
        },
        CapabilityEntry {
            feature: "sbx_plus_eq_simultaneous".to_string(),
            status: simultaneous_status.to_string(),
            notes: format!(
                "baseline(sbx={orig_sbx:?}, cryst_on={orig_cryst_on:?}, eq_on={orig_eq_on:?}, b0={orig_eq_b0:?}) -> probe(sbx_active={sbx_active}, eq_active={eq_active})"
            ),
        },
    ];

    // 5. Restore baseline (falls back to safe defaults if snapshot reads returned None)
    if restore {
        let restore_b0 = orig_eq_b0.unwrap_or(0.0);
        let restore_eq_on = orig_eq_on.unwrap_or(0.0);
        let restore_cryst_lvl = orig_cryst_lvl.unwrap_or(0.0);
        let restore_cryst_on = orig_cryst_on.unwrap_or(0.0);
        let restore_sbx_on = orig_sbx.unwrap_or(false);

        let _ = send_read(
            dev,
            &build_dsp_write(DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID, restore_b0),
        )?;
        let _ = send_read(
            dev,
            &build_dsp_write(DSP_FAMILY_PLAYBACK, EQ_TOGGLE_ID, restore_eq_on),
        )?;
        let _ = send_read(
            dev,
            &build_dsp_write(DSP_FAMILY_PLAYBACK, cryst_level, restore_cryst_lvl),
        )?;
        let _ = send_read(
            dev,
            &build_dsp_write(DSP_FAMILY_PLAYBACK, cryst_toggle, restore_cryst_on),
        )?;
        let restore_sbx = build_global_mode_packets(GLOBAL_MODE_SBX, restore_sbx_on);
        let _ = send_read(dev, &restore_sbx[0])?;
    }

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        DSP_FAMILY_PLAYBACK, EQ_FIRST_BAND_ID, EQ_TOGGLE_ID, FAMILY_DSP_WRITE, FAMILY_GLOBAL_MODE,
        GLOBAL_MODE_SBX,
    };
    use std::cell::RefCell;

    struct MockHid {
        writes: RefCell<Vec<[u8; HID_REPORT_LEN]>>,
    }

    impl MockHid {
        fn new() -> Self {
            Self {
                writes: RefCell::new(Vec::new()),
            }
        }
    }

    impl G6HidDevice for MockHid {
        fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), TransportError> {
            self.writes.borrow_mut().push(*data);
            Ok(())
        }

        fn read_report(&self, _timeout_ms: i32) -> Result<Option<Vec<u8>>, TransportError> {
            Ok(None)
        }
    }

    #[test]
    fn test_read_dsp_skips_stale_and_unsolicited_packets() {
        use std::collections::VecDeque;

        struct QueueHid {
            replies: RefCell<VecDeque<Vec<u8>>>,
        }

        impl G6HidDevice for QueueHid {
            fn write_report(&self, _data: &[u8; HID_REPORT_LEN]) -> Result<(), TransportError> {
                Ok(())
            }

            fn read_report(&self, _timeout_ms: i32) -> Result<Option<Vec<u8>>, TransportError> {
                Ok(self.replies.borrow_mut().pop_front())
            }
        }

        let dev = QueueHid {
            replies: RefCell::new(VecDeque::from([
                vec![0x5A, 0x02, 0x0A, 0x12],
                vec![0x5A, 0x6E, 0x02, 0x01],
                vec![
                    0x5A, 0x11, 0x08, 0x01, 0x00, 0x96, 0x04, 0x00, 0x00, 0x00, 0x00,
                ],
                vec![
                    0x5A, 0x11, 0x08, 0x01, 0x00, 0x96, 0x09, 0x00, 0x00, 0x80, 0x3F,
                ],
            ])),
        };

        assert_eq!(read_dsp_f32(&dev, DSP_FAMILY_PLAYBACK, EQ_TOGGLE_ID).unwrap(), Some(1.0));
    }

    #[test]
    fn test_probe_sbx_and_eq_sends_both_and_restores() {
        let mock_no_restore = MockHid::new();
        let _ = probe_sbx_and_eq(&mock_no_restore, false).unwrap();

        let mock = MockHid::new();
        let entries = probe_sbx_and_eq(&mock, true).unwrap();
        assert!(!entries.is_empty());

        let writes = mock.writes.borrow();
        let writes_no_restore = mock_no_restore.writes.borrow();
        let has_sbx_on = writes
            .iter()
            .any(|p| p[2] == FAMILY_GLOBAL_MODE && p[5] == GLOBAL_MODE_SBX && p[7] == 0x01);
        let has_eq_on = writes.iter().any(|p| {
            p[2] == FAMILY_DSP_WRITE
                && p[5] == DSP_FAMILY_PLAYBACK
                && p[6] == EQ_TOGGLE_ID
                && f32::from_le_bytes([p[7], p[8], p[9], p[10]]) == 1.0
        });
        let has_eq_band = writes.iter().any(|p| {
            p[2] == FAMILY_DSP_WRITE
                && p[5] == DSP_FAMILY_PLAYBACK
                && p[6] == EQ_FIRST_BAND_ID
        });
        let has_sbx_disable_before_eq = {
            let eq_idx = writes.iter().position(|p| {
                p[2] == FAMILY_DSP_WRITE
                    && p[5] == DSP_FAMILY_PLAYBACK
                    && p[6] == EQ_TOGGLE_ID
                    && f32::from_le_bytes([p[7], p[8], p[9], p[10]]) == 1.0
            });
            eq_idx.is_some_and(|idx| {
                writes[..idx].iter().any(|p| {
                    p[2] == FAMILY_GLOBAL_MODE && p[5] == GLOBAL_MODE_SBX && p[7] == 0x00
                })
            })
        };

        assert!(has_sbx_on, "expected SBX enable write");
        assert!(has_eq_on, "expected EQ enable write");
        assert!(has_eq_band, "expected EQ band 0 write");
        assert!(
            !has_sbx_disable_before_eq,
            "must not disable SBX before enabling EQ"
        );
        assert!(
            writes.len() == writes_no_restore.len() + 5,
            "expected restore=true to append 5 baseline restore writes (got {} vs {})",
            writes.len(),
            writes_no_restore.len()
        );
    }
}
