//! G6 Renovation Tauri v2 backend entry point.

pub mod autoeq;
mod autoeq_data;
pub mod autoprofiles;
pub mod commands;
pub mod g6_hid;
pub mod hotkeys;
pub mod profiles;
pub mod protocol;
pub mod software_dsp;
pub mod state;
pub mod system;
pub mod tray;
pub mod win_audio;

use crate::autoprofiles::{AutoMatchMode, AutoProfileEngine, ForegroundUpdate};
use crate::commands::{
    apply_dsp_snapshot, apply_profile, auto_preamp, auto_software_peq_preamp,
    connect_equalizer_apo, delete_autoprofile_rule, delete_profile, disconnect_equalizer_apo,
    export_logs_bundle, get_app_state, get_autoeq_catalog, get_diagnostic_report,
    import_autoeq_profile, import_eq_txt, import_sb_command_items, initial_autoprofiles_config,
    initial_persisted_state, initial_profile_store, load_software_peq_from_profile,
    move_autoprofile_rule, open_equalizer_apo_site, open_logs_folder, play_channel_test, preview_eq_txt, refresh_software_dsp_status,
    refresh_state, rename_profile, reorder_quick_profiles, reset_all_to_defaults, reset_eq_flat, reset_software_peq_flat,
    restore_builtin_profiles, save_custom_profile, scan_sb_command_imports, set_audio_format,
    set_autoprofiles_enabled, set_autostart, set_balance, set_bass_xover, set_channel_layout,
    set_crossfeed_mode, set_dac_filter, set_decoder_mode, set_close_behavior, set_direct_mode,
    set_eq_band, set_eq_enabled, set_eq_preamp, set_g6_default_playback, set_hotkeys,
    set_input_level, set_lighting_color, set_lighting_enabled, set_lighting_mode, set_mic_boost,
    set_mute, set_noise_reduction_level, set_notifications_enabled, set_optical_volume_enabled,
    set_optical_volume_level, set_output, set_profile_pinned, set_sbx_effect, set_sbx_master,
    set_scout_mode, set_smart_volume_mode, set_software_dsp_enabled, set_software_peq_band,
    set_software_peq_enabled, set_software_peq_preamp, set_spdif_mode, set_speaker_connection,
    set_voice_switch, set_volume, toggle_mic_mute, upsert_autoprofile_rule, BackendState,
};
use crate::g6_hid::G6WorkerHandle;
use crate::software_dsp::{default_active_dsp_path, default_apo_config_path};
use crate::state::{AppStateSnapshot, CloseBehavior};
use crate::system::{
    acquire_single_instance_or_activate, get_autostart_enabled, is_system_taskbar_light, log_info,
    SystemEvent, SystemEventPump,
};
use crate::tray::{
    apply_saved_window_bounds, setup_tray, show_or_recreate_main_window, update_tray_icon_for_theme,
};
use crate::win_audio::{read_audio_snapshot_for_mode, running_exe_names};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Manager, RunEvent, WindowEvent};

