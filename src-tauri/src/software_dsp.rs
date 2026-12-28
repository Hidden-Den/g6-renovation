//! Equalizer APO bridge, 10-band PEQ rendering, and native BS2B headphone crossfeed.

use crate::autoeq::{evaluate_peq_curve, find_autoeq_entry, ParametricEqPreset, PeqBand, PeqFilterType};
use crate::protocol::OutputTarget;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const EQUALIZER_APO_URL: &str = "https://sourceforge.net/projects/equalizerapo/";
pub const DEFAULT_APO_CONFIG_PATH: &str = r"C:\Program Files\EqualizerAPO\config\config.txt";
pub const ACTIVE_DSP_FILENAME: &str = "g6-renovation-dsp.txt";
pub const PEQ_BAND_COUNT: usize = 10;
pub const OPTICAL_VOL_MIN_DB: f32 = -60.0;
pub const OPTICAL_VOL_MAX_DB: f32 = 0.0;
pub const OPTICAL_MUTE_DB: f32 = -150.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CrossfeedMode {
    #[default]
    Off,
    Light,
    Studio,
    Warm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputPeqState {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "flat_peq_preset")]
    pub peq: ParametricEqPreset,
}

pub fn flat_peq_preset() -> ParametricEqPreset {
    ParametricEqPreset {
        preamp: 0.0,
        bands: crate::protocol::EQ_BAND_FREQUENCIES
            .iter()
            .map(|&hz| PeqBand {
                filter_type: PeqFilterType::Pk,
                freq_hz: f32::from(hz),
                gain_db: 0.0,
                q: 1.41,
            })
            .collect(),
    }
}

pub fn geq10_to_peq(eq: &crate::protocol::EqState) -> ParametricEqPreset {
    ParametricEqPreset {
        preamp: crate::protocol::clamp_eq_gain_db(eq.preamp),
        bands: crate::protocol::EQ_BAND_FREQUENCIES
            .iter()
            .enumerate()
            .map(|(i, &hz)| PeqBand {
                filter_type: PeqFilterType::Pk,
                freq_hz: f32::from(hz),
                gain_db: crate::protocol::clamp_eq_gain_db(eq.bands.get(i).copied().unwrap_or(0.0)),
                q: 1.41,
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareDspSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub peq_enabled: bool,
    #[serde(default = "default_peq_preset")]
    pub peq: ParametricEqPreset,
    #[serde(default)]
    pub headphones_peq: Option<OutputPeqState>,
    #[serde(default)]
    pub speakers_peq: Option<OutputPeqState>,
    #[serde(default)]
    pub crossfeed: CrossfeedMode,
    #[serde(default)]
    pub optical_volume_enabled: bool,
    #[serde(default)]
    pub optical_volume_db: f32,
    #[serde(default)]
    pub optical_volume_muted: bool,
}

fn default_true() -> bool {
    true
}

pub fn default_peq_preset() -> ParametricEqPreset {
    if let Some(entry) = find_autoeq_entry("sennheiser-hd-560s") {
        let mut peq = entry.parametric_eq.normalized();
        pad_peq_bands(&mut peq);
        return peq;
    }
    ParametricEqPreset {
        preamp: 0.0,
        bands: (0..PEQ_BAND_COUNT)
            .map(|i| PeqBand {
                filter_type: PeqFilterType::Pk,
                freq_hz: [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0][i],
                gain_db: 0.0,
                q: 1.0,
            })
            .collect(),
    }
}

pub fn pad_peq_bands(peq: &mut ParametricEqPreset) {
    const FALLBACK_FREQS: [f32; PEQ_BAND_COUNT] = [
        31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
    ];
    peq.bands.truncate(PEQ_BAND_COUNT);
    while peq.bands.len() < PEQ_BAND_COUNT {
        let idx = peq.bands.len();
        peq.bands.push(PeqBand {
            filter_type: PeqFilterType::Pk,
            freq_hz: FALLBACK_FREQS[idx],
            gain_db: 0.0,
            q: 1.0,
        });
    }
}

impl Default for SoftwareDspSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            peq_enabled: false,
            peq: flat_peq_preset(),
            headphones_peq: Some(OutputPeqState {
                enabled: false,
                peq: flat_peq_preset(),
            }),
            speakers_peq: Some(OutputPeqState {
                enabled: false,
                peq: flat_peq_preset(),
            }),
            crossfeed: CrossfeedMode::Off,
            optical_volume_enabled: false,
            optical_volume_db: 0.0,
            optical_volume_muted: false,
        }
    }
}

impl SoftwareDspSettings {
    pub fn normalized(mut self) -> Self {
        self.peq = self.peq.normalized();
        pad_peq_bands(&mut self.peq);
        let mut hp = self.headphones_peq.unwrap_or_else(|| OutputPeqState {
            enabled: self.peq_enabled,
            peq: self.peq.clone(),
        });
        hp.peq = hp.peq.normalized();
        pad_peq_bands(&mut hp.peq);
        self.headphones_peq = Some(hp);

        let mut spk = self.speakers_peq.unwrap_or_else(|| OutputPeqState {
            enabled: false,
            peq: flat_peq_preset(),
        });
        spk.peq = spk.peq.normalized();
        pad_peq_bands(&mut spk.peq);
        self.speakers_peq = Some(spk);

        self.optical_volume_db = if self.optical_volume_db.is_finite() {
            self.optical_volume_db.clamp(OPTICAL_VOL_MIN_DB, OPTICAL_VOL_MAX_DB)
        } else {
            0.0
        };
        if self.optical_volume_db == 0.0 {
            self.optical_volume_db = 0.0;
        }
        self
    }

    pub fn peq_for(&self, output: OutputTarget) -> OutputPeqState {
        match output {
            OutputTarget::Headphones => self.headphones_peq.clone().unwrap_or_else(|| OutputPeqState {
                enabled: self.peq_enabled,
                peq: self.peq.clone(),
            }),
            OutputTarget::Speakers => self.speakers_peq.clone().unwrap_or_else(|| OutputPeqState {
                enabled: false,
                peq: flat_peq_preset(),
            }),
        }
    }

    pub fn peq_for_mut(&mut self, output: OutputTarget) -> &mut OutputPeqState {
        match output {
            OutputTarget::Headphones => {
                if self.headphones_peq.is_none() {
                    self.headphones_peq = Some(OutputPeqState {
                        enabled: self.peq_enabled,
                        peq: self.peq.clone(),
                    });
                }
                self.headphones_peq.as_mut().unwrap()
            }
            OutputTarget::Speakers => {
                if self.speakers_peq.is_none() {
                    self.speakers_peq = Some(OutputPeqState {
                        enabled: false,
                        peq: flat_peq_preset(),
                    });
                }
                self.speakers_peq.as_mut().unwrap()
            }
        }
    }

