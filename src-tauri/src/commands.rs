//! Tauri IPC commands and shared backend orchestration.

use crate::g6_hid::{G6Command, G6WorkerHandle, HidConnectionState, HidError, HidSnapshot};
use crate::profiles::{
    default_profiles_path, discover_sb_command_dir, scan_sb_command_dir, ProfileStore,
    SbImportCandidate, SbImportScanResult, SoundProfile,
};
use crate::protocol::{DacFilter, OutputTarget, SbxEffect, SmartVolumeMode, SpdifOutMode};
use crate::state::{default_state_path, AppStateSnapshot, OutputVolumeMemory, PersistedState};
use crate::win_audio::{
    is_sb_command_running, play_channel_test_tone, read_audio_snapshot, set_format_and_channels,
    set_volume_and_mute, AudioError, AudioFormatPreset, AudioSnapshot, ChannelLayout,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

pub const EVENT_STATE_CHANGED: &str = "g6-state-changed";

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
            AudioError::TestToneBusy => "ERR_TEST_BUSY",
            AudioError::Com(_) => "ERR_AUDIO_COM",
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

    if state.hid.connection != HidConnectionState::Connected || !state.audio.endpoint_found {
        return ExternalOutputAction::None;
    }

    let live = OutputVolumeMemory::clamped(state.audio.volume, state.audio.muted);
    if prev_conn != HidConnectionState::Connected {
        state.output_memory.set_output_memory(state.hid.output, live);
        return ExternalOutputAction::None;
    }

    if is_unsolicited && prev_output != state.hid.output {
        let target_mem =
            state
                .output_memory
                .switch_output_memory(prev_output, state.hid.output, live.volume, live.muted);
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
    pub flushing_pending_profile: AtomicBool,
    pub dsp_param_seq: Mutex<HashMap<String, u64>>,
    pub audio_write_lock: Arc<Mutex<()>>,
    pub volume_seq: AtomicU64,
}

/// Overlay a pending Direct Mode profile onto `state.hid` so HID worker refreshes while Direct Mode
/// is active never clobber the profile saved behind the bypass.
pub fn overlay_pending_direct_profile(state: &mut AppStateSnapshot, store: &ProfileStore) {
    if !state.hid.direct_mode || !store.pending_direct_apply {
        return;
    }
    if let Some(prof) = store
        .active_profile_id
        .as_deref()
        .and_then(|id| store.find(id))
    {
        state.hid.sbx_active = prof.sbx_master;
        state.hid.scout_active = prof.scout_mode;
        state.hid.dsp.sbx = prof.sbx.clone();
        state.hid.dsp.eq = prof.eq.clone();
    }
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
    store.active_profile_id = Some(profile.id.clone());
    store.pending_direct_apply = true;
    state.active_profile_id = store.active_profile_id.clone();
    state.profiles = store.profiles.clone();
    overlay_pending_direct_profile(state, store);
    Ok(profile)
}

impl BackendState {
    pub fn snapshot(&self) -> AppStateSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    }

    pub fn update_hid_snapshot(
        self: &Arc<Self>,
        hid: HidSnapshot,
        is_unsolicited: bool,
        app: &AppHandle,
    ) {
        let (action, pending_to_flush) = {
            // Lock order invariant: always lock `profiles` before `snapshot`.
            let store = self.profiles.lock().unwrap();
            let mut guard = self.snapshot.lock().unwrap();
            let act = reconcile_hid_update(&mut guard, hid, is_unsolicited);
            if matches!(act, ExternalOutputAction::ApplyRemembered(_)) {
                let _ = guard.output_memory.save(&self.state_path);
            }
            overlay_pending_direct_profile(&mut guard, &store);

            let pending = if guard.hid.connection == HidConnectionState::Connected
                && !guard.hid.direct_mode
                && store.pending_direct_apply
            {
                store
                    .active_profile_id
                    .as_deref()
                    .and_then(|id| store.find(id))
                    .cloned()
            } else {
                None
            };
            (act, pending)
        };
        if let ExternalOutputAction::ApplyRemembered(mem) = action {
            let lock = Arc::clone(&self.audio_write_lock);
            let _ = std::thread::Builder::new()
                .name("g6-ext-vol".into())
                .spawn(move || {
                    let _g = lock.lock().unwrap();
                    let _ = set_volume_and_mute(Some(mem.volume), Some(mem.muted));
                });
        }
        if let Some(prof) = pending_to_flush {
            if !self.flushing_pending_profile.swap(true, Ordering::SeqCst) {
                let st = Arc::clone(self);
                let app_clone = app.clone();
                let _ = std::thread::Builder::new()
                    .name("g6-flush-profile".into())
                    .spawn(move || {
                        let still_pending = {
                            let store = st.profiles.lock().unwrap();
                            store.pending_direct_apply
                                && store.active_profile_id.as_deref() == Some(prof.id.as_str())
                        };
                        if still_pending {
                            let applied = st.hid.send(G6Command::ApplyDspProfile {
                                sbx_master: prof.sbx_master,
                                scout_mode: prof.scout_mode,
                                sbx: prof.sbx,
                                eq: prof.eq,
                            });
                            if applied.is_ok() {
                                let mut store = st.profiles.lock().unwrap();
                                if store.active_profile_id.as_deref() == Some(prof.id.as_str()) {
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
        let audio = read_audio_snapshot().unwrap_or_default();
        let sb_running = is_sb_command_running();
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

    pub fn destroy_on_close_enabled(&self) -> bool {
        self.snapshot.lock().unwrap().output_memory.destroy_on_close
    }

    pub fn switch_output_inner(
        &self,
        app: &AppHandle,
        target: OutputTarget,
    ) -> Result<AppStateSnapshot, CommandError> {
        let _audio_guard = self.audio_write_lock.lock().unwrap();
        let (prev_output, current_live, next_mem, endpoint_found) = {
            let guard = self.snapshot.lock().unwrap();
            if guard.hid.connection != HidConnectionState::Connected {
                return Err(CommandError::from(HidError::ControlInterfaceNotFound));
            }
            let prev = guard.hid.output;
            let live_audio = read_audio_snapshot().unwrap_or_else(|_| guard.audio.clone());
            let live = OutputVolumeMemory::clamped(live_audio.volume, live_audio.muted);
            let next = if prev == target {
                live
            } else {
                guard.output_memory.get_output_memory(target)
            };
            (prev, live, next, live_audio.endpoint_found)
        };

        let apply_before = endpoint_found
            && prev_output != target
            && should_apply_volume_before_switch(current_live, next_mem);

        if apply_before {
            let _ = set_volume_and_mute(Some(next_mem.volume), Some(next_mem.muted));
        }

        let hid_snap = match self.hid.send(G6Command::SetOutput(target)) {
            Ok(snap) => snap,
            Err(err) => {
                if apply_before {
                    let _ = set_volume_and_mute(Some(current_live.volume), Some(current_live.muted));
                }
                return Err(CommandError::from(err));
            }
        };

        if endpoint_found && prev_output != target && !apply_before {
            let _ = set_volume_and_mute(Some(next_mem.volume), Some(next_mem.muted));
        }

        let audio = read_audio_snapshot().unwrap_or_else(|_| AudioSnapshot {
            volume: next_mem.volume,
            muted: next_mem.muted,
            ..self.snapshot.lock().unwrap().audio.clone()
        });

        let snap = {
            let store = self.profiles.lock().unwrap();
            let mut guard = self.snapshot.lock().unwrap();
            guard.hid = hid_snap;
            overlay_pending_direct_profile(&mut guard, &store);
            guard.audio = audio;
            guard.sb_command_running = is_sb_command_running();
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
            let _ = guard.output_memory.save(&self.state_path);
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    }

    pub fn set_direct_mode_inner(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<AppStateSnapshot, CommandError> {
        struct FlushFlagGuard<'a>(&'a AtomicBool);
        impl Drop for FlushFlagGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }

        // Prevent `update_hid_snapshot` from spawning a concurrent `g6-flush-profile` thread
        // while `set_direct_mode_inner(false)` itself handles flushing any pending profile.
        let _flush_guard = if !enabled {
            self.flushing_pending_profile.store(true, Ordering::SeqCst);
            Some(FlushFlagGuard(&self.flushing_pending_profile))
        } else {
            None
        };

        let _ = self.hid.send(G6Command::SetDirectMode(enabled))?;
        if !enabled {
            let pending = {
                let store = self.profiles.lock().unwrap();
                if store.pending_direct_apply {
                    store
                        .active_profile_id
                        .as_deref()
                        .and_then(|id| store.find(id))
                        .cloned()
                } else {
                    None
                }
            };
            if let Some(prof) = pending {
                if self
                    .hid
                    .send(G6Command::ApplyDspProfile {
                        sbx_master: prof.sbx_master,
                        scout_mode: prof.scout_mode,
                        sbx: prof.sbx,
                        eq: prof.eq,
                    })
                    .is_ok()
                {
                    let mut store = self.profiles.lock().unwrap();
                    if store.active_profile_id.as_deref() == Some(prof.id.as_str()) {
                        store.pending_direct_apply = false;
                        let _ = store.save(&self.profiles_path);
                    }
                }
            }
        }
        let audio = read_audio_snapshot().unwrap_or_else(|_| self.snapshot.lock().unwrap().audio.clone());
        let snap = {
            let store = self.profiles.lock().unwrap();
            let mut guard = self.snapshot.lock().unwrap();
            overlay_pending_direct_profile(&mut guard, &store);
            guard.audio = audio;
            guard.sb_command_running = is_sb_command_running();
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    }

    pub fn apply_profile_inner(
        &self,
        app: &AppHandle,
        profile_id: &str,
    ) -> Result<AppStateSnapshot, CommandError> {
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
            let snap = {
                let mut store = self.profiles.lock().unwrap();
                let mut guard = self.snapshot.lock().unwrap();
                let _ = apply_profile_behind_direct_mode(&mut guard, &mut store, profile_id)
                    .map_err(|msg| CommandError {
                        code: "ERR_PROFILE_NOT_FOUND".into(),
                        message: msg,
                    })?;
                let _ = store.save(&self.profiles_path);
                guard.clone()
            };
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
            sbx: prof.sbx,
            eq: prof.eq,
        })?;

        let snap = {
            let mut store = self.profiles.lock().unwrap();
            store.active_profile_id = Some(prof.id);
            store.pending_direct_apply = false;
            let _ = store.save(&self.profiles_path);
            let mut guard = self.snapshot.lock().unwrap();
            guard.profiles = store.profiles.clone();
            guard.active_profile_id = store.active_profile_id.clone();
            guard.clone()
        };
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
            if store.active_profile_id.is_some() || store.pending_direct_apply {
                store.active_profile_id = None;
                store.pending_direct_apply = false;
                let _ = store.save(&self.profiles_path);
            }
            let mut guard = self.snapshot.lock().unwrap();
            guard.active_profile_id = None;
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        snap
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
        let audio = read_audio_snapshot().unwrap_or_default();
        let sb_running = is_sb_command_running();
        let snap = {
            let store = st.profiles.lock().unwrap();
            let mut guard = st.snapshot.lock().unwrap();
            overlay_pending_direct_profile(&mut guard, &store);
            guard.audio = audio;
            guard.sb_command_running = sb_running;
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
        set_volume_and_mute(Some(clamped), None)?;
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
        let _ = st.hid.send(G6Command::SetSpdifMode(mode))?;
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
    format: AudioFormatPreset,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let layout = st.snapshot.lock().unwrap().audio.channel_layout;
        set_format_and_channels(format, layout)?;
        let audio = read_audio_snapshot().unwrap_or_else(|_| {
            let mut cur = st.snapshot.lock().unwrap().audio.clone();
            cur.format = format;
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
        let format = st.snapshot.lock().unwrap().audio.format;
        set_format_and_channels(format, layout)?;
        let audio = read_audio_snapshot().unwrap_or_else(|_| {
            let mut cur = st.snapshot.lock().unwrap().audio.clone();
            cur.channel_layout = layout;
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
pub async fn play_channel_test() -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(play_channel_test_tone)
        .await
        .map_err(|e| CommandError {
            code: "ERR_TASK_JOIN".into(),
            message: e.to_string(),
        })?
        .map_err(CommandError::from)
}

#[tauri::command]
pub async fn set_destroy_on_close(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    enabled: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut guard = state.snapshot.lock().unwrap();
        guard.output_memory.destroy_on_close = enabled;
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
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        guard.profiles = store.profiles.clone();
        guard.active_profile_id = store.active_profile_id.clone();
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
        let mut store = state.profiles.lock().unwrap();
        store.delete_custom(&profile_id).map_err(|msg| CommandError {
            code: "ERR_PROFILE_DELETE".into(),
            message: msg,
        })?;
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        guard.profiles = store.profiles.clone();
        guard.active_profile_id = store.active_profile_id.clone();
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
pub async fn import_sb_command_items(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    items: Vec<SbImportCandidate>,
) -> Result<AppStateSnapshot, CommandError> {
    let snap = {
        let mut store = state.profiles.lock().unwrap();
        store.import_candidates(&items);
        store.save(&state.profiles_path).map_err(|msg| CommandError {
            code: "ERR_PROFILE_IO".into(),
            message: msg,
        })?;
        let mut guard = state.snapshot.lock().unwrap();
        guard.profiles = store.profiles.clone();
        guard.active_profile_id = store.active_profile_id.clone();
        guard.clone()
    };
    let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    Ok(snap)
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
}
