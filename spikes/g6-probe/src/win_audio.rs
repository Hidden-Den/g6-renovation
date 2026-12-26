//! Windows Core Audio / MMDevice / WASAPI / IPolicyConfig probe.

use serde::Serialize;
use std::ffi::c_void;
use std::ptr;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{E_ACCESSDENIED, RPC_E_CHANGED_MODE};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eRender, EDataFlow, IAudioClient, IAudioRenderClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_E_UNSUPPORTED_FORMAT,
    AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows_core::{interface, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR};

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self, device_id: PCWSTR, format: *mut *mut WAVEFORMATEX) -> HRESULT;
    fn get_device_format(
        &self,
        device_id: PCWSTR,
        default: i32,
        format: *mut *mut WAVEFORMATEX,
    ) -> HRESULT;
    fn reset_device_format(&self, device_id: PCWSTR) -> HRESULT;
    fn set_device_format(
        &self,
        device_id: PCWSTR,
        endpoint_format: *const WAVEFORMATEX,
        mix_format: *const WAVEFORMATEX,
    ) -> HRESULT;
    fn get_processing_period(
        &self,
        device_id: PCWSTR,
        default: i32,
        default_period: *mut i64,
        min_period: *mut i64,
    ) -> HRESULT;
    fn set_processing_period(&self, device_id: PCWSTR, period: *const i64) -> HRESULT;
    fn get_share_mode(&self, device_id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn set_share_mode(&self, device_id: PCWSTR, mode: *const c_void) -> HRESULT;
    fn get_property_value(
        &self,
        device_id: PCWSTR,
        fx_store: i32,
        key: *const c_void,
        value: *mut c_void,
    ) -> HRESULT;
    fn set_property_value(
        &self,
        device_id: PCWSTR,
        fx_store: i32,
        key: *const c_void,
        value: *const c_void,
    ) -> HRESULT;
    fn set_default_endpoint(&self, device_id: PCWSTR, role: u32) -> HRESULT;
    fn set_endpoint_visibility(&self, device_id: PCWSTR, visible: i32) -> HRESULT;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AudioEndpointCandidate {
    pub id: String,
    pub friendly_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PolicyErrorKind {
    AccessDeniedRequiresElevation,
    UnsupportedFormat,
    Other(i32),
}

#[derive(Debug, Clone, Serialize)]
pub struct FormatProbeResult {
    pub label: String,
    pub ok: bool,
    pub hresult: Option<String>,
    pub error_kind: Option<PolicyErrorKind>,
    pub requires_elevation: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FormatSnapshot {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub valid_bits_per_sample: Option<u16>,
    pub channel_mask: Option<u32>,
    pub format_tag: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioProbeReport {
    pub render_endpoints: Vec<AudioEndpointCandidate>,
    pub capture_endpoints: Vec<AudioEndpointCandidate>,
    pub g6_render_endpoint: Option<AudioEndpointCandidate>,
    pub master_volume_scalar: Option<f32>,
    pub muted: Option<bool>,
    pub channel_count: Option<u32>,
    pub channel_volumes: Vec<f32>,
    pub current_format: Option<FormatSnapshot>,
    pub format_tests: Vec<FormatProbeResult>,
    pub original_format_restored: bool,
    pub notes: Vec<String>,
}

pub fn match_g6_endpoint(candidates: &[AudioEndpointCandidate]) -> Option<&AudioEndpointCandidate> {
    candidates.iter().find(|c| {
        let id_low = c.id.to_ascii_lowercase();
        let name_low = c.friendly_name.to_ascii_lowercase();
        id_low.contains("vid_041e&pid_3256")
            || name_low.contains("sound blasterx g6")
            || name_low.contains("sound blaster g6")
    })
}

pub fn classify_policy_error(hresult: i32) -> PolicyErrorKind {
    if hresult == E_ACCESSDENIED.0 {
        PolicyErrorKind::AccessDeniedRequiresElevation
    } else if hresult == AUDCLNT_E_UNSUPPORTED_FORMAT.0 {
        PolicyErrorKind::UnsupportedFormat
    } else {
        PolicyErrorKind::Other(hresult)
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(format!("CoInitializeEx failed: 0x{:08X}", hr.0 as u32))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

unsafe fn enumerate_flow(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> Result<Vec<(AudioEndpointCandidate, IMMDevice)>, String> {
    let collection = enumerator
        .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
        .map_err(|e| format!("EnumAudioEndpoints failed: {e}"))?;
    let count = collection
        .GetCount()
        .map_err(|e| format!("GetCount failed: {e}"))?;
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let dev = collection
            .Item(i)
            .map_err(|e| format!("Item({i}) failed: {e}"))?;
        let id_pwstr = dev
            .GetId()
            .map_err(|e| format!("GetId({i}) failed: {e}"))?;
        let id = id_pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id_pwstr.0 as *const c_void));

        let friendly_name = match dev.OpenPropertyStore(STGM_READ) {
            Ok(store) => match store.GetValue(&PKEY_Device_FriendlyName) {
                Ok(prop) => match PropVariantToStringAlloc(&prop) {
                    Ok(pw) => {
                        let s = pw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(pw.0 as *const c_void));
                        s
                    }
                    Err(_) => String::new(),
                },
                Err(_) => String::new(),
            },
            Err(_) => String::new(),
        };

        out.push((AudioEndpointCandidate { id, friendly_name }, dev));
    }
    Ok(out)
}

unsafe fn read_format_bytes(fmt: *const WAVEFORMATEX) -> (Vec<u8>, FormatSnapshot) {
    let base = *fmt;
    let total_size = std::mem::size_of::<WAVEFORMATEX>() + usize::from(base.cbSize);
    let bytes = std::slice::from_raw_parts(fmt as *const u8, total_size).to_vec();

    let (valid_bits, channel_mask) = if base.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16
        && total_size >= std::mem::size_of::<WAVEFORMATEXTENSIBLE>()
    {
        let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
        (
            Some(ext.Samples.wValidBitsPerSample),
            Some(ext.dwChannelMask),
        )
    } else {
        (None, None)
    };

    let snap = FormatSnapshot {
        channels: base.nChannels,
        sample_rate: base.nSamplesPerSec,
        bits_per_sample: base.wBitsPerSample,
        valid_bits_per_sample: valid_bits,
        channel_mask,
        format_tag: base.wFormatTag,
    };
    (bytes, snap)
}

fn build_pcm_extensible(
    channels: u16,
    sample_rate: u32,
    container_bits: u16,
    valid_bits: u16,
    channel_mask: u32,
) -> WAVEFORMATEXTENSIBLE {
    let block_align = channels * (container_bits / 8);
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: channels,
            nSamplesPerSec: sample_rate,
            nAvgBytesPerSec: sample_rate * u32::from(block_align),
            nBlockAlign: block_align,
            wBitsPerSample: container_bits,
            cbSize: 22,
        },
        Samples: windows::Win32::Media::Audio::WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: valid_bits,
        },
        dwChannelMask: channel_mask,
        SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
    }
}

