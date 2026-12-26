//! Sound profiles storage (`%APPDATA%\G6Renovation\profiles.json`) and strictly read-only
//! Sound Blaster Command JSON importer (`%LOCALAPPDATA%\Creative\...\Product\G6\`).

use crate::protocol::{
    clamp_bass_xover, clamp_eq_gain_db, level_from_wire, EqState, SbxState, SmartVolumeMode,
    EQ_BAND_COUNT, EQ_BAND_FREQUENCIES,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const IMPORT_COLLISION_SUFFIX: &str = "· Импорт";
pub const MAX_SB_IMPORT_FILE_BYTES: u64 = 1024 * 1024; // 1 MiB safety cap for read-only scan

const BUILTIN_NAME_ALIASES: &[&str] = &["Музыка", "Music", "Игры", "Игра", "Gaming", "Кино", "Movie"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundProfile {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub sbx_master: bool,
    pub scout_mode: bool,
    pub sbx: SbxState,
    pub eq: EqState,
}

impl SoundProfile {
    pub fn normalized(mut self) -> Self {
        self.sbx = self.sbx.normalized();
        self.eq = self.eq.normalized();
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

pub fn default_builtin_profiles() -> Vec<SoundProfile> {
    vec![
        SoundProfile {
            id: "music".to_string(),
            name: "Музыка".to_string(),
            builtin: true,
            sbx_master: true,
            scout_mode: false,
            sbx: SbxState {
                surround_enabled: false,
                surround_level: 20,
                crystalizer_enabled: true,
                crystalizer_level: 30,
                bass_enabled: false,
                bass_level: 20,
                bass_xover: 80,
                smart_volume_enabled: false,
                smart_volume_level: 0,
                smart_volume_mode: SmartVolumeMode::Normal,
                dialog_plus_enabled: false,
                dialog_plus_level: 0,
            },
            eq: EqState {
                enabled: true,
                preamp: 0.0,
                bands: [1.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0, 0.5],
            },
        },
        SoundProfile {
            id: "gaming".to_string(),
            name: "Игры".to_string(),
            builtin: true,
            sbx_master: true,
            scout_mode: false,
            sbx: SbxState {
                surround_enabled: true,
                surround_level: 34,
                crystalizer_enabled: true,
                crystalizer_level: 50,
                bass_enabled: true,
                bass_level: 20,
                bass_xover: 80,
                smart_volume_enabled: true,
                smart_volume_level: 15,
                smart_volume_mode: SmartVolumeMode::Normal,
                dialog_plus_enabled: true,
                dialog_plus_level: 40,
            },
            eq: EqState {
                enabled: true,
                preamp: 0.0,
                bands: [1.0, 0.5, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 2.0, 1.0],
            },
        },
        SoundProfile {
            id: "movie".to_string(),
            name: "Кино".to_string(),
            builtin: true,
            sbx_master: true,
            scout_mode: false,
            sbx: SbxState {
                surround_enabled: true,
                surround_level: 65,
                crystalizer_enabled: true,
                crystalizer_level: 50,
                bass_enabled: true,
                bass_level: 35,
                bass_xover: 80,
                smart_volume_enabled: true,
                smart_volume_level: 40,
                smart_volume_mode: SmartVolumeMode::Night,
                dialog_plus_enabled: true,
                dialog_plus_level: 70,
            },
            eq: EqState {
                enabled: true,
                preamp: 0.0,
                bands: [1.5, 1.0, 0.5, 0.0, 0.0, 0.5, 1.5, 1.0, 0.5, 0.0],
            },
        },
    ]
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            profiles: default_builtin_profiles(),
            active_profile_id: None,
            pending_direct_apply: false,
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
        parsed.profiles = parsed.profiles.into_iter().map(SoundProfile::normalized).collect();
        for builtin in default_builtin_profiles() {
            if !parsed.profiles.iter().any(|p| p.id == builtin.id) {
                parsed.profiles.push(builtin);
            }
        }
        if let Some(ref active) = parsed.active_profile_id {
            if !parsed.profiles.iter().any(|p| p.id == *active) {
                parsed.active_profile_id = None;
                parsed.pending_direct_apply = false;
            }
        } else {
            parsed.pending_direct_apply = false;
        }
        parsed
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&tmp, serialized).map_err(|e| e.to_string())?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn find(&self, id: &str) -> Option<&SoundProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn save_custom(
        &mut self,
        name: &str,
        sbx_master: bool,
        scout_mode: bool,
        sbx: SbxState,
        eq: EqState,
    ) -> Result<SoundProfile, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".to_string());
        }
        let id = slugify_id("custom", trimmed, &self.profiles);
        let profile = SoundProfile {
            id: id.clone(),
            name: trimmed.to_string(),
            builtin: false,
            sbx_master,
            scout_mode,
            sbx: sbx.normalized(),
            eq: eq.normalized(),
        };
        self.profiles.push(profile.clone());
        self.active_profile_id = Some(id);
        Ok(profile)
    }

    pub fn delete_custom(&mut self, id: &str) -> Result<(), String> {
        let Some(pos) = self.profiles.iter().position(|p| p.id == id) else {
            return Err("Profile not found".to_string());
        };
        if self.profiles[pos].builtin {
            return Err("Built-in profiles cannot be deleted".to_string());
        }
        self.profiles.remove(pos);
        if self.active_profile_id.as_deref() == Some(id) {
            self.active_profile_id = None;
            self.pending_direct_apply = false;
        }
        Ok(())
    }

    pub fn import_candidates(&mut self, selected: &[SbImportCandidate]) -> Vec<SoundProfile> {
        let mut created = Vec::new();
        for item in selected {
            let mut existing_names: Vec<String> =
                self.profiles.iter().map(|p| p.name.clone()).collect();
            for alias in BUILTIN_NAME_ALIASES {
                existing_names.push((*alias).to_string());
            }
            let final_name = resolve_unique_name(&existing_names, &item.name);
            let id = slugify_id("import", &final_name, &self.profiles);
            let profile = match item.kind {
                SbImportKind::SbxProfile => SoundProfile {
                    id,
                    name: final_name,
                    builtin: false,
                    sbx_master: item.sbx_master.unwrap_or(true),
                    scout_mode: item.scout_mode.unwrap_or(false),
                    sbx: item.sbx.clone().unwrap_or_default().normalized(),
                    eq: item.eq.clone().unwrap_or_default().normalized(),
                },
                SbImportKind::EqPreset => SoundProfile {
                    id,
                    name: final_name,
                    builtin: false,
                    sbx_master: false,
                    scout_mode: false,
                    sbx: SbxState::default(),
                    eq: item.eq.clone().unwrap_or_default().normalized(),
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
        assert_eq!(store.profiles.len(), 3);
        assert!(store.find("music").unwrap().builtin);
        assert!(store.find("gaming").unwrap().builtin);
        assert!(store.find("movie").unwrap().builtin);

        // Cannot delete built-in
        assert!(store.delete_custom("music").is_err());

        // Save custom profile & reload
        let mut eq = EqState::default();
        eq.enabled = true;
        eq.bands[0] = 25.0; // must clamp to 12.0
        let created = store
            .save_custom("Ночной", true, false, SbxState::default(), eq)
            .unwrap();
        assert!(!created.builtin);
        assert_eq!(created.eq.bands[0], 12.0);
        store.save(&path).unwrap();

        let reloaded = ProfileStore::load_or_default(&path);
        assert_eq!(reloaded.profiles.len(), 4);
        assert_eq!(reloaded.find(&created.id).unwrap().name, "Ночной");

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
}