pub fn run() {
    let Some(_single_instance) = acquire_single_instance_or_activate() else {
        return;
    };

    let app = tauri::Builder::default()
        .setup(|app| {
            let (state_path, persisted) = initial_persisted_state();
            let (profiles_path, profile_store) = initial_profile_store();
            let (autoprofiles_path, autoprofiles_cfg) = initial_autoprofiles_config();
            let running_init = running_exe_names();
            let initial_window_bounds = persisted.window_bounds;
            let snapshot = Arc::new(Mutex::new(AppStateSnapshot {
                audio: read_audio_snapshot_for_mode(false, false).unwrap_or_default(),
                output_memory: persisted,
                sb_command_running: running_init.contains("creative.sbcommand.exe"),
                profiles: profile_store.profiles.clone(),
                active_profile_id: profile_store.active_profile_id.clone(),
                headphones_profile_id: profile_store.headphones_profile_id.clone(),
                speakers_profile_id: profile_store.speakers_profile_id.clone(),
                headphones_quick_ids: profile_store.quick_ids_for(crate::protocol::OutputTarget::Headphones),
                speakers_quick_ids: profile_store.quick_ids_for(crate::protocol::OutputTarget::Speakers),
                deleted_builtin_count: profile_store.deleted_builtin_ids.len(),
                autoprofiles: autoprofiles_cfg.clone(),
                autostart_enabled: get_autostart_enabled(),
                hotkey_errors: Vec::new(),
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
                    autoprofiles_path,
                    autoprofiles: Arc::new(Mutex::new(autoprofiles_cfg.clone())),
                    auto_engine: Arc::new(Mutex::new(AutoProfileEngine::default())),
                    auto_eval_lock: Mutex::new(()),
                    mode_transition_lock: Mutex::new(()),
                    system_pump: Mutex::new(None),
                    flushing_pending_profile: AtomicBool::new(false),
                    direct_mode_in_flight: AtomicUsize::new(0),
                    direct_audio_syncing: AtomicBool::new(false),
                    direct_audio_sync_gen: AtomicU64::new(0),
                    ext_dsp_gen: AtomicU64::new(0),
                    dsp_param_seq: Mutex::new(HashMap::new()),
                    audio_write_lock: Arc::new(Mutex::new(())),
                    volume_seq: AtomicU64::new(0),
                    optical_volume_seq: AtomicU64::new(0),
                    hotkey_in_flight: AtomicBool::new(false),
                    last_tray_key: Mutex::new(None),
                    apo_config_path: default_apo_config_path(),
                    apo_active_path: default_active_dsp_path(),
                    apo_io_lock: Mutex::new(()),
                    window_bounds: Mutex::new(initial_window_bounds),
                    bounds_dirty: AtomicBool::new(false),
                    app_exiting: AtomicBool::new(false),
                });
                *slot_guard = Some(Arc::clone(&backend));
                backend
            };
            backend.sync_software_dsp_file();

            let app_handle_sys = app.handle().clone();
            let sys_backend = Arc::clone(&backend);
            // Single persistent FIFO worker for ForegroundChanged events so rapid Alt-Tab
            // never evaluates out of order or spawns unbounded threads during USB re-enum.
            let (fg_tx, fg_rx) = std::sync::mpsc::channel::<Option<String>>();
            let fg_app = app.handle().clone();
            let fg_backend = Arc::clone(&backend);
            let _ = std::thread::Builder::new()
                .name("g6-auto-fg-worker".into())
                .spawn(move || {
                    while let Ok(mut exe) = fg_rx.recv() {
                        // Coalesce burst Alt-Tab events to the most recent foreground window
                        while let Ok(newer) = fg_rx.try_recv() {
                            exe = newer;
                        }
                        let has_proc_rules = fg_backend
                            .autoprofiles
                            .lock()
                            .unwrap()
                            .rules
                            .iter()
                            .any(|r| r.enabled && r.match_mode == AutoMatchMode::RunningProcess);
                        let running = if has_proc_rules {
                            running_exe_names()
                        } else {
                            HashSet::new()
                        };
                        fg_backend.evaluate_autoprofiles(
                            &fg_app,
                            ForegroundUpdate::Changed(exe.as_deref()),
                            &running,
                        );
                    }
                });
            let (pump, hotkey_errors) =
                SystemEventPump::start(autoprofiles_cfg.hotkeys, move |event| match event {
                    SystemEvent::ForegroundChanged(exe) => {
                        let _ = fg_tx.send(exe);
                    }
                    SystemEvent::HotkeyPressed(action) => {
                        sys_backend.handle_hotkey(&app_handle_sys, action);
                    }
                    SystemEvent::ActivateMainWindow => {
                        show_or_recreate_main_window(&app_handle_sys);
                    }
                });
            *backend.system_pump.lock().unwrap() = Some(Arc::new(pump));
            if !hotkey_errors.is_empty() {
                backend.snapshot.lock().unwrap().hotkey_errors = hotkey_errors;
            }
            log_info("G6 Renovation started");
            app.manage(Arc::clone(&backend));

            let initial_snap = backend.snapshot();
            let applied_taskbar_light = setup_tray(app, &initial_snap)?;
            let post_tray_snap = backend.snapshot();
            if crate::tray::sync_tray_menu(app.handle(), &post_tray_snap) {
                *backend.last_tray_key.lock().unwrap() =
                    Some(crate::tray::tray_menu_key(&post_tray_snap));
            }

            if let Some(window) = app.get_webview_window("main") {
                apply_saved_window_bounds(&window, backend.saved_window_bounds());
                let _ = window.show();
                let _ = window.set_focus();
                backend.capture_window_bounds(&window);
            }

            // Lightweight background monitor (every 3s) for Windows volume wheel,
            // Creative.SBCommand.exe conflict detection, and RunningProcess auto-profile rules.
            let poll_app = app.handle().clone();
            let poll_backend = Arc::clone(&backend);
            std::thread::Builder::new()
                .name("g6-system-sync".into())
                .spawn(move || {
                    let mut last_taskbar_light = applied_taskbar_light;
                    loop {
                        std::thread::sleep(Duration::from_secs(3));
                        let current_light = is_system_taskbar_light();
                        if last_taskbar_light != Some(current_light)
                            && update_tray_icon_for_theme(&poll_app, current_light)
                        {
                            last_taskbar_light = Some(current_light);
                        }
                        poll_backend.flush_window_bounds();
                        let prev = poll_backend.snapshot();
                        let need_proc_eval = poll_backend
                            .autoprofiles
                            .lock()
                            .unwrap()
                            .rules
                            .iter()
                            .any(|r| r.enabled && r.match_mode == AutoMatchMode::RunningProcess)
                            || poll_backend.auto_engine.lock().unwrap().active_rule_id.is_some();
                        if need_proc_eval {
                            let running = running_exe_names();
                            poll_backend.evaluate_autoprofiles(
                                &poll_app,
                                ForegroundUpdate::Unchanged,
                                &running,
                            );
                        }
                        if !poll_backend.refresh_audio_and_conflicts(false) {
                            continue;
                        }
                        let next = poll_backend.snapshot();
                        if prev.audio != next.audio
                            || prev.sb_command_running != next.sb_command_running
                        {
                            poll_backend.emit_state(&poll_app);
                        }
                    }
                })
                .ok();

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    if let (Some(backend), Some(wv)) = (
                        window.try_state::<Arc<BackendState>>(),
                        window.app_handle().get_webview_window("main"),
                    ) {
                        backend.capture_window_bounds(&wv);
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    if let Some(backend) = window.try_state::<Arc<BackendState>>() {
                        if backend.is_exiting() {
                            return;
                        }
                        if let Some(wv) = window.app_handle().get_webview_window("main") {
                            backend.capture_window_bounds(&wv);
                            backend.flush_window_bounds();
                        }
                        match backend.close_behavior() {
                            CloseBehavior::HideToTray => {
                                api.prevent_close();
                                let _ = window.hide();
                            }
                            CloseBehavior::UnloadUi => {
                                // Allow the window to destroy; ExitRequested keeps tray alive.
                            }
                            CloseBehavior::Quit => {
                                // Allow both window close and process exit.
                            }
                        }
                    }
                }
                _ => {}
            }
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
            set_speaker_connection,
            set_audio_format,
            set_channel_layout,
            set_g6_default_playback,
            play_channel_test,
            set_close_behavior,
            set_sbx_master,
            set_scout_mode,
            set_sbx_effect,
            set_smart_volume_mode,
            set_bass_xover,
            set_eq_enabled,
            set_eq_preamp,
            set_eq_band,
            reset_eq_flat,
            reset_all_to_defaults,
            apply_profile,
            apply_dsp_snapshot,
            auto_preamp,
            save_custom_profile,
            delete_profile,
            rename_profile,
            set_profile_pinned,
            reorder_quick_profiles,
            restore_builtin_profiles,
            get_autoeq_catalog,
            import_autoeq_profile,
            preview_eq_txt,
            import_eq_txt,
            scan_sb_command_imports,
            import_sb_command_items,
            set_balance,
            set_input_level,
            toggle_mic_mute,
            set_voice_switch,
            set_noise_reduction_level,
            set_mic_boost,
            set_decoder_mode,
            set_lighting_enabled,
            set_lighting_color,
            set_lighting_mode,
            set_autoprofiles_enabled,
            upsert_autoprofile_rule,
            delete_autoprofile_rule,
            move_autoprofile_rule,
            set_hotkeys,
            set_autostart,
            set_notifications_enabled,
            open_logs_folder,
            get_diagnostic_report,
            export_logs_bundle,
            refresh_software_dsp_status,
            connect_equalizer_apo,
            disconnect_equalizer_apo,
            open_equalizer_apo_site,
            set_software_dsp_enabled,
            set_software_peq_enabled,
            set_software_peq_preamp,
            set_software_peq_band,
            reset_software_peq_flat,
            auto_software_peq_preamp,
            load_software_peq_from_profile,
            set_crossfeed_mode,
            set_optical_volume_enabled,
            set_optical_volume_level,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build G6 Renovation Tauri application");

    app.run(|app_handle, event| {
        match event {
            RunEvent::ExitRequested { api, code, .. } => {
                // Keep Rust process + tray + HID worker running unless user chose Quit.
                if code.is_none() {
                    if let Some(backend) = app_handle.try_state::<Arc<BackendState>>() {
                        if !backend.is_exiting()
                            && matches!(
                                backend.close_behavior(),
                                CloseBehavior::HideToTray | CloseBehavior::UnloadUi
                            )
                        {
                            api.prevent_exit();
                        }
                    }
                }
            }
            RunEvent::Exit => {
                if let Some(backend) = app_handle.try_state::<Arc<BackendState>>() {
                    backend.flush_window_bounds();
                    // Drop the Win32 event pump cleanly to unhook SetWinEventHook & unregister hotkeys.
                    let _ = backend.system_pump.lock().unwrap().take();
                }
            }
            _ => {}
        }
    });
}
