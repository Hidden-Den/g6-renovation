//! Windows Core Audio (MMDevice, WASAPI, IPolicyConfig) and Creative.SBCommand.exe detection.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AudioFormatPreset {
    Pcm32_384,
    Pcm24_96,
    #[default]
    Pcm24_48,
}

impl AudioFormatPreset {
    pub fn params(self) -> (u32, u16, u16) {
        match self {
            AudioFormatPreset::Pcm32_384 => (384_000, 32, 32),
            AudioFormatPreset::Pcm24_96 => (96_000, 24, 24),
            AudioFormatPreset::Pcm24_48 => (48_000, 24, 24),
        }
    }

    pub fn from_params(sample_rate: u32, bits: u16) -> Option<Self> {
        match (sample_rate, bits) {
            (384_000, 32) => Some(AudioFormatPreset::Pcm32_384),
            (96_000, 24) => Some(AudioFormatPreset::Pcm24_96),
            (48_000, 24) => Some(AudioFormatPreset::Pcm24_48),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChannelLayout {
    #[default]
    Stereo,
    Surround51,
    Surround71,
}

impl ChannelLayout {
    pub fn params(self) -> (u16, u32) {
        match self {
            ChannelLayout::Stereo => (2, 0x3),
            ChannelLayout::Surround51 => (6, 0x3F),
            ChannelLayout::Surround71 => (8, 0x63F),
        }
    }

    pub fn from_channels(channels: u16) -> Self {
        match channels {
            6 => ChannelLayout::Surround51,
            8 => ChannelLayout::Surround71,
            _ => ChannelLayout::Stereo,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioEndpointCandidate {
    pub id: String,
    pub friendly_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyErrorKind {
    AccessDeniedRequiresElevation,
    UnsupportedFormat,
    Other,
}

#[derive(Debug, Error, Clone)]
pub enum AudioError {
    #[error("Active G6 Windows audio endpoint not found")]
    EndpointNotFound,
    #[error("Format change requires administrator privileges")]
    ElevationRequired,
    #[error("Selected audio format is not supported by the device")]
    UnsupportedFormat,
    #[error("Channel test tone is already playing")]
    TestToneBusy,
    #[error("Windows Core Audio error: {0}")]
    Com(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioSnapshot {
    pub endpoint_found: bool,
    pub endpoint_name: Option<String>,
    pub volume: u8,
    pub muted: bool,
    pub format: AudioFormatPreset,
    pub channel_layout: ChannelLayout,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub channels: u16,
}

/// Locale-independent lookup matching `VID_041E&PID_3256` or `"sound blasterx g6"`.
pub fn match_g6_endpoint(candidates: &[AudioEndpointCandidate]) -> Option<&AudioEndpointCandidate> {
    candidates.iter().find(|c| {
        let id_low = c.id.to_ascii_lowercase();
        let name_low = c.friendly_name.to_ascii_lowercase();
        id_low.contains("vid_041e&pid_3256")
            || name_low.contains("sound blasterx g6")
            || name_low.contains("sound blaster g6")
    })
}

pub fn classify_policy_hresult(hresult: i32) -> PolicyErrorKind {
    const E_ACCESSDENIED_RAW: i32 = 0x8007_0005u32 as i32;
    const AUDCLNT_E_UNSUPPORTED_FORMAT_RAW: i32 = 0x8889_0008u32 as i32;
    match hresult {
        E_ACCESSDENIED_RAW => PolicyErrorKind::AccessDeniedRequiresElevation,
        AUDCLNT_E_UNSUPPORTED_FORMAT_RAW => PolicyErrorKind::UnsupportedFormat,
        _ => PolicyErrorKind::Other,
    }
}

pub fn should_mute_before_volume(muted: Option<bool>) -> bool {
    matches!(muted, Some(true))
}

static TEST_TONE_ACTIVE: AtomicBool = AtomicBool::new(false);

struct TestToneGuard;

impl TestToneGuard {
    fn acquire() -> Result<Self, AudioError> {
        TEST_TONE_ACTIVE
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| Self)
            .map_err(|_| AudioError::TestToneBusy)
    }
}

impl Drop for TestToneGuard {
    fn drop(&mut self) {
        TEST_TONE_ACTIVE.store(false, Ordering::SeqCst);
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY, RPC_E_CHANGED_MODE};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        eRender, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
        WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
    };
    use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_core::{interface, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR};

    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
        GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
    const PKEY_DEVICE_INTERFACE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822),
        pid: 2,
    };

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

    struct ComGuard(bool);

    impl ComGuard {
        fn init() -> Result<Self, AudioError> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() {
                Ok(Self(true))
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self(false))
            } else {
                Err(AudioError::Com(format!(
                    "CoInitializeEx failed: 0x{:08X}",
                    hr.0 as u32
                )))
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

    unsafe fn find_g6_render_device() -> Result<(AudioEndpointCandidate, IMMDevice), AudioError> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| AudioError::Com(e.to_string()))?;
        let collection = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(|e| AudioError::Com(e.to_string()))?;
        let count = collection
            .GetCount()
            .map_err(|e| AudioError::Com(e.to_string()))?;
        let mut items = Vec::with_capacity(count as usize);
        for i in 0..count {
            let dev = collection
                .Item(i)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let id_pw = dev.GetId().map_err(|e| AudioError::Com(e.to_string()))?;
            let id = id_pw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id_pw.0 as *const c_void));

            let friendly_name = match dev.OpenPropertyStore(STGM_READ) {
                Ok(store) => {
                    let read_prop = |key: &PROPERTYKEY| -> String {
                        store
                            .GetValue(key)
                            .ok()
                            .and_then(|prop| PropVariantToStringAlloc(&prop).ok())
                            .map(|pw| {
                                let s = pw.to_string().unwrap_or_default();
                                CoTaskMemFree(Some(pw.0 as *const c_void));
                                s
                            })
                            .unwrap_or_default()
                    };
                    let name = read_prop(&PKEY_Device_FriendlyName);
                    let iface = read_prop(&PKEY_DEVICE_INTERFACE_FRIENDLY_NAME);
                    if !iface.is_empty()
                        && !name
                            .to_ascii_lowercase()
                            .contains(&iface.to_ascii_lowercase())
                    {
                        if name.is_empty() {
                            iface
                        } else {
                            format!("{name} {iface}")
                        }
                    } else {
                        name
                    }
                }
                Err(_) => String::new(),
            };
            items.push((AudioEndpointCandidate { id, friendly_name }, dev));
        }

        let candidates: Vec<_> = items.iter().map(|(c, _)| c.clone()).collect();
        let matched_id = match_g6_endpoint(&candidates)
            .map(|c| c.id.clone())
            .ok_or(AudioError::EndpointNotFound)?;
        items
            .into_iter()
            .find(|(c, _)| c.id == matched_id)
            .ok_or(AudioError::EndpointNotFound)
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
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: valid_bits,
            },
            dwChannelMask: channel_mask,
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
        }
    }