    pub fn sync_active_peq_mirror(&mut self, output: OutputTarget) {
        let active = self.peq_for(output);
        self.peq_enabled = active.enabled;
        self.peq = active.peq;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareDspStatus {
    pub apo_installed: bool,
    pub apo_connected: bool,
    pub config_path: String,
    pub active_dsp_path: String,
    pub backup_exists: bool,
    pub optical_volume_active: bool,
    #[serde(default)]
    pub last_write_error: Option<String>,
    #[serde(default)]
    pub crossfeed_bypass_reason: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ApoError {
    #[error("Equalizer APO config.txt not found")]
    NotInstalled,
    #[error("Write access denied for Equalizer APO config.txt")]
    PermissionDenied,
    #[error("Administrator permission prompt was cancelled")]
    UacCancelled,
    #[error("Invalid Equalizer APO path")]
    InvalidPath,
    #[error("Equalizer APO I/O error: {0}")]
    Io(String),
}

pub fn default_apo_config_path() -> PathBuf {
    PathBuf::from(DEFAULT_APO_CONFIG_PATH)
}

pub fn legacy_appdata_dsp_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("G6Renovation").join("dsp-active.txt")
    } else {
        PathBuf::from("G6Renovation").join("dsp-active.txt")
    }
}

pub fn default_active_dsp_path() -> PathBuf {
    default_apo_config_path().with_file_name(ACTIVE_DSP_FILENAME)
}

pub fn backup_path_for(config_path: &Path) -> PathBuf {
    let name = config_path
        .file_name()
        .map(|n| format!("{}.bak", n.to_string_lossy()))
        .unwrap_or_else(|| "config.txt.bak".to_string());
    config_path.with_file_name(name)
}

fn validate_path(path: &Path) -> Result<String, ApoError> {
    let s = path.to_string_lossy();
    if s.is_empty() || s.contains(['\0', '\r', '\n']) {
        return Err(ApoError::InvalidPath);
    }
    Ok(s.into_owned())
}

fn normalize_path_key(raw: &str) -> String {
    let mut s = raw.trim_start_matches('\u{feff}').trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
    }
    s.trim()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_lowercase()
}

fn same_parent_dir(a: &Path, b: &Path) -> bool {
    match (a.parent(), b.parent()) {
        (Some(pa), Some(pb)) if !pa.as_os_str().is_empty() && !pb.as_os_str().is_empty() => {
            normalize_path_key(&pa.to_string_lossy()) == normalize_path_key(&pb.to_string_lossy())
        }
        _ => false,
    }
}

fn include_directive_target(config_path: &Path, active_dsp_path: &Path) -> String {
    if same_parent_dir(config_path, active_dsp_path) {
        if let Some(name) = active_dsp_path.file_name() {
            return name.to_string_lossy().into_owned();
        }
    }
    active_dsp_path.to_string_lossy().into_owned()
}

fn include_match_keys(config_path: &Path, target_path: &Path) -> Vec<String> {
    let mut keys = Vec::new();
    let full = normalize_path_key(&target_path.to_string_lossy());
    if !full.is_empty() {
        keys.push(full);
    }
    if same_parent_dir(config_path, target_path) {
        if let Some(name) = target_path.file_name() {
            let rel = normalize_path_key(&name.to_string_lossy());
            if !rel.is_empty() && !keys.contains(&rel) {
                keys.push(rel);
            }
        }
    }
    keys
}

fn is_matching_include_any(line: &str, target_keys: &[String]) -> bool {
    let trimmed = line.trim_start_matches('\u{feff}').trim();
    let Some((k, v)) = trimmed.split_once(':') else {
        return false;
    };
    if !k.trim().eq_ignore_ascii_case("include") {
        return false;
    }
    let val_key = normalize_path_key(v);
    target_keys.iter().any(|key| key == &val_key)
}

fn map_io_err(err: std::io::Error) -> ApoError {
    if err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(5) {
        ApoError::PermissionDenied
    } else {
        ApoError::Io(err.to_string())
    }
}

pub fn is_optical_software_volume_active(
    status_connected: bool,
    settings: &SoftwareDspSettings,
    optical_active: bool,
) -> bool {
    status_connected && settings.enabled && settings.optical_volume_enabled && optical_active
}

pub fn config_has_include(content: &str, active_dsp_path: &Path) -> bool {
    let target_key = normalize_path_key(&active_dsp_path.to_string_lossy());
    if target_key.is_empty() {
        return false;
    }
    let keys = [target_key];
    content
        .lines()
        .any(|line| is_matching_include_any(line, &keys))
}

pub fn config_has_include_for(content: &str, config_path: &Path, active_dsp_path: &Path) -> bool {
    let keys = include_match_keys(config_path, active_dsp_path);
    if keys.is_empty() {
        return false;
    }
    content
        .lines()
        .any(|line| is_matching_include_any(line, &keys))
}

pub fn add_include_line(content: &str, active_dsp_path: &Path) -> String {
    if config_has_include(content, active_dsp_path) {
        return content.to_string();
    }
    let nl = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = content.to_string();
    if !out.trim_start_matches('\u{feff}').is_empty() && !out.ends_with('\n') {
        out.push_str(nl);
    }
    out.push_str(&format!("Include: {}{nl}", active_dsp_path.to_string_lossy()));
    out
}

pub fn add_include_line_for(content: &str, config_path: &Path, active_dsp_path: &Path) -> String {
    add_include_line_with_nl(content, config_path, active_dsp_path, None)
}

fn add_include_line_with_nl(
    content: &str,
    config_path: &Path,
    active_dsp_path: &Path,
    preferred_nl: Option<&str>,
) -> String {
    if config_has_include_for(content, config_path, active_dsp_path) {
        return content.to_string();
    }
    let nl = preferred_nl.unwrap_or_else(|| if content.contains("\r\n") { "\r\n" } else { "\n" });
    let mut out = content.to_string();
    if !out.trim_start_matches('\u{feff}').is_empty() && !out.ends_with('\n') {
        out.push_str(nl);
    }
    let target = include_directive_target(config_path, active_dsp_path);
    out.push_str(&format!("Include: {target}{nl}"));
    out
}

