//! Sound profiles storage (`%APPDATA%\G6Renovation\profiles.json`) and strictly read-only
//! Sound Blaster Command JSON importer (`%LOCALAPPDATA%\Creative\...\Product\G6\`).

use crate::autoeq::{AutoEqEntry, ParametricEqPreset, TxtEqImportPreview};
use crate::protocol::{
    clamp_bass_xover, clamp_eq_gain_db, level_from_wire, EqState, OutputTarget, SbxState,
    SmartVolumeMode, EQ_BAND_COUNT, EQ_BAND_FREQUENCIES,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const IMPORT_COLLISION_SUFFIX: &str = "· Импорт";
pub const MAX_SB_IMPORT_FILE_BYTES: u64 = 1024 * 1024; // 1 MiB safety cap for read-only scan

pub const DEFAULT_HEADPHONES_QUICK_IDS: &[&str] =
    &["music", "gaming", "movie", "monitor-flat"];
pub const DEFAULT_SPEAKERS_QUICK_IDS: &[&str] =
    &["music", "movie", "gaming", "night-mode"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProfileCategory {
    Gear,
    Genres,
    GamingCinema,
    #[default]
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspOutputSnapshot {
    pub sbx_master: bool,
    pub scout_mode: bool,
    pub sbx: SbxState,
    pub eq: EqState,
}

impl DspOutputSnapshot {
    pub fn normalized(mut self) -> Self {
        self.sbx = self.sbx.normalized();
        self.eq = self.eq.normalized();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub custom_name: bool,
    pub builtin: bool,
    #[serde(default)]
    pub category: ProfileCategory,
    pub sbx_master: bool,
    pub scout_mode: bool,
    pub sbx: SbxState,
    pub eq: EqState,
    #[serde(default)]
    pub parametric_eq: Option<ParametricEqPreset>,
    #[serde(default)]
    pub recommended_output: Option<OutputTarget>,
    #[serde(default)]
    pub source: Option<String>,
}

impl SoundProfile {
    pub fn normalized(mut self) -> Self {
        self.sbx = self.sbx.normalized();
        self.eq = self.eq.normalized();
        self.parametric_eq = self.parametric_eq.map(|p| p.normalized());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStore {
    pub profiles: Vec<SoundProfile>,
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub pending_direct_apply: bool,
    #[serde(default)]
    pub headphones_profile_id: Option<String>,
    #[serde(default)]
    pub speakers_profile_id: Option<String>,
    #[serde(default)]
    pub headphones_dsp_snapshot: Option<DspOutputSnapshot>,
    #[serde(default)]
    pub speakers_dsp_snapshot: Option<DspOutputSnapshot>,
    #[serde(default)]
    pub deleted_builtin_ids: Vec<String>,
    #[serde(default)]
    pub headphones_quick_ids: Option<Vec<String>>,
    #[serde(default)]
    pub speakers_quick_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SbImportKind {
    SbxProfile,
    EqPreset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SbImportCandidate {
    pub id: String,
    pub kind: SbImportKind,
    pub name: String,
    pub is_custom: bool,
    pub source_path: String,
    pub sbx_master: Option<bool>,
    pub scout_mode: Option<bool>,
    pub sbx: Option<SbxState>,
    pub eq: Option<EqState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SbImportScanResult {
    pub source_dir: Option<String>,
    pub items: Vec<SbImportCandidate>,
    pub skipped_files: usize,
}

fn sbx_preset(
    surr: Option<u8>,
    cryst: Option<u8>,
    bass: Option<(u8, u16)>,
    svm: Option<(u8, SmartVolumeMode)>,
    dlg: Option<u8>,
) -> SbxState {
    SbxState {
        surround_enabled: surr.is_some(),
        surround_level: surr.unwrap_or(20),
        crystalizer_enabled: cryst.is_some(),
        crystalizer_level: cryst.unwrap_or(30),
        bass_enabled: bass.is_some(),
        bass_level: bass.map(|b| b.0).unwrap_or(20),
        bass_xover: bass.map(|b| b.1).unwrap_or(80),
        smart_volume_enabled: svm.is_some(),
        smart_volume_level: svm.as_ref().map(|s| s.0).unwrap_or(0),
        smart_volume_mode: svm.as_ref().map(|s| s.1).unwrap_or(SmartVolumeMode::Normal),
        dialog_plus_enabled: dlg.is_some(),
        dialog_plus_level: dlg.unwrap_or(0),
    }
}

fn eq_preset(preamp: f32, bands: [f32; EQ_BAND_COUNT]) -> EqState {
    EqState {
        enabled: true,
        preamp,
        bands,
    }
}

pub fn default_builtin_profiles() -> Vec<SoundProfile> {
    vec![
        // --- Gear (7) ---
        SoundProfile {
            id: "speakers-21-balanced".to_string(),
            name: "Колонки 2.1 · Чистый баланс".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(None, Some(20), None, None, Some(15)),
            eq: eq_preset(-2.0, [-1.5, -2.5, -3.0, -0.5, 0.0, 0.5, 1.0, 1.0, 1.5, 2.0]),
            parametric_eq: None,
            recommended_output: Some(OutputTarget::Speakers),
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "speakers-21-cinema".to_string(),
            name: "Колонки 2.1 · Кино и бас".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(Some(35), Some(30), Some((20, 70)), Some((25, SmartVolumeMode::Normal)), Some(55)),
            eq: eq_preset(-2.5, [2.5, 1.0, -2.5, -0.5, 0.0, 0.5, 1.5, 1.5, 1.0, 0.5]),
            parametric_eq: None,
            recommended_output: Some(OutputTarget::Speakers),
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "speakers-21-night".to_string(),
            name: "Колонки 2.1 · Ночной".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(None, Some(15), None, Some((55, SmartVolumeMode::Night)), Some(65)),
            eq: eq_preset(-2.0, [-5.0, -4.5, -3.0, -0.5, 0.5, 1.5, 2.0, 1.5, 0.0, -1.0]),
            parametric_eq: None,
            recommended_output: Some(OutputTarget::Speakers),
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "open-back".to_string(),
            name: "Открытые наушники".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: eq_preset(-3.5, [3.5, 3.0, 1.0, 0.0, 0.0, 0.0, 0.5, -1.0, 0.5, 1.5]),
            parametric_eq: None,
            recommended_output: Some(OutputTarget::Headphones),
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "closed-back".to_string(),
            name: "Закрытые наушники".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: eq_preset(-2.0, [0.5, -0.5, -2.5, -1.5, 0.0, 1.0, 2.0, 1.5, 0.0, 1.0]),
            parametric_eq: None,
            recommended_output: Some(OutputTarget::Headphones),
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "iem".to_string(),
            name: "IEM".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: eq_preset(-1.5, [1.5, 1.0, -1.0, -0.5, 0.0, 0.5, 1.0, -1.0, 0.5, 1.0]),
            parametric_eq: None,
            recommended_output: Some(OutputTarget::Headphones),
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "monitor-flat".to_string(),
            name: "Монитор · Flat".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Gear,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: eq_preset(0.0, [0.0; EQ_BAND_COUNT]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        // --- Genres (6) ---
        SoundProfile {
            id: "music".to_string(),
            name: "Музыка".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Genres,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(None, Some(30), None, None, None),
            eq: eq_preset(-1.5, [1.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0, 0.5]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "vocal-acoustic".to_string(),
            name: "Вокал и акустика".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Genres,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: eq_preset(-2.5, [-1.0, -0.5, 0.0, 0.5, 1.5, 2.5, 2.0, 1.0, 1.5, 1.0]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "electronic".to_string(),
            name: "Электроника".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Genres,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(Some(15), Some(35), Some((25, 80)), None, None),
            eq: eq_preset(-4.0, [4.0, 3.5, 1.5, -1.0, -0.5, 0.0, 1.0, 2.0, 3.0, 2.5]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "hiphop-bass".to_string(),
            name: "Хип-хоп и бас".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Genres,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(None, Some(25), Some((30, 85)), None, Some(20)),
            eq: eq_preset(-5.0, [5.0, 4.5, 2.0, -1.0, -1.0, 0.0, 1.0, 1.5, 1.5, 1.0]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "rock-metal".to_string(),
            name: "Рок и метал".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Genres,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(None, Some(30), Some((15, 80)), None, None),
            eq: eq_preset(-3.0, [2.5, 2.0, 0.5, -1.5, -1.0, 0.5, 2.5, 3.0, 2.0, 1.5]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "jazz-classical".to_string(),
            name: "Джаз и классика".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::Genres,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: eq_preset(-2.0, [1.5, 1.0, 0.5, 0.0, 0.0, 0.5, 1.0, 1.0, 1.5, 2.0]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        // --- Gaming & Cinema (3) ---
        SoundProfile {
            id: "gaming".to_string(),
            name: "Игры · FPS шаги".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::GamingCinema,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(Some(34), Some(50), Some((20, 80)), Some((15, SmartVolumeMode::Normal)), Some(40)),
            eq: eq_preset(-3.0, [1.0, 0.5, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 2.0, 1.0]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "movie".to_string(),
            name: "Кино · IMAX".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::GamingCinema,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(Some(65), Some(50), Some((35, 80)), Some((40, SmartVolumeMode::Night)), Some(70)),
            eq: eq_preset(-1.5, [1.5, 1.0, 0.5, 0.0, 0.0, 0.5, 1.5, 1.0, 0.5, 0.0]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
        SoundProfile {
            id: "night-mode".to_string(),
            name: "Ночной режим".to_string(),
            custom_name: false,
            builtin: true,
            category: ProfileCategory::GamingCinema,
            sbx_master: true,
            scout_mode: false,
            sbx: sbx_preset(None, Some(15), None, Some((60, SmartVolumeMode::Night)), Some(65)),
            eq: eq_preset(-2.0, [-4.0, -3.5, -2.0, 0.0, 0.5, 1.5, 2.0, 1.0, -0.5, -1.5]),
            parametric_eq: None,
            recommended_output: None,
            source: Some("curated".to_string()),
        },
    ]
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            profiles: default_builtin_profiles(),
            active_profile_id: None,
            pending_direct_apply: false,
            headphones_profile_id: Some("music".to_string()),
            speakers_profile_id: Some("music".to_string()),
            headphones_dsp_snapshot: None,
            speakers_dsp_snapshot: None,
            deleted_builtin_ids: Vec::new(),
            headphones_quick_ids: Some(
                DEFAULT_HEADPHONES_QUICK_IDS
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
            ),
            speakers_quick_ids: Some(
                DEFAULT_SPEAKERS_QUICK_IDS
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
            ),
        }
    }
}

fn slugify_id(prefix: &str, name: &str, existing: &[SoundProfile]) -> String {
    let base: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let stem = if base.is_empty() { "profile".to_string() } else { base };
    let mut candidate = format!("{prefix}-{stem}");
    let mut n = 2usize;
    while existing.iter().any(|p| p.id == candidate) {
        candidate = format!("{prefix}-{stem}-{n}");
        n += 1;
    }
    candidate
}

impl ProfileStore {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(mut parsed) = serde_json::from_str::<Self>(raw.trim_start_matches('\u{feff}')) else {
            return Self::default();
        };
        let builtins = default_builtin_profiles();
        let builtin_ids: HashSet<String> = builtins.iter().map(|b| b.id.clone()).collect();
        let mut deleted_set: HashSet<String> = HashSet::new();
        parsed.deleted_builtin_ids.retain(|id| {
            builtin_ids.contains(id) && deleted_set.insert(id.clone())
        });
        parsed.profiles = parsed
            .profiles
            .into_iter()
            .filter(|p| {
                if !p.builtin {
                    true
                } else {
                    builtin_ids.contains(&p.id) && !deleted_set.contains(&p.id)
                }
            })
            .map(SoundProfile::normalized)
            .collect();
        for builtin in builtins {
            if deleted_set.contains(&builtin.id) {
                continue;
            }
            if let Some(existing) = parsed.profiles.iter_mut().find(|p| p.id == builtin.id) {
                if existing.builtin {
                    if existing.custom_name {
                        let custom_label = existing.name.clone();
                        *existing = builtin;
                        existing.name = custom_label;
                        existing.custom_name = true;
                    } else {
                        *existing = builtin;
                    }
                }
            } else {
                parsed.profiles.push(builtin);
            }
        }
        let exists = |id: &str| parsed.profiles.iter().any(|p| p.id == id);
        let reconcile_quick = |raw: Option<Vec<String>>,
                               defaults: &[&str],
                               target_out: OutputTarget|
         -> Vec<String> {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            if let Some(ids) = raw {
                for id in ids {
                    if exists(&id) && seen.insert(id.clone()) {
                        out.push(id);
                    }
                }
            } else {
                for &id in defaults {
                    if exists(id) && seen.insert(id.to_string()) {
                        out.push(id.to_string());
                    }
                }
                for p in &parsed.profiles {
                    if !p.builtin
                        && (p.recommended_output.is_none()
                            || p.recommended_output == Some(target_out))
                        && seen.insert(p.id.clone())
                    {
                        out.push(p.id.clone());
                    }
                }
            }
            out
        };
        parsed.headphones_quick_ids = Some(reconcile_quick(
            parsed.headphones_quick_ids.take(),
            DEFAULT_HEADPHONES_QUICK_IDS,
            OutputTarget::Headphones,
        ));
        parsed.speakers_quick_ids = Some(reconcile_quick(
            parsed.speakers_quick_ids.take(),
            DEFAULT_SPEAKERS_QUICK_IDS,
            OutputTarget::Speakers,
        ));
        if parsed.active_profile_id.as_deref().is_some_and(|id| !exists(id)) {
            parsed.active_profile_id = None;
        }
        if parsed.headphones_profile_id.as_deref().is_some_and(|id| !exists(id)) {
            parsed.headphones_profile_id = None;
        }
        if parsed.speakers_profile_id.as_deref().is_some_and(|id| !exists(id)) {
            parsed.speakers_profile_id = None;
        }
        if parsed.headphones_profile_id.is_none() && parsed.speakers_profile_id.is_none() {
            parsed.headphones_profile_id = parsed.active_profile_id.clone();
        }
        parsed.headphones_dsp_snapshot = parsed
            .headphones_dsp_snapshot
            .map(DspOutputSnapshot::normalized);
        parsed.speakers_dsp_snapshot = parsed
            .speakers_dsp_snapshot
            .map(DspOutputSnapshot::normalized);
        let has_pending_source = parsed.active_profile_id.is_some()
            || parsed.headphones_dsp_snapshot.is_some()
            || parsed.speakers_dsp_snapshot.is_some();
        if !has_pending_source {
            parsed.pending_direct_apply = false;
        }
        parsed
    }

    pub fn active_profile_for(&self, output: OutputTarget) -> Option<&str> {
        match output {
            OutputTarget::Headphones => self.headphones_profile_id.as_deref(),
            OutputTarget::Speakers => self.speakers_profile_id.as_deref(),
        }
    }

    pub fn set_active_profile_for(&mut self, output: OutputTarget, id: Option<String>) {
        match output {
            OutputTarget::Headphones => self.headphones_profile_id = id,
            OutputTarget::Speakers => self.speakers_profile_id = id,
        }
    }

    pub fn dsp_snapshot_for(&self, output: OutputTarget) -> Option<&DspOutputSnapshot> {
        match output {
            OutputTarget::Headphones => self.headphones_dsp_snapshot.as_ref(),
            OutputTarget::Speakers => self.speakers_dsp_snapshot.as_ref(),
        }
    }

    pub fn set_dsp_snapshot_for(&mut self, output: OutputTarget, snap: DspOutputSnapshot) {
        let norm = snap.normalized();
        match output {
            OutputTarget::Headphones => self.headphones_dsp_snapshot = Some(norm),
            OutputTarget::Speakers => self.speakers_dsp_snapshot = Some(norm),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let serialized = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::state::atomic_write_file(path, &serialized)
    }

    /// Clear per-output active profiles and manual DSP snapshots without touching saved profiles.
    pub fn reset_active_selections(&mut self) {
        self.active_profile_id = None;
        self.pending_direct_apply = false;
        self.headphones_profile_id = None;
        self.speakers_profile_id = None;
        self.headphones_dsp_snapshot = None;
        self.speakers_dsp_snapshot = None;
    }

    pub fn find(&self, id: &str) -> Option<&SoundProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn quick_ids_for(&self, output: OutputTarget) -> Vec<String> {
        let raw = match output {
            OutputTarget::Headphones => self.headphones_quick_ids.as_deref(),
            OutputTarget::Speakers => self.speakers_quick_ids.as_deref(),
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        if let Some(ids) = raw {
            for id in ids {
                if self.find(id).is_some() && seen.insert(id.clone()) {
                    out.push(id.clone());
                }
            }
            return out;
        }
        let defaults = match output {
            OutputTarget::Headphones => DEFAULT_HEADPHONES_QUICK_IDS,
            OutputTarget::Speakers => DEFAULT_SPEAKERS_QUICK_IDS,
        };
        for &id in defaults {
            if self.find(id).is_some() && seen.insert(id.to_string()) {
                out.push(id.to_string());
            }
        }
        out
    }

    pub fn pin_profile(&mut self, output: OutputTarget, id: &str, pinned: bool) -> Result<(), String> {
        if self.find(id).is_none() {
            return Err("Profile not found".to_string());
        }
        let mut list = self.quick_ids_for(output);
        if pinned {
            if !list.iter().any(|existing| existing == id) {
                list.push(id.to_string());
            }
        } else {
            list.retain(|existing| existing != id);
        }
        match output {
            OutputTarget::Headphones => self.headphones_quick_ids = Some(list),
            OutputTarget::Speakers => self.speakers_quick_ids = Some(list),
        }
        Ok(())
    }

    pub fn reorder_quick_profiles(
        &mut self,
        output: OutputTarget,
        ordered_ids: &[String],
    ) -> Result<(), String> {
        let mut seen = HashSet::new();
        let mut next = Vec::with_capacity(ordered_ids.len());
        for id in ordered_ids {
            if self.find(id).is_none() {
                return Err("Profile not found".to_string());
            }
            if seen.insert(id.clone()) {
                next.push(id.clone());
            }
        }
        match output {
            OutputTarget::Headphones => self.headphones_quick_ids = Some(next),
            OutputTarget::Speakers => self.speakers_quick_ids = Some(next),
        }
        Ok(())
    }

    pub fn rename_profile(&mut self, id: &str, new_name: &str) -> Result<SoundProfile, String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".to_string());
        }
        if trimmed.chars().count() > 64 {
            return Err("Profile name is too long".to_string());
        }
        let lower = trimmed.to_lowercase();
        if self
            .profiles
            .iter()
            .any(|p| p.id != id && p.name.trim().to_lowercase() == lower)
        {
            return Err("A profile with this name already exists".to_string());
        }
        let Some(prof) = self.profiles.iter_mut().find(|p| p.id == id) else {
            return Err("Profile not found".to_string());
        };
        prof.name = trimmed.to_string();
        prof.custom_name = true;
        Ok(prof.clone())
    }

    pub fn restore_builtin_profiles(&mut self) {
        self.deleted_builtin_ids.clear();
        for builtin in default_builtin_profiles() {
            if !self.profiles.iter().any(|p| p.id == builtin.id) {
                self.profiles.push(builtin);
            }
        }
    }

    pub fn save_custom(
        &mut self,
        name: &str,
        sbx_master: bool,
        scout_mode: bool,
        sbx: SbxState,
        eq: EqState,
    ) -> Result<SoundProfile, String> {
        self.save_custom_with_peq(name, sbx_master, scout_mode, sbx, eq, None)
    }

    pub fn save_custom_with_peq(
        &mut self,
        name: &str,
        sbx_master: bool,
        scout_mode: bool,
        sbx: SbxState,
        eq: EqState,
        parametric_eq: Option<ParametricEqPreset>,
    ) -> Result<SoundProfile, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".to_string());
        }
        if trimmed.chars().count() > 64 {
            return Err("Profile name is too long".to_string());
        }
        let lower = trimmed.to_lowercase();
        if self
            .profiles
            .iter()
            .any(|p| p.name.trim().to_lowercase() == lower)
        {
            return Err("A profile with this name already exists".to_string());
        }
        let id = slugify_id("custom", trimmed, &self.profiles);
        let profile = SoundProfile {
            id: id.clone(),
            name: trimmed.to_string(),
            custom_name: false,
            builtin: false,
            category: ProfileCategory::Custom,
            sbx_master,
            scout_mode,
            sbx: sbx.normalized(),
            eq: eq.normalized(),
            parametric_eq: parametric_eq.map(|p| p.normalized()),
            recommended_output: None,
            source: Some("user".to_string()),
        };
        self.profiles.push(profile.clone());
        self.active_profile_id = Some(id);
        Ok(profile)
    }

    pub fn import_autoeq_entry(&mut self, entry: &AutoEqEntry) -> SoundProfile {
        let existing_names: Vec<String> = self.profiles.iter().map(|p| p.name.clone()).collect();
        let final_name = resolve_unique_name(&existing_names, &entry.name);
        let id = slugify_id("autoeq", &final_name, &self.profiles);
        let profile = SoundProfile {
            id,
            name: final_name,
            custom_name: false,
            builtin: false,
            category: ProfileCategory::Gear,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: entry.eq.normalized(),
            parametric_eq: Some(entry.parametric_eq.normalized()),
            recommended_output: Some(OutputTarget::Headphones),
            source: Some(entry.source.clone()),
        };
        self.profiles.push(profile.clone());
        profile
    }

    pub fn import_txt_preview(&mut self, preview: &TxtEqImportPreview) -> SoundProfile {
        let existing_names: Vec<String> = self.profiles.iter().map(|p| p.name.clone()).collect();
        let final_name = resolve_unique_name(&existing_names, &preview.name);
        let id = slugify_id("txt", &final_name, &self.profiles);
        let profile = SoundProfile {
            id,
            name: final_name,
            custom_name: false,
            builtin: false,
            category: ProfileCategory::Custom,
            sbx_master: false,
            scout_mode: false,
            sbx: SbxState::default(),
            eq: preview.eq.normalized(),
            parametric_eq: preview.parametric_eq.clone().map(|p| p.normalized()),
            recommended_output: Some(OutputTarget::Headphones),
            source: Some("txt_import".to_string()),
        };
        self.profiles.push(profile.clone());
        profile
    }

    pub fn delete_custom(&mut self, id: &str) -> Result<(), String> {
        let Some(pos) = self.profiles.iter().position(|p| p.id == id) else {
            return Err("Profile not found".to_string());
        };
        let removed = self.profiles.remove(pos);
        if removed.builtin
            && !self.deleted_builtin_ids.iter().any(|existing| existing == id)
        {
            self.deleted_builtin_ids.push(id.to_string());
        }
        if let Some(list) = self.headphones_quick_ids.as_mut() {
            list.retain(|existing| existing != id);
        }
        if let Some(list) = self.speakers_quick_ids.as_mut() {
            list.retain(|existing| existing != id);
        }
        if self.active_profile_id.as_deref() == Some(id) {
            self.active_profile_id = None;
            self.pending_direct_apply = false;
        }
        if self.headphones_profile_id.as_deref() == Some(id) {
            self.headphones_profile_id = None;
        }
        if self.speakers_profile_id.as_deref() == Some(id) {
            self.speakers_profile_id = None;
        }
        Ok(())
    }

    pub fn import_candidates(&mut self, selected: &[SbImportCandidate]) -> Vec<SoundProfile> {
        let mut created = Vec::new();
        for item in selected {
            let existing_names: Vec<String> =
                self.profiles.iter().map(|p| p.name.clone()).collect();
            let final_name = resolve_unique_name(&existing_names, &item.name);
            let id = slugify_id("import", &final_name, &self.profiles);
            let profile = match item.kind {
                SbImportKind::SbxProfile => SoundProfile {
                    id,
                    name: final_name,
                    custom_name: false,
                    builtin: false,
                    category: ProfileCategory::Custom,
                    sbx_master: item.sbx_master.unwrap_or(true),
                    scout_mode: item.scout_mode.unwrap_or(false),
                    sbx: item.sbx.clone().unwrap_or_default().normalized(),
                    eq: item.eq.clone().unwrap_or_default().normalized(),
                    parametric_eq: None,
                    recommended_output: None,
                    source: Some("sb_command".to_string()),
                },
                SbImportKind::EqPreset => SoundProfile {
                    id,
                    name: final_name,
                    custom_name: false,
                    builtin: false,
                    category: ProfileCategory::Custom,
                    sbx_master: false,
                    scout_mode: false,
                    sbx: SbxState::default(),
                    eq: item.eq.clone().unwrap_or_default().normalized(),
                    parametric_eq: None,
                    recommended_output: None,
                    source: Some("sb_command".to_string()),
                },
            };
            self.profiles.push(profile.clone());
            created.push(profile);
        }
        created
    }
}

pub fn default_profiles_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("G6Renovation").join("profiles.json")
    } else {
        PathBuf::from("G6Renovation").join("profiles.json")
    }
}

/// Strictly read-only discovery of `%LOCALAPPDATA%\Creative\<guid>\Product\G6`.
pub fn discover_sb_command_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let creative_root = PathBuf::from(local).join("Creative");
    let entries = fs::read_dir(creative_root).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("Product").join("G6");
        if candidate.is_dir()
            && (candidate.join("Profiles").is_dir() || candidate.join("Presets").is_dir())
        {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_unique_name(existing: &[String], desired: &str) -> String {
    let base = desired.trim();
    let base = if base.is_empty() { "Profile" } else { base };
    let taken: HashSet<String> = existing.iter().map(|s| s.trim().to_lowercase()).collect();
    if !taken.contains(&base.to_lowercase()) {
        return base.to_string();
    }
    let first = format!("{base} {IMPORT_COLLISION_SUFFIX}");
    if !taken.contains(&first.to_lowercase()) {
        return first;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base} {IMPORT_COLLISION_SUFFIX} {n}");
        if !taken.contains(&candidate.to_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}

fn humanize_sb_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Preserve short uppercase acronyms like FPS, MOBA, RPG, RnB
    if trimmed.len() <= 5 && trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        return trimmed.to_string();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let mut out = String::with_capacity(trimmed.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            let split_camel = (prev.is_lowercase() && c.is_uppercase())
                || (prev.is_uppercase() && c.is_uppercase() && next_lower)
                || (prev.is_alphabetic() && c.is_ascii_digit());
            if split_camel {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

fn pick_display_name(name: Option<&str>, id: Option<&str>, fallback_stem: &str) -> String {
    if let Some(n) = name.map(str::trim).filter(|s| !s.is_empty()) {
        return n.to_string();
    }
    if let Some(i) = id.map(str::trim).filter(|s| !s.is_empty()) {
        return humanize_sb_id(i);
    }
    humanize_sb_id(fallback_stem)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbEqBandRaw {
    frequency: Option<u32>,
    value: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbEqSettingRaw {
    #[serde(rename = "Type")]
    kind: Option<String>,
    pre_amp: Option<f32>,
    bands: Option<Vec<SbEqBandRaw>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbEqFileRaw {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "Type")]
    file_type: Option<i32>,
    settings: Option<Vec<SbEqSettingRaw>>,
}

pub fn parse_sb_eq_json(
    raw: &str,
    fallback_stem: &str,
    source_path: &Path,
) -> Option<SbImportCandidate> {
    let parsed: SbEqFileRaw = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let settings = parsed.settings?;
    if settings.is_empty() {
        return None;
    }
    let chosen = settings
        .iter()
        .find(|s| {
            s.kind
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("headphone"))
        })
        .or_else(|| settings.first())?;

    let raw_bands = chosen.bands.as_ref()?;
    if raw_bands.is_empty() {
        return None;
    }

    let mut bands = [0.0f32; EQ_BAND_COUNT];
    let mut matched_any = false;
    for (idx, b) in raw_bands.iter().enumerate() {
        let Some(val) = b.value else { continue };
        let clamped = clamp_eq_gain_db(val);
        if let Some(freq) = b.frequency {
            if let Some(pos) = EQ_BAND_FREQUENCIES.iter().position(|&f| u32::from(f) == freq) {
                bands[pos] = clamped;
                matched_any = true;
                continue;
            }
        }
        if idx < EQ_BAND_COUNT {
            bands[idx] = clamped;
            matched_any = true;
        }
    }
    if !matched_any {
        return None;
    }

    let name = pick_display_name(parsed.name.as_deref(), parsed.id.as_deref(), fallback_stem);
    Some(SbImportCandidate {
        id: format!("eq:{fallback_stem}"),
        kind: SbImportKind::EqPreset,
        name,
        is_custom: parsed.file_type == Some(1),
        source_path: source_path.to_string_lossy().into_owned(),
        sbx_master: None,
        scout_mode: None,
        sbx: None,
        eq: Some(EqState {
            enabled: true,
            preamp: clamp_eq_gain_db(chosen.pre_amp.unwrap_or(0.0)),
            bands,
        }),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbBoolFlagRaw {
    enable: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbEffectRaw {
    enable: Option<bool>,
    level: Option<f32>,
    #[serde(rename = "XOver")]
    x_over: Option<f32>,
    mode: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbProfileSettingRaw {
    #[serde(rename = "Type")]
    output_type: Option<i32>,
    surround: Option<SbEffectRaw>,
    crystalizer: Option<SbEffectRaw>,
    bass: Option<SbEffectRaw>,
    #[serde(rename = "SVM")]
    svm: Option<SbEffectRaw>,
    dialog_plus: Option<SbEffectRaw>,
    scout: Option<SbBoolFlagRaw>,
    #[serde(rename = "SBXMaster")]
    sbx_master: Option<SbBoolFlagRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SbProfileFileRaw {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "Type")]
    file_type: Option<i32>,
    settings: Option<Vec<SbProfileSettingRaw>>,
}

pub fn parse_sb_profile_json(
    raw: &str,
    fallback_stem: &str,
    source_path: &Path,
) -> Option<SbImportCandidate> {
    let parsed: SbProfileFileRaw = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if parsed.file_type == Some(4)
        || parsed
            .id
            .as_deref()
            .is_some_and(|i| i.eq_ignore_ascii_case("BaseProfile"))
    {
        return None;
    }
    let settings = parsed.settings?;
    let chosen = settings
        .iter()
        .find(|s| s.output_type == Some(1))
        .or_else(|| settings.first())?;

    let has_any_sbx_field = chosen.surround.is_some()
        || chosen.crystalizer.is_some()
        || chosen.bass.is_some()
        || chosen.svm.is_some()
        || chosen.dialog_plus.is_some()
        || chosen.scout.is_some()
        || chosen.sbx_master.is_some();
    if !has_any_sbx_field {
        return None;
    }

    let mut sbx = SbxState::default();
    if let Some(s) = chosen.surround.as_ref() {
        sbx.surround_enabled = s.enable.unwrap_or(false);
        sbx.surround_level = level_from_wire(s.level.unwrap_or(0.0));
    }
    if let Some(c) = chosen.crystalizer.as_ref() {
        sbx.crystalizer_enabled = c.enable.unwrap_or(false);
        sbx.crystalizer_level = level_from_wire(c.level.unwrap_or(0.0));
    }
    if let Some(b) = chosen.bass.as_ref() {
        sbx.bass_enabled = b.enable.unwrap_or(false);
        sbx.bass_level = level_from_wire(b.level.unwrap_or(0.0));
        if let Some(xover) = b.x_over.filter(|v| v.is_finite() && *v >= 0.0) {
            sbx.bass_xover = clamp_bass_xover(xover.round() as u16);
        }
    }
    if let Some(svm) = chosen.svm.as_ref() {
        sbx.smart_volume_enabled = svm.enable.unwrap_or(false);
        sbx.smart_volume_level = level_from_wire(svm.level.unwrap_or(0.0));
        sbx.smart_volume_mode = match svm.mode.unwrap_or(0) {
            1 => SmartVolumeMode::Loud,
            2 => SmartVolumeMode::Night,
            _ => SmartVolumeMode::Normal,
        };
    }
    if let Some(dp) = chosen.dialog_plus.as_ref() {
        sbx.dialog_plus_enabled = dp.enable.unwrap_or(false);
        sbx.dialog_plus_level = level_from_wire(dp.level.unwrap_or(0.0));
    }

    let sbx_master = chosen
        .sbx_master
        .as_ref()
        .and_then(|m| m.enable)
        .unwrap_or(true);
    let scout_mode = chosen
        .scout
        .as_ref()
        .and_then(|s| s.enable)
        .unwrap_or(false);

    let name = pick_display_name(parsed.name.as_deref(), parsed.id.as_deref(), fallback_stem);
    Some(SbImportCandidate {
        id: format!("sbx:{fallback_stem}"),
        kind: SbImportKind::SbxProfile,
        name,
        is_custom: parsed.file_type == Some(1),
        source_path: source_path.to_string_lossy().into_owned(),
        sbx_master: Some(sbx_master),
        scout_mode: Some(scout_mode),
        sbx: Some(sbx.normalized()),
        eq: None,
    })
}

fn read_capped_json(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SB_IMPORT_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Strictly read-only scan of SB Command `Profiles/` and `Presets/EQ/` directories.
pub fn scan_sb_command_dir(root: &Path) -> SbImportScanResult {
    let mut result = SbImportScanResult {
        source_dir: Some(root.to_string_lossy().into_owned()),
        items: Vec::new(),
        skipped_files: 0,
    };

    let profiles_dir = root.join("Profiles");
    if let Ok(entries) = fs::read_dir(&profiles_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("profile");
            if stem.eq_ignore_ascii_case("BaseProfile") {
                continue;
            }
            match read_capped_json(&path)
                .and_then(|raw| parse_sb_profile_json(&raw, stem, &path))
            {
                Some(item) => result.items.push(item),
                None => result.skipped_files += 1,
            }
        }
    }

    let eq_dir = root.join("Presets").join("EQ");
    if let Ok(entries) = fs::read_dir(&eq_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("eq");
            match read_capped_json(&path).and_then(|raw| parse_sb_eq_json(&raw, stem, &path)) {
                Some(item) => result.items.push(item),
                None => result.skipped_files += 1,
            }
        }
    }

    result.items.sort_by(|a, b| {
        b.is_custom
            .cmp(&a.is_custom)
            .then_with(|| {
                let ka = matches!(a.kind, SbImportKind::EqPreset);
                let kb = matches!(b.kind, SbImportKind::EqPreset);
                ka.cmp(&kb)
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_profiles_include_music_gaming_movie_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("g6-profiles-test-{}", std::process::id()));
        let path = dir.join("profiles.json");
        let _ = fs::create_dir_all(&dir);

        // Corrupt JSON falls back cleanly to built-ins
        fs::write(&path, "{broken-json").unwrap();
        let mut store = ProfileStore::load_or_default(&path);
        let expected_builtins = default_builtin_profiles().len();
        assert_eq!(expected_builtins, 16);
        assert_eq!(store.profiles.len(), expected_builtins);
        assert!(store.find("music").unwrap().builtin);
        assert!(store.find("gaming").unwrap().builtin);
        assert!(store.find("movie").unwrap().builtin);
        assert!(store.find("hd560s-harman").is_none());
        assert!(store.find("hd560s-warm").is_none());
        assert_eq!(
            store.find("speakers-21-balanced").unwrap().recommended_output,
            Some(OutputTarget::Speakers)
        );

        // Save custom profile & reload
        let mut eq = EqState::default();
        eq.enabled = true;
        eq.bands[0] = 25.0; // must clamp to 12.0
        let created = store
            .save_custom("Ночной", true, false, SbxState::default(), eq)
            .unwrap();
        assert!(!created.builtin);
        assert_eq!(created.category, ProfileCategory::Custom);
        assert_eq!(created.eq.bands[0], 12.0);
        store.set_active_profile_for(OutputTarget::Headphones, Some(created.id.clone()));
        store.set_active_profile_for(OutputTarget::Speakers, Some("speakers-21-cinema".to_string()));
        store.save(&path).unwrap();

        let reloaded = ProfileStore::load_or_default(&path);
        assert_eq!(reloaded.profiles.len(), expected_builtins + 1);
        assert_eq!(reloaded.find(&created.id).unwrap().name, "Ночной");
        assert_eq!(
            reloaded.active_profile_for(OutputTarget::Headphones),
            Some(created.id.as_str())
        );
        assert_eq!(
            reloaded.active_profile_for(OutputTarget::Speakers),
            Some("speakers-21-cinema")
        );

        // Deleting a custom profile clears it from both outputs
        let mut cleanup = reloaded;
        cleanup.set_active_profile_for(OutputTarget::Speakers, Some(created.id.clone()));
        cleanup.delete_custom(&created.id).unwrap();
        assert_eq!(cleanup.active_profile_for(OutputTarget::Headphones), None);
        assert_eq!(cleanup.active_profile_for(OutputTarget::Speakers), None);

        // Legacy profiles.json without M5 fields loads cleanly and preserves custom profile
        let legacy_json = r#"{
          "profiles": [
            {"id":"custom-old","name":"Old Custom","builtin":false,"sbxMaster":true,"scoutMode":false,"sbx":{"surroundEnabled":false,"surroundLevel":20,"crystalizerEnabled":false,"crystalizerLevel":20,"bassEnabled":false,"bassLevel":20,"bassXover":80,"smartVolumeEnabled":false,"smartVolumeLevel":0,"smartVolumeMode":"normal","dialogPlusEnabled":false,"dialogPlusLevel":0},"eq":{"enabled":true,"preamp":0,"bands":[1,0,0,0,0,0,0,0,0,0]}}
          ],
          "activeProfileId": "custom-old",
          "pendingDirectApply": false
        }"#;
        fs::write(&path, legacy_json).unwrap();
        let legacy = ProfileStore::load_or_default(&path);
        assert_eq!(legacy.profiles.len(), expected_builtins + 1);
        assert_eq!(legacy.find("custom-old").unwrap().category, ProfileCategory::Custom);
        assert_eq!(legacy.active_profile_for(OutputTarget::Headphones), Some("custom-old"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_resolve_unique_name_appends_import_suffix_on_collision() {
        let existing = vec![
            "Музыка".to_string(),
            "Music".to_string(),
            "Игры".to_string(),
            "Кино · Импорт".to_string(),
            "Кино".to_string(),
        ];
        assert_eq!(resolve_unique_name(&existing, "Acoustic"), "Acoustic");
        assert_eq!(resolve_unique_name(&existing, "Музыка"), "Музыка · Импорт");
        assert_eq!(resolve_unique_name(&existing, "music"), "music · Импорт");
        assert_eq!(resolve_unique_name(&existing, "Кино"), "Кино · Импорт 2");
    }

    #[test]
    fn test_parse_real_sb_command_eq_and_profile_json_and_skip_corrupt() {
        let eq_json = r#"{
          "Version": "1.0.0.0",
          "Product": "G6",
          "Id": "Acoustic",
          "Name": "",
          "Type": 0,
          "Settings": [
            {
              "Type": "Headphone",
              "Unit": "dB",
              "PreAmp": 1.5,
              "Bands": [
                {"Frequency": 31, "Value": 0},
                {"Frequency": 62, "Value": 1},
                {"Frequency": 125, "Value": 2},
                {"Frequency": 250, "Value": 0},
                {"Frequency": 500, "Value": -1.5},
                {"Frequency": 1000, "Value": 2.5},
                {"Frequency": 2000, "Value": 2},
                {"Frequency": 4000, "Value": 2},
                {"Frequency": 8000, "Value": 2},
                {"Frequency": 16000, "Value": 15}
              ]
            }
          ]
        }"#;
        let parsed_eq = parse_sb_eq_json(eq_json, "Acoustic", Path::new("Acoustic.json")).unwrap();
        assert_eq!(parsed_eq.kind, SbImportKind::EqPreset);
        assert_eq!(parsed_eq.name, "Acoustic");
        let eq = parsed_eq.eq.unwrap();
        assert!(eq.enabled);
        assert_eq!(eq.preamp, 1.5);
        assert_eq!(eq.bands[4], -1.5);
        assert_eq!(eq.bands[9], 12.0); // clamped from 15

        let profile_json = r#"{
          "Version": "1.0.0.0",
          "Type": 1,
          "Id": "fdca96ea-4359-4667-b391-771e9ed882cb",
          "Name": "Новый профиль",
          "Product": "G6",
          "Settings": [
            {
              "Type": 0,
              "Surround": {"Enable": false, "Level": 0.1},
              "Crystalizer": {"Enable": false, "Level": 0.1},
              "Bass": {"Enable": false, "Level": 0.1, "XOver": 80.0},
              "SVM": {"Enable": false, "Level": 0.1, "Mode": 0},
              "DialogPlus": {"Enable": false, "Level": 0.1},
              "Scout": {"Enable": false},
              "SBXMaster": {"Enable": true}
            },
            {
              "Type": 1,
              "Surround": {"Enable": true, "Level": 0.67},
              "Crystalizer": {"Enable": true, "Level": 0.50},
              "Bass": {"Enable": true, "Level": 0.30, "XOver": 110.0},
              "SVM": {"Enable": true, "Level": 0.40, "Mode": 2},
              "DialogPlus": {"Enable": true, "Level": 0.80},
              "Scout": {"Enable": false},
              "SBXMaster": {"Enable": true}
            }
          ]
        }"#;
        let parsed_prof =
            parse_sb_profile_json(profile_json, "fdca96ea", Path::new("custom.json")).unwrap();
        assert_eq!(parsed_prof.kind, SbImportKind::SbxProfile);
        assert_eq!(parsed_prof.name, "Новый профиль");
        assert!(parsed_prof.is_custom);
        let sbx = parsed_prof.sbx.unwrap();
        assert!(sbx.surround_enabled);
        assert_eq!(sbx.surround_level, 67);
        assert_eq!(sbx.bass_xover, 110);
        assert_eq!(sbx.smart_volume_mode, SmartVolumeMode::Night);
        assert_eq!(sbx.dialog_plus_level, 80);

        // Scan temp dir with valid + corrupt files; strictly read-only
        let scan_dir = std::env::temp_dir().join(format!("g6-sb-scan-{}", std::process::id()));
        let eq_dir = scan_dir.join("Presets").join("EQ");
        let prof_dir = scan_dir.join("Profiles");
        let _ = fs::create_dir_all(&eq_dir);
        let _ = fs::create_dir_all(&prof_dir);
        fs::write(eq_dir.join("Acoustic.json"), eq_json).unwrap();
        fs::write(eq_dir.join("Corrupt.json"), "{invalid").unwrap();
        fs::write(prof_dir.join("custom.json"), profile_json).unwrap();

        let res = scan_sb_command_dir(&scan_dir);
        assert_eq!(res.items.len(), 2);
        assert_eq!(res.skipped_files, 1);
        // Custom profile sorted before built-in EQ
        assert!(res.items[0].is_custom);

        let _ = fs::remove_dir_all(&scan_dir);
    }

    #[test]
    fn test_importer_rejects_empty_profile_accepts_uppercase_json_and_caps_size() {
        assert!(parse_sb_profile_json(r#"{"Settings":[{}]}"#, "empty", Path::new("empty.json")).is_none());

        let scan_dir = std::env::temp_dir().join(format!("g6-sb-cap-{}", std::process::id()));
        let eq_dir = scan_dir.join("Presets").join("EQ");
        let prof_dir = scan_dir.join("Profiles");
        let _ = fs::create_dir_all(&eq_dir);
        let _ = fs::create_dir_all(&prof_dir);

        // Uppercase .JSON extension is accepted
        fs::write(
            eq_dir.join("UPPER.JSON"),
            r#"{"Id":"Upper","Settings":[{"Type":"Headphone","PreAmp":0,"Bands":[{"Frequency":31,"Value":1}]}]}"#,
        )
        .unwrap();
        // Oversized (> 1 MiB) and empty-settings profile are skipped safely
        fs::write(prof_dir.join("empty.json"), r#"{"Settings":[{}]}"#).unwrap();
        let huge = " ".repeat((MAX_SB_IMPORT_FILE_BYTES as usize) + 16);
        fs::write(prof_dir.join("huge.json"), huge).unwrap();

        let res = scan_sb_command_dir(&scan_dir);
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].name, "Upper");
        assert_eq!(res.skipped_files, 2);

        let _ = fs::remove_dir_all(&scan_dir);
    }

    #[test]
    fn test_delete_builtin_persists_and_restore_excludes_removed_hd560s() {
        let dir = std::env::temp_dir().join(format!("g6-profiles-m7-{}", std::process::id()));
        let path = dir.join("profiles.json");
        let _ = fs::create_dir_all(&dir);

        let mut store = ProfileStore::default();
        assert!(store.active_profile_id.is_none());
        store.delete_custom("music").unwrap();
        assert!(store.find("music").is_none());
        assert!(!store.quick_ids_for(OutputTarget::Headphones).contains(&"music".to_string()));
        assert!(!store.quick_ids_for(OutputTarget::Speakers).contains(&"music".to_string()));
        assert!(store.deleted_builtin_ids.contains(&"music".to_string()));
        store.save(&path).unwrap();

        let mut reloaded = ProfileStore::load_or_default(&path);
        assert!(reloaded.find("music").is_none());
        assert_eq!(reloaded.deleted_builtin_ids, vec!["music".to_string()]);

        reloaded.restore_builtin_profiles();
        assert!(reloaded.find("music").is_some());
        assert!(reloaded.deleted_builtin_ids.is_empty());
        assert!(reloaded.find("hd560s-harman").is_none());
        assert!(reloaded.find("hd560s-warm").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_rename_profile_persists_custom_and_builtin_and_validates() {
        let dir = std::env::temp_dir().join(format!("g6-profiles-rename-{}", std::process::id()));
        let path = dir.join("profiles.json");
        let _ = fs::create_dir_all(&dir);

        let mut store = ProfileStore::default();
        assert!(store.rename_profile("music", "   ").is_err());
        assert!(store.rename_profile("music", &"a".repeat(65)).is_err());
        assert!(store.rename_profile("music", "кино · imax").is_err());

        let renamed = store.rename_profile("music", "Мой Микс").unwrap();
        assert_eq!(renamed.name, "Мой Микс");
        assert!(renamed.custom_name);
        store.save(&path).unwrap();

        let reloaded = ProfileStore::load_or_default(&path);
        let loaded_music = reloaded.find("music").unwrap();
        assert_eq!(loaded_music.name, "Мой Микс");
        assert!(loaded_music.custom_name);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_autoeq_delete_and_reimport_keeps_clean_name_and_quick_pin_reorder() {
        let mut store = ProfileStore::default();
        let entry = crate::autoeq::find_autoeq_entry("sennheiser-hd-560s").unwrap();
        let first = store.import_autoeq_entry(&entry);
        assert_eq!(first.name, "Sennheiser HD 560S");

        store.pin_profile(OutputTarget::Headphones, &first.id, true).unwrap();
        assert!(store.quick_ids_for(OutputTarget::Headphones).contains(&first.id));

        let reordered = vec![first.id.clone(), "gaming".to_string(), "music".to_string()];
        store.reorder_quick_profiles(OutputTarget::Headphones, &reordered).unwrap();
        assert_eq!(store.quick_ids_for(OutputTarget::Headphones), reordered);

        store.delete_custom(&first.id).unwrap();
        assert!(!store.quick_ids_for(OutputTarget::Headphones).contains(&first.id));

        let second = store.import_autoeq_entry(&entry);
        assert_eq!(second.name, "Sennheiser HD 560S");
        assert!(!second.name.contains("Импорт"));
    }
}
