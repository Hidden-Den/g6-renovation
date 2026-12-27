//! Tauri IPC commands and shared backend orchestration.

use crate::autoeq::{
    autoeq_catalog, compute_auto_preamp_db, find_autoeq_entry, parse_autoeq_txt, AutoEqEntry,
    PeqBand, TxtEqImportPreview,
};
use crate::autoprofiles::{
    default_autoprofiles_path, AutoProfileAction, AutoProfileEngine, AutoProfileRule,
    AutoProfilesConfig, ForegroundUpdate, HotkeyBindings, SavedAudioState,
};
use crate::g6_hid::{G6Command, G6WorkerHandle, HidConnectionState, HidError, HidSnapshot};
use crate::hotkeys::{validate_hotkey_bindings, HotkeyAction};
use crate::profiles::{
    default_profiles_path, discover_sb_command_dir, scan_sb_command_dir, DspOutputSnapshot,
    ProfileStore, SbImportCandidate, SbImportScanResult, SoundProfile,
};
use crate::protocol::{
    DacFilter, DecoderMode, EqState, LightingMode, MicSwitch, OutputTarget, RgbColor, SbxEffect,
    SbxState, SmartVolumeMode, SpdifOutMode,
};
use crate::software_dsp::{
    compute_peq_auto_preamp_db, connect_apo_with_uac_fallback, detect_apo_status,
    disconnect_apo_with_uac_fallback, geq10_to_peq, legacy_appdata_dsp_path,
    migrate_legacy_apo_include_if_needed, pad_peq_bands, render_dsp_config,
    write_active_dsp_atomic, ApoError, CrossfeedMode, SoftwareDspStatus, EQUALIZER_APO_URL,
    OPTICAL_VOL_MAX_DB, OPTICAL_VOL_MIN_DB, PEQ_BAND_COUNT,
};
use crate::state::{
    default_state_path, is_optical_active, AppStateSnapshot, CloseBehavior, OutputVolumeMemory,
    PersistedState, SpeakerConnection, WindowBounds,
};
use crate::system::{
    export_logs_bundle as write_logs_bundle, format_diagnostic_report, get_autostart_enabled,
    log_info, log_warn, open_external_url, open_logs_folder as launch_logs_folder, read_recent_logs,
    set_autostart_enabled, default_log_file_path, SystemEventPump,
};
use crate::win_audio::{
    clamp_balance, filter_capabilities_for_mode, pick_compatible_format,
    play_channel_test_tone_with_progress, probe_supported_audio_matrix,
    read_audio_snapshot_for_mode, running_exe_names, set_balance as apply_audio_balance,
    set_format_and_channels_raw, set_input_volume_and_mute, set_volume_and_mute,
    set_volume_and_mute_balanced, toggle_active_mic_mute, AudioError, AudioSnapshot,
    ChannelLayout, InputKind, DSP_MODE_MAX_SAMPLE_RATE, OPTICAL_MAX_BITS,
    OPTICAL_MAX_SAMPLE_RATE,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

pub const EVENT_STATE_CHANGED: &str = "g6-state-changed";
pub const EVENT_CHANNEL_TEST_STEP: &str = "g6-channel-test-step";

fn read_audio_after_reenum(
    direct_mode: bool,
    optical_active: bool,
) -> Result<AudioSnapshot, AudioError> {
    let mut last_err = AudioError::EndpointNotFound;
    for attempt in 0..10 {
        match read_audio_snapshot_for_mode(direct_mode, optical_active) {
            Ok(snap) if !snap.supported_formats.is_empty() || attempt == 9 => return Ok(snap),
            Ok(_) => {
                // Transient Activate::<IAudioClient> failure can return empty capabilities during re-enum.
                last_err = AudioError::Com("Audio capability probe returned empty matrix".into());
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(AudioError::EndpointNotFound) => {
                last_err = AudioError::EndpointNotFound;
                if attempt < 9 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            Err(AudioError::Com(msg)) => {
                last_err = AudioError::Com(msg);
                if attempt < 9 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_err)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl From<HidError> for CommandError {
    fn from(err: HidError) -> Self {
        let code = match err {
            HidError::ControlInterfaceNotFound => "ERR_HID_NOT_FOUND",
            HidError::UnsupportedSpdifStereoMix => "ERR_SPDIF_UNSUPPORTED",
            HidError::UnsupportedLightingMode => "ERR_LIGHTING_UNSUPPORTED",
            HidError::ReenumerationTimeout => "ERR_USB_REENUM",
            HidError::ResponseTimeout => "ERR_HID_TIMEOUT",
            HidError::WorkerClosed => "ERR_HID_WORKER",
            HidError::Transport(_) => "ERR_HID_IO",
            HidError::InvalidParameter(_) => "ERR_INVALID_PARAM",
        };
        Self {
            code: code.to_string(),
            message: err.to_string(),
        }
    }
}

impl From<AudioError> for CommandError {
    fn from(err: AudioError) -> Self {
        let code = match err {
            AudioError::EndpointNotFound => "ERR_AUDIO_NOT_FOUND",
            AudioError::ElevationRequired => "ERR_AUDIO_UAC",
            AudioError::UnsupportedFormat => "ERR_AUDIO_FORMAT",
            AudioError::AudioMuted => "ERR_AUDIO_MUTED",
            AudioError::TestToneBusy => "ERR_TEST_BUSY",
            AudioError::Com(_) => "ERR_AUDIO_COM",
        };
        Self {
            code: code.to_string(),
            message: err.to_string(),
        }
    }
}

impl From<ApoError> for CommandError {
    fn from(err: ApoError) -> Self {
        let code = match err {
            ApoError::NotInstalled => "ERR_APO_NOT_FOUND",
            ApoError::PermissionDenied => "ERR_APO_PERM",
            ApoError::UacCancelled => "ERR_APO_UAC_CANCELLED",
            ApoError::InvalidPath => "ERR_APO_PATH",
            ApoError::Io(_) => "ERR_APO_IO",
        };
        Self {
            code: code.to_string(),
            message: err.to_string(),
        }
    }
}

/// Determines whether volume/mute should be applied before switching the physical output relay
/// to prevent momentary loud bursts (apply first whenever target is muted or quieter).
pub fn should_apply_volume_before_switch(
    current: OutputVolumeMemory,
    target: OutputVolumeMemory,
) -> bool {
    target.muted || (!current.muted && target.volume < current.volume)
}

/// Outcome of applying an incoming HID snapshot onto application state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalOutputAction {
    None,
    ApplyRemembered(OutputVolumeMemory),
}

/// Apply an incoming `HidSnapshot` to `AppStateSnapshot`:
/// - On initial connect (`prev != Connected` -> `Connected`), sync live audio into the confirmed output's memory.
/// - On an unsolicited external output switch (`is_unsolicited && prev == Connected && prev_output != new_output`),
///   save the live audio into `prev_output`'s memory and return the remembered volume/mute for `new_output` to apply.
///   Command-originated output switches (`is_unsolicited == false`) are reconciled exclusively by `switch_output_inner`.
pub fn reconcile_hid_update(
    state: &mut AppStateSnapshot,
    next_hid: HidSnapshot,
    is_unsolicited: bool,
) -> ExternalOutputAction {
    let prev_conn = state.hid.connection;
    let prev_output = state.hid.output;
    state.hid = next_hid;

    if state.hid.spdif_mode == SpdifOutMode::Direct {
        state.output_memory.speaker_connection = SpeakerConnection::Optical;
    }

    if state.hid.connection != HidConnectionState::Connected || !state.audio.endpoint_found {
        return ExternalOutputAction::None;
    }

    let live = OutputVolumeMemory::clamped(state.audio.volume, state.audio.muted);
    if prev_conn != HidConnectionState::Connected {
        state.output_memory.set_output_memory(state.hid.output, live);
        return ExternalOutputAction::None;
    }

    if is_unsolicited && prev_output != state.hid.output {
        let mut target_mem =
            state
                .output_memory
                .switch_output_memory(prev_output, state.hid.output, live.volume, live.muted);
        let next_optical = is_optical_active(
            state.hid.output,
            state.output_memory.speaker_connection,
            state.hid.spdif_mode,
        );
        if next_optical {
            // Optical speakers have no UI mute toggle; never enter optical mode stuck muted.
            target_mem.muted = false;
        }
        state.audio.volume = target_mem.volume;
        state.audio.muted = target_mem.muted;
        return ExternalOutputAction::ApplyRemembered(target_mem);
    }

    ExternalOutputAction::None
}

pub struct BackendState {
    pub hid: G6WorkerHandle,
    pub snapshot: Arc<Mutex<AppStateSnapshot>>,
    pub state_path: PathBuf,
    pub profiles_path: PathBuf,
    pub profiles: Arc<Mutex<ProfileStore>>,
    pub autoprofiles_path: PathBuf,
    pub autoprofiles: Arc<Mutex<AutoProfilesConfig>>,
    pub auto_engine: Arc<Mutex<AutoProfileEngine>>,
    /// Serializes evaluate + apply across foreground hook events and the 3s background poller.
    pub auto_eval_lock: Mutex<()>,
    pub system_pump: Mutex<Option<Arc<SystemEventPump>>>,
    pub flushing_pending_profile: AtomicBool,
    pub direct_mode_in_flight: AtomicUsize,
    pub direct_audio_syncing: AtomicBool,
    pub direct_audio_sync_gen: AtomicU64,
    pub ext_dsp_gen: AtomicU64,
    pub dsp_param_seq: Mutex<HashMap<String, u64>>,
    pub audio_write_lock: Arc<Mutex<()>>,
    pub volume_seq: AtomicU64,
    pub apo_config_path: PathBuf,
    pub apo_active_path: PathBuf,
    /// Outermost leaf I/O lock for Equalizer APO files; never hold while acquiring other locks.
    pub apo_io_lock: Mutex<()>,
    pub window_bounds: Mutex<Option<WindowBounds>>,
    pub bounds_dirty: AtomicBool,
    pub app_exiting: AtomicBool,
}

fn resolve_pending_dsp(store: &ProfileStore, output: OutputTarget) -> Option<DspOutputSnapshot> {
    store
        .active_profile_id
        .as_deref()
        .and_then(|id| store.find(id))
        .map(|p| DspOutputSnapshot {
            sbx_master: p.sbx_master,
            scout_mode: p.scout_mode,
            sbx: p.sbx.clone(),
            eq: p.eq.clone(),
        })
        .or_else(|| store.dsp_snapshot_for(output).cloned())
}

/// Overlay a pending Direct Mode profile or remembered manual DSP snapshot onto `state.hid`
/// so HID worker refreshes while Direct Mode is active never clobber the state saved behind the bypass.
pub fn overlay_pending_direct_profile(state: &mut AppStateSnapshot, store: &ProfileStore) {
    if !state.hid.direct_mode || !store.pending_direct_apply {
        return;
    }
    if let Some(dsp) = resolve_pending_dsp(store, state.hid.output) {
        state.hid.sbx_active = dsp.sbx_master;
        state.hid.scout_active = dsp.scout_mode;
        state.hid.dsp.sbx = dsp.sbx;
        state.hid.dsp.eq = dsp.eq;
    }
}

fn sync_profile_fields(guard: &mut AppStateSnapshot, store: &ProfileStore) {
    guard.profiles = store.profiles.clone();
    guard.active_profile_id = store.active_profile_id.clone();
    guard.headphones_profile_id = store.headphones_profile_id.clone();
    guard.speakers_profile_id = store.speakers_profile_id.clone();
    guard.headphones_quick_ids = store.quick_ids_for(OutputTarget::Headphones);
    guard.speakers_quick_ids = store.quick_ids_for(OutputTarget::Speakers);
    guard.deleted_builtin_count = store.deleted_builtin_ids.len();
}

/// Silently store a selected profile behind an active Direct Mode bypass without disabling Direct Mode.
pub fn apply_profile_behind_direct_mode(
    state: &mut AppStateSnapshot,
    store: &mut ProfileStore,
    profile_id: &str,
) -> Result<SoundProfile, String> {
    let profile = store
        .find(profile_id)
        .cloned()
        .ok_or_else(|| "Profile not found".to_string())?;
    let output = state.hid.output;
    store.active_profile_id = Some(profile.id.clone());
    store.set_active_profile_for(output, Some(profile.id.clone()));
    store.set_dsp_snapshot_for(
        output,
        DspOutputSnapshot {
            sbx_master: profile.sbx_master,
            scout_mode: profile.scout_mode,
            sbx: profile.sbx.clone(),
            eq: profile.eq.clone(),
        },
    );
    store.pending_direct_apply = true;
    sync_profile_fields(state, store);
    overlay_pending_direct_profile(state, store);
    Ok(profile)
}

fn prepare_output_profile_switch(
    store: &mut ProfileStore,
    prev_output: OutputTarget,
    next_output: OutputTarget,
    outgoing_dsp: DspOutputSnapshot,
    save_outgoing: bool,
    direct_mode: bool,
) -> Option<DspOutputSnapshot> {
    if save_outgoing {
        store.set_dsp_snapshot_for(prev_output, outgoing_dsp);
    }
    let next_profile_id = store.active_profile_for(next_output).map(str::to_string);
    store.active_profile_id = next_profile_id.clone();
    let target_dsp = next_profile_id
        .as_deref()
        .and_then(|id| store.find(id))
        .map(|p| DspOutputSnapshot {
            sbx_master: p.sbx_master,
            scout_mode: p.scout_mode,
            sbx: p.sbx.clone(),
            eq: p.eq.clone(),
        })
        .or_else(|| store.dsp_snapshot_for(next_output).cloned());
    if direct_mode {
        store.pending_direct_apply = target_dsp.is_some();
        None
    } else {
        store.pending_direct_apply = false;
        target_dsp
    }
}

/// Reconcile incompatible Windows audio layout/format while `audio_write_lock` is ALREADY held.
fn reconcile_audio_snapshot_locked(
    audio: &mut AudioSnapshot,
    direct_mode: bool,
    optical_active: bool,
) {
    if !audio.endpoint_found {
        return;
    }
    if optical_active {
        if audio.channel_layout != ChannelLayout::Stereo
            || audio.bits_per_sample > OPTICAL_MAX_BITS
            || audio.sample_rate > OPTICAL_MAX_SAMPLE_RATE
        {
            let picked = pick_compatible_format(
                &audio.supported_formats,
                audio.bits_per_sample.min(OPTICAL_MAX_BITS),
                audio.sample_rate.min(OPTICAL_MAX_SAMPLE_RATE),
            );
            let candidates: Vec<(u32, u16)> = if let Some(chosen) = picked {
                vec![(chosen.sample_rate, chosen.bits_per_sample)]
            } else {
                // Fallback if capability probe returned empty during USB re-enum or driver quirk.
                vec![(OPTICAL_MAX_SAMPLE_RATE, OPTICAL_MAX_BITS), (48_000, OPTICAL_MAX_BITS)]
            };
            let mut applied = false;
            for (rate, bits) in candidates {
                match set_format_and_channels_raw(rate, bits, ChannelLayout::Stereo) {
                    Ok(()) => {
                        if let Ok(updated) = read_audio_after_reenum(direct_mode, optical_active) {
                            *audio = updated;
                        }
                        applied = true;
                        break;
                    }
                    Err(e) => {
                        log_warn(&format!(
                            "optical step-down to {bits}-bit {rate} Hz Stereo failed: {e}"
                        ));
                    }
                }
            }
            if !applied {
                log_warn("auto step-down to <=24-bit 96 kHz Stereo for Optical failed");
            }
        }
    } else if direct_mode && audio.channel_layout != ChannelLayout::Stereo {
        if let Some(chosen) = pick_compatible_format(
            &audio.supported_formats,
            audio.bits_per_sample,
            audio.sample_rate,
        ) {
            match set_format_and_channels_raw(
                chosen.sample_rate,
                chosen.bits_per_sample,
                ChannelLayout::Stereo,
            ) {
                Ok(()) => {
                    if let Ok(updated) = read_audio_after_reenum(direct_mode, optical_active) {
                        *audio = updated;
                    }
                }
                Err(e) => {
                    log_warn(&format!(
                        "auto-switch to Stereo on Direct Mode ON failed: {e}"
                    ));
                }
            }
        }
    } else if !direct_mode && audio.sample_rate > DSP_MODE_MAX_SAMPLE_RATE {
        if let Some(chosen) = pick_compatible_format(
            &audio.supported_formats,
            audio.bits_per_sample,
            DSP_MODE_MAX_SAMPLE_RATE,
        ) {
            match set_format_and_channels_raw(
                chosen.sample_rate,
                chosen.bits_per_sample,
                audio.channel_layout,
            ) {
                Ok(()) => {
                    if let Ok(updated) = read_audio_after_reenum(direct_mode, optical_active) {
                        *audio = updated;
                    }
                }
                Err(e) => {
                    log_warn(&format!(
                        "auto step-down to <=96 kHz on Direct Mode OFF failed: {e}"
                    ));
                }
            }
        }
    }
}

impl BackendState {
    pub fn snapshot(&self) -> AppStateSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn current_audio_mode(&self) -> (bool, bool) {
        let guard = self.snapshot.lock().unwrap();
        let optical = is_optical_active(
            guard.hid.output,
            guard.output_memory.speaker_connection,
            guard.hid.spdif_mode,
        );
        (guard.hid.direct_mode, optical)
    }

    pub fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    }

    pub fn sync_software_dsp_file(&self) -> SoftwareDspStatus {
        let _io_guard = self.apo_io_lock.lock().unwrap();
        if migrate_legacy_apo_include_if_needed(
            &self.apo_config_path,
            &self.apo_active_path,
            &legacy_appdata_dsp_path(),
        ) {
            log_info("migrated legacy Equalizer APO Include to g6-renovation-dsp.txt");
        }
        let (settings, output, optical_active) = {
            let mut guard = self.snapshot.lock().unwrap();
            let output = guard.hid.output;
            let optical = is_optical_active(
                output,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            );
            guard.output_memory.software_dsp.sync_active_peq_mirror(output);
            (
                guard.output_memory.software_dsp.clone().normalized(),
                output,
                optical,
            )
        };
        let status = detect_apo_status(
            &self.apo_config_path,
            &self.apo_active_path,
            &settings,
            optical_active,
        );
        if status.apo_connected {
            let rendered = render_dsp_config(&settings, output, optical_active);
            if let Err(err) = write_active_dsp_atomic(&self.apo_active_path, &rendered) {
                log_warn(&format!("failed to write dsp-active.txt: {err}"));
            }
        }
        let mut guard = self.snapshot.lock().unwrap();
        guard.software_dsp_status = status.clone();
        status
    }

    pub fn pre_sync_software_dsp_for_target(
        &self,
        target_output: OutputTarget,
        target_speaker_conn: SpeakerConnection,
        target_spdif: SpdifOutMode,
    ) {
        let _io_guard = self.apo_io_lock.lock().unwrap();
        let settings = self
            .snapshot
            .lock()
            .unwrap()
            .output_memory
            .software_dsp
            .clone()
            .normalized();
        let optical_active = is_optical_active(target_output, target_speaker_conn, target_spdif);
        let status = detect_apo_status(
            &self.apo_config_path,
            &self.apo_active_path,
            &settings,
            optical_active,
        );
        if status.apo_connected {
            let rendered = render_dsp_config(&settings, target_output, optical_active);
            if let Err(err) = write_active_dsp_atomic(&self.apo_active_path, &rendered) {
                log_warn(&format!("failed to pre-write dsp-active.txt: {err}"));
            }
        }
    }

    fn apply_profile_software_peq(
        &self,
        profile: &SoundProfile,
        output: OutputTarget,
        hw_eq_bypassed: bool,
    ) {
        {
            let mut guard = self.snapshot.lock().unwrap();
            let dsp = &mut guard.output_memory.software_dsp;
            let mut changed = false;
            if hw_eq_bypassed {
                let slot = dsp.peq_for_mut(output);
                if let Some(ref peq) = profile.parametric_eq {
                    let mut norm = peq.normalized();
                    pad_peq_bands(&mut norm);
                    slot.peq = norm;
                    slot.enabled = true;
                } else {
                    slot.peq = geq10_to_peq(&profile.eq);
                    slot.enabled = profile.eq.enabled;
                }
                changed = true;
            } else if let Some(ref peq) = profile.parametric_eq {
                let mut norm = peq.normalized();
                pad_peq_bands(&mut norm);
                dsp.peq_for_mut(output).peq = norm;
                changed = true;
            } else if dsp.peq_for(output).enabled {
                dsp.peq_for_mut(output).enabled = false;
                changed = true;
            }
            if changed {
                dsp.sync_active_peq_mirror(output);
                let _ = guard.output_memory.save(&self.state_path);
            }
        }
        self.sync_software_dsp_file();
    }

    /// Re-read Windows audio for `(direct_mode, optical_active)` under `audio_write_lock`,
    /// auto-reconcile incompatible layouts/sample rates/bit depths only if the mode is still current,
    /// and commit `guard.audio`.
    pub fn reconcile_audio_for_mode(
        &self,
        direct_mode: bool,
        optical_active: bool,
    ) -> (bool, AppStateSnapshot) {
        let _audio_guard = self.audio_write_lock.lock().unwrap();
        let mut audio = match read_audio_after_reenum(direct_mode, optical_active) {
            Ok(a) => a,
            Err(e) => {
                log_warn(&format!(
                    "read_audio_after_reenum(direct={direct_mode}, optical={optical_active}) failed: {e}"
                ));
                let mut cur = self.snapshot.lock().unwrap().audio.clone();
                // Do not carry stale pre-toggle capability lists into the new mode.
                cur.supported_formats.clear();
                cur.supported_channel_layouts = if direct_mode || optical_active {
                    vec![ChannelLayout::Stereo]
                } else {
                    Vec::new()
                };
                cur
            }
        };
        if self.current_audio_mode() != (direct_mode, optical_active) {
            return (false, self.snapshot.lock().unwrap().clone());
        }
        reconcile_audio_snapshot_locked(&mut audio, direct_mode, optical_active);
        let store = self.profiles.lock().unwrap();
        let mut guard = self.snapshot.lock().unwrap();
        let actual_optical = is_optical_active(
            guard.hid.output,
            guard.output_memory.speaker_connection,
            guard.hid.spdif_mode,
        );
        let mode_matches = guard.hid.direct_mode == direct_mode && actual_optical == optical_active;
        if mode_matches {
            overlay_pending_direct_profile(&mut guard, &store);
            guard.audio = audio;
            guard.sb_command_running = running_exe_names().contains("creative.sbcommand.exe");
        }
        (mode_matches, guard.clone())
    }

    pub fn update_hid_snapshot(
        self: &Arc<Self>,
        hid: HidSnapshot,
        is_unsolicited: bool,
        app: &AppHandle,
    ) {
        let (action, pending_to_flush, ext_dsp_to_apply, mode_sync_needed, apo_sync_needed) = {
            // Lock order invariant: always lock `profiles` before `snapshot`.
            let mut store = self.profiles.lock().unwrap();
            let mut guard = self.snapshot.lock().unwrap();
            let prev_conn = guard.hid.connection;
            let prev_output = guard.hid.output;
            let prev_direct = guard.hid.direct_mode;
            let prev_spdif = guard.hid.spdif_mode;
            let outgoing_dsp = DspOutputSnapshot {
                sbx_master: guard.hid.sbx_active,
                scout_mode: guard.hid.scout_active,
                sbx: guard.hid.dsp.sbx.clone(),
                eq: guard.hid.dsp.eq.clone(),
            };
            let prev_optical = is_optical_active(
                guard.hid.output,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            );
            let act = reconcile_hid_update(&mut guard, hid, is_unsolicited);
            let mut ext_dsp: Option<(u64, OutputTarget, DspOutputSnapshot)> = None;
            if prev_conn != HidConnectionState::Connected
                && guard.hid.connection == HidConnectionState::Connected
            {
                let reconciled_id = store.active_profile_for(guard.hid.output).map(str::to_string);
                let next_active = if guard.hid.direct_mode && store.pending_direct_apply {
                    reconciled_id
                } else if store.active_profile_id.is_some()
                    && store.active_profile_id != reconciled_id
                {
                    None
                } else {
                    store.active_profile_id.clone()
                };
                if store.active_profile_id != next_active {
                    store.active_profile_id = next_active;
                    let _ = store.save(&self.profiles_path);
                }
                sync_profile_fields(&mut guard, &store);
            }
            if prev_direct != guard.hid.direct_mode {
                self.ext_dsp_gen.fetch_add(1, Ordering::SeqCst);
            }
            if is_unsolicited
                && prev_conn == HidConnectionState::Connected
                && guard.hid.connection == HidConnectionState::Connected
                && prev_output != guard.hid.output
            {
                let gen = self.ext_dsp_gen.fetch_add(1, Ordering::SeqCst) + 1;
                if let Some(dsp) = prepare_output_profile_switch(
                    &mut store,
                    prev_output,
                    guard.hid.output,
                    outgoing_dsp,
                    !prev_direct,
                    guard.hid.direct_mode,
                ) {
                    ext_dsp = Some((gen, guard.hid.output, dsp));
                }
                let _ = store.save(&self.profiles_path);
                sync_profile_fields(&mut guard, &store);
            }
            if matches!(act, ExternalOutputAction::ApplyRemembered(_))
                || (prev_spdif != SpdifOutMode::Direct
                    && guard.hid.spdif_mode == SpdifOutMode::Direct)
            {
                let _ = guard.output_memory.save(&self.state_path);
            }
            let next_optical = is_optical_active(
                guard.hid.output,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            );
            let next_output = guard.hid.output;
            guard
                .output_memory
                .software_dsp
                .sync_active_peq_mirror(next_output);
            overlay_pending_direct_profile(&mut guard, &store);

            let pending = if guard.hid.connection == HidConnectionState::Connected
                && !guard.hid.direct_mode
                && store.pending_direct_apply
            {
                resolve_pending_dsp(&store, guard.hid.output).map(|dsp| (guard.hid.output, store.active_profile_id.clone(), dsp))
            } else {
                None
            };
            let need_audio_sync = if guard.hid.connection == HidConnectionState::Connected
                && self.direct_mode_in_flight.load(Ordering::SeqCst) == 0
                && (prev_conn != HidConnectionState::Connected
                    || prev_direct != guard.hid.direct_mode
                    || prev_optical != next_optical)
            {
                self.direct_audio_sync_gen.fetch_add(1, Ordering::SeqCst);
                true
            } else {
                false
            };
            let apo_sync = prev_conn != guard.hid.connection
                || prev_output != guard.hid.output
                || prev_spdif != guard.hid.spdif_mode;
            (act, pending, ext_dsp, need_audio_sync, apo_sync)
        };
        if let Some((gen, target_output, dsp)) = ext_dsp_to_apply {
            let st = Arc::clone(self);
            let _ = std::thread::Builder::new()
                .name("g6-ext-dsp".into())
                .spawn(move || {
                    let still_valid = {
                        let g = st.snapshot.lock().unwrap();
                        st.ext_dsp_gen.load(Ordering::SeqCst) == gen
                            && g.hid.connection == HidConnectionState::Connected
                            && g.hid.output == target_output
                            && !g.hid.direct_mode
                    };
                    if still_valid {
                        let _ = st.hid.send(G6Command::ApplyDspProfile {
                            sbx_master: dsp.sbx_master,
                            scout_mode: dsp.scout_mode,
                            sbx: dsp.sbx,
                            eq: dsp.eq,
                        });
                    }
                });
        }
        if mode_sync_needed && !self.direct_audio_syncing.swap(true, Ordering::SeqCst) {
            let st = Arc::clone(self);
            let app_clone = app.clone();
            if std::thread::Builder::new()
                .name("g6-direct-audio-sync".into())
                .spawn(move || {
                    loop {
                        let gen = st.direct_audio_sync_gen.load(Ordering::SeqCst);
                        let (desired_direct, desired_optical) = st.current_audio_mode();
                        let (mode_matches, _) =
                            st.reconcile_audio_for_mode(desired_direct, desired_optical);
                        if !mode_matches
                            || st.direct_audio_sync_gen.load(Ordering::SeqCst) != gen
                        {
                            continue;
                        }
                        st.direct_audio_syncing.store(false, Ordering::SeqCst);
                        if st.direct_audio_sync_gen.load(Ordering::SeqCst) == gen
                            || st.direct_audio_syncing.swap(true, Ordering::SeqCst)
                        {
                            break;
                        }
                    }
                    st.emit_state(&app_clone);
                })
                .is_err()
            {
                self.direct_audio_syncing.store(false, Ordering::SeqCst);
            }
        }
        if let ExternalOutputAction::ApplyRemembered(mem) = action {
            let lock = Arc::clone(&self.audio_write_lock);
            let _ = std::thread::Builder::new()
                .name("g6-ext-vol".into())
                .spawn(move || {
                    let _g = lock.lock().unwrap();
                    let _ = set_volume_and_mute(Some(mem.volume), Some(mem.muted));
                });
        }
        if apo_sync_needed {
            let st = Arc::clone(self);
            let app_clone = app.clone();
            let _ = std::thread::Builder::new()
                .name("g6-apo-sync".into())
                .spawn(move || {
                    st.sync_software_dsp_file();
                    st.emit_state(&app_clone);
                });
        }
        if let Some((target_output, target_pid, dsp)) = pending_to_flush {
            if !self.flushing_pending_profile.swap(true, Ordering::SeqCst) {
                let st = Arc::clone(self);
                let app_clone = app.clone();
                let _ = std::thread::Builder::new()
                    .name("g6-flush-profile".into())
                    .spawn(move || {
                        let still_pending = {
                            let store = st.profiles.lock().unwrap();
                            let guard = st.snapshot.lock().unwrap();
                            store.pending_direct_apply
                                && guard.hid.output == target_output
                                && !guard.hid.direct_mode
                                && store.active_profile_id == target_pid
                        };
                        if still_pending {
                            let applied = st.hid.send(G6Command::ApplyDspProfile {
                                sbx_master: dsp.sbx_master,
                                scout_mode: dsp.scout_mode,
                                sbx: dsp.sbx,
                                eq: dsp.eq,
                            });
                            if applied.is_ok() {
                                let mut store = st.profiles.lock().unwrap();
                                if store.active_profile_id == target_pid {
                                    store.pending_direct_apply = false;
                                    let _ = store.save(&st.profiles_path);
                                }
                            }
                        }
                        st.flushing_pending_profile.store(false, Ordering::SeqCst);
                        st.emit_state(&app_clone);
                    });
            }
        }
        self.emit_state(app);
    }

    /// Refresh Windows audio snapshot and SB Command status, serialized with `audio_write_lock`.
    /// When `blocking` is `false` (periodic poller), skips the tick if an output/volume write is active.
    pub fn refresh_audio_and_conflicts(&self, blocking: bool) -> bool {
        let _guard = if blocking {
            self.audio_write_lock.lock().unwrap()
        } else {
            let Ok(g) = self.audio_write_lock.try_lock() else {
                return false;
            };
            g
        };
        let (direct_mode, optical_active) = self.current_audio_mode();
        let audio = read_audio_snapshot_for_mode(direct_mode, optical_active).unwrap_or_default();
        let running = running_exe_names();
        let sb_running = running.contains("creative.sbcommand.exe");
        let mut guard = self.snapshot.lock().unwrap();
        guard.audio = audio.clone();
        guard.sb_command_running = sb_running;
        // Only record output memory once HID is confirmed connected so default output never gets polluted.
        if audio.endpoint_found && guard.hid.connection == HidConnectionState::Connected {
            let active_out = guard.hid.output;
            guard.output_memory.set_output_memory(
                active_out,
                OutputVolumeMemory::clamped(audio.volume, audio.muted),
            );
        }
        true
    }

    pub fn notify_toast(&self, title: &str, body: &str) {
        let enabled = self.snapshot.lock().unwrap().output_memory.notifications_enabled;
        if !enabled {
            return;
        }
        if let Some(pump) = self.system_pump.lock().unwrap().clone() {
            pump.show_toast(title, body);
        }
    }

    pub fn mark_manual_override(&self) {
        self.auto_engine.lock().unwrap().notify_manual_override();
    }

    pub fn evaluate_autoprofiles(
        &self,
        app: &AppHandle,
        foreground: ForegroundUpdate<'_>,
        running_exes: &HashSet<String>,
    ) {
        let _eval_guard = self.auto_eval_lock.lock().unwrap();
        let (cfg, current_state, is_connected) = {
            let cfg = self.autoprofiles.lock().unwrap().clone();
            let guard = self.snapshot.lock().unwrap();
            let connected = guard.hid.connection == HidConnectionState::Connected;
            let state = SavedAudioState {
                profile_id: guard.active_profile_id.clone(),
                output: guard.hid.output,
                direct_mode: guard.hid.direct_mode,
                sbx_active: guard.hid.sbx_active,
                scout_active: guard.hid.scout_active,
                dsp: guard.hid.dsp.clone(),
            };
            (cfg, state, connected)
        };
        if !is_connected {
            return;
        }

        let (prev_transition, action) = {
            let mut engine = self.auto_engine.lock().unwrap();
            let prev = engine.snapshot_transition();
            let act = engine.evaluate(&cfg, foreground, running_exes, current_state.clone());
            (prev, act)
        };

        let apply_dsp_snapshot = |state: &SavedAudioState| -> Result<(), CommandError> {
            self.hid
                .send(G6Command::ApplyDspProfile {
                    sbx_master: state.sbx_active,
                    scout_mode: state.scout_active,
                    sbx: state.dsp.sbx.clone(),
                    eq: state.dsp.eq.clone(),
                })
                .map_err(CommandError::from)?;
            let snap = {
                let mut store = self.profiles.lock().unwrap();
                store.active_profile_id = None;
                store.pending_direct_apply = false;
                let _ = store.save(&self.profiles_path);
                let mut guard = self.snapshot.lock().unwrap();
                sync_profile_fields(&mut guard, &store);
                guard.clone()
            };
            let _ = app.emit(EVENT_STATE_CHANGED, &snap);
            Ok(())
        };

        match action {
            AutoProfileAction::None => {}
            AutoProfileAction::ApplyRule { rule, baseline } => {
                // Resolve non-overridden fields against baseline so R1 -> R2 never leaks R1 overrides.
                let target_output = rule.output.unwrap_or(baseline.output);
                let target_direct = rule.direct_mode.unwrap_or(baseline.direct_mode);
                let mut ok = true;

                if target_output != current_state.output {
                    ok &= self
                        .switch_output_inner_with_source(app, target_output, false)
                        .is_ok();
                }
                if ok && target_direct != current_state.direct_mode {
                    ok &= self
                        .set_direct_mode_inner_with_source(app, target_direct, false)
                        .is_ok();
                }
                if ok {
                    if let Some(ref pid) = rule.profile_id {
                        ok &= self
                            .apply_profile_inner_with_source(app, pid, false)
                            .is_ok();
                    } else if let Some(ref base_pid) = baseline.profile_id {
                        ok &= self
                            .apply_profile_inner_with_source(app, base_pid, false)
                            .is_ok();
                    } else if !target_direct {
                        ok &= apply_dsp_snapshot(&baseline).is_ok();
                    } else {
                        let snap = {
                            let mut store = self.profiles.lock().unwrap();
                            store.active_profile_id = None;
                            store.pending_direct_apply = false;
                            let _ = store.save(&self.profiles_path);
                            let mut guard = self.snapshot.lock().unwrap();
                            sync_profile_fields(&mut guard, &store);
                            guard.clone()
                        };
                        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
                    }
                }

                if ok {
                    log_info(&format!("auto-profile apply: {} ({})", rule.name, rule.exe_name));
                    self.notify_toast("G6 Renovation", &format!("Auto-profile: {}", rule.name));
                } else {
                    log_warn(&format!(
                        "auto-profile apply failed for {} ({}), rolling back",
                        rule.name, rule.exe_name
                    ));
                    self.auto_engine
                        .lock()
                        .unwrap()
                        .rollback_transition(prev_transition);
                }
            }
            AutoProfileAction::Restore {
                state,
                previous_rule_id,
            } => {
                let mut ok = true;
                if state.output != current_state.output {
                    ok &= self
                        .switch_output_inner_with_source(app, state.output, false)
                        .is_ok();
                }
                if ok && state.direct_mode != current_state.direct_mode {
                    ok &= self
                        .set_direct_mode_inner_with_source(app, state.direct_mode, false)
                        .is_ok();
                }
                if ok {
                    if let Some(ref pid) = state.profile_id {
                        ok &= self
                            .apply_profile_inner_with_source(app, pid, false)
                            .is_ok();
                    } else if !state.direct_mode {
                        ok &= apply_dsp_snapshot(&state).is_ok();
                    } else {
                        let snap = {
                            let mut store = self.profiles.lock().unwrap();
                            store.active_profile_id = None;
                            store.pending_direct_apply = false;
                            let _ = store.save(&self.profiles_path);
                            let mut guard = self.snapshot.lock().unwrap();
                            sync_profile_fields(&mut guard, &store);
                            guard.clone()
                        };
                        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
                    }
                }

                if ok {
                    log_info(&format!("auto-profile restore after {previous_rule_id}"));
                    self.notify_toast("G6 Renovation", "Auto-profile restored previous state");
                } else {
                    log_warn(&format!(
                        "auto-profile restore failed after {previous_rule_id}, rolling back"
                    ));
                    self.auto_engine
                        .lock()
                        .unwrap()
                        .rollback_transition(prev_transition);
                }
            }
        }
    }

    pub fn handle_hotkey(self: &Arc<Self>, app: &AppHandle, action: HotkeyAction) {
        let st = Arc::clone(self);
        let app_handle = app.clone();
        let _ = std::thread::Builder::new()
            .name("g6-hotkey-action".into())
            .spawn(move || match action {
                HotkeyAction::ToggleOutput => {
                    let next = match st.snapshot().hid.output {
                        OutputTarget::Headphones => OutputTarget::Speakers,
                        OutputTarget::Speakers => OutputTarget::Headphones,
                    };
                    match st.switch_output_inner(&app_handle, next) {
                        Ok(_) => {
                            let label = match next {
                                OutputTarget::Headphones => "Headphones",
                                OutputTarget::Speakers => "Speakers",
                            };
                            log_info(&format!("hotkey output -> {label}"));
                            st.notify_toast("G6 Renovation", &format!("Output: {label}"));
                        }
                        Err(e) => {
                            log_warn(&format!("hotkey output failed: {}", e.message));
                            st.notify_toast("G6 Renovation", &format!("Output failed: {}", e.code));
                        }
                    }
                }
                HotkeyAction::ToggleDirect => {
                    let next = !st.snapshot().hid.direct_mode;
                    match st.set_direct_mode_inner(&app_handle, next) {
                        Ok(_) => {
                            let label = if next { "Direct Mode On" } else { "Direct Mode Off" };
                            log_info(&format!("hotkey {label}"));
                            st.notify_toast("G6 Renovation", label);
                        }
                        Err(e) => {
                            log_warn(&format!("hotkey direct failed: {}", e.message));
                            st.notify_toast("G6 Renovation", &format!("Direct Mode failed: {}", e.code));
                        }
                    }
                }
                HotkeyAction::ToggleMicMute => match toggle_active_mic_mute() {
                    Ok((muted, name)) => {
                        {
                            let mut guard = st.snapshot.lock().unwrap();
                            guard.audio.mic_muted = muted;
                            guard.audio.mic_control_available = true;
                        }
                        st.emit_state(&app_handle);
                        let label = if muted { "Mic muted" } else { "Mic active" };
                        log_info(&format!("hotkey mic -> {label} ({name})"));
                        st.notify_toast("G6 Renovation", &format!("{label}: {name}"));
                    }
                    Err(e) => {
                        log_warn(&format!("hotkey mic mute failed: {e}"));
                        st.notify_toast("G6 Renovation", "No active microphone found");
                    }
                },
            });
    }

    pub fn switch_output_inner(
        &self,
        app: &AppHandle,
        target: OutputTarget,
    ) -> Result<AppStateSnapshot, CommandError> {
        self.switch_output_inner_with_source(app, target, true)
    }

    pub fn switch_output_inner_with_source(
        &self,
        app: &AppHandle,
        target: OutputTarget,
        is_manual: bool,
    ) -> Result<AppStateSnapshot, CommandError> {
        if is_manual {
            self.mark_manual_override();
        }
        struct InFlightGuard<'a>(&'a AtomicUsize);
        impl Drop for InFlightGuard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        self.direct_mode_in_flight.fetch_add(1, Ordering::SeqCst);
        let _in_flight_guard = InFlightGuard(&self.direct_mode_in_flight);
        let _audio_guard = self.audio_write_lock.lock().unwrap();
        let (prev_output, current_live, next_mem, endpoint_found, balance, target_optical, speaker_conn_pre, spdif_pre) = {
            let guard = self.snapshot.lock().unwrap();
            if guard.hid.connection != HidConnectionState::Connected {
                return Err(CommandError::from(HidError::ControlInterfaceNotFound));
            }
            let prev = guard.hid.output;
            let optical = is_optical_active(
                prev,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            );
            let target_opt = is_optical_active(
                target,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            );
            let live_audio = read_audio_snapshot_for_mode(guard.hid.direct_mode, optical)
                .unwrap_or_else(|_| guard.audio.clone());
            let live = OutputVolumeMemory::clamped(live_audio.volume, live_audio.muted);
            let mut next = if prev == target {
                live
            } else {
                guard.output_memory.get_output_memory(target)
            };
            if target_opt {
                // Optical speakers cannot be unmuted from the UI; clear remembered mute on entry.
                next.muted = false;
            }
            (
                prev,
                live,
                next,
                live_audio.endpoint_found,
                guard.output_memory.balance,
                target_opt,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            )
        };

        if prev_output != target && target_optical {
            // Engage optical APO attenuation before switching the relay or unmuting Windows.
            self.pre_sync_software_dsp_for_target(target, speaker_conn_pre, spdif_pre);
        }

        let apply_before = endpoint_found
            && prev_output != target
            && should_apply_volume_before_switch(current_live, next_mem);

        if apply_before {
            let _ = set_volume_and_mute_balanced(
                Some(next_mem.volume),
                Some(next_mem.muted),
                Some(balance),
            );
        }

        let (hid_snap, dsp_to_apply, did_usb_reenum) = {
            let (outgoing_direct, outgoing_restore_direct, outgoing_dsp) = {
                let g = self.snapshot.lock().unwrap();
                (
                    g.hid.direct_mode,
                    g.output_memory.restore_direct_on_headphones,
                    DspOutputSnapshot {
                        sbx_master: g.hid.sbx_active,
                        scout_mode: g.hid.scout_active,
                        sbx: g.hid.dsp.sbx.clone(),
                        eq: g.hid.dsp.eq.clone(),
                    },
                )
            };
            // Optical S/PDIF speakers do not output audio when global Direct Mode is enabled.
            // Suspend Direct Mode before switching the relay, and remember to restore it on Headphones.
            let suspended_direct_for_optical =
                prev_output != target && target_optical && outgoing_direct;
            if suspended_direct_for_optical {
                if let Err(err) = self.hid.send(G6Command::SetDirectMode(false)) {
                    if apply_before {
                        let _ = set_volume_and_mute_balanced(
                            Some(current_live.volume),
                            Some(current_live.muted),
                            Some(balance),
                        );
                    }
                    return Err(CommandError::from(err));
                }
                if prev_output == OutputTarget::Headphones {
                    let mut g = self.snapshot.lock().unwrap();
                    g.output_memory.restore_direct_on_headphones = true;
                }
            }
            let mut hid_snap = match self.hid.send(G6Command::SetOutput(target)) {
                Ok(snap) => snap,
                Err(err) => {
                    if suspended_direct_for_optical {
                        let _ = self.hid.send(G6Command::SetDirectMode(true));
                        if prev_output == OutputTarget::Headphones {
                            let mut g = self.snapshot.lock().unwrap();
                            g.output_memory.restore_direct_on_headphones = outgoing_restore_direct;
                        }
                    }
                    if prev_output != target && target_optical {
                        self.sync_software_dsp_file();
                    }
                    if apply_before {
                        let _ = set_volume_and_mute_balanced(
                            Some(current_live.volume),
                            Some(current_live.muted),
                            Some(balance),
                        );
                    }
                    return Err(CommandError::from(err));
                }
            };
            let should_restore_direct = prev_output != target
                && target == OutputTarget::Headphones
                && is_manual
                && !hid_snap.direct_mode
                && self.snapshot.lock().unwrap().output_memory.restore_direct_on_headphones;
            if should_restore_direct {
                {
                    let mut g = self.snapshot.lock().unwrap();
                    g.output_memory.restore_direct_on_headphones = false;
                }
                if let Ok(restored) = self.hid.send(G6Command::SetDirectMode(true)) {
                    hid_snap = restored;
                }
            }
            let dsp_to_apply = if prev_output != target {
                self.ext_dsp_gen.fetch_add(1, Ordering::SeqCst);
                let mut store = self.profiles.lock().unwrap();
                let next_dsp = prepare_output_profile_switch(
                    &mut store,
                    prev_output,
                    target,
                    outgoing_dsp,
                    is_manual && !outgoing_direct,
                    hid_snap.direct_mode,
                );
                if is_manual {
                    let _ = store.save(&self.profiles_path);
                }
                next_dsp
            } else {
                None
            };
            if let Some(ref dsp) = dsp_to_apply {
                if let Ok(updated) = self.hid.send(G6Command::ApplyDspProfile {
                    sbx_master: dsp.sbx_master,
                    scout_mode: dsp.scout_mode,
                    sbx: dsp.sbx.clone(),
                    eq: dsp.eq.clone(),
                }) {
                    hid_snap = updated;
                }
            }
            let did_usb_reenum = suspended_direct_for_optical || should_restore_direct;
            (hid_snap, dsp_to_apply, did_usb_reenum)
        };
        let _ = dsp_to_apply;

        let need_post_vol =
            endpoint_found && (prev_output != target && !apply_before || target_optical);
        if need_post_vol && !did_usb_reenum {
            let _ = set_volume_and_mute_balanced(
                Some(next_mem.volume),
                Some(next_mem.muted),
                Some(balance),
            );
        }

        let speaker_conn = self.snapshot.lock().unwrap().output_memory.speaker_connection;
        let optical_active = is_optical_active(hid_snap.output, speaker_conn, hid_snap.spdif_mode);
        let mut audio = match read_audio_after_reenum(hid_snap.direct_mode, optical_active) {
            Ok(a) => a,
            Err(e) => {
                log_warn(&format!(
                    "read_audio_after_reenum(direct={}, optical={optical_active}) on switch_output failed: {e}",
                    hid_snap.direct_mode
                ));
                let mut cur = self.snapshot.lock().unwrap().audio.clone();
                cur.volume = next_mem.volume;
                cur.muted = next_mem.muted;
                cur.supported_formats.clear();
                cur.supported_channel_layouts = if hid_snap.direct_mode || optical_active {
                    vec![ChannelLayout::Stereo]
                } else {
                    Vec::new()
                };
                cur
            }
        };
        if need_post_vol && did_usb_reenum {
            let _ = set_volume_and_mute_balanced(
                Some(next_mem.volume),
                Some(next_mem.muted),
                Some(balance),
            );
            audio.volume = next_mem.volume;
            audio.muted = next_mem.muted;
        }
        reconcile_audio_snapshot_locked(&mut audio, hid_snap.direct_mode, optical_active);

        let snap = {
            let store = self.profiles.lock().unwrap();
            let mut guard = self.snapshot.lock().unwrap();
            guard.hid = hid_snap;
            sync_profile_fields(&mut guard, &store);
            overlay_pending_direct_profile(&mut guard, &store);
            guard.audio = audio;
            guard.sb_command_running = running_exe_names().contains("creative.sbcommand.exe");
            if prev_output != target {
                guard.output_memory.switch_output_memory(
                    prev_output,
                    target,
                    current_live.volume,
                    current_live.muted,
                );
            } else {
                guard.output_memory.set_output_memory(target, current_live);
            }
            let target_out = guard.hid.output;
            guard
                .output_memory
                .software_dsp
                .sync_active_peq_mirror(target_out);
            let _ = guard.output_memory.save(&self.state_path);
            guard.clone()
        };
        let _ = snap;
        self.sync_software_dsp_file();
        let snap = self.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    }

    pub fn close_behavior(&self) -> CloseBehavior {
        self.snapshot.lock().unwrap().output_memory.close_behavior
    }

    pub fn saved_window_bounds(&self) -> Option<WindowBounds> {
        *self.window_bounds.lock().unwrap()
    }

    pub fn mark_exiting(&self) {
        self.app_exiting.store(true, Ordering::SeqCst);
    }

    pub fn is_exiting(&self) -> bool {
        self.app_exiting.load(Ordering::SeqCst)
    }

    pub fn capture_window_bounds(&self, window: &tauri::WebviewWindow) {
        if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
            return;
        }
        // On Windows, WM_WINDOWPOSCHANGED dispatches Moved before DefWindowProc processes
        // WM_SIZE(SIZE_MAXIMIZED), so query Win32 IsZoomed directly to avoid clobbering
        // normal restore bounds with maximized coordinates.
        let is_max = {
            #[cfg(windows)]
            {
                window
                    .hwnd()
                    .ok()
                    .map(|h| unsafe {
                        windows::Win32::UI::WindowsAndMessaging::IsZoomed(
                            windows::Win32::Foundation::HWND(h.0),
                        )
                        .as_bool()
                    })
                    .unwrap_or_else(|| window.is_maximized().unwrap_or(false))
            }
            #[cfg(not(windows))]
            {
                window.is_maximized().unwrap_or(false)
            }
        };
        let mut guard = self.window_bounds.lock().unwrap();
        let next = if is_max {
            if let Some(prev) = *guard {
                if let Ok(Some(cur_mon)) = window.current_monitor() {
                    let mpos = cur_mon.position();
                    let msize = cur_mon.size();
                    let mon_rect = crate::tray::MonitorRect {
                        x: mpos.x,
                        y: mpos.y,
                        width: msize.width,
                        height: msize.height,
                    };
                    if crate::tray::validate_window_bounds(prev, &[mon_rect]).is_some() {
                        WindowBounds {
                            maximized: true,
                            ..prev
                        }
                    } else {
                        WindowBounds {
                            x: mon_rect.x + 80,
                            y: mon_rect.y + 60,
                            width: prev.width.min(mon_rect.width).max(600),
                            height: prev.height.min(mon_rect.height).max(400),
                            maximized: true,
                        }
                    }
                } else {
                    WindowBounds {
                        maximized: true,
                        ..prev
                    }
                }
            } else {
                // No prior normal bounds captured yet — center default size on current monitor
                // instead of saving maximized dimensions as the unmaximized restore rect.
                let (x, y, width, height) = if let Ok(Some(cur_mon)) = window.current_monitor() {
                    let mpos = cur_mon.position();
                    let msize = cur_mon.size();
                    let w = 1120u32.min(msize.width).max(600);
                    let h = 740u32.min(msize.height).max(400);
                    (
                        mpos.x + (msize.width.saturating_sub(w) / 2) as i32,
                        mpos.y + (msize.height.saturating_sub(h) / 2) as i32,
                        w,
                        h,
                    )
                } else {
                    return;
                };
                WindowBounds {
                    x,
                    y,
                    width,
                    height,
                    maximized: true,
                }
            }
        } else {
            let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) else {
                return;
            };
            if size.width < 600 || size.height < 400 || pos.x <= -10000 || pos.y <= -10000 {
                return;
            }
            WindowBounds {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
                maximized: false,
            }
        };
        if *guard != Some(next) {
            *guard = Some(next);
            self.bounds_dirty.store(true, Ordering::Release);
        }
    }

    pub fn flush_window_bounds(&self) {
        // Acquire snapshot BEFORE window_bounds so dirty-check, read, and save are atomic
        // with reset_all_to_defaults (same lock order everywhere).
        let mut snap_guard = self.snapshot.lock().unwrap();
        if !self.bounds_dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let bounds = *self.window_bounds.lock().unwrap();
        snap_guard.output_memory.window_bounds = bounds;
        let _ = snap_guard.output_memory.save(&self.state_path);
    }

    pub fn set_direct_mode_inner(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<AppStateSnapshot, CommandError> {
        self.set_direct_mode_inner_with_source(app, enabled, true)
    }

    pub fn set_direct_mode_inner_with_source(
        &self,
        app: &AppHandle,
        enabled: bool,
        is_manual: bool,
    ) -> Result<AppStateSnapshot, CommandError> {
        if enabled {
            let guard = self.snapshot.lock().unwrap();
            let optical = is_optical_active(
                guard.hid.output,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            );
            if optical {
                return Err(CommandError {
                    code: "ERR_DIRECT_OPTICAL_CONFLICT".into(),
                    message: "Direct Mode is unavailable on Optical S/PDIF speakers".into(),
                });
            }
        }
        if is_manual {
            self.mark_manual_override();
        }
        struct FlushFlagGuard<'a>(&'a AtomicBool);
        impl Drop for FlushFlagGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }

        struct AtomicUsizeGuard<'a>(&'a AtomicUsize);
        impl Drop for AtomicUsizeGuard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        // Prevent `update_hid_snapshot` from spawning concurrent profile flush or audio sync
        // threads while `set_direct_mode_inner_with_source` handles both itself.
        self.direct_mode_in_flight.fetch_add(1, Ordering::SeqCst);
        let _direct_guard = AtomicUsizeGuard(&self.direct_mode_in_flight);
        let _flush_guard = if !enabled {
            self.flushing_pending_profile.store(true, Ordering::SeqCst);
            Some(FlushFlagGuard(&self.flushing_pending_profile))
        } else {
            None
        };

        self.ext_dsp_gen.fetch_add(1, Ordering::SeqCst);
        let _ = self.hid.send(G6Command::SetDirectMode(enabled)).map_err(|e| {
            log_warn(&format!("set_direct_mode({enabled}) failed: {e}"));
            CommandError::from(e)
        })?;
        if !enabled && is_manual {
            let mut guard = self.snapshot.lock().unwrap();
            if guard.hid.output == OutputTarget::Headphones
                && guard.output_memory.restore_direct_on_headphones
            {
                guard.output_memory.restore_direct_on_headphones = false;
                let _ = guard.output_memory.save(&self.state_path);
            }
        }
        if !enabled {
            let pending = {
                let store = self.profiles.lock().unwrap();
                let output = self.snapshot.lock().unwrap().hid.output;
                if store.pending_direct_apply {
                    resolve_pending_dsp(&store, output)
                        .map(|dsp| (store.active_profile_id.clone(), dsp))
                } else {
                    None
                }
            };
            if let Some((target_pid, dsp)) = pending {
                if self
                    .hid
                    .send(G6Command::ApplyDspProfile {
                        sbx_master: dsp.sbx_master,
                        scout_mode: dsp.scout_mode,
                        sbx: dsp.sbx,
                        eq: dsp.eq,
                    })
                    .is_ok()
                {
                    let mut store = self.profiles.lock().unwrap();
                    if store.active_profile_id == target_pid {
                        store.pending_direct_apply = false;
                        let _ = store.save(&self.profiles_path);
                    }
                }
            }
        }
        let optical_active = {
            let guard = self.snapshot.lock().unwrap();
            is_optical_active(
                guard.hid.output,
                guard.output_memory.speaker_connection,
                guard.hid.spdif_mode,
            )
        };
        let (_matched, snap) = self.reconcile_audio_for_mode(enabled, optical_active);
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    }

    pub fn apply_profile_inner(
        &self,
        app: &AppHandle,
        profile_id: &str,
    ) -> Result<AppStateSnapshot, CommandError> {
        self.apply_profile_inner_with_source(app, profile_id, true)
    }

    pub fn apply_profile_inner_with_source(
        &self,
        app: &AppHandle,
        profile_id: &str,
        is_manual: bool,
    ) -> Result<AppStateSnapshot, CommandError> {
        if is_manual {
            self.mark_manual_override();
        }
        let (is_direct, is_connected) = {
            let guard = self.snapshot.lock().unwrap();
            (
                guard.hid.direct_mode,
                guard.hid.connection == HidConnectionState::Connected,
            )
        };

        if !is_connected {
            return Err(CommandError::from(HidError::ControlInterfaceNotFound));
        }

        if is_direct {
            let (profile, snap) = {
                let mut store = self.profiles.lock().unwrap();
                let mut guard = self.snapshot.lock().unwrap();
                let profile = if is_manual {
                    let p = apply_profile_behind_direct_mode(&mut guard, &mut store, profile_id)
                        .map_err(|msg| CommandError {
                            code: "ERR_PROFILE_NOT_FOUND".into(),
                            message: msg,
                        })?;
                    let _ = store.save(&self.profiles_path);
                    p
                } else {
                    let profile = store.find(profile_id).cloned().ok_or_else(|| CommandError {
                        code: "ERR_PROFILE_NOT_FOUND".into(),
                        message: "Profile not found".into(),
                    })?;
                    store.active_profile_id = Some(profile.id.clone());
                    store.pending_direct_apply = true;
                    sync_profile_fields(&mut guard, &store);
                    overlay_pending_direct_profile(&mut guard, &store);
                    profile
                };
                (profile, guard.clone())
            };
            let _ = snap;
            if is_manual {
                let output = self.snapshot.lock().unwrap().hid.output;
                self.apply_profile_software_peq(&profile, output, true);
            }
            let snap = self.snapshot();
            let _ = app.emit(EVENT_STATE_CHANGED, &snap);
            return Ok(snap);
        }

        let prof = {
            let store = self.profiles.lock().unwrap();
            store.find(profile_id).cloned().ok_or_else(|| CommandError {
                code: "ERR_PROFILE_NOT_FOUND".into(),
                message: "Profile not found".into(),
            })?
        };

        let _ = self.hid.send(G6Command::ApplyDspProfile {
            sbx_master: prof.sbx_master,
            scout_mode: prof.scout_mode,
            sbx: prof.sbx.clone(),
            eq: prof.eq.clone(),
        })?;

        let (output, spdif_direct) = {
            let mut store = self.profiles.lock().unwrap();
            let (output, spdif_mode) = {
                let g = self.snapshot.lock().unwrap();
                (g.hid.output, g.hid.spdif_mode)
            };
            store.active_profile_id = Some(prof.id.clone());
            if is_manual {
                store.set_active_profile_for(output, Some(prof.id.clone()));
                store.set_dsp_snapshot_for(
                    output,
                    DspOutputSnapshot {
                        sbx_master: prof.sbx_master,
                        scout_mode: prof.scout_mode,
                        sbx: prof.sbx.clone(),
                        eq: prof.eq.clone(),
                    },
                );
                store.pending_direct_apply = false;
                let _ = store.save(&self.profiles_path);
            } else {
                store.pending_direct_apply = false;
            }
            let mut guard = self.snapshot.lock().unwrap();
            sync_profile_fields(&mut guard, &store);
            (output, output == OutputTarget::Speakers && spdif_mode == SpdifOutMode::Direct)
        };
        if is_manual {
            self.apply_profile_software_peq(&prof, output, spdif_direct);
        }
        let snap = self.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    }

    pub fn ensure_dsp_editable(&self) -> Result<(), CommandError> {
        let guard = self.snapshot.lock().unwrap();
        if guard.hid.connection != HidConnectionState::Connected {
            return Err(CommandError::from(HidError::ControlInterfaceNotFound));
        }
        if guard.hid.direct_mode {
            return Err(CommandError {
                code: "ERR_DIRECT_MODE_ACTIVE".into(),
                message: "Direct Mode is active — SBX, EQ, and Scout Mode are bypassed".into(),
            });
        }
        Ok(())
    }

    pub fn next_dsp_seq(&self, key: &str) -> u64 {
        let mut map = self.dsp_param_seq.lock().unwrap();
        let next = map.get(key).copied().unwrap_or(0) + 1;
        map.insert(key.to_string(), next);
        next
    }

    pub fn is_latest_dsp_seq(&self, key: &str, seq: u64) -> bool {
        self.dsp_param_seq
            .lock()
            .unwrap()
            .get(key)
            .copied()
            .unwrap_or(0)
            == seq
    }

    /// Clear `active_profile_id` after a manual DSP edit without overwriting `guard.hid`
    /// (which is strictly serialized by `g6-hid-worker` via `update_hid_snapshot`).
    fn clear_active_profile_after_manual_dsp(&self, app: &AppHandle) -> AppStateSnapshot {
        let snap = {
            let mut store = self.profiles.lock().unwrap();
            let mut guard = self.snapshot.lock().unwrap();
            let output = guard.hid.output;
            if store.active_profile_id.is_some()
                || store.pending_direct_apply
                || store.active_profile_for(output).is_some()
            {
                store.active_profile_id = None;
                store.set_active_profile_for(output, None);
                store.pending_direct_apply = false;
                let _ = store.save(&self.profiles_path);
            }
            sync_profile_fields(&mut guard, &store);
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        snap
    }

    fn invalidate_all_dsp_seqs(&self) {
        let mut map = self.dsp_param_seq.lock().unwrap();
        for key in [
            "eq_preamp",
            "bass_xover",
            "sbx_lvl_Surround",
            "sbx_lvl_Crystalizer",
            "sbx_lvl_Bass",
            "sbx_lvl_SmartVolume",
            "sbx_lvl_DialogPlus",
        ] {
            let next = map.get(key).copied().unwrap_or(0) + 1;
            map.insert(key.to_string(), next);
        }
        for i in 0..crate::protocol::EQ_BAND_COUNT {
            let key = format!("eq_band_{i}");
            let next = map.get(&key).copied().unwrap_or(0) + 1;
            map.insert(key, next);
        }
    }
}

