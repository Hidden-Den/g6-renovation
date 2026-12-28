//! Auto-profile rules store (`%APPDATA%\G6Renovation\autoprofiles.json`) and pure state machine.

use crate::protocol::{DspSnapshot, OutputTarget};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AutoMatchMode {
    #[default]
    ForegroundWindow,
    RunningProcess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoProfileRule {
    pub id: String,
    pub name: String,
    pub exe_name: String,
    pub enabled: bool,
    #[serde(default)]
    pub match_mode: AutoMatchMode,
    pub profile_id: Option<String>,
    pub output: Option<OutputTarget>,
    pub direct_mode: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBindings {
    pub toggle_output: String,
    pub toggle_direct: String,
    pub toggle_mic_mute: String,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        Self {
            toggle_output: "Ctrl+Alt+O".to_string(),
            toggle_direct: "Ctrl+Alt+D".to_string(),
            toggle_mic_mute: "Ctrl+Alt+M".to_string(),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoProfilesConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub rules: Vec<AutoProfileRule>,
    #[serde(default)]
    pub hotkeys: HotkeyBindings,
}

impl Default for AutoProfilesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rules: Vec::new(),
            hotkeys: HotkeyBindings::default(),
        }
    }
}

/// Normalize user input (full Windows path or bare exe name) to lowercase filename ending in `.exe`.
pub fn normalize_exe_name(input: &str) -> Result<String, String> {
    let trimmed = input.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Executable name cannot be empty".to_string());
    }
    let filename = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if filename.is_empty() {
        return Err("Executable name cannot be empty".to_string());
    }
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".exe") {
        Ok(lower)
    } else {
        Ok(format!("{lower}.exe"))
    }
}

impl AutoProfilesConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(mut parsed) = serde_json::from_str::<Self>(raw.trim_start_matches('\u{feff}')) else {
            return Self::default();
        };
        for rule in &mut parsed.rules {
            if let Ok(norm) = normalize_exe_name(&rule.exe_name) {
                rule.exe_name = norm;
            }
        }
        parsed
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let serialized = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::state::atomic_write_file(path, &serialized)
    }

    pub fn upsert_rule(&mut self, mut rule: AutoProfileRule) -> Result<AutoProfileRule, String> {
        rule.exe_name = normalize_exe_name(&rule.exe_name)?;
        if rule.name.trim().is_empty() {
            rule.name = rule
                .exe_name
                .trim_end_matches(".exe")
                .to_string();
        } else {
            rule.name = rule.name.trim().to_string();
        }
        if rule.profile_id.is_none() && rule.output.is_none() && rule.direct_mode.is_none() {
            return Err("Rule must override at least profile, output, or Direct Mode".to_string());
        }
        if rule.id.trim().is_empty() {
            let mut n = self.rules.len() + 1;
            let stem = rule.exe_name.trim_end_matches(".exe");
            let mut candidate = format!("rule-{stem}-{n}");
            while self.rules.iter().any(|r| r.id == candidate) {
                n += 1;
                candidate = format!("rule-{stem}-{n}");
            }
            rule.id = candidate;
        }
        if let Some(existing) = self.rules.iter_mut().find(|r| r.id == rule.id) {
            *existing = rule.clone();
        } else {
            self.rules.push(rule.clone());
        }
        Ok(rule)
    }

    pub fn delete_rule(&mut self, id: &str) -> Result<(), String> {
        let Some(pos) = self.rules.iter().position(|r| r.id == id) else {
            return Err("Rule not found".to_string());
        };
        self.rules.remove(pos);
        Ok(())
    }

    pub fn move_rule(&mut self, id: &str, delta: isize) -> Result<(), String> {
        let Some(pos) = self.rules.iter().position(|r| r.id == id) else {
            return Err("Rule not found".to_string());
        };
        let target = (pos as isize + delta).clamp(0, (self.rules.len() as isize) - 1) as usize;
        if target != pos {
            let item = self.rules.remove(pos);
            self.rules.insert(target, item);
        }
        Ok(())
    }
}