fn replace_legacy_or_add_include_for(
    content: &str,
    config_path: &Path,
    active_dsp_path: &Path,
    legacy_path: Option<&Path>,
) -> String {
    let active_keys = include_match_keys(config_path, active_dsp_path);
    let legacy_keys = legacy_path
        .filter(|lp| {
            normalize_path_key(&lp.to_string_lossy())
                != normalize_path_key(&active_dsp_path.to_string_lossy())
        })
        .map(|lp| include_match_keys(config_path, lp))
        .unwrap_or_default();

    let has_bom = content.starts_with('\u{feff}');
    let nl = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    let had_trailing_nl = body.ends_with('\n');
    let has_active = body
        .lines()
        .any(|line| is_matching_include_any(line, &active_keys));

    let inc_line = format!("Include: {}", include_directive_target(config_path, active_dsp_path));
    let mut kept: Vec<String> = Vec::new();
    let mut inserted = has_active;
    for line in body.lines() {
        if !legacy_keys.is_empty() && is_matching_include_any(line, &legacy_keys) {
            if !inserted {
                kept.push(inc_line.clone());
                inserted = true;
            }
            continue;
        }
        kept.push(line.to_string());
    }
    let mut out_trail = had_trailing_nl;
    if !inserted {
        kept.push(inc_line);
        out_trail = true;
    }

    let mut out = String::new();
    if has_bom {
        out.push('\u{feff}');
    }
    out.push_str(&kept.join(nl));
    if out_trail && !kept.is_empty() {
        out.push_str(nl);
    }
    out
}

fn remove_matching_include_keys(content: &str, target_keys: &[String]) -> String {
    if target_keys.is_empty() {
        return content.to_string();
    }
    let has_bom = content.starts_with('\u{feff}');
    let nl = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    let had_trailing_nl = body.ends_with('\n');
    let kept: Vec<&str> = body
        .lines()
        .filter(|line| !is_matching_include_any(line, target_keys))
        .collect();
    let mut out = String::new();
    if has_bom {
        out.push('\u{feff}');
    }
    out.push_str(&kept.join(nl));
    if had_trailing_nl && !kept.is_empty() {
        out.push_str(nl);
    }
    out
}

pub fn remove_include_lines(content: &str, active_dsp_path: &Path) -> String {
    let target_key = normalize_path_key(&active_dsp_path.to_string_lossy());
    if target_key.is_empty() {
        return content.to_string();
    }
    remove_matching_include_keys(content, &[target_key])
}

pub fn remove_include_lines_for(content: &str, config_path: &Path, target_path: &Path) -> String {
    let keys = include_match_keys(config_path, target_path);
    remove_matching_include_keys(content, &keys)
}

pub fn detect_apo_status(
    config_path: &Path,
    active_dsp_path: &Path,
    settings: &SoftwareDspSettings,
    optical_active: bool,
) -> SoftwareDspStatus {
    let apo_installed = config_path.is_file();
    let apo_connected = if apo_installed {
        fs::read_to_string(config_path)
            .map(|raw| config_has_include_for(&raw, config_path, active_dsp_path))
            .unwrap_or(false)
    } else {
        false
    };
    let backup_exists = backup_path_for(config_path).is_file();
    SoftwareDspStatus {
        apo_installed,
        apo_connected,
        config_path: config_path.to_string_lossy().into_owned(),
        active_dsp_path: active_dsp_path.to_string_lossy().into_owned(),
        backup_exists,
        optical_volume_active: is_optical_software_volume_active(
            apo_connected,
            settings,
            optical_active,
        ),
        last_write_error: None,
        crossfeed_bypass_reason: None,
    }
}

pub fn compute_peq_auto_preamp_db(peq: &ParametricEqPreset) -> f32 {
    let norm = peq.normalized();
    let mut freqs = Vec::with_capacity(160 + norm.bands.len());
    let log_min = 20.0_f64.ln();
    let log_max = 20_000.0_f64.ln();
    for i in 0..160 {
        let t = i as f64 / 159.0;
        freqs.push((log_min + t * (log_max - log_min)).exp() as f32);
    }
    for band in &norm.bands {
        if band.gain_db.abs() >= 1e-4 {
            freqs.push(band.freq_hz);
        }
    }
    let max_peak = evaluate_peq_curve(&norm, &freqs)
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(0.0_f32, f32::max);
    if max_peak <= 0.0 {
        return 0.0;
    }
    let stepped = -((max_peak * 10.0).ceil() / 10.0);
    let clamped = stepped.clamp(-12.0, 0.0);
    if clamped == 0.0 { 0.0 } else { clamped }
}

fn format_freq_hz(freq: f32) -> String {
    if (freq - freq.round()).abs() < 0.05 {
        format!("{:.0}", freq.round())
    } else {
        format!("{freq:.1}")
    }
}

fn clean_zero(val: f32) -> f32 {
    if val.abs() < 0.05 { 0.0 } else { val }
}

fn format_filter_type(ft: PeqFilterType) -> &'static str {
    match ft {
        PeqFilterType::Pk => "PK",
        PeqFilterType::Lsc => "LSC",
        PeqFilterType::Hsc => "HSC",
    }
}

fn crossfeed_params(mode: CrossfeedMode) -> Option<(&'static str, f32, f32, f32)> {
    match mode {
        CrossfeedMode::Off => None,
        CrossfeedMode::Light => Some(("Light", 650.0, 0.25, -9.5)),
        CrossfeedMode::Studio => Some(("Studio", 700.0, 0.26, -4.5)),
        CrossfeedMode::Warm => Some(("Warm", 600.0, 0.30, -3.0)),
    }
}

pub fn render_dsp_config(
    settings: &SoftwareDspSettings,
    output: OutputTarget,
    optical_active: bool,
) -> String {
    render_dsp_config_with_context(settings, output, optical_active, true)
}

