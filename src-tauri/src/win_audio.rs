//! Windows Core Audio (MMDevice, WASAPI, IPolicyConfig) and Creative.SBCommand.exe detection.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFormatOption {
    pub sample_rate: u32,
    pub bits_per_sample: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SupportedAudioMatrix {
    pub stereo: Vec<AudioFormatOption>,
    pub surround51: Vec<AudioFormatOption>,
    pub surround71: Vec<AudioFormatOption>,
}

impl SupportedAudioMatrix {
    pub fn for_layout(&self, layout: ChannelLayout) -> &[AudioFormatOption] {
        match layout {
            ChannelLayout::Stereo => &self.stereo,
            ChannelLayout::Surround51 => &self.surround51,
            ChannelLayout::Surround71 => &self.surround71,
        }
    }
}

/// SB-Axx1 DSP hardware path on G6 is capped at 96 kHz (higher rates require Direct Mode).
pub const DSP_MODE_MAX_SAMPLE_RATE: u32 = 96_000;
/// S/PDIF (TOSLINK) optical output on G6 supports Stereo PCM up to 24-bit / 96 kHz.
pub const OPTICAL_MAX_SAMPLE_RATE: u32 = 96_000;
pub const OPTICAL_MAX_BITS: u16 = 24;

pub const CANDIDATE_SAMPLE_RATES: [u32; 6] = [384_000, 192_000, 96_000, 88_200, 48_000, 44_100];
pub const CANDIDATE_BIT_DEPTHS: [u16; 3] = [32, 24, 16];
pub const CHANNEL_TEST_LABELS: [&str; 8] = ["fl", "fr", "fc", "lfe", "bl", "br", "sl", "sr"];
pub const CHANNEL_TEST_FREQS: [f64; 8] = [440.0, 523.25, 587.33, 110.0, 493.88, 659.25, 392.0, 698.46];

fn sort_formats_desc(mut list: Vec<AudioFormatOption>) -> Vec<AudioFormatOption> {
    list.sort_by(|a, b| {
        b.bits_per_sample
            .cmp(&a.bits_per_sample)
            .then_with(|| b.sample_rate.cmp(&a.sample_rate))
    });
    list.dedup();
    list
}

/// Filter hardware-supported formats & channel layouts for the active G6 operating mode.
/// - Optical S/PDIF active (takes priority): Stereo only, capped at 24-bit / 96 kHz.
/// - Direct Mode: Stereo only, full driver sample-rate range (up to 384 kHz).
/// - DSP Mode (SB-Axx1 active): Stereo / 5.1 / 7.1 capped at `DSP_MODE_MAX_SAMPLE_RATE` (96 kHz).
pub fn filter_capabilities_for_mode(
    matrix: &SupportedAudioMatrix,
    current_layout: ChannelLayout,
    direct_mode: bool,
    optical_active: bool,
) -> (Vec<ChannelLayout>, Vec<AudioFormatOption>) {
    if optical_active {
        let formats = sort_formats_desc(
            matrix
                .stereo
                .iter()
                .copied()
                .filter(|f| {
                    f.bits_per_sample <= OPTICAL_MAX_BITS && f.sample_rate <= OPTICAL_MAX_SAMPLE_RATE
                })
                .collect(),
        );
        let layouts = if formats.is_empty() {
            Vec::new()
        } else {
            vec![ChannelLayout::Stereo]
        };
        return (layouts, formats);
    }

    if direct_mode {
        let layouts = if matrix.stereo.is_empty() {
            Vec::new()
        } else {
            vec![ChannelLayout::Stereo]
        };
        let formats = sort_formats_desc(matrix.stereo.clone());
        return (layouts, formats);
    }

    let mut layouts = Vec::new();
    for layout in [
        ChannelLayout::Stereo,
        ChannelLayout::Surround51,
        ChannelLayout::Surround71,
    ] {
        if matrix
            .for_layout(layout)
            .iter()
            .any(|f| f.sample_rate <= DSP_MODE_MAX_SAMPLE_RATE)
        {
            layouts.push(layout);
        }
    }

    let raw_for_layout = if matrix
        .for_layout(current_layout)
        .iter()
        .any(|f| f.sample_rate <= DSP_MODE_MAX_SAMPLE_RATE)
    {
        matrix.for_layout(current_layout)
    } else {
        &matrix.stereo
    };
    let formats = sort_formats_desc(
        raw_for_layout
            .iter()
            .copied()
            .filter(|f| f.sample_rate <= DSP_MODE_MAX_SAMPLE_RATE)
            .collect(),
    );
    (layouts, formats)
}

/// Pick the best compatible format from `formats` preserving user preference when possible:
/// 1. Exact `(preferred_bits, preferred_rate)` match.
/// 2. Same `preferred_bits`, highest `sample_rate <= preferred_rate`, else highest rate for that bit depth.
/// 3. Across all formats, highest `sample_rate <= preferred_rate` (tie-break highest bits), else highest quality entry.
pub fn pick_compatible_format(
    formats: &[AudioFormatOption],
    preferred_bits: u16,
    preferred_rate: u32,
) -> Option<AudioFormatOption> {
    if formats.is_empty() {
        return None;
    }
    if let Some(&exact) = formats
        .iter()
        .find(|f| f.bits_per_sample == preferred_bits && f.sample_rate == preferred_rate)
    {
        return Some(exact);
    }

    let same_bits: Vec<AudioFormatOption> = formats
        .iter()
        .copied()
        .filter(|f| f.bits_per_sample == preferred_bits)
        .collect();
    if !same_bits.is_empty() {
        if let Some(best_le) = same_bits
            .iter()
            .copied()
            .filter(|f| f.sample_rate <= preferred_rate)
            .max_by_key(|f| f.sample_rate)
        {
            return Some(best_le);
        }
        return same_bits.into_iter().max_by_key(|f| f.sample_rate);
    }

    if let Some(best_any_le) = formats
        .iter()
        .copied()
        .filter(|f| f.sample_rate <= preferred_rate)
        .max_by_key(|f| (f.sample_rate, f.bits_per_sample))
    {
        return Some(best_any_le);
    }

    formats
        .iter()
        .copied()
        .max_by_key(|f| (f.bits_per_sample, f.sample_rate))
}