    pub(super) fn build_float32_mix_extensible(
        channels: u16,
        sample_rate: u32,
        channel_mask: u32,
    ) -> WAVEFORMATEXTENSIBLE {
        let container_bits = 32u16;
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
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: 32,
            },
            dwChannelMask: channel_mask,
            SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        }
    }

    pub fn read_audio_snapshot() -> Result<AudioSnapshot, AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (cand, dev) = find_g6_render_device()?;
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let scalar = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);

            let mut sample_rate = 48_000u32;
            let mut bits = 24u16;
            let mut channels = 2u16;

            if let Ok(policy) =
                CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
            {
                let dev_id = HSTRING::from(cand.id.as_str());
                let mut fmt_ptr: *mut WAVEFORMATEX = ptr::null_mut();
                let hr = policy.get_device_format(PCWSTR(dev_id.as_ptr()), 0, &mut fmt_ptr);
                if hr.is_ok() && !fmt_ptr.is_null() {
                    let base = *fmt_ptr;
                    sample_rate = base.nSamplesPerSec;
                    bits = base.wBitsPerSample;
                    channels = base.nChannels;
                    CoTaskMemFree(Some(fmt_ptr as *const c_void));
                }
            }

            Ok(AudioSnapshot {
                endpoint_found: true,
                endpoint_name: Some(cand.friendly_name),
                volume: (scalar.clamp(0.0, 1.0) * 100.0).round() as u8,
                muted,
                format: AudioFormatPreset::from_params(sample_rate, bits).unwrap_or_default(),
                channel_layout: ChannelLayout::from_channels(channels),
                sample_rate,
                bits_per_sample: bits,
                channels,
            })
        }
    }

    pub fn set_volume_and_mute(volume_pct: Option<u8>, muted: Option<bool>) -> Result<(), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (_cand, dev) = find_g6_render_device()?;
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            // Mute BEFORE changing volume when muting to avoid a momentary loud spike;
            // adjust volume BEFORE unmuting when unmuting for the same reason.
            if should_mute_before_volume(muted) {
                vol.SetMute(true, ptr::null())
                    .map_err(|e| AudioError::Com(e.to_string()))?;
                if let Some(pct) = volume_pct {
                    let scalar = f32::from(pct.min(100)) / 100.0;
                    vol.SetMasterVolumeLevelScalar(scalar, ptr::null())
                        .map_err(|e| AudioError::Com(e.to_string()))?;
                }
            } else {
                if let Some(pct) = volume_pct {
                    let scalar = f32::from(pct.min(100)) / 100.0;
                    vol.SetMasterVolumeLevelScalar(scalar, ptr::null())
                        .map_err(|e| AudioError::Com(e.to_string()))?;
                }
                if let Some(m) = muted {
                    vol.SetMute(m, ptr::null())
                        .map_err(|e| AudioError::Com(e.to_string()))?;
                }
            }
            Ok(())
        }
    }

    pub fn set_format_and_channels(
        format: AudioFormatPreset,
        layout: ChannelLayout,
    ) -> Result<(), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (cand, _dev) = find_g6_render_device()?;
            let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let dev_id = HSTRING::from(cand.id.as_str());
            let (sample_rate, container_bits, valid_bits) = format.params();
            let (channels, mask) = layout.params();
            let endpoint_ext =
                build_pcm_extensible(channels, sample_rate, container_bits, valid_bits, mask);
            let mix_ext = build_float32_mix_extensible(channels, sample_rate, mask);
            let endpoint_ptr = &endpoint_ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;
            let mix_ptr = &mix_ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;
            let hr = policy.set_device_format(PCWSTR(dev_id.as_ptr()), endpoint_ptr, mix_ptr);
            if hr.is_ok() {
                return Ok(());
            }
            match classify_policy_hresult(hr.0) {
                PolicyErrorKind::AccessDeniedRequiresElevation => Err(AudioError::ElevationRequired),
                PolicyErrorKind::UnsupportedFormat => Err(AudioError::UnsupportedFormat),
                PolicyErrorKind::Other => Err(AudioError::Com(format!(
                    "SetDeviceFormat failed: 0x{:08X}",
                    hr.0 as u32
                ))),
            }
        }
    }

    pub fn play_channel_test_tone() -> Result<(), AudioError> {
        let _guard = TestToneGuard::acquire()?;
        let _com = ComGuard::init()?;
        unsafe {
            let (_cand, dev) = find_g6_render_device()?;
            let client: IAudioClient = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let mix_ptr = client
                .GetMixFormat()
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let mix = *mix_ptr;
            let sample_rate = mix.nSamplesPerSec;
            let channels = usize::from(mix.nChannels);
            let block_align = usize::from(mix.nBlockAlign);
            let bits = mix.wBitsPerSample;
            let is_float = mix.wFormatTag == 0x0003
                || (mix.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16
                    && usize::from(mix.cbSize) >= 22
                    && std::ptr::addr_of!((*(mix_ptr as *const WAVEFORMATEXTENSIBLE)).SubFormat)
                        .read_unaligned()
                        == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT);

            if sample_rate == 0 || channels == 0 || block_align == 0 || (bits != 32 && bits != 16) {
                CoTaskMemFree(Some(mix_ptr as *const c_void));
                return Err(AudioError::UnsupportedFormat);
            }

            let init_res =
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 5_000_000, 0, mix_ptr, None);
            CoTaskMemFree(Some(mix_ptr as *const c_void));
            init_res.map_err(|e| AudioError::Com(e.to_string()))?;

            let buf_frames = client
                .GetBufferSize()
                .map_err(|e| AudioError::Com(e.to_string()))? as usize;
            let render: IAudioRenderClient = client
                .GetService()
                .map_err(|e| AudioError::Com(e.to_string()))?;

            let frames_per_ch = ((sample_rate as f64) * 0.22) as usize;
            let total_frames = frames_per_ch * channels;
            let freqs = [440.0, 554.37, 659.25, 220.0, 493.88, 587.33, 523.25, 698.46];
            let amplitude = 0.06f32;
            let bytes_per_sample = usize::from(bits / 8);

            let mut frame_idx = 0usize;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            client.Start().map_err(|e| AudioError::Com(e.to_string()))?;

            while frame_idx < total_frames {
                if std::time::Instant::now() >= deadline {
                    let _ = client.Stop();
                    return Err(AudioError::Com("WASAPI render timeout".into()));
                }
                let padding = client.GetCurrentPadding().unwrap_or(0) as usize;
                let available = buf_frames.saturating_sub(padding);
                if available == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                let to_write = available.min(total_frames - frame_idx);
                let ptr = render
                    .GetBuffer(to_write as u32)
                    .map_err(|e| AudioError::Com(e.to_string()))?;
                let slice = std::slice::from_raw_parts_mut(ptr, to_write * block_align);
                slice.fill(0);

                for i in 0..to_write {
                    let f = frame_idx + i;
                    let ch = (f / frames_per_ch).min(channels - 1);
                    let pos = f % frames_per_ch;
                    // Smooth 15 ms fade in/out to eliminate clicks
                    let fade_frames = ((sample_rate as f64) * 0.015) as usize;
                    let env = if pos < fade_frames {
                        pos as f32 / fade_frames.max(1) as f32
                    } else if pos + fade_frames > frames_per_ch {
                        (frames_per_ch - pos) as f32 / fade_frames.max(1) as f32
                    } else {
                        1.0
                    };
                    let t = pos as f64 / sample_rate as f64;
                    let freq = freqs[ch % freqs.len()];
                    let sample = ((t * freq * std::f64::consts::TAU).sin() as f32) * amplitude * env;
                    let off = i * block_align + ch * bytes_per_sample;
                    if let Some(dest) = slice.get_mut(off..off + bytes_per_sample) {
                        if is_float && bytes_per_sample == 4 {
                            dest.copy_from_slice(&sample.to_le_bytes());
                        } else if bytes_per_sample == 4 {
                            let v = (sample.clamp(-1.0, 1.0) * i32::MAX as f32) as i32;
                            dest.copy_from_slice(&v.to_le_bytes());
                        } else if bytes_per_sample == 2 {
                            let v = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                            dest.copy_from_slice(&v.to_le_bytes());
                        }
                    }
                }
                render
                    .ReleaseBuffer(to_write as u32, 0)
                    .map_err(|e| AudioError::Com(e.to_string()))?;
                frame_idx += to_write;
            }

            // Wait until the WASAPI render buffer fully drains so the final channel is never clipped
            while std::time::Instant::now() < deadline {
                let padding = client.GetCurrentPadding().unwrap_or(0);
                if padding == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            let _ = client.Stop();
            Ok(())
        }
    }

    pub fn is_sb_command_running() -> bool {
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return false;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = false;
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    if name.eq_ignore_ascii_case("Creative.SBCommand.exe") {
                        found = true;
                        break;
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
            found
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn read_audio_snapshot() -> Result<AudioSnapshot, AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_volume_and_mute(_: Option<u8>, _: Option<bool>) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_format_and_channels(_: AudioFormatPreset, _: ChannelLayout) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn play_channel_test_tone() -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn is_sb_command_running() -> bool {
        false
    }
}

pub use platform::{
    is_sb_command_running, play_channel_test_tone, read_audio_snapshot, set_format_and_channels,
    set_volume_and_mute,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_match_g6_endpoint_locale_independent() {
        let other = AudioEndpointCandidate {
            id: "{0.0.0.00000000}.{1111}".into(),
            friendly_name: "Динамики (Realtek Audio)".into(),
        };
        let g6_ru = AudioEndpointCandidate {
            id: "{0.0.0.00000000}.{2222}".into(),
            friendly_name: "Динамики (Sound BlasterX G6)".into(),
        };
        let g6_vid = AudioEndpointCandidate {
            id: r"USB\VID_041E&PID_3256&MI_00\1234".into(),
            friendly_name: "USB Audio".into(),
        };
        assert_eq!(match_g6_endpoint(&[other.clone()]), None);
        assert_eq!(match_g6_endpoint(&[other.clone(), g6_ru.clone()]), Some(&g6_ru));
        assert_eq!(match_g6_endpoint(&[other, g6_vid.clone()]), Some(&g6_vid));
    }

    #[test]
    fn test_classify_policy_hresult() {
        assert_eq!(
            classify_policy_hresult(0x8007_0005u32 as i32),
            PolicyErrorKind::AccessDeniedRequiresElevation
        );
        assert_eq!(
            classify_policy_hresult(0x8889_0008u32 as i32),
            PolicyErrorKind::UnsupportedFormat
        );
        assert_eq!(classify_policy_hresult(0x8000_4005u32 as i32), PolicyErrorKind::Other);
    }

    #[test]
    fn test_single_flight_test_tone_guard() {
        let g1 = TestToneGuard::acquire().unwrap();
        assert!(matches!(TestToneGuard::acquire(), Err(AudioError::TestToneBusy)));
        drop(g1);
        assert!(TestToneGuard::acquire().is_ok());
    }

    #[test]
    fn test_mute_ordering_prevents_loud_spike() {
        assert!(should_mute_before_volume(Some(true)));
        assert!(!should_mute_before_volume(Some(false)));
        assert!(!should_mute_before_volume(None));
    }

    #[cfg(windows)]
    #[test]
    fn test_float32_mix_extensible_uses_ieee_float_32bit() {
        let mix = platform::build_float32_mix_extensible(6, 96_000, 0x3F);
        let format = mix.Format;
        let bits = format.wBitsPerSample;
        let ch = format.nChannels;
        let rate = format.nSamplesPerSec;
        let mask = mix.dwChannelMask;
        let sub = unsafe { std::ptr::addr_of!(mix.SubFormat).read_unaligned() };
        assert_eq!(bits, 32);
        assert_eq!(ch, 6);
        assert_eq!(rate, 96_000);
        assert_eq!(mask, 0x3F);
        assert_eq!(
            sub,
            windows_core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71)
        );
    }
}