pub fn run_audio_probe(play_test_tone: bool) -> Result<AudioProbeReport, String> {
    let _com = ComGuard::init()?;
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("CoCreateInstance(MMDeviceEnumerator) failed: {e}"))?;

    let render_all = unsafe { enumerate_flow(&enumerator, eRender)? };
    let capture_all = unsafe { enumerate_flow(&enumerator, eCapture)? };

    let render_endpoints: Vec<_> = render_all.iter().map(|(c, _)| c.clone()).collect();
    let capture_endpoints: Vec<_> = capture_all.iter().map(|(c, _)| c.clone()).collect();
    let g6_render = match_g6_endpoint(&render_endpoints).cloned();

    let mut report = AudioProbeReport {
        render_endpoints,
        capture_endpoints,
        g6_render_endpoint: g6_render.clone(),
        master_volume_scalar: None,
        muted: None,
        channel_count: None,
        channel_volumes: Vec::new(),
        current_format: None,
        format_tests: Vec::new(),
        original_format_restored: false,
        notes: Vec::new(),
    };

    let Some(g6_cand) = g6_render else {
        report
            .notes
            .push("No active G6 render endpoint found".to_string());
        return Ok(report);
    };
    let g6_dev = &render_all
        .iter()
        .find(|(c, _)| c.id == g6_cand.id)
        .unwrap()
        .1;

    // 1. Volume / Mute / L-R Balance via IAudioEndpointVolume
    unsafe {
        match g6_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            Ok(vol) => {
                report.master_volume_scalar = vol.GetMasterVolumeLevelScalar().ok();
                report.muted = vol.GetMute().ok().map(|b| b.as_bool());
                if let Ok(ch_count) = vol.GetChannelCount() {
                    report.channel_count = Some(ch_count);
                    for ch in 0..ch_count {
                        if let Ok(lvl) = vol.GetChannelVolumeLevelScalar(ch) {
                            report.channel_volumes.push(lvl);
                        }
                    }
                }
            }
            Err(e) => report
                .notes
                .push(format!("IAudioEndpointVolume activate failed: {e}")),
        }
    }

    // 2. Shared-mode format & speaker layout via IPolicyConfig
    unsafe {
        let policy: Result<IPolicyConfig, _> =
            CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL);
        match policy {
            Ok(policy) => {
                let dev_id = HSTRING::from(g6_cand.id.as_str());
                let mut fmt_ptr: *mut WAVEFORMATEX = ptr::null_mut();
                let hr = policy.get_device_format(PCWSTR(dev_id.as_ptr()), 0, &mut fmt_ptr);
                if hr.is_ok() && !fmt_ptr.is_null() {
                    let (orig_bytes, snap) = read_format_bytes(fmt_ptr);
                    CoTaskMemFree(Some(fmt_ptr as *const c_void));
                    report.current_format = Some(snap);

                    let orig_ptr = orig_bytes.as_ptr() as *const WAVEFORMATEX;

                    let test_cases = [
                        ("32bit_384kHz_stereo", build_pcm_extensible(2, 384_000, 32, 32, 0x3)),
                        ("24bit_96kHz_stereo", build_pcm_extensible(2, 96_000, 24, 24, 0x3)),
                        ("24bit_48kHz_stereo", build_pcm_extensible(2, 48_000, 24, 24, 0x3)),
                        ("24bit_48kHz_5.1", build_pcm_extensible(6, 48_000, 24, 24, 0x3F)),
                        ("24bit_48kHz_7.1", build_pcm_extensible(8, 48_000, 24, 24, 0x63F)),
                    ];

                    for (label, ext) in &test_cases {
                        let ptr = ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;
                        let set_hr = policy.set_device_format(PCWSTR(dev_id.as_ptr()), ptr, ptr);
                        if set_hr.is_ok() {
                            report.format_tests.push(FormatProbeResult {
                                label: (*label).to_string(),
                                ok: true,
                                hresult: None,
                                error_kind: None,
                                requires_elevation: false,
                            });
                        } else {
                            let kind = classify_policy_error(set_hr.0);
                            report.format_tests.push(FormatProbeResult {
                                label: (*label).to_string(),
                                ok: false,
                                hresult: Some(format!("0x{:08X}", set_hr.0 as u32)),
                                error_kind: Some(kind),
                                requires_elevation: kind
                                    == PolicyErrorKind::AccessDeniedRequiresElevation,
                            });
                        }
                    }

                    // Always restore the original format
                    let restore_hr =
                        policy.set_device_format(PCWSTR(dev_id.as_ptr()), orig_ptr, orig_ptr);
                    report.original_format_restored = restore_hr.is_ok();
                    if !restore_hr.is_ok() {
                        report.notes.push(format!(
                            "Failed to restore original format: 0x{:08X}",
                            restore_hr.0 as u32
                        ));
                    }
                } else {
                    report.notes.push(format!(
                        "IPolicyConfig::GetDeviceFormat failed: 0x{:08X}",
                        hr.0 as u32
                    ));
                }
            }
            Err(e) => {
                report
                    .notes
                    .push(format!("CoCreateInstance(IPolicyConfig) failed: {e}"));
            }
        }
    }

    if play_test_tone {
        match unsafe { play_lr_test_tone(g6_dev) } {
            Ok(()) => report
                .notes
                .push("Played gentle L/R test tone (0.05 amplitude, 200 ms/ch, 440/554 Hz)".to_string()),
            Err(e) => report
                .notes
                .push(format!("Test tone playback failed: {e}")),
        }
    }

    Ok(report)
}