pub fn initial_persisted_state() -> (PathBuf, PersistedState) {
    let path = default_state_path();
    let prefs = PersistedState::load_or_default(&path);
    (path, prefs)
}

pub fn initial_profile_store() -> (PathBuf, ProfileStore) {
    let path = default_profiles_path();
    let store = ProfileStore::load_or_default(&path);
    (path, store)
}

pub fn initial_autoprofiles_config() -> (PathBuf, AutoProfilesConfig) {
    let path = default_autoprofiles_path();
    let cfg = AutoProfilesConfig::load_or_default(&path);
    (path, cfg)
}

#[tauri::command]
pub async fn get_app_state(state: State<'_, Arc<BackendState>>) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        st.refresh_audio_and_conflicts(true);
        st.snapshot()
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })
}

#[tauri::command]
pub async fn refresh_state(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::Refresh)?;
        let (direct_mode, optical_active) = st.current_audio_mode();
        let audio = read_audio_snapshot_for_mode(direct_mode, optical_active).unwrap_or_default();
        let sb_running = running_exe_names().contains("creative.sbcommand.exe");
        let autostart = get_autostart_enabled();
        let snap = {
            let store = st.profiles.lock().unwrap();
            let mut guard = st.snapshot.lock().unwrap();
            overlay_pending_direct_profile(&mut guard, &store);
            guard.audio = audio;
            guard.sb_command_running = sb_running;
            guard.autostart_enabled = autostart;
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_output(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    target: OutputTarget,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || st.switch_output_inner(&app, target))
        .await
        .map_err(|e| CommandError {
            code: "ERR_TASK_JOIN".into(),
            message: e.to_string(),
        })?
}