pub fn render_dsp_config_with_context(
    settings: &SoftwareDspSettings,
    output: OutputTarget,
    optical_active: bool,
    crossfeed_allowed: bool,
) -> String {
    let norm = settings.clone().normalized();
    if !norm.enabled {
        return "# G6 Renovation DSP disabled\n".to_string();
    }

    let mut out = String::from("# Generated by G6 Renovation - do not edit manually\n");
    let mut wrote_block = false;

    if norm.optical_volume_enabled && optical_active {
        wrote_block = true;
        out.push_str("\n# Optical software volume\n");
        if norm.optical_volume_muted {
            out.push_str(&format!("Preamp: {OPTICAL_MUTE_DB:.1} dB\n"));
        } else {
            out.push_str(&format!("Preamp: {:.1} dB\n", clean_zero(norm.optical_volume_db)));
        }
    }

    let out_peq = norm.peq_for(output);
    if out_peq.enabled {
        wrote_block = true;
        out.push_str("\n# 10-band Parametric EQ\n");
        out.push_str(&format!("Preamp: {:.1} dB\n", clean_zero(out_peq.peq.preamp)));
        for (idx, band) in out_peq.peq.bands.iter().take(PEQ_BAND_COUNT).enumerate() {
            let state = if band.gain_db.abs() < 0.05 { "OFF" } else { "ON" };
            out.push_str(&format!(
                "Filter {}: {} {} Fc {} Hz Gain {:.1} dB Q {:.2}\n",
                idx + 1,
                state,
                format_filter_type(band.filter_type),
                format_freq_hz(band.freq_hz),
                clean_zero(band.gain_db),
                band.q
            ));
        }
    }

    if output == OutputTarget::Headphones && crossfeed_allowed {
        if let Some((label, fc_hz, delay_ms, feed_db)) = crossfeed_params(norm.crossfeed) {
            wrote_block = true;
            let cross_raw = 10_f64.powf(f64::from(feed_db) / 20.0);
            let direct_gain = 1.0 / (1.0 + cross_raw);
            let cross_gain = cross_raw * direct_gain;
            out.push_str(&format!(
                "\n# BS2B Crossfeed {label}: {fc_hz:.0} Hz, {feed_db:.1} dB, {delay_ms:.2} ms\n"
            ));
            out.push_str("Copy: XLC=R XRC=L\n");
            out.push_str("Channel: XLC XRC\n");
            out.push_str(&format!("Delay: {delay_ms:.2} ms\n"));
            out.push_str(&format!("Filter: ON LP Fc {fc_hz:.0} Hz\n"));
            out.push_str("Channel: all\n");
            out.push_str(&format!(
                "Copy: L={direct_gain:.3}*L+{cross_gain:.3}*XLC R={direct_gain:.3}*R+{cross_gain:.3}*XRC\n"
            ));
        }
    }

    if !wrote_block {
        return "# G6 Renovation DSP idle\n".to_string();
    }
    out
}

pub fn write_active_dsp_atomic(active_dsp_path: &Path, content: &str) -> Result<(), ApoError> {
    let _ = validate_path(active_dsp_path)?;
    if let Some(parent) = active_dsp_path.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            let mapped = map_io_err(err);
            if mapped != ApoError::PermissionDenied || !active_dsp_path.is_file() {
                return Err(mapped);
            }
        }
    }
    let tmp = active_dsp_path.with_extension("txt.tmp");
    match fs::write(&tmp, content.as_bytes()) {
        Ok(()) => {
            if let Err(err) = fs::rename(&tmp, active_dsp_path) {
                let _ = fs::remove_file(&tmp);
                let mapped = map_io_err(err);
                if mapped == ApoError::PermissionDenied && active_dsp_path.is_file() {
                    return fs::write(active_dsp_path, content.as_bytes()).map_err(map_io_err);
                }
                return Err(mapped);
            }
            Ok(())
        }
        Err(err) => {
            let mapped = map_io_err(err);
            // Fall back to direct overwrite when the directory blocks creating a sibling .tmp file
            // but the active DSP file itself is writable.
            if mapped == ApoError::PermissionDenied && active_dsp_path.is_file() {
                return fs::write(active_dsp_path, content.as_bytes()).map_err(map_io_err);
            }
            Err(mapped)
        }
    }
}

pub fn connect_apo_files(config_path: &Path, active_dsp_path: &Path) -> Result<bool, ApoError> {
    let legacy = legacy_appdata_dsp_path();
    connect_apo_files_with_legacy(config_path, active_dsp_path, Some(&legacy))
}

pub fn connect_apo_files_with_legacy(
    config_path: &Path,
    active_dsp_path: &Path,
    legacy_path: Option<&Path>,
) -> Result<bool, ApoError> {
    let _ = validate_path(config_path)?;
    let _ = validate_path(active_dsp_path)?;
    if !config_path.is_file() {
        return Err(ApoError::NotInstalled);
    }
    if !active_dsp_path.is_file() {
        write_active_dsp_atomic(active_dsp_path, "# G6 Renovation DSP idle\n")?;
    }
    let backup_path = backup_path_for(config_path);
    let mut backup_created = false;
    if !backup_path.exists() {
        fs::copy(config_path, &backup_path).map_err(map_io_err)?;
        backup_created = true;
    }
    let raw = fs::read_to_string(config_path).map_err(map_io_err)?;
    let next = replace_legacy_or_add_include_for(&raw, config_path, active_dsp_path, legacy_path);
    if next != raw {
        fs::write(config_path, next.as_bytes()).map_err(map_io_err)?;
    }
    if let Some(legacy) = legacy_path {
        if normalize_path_key(&legacy.to_string_lossy())
            != normalize_path_key(&active_dsp_path.to_string_lossy())
        {
            let _ = fs::remove_file(legacy);
        }
    }
    Ok(backup_created)
}

pub fn disconnect_apo_files(config_path: &Path, active_dsp_path: &Path) -> Result<(), ApoError> {
    let legacy = legacy_appdata_dsp_path();
    disconnect_apo_files_with_legacy(config_path, active_dsp_path, Some(&legacy))
}

pub fn disconnect_apo_files_with_legacy(
    config_path: &Path,
    active_dsp_path: &Path,
    legacy_path: Option<&Path>,
) -> Result<(), ApoError> {
    let _ = validate_path(config_path)?;
    let _ = validate_path(active_dsp_path)?;
    if config_path.is_file() {
        let raw = fs::read_to_string(config_path).map_err(map_io_err)?;
        let mut next = remove_include_lines_for(&raw, config_path, active_dsp_path);
        if let Some(legacy) = legacy_path {
            next = remove_include_lines_for(&next, config_path, legacy);
        }
        if next != raw {
            fs::write(config_path, next.as_bytes()).map_err(map_io_err)?;
        }
    }
    if let Some(legacy) = legacy_path {
        if normalize_path_key(&legacy.to_string_lossy())
            != normalize_path_key(&active_dsp_path.to_string_lossy())
        {
            let _ = fs::remove_file(legacy);
        }
    }
    if active_dsp_path.is_file() || active_dsp_path.parent().is_some_and(Path::is_dir) {
        write_active_dsp_atomic(active_dsp_path, "# G6 Renovation DSP disconnected\n")?;
    }
    Ok(())
}