pub fn default_autoprofiles_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata)
            .join("G6Renovation")
            .join("autoprofiles.json")
    } else {
        PathBuf::from("G6Renovation").join("autoprofiles.json")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedAudioState {
    pub profile_id: Option<String>,
    pub output: OutputTarget,
    pub direct_mode: bool,
    pub sbx_active: bool,
    pub scout_active: bool,
    pub dsp: DspSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForegroundUpdate<'a> {
    /// Background poller tick: keep the previously observed foreground window exe.
    Unchanged,
    /// Actual `EVENT_SYSTEM_FOREGROUND` notification (`None` means elevated/unreadable window).
    Changed(Option<&'a str>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum AutoProfileAction {
    None,
    ApplyRule {
        rule: AutoProfileRule,
        baseline: SavedAudioState,
    },
    Restore {
        state: SavedAudioState,
        previous_rule_id: String,
    },
}

#[derive(Debug, Default)]
pub struct AutoProfileEngine {
    pub active_rule_id: Option<String>,
    pub saved_state: Option<SavedAudioState>,
    /// Holds the user's manual switch until the active rule exits or loses & regains focus.
    pub manual_override_rule_id: Option<String>,
    /// Suppresses infinite 3s retries for a rule that failed to apply until match changes.
    pub failed_rule_id: Option<String>,
    last_foreground_exe: Option<String>,
}

impl AutoProfileEngine {
    /// Record that the user manually changed profile, output, or Direct Mode.
    /// Clears `saved_state` so exiting the matched app never reverts the manual choice.
    pub fn notify_manual_override(&mut self) {
        if self.active_rule_id.is_some() {
            self.manual_override_rule_id = self.active_rule_id.clone();
            self.saved_state = None;
        }
    }

    pub fn mark_rule_failed(&mut self, rule_id: &str) {
        self.failed_rule_id = Some(rule_id.to_string());
    }

    pub fn clear_state(&mut self) {
        self.active_rule_id = None;
        self.saved_state = None;
        self.manual_override_rule_id = None;
        self.failed_rule_id = None;
    }

    pub fn snapshot_transition(&self) -> (Option<String>, Option<SavedAudioState>, Option<String>) {
        (
            self.active_rule_id.clone(),
            self.saved_state.clone(),
            self.manual_override_rule_id.clone(),
        )
    }

    pub fn rollback_transition(
        &mut self,
        prev: (Option<String>, Option<SavedAudioState>, Option<String>),
    ) {
        self.active_rule_id = prev.0;
        self.saved_state = prev.1;
        self.manual_override_rule_id = prev.2;
    }

    /// Evaluate priority-ordered rules against current foreground exe and running processes.
    pub fn evaluate(
        &mut self,
        config: &AutoProfilesConfig,
        foreground: ForegroundUpdate<'_>,
        running_exes: &HashSet<String>,
        current_state: SavedAudioState,
    ) -> AutoProfileAction {
        match foreground {
            ForegroundUpdate::Changed(exe) => {
                self.last_foreground_exe = exe.map(|s| s.to_ascii_lowercase());
            }
            ForegroundUpdate::Unchanged => {}
        }
        let effective_fg = self.last_foreground_exe.as_deref();

        if !config.enabled {
            if let (Some(prev_id), Some(saved)) =
                (self.active_rule_id.take(), self.saved_state.take())
            {
                self.manual_override_rule_id = None;
                return AutoProfileAction::Restore {
                    state: saved,
                    previous_rule_id: prev_id,
                };
            }
            return AutoProfileAction::None;
        }

        let matched = config.rules.iter().find(|r| {
            if !r.enabled
                || (r.profile_id.is_none() && r.output.is_none() && r.direct_mode.is_none())
            {
                return false;
            }
            match r.match_mode {
                AutoMatchMode::ForegroundWindow => {
                    effective_fg.is_some_and(|fg| fg == r.exe_name)
                }
                AutoMatchMode::RunningProcess => running_exes.contains(&r.exe_name),
            }
        });

        match matched {
            Some(rule) => {
                if self.active_rule_id.as_deref() == Some(rule.id.as_str()) {
                    return AutoProfileAction::None;
                }
                if self.manual_override_rule_id.as_deref() == Some(rule.id.as_str()) {
                    return AutoProfileAction::None;
                }
                if self.failed_rule_id.as_deref() == Some(rule.id.as_str()) {
                    return AutoProfileAction::None;
                }
                self.failed_rule_id = None;
                if self.saved_state.is_none() {
                    self.saved_state = Some(current_state);
                }
                let baseline = self.saved_state.clone().unwrap();
                self.active_rule_id = Some(rule.id.clone());
                self.manual_override_rule_id = None;
                AutoProfileAction::ApplyRule {
                    rule: rule.clone(),
                    baseline,
                }
            }
            None => {
                self.manual_override_rule_id = None;
                self.failed_rule_id = None;
                if let (Some(prev_id), Some(saved)) =
                    (self.active_rule_id.take(), self.saved_state.take())
                {
                    AutoProfileAction::Restore {
                        state: saved,
                        previous_rule_id: prev_id,
                    }
                } else {
                    self.active_rule_id = None;
                    AutoProfileAction::None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rule(
        id: &str,
        exe: &str,
        mode: AutoMatchMode,
        profile: Option<&str>,
        output: Option<OutputTarget>,
        direct: Option<bool>,
    ) -> AutoProfileRule {
        AutoProfileRule {
            id: id.into(),
            name: id.into(),
            exe_name: exe.into(),
            enabled: true,
            match_mode: mode,
            profile_id: profile.map(str::to_string),
            output,
            direct_mode: direct,
        }
    }

    #[test]
    fn test_normalize_exe_name_strips_paths_and_quotes() {
        assert_eq!(normalize_exe_name("CS2").unwrap(), "cs2.exe");
        assert_eq!(
            normalize_exe_name(r#""C:\Program Files\VideoLAN\VLC\vlc.exe""#).unwrap(),
            "vlc.exe"
        );
        assert!(normalize_exe_name("   ").is_err());
    }

    #[test]
    fn test_autoprofile_priority_restore_and_manual_override_retention() {
        let mut engine = AutoProfileEngine::default();
        let config = AutoProfilesConfig {
            enabled: true,
            rules: vec![
                make_rule("r1", "cs2.exe", AutoMatchMode::ForegroundWindow, Some("gaming"), Some(OutputTarget::Headphones), None),
                make_rule("r2", "vlc.exe", AutoMatchMode::RunningProcess, Some("movie"), Some(OutputTarget::Speakers), None),
            ],
            hotkeys: HotkeyBindings::default(),
        };
        let baseline = SavedAudioState {
            profile_id: Some("music".into()),
            output: OutputTarget::Speakers,
            direct_mode: true,
            sbx_active: true,
            scout_active: false,
            dsp: DspSnapshot::default(),
        };
        let mut running = HashSet::new();
        running.insert("vlc.exe".to_string());

        // Priority: r1 (cs2 foreground) wins over r2 (vlc running)
        let a1 = engine.evaluate(
            &config,
            ForegroundUpdate::Changed(Some("cs2.exe")),
            &running,
            baseline.clone(),
        );
        assert!(matches!(a1, AutoProfileAction::ApplyRule { ref rule, .. } if rule.id == "r1"));
        assert_eq!(engine.saved_state, Some(baseline.clone()));

        // User manually overrides while cs2 is active -> holds until cs2 leaves
        engine.notify_manual_override();
        let a_hold = engine.evaluate(
            &config,
            ForegroundUpdate::Changed(Some("cs2.exe")),
            &running,
            baseline.clone(),
        );
        assert_eq!(a_hold, AutoProfileAction::None);

        // User switches away from cs2 -> falls through to r2 while keeping ORIGINAL baseline
        let a2 = engine.evaluate(
            &config,
            ForegroundUpdate::Changed(Some("chrome.exe")),
            &running,
            baseline.clone(),
        );
        assert!(matches!(a2, AutoProfileAction::ApplyRule { ref rule, .. } if rule.id == "r2"));
        assert_eq!(engine.saved_state, Some(baseline.clone()));

        // vlc closes -> restores original baseline
        running.clear();
        let a3 = engine.evaluate(
            &config,
            ForegroundUpdate::Changed(Some("chrome.exe")),
            &running,
            baseline.clone(),
        );
        assert_eq!(
            a3,
            AutoProfileAction::Restore {
                state: baseline.clone(),
                previous_rule_id: "r2".into(),
            }
        );

        // Re-focusing cs2 triggers r1 again cleanly after exit
        let a4 = engine.evaluate(
            &config,
            ForegroundUpdate::Changed(Some("cs2.exe")),
            &running,
            baseline.clone(),
        );
        assert!(matches!(a4, AutoProfileAction::ApplyRule { ref rule, .. } if rule.id == "r1"));

        // Manual override while r1 is active keeps user choice even after app exits
        engine.notify_manual_override();
        let a_exit_after_override =
            engine.evaluate(&config, ForegroundUpdate::Changed(None), &running, baseline.clone());
        assert_eq!(a_exit_after_override, AutoProfileAction::None);

        // Elevated/unreadable window (Changed(None)) restores when NOT manually overridden
        let a4b = engine.evaluate(
            &config,
            ForegroundUpdate::Changed(Some("cs2.exe")),
            &running,
            baseline.clone(),
        );
        assert!(matches!(a4b, AutoProfileAction::ApplyRule { ref rule, .. } if rule.id == "r1"));
        let a5 = engine.evaluate(&config, ForegroundUpdate::Changed(None), &running, baseline.clone());
        assert_eq!(
            a5,
            AutoProfileAction::Restore {
                state: baseline,
                previous_rule_id: "r1".into(),
            }
        );
    }

    #[test]
    fn test_autoprofiles_config_persistence_and_corrupt_fallback() {
        let dir = std::env::temp_dir().join(format!("g6-auto-test-{}", std::process::id()));
        let path = dir.join("autoprofiles.json");
        let _ = fs::create_dir_all(&dir);
        fs::write(&path, "{broken").unwrap();
        let mut cfg = AutoProfilesConfig::load_or_default(&path);
        assert!(cfg.enabled);
        assert!(cfg.rules.is_empty());

        let r1 = cfg
            .upsert_rule(make_rule("", "C:\\Games\\CS2.exe", AutoMatchMode::ForegroundWindow, Some("gaming"), None, None))
            .unwrap();
        assert_eq!(r1.exe_name, "cs2.exe");
        let r2 = cfg
            .upsert_rule(make_rule("", "vlc.exe", AutoMatchMode::RunningProcess, Some("movie"), None, None))
            .unwrap();
        cfg.move_rule(&r2.id, -1).unwrap();
        assert_eq!(cfg.rules[0].id, r2.id);

        cfg.save(&path).unwrap();
        let loaded = AutoProfilesConfig::load_or_default(&path);
        assert_eq!(loaded.rules.len(), 2);
        assert_eq!(loaded.rules[0].exe_name, "vlc.exe");
        let _ = fs::remove_dir_all(&dir);
    }
}
