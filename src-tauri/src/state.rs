//! Application state, per-output volume/mute memory, and `%APPDATA%\G6Renovation\state.json`.

use crate::autoprofiles::AutoProfilesConfig;
use crate::g6_hid::HidSnapshot;
use crate::profiles::SoundProfile;
use crate::protocol::{OutputTarget, SpdifOutMode};
use crate::software_dsp::{SoftwareDspSettings, SoftwareDspStatus};
use crate::win_audio::AudioSnapshot;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputVolumeMemory {
    pub volume: u8,
    pub muted: bool,
}

impl OutputVolumeMemory {
    pub fn clamped(volume: u8, muted: bool) -> Self {
        Self {
            volume: volume.min(100),
            muted,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerConnection {
    #[default]
    LineOut,
    Optical,
}

pub fn is_optical_active(
    output: OutputTarget,
    speaker_connection: SpeakerConnection,
    spdif_mode: SpdifOutMode,
) -> bool {
    output == OutputTarget::Speakers
        && (speaker_connection == SpeakerConnection::Optical || spdif_mode == SpdifOutMode::Direct)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    HideToTray,
    UnloadUi,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedState {
    pub headphones: OutputVolumeMemory,
    pub speakers: OutputVolumeMemory,
    #[serde(default)]
    pub close_behavior: CloseBehavior,
    #[serde(default)]
    pub destroy_on_close: bool,
    #[serde(default)]
    pub window_bounds: Option<WindowBounds>,
    #[serde(default)]
    pub balance: i8,
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    #[serde(default)]
    pub speaker_connection: SpeakerConnection,
    #[serde(default)]
    pub restore_direct_on_headphones: bool,
    #[serde(default)]
    pub software_dsp: SoftwareDspSettings,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            // Safe conservative defaults for hearing protection on first switch
            headphones: OutputVolumeMemory {
                volume: 30,
                muted: false,
            },
            speakers: OutputVolumeMemory {
                volume: 40,
                muted: false,
            },
            close_behavior: CloseBehavior::HideToTray,
            destroy_on_close: false,
            window_bounds: None,
            balance: 0,
            notifications_enabled: true,
            speaker_connection: SpeakerConnection::LineOut,
            restore_direct_on_headphones: false,
            software_dsp: SoftwareDspSettings::default(),
        }
    }
}

pub fn atomic_write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    // Safe fallback when destination exists on Windows: overwrite in place via copy before removing tmp.
    // Never delete the destination file before the replacement bytes are written.
    fs::copy(&tmp, path).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&tmp);
    Ok(())
}

impl PersistedState {
    pub fn get_output_memory(&self, target: OutputTarget) -> OutputVolumeMemory {
        match target {
            OutputTarget::Headphones => self.headphones,
            OutputTarget::Speakers => self.speakers,
        }
    }

    pub fn set_output_memory(&mut self, target: OutputTarget, mem: OutputVolumeMemory) {
        let clamped = OutputVolumeMemory::clamped(mem.volume, mem.muted);
        match target {
            OutputTarget::Headphones => self.headphones = clamped,
            OutputTarget::Speakers => self.speakers = clamped,
        }
    }

    /// Snapshot the live volume/mute of the outgoing target and return the remembered
    /// volume/mute for the incoming target so switching outputs never causes a volume spike.
    pub fn switch_output_memory(
        &mut self,
        from: OutputTarget,
        to: OutputTarget,
        live_volume: u8,
        live_muted: bool,
    ) -> OutputVolumeMemory {
        self.set_output_memory(from, OutputVolumeMemory::clamped(live_volume, live_muted));
        self.get_output_memory(to)
    }

    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(raw_value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return Self::default();
        };
        let (has_close_behavior, has_destroy_on_close) = raw_value
            .as_object()
            .map(|obj| {
                (
                    obj.contains_key("closeBehavior"),
                    obj.contains_key("destroyOnClose"),
                )
            })
            .unwrap_or((false, false));
        let mut parsed: Self = match serde_json::from_value(raw_value) {
            Ok(p) => p,
            Err(_) => return Self::default(),
        };
        if !has_close_behavior && has_destroy_on_close {
            parsed.close_behavior = if parsed.destroy_on_close {
                CloseBehavior::HideToTray
            } else {
                CloseBehavior::Quit
            };
        }
        parsed.destroy_on_close = parsed.close_behavior == CloseBehavior::UnloadUi;
        parsed.headphones.volume = parsed.headphones.volume.min(100);
        parsed.speakers.volume = parsed.speakers.volume.min(100);
        parsed.balance = parsed.balance.clamp(-100, 100);
        parsed.software_dsp = parsed.software_dsp.normalized();
        parsed
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let serialized = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        atomic_write_file(path, &serialized)
    }
}

