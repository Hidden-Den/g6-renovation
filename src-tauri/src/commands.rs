//! Tauri IPC commands and shared backend orchestration.

use crate::g6_hid::{G6Command, G6WorkerHandle, HidError, HidSnapshot};
use crate::protocol::{DacFilter, OutputTarget, SpdifOutMode};
use crate::state::{default_state_path, AppStateSnapshot, OutputVolumeMemory, PersistedState};
use crate::win_audio::{
    is_sb_command_running, play_channel_test_tone, read_audio_snapshot, set_format_and_channels,
    set_volume_and_mute, AudioError, AudioFormatPreset, AudioSnapshot, ChannelLayout,
};
use serde::Serialize;
use std::path::PathBuf;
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
            HidError::WorkerClosed => "ERR_HID_WORKER",
            HidError::Transport(_) => "ERR_HID_IO",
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

pub struct BackendState {
    pub hid: G6WorkerHandle,
    pub snapshot: Arc<Mutex<AppStateSnapshot>>,
    pub state_path: PathBuf,
}

impl BackendState {
    pub fn snapshot(&self) -> AppStateSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot();
        let _ = app.emit(EVENT_STATE_CHANGED, &snap);
    }

    pub fn update_hid_snapshot(&self, hid: HidSnapshot, app: &AppHandle) {
        let mut guard = self.snapshot.lock().unwrap();
        let prev_output = guard.hid.output;
        guard.hid = hid;
        // If output changed externally (hardware switch / baseline read), sync active memory
        if prev_output != guard.hid.output && guard.audio.endpoint_found {
            let active = guard.hid.output;
            let live = OutputVolumeMemory::clamped(guard.audio.volume, guard.audio.muted);
            guard.output_memory.set_output_memory(active, live);
        }
        drop(guard);
        self.emit_state(app);
    }

    pub fn refresh_audio_and_conflicts(&self) {
        let audio = read_audio_snapshot().unwrap_or_default();
        let sb_running = is_sb_command_running();
        let mut guard = self.snapshot.lock().unwrap();
        guard.audio = audio.clone();
        guard.sb_command_running = sb_running;
        if audio.endpoint_found {
            let active_out = guard.hid.output;
            guard.output_memory.set_output_memory(
                active_out,
                OutputVolumeMemory::clamped(audio.volume, audio.muted),
            );
        }
    }

    pub fn destroy_on_close_enabled(&self) -> bool {
        self.snapshot.lock().unwrap().output_memory.destroy_on_close
    }

    pub fn switch_output_inner(
        &self,
        app: &AppHandle,
        target: OutputTarget,
    ) -> Result<AppStateSnapshot, CommandError> {
        let (prev_output, current_live, next_mem) = {
            let mut guard = self.snapshot.lock().unwrap();
            let prev = guard.hid.output;
            let live_audio = read_audio_snapshot().unwrap_or_else(|_| guard.audio.clone());
            let live = OutputVolumeMemory::clamped(live_audio.volume, live_audio.muted);
            let next = if prev == target {
                guard.output_memory.set_output_memory(target, live);
                live
            } else {
                guard
                    .output_memory
                    .switch_output_memory(prev, target, live.volume, live.muted)
            };
            let _ = guard.output_memory.save(&self.state_path);
            (prev, live, next)
        };

        let apply_before = prev_output != target
            && should_apply_volume_before_switch(current_live, next_mem);

        if apply_before {
            let _ = set_volume_and_mute(Some(next_mem.volume), Some(next_mem.muted));
        }

        let hid_snap = self.hid.send(G6Command::SetOutput(target))?;

        if prev_output != target && !apply_before {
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
        st.refresh_audio_and_conflicts();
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
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        set_volume_and_mute(Some(clamped), None)?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio.volume = clamped;
            let active = guard.hid.output;
            let muted = guard.audio.muted;
            guard
                .output_memory
                .set_output_memory(active, OutputVolumeMemory::clamped(clamped, muted));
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
pub async fn set_mute(
    app: AppHandle,
    state: State<'_, Arc<BackendState>>,
    muted: bool,
) -> Result<AppStateSnapshot, CommandError> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        set_volume_and_mute(None, Some(muted))?;
        let snap = {
            let mut guard = st.snapshot.lock().unwrap();
            guard.audio.muted = muted;
            let active = guard.hid.output;
            let vol = guard.audio.volume;
            guard
                .output_memory
                .set_output_memory(active, OutputVolumeMemory::clamped(vol, muted));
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
}
