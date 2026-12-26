//! Tauri IPC commands and shared backend orchestration.

use crate::g6_hid::{G6Command, G6WorkerHandle, HidConnectionState, HidError, HidSnapshot};
use crate::protocol::{DacFilter, OutputTarget, SpdifOutMode};
use crate::state::{default_state_path, AppStateSnapshot, OutputVolumeMemory, PersistedState};
use crate::win_audio::{
    is_sb_command_running, play_channel_test_tone, read_audio_snapshot, set_format_and_channels,
    set_volume_and_mute, AudioError, AudioFormatPreset, AudioSnapshot, ChannelLayout,
};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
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
    pub audio_write_lock: Arc<Mutex<()>>,
    pub volume_seq: AtomicU64,
}

impl BackendState {
    pub fn snapshot(&self) -> AppStateSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    }

    pub fn update_hid_snapshot(&self, hid: HidSnapshot, is_unsolicited: bool, app: &AppHandle) {
        let action = {
            let mut guard = self.snapshot.lock().unwrap();
            let act = reconcile_hid_update(&mut guard, hid, is_unsolicited);
            if matches!(act, ExternalOutputAction::ApplyRemembered(_)) {
                let _ = guard.output_memory.save(&self.state_path);
            }
            act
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
            let mut guard = self.snapshot.lock().unwrap();
            guard.hid = hid_snap;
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
        let hid_snap = self.hid.send(G6Command::SetDirectMode(enabled))?;
        let audio = read_audio_snapshot().unwrap_or_else(|_| self.snapshot.lock().unwrap().audio.clone());
        let snap = {
            let mut guard = self.snapshot.lock().unwrap();
            guard.hid = hid_snap;
            guard.audio = audio;
            guard.sb_command_running = is_sb_command_running();
            guard.clone()
        };
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
        Ok(snap)
    }
}

pub fn initial_persisted_state() -> (PathBuf, PersistedState) {
    let path = default_state_path();
    let prefs = PersistedState::load_or_default(&path);
    (path, prefs)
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
        let hid = st.hid.send(G6Command::Refresh)?;
        let audio = read_audio_snapshot().unwrap_or_default();
        let sb_running = is_sb_command_running();
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.hid = hid;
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
        let hid = st.hid.send(G6Command::SetDacFilter(filter))?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.hid = hid;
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
pub async fn set_spdif_mode(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    mode: SpdifOutMode,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let hid = st.hid.send(G6Command::SetSpdifMode(mode))?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.hid = hid;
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
}
