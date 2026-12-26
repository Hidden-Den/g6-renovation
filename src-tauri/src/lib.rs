//! G6 Renovation Tauri v2 backend entry point.

pub mod commands;
pub mod g6_hid;
pub mod profiles;
pub mod protocol;
pub mod state;
pub mod tray;
pub mod win_audio;

use crate::commands::{
    apply_profile, delete_profile, get_app_state, import_sb_command_items,
    initial_persisted_state, initial_profile_store, play_channel_test, refresh_state,
    reset_eq_flat, save_custom_profile, scan_sb_command_imports, set_audio_format, set_bass_xover,
    set_channel_layout, set_dac_filter, set_destroy_on_close, set_direct_mode, set_eq_band,
    set_eq_enabled, set_eq_preamp, set_mute, set_output, set_sbx_effect, set_sbx_master,
    set_scout_mode, set_smart_volume_mode, set_spdif_mode, set_volume, BackendState,
};
use crate::g6_hid::G6WorkerHandle;
use crate::state::AppStateSnapshot;
use crate::tray::setup_tray;
use crate::win_audio::{is_sb_command_running, read_audio_snapshot};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Manager, RunEvent};

pub fn run() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let (state_path, persisted) = initial_persisted_state();
            let (profiles_path, profile_store) = initial_profile_store();
            let snapshot = Arc::new(Mutex::new(AppStateSnapshot {
                audio: read_audio_snapshot().unwrap_or_default(),
                output_memory: persisted,
                sb_command_running: is_sb_command_running(),
                profiles: profile_store.profiles.clone(),
                active_profile_id: profile_store.active_profile_id.clone(),
                ..Default::default()
            }));

            let app_handle_hid = app.handle().clone();
            let backend_slot: Arc<Mutex<Option<Arc<BackendState>>>> = Arc::new(Mutex::new(None));
            let backend_slot_cb = Arc::clone(&backend_slot);

            // Hold backend_slot across spawn + assignment so early initial HID callbacks never drop.
            let backend = {
                let mut slot_guard = backend_slot.lock().unwrap();
                let hid = G6WorkerHandle::spawn(move |hid_snap, is_unsolicited| {
                    if let Some(backend) = backend_slot_cb.lock().unwrap().as_ref() {
                        backend.update_hid_snapshot(hid_snap, is_unsolicited, &app_handle_hid);
                    }
                });

                let backend = Arc::new(BackendState {
                    hid,
                    snapshot,
                    state_path,
                    profiles_path,
                    profiles: Arc::new(Mutex::new(profile_store)),
                    flushing_pending_profile: AtomicBool::new(false),
                    dsp_param_seq: Mutex::new(HashMap::new()),
                    audio_write_lock: Arc::new(Mutex::new(())),
                    volume_seq: AtomicU64::new(0),
                });
                *slot_guard = Some(Arc::clone(&backend));
                backend
            };
            app.manage(Arc::clone(&backend));

            setup_tray(app)?;

            // Lightweight background monitor (every 3s) for Windows volume wheel changes & Creative.SBCommand.exe
            let poll_app = app.handle().clone();
            let poll_backend = Arc::clone(&backend);
            std::thread::Builder::new()
                .name("g6-system-sync".into())
                .spawn(move || loop {
                    std::thread::sleep(Duration::from_secs(3));
                    let prev = poll_backend.snapshot();
                    if !poll_backend.refresh_audio_and_conflicts(false) {
                        continue;
                    }
                    let next = poll_backend.snapshot();
                    if prev.audio != next.audio || prev.sb_command_running != next.sb_command_running {
                        poll_backend.emit_state(&poll_app);
                    }
                })
                .ok();

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            refresh_state,
            set_output,
            set_direct_mode,
            set_volume,
            set_mute,
            set_dac_filter,
            set_spdif_mode,
            set_audio_format,
            set_channel_layout,
            play_channel_test,
            set_destroy_on_close,
            set_sbx_master,
            set_scout_mode,
            set_sbx_effect,
            set_smart_volume_mode,
            set_bass_xover,
            set_eq_enabled,
            set_eq_preamp,
            set_eq_band,
            reset_eq_flat,
            apply_profile,
            save_custom_profile,
            delete_profile,
            scan_sb_command_imports,
            import_sb_command_items,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build G6 Renovation Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            // Destroy-on-close: when the last window closes (code is None), keep the Rust
            // process + tray + HID worker running (~20-30 MB RAM) without WebView2.
            if code.is_none() {
                if let Some(backend) = app_handle.try_state::<Arc<BackendState>>() {
                    if backend.destroy_on_close_enabled() {
                        api.prevent_exit();
                    }
                }
            }
        }
    });
}