pub fn default_state_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("G6Renovation").join("state.json")
    } else {
        PathBuf::from("G6Renovation").join("state.json")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppStateSnapshot {
    pub hid: HidSnapshot,
    pub audio: AudioSnapshot,
    pub output_memory: PersistedState,
    pub sb_command_running: bool,
    pub profiles: Vec<SoundProfile>,
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub headphones_profile_id: Option<String>,
    #[serde(default)]
    pub speakers_profile_id: Option<String>,
    #[serde(default)]
    pub headphones_quick_ids: Vec<String>,
    #[serde(default)]
    pub speakers_quick_ids: Vec<String>,
    #[serde(default)]
    pub deleted_builtin_count: usize,
    pub autoprofiles: AutoProfilesConfig,
    pub autostart_enabled: bool,
    pub hotkey_errors: Vec<String>,
    #[serde(default)]
    pub software_dsp_status: SoftwareDspStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_per_output_volume_and_mute_memory_preserves_both_outputs() {
        let mut prefs = PersistedState::default();
        prefs.set_output_memory(
            OutputTarget::Headphones,
            OutputVolumeMemory {
                volume: 28,
                muted: false,
            },
        );
        prefs.set_output_memory(
            OutputTarget::Speakers,
            OutputVolumeMemory {
                volume: 65,
                muted: true,
            },
        );

        // User turns headphones up to 35% and switches to speakers -> gets 65% muted
        let spk = prefs.switch_output_memory(OutputTarget::Headphones, OutputTarget::Speakers, 35, false);
        assert_eq!(spk, OutputVolumeMemory { volume: 65, muted: true });
        assert_eq!(prefs.headphones, OutputVolumeMemory { volume: 35, muted: false });

        // User unmutes speakers at 52% and switches back to headphones -> gets 35% unmuted
        let hp = prefs.switch_output_memory(OutputTarget::Speakers, OutputTarget::Headphones, 52, false);
        assert_eq!(hp, OutputVolumeMemory { volume: 35, muted: false });
        assert_eq!(prefs.speakers, OutputVolumeMemory { volume: 52, muted: false });
    }

    #[test]
    fn test_volume_clamping_and_corrupt_json_fallback() {
        let dir = std::env::temp_dir().join(format!(
            "g6-renovation-state-test-{}",
            std::process::id()
        ));
        let path = dir.join("state.json");
        let _ = fs::create_dir_all(&dir);
        fs::write(&path, "{not-valid-json").unwrap();
        let fallback = PersistedState::load_or_default(&path);
        assert_eq!(fallback, PersistedState::default());

        let mut prefs = PersistedState::default();
        prefs.set_output_memory(
            OutputTarget::Headphones,
            OutputVolumeMemory {
                volume: 150,
                muted: true,
            },
        );
        prefs.close_behavior = CloseBehavior::Quit;
        prefs.destroy_on_close = false;
        prefs.save(&path).unwrap();

        let loaded = PersistedState::load_or_default(&path);
        assert_eq!(loaded.headphones.volume, 100);
        assert!(loaded.headphones.muted);
        assert_eq!(loaded.close_behavior, CloseBehavior::Quit);
        assert!(!loaded.destroy_on_close);

        // Legacy state.json without closeBehavior: destroyOnClose=true -> HideToTray (new default)
        let legacy_json = r#"{"headphones":{"volume":22,"muted":false},"speakers":{"volume":41,"muted":false},"destroyOnClose":true,"balance":0,"notificationsEnabled":true}"#;
        fs::write(&path, legacy_json).unwrap();
        let legacy_loaded = PersistedState::load_or_default(&path);
        assert_eq!(legacy_loaded.close_behavior, CloseBehavior::HideToTray);
        assert!(!legacy_loaded.destroy_on_close);
        assert_eq!(legacy_loaded.window_bounds, None);
        assert_eq!(legacy_loaded.speaker_connection, SpeakerConnection::LineOut);
        assert_eq!(legacy_loaded.speakers.volume, 41);
        assert!(!legacy_loaded.software_dsp.enabled);
        assert_eq!(legacy_loaded.software_dsp.peq.bands.len(), 10);
        assert_eq!(legacy_loaded.software_dsp.peq.preamp, 0.0);
        assert!(!legacy_loaded.software_dsp.peq_enabled);

        // Legacy state.json without closeBehavior: destroyOnClose=false -> Quit
        let legacy_quit_json = r#"{"headphones":{"volume":22,"muted":false},"speakers":{"volume":41,"muted":false},"destroyOnClose":false,"balance":0,"notificationsEnabled":true}"#;
        fs::write(&path, legacy_quit_json).unwrap();
        let legacy_quit = PersistedState::load_or_default(&path);
        assert_eq!(legacy_quit.close_behavior, CloseBehavior::Quit);
        assert!(!legacy_quit.destroy_on_close);

        // Legacy state.json without closeBehavior AND without destroyOnClose -> HideToTray default
        let legacy_missing_both = r#"{"headphones":{"volume":22,"muted":false},"speakers":{"volume":41,"muted":false},"balance":0,"notificationsEnabled":true}"#;
        fs::write(&path, legacy_missing_both).unwrap();
        let legacy_both = PersistedState::load_or_default(&path);
        assert_eq!(legacy_both.close_behavior, CloseBehavior::HideToTray);
        assert!(!legacy_both.destroy_on_close);

        // Round-trip save/load of Optical, all CloseBehavior variants, and WindowBounds
        let mut opt_prefs = legacy_loaded;
        opt_prefs.speaker_connection = SpeakerConnection::Optical;
        opt_prefs.window_bounds = Some(WindowBounds {
            x: 160,
            y: 120,
            width: 1180,
            height: 760,
            maximized: true,
        });
        for behavior in [
            CloseBehavior::HideToTray,
            CloseBehavior::UnloadUi,
            CloseBehavior::Quit,
        ] {
            opt_prefs.close_behavior = behavior;
            opt_prefs.destroy_on_close = behavior == CloseBehavior::UnloadUi;
            opt_prefs.save(&path).unwrap();
            let round = PersistedState::load_or_default(&path);
            assert_eq!(round.close_behavior, behavior);
            assert_eq!(round.destroy_on_close, behavior == CloseBehavior::UnloadUi);
            assert_eq!(round.window_bounds, opt_prefs.window_bounds);
            assert_eq!(round.speaker_connection, SpeakerConnection::Optical);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_is_optical_active_truth_table() {
        assert!(!is_optical_active(
            OutputTarget::Headphones,
            SpeakerConnection::LineOut,
            SpdifOutMode::Off
        ));
        assert!(!is_optical_active(
            OutputTarget::Headphones,
            SpeakerConnection::Optical,
            SpdifOutMode::Off
        ));
        assert!(!is_optical_active(
            OutputTarget::Headphones,
            SpeakerConnection::Optical,
            SpdifOutMode::Direct
        ));
        assert!(!is_optical_active(
            OutputTarget::Speakers,
            SpeakerConnection::LineOut,
            SpdifOutMode::Off
        ));
        assert!(is_optical_active(
            OutputTarget::Speakers,
            SpeakerConnection::LineOut,
            SpdifOutMode::Direct
        ));
        assert!(is_optical_active(
            OutputTarget::Speakers,
            SpeakerConnection::Optical,
            SpdifOutMode::Off
        ));
        assert!(is_optical_active(
            OutputTarget::Speakers,
            SpeakerConnection::Optical,
            SpdifOutMode::Direct
        ));
    }
}