#[tauri::command]
pub async fn set_direct_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || st.set_direct_mode_inner(&app, enabled))
        .await
        .map_err(|e| CommandError {
            code: "ERR_TASK_JOIN".into(),
            message: e.to_string(),
        })?
}

#[tauri::command]
pub async fn set_volume(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    volume: u8,
) -> Result<AppStateSnapshot, CommandError> {
    let clamped = volume.min(100);
    let seq = state.volume_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _audio_guard = st.audio_write_lock.lock().unwrap();
        // Skip superseded slider writes so rapid drags never revert to a stale value
        if st.volume_seq.load(Ordering::SeqCst) != seq {
            return Ok(st.snapshot());
        }
        let balance = st.snapshot.lock().unwrap().output_memory.balance;
        set_volume_and_mute_balanced(Some(clamped), None, Some(balance))?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio.volume = clamped;
            if guard.hid.connection == HidConnectionState::Connected {
                let active = guard.hid.output;
                let muted = guard.audio.muted;
                guard
                    .output_memory
                    .set_output_memory(active, OutputVolumeMemory::clamped(clamped, muted));
                let _ = guard.output_memory.save(&st.state_path);
            }
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_mute(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    muted: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _audio_guard = st.audio_write_lock.lock().unwrap();
        set_volume_and_mute(None, Some(muted))?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio.muted = muted;
            if guard.hid.connection == HidConnectionState::Connected {
                let active = guard.hid.output;
                let vol = guard.audio.volume;
                guard
                    .output_memory
                    .set_output_memory(active, OutputVolumeMemory::clamped(vol, muted));
                let _ = guard.output_memory.save(&st.state_path);
            }
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_dac_filter(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    filter: DacFilter,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetDacFilter(filter))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_spdif_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    mode: SpdifOutMode,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        struct InFlightGuard<'a>(&'a AtomicUsize);
        impl Drop for InFlightGuard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        st.direct_mode_in_flight.fetch_add(1, Ordering::SeqCst);
        let _in_flight_guard = InFlightGuard(&st.direct_mode_in_flight);

        let _ = st.hid.send(G6Command::SetSpdifMode(mode)).map_err(|e| {
            log_warn(&format!("set_spdif_mode({mode:?}) failed: {e}"));
            CommandError::from(e)
        })?;
        if mode == SpdifOutMode::Direct {
            let mut guard = st.snapshot.lock().unwrap();
            guard.output_memory.speaker_connection = SpeakerConnection::Optical;
            let _ = guard.output_memory.save(&st.state_path);
        }
        let (direct_mode, optical_active) = st.current_audio_mode();
        let (_, _) = st.reconcile_audio_for_mode(direct_mode, optical_active);
        st.sync_software_dsp_file();
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_speaker_connection(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    connection: SpeakerConnection,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        struct InFlightGuard<'a>(&'a AtomicUsize);
        impl Drop for InFlightGuard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        st.direct_mode_in_flight.fetch_add(1, Ordering::SeqCst);
        let _in_flight_guard = InFlightGuard(&st.direct_mode_in_flight);

        let (turn_off_spdif_direct, turn_off_direct_mode) = {
            let guard = st.snapshot.lock().unwrap();
            let connected = guard.hid.connection == HidConnectionState::Connected;
            (
                connection == SpeakerConnection::LineOut
                    && connected
                    && guard.hid.spdif_mode == SpdifOutMode::Direct,
                connection == SpeakerConnection::Optical
                    && connected
                    && guard.hid.output == OutputTarget::Speakers
                    && guard.hid.direct_mode,
            )
        };
        if turn_off_direct_mode {
            let _ = st
                .hid
                .send(G6Command::SetDirectMode(false))
                .map_err(|e| {
                    log_warn(&format!(
                        "set_speaker_connection(Optical) failed to disable Direct Mode: {e}"
                    ));
                    CommandError::from(e)
                })?;
        }
        if turn_off_spdif_direct {
            let _ = st
                .hid
                .send(G6Command::SetSpdifMode(SpdifOutMode::Off))
                .map_err(|e| {
                    log_warn(&format!(
                        "set_speaker_connection(LineOut) failed to disable S/PDIF Direct: {e}"
                    ));
                    CommandError::from(e)
                })?;
        }
        {
            let mut guard = st.snapshot.lock().unwrap();
            guard.output_memory.speaker_connection = connection;
            let _ = guard.output_memory.save(&st.state_path);
        }
        let (direct_mode, optical_active) = st.current_audio_mode();
        if optical_active {
            // Engage optical APO attenuation before unmuting Windows WASAPI.
            st.sync_software_dsp_file();
            let _audio_guard = st.audio_write_lock.lock().unwrap();
            let _ = set_volume_and_mute(None, Some(false));
        }
        let (_, _) = st.reconcile_audio_for_mode(direct_mode, optical_active);
        st.sync_software_dsp_file();
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_audio_format(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    sample_rate: u32,
    bits_per_sample: u16,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _audio_guard = st.audio_write_lock.lock().unwrap();
        let (direct_mode, optical_active) = st.current_audio_mode();
        let current = read_audio_snapshot_for_mode(direct_mode, optical_active)
            .unwrap_or_else(|_| st.snapshot.lock().unwrap().audio.clone());
        let matrix = probe_supported_audio_matrix().ok();
        let layout = if direct_mode || optical_active {
            ChannelLayout::Stereo
        } else if let Some(ref m) = matrix {
            if m.for_layout(current.channel_layout)
                .iter()
                .any(|f| f.sample_rate <= DSP_MODE_MAX_SAMPLE_RATE)
            {
                current.channel_layout
            } else {
                ChannelLayout::Stereo
            }
        } else {
            current.channel_layout
        };
        let allowed = current
            .supported_formats
            .iter()
            .any(|f| f.sample_rate == sample_rate && f.bits_per_sample == bits_per_sample);
        if !allowed {
            log_warn(&format!(
                "set_audio_format({bits_per_sample}-bit {sample_rate}Hz) rejected for layout={layout:?} direct={direct_mode} optical={optical_active}"
            ));
            return Err(CommandError::from(AudioError::UnsupportedFormat));
        }
        set_format_and_channels_raw(sample_rate, bits_per_sample, layout).map_err(|e| {
            log_warn(&format!(
                "set_audio_format({bits_per_sample}-bit {sample_rate}Hz, {layout:?}) failed: {e}"
            ));
            CommandError::from(e)
        })?;
        let audio = read_audio_snapshot_for_mode(direct_mode, optical_active).unwrap_or_else(|_| {
            let mut cur = st.snapshot.lock().unwrap().audio.clone();
            cur.sample_rate = sample_rate;
            cur.bits_per_sample = bits_per_sample;
            cur
        });
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio = audio;
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_channel_layout(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    layout: ChannelLayout,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _audio_guard = st.audio_write_lock.lock().unwrap();
        let (direct_mode, optical_active) = st.current_audio_mode();
        if (direct_mode || optical_active) && layout != ChannelLayout::Stereo {
            log_warn(&format!(
                "set_channel_layout({layout:?}) rejected (direct={direct_mode}, optical={optical_active})"
            ));
            return Err(CommandError::from(AudioError::UnsupportedFormat));
        }
        let current = read_audio_snapshot_for_mode(direct_mode, optical_active)
            .unwrap_or_else(|_| st.snapshot.lock().unwrap().audio.clone());
        let matrix = probe_supported_audio_matrix().map_err(|e| {
            log_warn(&format!("probe_supported_audio_matrix failed: {e}"));
            CommandError::from(e)
        })?;
        let (target_layouts, target_formats) =
            filter_capabilities_for_mode(&matrix, layout, direct_mode, optical_active);
        if !target_layouts.contains(&layout) {
            log_warn(&format!(
                "set_channel_layout({layout:?}) not supported for direct={direct_mode} optical={optical_active}"
            ));
            return Err(CommandError::from(AudioError::UnsupportedFormat));
        }
        let chosen = pick_compatible_format(
            &target_formats,
            current.bits_per_sample,
            current.sample_rate,
        )
        .ok_or_else(|| CommandError::from(AudioError::UnsupportedFormat))?;
        set_format_and_channels_raw(chosen.sample_rate, chosen.bits_per_sample, layout).map_err(
            |e| {
                log_warn(&format!(
                    "set_channel_layout({layout:?}, {}-bit {}Hz) failed: {e}",
                    chosen.bits_per_sample, chosen.sample_rate
                ));
                CommandError::from(e)
            },
        )?;
        let audio = read_audio_snapshot_for_mode(direct_mode, optical_active).unwrap_or_else(|_| {
            let mut cur = st.snapshot.lock().unwrap().audio.clone();
            cur.channel_layout = layout;
            cur.sample_rate = chosen.sample_rate;
            cur.bits_per_sample = chosen.bits_per_sample;
            cur
        });
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio = audio;
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn play_channel_test(app: AppHandle) -> Result<(), CommandError> {
    let app_cb = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        play_channel_test_tone_with_progress(|step| {
            let _ = app_cb.emit(EVENT_CHANNEL_TEST_STEP, step);
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
    .map_err(|e| {
        log_warn(&format!("play_channel_test failed: {e}"));
        CommandError::from(e)
    });
    if res.is_err() {
        let _ = app.emit(EVENT_CHANNEL_TEST_STEP, Option::<&str>::None);
    }
    res
}

#[tauri::command]
pub async fn set_close_behavior(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    behavior: CloseBehavior,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut guard = state.snapshot.lock().unwrap();
        guard.output_memory.close_behavior = behavior;
        guard.output_memory.destroy_on_close = behavior == CloseBehavior::UnloadUi;
        let _ = guard.output_memory.save(&state.state_path);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn set_sbx_master(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetSbxMaster(enabled))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_scout_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetScoutMode(enabled))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_sbx_effect(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    effect: SbxEffect,
    enabled: Option<bool>,
    level: Option<u8>,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let key = format!("sbx_lvl_{effect:?}");
    let level_seq = level.map(|_| state.next_dsp_seq(&key));
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(en) = enabled {
            let _ = st.hid.send(G6Command::SetSbxEffectEnabled(effect, en))?;
        }
        if let (Some(lvl), Some(seq)) = (level, level_seq) {
            if !st.is_latest_dsp_seq(&key, seq) {
                return Ok(st.snapshot());
            }
            let _ = st.hid.send(G6Command::SetSbxEffectLevel(effect, lvl))?;
        }
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_smart_volume_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    mode: SmartVolumeMode,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetSmartVolumeMode(mode))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_bass_xover(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    hz: u16,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let seq = state.next_dsp_seq("bass_xover");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("bass_xover", seq) {
            return Ok(st.snapshot());
        }
        let _ = st.hid.send(G6Command::SetBassXover(hz))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_eq_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetEqEnabled(enabled))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_eq_preamp(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    db: f32,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let seq = state.next_dsp_seq("eq_preamp");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("eq_preamp", seq) {
            return Ok(st.snapshot());
        }
        let _ = st.hid.send(G6Command::SetEqPreamp(db))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_eq_band(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    band_index: usize,
    db: f32,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let key = format!("eq_band_{band_index}");
    let seq = state.next_dsp_seq(&key);
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq(&key, seq) {
            return Ok(st.snapshot());
        }
        let _ = st.hid.send(G6Command::SetEqBand(band_index, db))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn reset_eq_flat(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    // Invalidate any queued in-flight EQ band/preamp slider writes so they cannot fire after reset
    let _ = state.next_dsp_seq("eq_preamp");
    for i in 0..crate::protocol::EQ_BAND_COUNT {
        let _ = state.next_dsp_seq(&format!("eq_band_{i}"));
    }
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::ResetEqFlat)?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn apply_profile(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    profile_id: String,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || st.apply_profile_inner(&app, &profile_id))
        .await
        .map_err(|e| CommandError {
            code: "ERR_TASK_JOIN".into(),
            message: e.to_string(),
        })?
}

#[tauri::command]
pub async fn save_custom_profile(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    name: String,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        // Lock order invariant: always lock `profiles` before `snapshot`.
        let mut store = state.profiles.lock().unwrap();
        let mut guard = state.snapshot.lock().unwrap();
        let hid = guard.hid.clone();
        store
            .save_custom(&name, hid.sbx_active, hid.scout_active, hid.dsp.sbx, hid.dsp.eq)
            .map_err(|msg| CommandError {
                code: "ERR_PROFILE_SAVE".into(),
                message: msg,
            })?;
        let created_id = store.active_profile_id.clone();
        if let Some(ref cid) = created_id {
            let _ = store.pin_profile(hid.output, cid, true);
        }
        store.set_active_profile_for(hid.output, created_id);
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        sync_profile_fields(&mut guard, &store);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn delete_profile(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    profile_id: String,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        // Lock order invariant: `autoprofiles` -> `auto_engine` -> `profiles` -> `snapshot`.
        let mut auto_cfg = state.autoprofiles.lock().unwrap();
        let mut engine = state.auto_engine.lock().unwrap();
        let mut store = state.profiles.lock().unwrap();
        store.delete_custom(&profile_id).map_err(|msg| CommandError {
            code: "ERR_PROFILE_DELETE".into(),
            message: msg,
        })?;
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut rules_changed = false;
        let mut removed_ids = Vec::new();
        auto_cfg.rules.retain_mut(|rule| {
            if rule.profile_id.as_deref() == Some(profile_id.as_str()) {
                rule.profile_id = None;
                rules_changed = true;
                if rule.output.is_none() && rule.direct_mode.is_none() {
                    removed_ids.push(rule.id.clone());
                    return false;
                }
            }
            true
        });
        if engine
            .active_rule_id
            .as_deref()
            .is_some_and(|id| removed_ids.iter().any(|r| r == id))
        {
            engine.clear_state();
        }
        if rules_changed {
            let _ = auto_cfg.save(&state.autoprofiles_path);
        }
        let mut guard = state.snapshot.lock().unwrap();
        sync_profile_fields(&mut guard, &store);
        if rules_changed {
            guard.autoprofiles = auto_cfg.clone();
        }
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn scan_sb_command_imports(
    custom_dir: Option<String>,
) -> Result<SbImportScanResult, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = custom_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(discover_sb_command_dir);
        match dir {
            Some(path) if path.is_dir() => Ok(scan_sb_command_dir(&path)),
            _ => Ok(SbImportScanResult::default()),
        }
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn rename_profile(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    profile_id: String,
    name: String,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut store = state.profiles.lock().unwrap();
        store
            .rename_profile(&profile_id, &name)
            .map_err(|msg| CommandError {
                code: "ERR_PROFILE_RENAME".into(),
                message: msg,
            })?;
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        sync_profile_fields(&mut guard, &store);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn set_profile_pinned(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    output: OutputTarget,
    profile_id: String,
    pinned: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut store = state.profiles.lock().unwrap();
        store
            .pin_profile(output, &profile_id, pinned)
            .map_err(|msg| CommandError {
                code: "ERR_PROFILE_PIN".into(),
                message: msg,
            })?;
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        sync_profile_fields(&mut guard, &store);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn reorder_quick_profiles(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    output: OutputTarget,
    profile_ids: Vec<String>,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut store = state.profiles.lock().unwrap();
        store
            .reorder_quick_profiles(output, &profile_ids)
            .map_err(|msg| CommandError {
                code: "ERR_PROFILE_REORDER".into(),
                message: msg,
            })?;
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        sync_profile_fields(&mut guard, &store);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn restore_builtin_profiles(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut store = state.profiles.lock().unwrap();
        store.restore_builtin_profiles();
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        sync_profile_fields(&mut guard, &store);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn import_sb_command_items(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    items: Vec<SbImportCandidate>,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut store = state.profiles.lock().unwrap();
        let created = store.import_candidates(&items);
        let mut guard = state.snapshot.lock().unwrap();
        let output = guard.hid.output;
        for prof in &created {
            let _ = store.pin_profile(output, &prof.id, true);
        }
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        sync_profile_fields(&mut guard, &store);
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn apply_dsp_snapshot(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    sbx_master: bool,
    scout_mode: bool,
    sbx: SbxState,
    eq: EqState,
    profile_id: Option<String>,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    state.invalidate_all_dsp_seqs();
    let norm_sbx = sbx.normalized();
    let norm_eq = eq.normalized();
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::ApplyDspProfile {
            sbx_master,
            scout_mode,
            sbx: norm_sbx.clone(),
            eq: norm_eq.clone(),
        })?;
        let snap = {
            let mut store = st.profiles.lock().unwrap();
            let mut guard = st.snapshot.lock().unwrap();
            let output = guard.hid.output;
            let valid_id = profile_id.filter(|id| store.find(id).is_some());
            store.active_profile_id = valid_id.clone();
            store.set_active_profile_for(output, valid_id);
            store.set_dsp_snapshot_for(
                output,
                DspOutputSnapshot {
                    sbx_master,
                    scout_mode,
                    sbx: norm_sbx,
                    eq: norm_eq,
                },
            );
            store.pending_direct_apply = false;
            let _ = store.save(&st.profiles_path);
            sync_profile_fields(&mut guard, &store);
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn auto_preamp(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    state.ensure_dsp_editable()?;
    let seq = state.next_dsp_seq("eq_preamp");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("eq_preamp", seq) {
            return Ok(st.snapshot());
        }
        let target_preamp = {
            let guard = st.snapshot.lock().unwrap();
            compute_auto_preamp_db(&guard.hid.dsp.eq.bands)
        };
        let _ = st.hid.send(G6Command::SetEqPreamp(target_preamp))?;
        Ok(st.clear_active_profile_after_manual_dsp(&app))
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn get_autoeq_catalog() -> Result<Vec<AutoEqEntry>, CommandError> {
    Ok(autoeq_catalog())
}

#[tauri::command]
pub async fn import_autoeq_profile(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    entry_id: String,
    apply_now: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let entry = find_autoeq_entry(&entry_id).ok_or_else(|| CommandError {
        code: "ERR_AUTOEQ_NOT_FOUND".into(),
        message: "AutoEQ model not found".into(),
    })?;
    let (created_id, saved_snap) = {
        let mut store = state.profiles.lock().unwrap();
        let created = store.import_autoeq_entry(&entry);
        let mut guard = state.snapshot.lock().unwrap();
        let _ = store.pin_profile(guard.hid.output, &created.id, true);
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        sync_profile_fields(&mut guard, &store);
        (created.id, guard.clone())
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &saved_snap);
    if apply_now {
        let st = Arc::clone(&state);
        return tauri::async_runtime::spawn_blocking(move || {
            st.apply_profile_inner(&app, &created_id)
        })
        .await
        .map_err(|e| CommandError {
            code: "ERR_TASK_JOIN".into(),
            message: e.to_string(),
        })?;
    }
    Ok(saved_snap)
}

#[tauri::command]
pub async fn preview_eq_txt(
    name: String,
    content: String,
) -> Result<TxtEqImportPreview, CommandError> {
    parse_autoeq_txt(&name, &content).map_err(|msg| CommandError {
        code: "ERR_TXT_IMPORT".into(),
        message: msg,
    })
}

#[tauri::command]
pub async fn import_eq_txt(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    name: String,
    content: String,
    apply_now: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let preview = parse_autoeq_txt(&name, &content).map_err(|msg| CommandError {
        code: "ERR_TXT_IMPORT".into(),
        message: msg,
    })?;
    let (created_id, saved_snap) = {
        let mut store = state.profiles.lock().unwrap();
        let created = store.import_txt_preview(&preview);
        let mut guard = state.snapshot.lock().unwrap();
        let _ = store.pin_profile(guard.hid.output, &created.id, true);
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        sync_profile_fields(&mut guard, &store);
        (created.id, guard.clone())
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &saved_snap);
    if apply_now {
        let st = Arc::clone(&state);
        return tauri::async_runtime::spawn_blocking(move || {
            st.apply_profile_inner(&app, &created_id)
        })
        .await
        .map_err(|e| CommandError {
            code: "ERR_TASK_JOIN".into(),
            message: e.to_string(),
        })?;
    }
    Ok(saved_snap)
}

#[tauri::command]
pub async fn set_balance(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    balance: i8,
) -> Result<AppStateSnapshot, CommandError> {
    let clamped = clamp_balance(balance);
    let seq = state.next_dsp_seq("audio_balance");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _audio_guard = st.audio_write_lock.lock().unwrap();
        if !st.is_latest_dsp_seq("audio_balance", seq) {
            return Ok(st.snapshot());
        }
        let live_vol = apply_audio_balance(clamped)?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio.volume = live_vol;
            guard.audio.balance = clamped;
            guard.output_memory.balance = clamped;
            let _ = guard.output_memory.save(&st.state_path);
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_input_level(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    kind: InputKind,
    volume: Option<u8>,
    muted: Option<bool>,
) -> Result<AppStateSnapshot, CommandError> {
    let key = format!("input_{kind:?}");
    let vol_seq = volume.map(|_| state.next_dsp_seq(&key));
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(seq) = vol_seq {
            if !st.is_latest_dsp_seq(&key, seq) {
                return Ok(st.snapshot());
            }
        }
        set_input_volume_and_mute(kind, volume.map(|v| v.min(100)), muted)?;
        let (direct_mode, optical_active) = st.current_audio_mode();
        let audio = read_audio_snapshot_for_mode(direct_mode, optical_active)
            .unwrap_or_else(|_| st.snapshot().audio);
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio = audio;
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn toggle_mic_mute(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (muted, name) = toggle_active_mic_mute()?;
        log_info(&format!("ui mic mute -> {muted} ({name})"));
        let (direct_mode, optical_active) = st.current_audio_mode();
        let audio = read_audio_snapshot_for_mode(direct_mode, optical_active).unwrap_or_else(|_| {
            let mut cur = st.snapshot().audio;
            cur.mic_muted = muted;
            cur.mic_control_available = true;
            cur
        });
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio = audio;
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_voice_switch(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    sw: MicSwitch,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetVoiceSwitch(sw, enabled))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_noise_reduction_level(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    level: u8,
) -> Result<AppStateSnapshot, CommandError> {
    let seq = state.next_dsp_seq("mic_nr_level");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("mic_nr_level", seq) {
            return Ok(st.snapshot());
        }
        let _ = st.hid.send(G6Command::SetNoiseReductionLevel(level.min(100)))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_mic_boost(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    db: u8,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetMicBoostDb(db))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_decoder_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    mode: DecoderMode,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetDecoderMode(mode))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_lighting_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetLightingEnabled(enabled))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_lighting_color(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    hex: String,
) -> Result<AppStateSnapshot, CommandError> {
    let color = RgbColor::from_hex(&hex).map_err(|e| CommandError {
        code: "ERR_INVALID_COLOR".into(),
        message: e.to_string(),
    })?;
    let seq = state.next_dsp_seq("lighting_color");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("lighting_color", seq) {
            return Ok(st.snapshot());
        }
        let _ = st.hid.send(G6Command::SetLightingColor(color))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_lighting_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    mode: LightingMode,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = st.hid.send(G6Command::SetLightingMode(mode))?;
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_autoprofiles_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    {
        let mut cfg = state.autoprofiles.lock().unwrap();
        cfg.enabled = enabled;
        cfg.save(&state.autoprofiles_path).map_err(|msg| CommandError {
            code: "ERR_AUTO_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        guard.autoprofiles = cfg.clone();
    }
    if !enabled {
        let st = Arc::clone(&state);
        let app_clone = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            st.evaluate_autoprofiles(&app_clone, ForegroundUpdate::Unchanged, &HashSet::new());
        })
        .await;
    }
    let snap = state.snapshot();
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn upsert_autoprofile_rule(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    rule: AutoProfileRule,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut cfg = state.autoprofiles.lock().unwrap();
        let _ = cfg.upsert_rule(rule).map_err(|msg| CommandError {
            code: "ERR_RULE_INVALID".into(),
            message: msg,
        })?;
        cfg.save(&state.autoprofiles_path).map_err(|msg| CommandError {
            code: "ERR_AUTO_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        guard.autoprofiles = cfg.clone();
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn delete_autoprofile_rule(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    rule_id: String,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut cfg = state.autoprofiles.lock().unwrap();
        cfg.delete_rule(&rule_id).map_err(|msg| CommandError {
            code: "ERR_RULE_DELETE".into(),
            message: msg,
        })?;
        cfg.save(&state.autoprofiles_path).map_err(|msg| CommandError {
            code: "ERR_AUTO_IO".into(),
            message: msg,
        })?;
        let mut engine = state.auto_engine.lock().unwrap();
        if engine.active_rule_id.as_deref() == Some(rule_id.as_str()) {
            engine.clear_state();
        }
        let mut guard = state.snapshot.lock().unwrap();
        guard.autoprofiles = cfg.clone();
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn move_autoprofile_rule(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    rule_id: String,
    delta: isize,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut cfg = state.autoprofiles.lock().unwrap();
        cfg.move_rule(&rule_id, delta).map_err(|msg| CommandError {
            code: "ERR_RULE_MOVE".into(),
            message: msg,
        })?;
        cfg.save(&state.autoprofiles_path).map_err(|msg| CommandError {
            code: "ERR_AUTO_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        guard.autoprofiles = cfg.clone();
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn set_hotkeys(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    bindings: HotkeyBindings,
) -> Result<AppStateSnapshot, CommandError> {
    let (_, normalized) = validate_hotkey_bindings(&bindings).map_err(|msg| CommandError {
        code: "ERR_HOTKEY_INVALID".into(),
        message: msg,
    })?;
    let st = Arc::clone(&state);
    let norm_for_thread = normalized.clone();
    let errors = tauri::async_runtime::spawn_blocking(move || {
        if let Some(pump) = st.system_pump.lock().unwrap().clone() {
            pump.rebind_hotkeys(norm_for_thread)
        } else {
            Vec::new()
        }
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?;
    if !errors.is_empty() {
        log_warn(&format!("hotkey conflicts: {}", errors.join("; ")));
    }
    let snap = {
        let mut cfg = state.autoprofiles.lock().unwrap();
        cfg.hotkeys = normalized;
        cfg.save(&state.autoprofiles_path).map_err(|msg| CommandError {
            code: "ERR_AUTO_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        guard.autoprofiles = cfg.clone();
        guard.hotkey_errors = errors.clone();
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    if !errors.is_empty() {
        return Err(CommandError {
            code: "ERR_HOTKEY_CONFLICT".into(),
            message: errors.join("; "),
        });
    }
    Ok(snap)
}

#[tauri::command]
pub async fn set_autostart(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    set_autostart_enabled(enabled).map_err(|msg| CommandError {
        code: "ERR_AUTOSTART".into(),
        message: msg,
    })?;
    let actual = get_autostart_enabled();
    log_info(&format!("autostart set to {actual}"));
    let snap = {
        let mut guard = state.snapshot.lock().unwrap();
        guard.autostart_enabled = actual;
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn set_notifications_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut guard = state.snapshot.lock().unwrap();
        guard.output_memory.notifications_enabled = enabled;
        guard.output_memory.save(&state.state_path).map_err(|msg| CommandError {
            code: "ERR_STATE_IO".into(),
            message: msg,
        })?;
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn open_logs_folder() -> Result<(), CommandError> {
    launch_logs_folder().map_err(|msg| CommandError {
        code: "ERR_LOGS_OPEN".into(),
        message: msg,
    })
}

#[tauri::command]
pub async fn get_diagnostic_report(
    state: State<'_, Arc<BackendState>>,
) -> Result<String, CommandError> {
    let snap = state.snapshot();
    let autostart = get_autostart_enabled();
    let recent = read_recent_logs(&default_log_file_path(), 50);
    Ok(format_diagnostic_report(&snap, autostart, &recent))
}

#[tauri::command]
pub async fn export_logs_bundle(
    state: State<'_, Arc<BackendState>>,
) -> Result<String, CommandError> {
    let snap = state.snapshot();
    let autostart = get_autostart_enabled();
    write_logs_bundle(&snap, autostart).map_err(|msg| CommandError {
        code: "ERR_LOGS_EXPORT".into(),
        message: msg,
    })
}

fn save_and_sync_software_dsp(
    app: &AppHandle,
    st: &BackendState,
    mutate: impl FnOnce(&mut crate::software_dsp::SoftwareDspSettings, OutputTarget),
) -> Result<AppStateSnapshot, CommandError> {
    {
        let mut guard = st.snapshot.lock().unwrap();
        let output = guard.hid.output;
        mutate(&mut guard.output_memory.software_dsp, output);
        let mut norm = guard.output_memory.software_dsp.clone().normalized();
        norm.sync_active_peq_mirror(output);
        guard.output_memory.software_dsp = norm;
        guard
            .output_memory
            .save(&st.state_path)
            .map_err(|msg| CommandError {
                code: "ERR_STATE_IO".into(),
                message: msg,
            })?;
    }
    st.sync_software_dsp_file();
    let snap = st.snapshot();
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn refresh_software_dsp_status(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        st.sync_software_dsp_file();
        let snap = st.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn connect_equalizer_apo(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        {
            let _io_guard = st.apo_io_lock.lock().unwrap();
            let _ = connect_apo_with_uac_fallback(&st.apo_config_path, &st.apo_active_path)
                .map_err(CommandError::from)?;
        }
        save_and_sync_software_dsp(&app, &st, |dsp, _| {
            dsp.enabled = true;
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn disconnect_equalizer_apo(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        {
            let _io_guard = st.apo_io_lock.lock().unwrap();
            disconnect_apo_with_uac_fallback(&st.apo_config_path, &st.apo_active_path)
                .map_err(CommandError::from)?;
        }
        save_and_sync_software_dsp(&app, &st, |dsp, _| {
            dsp.enabled = false;
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn open_equalizer_apo_site() -> Result<(), CommandError> {
    open_external_url(EQUALIZER_APO_URL).map_err(|msg| CommandError {
        code: "ERR_OPEN_URL".into(),
        message: msg,
    })
}

#[tauri::command]
pub async fn set_software_dsp_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        save_and_sync_software_dsp(&app, &st, |dsp, _| {
            dsp.enabled = enabled;
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_software_peq_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        save_and_sync_software_dsp(&app, &st, |dsp, output| {
            dsp.peq_for_mut(output).enabled = enabled;
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_software_peq_preamp(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    db: f32,
) -> Result<AppStateSnapshot, CommandError> {
    let seq = state.next_dsp_seq("sw_peq_preamp");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("sw_peq_preamp", seq) {
            return Ok(st.snapshot());
        }
        save_and_sync_software_dsp(&app, &st, |dsp, output| {
            dsp.peq_for_mut(output).peq.preamp = if db.is_finite() { db.clamp(-12.0, 12.0) } else { 0.0 };
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_software_peq_band(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    band_index: usize,
    band: PeqBand,
) -> Result<AppStateSnapshot, CommandError> {
    if band_index >= PEQ_BAND_COUNT {
        return Err(CommandError {
            code: "ERR_INVALID_PARAM".into(),
            message: "PEQ band index out of range".into(),
        });
    }
    let key = format!("sw_peq_band_{band_index}");
    let seq = state.next_dsp_seq(&key);
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq(&key, seq) {
            return Ok(st.snapshot());
        }
        save_and_sync_software_dsp(&app, &st, |dsp, output| {
            let slot = dsp.peq_for_mut(output);
            pad_peq_bands(&mut slot.peq);
            slot.peq.bands[band_index] = band.normalized();
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn reset_software_peq_flat(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let _ = state.next_dsp_seq("sw_peq_preamp");
    for i in 0..PEQ_BAND_COUNT {
        let _ = state.next_dsp_seq(&format!("sw_peq_band_{i}"));
    }
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        save_and_sync_software_dsp(&app, &st, |dsp, output| {
            let slot = dsp.peq_for_mut(output);
            slot.peq.preamp = 0.0;
            pad_peq_bands(&mut slot.peq);
            for band in &mut slot.peq.bands {
                band.gain_db = 0.0;
            }
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn auto_software_peq_preamp(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    let seq = state.next_dsp_seq("sw_peq_preamp");
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        if !st.is_latest_dsp_seq("sw_peq_preamp", seq) {
            return Ok(st.snapshot());
        }
        save_and_sync_software_dsp(&app, &st, |dsp, output| {
            let slot = dsp.peq_for_mut(output);
            slot.peq.preamp = compute_peq_auto_preamp_db(&slot.peq);
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn load_software_peq_from_profile(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    profile_id: String,
) -> Result<AppStateSnapshot, CommandError> {
    let _ = state.next_dsp_seq("sw_peq_preamp");
    for i in 0..PEQ_BAND_COUNT {
        let _ = state.next_dsp_seq(&format!("sw_peq_band_{i}"));
    }
    let peq = {
        let store = state.profiles.lock().unwrap();
        let prof = store.find(&profile_id).ok_or_else(|| CommandError {
            code: "ERR_PROFILE_NOT_FOUND".into(),
            message: "Profile not found".into(),
        })?;
        prof.parametric_eq.clone().ok_or_else(|| CommandError {
            code: "ERR_PROFILE_NO_PEQ".into(),
            message: "Selected profile does not contain parametric EQ data".into(),
        })?
    };
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        save_and_sync_software_dsp(&app, &st, |dsp, output| {
            let slot = dsp.peq_for_mut(output);
            slot.peq = peq.normalized();
            pad_peq_bands(&mut slot.peq);
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_crossfeed_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    mode: CrossfeedMode,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        save_and_sync_software_dsp(&app, &st, |dsp, _| {
            dsp.crossfeed = mode;
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_optical_volume_enabled(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        save_and_sync_software_dsp(&app, &st, |dsp, _| {
            dsp.optical_volume_enabled = enabled;
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn set_optical_volume_level(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    db: f32,
    muted: Option<bool>,
) -> Result<AppStateSnapshot, CommandError> {
    let clamped = if db.is_finite() {
        db.clamp(OPTICAL_VOL_MIN_DB, OPTICAL_VOL_MAX_DB)
    } else {
        0.0
    };
    let seq = state.volume_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let is_latest_db = st.volume_seq.load(Ordering::SeqCst) == seq;
        if !is_latest_db && muted.is_none() {
            return Ok(st.snapshot());
        }
        save_and_sync_software_dsp(&app, &st, |dsp, _| {
            if is_latest_db {
                dsp.optical_volume_db = clamped;
            }
            if let Some(m) = muted {
                dsp.optical_volume_muted = m;
            }
        })
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn reset_all_to_defaults(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
) -> Result<AppStateSnapshot, CommandError> {
    state.mark_manual_override();
    state.invalidate_all_dsp_seqs();
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let default_state = PersistedState::default();
        let default_profiles = ProfileStore::default();
        let default_auto = AutoProfilesConfig::default();

        // Save reset files first under canonical lock order.
        let (is_connected, was_direct, was_spdif_direct) = {
            let mut auto_cfg = st.autoprofiles.lock().unwrap();
            let mut engine = st.auto_engine.lock().unwrap();
            let mut store = st.profiles.lock().unwrap();
            let mut guard = st.snapshot.lock().unwrap();

            *auto_cfg = default_auto.clone();
            engine.clear_state();
            let _ = auto_cfg.save(&st.autoprofiles_path);

            *store = default_profiles.clone();
            let _ = store.save(&st.profiles_path);

            guard.output_memory = default_state.clone();
            let next_output = guard.hid.output;
            guard
                .output_memory
                .software_dsp
                .sync_active_peq_mirror(next_output);
            *st.window_bounds.lock().unwrap() = None;
            st.bounds_dirty.store(false, Ordering::Release);
            let _ = guard.output_memory.save(&st.state_path);

            guard.autoprofiles = auto_cfg.clone();
            sync_profile_fields(&mut guard, &store);

            (
                guard.hid.connection == HidConnectionState::Connected,
                guard.hid.direct_mode,
                guard.hid.spdif_mode == SpdifOutMode::Direct,
            )
        };

        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unmaximize();
            let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize::new(1120.0, 740.0)));
            let _ = window.center();
        }

        if let Some(pump) = st.system_pump.lock().unwrap().clone() {
            let errors = pump.rebind_hotkeys(default_auto.hotkeys);
            st.snapshot.lock().unwrap().hotkey_errors = errors;
        }

        if is_connected {
            struct InFlightGuard<'a>(&'a AtomicUsize);
            impl Drop for InFlightGuard<'_> {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            st.direct_mode_in_flight.fetch_add(1, Ordering::SeqCst);
            let _in_flight_guard = InFlightGuard(&st.direct_mode_in_flight);

            if was_direct {
                let _ = st.hid.send(G6Command::SetDirectMode(false));
            }
            if was_spdif_direct {
                let _ = st.hid.send(G6Command::SetSpdifMode(SpdifOutMode::Off));
            }
            let _ = st.hid.send(G6Command::ApplyDspProfile {
                sbx_master: false,
                scout_mode: false,
                sbx: SbxState::default(),
                eq: EqState::default(),
            });
            let _ = st.hid.send(G6Command::SetDacFilter(DacFilter::FastMin));
            let _ = st.hid.send(G6Command::SetDecoderMode(DecoderMode::Normal));
            {
                let _audio_guard = st.audio_write_lock.lock().unwrap();
                let _ = apply_audio_balance(0);
            }
            let (_, _) = st.reconcile_audio_for_mode(false, false);
        }

        st.sync_software_dsp_file();
        let snap = st.snapshot();
        log_info("reset all settings and audio state to defaults");
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    })
    .await
    .map_err(|e| CommandError {
        code: "ERR_TASK_JOIN".into(),
        message: e.to_string(),
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hearing_protection_order_applies_volume_before_switch_when_quieter_or_muted() {
        let loud = OutputVolumeMemory { volume: 80, muted: false };
        let quiet = OutputVolumeMemory { volume: 25, muted: false };
        let muted = OutputVolumeMemory { volume: 90, muted: true };

        assert!(should_apply_volume_before_switch(loud, quiet));
        assert!(should_apply_volume_before_switch(quiet, muted));
        assert!(!should_apply_volume_before_switch(quiet, loud));
    }

    #[test]
    fn test_command_error_codes_are_compact() {
        let e1 = CommandError::from(HidError::UnsupportedSpdifStereoMix);
        assert_eq!(e1.code, "ERR_SPDIF_UNSUPPORTED");
        let e2 = CommandError::from(AudioError::ElevationRequired);
        assert_eq!(e2.code, "ERR_AUDIO_UAC");
        let e3 = CommandError::from(ApoError::UacCancelled);
        assert_eq!(e3.code, "ERR_APO_UAC_CANCELLED");
        let e4 = CommandError::from(ApoError::NotInstalled);
        assert_eq!(e4.code, "ERR_APO_NOT_FOUND");
    }

    #[test]
    fn test_reconcile_hid_update_distinguishes_initial_connect_from_external_switch() {
        let mut app = AppStateSnapshot::default();
        app.audio.endpoint_found = true;
        app.audio.volume = 80;
        app.output_memory.headphones = OutputVolumeMemory { volume: 25, muted: false };
        app.output_memory.speakers = OutputVolumeMemory { volume: 40, muted: false };

        // 1. Initial connect reports Speakers -> records 80 into Speakers, leaves Headphones at 25
        let act1 = reconcile_hid_update(
            &mut app,
            HidSnapshot {
                connection: HidConnectionState::Connected,
                output: OutputTarget::Speakers,
                ..Default::default()
            },
            false,
        );
        assert_eq!(act1, ExternalOutputAction::None);
        assert_eq!(app.output_memory.speakers.volume, 80);
        assert_eq!(app.output_memory.headphones.volume, 25);

        // 2. Command-originated switch (is_unsolicited = false) does NOT double-swap memory
        let act_cmd = reconcile_hid_update(
            &mut app,
            HidSnapshot {
                connection: HidConnectionState::Connected,
                output: OutputTarget::Headphones,
                ..Default::default()
            },
            false,
        );
        assert_eq!(act_cmd, ExternalOutputAction::None);
        assert_eq!(app.audio.volume, 80);

        // Restore to Speakers before testing unsolicited external switch
        app.hid.output = OutputTarget::Speakers;

        // 3. Unsolicited external switch to Headphones -> saves 80 in Speakers, returns remembered 25 for Headphones
        let act2 = reconcile_hid_update(
            &mut app,
            HidSnapshot {
                connection: HidConnectionState::Connected,
                output: OutputTarget::Headphones,
                ..Default::default()
            },
            true,
        );
        assert_eq!(
            act2,
            ExternalOutputAction::ApplyRemembered(OutputVolumeMemory {
                volume: 25,
                muted: false
            })
        );
        assert_eq!(app.output_memory.speakers.volume, 80);
        assert_eq!(app.audio.volume, 25);
    }

    #[test]
    fn test_profile_switch_in_direct_mode_saves_behind_bypass_without_disabling_direct_mode() {
        let mut store = ProfileStore::default();
        let mut app = AppStateSnapshot::default();
        app.hid.direct_mode = true;
        app.hid.dac_filter = DacFilter::SlowLinear;
        app.profiles = store.profiles.clone();

        let applied = apply_profile_behind_direct_mode(&mut app, &mut store, "gaming").unwrap();
        assert_eq!(applied.id, "gaming");
        assert!(app.hid.direct_mode, "Direct Mode must remain active");
        assert_eq!(
            app.hid.dac_filter,
            DacFilter::SlowLinear,
            "Profile switch must not touch hardware routing"
        );
        assert_eq!(app.active_profile_id.as_deref(), Some("gaming"));
        assert!(app.hid.dsp.sbx.surround_enabled);
        assert!(app.hid.dsp.eq.enabled);
        assert!(store.pending_direct_apply);

        // Subsequent HID refresh while Direct Mode is still active must NOT clobber queued profile
        app.hid.dsp.sbx.surround_enabled = false;
        overlay_pending_direct_profile(&mut app, &store);
        assert!(
            app.hid.dsp.sbx.surround_enabled,
            "overlay must keep queued Direct Mode profile visible across HID refreshes"
        );

        // Deleting a queued custom profile clears pending_direct_apply
        let custom = store
            .save_custom("Queued", true, false, crate::protocol::SbxState::default(), crate::protocol::EqState::default())
            .unwrap();
        apply_profile_behind_direct_mode(&mut app, &mut store, &custom.id).unwrap();
        assert!(store.pending_direct_apply);
        store.delete_custom(&custom.id).unwrap();
        assert!(!store.pending_direct_apply);
    }

    #[test]
    fn test_prepare_output_profile_switch_preserves_per_output_profiles_and_direct_overlay() {
        let mut store = ProfileStore::default();
        store.set_active_profile_for(OutputTarget::Headphones, Some("music".into()));
        store.set_active_profile_for(OutputTarget::Speakers, Some("speakers-21-balanced".into()));

        let manual_hp_dsp = DspOutputSnapshot {
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: EqState {
                enabled: true,
                preamp: -2.0,
                bands: [2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0],
            },
        };

        // Switch Headphones -> Speakers in DSP mode: returns speakers-21-balanced
        let to_spk = prepare_output_profile_switch(
            &mut store,
            OutputTarget::Headphones,
            OutputTarget::Speakers,
            manual_hp_dsp.clone(),
            true,
            false,
        )
        .expect("must return speakers profile DSP");
        assert_eq!(store.active_profile_id.as_deref(), Some("speakers-21-balanced"));
        assert_eq!(to_spk.eq, store.find("speakers-21-balanced").unwrap().eq);
        assert_eq!(store.dsp_snapshot_for(OutputTarget::Headphones), Some(&manual_hp_dsp));
        assert!(!store.pending_direct_apply);

        // Switch Speakers -> Headphones in Direct Mode: queues pending_direct_apply, sends None
        let to_hp_direct = prepare_output_profile_switch(
            &mut store,
            OutputTarget::Speakers,
            OutputTarget::Headphones,
            to_spk.clone(),
            false,
            true,
        );
        assert!(to_hp_direct.is_none());
        assert_eq!(store.active_profile_id.as_deref(), Some("music"));
        assert!(store.pending_direct_apply);

        // Manual DSP snapshot (active_profile_id = None) survives Direct Mode switch & overlay
        store.set_active_profile_for(OutputTarget::Headphones, None);
        store.set_dsp_snapshot_for(OutputTarget::Headphones, manual_hp_dsp.clone());
        let to_manual_hp = prepare_output_profile_switch(
            &mut store,
            OutputTarget::Speakers,
            OutputTarget::Headphones,
            to_spk,
            false,
            true,
        );
        assert!(to_manual_hp.is_none());
        assert!(store.active_profile_id.is_none());
        assert!(store.pending_direct_apply, "manual DSP snapshot must stay queued behind Direct Mode");
        let mut app = AppStateSnapshot::default();
        app.hid.output = OutputTarget::Headphones;
        app.hid.direct_mode = true;
        overlay_pending_direct_profile(&mut app, &store);
        assert_eq!(app.hid.dsp.eq, manual_hp_dsp.eq);
    }
}