/// Transparently migrate a legacy `%APPDATA%\G6Renovation\dsp-active.txt` Include line in
/// `config.txt` to the AudioSrv-readable `g6-renovation-dsp.txt` path inside Equalizer APO's
/// config directory without prompting UAC on startup.
pub fn migrate_legacy_apo_include_if_needed(
    config_path: &Path,
    active_dsp_path: &Path,
    legacy_path: &Path,
) -> bool {
    if !config_path.is_file() {
        return false;
    }
    if normalize_path_key(&active_dsp_path.to_string_lossy())
        == normalize_path_key(&legacy_path.to_string_lossy())
    {
        return false;
    }
    let Ok(raw) = fs::read_to_string(config_path) else {
        return false;
    };
    if !config_has_include_for(&raw, config_path, legacy_path) {
        return false;
    }
    if !active_dsp_path.is_file()
        && write_active_dsp_atomic(active_dsp_path, "# G6 Renovation DSP idle\n").is_err()
    {
        return false;
    }
    let migrated =
        replace_legacy_or_add_include_for(&raw, config_path, active_dsp_path, Some(legacy_path));
    if migrated != raw && fs::write(config_path, migrated.as_bytes()).is_err() {
        return false;
    }
    let _ = fs::remove_file(legacy_path);
    true
}

pub fn connect_apo_with_uac_fallback(
    config_path: &Path,
    active_dsp_path: &Path,
) -> Result<bool, ApoError> {
    match connect_apo_files(config_path, active_dsp_path) {
        Err(ApoError::PermissionDenied) => {
            let bak_existed = backup_path_for(config_path).is_file();
            let legacy = legacy_appdata_dsp_path();
            run_elevated_apo_action(config_path, active_dsp_path, Some(&legacy), true)?;
            let _ = fs::remove_file(&legacy);
            Ok(!bak_existed && backup_path_for(config_path).is_file())
        }
        other => other,
    }
}

pub fn disconnect_apo_with_uac_fallback(
    config_path: &Path,
    active_dsp_path: &Path,
) -> Result<(), ApoError> {
    match disconnect_apo_files(config_path, active_dsp_path) {
        Err(ApoError::PermissionDenied) => {
            let legacy = legacy_appdata_dsp_path();
            run_elevated_apo_action(config_path, active_dsp_path, Some(&legacy), false)?;
            let _ = fs::remove_file(&legacy);
            let _ = write_active_dsp_atomic(active_dsp_path, "# G6 Renovation DSP disconnected\n");
            Ok(())
        }
        other => other,
    }
}

#[cfg(windows)]
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3F) as usize] as char } else { '=' });
    }
    out
}

#[cfg(windows)]
fn ps_utf8_b64_expr(s: &str) -> String {
    let b64 = encode_base64(s.as_bytes());
    format!("[System.Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{b64}'))")
}

#[cfg(windows)]
fn resolve_powershell_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

