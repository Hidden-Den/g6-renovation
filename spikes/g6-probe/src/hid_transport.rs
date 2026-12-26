//! HID transport abstraction and strict MI_04 interface selector.

use crate::protocol::{G6_CONTROL_INTERFACE, G6_PID, G6_VID, HID_REPORT_LEN};
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidCandidate {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: i32,
    pub usage_page: u16,
    pub path: String,
}

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("G6 control interface MI_04 (vendor-defined usage page) not found")]
    ControlInterfaceNotFound,
    #[error("HID error: {0}")]
    Hid(String),
}

/// Strictly select the G6 vendor-defined control interface (`VID 0x041E`, `PID 0x3256`, `MI_04`).
/// Rejects `MI_03` consumer control and unrelated devices.
pub fn select_g6_control_path(candidates: &[HidCandidate]) -> Result<String, TransportError> {
    candidates
        .iter()
        .find(|c| {
            c.vendor_id == G6_VID
                && c.product_id == G6_PID
                && c.interface_number == G6_CONTROL_INTERFACE
                && c.usage_page >= 0xFF00
        })
        .map(|c| c.path.clone())
        .ok_or(TransportError::ControlInterfaceNotFound)
}

pub trait G6HidDevice {
    fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), TransportError>;
    fn read_report(&self, timeout_ms: i32) -> Result<Option<Vec<u8>>, TransportError>;
}

pub struct HidApiTransport {
    device: HidDevice,
    pub path: String,
}

impl HidApiTransport {
    pub fn enumerate_g6_candidates() -> Result<Vec<HidCandidate>, TransportError> {
        let api = HidApi::new().map_err(|e| TransportError::Hid(e.to_string()))?;
        let mut out = Vec::new();
        for info in api.device_list() {
            if info.vendor_id() == G6_VID && info.product_id() == G6_PID {
                out.push(HidCandidate {
                    vendor_id: info.vendor_id(),
                    product_id: info.product_id(),
                    interface_number: info.interface_number(),
                    usage_page: info.usage_page(),
                    path: info.path().to_string_lossy().into_owned(),
                });
            }
        }
        Ok(out)
    }

    pub fn open_g6() -> Result<Self, TransportError> {
        let api = HidApi::new().map_err(|e| TransportError::Hid(e.to_string()))?;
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
        let c_path = CString::new(path.as_str()).map_err(|e| TransportError::Hid(e.to_string()))?;
        let device = api
            .open_path(&c_path)
            .map_err(|e| TransportError::Hid(e.to_string()))?;
        Ok(Self { device, path })
    }

    pub fn device_strings(&self) -> (String, String, String) {
        let mfg = self
            .device
            .get_manufacturer_string()
            .ok()
            .flatten()
            .unwrap_or_else(|| "Unknown".to_string());
        let prod = self
            .device
            .get_product_string()
            .ok()
            .flatten()
            .unwrap_or_else(|| "Unknown".to_string());
        let serial = self
            .device
            .get_serial_number_string()
            .ok()
            .flatten()
            .unwrap_or_else(|| "Unknown".to_string());
        (mfg, prod, serial)
    }
}

impl G6HidDevice for HidApiTransport {
    fn write_report(&self, data: &[u8; HID_REPORT_LEN]) -> Result<(), TransportError> {
        self.device
            .write(data)
            .map_err(|e| TransportError::Hid(e.to_string()))?;
        Ok(())
    }

    fn read_report(&self, timeout_ms: i32) -> Result<Option<Vec<u8>>, TransportError> {
        let mut buf = [0u8; HID_REPORT_LEN];
        let n = self
            .device
            .read_timeout(&mut buf, timeout_ms)
            .map_err(|e| TransportError::Hid(e.to_string()))?;
        if n == 0 {
            return Ok(None);
        }
        Ok(Some(buf[..n].to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{G6_PID, G6_VID};

    #[test]
    fn test_select_control_path_rejects_mi03_and_picks_mi04() {
        let mi03 = HidCandidate {
            vendor_id: G6_VID,
            product_id: G6_PID,
            interface_number: 3,
            usage_page: 0x000C,
            path: r"\\?\hid#vid_041e&pid_3256&mi_03#a".to_string(),
        };
        let mi04 = HidCandidate {
            vendor_id: G6_VID,
            product_id: G6_PID,
            interface_number: 4,
            usage_page: 0xFF00,
            path: r"\\?\hid#vid_041e&pid_3256&mi_04#a".to_string(),
        };
        let other = HidCandidate {
            vendor_id: 0x1234,
            product_id: 0x5678,
            interface_number: 4,
            usage_page: 0xFF00,
            path: r"\\?\hid#vid_1234&pid_5678&mi_04#a".to_string(),
        };

        let picked = select_g6_control_path(&[other.clone(), mi03.clone(), mi04.clone()]).unwrap();
        assert_eq!(picked, mi04.path);

        let err = select_g6_control_path(&[other, mi03]).unwrap_err();
        assert!(matches!(err, TransportError::ControlInterfaceNotFound));
    }
}