unsafe fn play_lr_test_tone(device: &IMMDevice) -> Result<(), String> {
    let client: IAudioClient = device
        .Activate(CLSCTX_ALL, None)
        .map_err(|e| format!("IAudioClient activate failed: {e}"))?;
    let mix_ptr = client
        .GetMixFormat()
        .map_err(|e| format!("GetMixFormat failed: {e}"))?;
    let mix = *mix_ptr;
    let sample_rate = mix.nSamplesPerSec;
    let channels = usize::from(mix.nChannels);
    let block_align = usize::from(mix.nBlockAlign);
    let bits = mix.wBitsPerSample;

    // 500 ms shared-mode buffer
    let hns_buffer = 5_000_000i64;
    client
        .Initialize(AUDCLNT_SHAREMODE_SHARED, 0, hns_buffer, 0, mix_ptr, None)
        .map_err(|e| {
            CoTaskMemFree(Some(mix_ptr as *const c_void));
            format!("IAudioClient::Initialize failed: {e}")
        })?;
    CoTaskMemFree(Some(mix_ptr as *const c_void));

    let buf_frames = client
        .GetBufferSize()
        .map_err(|e| format!("GetBufferSize failed: {e}"))? as usize;
    let render: IAudioRenderClient = client
        .GetService()
        .map_err(|e| format!("GetService(IAudioRenderClient) failed: {e}"))?;

    let frames_per_ch = ((sample_rate as f64) * 0.2) as usize; // 200 ms per channel
    let total_frames = frames_per_ch * 2;
    let amplitude = 0.05f32;
    let mut frame_idx = 0usize;

    client
        .Start()
        .map_err(|e| format!("IAudioClient::Start failed: {e}"))?;

    while frame_idx < total_frames {
        let padding = client.GetCurrentPadding().unwrap_or(0) as usize;
        let available = buf_frames.saturating_sub(padding);
        if available == 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        let to_write = available.min(total_frames - frame_idx);
        let ptr = render
            .GetBuffer(to_write as u32)
            .map_err(|e| format!("GetBuffer failed: {e}"))?;
        let slice = std::slice::from_raw_parts_mut(ptr, to_write * block_align);
        slice.fill(0);

        for i in 0..to_write {
            let f = frame_idx + i;
            let (target_ch, freq) = if f < frames_per_ch {
                (0usize, 440.0f64)
            } else {
                (1usize.min(channels.saturating_sub(1)), 554.37f64)
            };
            let t = (f % frames_per_ch) as f64 / sample_rate as f64;
            let sample = (t * freq * std::f64::consts::TAU).sin() as f32 * amplitude;
            let frame_off = i * block_align;
            if bits == 32 && block_align >= channels * 4 {
                let off = frame_off + target_ch * 4;
                slice[off..off + 4].copy_from_slice(&sample.to_le_bytes());
            } else if bits == 16 && block_align >= channels * 2 {
                let s16 = (sample * i16::MAX as f32) as i16;
                let off = frame_off + target_ch * 2;
                slice[off..off + 2].copy_from_slice(&s16.to_le_bytes());
            }
        }
        render
            .ReleaseBuffer(to_write as u32, 0)
            .map_err(|e| format!("ReleaseBuffer failed: {e}"))?;
        frame_idx += to_write;
    }

    std::thread::sleep(std::time::Duration::from_millis(450));
    let _ = client.Stop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_match_g6_endpoint_by_hw_id_or_name_locale_independent() {
        let razer = AudioEndpointCandidate {
            id: r"{0.0.0.00000000}.{11111111-1111-1111-1111-111111111111}".to_string(),
            friendly_name: "Speakers (Razer Audio)".to_string(),
        };
        let realtek = AudioEndpointCandidate {
            id: r"{0.0.0.00000000}.{22222222-2222-2222-2222-222222222222}".to_string(),
            friendly_name: "Динамики (Realtek High Definition Audio)".to_string(),
        };
        let g6_ru = AudioEndpointCandidate {
            id: r"{0.0.0.00000000}.{736cf0c1-da78-4fe2-bc1d-3a47944d17f8}".to_string(),
            friendly_name: "Динамики (Sound BlasterX G6)".to_string(),
        };
        let g6_en = AudioEndpointCandidate {
            id: r"{0.0.0.00000000}.{33333333-3333-3333-3333-333333333333}".to_string(),
            friendly_name: "Speakers (Sound BlasterX G6)".to_string(),
        };
        let g6_hw = AudioEndpointCandidate {
            id: r"USB\VID_041E&PID_3256&MI_00\9&1198817&5&0000".to_string(),
            friendly_name: "USB Audio Device".to_string(),
        };

        assert_eq!(match_g6_endpoint(&[razer.clone(), realtek.clone()]), None);
        assert_eq!(
            match_g6_endpoint(&[razer.clone(), realtek.clone(), g6_ru.clone()]),
            Some(&g6_ru)
        );
        assert_eq!(
            match_g6_endpoint(&[realtek.clone(), g6_en.clone()]),
            Some(&g6_en)
        );
        assert_eq!(match_g6_endpoint(&[razer, g6_hw.clone()]), Some(&g6_hw));
    }

    #[test]
    fn test_classify_policy_error_marks_elevation_required() {
        assert_eq!(
            classify_policy_error(0x8007_0005u32 as i32),
            PolicyErrorKind::AccessDeniedRequiresElevation
        );
        assert_eq!(
            classify_policy_error(0x8889_0008u32 as i32),
            PolicyErrorKind::UnsupportedFormat
        );
        assert_eq!(
            classify_policy_error(0x8000_4005u32 as i32),
            PolicyErrorKind::Other(0x8000_4005u32 as i32)
        );
    }
}