/// Compute a gentle, clearly audible chime sample in `-1.0..=1.0` for channel `ch`.
pub fn channel_test_sample(
    ch: usize,
    channels: usize,
    pos: usize,
    tone_frames: usize,
    sample_rate: u32,
) -> f32 {
    if pos >= tone_frames || tone_frames == 0 || sample_rate == 0 {
        return 0.0;
    }
    let attack_frames = ((sample_rate as f64) * 0.020) as usize;
    let release_frames = ((sample_rate as f64) * 0.025) as usize;
    let attack_env = if attack_frames > 0 && pos < attack_frames {
        let p = pos as f64 / attack_frames as f64;
        0.5 * (1.0 - (std::f64::consts::PI * p).cos())
    } else {
        1.0
    };
    let release_env = if release_frames > 0 && pos + release_frames > tone_frames {
        let rem = tone_frames.saturating_sub(pos) as f64;
        (rem / release_frames as f64).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let progress = pos as f64 / tone_frames as f64;
    let decay = (-1.6 * progress).exp();
    let env = (attack_env * release_env * decay) as f32;
    let t = pos as f64 / sample_rate as f64;
    let freq = CHANNEL_TEST_FREQS[ch % CHANNEL_TEST_FREQS.len()];
    let is_lfe = ch == 3 && channels >= 6;
    let wave = if is_lfe {
        (t * freq * std::f64::consts::TAU).sin()
    } else {
        0.8 * (t * freq * std::f64::consts::TAU).sin()
            + 0.2 * (t * freq * 2.0 * std::f64::consts::TAU).sin()
    };
    (wave as f32 * 0.22 * env).clamp(-1.0, 1.0)
}

#[derive(Debug, Error, Clone)]
pub enum AudioError {
    #[error("Active G6 Windows audio endpoint not found")]
    EndpointNotFound,
    #[error("Format change requires administrator privileges")]
    ElevationRequired,
    #[error("Selected audio format is not supported by the device")]
    UnsupportedFormat,
    #[error("Audio output is muted")]
    AudioMuted,
    #[error("Channel test tone is already playing")]
    TestToneBusy,
    #[error("Windows Core Audio error: {0}")]
    Com(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    ExternalMic,
    LineIn,
    SpdifIn,
    MicMonitoring,
}

impl InputKind {
    pub const ALL: [InputKind; 4] = [
        InputKind::ExternalMic,
        InputKind::LineIn,
        InputKind::SpdifIn,
        InputKind::MicMonitoring,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EndpointStatus {
    Active,
    Disabled,
    Unplugged,
    #[default]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputEndpointSnapshot {
    pub kind: InputKind,
    pub status: EndpointStatus,
    pub endpoint_name: Option<String>,
    pub volume: u8,
    pub muted: bool,
}

pub fn default_inputs_snapshot() -> Vec<InputEndpointSnapshot> {
    InputKind::ALL
        .into_iter()
        .map(|kind| InputEndpointSnapshot {
            kind,
            status: EndpointStatus::Unavailable,
            endpoint_name: None,
            volume: 0,
            muted: false,
        })
        .collect()
}

pub fn clamp_balance(balance: i8) -> i8 {
    balance.clamp(-100, 100)
}

/// Convert master volume (`0..=100`) and L/R balance (`-100..=100`) into `(left, right)` scalars.
pub fn compute_balance_scalars(master_pct: u8, balance: i8) -> (f32, f32) {
    let master = f32::from(master_pct.min(100)) / 100.0;
    let b = f32::from(clamp_balance(balance)) / 100.0;
    let left_gain = if b <= 0.0 { 1.0 } else { 1.0 - b };
    let right_gain = if b >= 0.0 { 1.0 } else { 1.0 + b };
    (master * left_gain, master * right_gain)
}

/// Infer L/R balance (`-100..=100`) from channel scalars.
pub fn balance_from_channel_scalars(left: f32, right: f32) -> i8 {
    let l = left.clamp(0.0, 1.0);
    let r = right.clamp(0.0, 1.0);
    let max_val = l.max(r);
    if max_val < 0.001 {
        return 0;
    }
    let ratio = (r - l) / max_val;
    (ratio * 100.0).round().clamp(-100.0, 100.0) as i8
}

/// Locale-independent classifier for G6 capture / monitoring endpoint names (EN + RU).
pub fn classify_capture_input_kind(friendly_name: &str) -> Option<InputKind> {
    let low = friendly_name.to_lowercase();
    if low.contains("what u hear") || low.contains("stereo mix") || low.contains("стерео микшер") {
        return None;
    }
    if low.contains("s/pdif")
        || low.contains("spdif")
        || low.contains("optical")
        || low.contains("оптическ")
    {
        return Some(InputKind::SpdifIn);
    }
    if low.contains("line") || low.contains("линейн") {
        return Some(InputKind::LineIn);
    }
    if low.contains("monitoring") || low.contains("sidetone") || low.contains("мониторинг") {
        return Some(InputKind::MicMonitoring);
    }
    if low.contains("mic") || low.contains("микрофон") {
        return Some(InputKind::ExternalMic);
    }
    None
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioSnapshot {
    pub endpoint_found: bool,
    pub endpoint_name: Option<String>,
    pub volume: u8,
    pub muted: bool,
    pub balance: i8,
    pub format: AudioFormatPreset,
    pub channel_layout: ChannelLayout,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub channels: u16,
    #[serde(default = "default_true")]
    pub is_default_playback: bool,
    #[serde(default)]
    pub last_format_error: Option<String>,
    #[serde(default)]
    pub supported_formats: Vec<AudioFormatOption>,
    #[serde(default)]
    pub supported_channel_layouts: Vec<ChannelLayout>,
    #[serde(default = "default_inputs_snapshot")]
    pub inputs: Vec<InputEndpointSnapshot>,
    #[serde(default)]
    pub mic_muted: bool,
    #[serde(default)]
    pub mic_control_available: bool,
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
        eCapture, eConsole, eRender, EDataFlow, IAudioClient, IAudioRenderClient, IMMDevice,
        IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE,
        DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
        WAVEFORMATEXTENSIBLE_0,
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
    const PKEY_AUDIO_ENDPOINT_PHYSICAL_SPEAKERS: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e),
        pid: 3,
    };
    const PKEY_AUDIO_ENDPOINT_FULL_RANGE_SPEAKERS: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e),
        pid: 6,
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

    unsafe fn read_device_candidate(dev: &IMMDevice) -> Result<AudioEndpointCandidate, AudioError> {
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
        Ok(AudioEndpointCandidate { id, friendly_name })
    }

    unsafe fn enumerate_flow_devices(
        flow: EDataFlow,
        state_mask: windows::Win32::Media::Audio::DEVICE_STATE,
    ) -> Result<Vec<(AudioEndpointCandidate, IMMDevice, EndpointStatus)>, AudioError> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| AudioError::Com(e.to_string()))?;
        let collection = enumerator
            .EnumAudioEndpoints(flow, state_mask)
            .map_err(|e| AudioError::Com(e.to_string()))?;
        let count = collection
            .GetCount()
            .map_err(|e| AudioError::Com(e.to_string()))?;
        let mut items = Vec::with_capacity(count as usize);
        for i in 0..count {
            let dev = collection
                .Item(i)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let cand = read_device_candidate(&dev)?;
            let state = dev.GetState().unwrap_or(DEVICE_STATE_UNPLUGGED);
            let status = if state == DEVICE_STATE_ACTIVE {
                EndpointStatus::Active
            } else if state == DEVICE_STATE_DISABLED {
                EndpointStatus::Disabled
            } else if state == DEVICE_STATE_UNPLUGGED {
                EndpointStatus::Unplugged
            } else {
                EndpointStatus::Unavailable
            };
            items.push((cand, dev, status));
        }
        Ok(items)
    }

    unsafe fn find_g6_render_device() -> Result<(AudioEndpointCandidate, IMMDevice), AudioError> {
        let items = enumerate_flow_devices(eRender, DEVICE_STATE_ACTIVE)?;
        let candidates: Vec<_> = items.iter().map(|(c, _, _)| c.clone()).collect();
        let matched_id = match_g6_endpoint(&candidates)
            .map(|c| c.id.clone())
            .ok_or(AudioError::EndpointNotFound)?;
        items
            .into_iter()
            .find(|(c, _, _)| c.id == matched_id)
            .map(|(c, dev, _)| (c, dev))
            .ok_or(AudioError::EndpointNotFound)
    }

    unsafe fn read_g6_capture_inputs() -> (Vec<InputEndpointSnapshot>, bool, bool) {
        let mut inputs = default_inputs_snapshot();
        let mask = windows::Win32::Media::Audio::DEVICE_STATE(
            DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0,
        );
        let Ok(devices) = enumerate_flow_devices(eCapture, mask) else {
            return (inputs, false, false);
        };

        let mut g6_ext_mic_state: Option<(bool, bool)> = None;

        for (cand, dev, status) in devices {
            if match_g6_endpoint(std::slice::from_ref(&cand)).is_none() {
                continue;
            }
            let Some(kind) = classify_capture_input_kind(&cand.friendly_name) else {
                continue;
            };
            let Some(slot) = inputs.iter_mut().find(|s| s.kind == kind) else {
                continue;
            };
            // Prefer Active over Disabled/Unplugged if duplicate names appear
            if slot.status == EndpointStatus::Active && status != EndpointStatus::Active {
                continue;
            }
            slot.status = status;
            slot.endpoint_name = Some(cand.friendly_name);
            if status == EndpointStatus::Active {
                if let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let scalar = vol.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                    let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    slot.volume = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
                    slot.muted = muted;
                    if kind == InputKind::ExternalMic {
                        g6_ext_mic_state = Some((true, muted));
                    }
                }
            }
        }

        if let Some((available, muted)) = g6_ext_mic_state {
            return (inputs, muted, available);
        }

        // Fall back to Windows default capture microphone for Ctrl+Alt+M status
        let mut mic_control_available = false;
        let mut mic_muted = false;
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(def_dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(vol) = def_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    mic_control_available = true;
                    mic_muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                }
            }
        }
        (inputs, mic_muted, mic_control_available)
    }

    unsafe fn apply_channel_balance(
        vol: &IAudioEndpointVolume,
        master_pct: u8,
        balance: i8,
    ) -> Result<(), AudioError> {
        let ch_count = vol.GetChannelCount().unwrap_or(0);
        let master = f32::from(master_pct.min(100)) / 100.0;
        let (left, right) = compute_balance_scalars(master_pct, balance);
        if ch_count < 2 {
            return vol
                .SetMasterVolumeLevelScalar(master, ptr::null())
                .map_err(|e| AudioError::Com(e.to_string()));
        }
        vol.SetChannelVolumeLevelScalar(0, left, ptr::null())
            .map_err(|e| AudioError::Com(e.to_string()))?;
        vol.SetChannelVolumeLevelScalar(1, right, ptr::null())
            .map_err(|e| AudioError::Com(e.to_string()))?;
        // For 5.1 (FL,FR,FC,LFE,BL,BR) and 7.1 (+SL,SR), keep FC & LFE unpanned while scaling by master volume
        if ch_count >= 6 {
            let _ = vol.SetChannelVolumeLevelScalar(2, master, ptr::null());
            let _ = vol.SetChannelVolumeLevelScalar(3, master, ptr::null());
            let _ = vol.SetChannelVolumeLevelScalar(4, left, ptr::null());
            let _ = vol.SetChannelVolumeLevelScalar(5, right, ptr::null());
        }
        if ch_count >= 8 {
            let _ = vol.SetChannelVolumeLevelScalar(6, left, ptr::null());
            let _ = vol.SetChannelVolumeLevelScalar(7, right, ptr::null());
        }
        Ok(())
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

    unsafe fn supports_pcm_format(
        client: &IAudioClient,
        channels: u16,
        mask: u32,
        sample_rate: u32,
        container_bits: u16,
        valid_bits: u16,
    ) -> bool {
        let ext = build_pcm_extensible(channels, sample_rate, container_bits, valid_bits, mask);
        let fmt_ptr = &ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;
        // Exclusive-mode IsFormatSupported requires ppClosestMatch == NULL and strictly S_OK (0);
        // S_FALSE (1) satisfies HRESULT::is_ok() but means unsupported.
        let hr = client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, fmt_ptr, None);
        hr.0 == 0
    }

    unsafe fn probe_layout_formats(
        client: &IAudioClient,
        layout: ChannelLayout,
    ) -> Vec<AudioFormatOption> {
        let (channels, mask) = layout.params();
        let mut out = Vec::new();
        for &rate in &CANDIDATE_SAMPLE_RATES {
            for &bits in &CANDIDATE_BIT_DEPTHS {
                let ok = if bits == 24 {
                    supports_pcm_format(client, channels, mask, rate, 24, 24)
                        || supports_pcm_format(client, channels, mask, rate, 32, 24)
                } else {
                    supports_pcm_format(client, channels, mask, rate, bits, bits)
                };
                if ok {
                    out.push(AudioFormatOption {
                        sample_rate: rate,
                        bits_per_sample: bits,
                    });
                }
            }
        }
        sort_formats_desc(out)
    }

    unsafe fn probe_supported_audio_matrix_on_dev(dev: &IMMDevice) -> SupportedAudioMatrix {
        let Ok(client) = dev.Activate::<IAudioClient>(CLSCTX_ALL, None) else {
            return SupportedAudioMatrix::default();
        };
        SupportedAudioMatrix {
            stereo: probe_layout_formats(&client, ChannelLayout::Stereo),
            surround51: probe_layout_formats(&client, ChannelLayout::Surround51),
            surround71: probe_layout_formats(&client, ChannelLayout::Surround71),
        }
    }

    pub fn probe_supported_audio_matrix() -> Result<SupportedAudioMatrix, AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (_cand, dev) = find_g6_render_device()?;
            Ok(probe_supported_audio_matrix_on_dev(&dev))
        }
    }

    pub fn read_audio_snapshot_for_mode(
        direct_mode: bool,
        optical_active: bool,
    ) -> Result<AudioSnapshot, AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (inputs, mic_muted, mic_control_available) = read_g6_capture_inputs();
            let (cand, dev) = find_g6_render_device()?;
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let scalar = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let balance = if vol.GetChannelCount().unwrap_or(0) >= 2 {
                let l = vol.GetChannelVolumeLevelScalar(0).unwrap_or(scalar);
                let r = vol.GetChannelVolumeLevelScalar(1).unwrap_or(scalar);
                balance_from_channel_scalars(l, r)
            } else {
                0
            };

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
                    if base.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16 && usize::from(base.cbSize) >= 22 {
                        let valid_bits = std::ptr::addr_of!(
                            (*(fmt_ptr as *const WAVEFORMATEXTENSIBLE)).Samples.wValidBitsPerSample
                        )
                        .read_unaligned();
                        if valid_bits != 0 {
                            bits = valid_bits;
                        }
                    }
                    CoTaskMemFree(Some(fmt_ptr as *const c_void));
                }
            }

            let channel_layout = ChannelLayout::from_channels(channels);
            let matrix = probe_supported_audio_matrix_on_dev(&dev);
            let (supported_channel_layouts, supported_formats) =
                filter_capabilities_for_mode(&matrix, channel_layout, direct_mode, optical_active);

            let is_default_playback = CoCreateInstance::<_, IMMDeviceEnumerator>(
                &MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            )
            .ok()
            .and_then(|en| en.GetDefaultAudioEndpoint(eRender, eConsole).ok())
            .and_then(|def_dev| def_dev.GetId().ok())
            .map(|id_pw| {
                let def_id = id_pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id_pw.0 as *const c_void));
                def_id.eq_ignore_ascii_case(&cand.id)
            })
            .unwrap_or(true);

            Ok(AudioSnapshot {
                endpoint_found: true,
                endpoint_name: Some(cand.friendly_name),
                volume: (scalar.clamp(0.0, 1.0) * 100.0).round() as u8,
                muted,
                balance,
                format: AudioFormatPreset::from_params(sample_rate, bits).unwrap_or_default(),
                channel_layout,
                sample_rate,
                bits_per_sample: bits,
                channels,
                is_default_playback,
                last_format_error: None,
                supported_formats,
                supported_channel_layouts,
                inputs,
                mic_muted,
                mic_control_available,
            })
        }
    }

    pub fn read_audio_snapshot() -> Result<AudioSnapshot, AudioError> {
        read_audio_snapshot_for_mode(false, false)
    }

    pub fn set_volume_and_mute_balanced(
        volume_pct: Option<u8>,
        muted: Option<bool>,
        balance: Option<i8>,
    ) -> Result<(), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (_cand, dev) = find_g6_render_device()?;
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let apply_vol = |pct: u8| -> Result<(), AudioError> {
                if let Some(bal) = balance {
                    apply_channel_balance(&vol, pct, bal)
                } else {
                    let scalar = f32::from(pct.min(100)) / 100.0;
                    vol.SetMasterVolumeLevelScalar(scalar, ptr::null())
                        .map_err(|e| AudioError::Com(e.to_string()))
                }
            };
            // Mute BEFORE changing volume when muting to avoid a momentary loud spike;
            // adjust volume BEFORE unmuting when unmuting for the same reason.
            if should_mute_before_volume(muted) {
                vol.SetMute(true, ptr::null())
                    .map_err(|e| AudioError::Com(e.to_string()))?;
                if let Some(pct) = volume_pct {
                    apply_vol(pct)?;
                }
            } else {
                if let Some(pct) = volume_pct {
                    apply_vol(pct)?;
                }
                if let Some(m) = muted {
                    vol.SetMute(m, ptr::null())
                        .map_err(|e| AudioError::Com(e.to_string()))?;
                }
            }
            Ok(())
        }
    }

    pub fn set_volume_and_mute(volume_pct: Option<u8>, muted: Option<bool>) -> Result<(), AudioError> {
        set_volume_and_mute_balanced(volume_pct, muted, None)
    }

    pub fn set_balance(balance: i8) -> Result<u8, AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (_cand, dev) = find_g6_render_device()?;
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let live_scalar = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let live_pct = (live_scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
            apply_channel_balance(&vol, live_pct, balance)?;
            Ok(live_pct)
        }
    }

    pub fn set_input_volume_and_mute(
        kind: InputKind,
        volume_pct: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let devices = enumerate_flow_devices(eCapture, DEVICE_STATE_ACTIVE)?;
            let target = devices.into_iter().find(|(cand, _, status)| {
                *status == EndpointStatus::Active
                    && match_g6_endpoint(std::slice::from_ref(cand)).is_some()
                    && classify_capture_input_kind(&cand.friendly_name) == Some(kind)
            });
            let Some((_cand, dev, _)) = target else {
                return Err(AudioError::EndpointNotFound);
            };
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            if let Some(pct) = volume_pct {
                let scalar = f32::from(pct.min(100)) / 100.0;
                vol.SetMasterVolumeLevelScalar(scalar, ptr::null())
                    .map_err(|e| AudioError::Com(e.to_string()))?;
            }
            if let Some(m) = muted {
                vol.SetMute(m, ptr::null())
                    .map_err(|e| AudioError::Com(e.to_string()))?;
            }
            Ok(())
        }
    }

    pub fn toggle_active_mic_mute() -> Result<(bool, String), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            // Prefer active G6 External Mic if present, else fall back to Windows default capture mic.
            let g6_mic = enumerate_flow_devices(eCapture, DEVICE_STATE_ACTIVE)
                .ok()
                .and_then(|devs| {
                    devs.into_iter().find(|(cand, _, status)| {
                        *status == EndpointStatus::Active
                            && match_g6_endpoint(std::slice::from_ref(cand)).is_some()
                            && classify_capture_input_kind(&cand.friendly_name)
                                == Some(InputKind::ExternalMic)
                    })
                });
            let (name, dev) = if let Some((cand, dev, _)) = g6_mic {
                (cand.friendly_name, dev)
            } else {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| AudioError::Com(e.to_string()))?;
                let dev = enumerator
                    .GetDefaultAudioEndpoint(eCapture, eConsole)
                    .map_err(|_| AudioError::EndpointNotFound)?;
                let name = read_device_candidate(&dev)
                    .map(|c| c.friendly_name)
                    .unwrap_or_else(|_| "Microphone".to_string());
                (name, dev)
            };
            let vol: IAudioEndpointVolume = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let current = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let next = !current;
            vol.SetMute(next, ptr::null())
                .map_err(|e| AudioError::Com(e.to_string()))?;
            Ok((next, name))
        }
    }

    pub fn set_format_and_channels_raw(
        sample_rate: u32,
        bits_per_sample: u16,
        layout: ChannelLayout,
    ) -> Result<(), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (cand, dev) = find_g6_render_device()?;
            let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let dev_id = HSTRING::from(cand.id.as_str());
            let (channels, mask) = layout.params();
            let (container_bits, valid_bits) = if bits_per_sample == 24 {
                let packed_ok = dev
                    .Activate::<IAudioClient>(CLSCTX_ALL, None)
                    .ok()
                    .map(|client| supports_pcm_format(&client, channels, mask, sample_rate, 24, 24))
                    .unwrap_or(true);
                if packed_ok {
                    (24, 24)
                } else {
                    (32, 24)
                }
            } else {
                (bits_per_sample, bits_per_sample)
            };
            let endpoint_ext =
                build_pcm_extensible(channels, sample_rate, container_bits, valid_bits, mask);
            let mix_ext = build_float32_mix_extensible(channels, sample_rate, mask);
            let endpoint_ptr = &endpoint_ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;
            let mix_ptr = &mix_ext as *const WAVEFORMATEXTENSIBLE as *const WAVEFORMATEX;
            let hr = policy.set_device_format(PCWSTR(dev_id.as_ptr()), endpoint_ptr, mix_ptr);
            if hr.is_ok() {
                // Keep PhysicalSpeakers & FullRangeSpeakers aligned with the new channel mask
                // so Windows Audio Engine and Creative APO never route channels with stale masks.
                let pv = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(mask);
                for (label, pkey) in [
                    ("PhysicalSpeakers", PKEY_AUDIO_ENDPOINT_PHYSICAL_SPEAKERS),
                    ("FullRangeSpeakers", PKEY_AUDIO_ENDPOINT_FULL_RANGE_SPEAKERS),
                ] {
                    let p_hr = policy.set_property_value(
                        PCWSTR(dev_id.as_ptr()),
                        0,
                        &pkey as *const _ as *const c_void,
                        &pv as *const _ as *const c_void,
                    );
                    if !p_hr.is_ok() {
                        crate::system::log_warn(&format!(
                            "set_property_value({label}, mask=0x{mask:X}) failed: 0x{:08X}",
                            p_hr.0 as u32
                        ));
                    }
                }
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

    pub fn set_format_and_channels(
        format: AudioFormatPreset,
        layout: ChannelLayout,
    ) -> Result<(), AudioError> {
        let (sample_rate, _container_bits, valid_bits) = format.params();
        set_format_and_channels_raw(sample_rate, valid_bits, layout)
    }

    pub fn set_g6_default_playback() -> Result<(), AudioError> {
        let _com = ComGuard::init()?;
        unsafe {
            let (cand, _dev) = find_g6_render_device()?;
            let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
                .map_err(|e| AudioError::Com(e.to_string()))?;
            let dev_id = HSTRING::from(cand.id.as_str());
            for role in 0u32..3u32 {
                let hr = policy.set_default_endpoint(PCWSTR(dev_id.as_ptr()), role);
                if !hr.is_ok() {
                    return match classify_policy_hresult(hr.0) {
                        PolicyErrorKind::AccessDeniedRequiresElevation => {
                            Err(AudioError::ElevationRequired)
                        }
                        _ => Err(AudioError::Com(format!(
                            "SetDefaultEndpoint(role={role}) failed: 0x{:08X}",
                            hr.0 as u32
                        ))),
                    };
                }
            }
            Ok(())
        }
    }

    pub fn play_channel_test_tone_with_progress<F>(mut on_channel: F) -> Result<(), AudioError>
    where
        F: FnMut(Option<&'static str>),
    {
        let _guard = TestToneGuard::acquire()?;
        let _com = ComGuard::init()?;

        let run_once = |on_channel: &mut F| -> Result<(), AudioError> {
            unsafe {
            let (_cand, dev) = find_g6_render_device()?;
            if let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                if vol.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                    return Err(AudioError::AudioMuted);
                }
            }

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

            if sample_rate == 0
                || channels == 0
                || block_align == 0
                || (bits != 32 && bits != 24 && bits != 16)
            {
                CoTaskMemFree(Some(mix_ptr as *const c_void));
                return Err(AudioError::UnsupportedFormat);
            }

            let mut default_period: i64 = 100_000; // 10 ms fallback
            let mut min_period: i64 = 0;
            let _ = client.GetDevicePeriod(Some(&mut default_period), Some(&mut min_period));
            let hns_buf = (default_period.max(100_000) * 4).clamp(400_000, 1_200_000);

            let init_res =
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, hns_buf, 0, mix_ptr, None);
            CoTaskMemFree(Some(mix_ptr as *const c_void));
            init_res.map_err(|e| AudioError::Com(e.to_string()))?;

            let buf_frames = client
                .GetBufferSize()
                .map_err(|e| AudioError::Com(e.to_string()))? as usize;
            let render: IAudioRenderClient = client
                .GetService()
                .map_err(|e| AudioError::Com(e.to_string()))?;

            let tone_frames = ((sample_rate as f64) * 0.36) as usize;
            let gap_frames = ((sample_rate as f64) * 0.18) as usize;
            let slot_frames = tone_frames + gap_frames;
            let signal_frames = slot_frames * channels;
            let tail_silence_frames = ((sample_rate as f64) * 0.25) as usize;
            let total_frames = signal_frames + tail_silence_frames;
            let bytes_per_sample = usize::from(bits / 8);

            let write_frames = |start_frame: usize, count: usize| -> Result<(), AudioError> {
                let ptr = render
                    .GetBuffer(count as u32)
                    .map_err(|e| AudioError::Com(e.to_string()))?;
                let slice = std::slice::from_raw_parts_mut(ptr, count * block_align);
                slice.fill(0);

                let all_silent = start_frame >= signal_frames;
                if !all_silent {
                    for i in 0..count {
                        let f = start_frame + i;
                        if f >= signal_frames {
                            break;
                        }
                        let ch = (f / slot_frames).min(channels - 1);
                        let pos = f % slot_frames;
                        if pos >= tone_frames {
                            continue;
                        }
                        let sample =
                            channel_test_sample(ch, channels, pos, tone_frames, sample_rate);
                        let off = i * block_align + ch * bytes_per_sample;
                        if let Some(dest) = slice.get_mut(off..off + bytes_per_sample) {
                            if is_float && bytes_per_sample == 4 {
                                dest.copy_from_slice(&sample.to_le_bytes());
                            } else if bytes_per_sample == 4 {
                                let v = (sample.clamp(-1.0, 1.0) * i32::MAX as f32) as i32;
                                dest.copy_from_slice(&v.to_le_bytes());
                            } else if bytes_per_sample == 3 {
                                let v = (sample.clamp(-1.0, 1.0) * 8_388_607.0) as i32;
                                let le = v.to_le_bytes();
                                dest.copy_from_slice(&le[..3]);
                            } else if bytes_per_sample == 2 {
                                let v = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                                dest.copy_from_slice(&v.to_le_bytes());
                            }
                        }
                    }
                }
                let flags = if all_silent {
                    AUDCLNT_BUFFERFLAGS_SILENT.0 as u32
                } else {
                    0
                };
                render
                    .ReleaseBuffer(count as u32, flags)
                    .map_err(|e| AudioError::Com(e.to_string()))?;
                Ok(())
            };

            let mut frame_idx = 0usize;
            let prefill = buf_frames.min(total_frames);
            if prefill > 0 {
                write_frames(0, prefill)?;
                frame_idx = prefill;
            }

            let sleep_ms = ((default_period / 10_000) / 2).clamp(4, 12) as u64;
            let total_secs = total_frames as f64 / sample_rate as f64;
            let deadline =
                std::time::Instant::now() + std::time::Duration::from_secs_f64(total_secs + 4.0);
            let mut active_step: Option<&'static str> = None;

            client.Start().map_err(|e| AudioError::Com(e.to_string()))?;

            let mut emit_progress = |queued: usize, padding: usize| {
                let played = queued.saturating_sub(padding);
                let next_step = if played < signal_frames {
                    let ch = (played / slot_frames).min(CHANNEL_TEST_LABELS.len() - 1);
                    Some(CHANNEL_TEST_LABELS[ch])
                } else {
                    None
                };
                if next_step != active_step {
                    active_step = next_step;
                    on_channel(active_step);
                }
            };

            while frame_idx < total_frames {
                if std::time::Instant::now() >= deadline {
                    let _ = client.Stop();
                    let _ = client.Reset();
                    return Err(AudioError::Com("WASAPI render timeout".into()));
                }
                let padding = client.GetCurrentPadding().unwrap_or(0) as usize;
                emit_progress(frame_idx, padding);
                let available = buf_frames.saturating_sub(padding);
                if available == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
                    continue;
                }
                let to_write = available.min(total_frames - frame_idx);
                if let Err(err) = write_frames(frame_idx, to_write) {
                    let _ = client.Stop();
                    let _ = client.Reset();
                    return Err(err);
                }
                frame_idx += to_write;
            }

            while std::time::Instant::now() < deadline {
                let padding = client.GetCurrentPadding().unwrap_or(0) as usize;
                emit_progress(frame_idx, padding);
                if padding == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
            }
            // Extra device period while silence plays so Creative APO & USB FIFO drain cleanly.
            let flush_ms = (default_period / 10_000).clamp(20, 40) as u64;
            std::thread::sleep(std::time::Duration::from_millis(flush_ms));
            let _ = client.Stop();
            let _ = client.Reset();
            Ok(())
            }
        };

        let result = match run_once(&mut on_channel) {
            Err(AudioError::Com(ref msg)) if msg.contains("0x88890004") => {
                std::thread::sleep(std::time::Duration::from_millis(150));
                run_once(&mut on_channel)
            }
            other => other,
        };

        on_channel(None);
        result
    }

    pub fn play_channel_test_tone() -> Result<(), AudioError> {
        play_channel_test_tone_with_progress(|_| {})
    }

    pub fn running_exe_names() -> HashSet<String> {
        let mut names = HashSet::new();
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return names;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    if !name.is_empty() {
                        names.insert(name.to_ascii_lowercase());
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
        names
    }

    pub fn is_sb_command_running() -> bool {
        running_exe_names().contains("creative.sbcommand.exe")
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn probe_supported_audio_matrix() -> Result<SupportedAudioMatrix, AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn read_audio_snapshot_for_mode(
        _direct_mode: bool,
        _optical_active: bool,
    ) -> Result<AudioSnapshot, AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn read_audio_snapshot() -> Result<AudioSnapshot, AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_volume_and_mute(_: Option<u8>, _: Option<bool>) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_volume_and_mute_balanced(
        _: Option<u8>,
        _: Option<bool>,
        _: Option<i8>,
    ) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_balance(_: i8) -> Result<u8, AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_input_volume_and_mute(
        _: InputKind,
        _: Option<u8>,
        _: Option<bool>,
    ) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn toggle_active_mic_mute() -> Result<(bool, String), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_format_and_channels_raw(
        _: u32,
        _: u16,
        _: ChannelLayout,
    ) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_format_and_channels(_: AudioFormatPreset, _: ChannelLayout) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn set_g6_default_playback() -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn play_channel_test_tone_with_progress<F: FnMut(Option<&'static str>)>(
        _: F,
    ) -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn play_channel_test_tone() -> Result<(), AudioError> {
        Err(AudioError::EndpointNotFound)
    }
    pub fn running_exe_names() -> HashSet<String> {
        HashSet::new()
    }
    pub fn is_sb_command_running() -> bool {
        false
    }
}

pub use platform::{
    is_sb_command_running, play_channel_test_tone, play_channel_test_tone_with_progress,
    probe_supported_audio_matrix, read_audio_snapshot, read_audio_snapshot_for_mode,
    running_exe_names, set_balance, set_format_and_channels, set_format_and_channels_raw,
    set_g6_default_playback, set_input_volume_and_mute, set_volume_and_mute,
    set_volume_and_mute_balanced, toggle_active_mic_mute,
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

    #[test]
    fn test_balance_scalars_and_round_trip_inference() {
        assert_eq!(compute_balance_scalars(80, 0), (0.8, 0.8));
        let (l_left, r_left) = compute_balance_scalars(80, -50);
        assert!((l_left - 0.8).abs() < 0.001);
        assert!((r_left - 0.4).abs() < 0.001);
        assert_eq!(balance_from_channel_scalars(l_left, r_left), -50);

        let (l_right, r_right) = compute_balance_scalars(100, 100);
        assert!((l_right - 0.0).abs() < 0.001);
        assert!((r_right - 1.0).abs() < 0.001);
        assert_eq!(balance_from_channel_scalars(l_right, r_right), 100);

        // Zero master volume safely returns 0 balance without NaN
        assert_eq!(compute_balance_scalars(0, -40), (0.0, 0.0));
        assert_eq!(balance_from_channel_scalars(0.0, 0.0), 0);
    }

    #[test]
    fn test_classify_capture_input_kind_supports_en_and_ru_and_excludes_what_u_hear() {
        assert_eq!(
            classify_capture_input_kind("External Mic (Sound BlasterX G6)"),
            Some(InputKind::ExternalMic)
        );
        assert_eq!(
            classify_capture_input_kind("Внешний микрофон (Sound BlasterX G6)"),
            Some(InputKind::ExternalMic)
        );
        assert_eq!(
            classify_capture_input_kind("Line-In (Sound BlasterX G6)"),
            Some(InputKind::LineIn)
        );
        assert_eq!(
            classify_capture_input_kind("Линейный вход (Sound BlasterX G6)"),
            Some(InputKind::LineIn)
        );
        assert_eq!(
            classify_capture_input_kind("S/PDIF-In (Sound BlasterX G6)"),
            Some(InputKind::SpdifIn)
        );
        assert_eq!(
            classify_capture_input_kind("Оптический вход (Sound BlasterX G6)"),
            Some(InputKind::SpdifIn)
        );
        assert_eq!(classify_capture_input_kind("What U Hear (Sound BlasterX G6)"), None);
        assert_eq!(default_inputs_snapshot().len(), 4);
    }

    fn sample_g6_matrix() -> SupportedAudioMatrix {
        let mut stereo = Vec::new();
        for &rate in &[384_000, 192_000, 96_000, 88_200, 48_000, 44_100] {
            for &bits in &[32, 24, 16] {
                stereo.push(AudioFormatOption {
                    sample_rate: rate,
                    bits_per_sample: bits,
                });
            }
        }
        let mut surround = Vec::new();
        for &rate in &[96_000, 88_200, 48_000, 44_100] {
            for &bits in &[32, 24, 16] {
                surround.push(AudioFormatOption {
                    sample_rate: rate,
                    bits_per_sample: bits,
                });
            }
        }
        SupportedAudioMatrix {
            stereo,
            surround51: surround.clone(),
            surround71: surround,
        }
    }

    #[test]
    fn test_filter_capabilities_for_direct_and_dsp_modes() {
        let matrix = sample_g6_matrix();

        // Direct Mode: Stereo only, full rate range up to 384 kHz
        let (direct_layouts, direct_formats) =
            filter_capabilities_for_mode(&matrix, ChannelLayout::Surround51, true, false);
        assert_eq!(direct_layouts, vec![ChannelLayout::Stereo]);
        assert!(direct_formats.iter().any(|f| f.sample_rate == 384_000));
        assert_eq!(
            direct_formats[0],
            AudioFormatOption {
                sample_rate: 384_000,
                bits_per_sample: 32
            }
        );

        // DSP Mode: Stereo / 5.1 / 7.1, capped at 96 kHz
        let (dsp_layouts, dsp_formats) =
            filter_capabilities_for_mode(&matrix, ChannelLayout::Stereo, false, false);
        assert_eq!(
            dsp_layouts,
            vec![
                ChannelLayout::Stereo,
                ChannelLayout::Surround51,
                ChannelLayout::Surround71
            ]
        );
        assert!(dsp_formats.iter().all(|f| f.sample_rate <= DSP_MODE_MAX_SAMPLE_RATE));
        assert!(!dsp_formats.iter().any(|f| f.sample_rate == 192_000));
        assert!(!dsp_formats.iter().any(|f| f.sample_rate == 384_000));
        assert_eq!(dsp_formats[0].sample_rate, 96_000);
    }

    #[test]
    fn test_filter_capabilities_for_optical_mode_caps_bits_and_rate() {
        let matrix = sample_g6_matrix();
        for direct_mode in [false, true] {
            let (layouts, formats) =
                filter_capabilities_for_mode(&matrix, ChannelLayout::Surround71, direct_mode, true);
            assert_eq!(layouts, vec![ChannelLayout::Stereo]);
            assert!(!formats.is_empty());
            assert!(formats
                .iter()
                .all(|f| f.bits_per_sample <= OPTICAL_MAX_BITS && f.sample_rate <= OPTICAL_MAX_SAMPLE_RATE));
            assert!(!formats.iter().any(|f| f.bits_per_sample == 32));
            assert!(!formats.iter().any(|f| f.sample_rate == 192_000));
            assert!(!formats.iter().any(|f| f.sample_rate == 384_000));
            assert_eq!(
                formats[0],
                AudioFormatOption {
                    sample_rate: 96_000,
                    bits_per_sample: 24,
                }
            );
        }
    }

    #[test]
    fn test_pick_compatible_format_preserves_preference_and_steps_down_rate() {
        let matrix = sample_g6_matrix();
        let (_, dsp_51) =
            filter_capabilities_for_mode(&matrix, ChannelLayout::Surround51, false, false);

        // Exact match preserved
        assert_eq!(
            pick_compatible_format(&dsp_51, 24, 48_000),
            Some(AudioFormatOption {
                sample_rate: 48_000,
                bits_per_sample: 24
            })
        );
        // 32-bit 384 kHz steps down to 32-bit 96 kHz
        assert_eq!(
            pick_compatible_format(&dsp_51, 32, 384_000),
            Some(AudioFormatOption {
                sample_rate: 96_000,
                bits_per_sample: 32
            })
        );
        // Missing bit depth falls back to highest rate <= preferred_rate, then highest bits
        let only_24_16 = vec![
            AudioFormatOption {
                sample_rate: 96_000,
                bits_per_sample: 24,
            },
            AudioFormatOption {
                sample_rate: 96_000,
                bits_per_sample: 16,
            },
        ];
        assert_eq!(
            pick_compatible_format(&only_24_16, 32, 192_000),
            Some(AudioFormatOption {
                sample_rate: 96_000,
                bits_per_sample: 24
            })
        );
        assert_eq!(pick_compatible_format(&[], 24, 48_000), None);
    }

    #[test]
    fn test_channel_test_sample_bounds_and_envelopes() {
        let sr = 48_000u32;
        let tone_frames = (sr as f64 * 0.36) as usize;
        // Start and end near zero (click-free)
        assert!(channel_test_sample(0, 2, 0, tone_frames, sr).abs() < 0.001);
        assert!(channel_test_sample(0, 2, tone_frames - 1, tone_frames, sr).abs() < 0.01);
        assert_eq!(channel_test_sample(0, 2, tone_frames, tone_frames, sr), 0.0);

        let mut peak = 0.0f32;
        for ch in 0..8 {
            for pos in (0..tone_frames).step_by(37) {
                let s = channel_test_sample(ch, 8, pos, tone_frames, sr);
                assert!(s.is_finite() && s.abs() <= 0.25);
                peak = peak.max(s.abs());
            }
        }
        assert!(peak > 0.12 && peak <= 0.25);
    }
}
