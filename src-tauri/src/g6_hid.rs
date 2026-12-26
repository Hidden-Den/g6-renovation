//! Dedicated G6 MI_04 HID worker with bidirectional listener and USB re-enumeration recovery.

use crate::protocol::{
    build_dac_filter_packets, build_dac_filter_read, build_device_flags_read,
    build_direct_mode_packet, build_firmware_read, build_global_mode_read, build_output_packets,
    build_output_read, build_spdif_direct_packet, decode_device_flags, parse_input_events,
    DacFilter, InputEvent, OutputTarget, SpdifOutMode, G6_CONTROL_INTERFACE, G6_PID, G6_VID,
    HID_REPORT_LEN,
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
    #[error("G6 worker thread stopped")]
    WorkerClosed,
    #[error("Timed out waiting for G6 HID reply")]
    ResponseTimeout,
    #[error("G6 did not reconnect after USB re-enumeration")]
    ReenumerationTimeout,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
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

pub fn apply_input_events(snapshot: &mut HidSnapshot, events: &[InputEvent]) -> bool {
    let mut changed = false;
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
            InputEvent::SbxModeToggled(v) if snapshot.sbx_active != *v => {
                snapshot.sbx_active = *v;
                changed = true;
            }
            InputEvent::ScoutModeToggled(v) if snapshot.scout_active != *v => {
                snapshot.scout_active = *v;
                changed = true;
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
            None => {}
        }
    }
    if require_match && !matched {
        return Err(HidError::ResponseTimeout);
    }
    Ok(())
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
        let (tx, rx) = mpsc::channel::<WorkerRequest>();
        let _ = thread::Builder::new()
            .name("g6-hid-worker".to_string())
            .spawn(move || run_worker(Box::new(RealHidOpener), rx, on_change));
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
}
