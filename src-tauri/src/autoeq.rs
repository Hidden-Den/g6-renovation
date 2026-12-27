//! Offline AutoEQ catalog, RBJ biquad math, and read-only AutoEQ / Peace `.txt` parser.

use crate::autoeq_data::AUTOEQ_CATALOG_SPECS;
use crate::protocol::{clamp_eq_gain_db, EqState, EQ_BAND_COUNT, EQ_BAND_FREQUENCIES};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::fs;
use std::path::Path;

pub const MAX_TXT_IMPORT_BYTES: usize = 256 * 1024;
const BIQUAD_SAMPLE_RATE: f64 = 96_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeqFilterType {
    #[serde(rename = "PK")]
    Pk,
    #[serde(rename = "LSC")]
    Lsc,
    #[serde(rename = "HSC")]
    Hsc,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeqBand {
    pub filter_type: PeqFilterType,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl PeqBand {
    pub fn normalized(&self) -> Self {
        let freq_hz = if self.freq_hz.is_finite() {
            self.freq_hz.clamp(20.0, 20_000.0)
        } else {
            1000.0
        };
        let gain_db = if self.gain_db.is_finite() {
            self.gain_db.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        let q = if self.q.is_finite() {
            self.q.clamp(0.1, 10.0)
        } else {
            1.0
        };
        Self {
            filter_type: self.filter_type,
            freq_hz,
            gain_db,
            q,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParametricEqPreset {
    pub preamp: f32,
    pub bands: Vec<PeqBand>,
}

impl ParametricEqPreset {
    pub fn normalized(&self) -> Self {
        let preamp = if self.preamp.is_finite() {
            self.preamp.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        Self {
            preamp,
            bands: self.bands.iter().map(PeqBand::normalized).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoEqFormFactor {
    OpenBack,
    ClosedBack,
    Iem,
    Wireless,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEqEntry {
    pub id: String,
    pub brand: String,
    pub model: String,
    pub name: String,
    pub form_factor: AutoEqFormFactor,
    pub source: String,
    pub parametric_eq: ParametricEqPreset,
    pub eq: EqState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxtEqFormat {
    Peq,
    GraphicEq,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TxtEqImportPreview {
    pub name: String,
    pub format: TxtEqFormat,
    pub filter_count: usize,
    pub parametric_eq: Option<ParametricEqPreset>,
    pub eq: EqState,
}

/// Evaluate a single RBJ biquad filter magnitude response in dB at `freq_hz`.
pub fn biquad_magnitude_db(band: &PeqBand, freq_hz: f32) -> f32 {
    if band.gain_db.abs() < 1e-4 {
        return 0.0;
    }
    let b = band.normalized();
    let fc = f64::from(b.freq_hz);
    let f = f64::from(freq_hz.clamp(10.0, 24_000.0));
    let q = f64::from(b.q);
    let a = 10_f64.powf(f64::from(b.gain_db) / 40.0);
    let w0 = 2.0 * PI * fc / BIQUAD_SAMPLE_RATE;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * q);
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

    let (b0, b1, b2, a0, a1, a2) = match b.filter_type {
        PeqFilterType::Pk => (
            1.0 + alpha * a,
            -2.0 * cos_w0,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos_w0,
            1.0 - alpha / a,
        ),
        PeqFilterType::Lsc => (
            a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0),
            a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha),
            (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0),
            (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha,
        ),
        PeqFilterType::Hsc => (
            a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0),
            a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha),
            (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha,
            2.0 * ((a - 1.0) - (a + 1.0) * cos_w0),
            (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha,
        ),
    };

    let w = 2.0 * PI * f / BIQUAD_SAMPLE_RATE;
    let cw = w.cos();
    let sw = w.sin();
    let c2w = (2.0 * w).cos();
    let s2w = (2.0 * w).sin();

    let num_re = b0 + b1 * cw + b2 * c2w;
    let num_im = -(b1 * sw + b2 * s2w);
    let den_re = a0 + a1 * cw + a2 * c2w;
    let den_im = -(a1 * sw + a2 * s2w);

    let mag2 = (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im).max(1e-18);
    (10.0 * mag2.max(1e-12).log10()) as f32
}

/// Evaluate total PEQ magnitude response (excluding preamp) at each frequency in `freqs`.
pub fn evaluate_peq_curve(peq: &ParametricEqPreset, freqs: &[f32]) -> Vec<f32> {
    freqs
        .iter()
        .map(|&f| peq.bands.iter().map(|b| biquad_magnitude_db(b, f)).sum())
        .collect()
}

/// Compute anti-clipping preamp (<= 0.0 dB, 0.5 dB step) from 10-band GEQ values.
pub fn compute_auto_preamp_db(bands: &[f32; EQ_BAND_COUNT]) -> f32 {
    let max_boost = bands
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0_f32, f32::max);
    if max_boost <= 0.0 {
        0.0
    } else {
        clamp_eq_gain_db(-max_boost)
    }
}

/// Convert a parametric EQ preset into an adapted 10-band G6 hardware GEQ.
pub fn peq_to_geq_10(peq: &ParametricEqPreset) -> EqState {
    let norm = peq.normalized();
    let freqs: [f32; EQ_BAND_COUNT] = EQ_BAND_FREQUENCIES.map(f32::from);
    let curve = evaluate_peq_curve(&norm, &freqs);
    let mut bands = [0.0_f32; EQ_BAND_COUNT];
    for (i, val) in curve.into_iter().enumerate() {
        bands[i] = clamp_eq_gain_db(val);
    }
    let safe_preamp = clamp_eq_gain_db(norm.preamp).min(compute_auto_preamp_db(&bands));
    EqState {
        enabled: true,
        preamp: safe_preamp,
        bands,
    }
}

pub fn autoeq_catalog() -> Vec<AutoEqEntry> {
    AUTOEQ_CATALOG_SPECS
        .iter()
        .map(|spec| {
            let peq = ParametricEqPreset {
                preamp: spec.preamp,
                bands: spec
                    .bands
                    .iter()
                    .map(|&(filter_type, freq_hz, gain_db, q)| PeqBand {
                        filter_type,
                        freq_hz,
                        gain_db,
                        q,
                    })
                    .collect(),
            }
            .normalized();
            let eq = peq_to_geq_10(&peq);
            AutoEqEntry {
                id: spec.id.to_string(),
                brand: spec.brand.to_string(),
                model: spec.model.to_string(),
                name: format!("{} {}", spec.brand, spec.model),
                form_factor: spec.form_factor,
                source: spec.source.to_string(),
                parametric_eq: peq,
                eq,
            }
        })
        .collect()
}

pub fn find_autoeq_entry(id: &str) -> Option<AutoEqEntry> {
    autoeq_catalog().into_iter().find(|e| e.id == id)
}

fn parse_number_token(raw: &str) -> Option<f32> {
    let normalized = raw.trim().replace(',', ".");
    normalized.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_filter_type(token: &str) -> Option<PeqFilterType> {
    match token.to_ascii_uppercase().as_str() {
        "PK" | "PEQ" => Some(PeqFilterType::Pk),
        "LSC" | "LS" | "LSQ" => Some(PeqFilterType::Lsc),
        "HSC" | "HS" | "HSQ" => Some(PeqFilterType::Hsc),
        _ => None,
    }
}

fn parse_graphic_eq_line(line: &str) -> Option<Vec<(f32, f32)>> {
    let rest = line
        .split_once(':')
        .map(|(k, v)| (k.trim(), v.trim()))
        .filter(|(k, _)| k.eq_ignore_ascii_case("graphiceq"))?
        .1;
    let mut points = Vec::new();
    for pair in rest.split(';') {
        let mut parts = pair.split_whitespace();
        let (Some(f_raw), Some(g_raw)) = (parts.next(), parts.next()) else {
            continue;
        };
        if let (Some(f), Some(g)) = (parse_number_token(f_raw), parse_number_token(g_raw)) {
            if f > 0.0 {
                points.push((f, g));
            }
        }
    }
    if points.is_empty() {
        return None;
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(points)
}

fn interpolate_log_gain(points: &[(f32, f32)], target_hz: f32) -> f32 {
    if points.len() == 1 || target_hz <= points[0].0 {
        return points[0].1;
    }
    let last = points[points.len() - 1];
    if target_hz >= last.0 {
        return last.1;
    }
    let log_t = target_hz.ln();
    for w in points.windows(2) {
        let (f0, g0) = w[0];
        let (f1, g1) = w[1];
        if target_hz >= f0 && target_hz <= f1 {
            let span = (f1.ln() - f0.ln()).max(1e-6);
            let t = (log_t - f0.ln()) / span;
            return g0 + (g1 - g0) * t;
        }
    }
    0.0
}

fn parse_peq_filter_line(line: &str) -> Option<PeqBand> {
    let (prefix, body) = line.split_once(':')?;
    if !prefix.trim().to_ascii_lowercase().starts_with("filter") {
        return None;
    }
    let tokens: Vec<&str> = body.split_whitespace().collect();
    if tokens.len() < 6 || !tokens[0].eq_ignore_ascii_case("ON") {
        return None;
    }
    let filter_type = parse_filter_type(tokens[1])?;
    let mut freq_hz = None;
    let mut gain_db = None;
    let mut q = None;
    let mut i = 2;
    while i + 1 < tokens.len() {
        let key = tokens[i].to_ascii_lowercase();
        let val = tokens[i + 1];
        match key.as_str() {
            "fc" => {
                freq_hz = parse_number_token(val);
                i += 2;
            }
            "gain" => {
                gain_db = parse_number_token(val);
                i += 2;
            }
            "q" => {
                q = parse_number_token(val);
                i += 2;
            }
            _ => i += 1,
        }
    }
    Some(
        PeqBand {
            filter_type,
            freq_hz: freq_hz?,
            gain_db: gain_db?,
            q: q.unwrap_or(0.71),
        }
        .normalized(),
    )
}

/// Strictly read-only parser for AutoEQ / Peace / Equalizer APO `.txt` presets.
pub fn parse_autoeq_txt(name: &str, raw: &str) -> Result<TxtEqImportPreview, String> {
    if raw.len() > MAX_TXT_IMPORT_BYTES {
        return Err("EQ preset file exceeds 256 KiB limit".to_string());
    }
    let cleaned = raw.trim_start_matches('\u{feff}');
    let mut preamp = 0.0_f32;
    let mut preamp_seen = false;
    let mut peq_bands = Vec::new();
    let mut graphic_points: Option<Vec<(f32, f32)>> = None;

    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("preamp") {
                if let Some(num) = v.split_whitespace().next().and_then(parse_number_token) {
                    preamp = num.clamp(-12.0, 12.0);
                    preamp_seen = true;
                }
                continue;
            }
        }
        if graphic_points.is_none() {
            if let Some(pts) = parse_graphic_eq_line(trimmed) {
                graphic_points = Some(pts);
                continue;
            }
        }
        if let Some(band) = parse_peq_filter_line(trimmed) {
            peq_bands.push(band);
        }
    }

    let trimmed_name = name.trim();
    let display_name = if trimmed_name.is_empty() {
        "AutoEQ Preset".to_string()
    } else {
        trimmed_name
            .trim_end_matches(".txt")
            .trim_end_matches(".TXT")
            .trim()
            .to_string()
    };
    let display_name = if display_name.is_empty() {
        "AutoEQ Preset".to_string()
    } else {
        display_name
    };

    if !peq_bands.is_empty() {
        let peq = ParametricEqPreset {
            preamp,
            bands: peq_bands,
        }
        .normalized();
        let eq = peq_to_geq_10(&peq);
        let filter_count = peq.bands.len();
        return Ok(TxtEqImportPreview {
            name: display_name,
            format: TxtEqFormat::Peq,
            filter_count,
            parametric_eq: Some(peq),
            eq,
        });
    }

    if let Some(points) = graphic_points {
        let mut bands = [0.0_f32; EQ_BAND_COUNT];
        for (i, &hz) in EQ_BAND_FREQUENCIES.iter().enumerate() {
            bands[i] = clamp_eq_gain_db(interpolate_log_gain(&points, f32::from(hz)));
        }
        let auto_pre = compute_auto_preamp_db(&bands);
        let final_preamp = if preamp_seen {
            clamp_eq_gain_db(preamp).min(auto_pre)
        } else {
            auto_pre
        };
        return Ok(TxtEqImportPreview {
            name: display_name,
            format: TxtEqFormat::GraphicEq,
            filter_count: points.len(),
            parametric_eq: None,
            eq: EqState {
                enabled: true,
                preamp: final_preamp,
                bands,
            },
        });
    }

    Err("No valid AutoEQ or Peace EQ filters found".to_string())
}

pub fn parse_autoeq_txt_file(path: &Path) -> Result<TxtEqImportPreview, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Selected path is not a file".to_string());
    }
    if meta.len() > MAX_TXT_IMPORT_BYTES as u64 {
        return Err("EQ preset file exceeds 256 KiB limit".to_string());
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("AutoEQ Preset");
    parse_autoeq_txt(stem, &content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_autoeq_catalog_has_28_models_and_exact_hd560s_harman() {
        let catalog = autoeq_catalog();
        assert_eq!(catalog.len(), 28);

        let hd = find_autoeq_entry("sennheiser-hd-560s").expect("HD 560S must exist");
        assert_eq!(hd.source, "oratory1990");
        assert_eq!(hd.parametric_eq.preamp, -5.4);
        assert_eq!(hd.parametric_eq.bands.len(), 10);
        assert_eq!(hd.parametric_eq.bands[0].freq_hz, 53.0);
        assert_eq!(hd.parametric_eq.bands[1].filter_type, PeqFilterType::Lsc);
        assert_eq!(hd.parametric_eq.bands[9].filter_type, PeqFilterType::Hsc);
        assert!(hd.eq.enabled);
        assert!(hd.eq.preamp <= -5.0);
        assert!(hd.eq.bands[0] > 3.0, "sub-bass should be boosted");
        assert!(hd.eq.bands[7] < 0.0, "4 kHz peak should be reduced");
        assert_eq!(compute_auto_preamp_db(&[1.0, 2.5, 5.5, -3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), -5.5);
        assert_eq!(compute_auto_preamp_db(&[-1.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.0);
    }

    #[test]
    fn test_parse_autoeq_peq_and_graphiceq_edge_cases() {
        let peq_txt = "\u{feff}Preamp: -5,4 dB\r\nFilter 1: ON LSC Fc 105 Hz Gain +5,5 dB Q 0,71\r\nFilter 2: OFF PK Fc 500 Hz Gain 8 dB Q 1.0\r\nFilter: ON PK Fc 4420 Hz Gain -3.5 dB Q 3.0\r\nFilter 4: ON HSC Fc 10000 Hz Gain 4.1 dB Q 0.71\r\n";
        let parsed = parse_autoeq_txt("HD560S Custom.txt", peq_txt).unwrap();
        assert_eq!(parsed.name, "HD560S Custom");
        assert_eq!(parsed.format, TxtEqFormat::Peq);
        assert_eq!(parsed.filter_count, 3);
        let peq = parsed.parametric_eq.unwrap();
        assert_eq!(peq.preamp, -5.4);
        assert_eq!(peq.bands[0].gain_db, 5.5);
        assert_eq!(peq.bands[1].freq_hz, 4420.0);
        assert!(parsed.eq.bands[0] > 3.0);

        let geq_txt = "GraphicEQ: 25 4.0; 62 2.0; 125 0.0; 1000 -1.5; 4000 -3.0; 16000 2.0";
        let geq = parse_autoeq_txt("Target.TXT", geq_txt).unwrap();
        assert_eq!(geq.name, "Target");
        assert_eq!(geq.format, TxtEqFormat::GraphicEq);
        assert!(geq.parametric_eq.is_none());
        assert_eq!(geq.eq.bands[1], 2.0);
        assert_eq!(geq.eq.bands[5], -1.5);
        assert_eq!(geq.eq.preamp, -3.5);

        assert!(parse_autoeq_txt("empty", "   \n# comment only").is_err());
        let huge = "a".repeat(MAX_TXT_IMPORT_BYTES + 1);
        assert!(parse_autoeq_txt("huge", &huge).is_err());
    }

    #[test]
    fn test_biquad_identity_and_peak_response() {
        let pk = PeqBand {
            filter_type: PeqFilterType::Pk,
            freq_hz: 1000.0,
            gain_db: 6.0,
            q: 2.0,
        };
        assert!((biquad_magnitude_db(&pk, 1000.0) - 6.0).abs() < 0.05);
        let zero = PeqBand { gain_db: 0.0, ..pk };
        assert_eq!(biquad_magnitude_db(&zero, 1000.0), 0.0);
    }
}