#[cfg(windows)]
fn build_elevated_ps_script(
    config_path: &str,
    active_dsp_path: &str,
    legacy_path: Option<&str>,
    connect: bool,
) -> String {
    let cfg_p = Path::new(config_path);
    let dsp_p = Path::new(active_dsp_path);
    let cfg = ps_utf8_b64_expr(config_path);
    let dsp = ps_utf8_b64_expr(active_dsp_path);
    let inc_target = ps_utf8_b64_expr(&include_directive_target(cfg_p, dsp_p));
    let bak = ps_utf8_b64_expr(&backup_path_for(cfg_p).to_string_lossy());
    let active_keys_expr = include_match_keys(cfg_p, dsp_p)
        .into_iter()
        .map(|k| ps_utf8_b64_expr(&k))
        .collect::<Vec<_>>()
        .join(",");
    let legacy_keys_expr = legacy_path
        .map(|lp| {
            include_match_keys(cfg_p, Path::new(lp))
                .into_iter()
                .map(|k| ps_utf8_b64_expr(&k))
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();

    if connect {
        format!(
            "$ErrorActionPreference='Stop';$cfg={cfg};$bak={bak};$dsp={dsp};$inc=('Include: '+{inc_target});\
$activeKeys=@({active_keys_expr});$legacyKeys=@({legacy_keys_expr});\
if(-not (Test-Path -LiteralPath $cfg)){{exit 2}};\
if(-not (Test-Path -LiteralPath $dsp)){{$d=Split-Path -Parent $dsp;if($d -and -not (Test-Path -LiteralPath $d)){{[void](New-Item -ItemType Directory -Force -Path $d)}};[System.IO.File]::WriteAllText($dsp,\"# G6 Renovation DSP idle`n\",(New-Object System.Text.UTF8Encoding($false)))}};\
& icacls.exe $dsp /grant '*S-1-5-32-545:(M)' | Out-Null;\
if(-not (Test-Path -LiteralPath $bak)){{Copy-Item -LiteralPath $cfg -Destination $bak -Force}};\
$bytes=[System.IO.File]::ReadAllBytes($cfg);\
$bom=($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF);\
$off=if($bom){{3}}else{{0}};\
$body=[System.Text.Encoding]::UTF8.GetString($bytes,$off,$bytes.Length-$off);\
$nl=if($body.Contains(\"`r`n\")){{\"`r`n\"}}else{{\"`n\"}};\
$trail=$body.EndsWith(\"`n\");\
$kept=New-Object System.Collections.Generic.List[string];$has=$false;\
if($body.Length -gt 0){{\
foreach($line in ($body -split \"\\r?\\n\")){{$t=$line.TrimStart([char]0xFEFF).Trim();if($t -match '^(?i)Include\\s*:\\s*(.+)$'){{$p=$matches[1].Trim().Trim('\"').TrimEnd('\\','/').Replace('/','\\').ToLowerInvariant();if($activeKeys -contains $p){{$has=$true}}}}}};\
$inserted=$has;\
foreach($line in ($body -split \"\\r?\\n\")){{$t=$line.TrimStart([char]0xFEFF).Trim();if($t -match '^(?i)Include\\s*:\\s*(.+)$'){{$p=$matches[1].Trim().Trim('\"').TrimEnd('\\','/').Replace('/','\\').ToLowerInvariant();if($legacyKeys -contains $p){{if(-not $inserted){{[void]$kept.Add($inc);$inserted=$true}};continue}}}};[void]$kept.Add($line)}};\
if($kept.Count -gt 0 -and $kept[$kept.Count-1] -eq '' -and $trail){{$kept.RemoveAt($kept.Count-1)}};\
$has=$inserted}};\
if(-not $has){{[void]$kept.Add($inc);$trail=$true}};\
$out=($kept -join $nl);if($trail -and $kept.Count -gt 0){{$out+=$nl}};\
[System.IO.File]::WriteAllText($cfg,$out,(New-Object System.Text.UTF8Encoding($bom)))"
        )
    } else {
        let mut all_keys = include_match_keys(cfg_p, dsp_p);
        if let Some(lp) = legacy_path {
            for k in include_match_keys(cfg_p, Path::new(lp)) {
                if !all_keys.contains(&k) {
                    all_keys.push(k);
                }
            }
        }
        let all_keys_expr = all_keys
            .into_iter()
            .map(|k| ps_utf8_b64_expr(&k))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "$ErrorActionPreference='Stop';$cfg={cfg};$dsp={dsp};$dropKeys=@({all_keys_expr});\
if(-not (Test-Path -LiteralPath $cfg)){{exit 0}};\
$bytes=[System.IO.File]::ReadAllBytes($cfg);\
$bom=($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF);\
$off=if($bom){{3}}else{{0}};\
$body=[System.Text.Encoding]::UTF8.GetString($bytes,$off,$bytes.Length-$off);\
$nl=if($body.Contains(\"`r`n\")){{\"`r`n\"}}else{{\"`n\"}};\
$trail=$body.EndsWith(\"`n\");\
$kept=New-Object System.Collections.Generic.List[string];\
if($body.Length -gt 0){{\
foreach($line in ($body -split \"\\r?\\n\")){{$t=$line.TrimStart([char]0xFEFF).Trim();$drop=$false;if($t -match '^(?i)Include\\s*:\\s*(.+)$'){{$p=$matches[1].Trim().Trim('\"').TrimEnd('\\','/').Replace('/','\\').ToLowerInvariant();if($dropKeys -contains $p){{$drop=$true}}}};if(-not $drop){{[void]$kept.Add($line)}}}};\
if($kept.Count -gt 0 -and $kept[$kept.Count-1] -eq '' -and $trail){{$kept.RemoveAt($kept.Count-1)}}}};\
$out=($kept -join $nl);if($trail -and $kept.Count -gt 0){{$out+=$nl}};\
[System.IO.File]::WriteAllText($cfg,$out,(New-Object System.Text.UTF8Encoding($bom)));\
if(Test-Path -LiteralPath $dsp){{[System.IO.File]::WriteAllText($dsp,\"# G6 Renovation DSP disconnected`n\",(New-Object System.Text.UTF8Encoding($false)))}}"
        )
    }
}

#[cfg(windows)]
fn run_elevated_apo_action(
    config_path: &Path,
    active_dsp_path: &Path,
    legacy_path: Option<&Path>,
    connect: bool,
) -> Result<(), ApoError> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let cfg = validate_path(config_path)?;
    let dsp = validate_path(active_dsp_path)?;
    let legacy_str = match legacy_path {
        Some(lp) => Some(validate_path(lp)?),
        None => None,
    };
    let script = build_elevated_ps_script(&cfg, &dsp, legacy_str.as_deref(), connect);
    let utf16_bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let encoded = encode_base64(&utf16_bytes);
    let params = format!("-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -EncodedCommand {encoded}");
    let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
    let ps_path_w: Vec<u16> = resolve_powershell_path()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(ps_path_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };

    unsafe {
        if let Err(err) = ShellExecuteExW(&mut info) {
            if err.code() == ERROR_CANCELLED.to_hresult() || (err.code().0 as u32 & 0xFFFF) == 1223 {
                return Err(ApoError::UacCancelled);
            }
            return Err(ApoError::Io(err.to_string()));
        }
        if info.hProcess.is_invalid() {
            return Err(ApoError::Io("Elevated process handle unavailable".into()));
        }
        let _ = WaitForSingleObject(info.hProcess, INFINITE);
        let mut exit_code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut exit_code);
        let _ = CloseHandle(info.hProcess);
        if exit_code != 0 {
            return Err(ApoError::Io(format!("Elevated APO helper exited with code {exit_code}")));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn run_elevated_apo_action(
    _config_path: &Path,
    _active_dsp_path: &Path,
    _legacy_path: Option<&Path>,
    _connect: bool,
) -> Result<(), ApoError> {
    Err(ApoError::PermissionDenied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("g6-apo-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_include_line_idempotency_spaces_bom_and_removal() {
        let dsp_path = PathBuf::from(r"C:\Users\Alex Doe\AppData\Roaming\G6Renovation\dsp-active.txt");
        let existing = "\u{feff}Preamp: -1 dB\r\nDevice: all\r\n";
        assert!(!config_has_include(existing, &dsp_path));

        let added = add_include_line(existing, &dsp_path);
        assert!(added.contains(r"Include: C:\Users\Alex Doe\AppData\Roaming\G6Renovation\dsp-active.txt"));
        assert!(!added.contains('"'), "Include path must not be quoted");
        assert!(added.contains("\r\n"), "Should preserve CRLF line endings");
        assert!(config_has_include(&added, &dsp_path));

        // Idempotent second add
        let added_again = add_include_line(&added, &dsp_path);
        assert_eq!(added_again, added);

        // Case-insensitive match & quoted legacy cleanup
        let mixed = "\u{feff}Preamp: -1 dB\r\ninclude: \"c:\\users\\alex doe\\appdata\\roaming\\g6renovation\\dsp-active.txt\"\r\nInclude: other.txt\r\n";
        assert!(config_has_include(mixed, &dsp_path));
        let cleaned = remove_include_lines(mixed, &dsp_path);
        assert!(!config_has_include(&cleaned, &dsp_path));
        assert!(cleaned.contains("Preamp: -1 dB"));
        assert!(cleaned.contains("Include: other.txt"));
    }

    #[test]
    fn test_connect_creates_backup_once_and_disconnect_preserves_backup() {
        let dir = unique_temp_dir("connect");
        let cfg = dir.join("config.txt");
        let bak = dir.join("config.txt.bak");
        let dsp = dir.join("user data").join("dsp-active.txt");
        fs::write(&cfg, "Preamp: 0 dB\n").unwrap();

        let created = connect_apo_files(&cfg, &dsp).unwrap();
        assert!(created);
        assert!(bak.is_file());
        assert!(dsp.is_file());
        assert_eq!(fs::read_to_string(&bak).unwrap(), "Preamp: 0 dB\n");

        let status = detect_apo_status(&cfg, &dsp, &SoftwareDspSettings::default(), false);
        assert!(status.apo_installed);
        assert!(status.apo_connected);
        assert!(status.backup_exists);

        // Reconnect must never overwrite the original backup
        fs::write(&cfg, "Preamp: -2 dB\n").unwrap();
        let created_second = connect_apo_files(&cfg, &dsp).unwrap();
        assert!(!created_second);
        assert_eq!(fs::read_to_string(&bak).unwrap(), "Preamp: 0 dB\n");

        // Disconnect removes Include: and keeps backup, clears dsp-active.txt
        disconnect_apo_files(&cfg, &dsp).unwrap();
        let after = fs::read_to_string(&cfg).unwrap();
        assert!(!config_has_include(&after, &dsp));
        assert!(after.contains("Preamp: -2 dB"));
        assert!(bak.is_file());
        assert!(!fs::read_to_string(&dsp).unwrap().contains("Filter "));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_render_dsp_config_hd560s_crossfeed_and_optical_volume() {
        let mut settings = SoftwareDspSettings::default();
        assert!(!settings.peq_enabled);
        assert!(!settings.peq_for(OutputTarget::Headphones).enabled);
        assert!(!render_dsp_config(&settings, OutputTarget::Headphones, false).contains("Filter "));

        settings.enabled = true;
        settings.peq_enabled = true;
        settings.headphones_peq = Some(OutputPeqState {
            enabled: true,
            peq: default_peq_preset(),
        });
        settings.crossfeed = CrossfeedMode::Studio;
        settings.optical_volume_enabled = true;
        settings.optical_volume_db = -12.5;

        // Headphones: PEQ + BS2B crossfeed, NO optical Preamp
        let hp_txt = render_dsp_config(&settings, OutputTarget::Headphones, false);
        assert!(hp_txt.contains("Preamp: -5.4 dB"));
        assert!(hp_txt.contains("Filter 1: ON PK Fc 53 Hz Gain -2.6 dB Q 1.00"));
        assert!(hp_txt.contains("Filter 2: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.71"));
        assert!(hp_txt.contains("Filter 10: ON HSC Fc 10000 Hz Gain 4.1 dB Q 0.71"));
        assert!(hp_txt.contains("Copy: XLC=R XRC=L"));
        assert!(hp_txt.contains("Delay: 0.26 ms"));
        assert!(hp_txt.contains("Filter: ON LP Fc 700 Hz"));
        assert!(!hp_txt.contains("Preamp: -12.5 dB"));

        // Headphones when crossfeed disallowed (e.g. 5.1/7.1 or SBX Surround): crossfeed omitted
        let hp_no_xf = render_dsp_config_with_context(&settings, OutputTarget::Headphones, false, false);
        assert!(!hp_no_xf.contains("Copy: XLC=R XRC=L"));

        // Speakers + Optical: optical Preamp ON, BS2B crossfeed auto-bypassed
        let spk_opt_txt = render_dsp_config(&settings, OutputTarget::Speakers, true);
        assert!(spk_opt_txt.contains("Preamp: -12.5 dB"));
        assert!(!spk_opt_txt.contains("Copy: XLC=R XRC=L"));
        assert!(!spk_opt_txt.contains("Delay:"));

        // Optical muted -> complete silence Preamp
        settings.optical_volume_muted = true;
        let muted_txt = render_dsp_config(&settings, OutputTarget::Speakers, true);
        assert!(muted_txt.contains("Preamp: -150.0 dB"));
        assert!(!muted_txt.contains("Preamp: -12.5 dB"));

        // Tiny negative preamp must render 0.0 dB (never -0.0 dB)
        settings.optical_volume_muted = false;
        settings.optical_volume_db = -0.04;
        let near_zero_txt = render_dsp_config(&settings, OutputTarget::Speakers, true);
        assert!(near_zero_txt.contains("Preamp: 0.0 dB"));
        assert!(!near_zero_txt.contains("-0.0 dB"));
    }

    #[test]
    fn test_peq_auto_preamp_and_normalization_clamp_edges() {
        let mut peq = default_peq_preset();
        let auto = compute_peq_auto_preamp_db(&peq);
        assert!(auto <= -5.0 && auto >= -6.0, "got {auto}");

        peq.bands[0] = PeqBand {
            filter_type: PeqFilterType::Pk,
            freq_hz: f32::NAN,
            gain_db: 24.0,
            q: 0.01,
        };
        let norm = SoftwareDspSettings {
            optical_volume_db: -99.0,
            peq,
            ..Default::default()
        }
        .normalized();
        assert_eq!(norm.optical_volume_db, OPTICAL_VOL_MIN_DB);
        assert_eq!(norm.peq.bands[0].freq_hz, 1000.0);
        assert_eq!(norm.peq.bands[0].gain_db, 12.0);
        assert_eq!(norm.peq.bands[0].q, 0.1);
        assert_eq!(norm.peq.bands.len(), 10);
    }

    #[test]
    fn test_optical_software_volume_truth_table() {
        let mut s = SoftwareDspSettings::default();
        assert!(!is_optical_software_volume_active(true, &s, true));
        s.enabled = true;
        assert!(!is_optical_software_volume_active(true, &s, true));
        s.optical_volume_enabled = true;
        assert!(!is_optical_software_volume_active(false, &s, true));
        assert!(!is_optical_software_volume_active(true, &s, false));
        assert!(is_optical_software_volume_active(true, &s, true));
    }

    #[cfg(windows)]
    #[test]
    fn test_elevated_script_base64_bom_empty_and_unicode_quotes() {
        assert_eq!(encode_base64(b"G6"), "RzY=");
        let ps = resolve_powershell_path();
        assert!(ps.is_absolute() && ps.ends_with(r"System32\WindowsPowerShell\v1.0\powershell.exe"));

        let dir = unique_temp_dir("ps-script");
        let cfg = dir.join("config.txt");
        let dsp = dir.join("O\u{2019}Brien's data").join("dsp-active.txt");
        let run_ps = |connect: bool| {
            let script = build_elevated_ps_script(
                &cfg.to_string_lossy(),
                &dsp.to_string_lossy(),
                None,
                connect,
            );
            let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let b64 = encode_base64(&utf16);
            let status = std::process::Command::new(&ps)
                .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &b64])
                .status()
                .expect("run powershell");
            assert!(status.success(), "ps exit: {status}");
        };

        // 1. No-BOM CRLF file with Unicode smart quote path
        fs::write(&cfg, "Preamp: 0 dB\r\n").unwrap();
        run_ps(true);
        let bytes = fs::read(&cfg).unwrap();
        assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "must not inject BOM");
        let after_connect = String::from_utf8(bytes).unwrap();
        assert!(after_connect.starts_with("Preamp: 0 dB\r\n"));
        assert!(config_has_include(&after_connect, &dsp));

        run_ps(false);
        let bytes = fs::read(&cfg).unwrap();
        assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(String::from_utf8(bytes).unwrap(), "Preamp: 0 dB\r\n");

        // 2. Empty file disconnect must not throw
        fs::write(&cfg, "").unwrap();
        run_ps(false);
        assert_eq!(fs::read(&cfg).unwrap(), b"");

        // 3. BOM file preserves BOM and first character on disconnect
        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice(b"Preamp: -1 dB\n");
        fs::write(&cfg, &with_bom).unwrap();
        run_ps(true);
        assert!(fs::read(&cfg).unwrap().starts_with(&[0xEF, 0xBB, 0xBF]));
        run_ps(false);
        assert_eq!(fs::read(&cfg).unwrap(), with_bom);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_same_dir_relative_include_and_legacy_appdata_migration() {
        let dir = unique_temp_dir("migrate");
        let cfg = dir.join("config.txt");
        let bak = dir.join("config.txt.bak");
        let dsp = dir.join(ACTIVE_DSP_FILENAME);
        let legacy_dir = dir.join("legacy-appdata");
        fs::create_dir_all(&legacy_dir).unwrap();
        let legacy = legacy_dir.join("dsp-active.txt");

        fs::write(&bak, "Preamp: -6 dB\n").unwrap();
        fs::write(&legacy, "# old\n").unwrap();
        fs::write(
            &cfg,
            format!("Include: {}\r\n", legacy.to_string_lossy()),
        )
        .unwrap();

        // Migration replaces legacy Include with relative g6-renovation-dsp.txt, deletes legacy file, keeps .bak
        assert!(migrate_legacy_apo_include_if_needed(&cfg, &dsp, &legacy));
        assert!(!legacy.exists());
        assert!(dsp.is_file());
        let after = fs::read_to_string(&cfg).unwrap();
        assert_eq!(after, "Include: g6-renovation-dsp.txt\r\n");
        assert!(config_has_include_for(&after, &cfg, &dsp));
        assert_eq!(fs::read_to_string(&bak).unwrap(), "Preamp: -6 dB\n");

        // Second migration is a no-op
        assert!(!migrate_legacy_apo_include_if_needed(&cfg, &dsp, &legacy));

        // Full-path Include also matches same-dir detect/remove
        let full_inc = format!("Include: {}\n", dsp.to_string_lossy());
        assert!(config_has_include_for(&full_inc, &cfg, &dsp));
        assert_eq!(remove_include_lines_for(&full_inc, &cfg, &dsp), "");

        // Disconnect strips relative Include cleanly
        disconnect_apo_files_with_legacy(&cfg, &dsp, Some(&legacy)).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "");
        assert!(bak.is_file());

        // In-place replacement preserves Device: scoping and drops duplicate legacy lines
        let scoped = format!(
            "\u{feff}Device: G6\r\nInclude: {}\r\nInclude: {}\r\nDevice: Other\r\nPreamp: -2 dB\r\n",
            legacy.to_string_lossy(),
            legacy.to_string_lossy()
        );
        let replaced = replace_legacy_or_add_include_for(&scoped, &cfg, &dsp, Some(&legacy));
        assert_eq!(
            replaced,
            "\u{feff}Device: G6\r\nInclude: g6-renovation-dsp.txt\r\nDevice: Other\r\nPreamp: -2 dB\r\n"
        );

        // BOM-only config.txt must not gain a leading blank line after BOM
        let bom_only = format!("\u{feff}Include: {}\r\n", legacy.to_string_lossy());
        assert_eq!(
            replace_legacy_or_add_include_for(&bom_only, &cfg, &dsp, Some(&legacy)),
            "\u{feff}Include: g6-renovation-dsp.txt\r\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_per_output_peq_isolation_legacy_migration_and_geq10_to_peq() {
        // Legacy JSON without headphonesPeq / speakersPeq migrates into headphonesPeq
        let legacy_json = r#"{"enabled":true,"peqEnabled":true,"peq":{"preamp":-3.0,"bands":[]},"crossfeed":"off","opticalVolumeEnabled":false,"opticalVolumeDb":0.0,"opticalVolumeMuted":false}"#;
        let mut settings: SoftwareDspSettings = serde_json::from_str(legacy_json)
            .unwrap();
        settings = settings.normalized();
        assert!(settings.peq_for(OutputTarget::Headphones).enabled);
        assert_eq!(settings.peq_for(OutputTarget::Headphones).peq.preamp, -3.0);
        assert!(!settings.peq_for(OutputTarget::Speakers).enabled);

        // Speakers render has NO headphone PEQ filters when speakers PEQ is disabled
        let hp_txt = render_dsp_config(&settings, OutputTarget::Headphones, false);
        assert!(hp_txt.contains("# 10-band Parametric EQ"));
        let spk_txt = render_dsp_config(&settings, OutputTarget::Speakers, true);
        assert!(!spk_txt.contains("# 10-band Parametric EQ"));

        // Convert 10-band GEQ into PK PEQ preset and assign to Speakers independently
        let geq = crate::protocol::EqState {
            enabled: true,
            preamp: -2.5,
            bands: [1.0, 0.5, 0.0, -1.0, 0.0, 1.5, 2.0, 1.0, 0.5, 0.0],
        };
        let converted = geq10_to_peq(&geq);
        assert_eq!(converted.preamp, -2.5);
        assert_eq!(converted.bands.len(), 10);
        assert_eq!(converted.bands[0].filter_type, PeqFilterType::Pk);
        assert!((converted.bands[5].gain_db - 1.5).abs() < 0.01);
        assert!((converted.bands[0].q - 1.41).abs() < 0.01);

        settings.peq_for_mut(OutputTarget::Speakers).enabled = true;
        settings.peq_for_mut(OutputTarget::Speakers).peq = converted;
        settings.sync_active_peq_mirror(OutputTarget::Speakers);
        assert_eq!(settings.peq.preamp, -2.5);
        assert_eq!(settings.peq_for(OutputTarget::Headphones).peq.preamp, -3.0);
    }
}
