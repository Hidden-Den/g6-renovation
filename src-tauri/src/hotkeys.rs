//! Configurable global hotkey parser & validation (pure Rust; Win32 registration lives in `system.rs`).

use crate::autoprofiles::HotkeyBindings;
use std::collections::HashSet;

pub const MOD_ALT_FLAG: u32 = 0x0001;
pub const MOD_CTRL_FLAG: u32 = 0x0002;
pub const MOD_SHIFT_FLAG: u32 = 0x0004;
pub const MOD_WIN_FLAG: u32 = 0x0008;
pub const MOD_NOREPEAT_FLAG: u32 = 0x4000;

pub const HOTKEY_ID_OUTPUT: i32 = 1;
pub const HOTKEY_ID_DIRECT: i32 = 2;
pub const HOTKEY_ID_MIC_MUTE: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleOutput,
    ToggleDirect,
    ToggleMicMute,
}

impl HotkeyAction {
    pub fn id(self) -> i32 {
        match self {
            HotkeyAction::ToggleOutput => HOTKEY_ID_OUTPUT,
            HotkeyAction::ToggleDirect => HOTKEY_ID_DIRECT,
            HotkeyAction::ToggleMicMute => HOTKEY_ID_MIC_MUTE,
        }
    }

    pub fn from_id(id: i32) -> Option<Self> {
        match id {
            HOTKEY_ID_OUTPUT => Some(HotkeyAction::ToggleOutput),
            HOTKEY_ID_DIRECT => Some(HotkeyAction::ToggleDirect),
            HOTKEY_ID_MIC_MUTE => Some(HotkeyAction::ToggleMicMute),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    pub modifiers: u32,
    pub vk: u32,
    pub canonical: String,
}

fn parse_key_token(token: &str) -> Option<(u32, String)> {
    let upper = token.trim().to_ascii_uppercase();
    if upper.len() == 1 {
        let ch = upper.as_bytes()[0];
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some((u32::from(ch), upper));
        }
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u32>() {
            if (1..=12).contains(&num) {
                return Some((0x70 + (num - 1), format!("F{num}")));
            }
        }
    }
    match upper.as_str() {
        "SPACE" => Some((0x20, "Space".into())),
        "INSERT" | "INS" => Some((0x2D, "Insert".into())),
        "DELETE" | "DEL" => Some((0x2E, "Delete".into())),
        "HOME" => Some((0x24, "Home".into())),
        "END" => Some((0x23, "End".into())),
        "PAGEUP" | "PGUP" => Some((0x21, "PageUp".into())),
        "PAGEDOWN" | "PGDN" => Some((0x22, "PageDown".into())),
        "UP" => Some((0x26, "Up".into())),
        "DOWN" => Some((0x28, "Down".into())),
        "LEFT" => Some((0x25, "Left".into())),
        "RIGHT" => Some((0x27, "Right".into())),
        _ => None,
    }
}

pub fn parse_hotkey(input: &str) -> Result<HotkeySpec, String> {
    let parts: Vec<&str> = input
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 2 {
        return Err(format!("Hotkey {input:?} requires at least one modifier key"));
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut key_spec: Option<(u32, String)> = None;

    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            "win" | "meta" | "super" => win = true,
            _ => {
                if key_spec.is_some() {
                    return Err(format!("Hotkey {input:?} contains multiple non-modifier keys"));
                }
                let parsed = parse_key_token(part)
                    .ok_or_else(|| format!("Unsupported key {part:?} in hotkey {input:?}"))?;
                key_spec = Some(parsed);
            }
        }
    }

    let Some((vk, key_label)) = key_spec else {
        return Err(format!("Hotkey {input:?} is missing a key"));
    };
    let mut modifiers = 0u32;
    let mut canonical_parts = Vec::new();
    if ctrl {
        modifiers |= MOD_CTRL_FLAG;
        canonical_parts.push("Ctrl".to_string());
    }
    if alt {
        modifiers |= MOD_ALT_FLAG;
        canonical_parts.push("Alt".to_string());
    }
    if shift {
        modifiers |= MOD_SHIFT_FLAG;
        canonical_parts.push("Shift".to_string());
    }
    if win {
        modifiers |= MOD_WIN_FLAG;
        canonical_parts.push("Win".to_string());
    }
    if modifiers == 0 {
        return Err(format!("Hotkey {input:?} requires Ctrl, Alt, Shift, or Win"));
    }
    canonical_parts.push(key_label);

    Ok(HotkeySpec {
        modifiers: modifiers | MOD_NOREPEAT_FLAG,
        vk,
        canonical: canonical_parts.join("+"),
    })
}

pub fn validate_hotkey_bindings(
    bindings: &HotkeyBindings,
) -> Result<(Vec<(HotkeyAction, HotkeySpec)>, HotkeyBindings), String> {
    let out = parse_hotkey(&bindings.toggle_output)?;
    let direct = parse_hotkey(&bindings.toggle_direct)?;
    let mic = parse_hotkey(&bindings.toggle_mic_mute)?;

    let mut seen = HashSet::new();
    for spec in [&out, &direct, &mic] {
        if !seen.insert((spec.modifiers, spec.vk)) {
            return Err(format!("Duplicate hotkey binding: {}", spec.canonical));
        }
    }

    let normalized = HotkeyBindings {
        toggle_output: out.canonical.clone(),
        toggle_direct: direct.canonical.clone(),
        toggle_mic_mute: mic.canonical.clone(),
    };
    let specs = vec![
        (HotkeyAction::ToggleOutput, out),
        (HotkeyAction::ToggleDirect, direct),
        (HotkeyAction::ToggleMicMute, mic),
    ];
    Ok((specs, normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hotkey_normalizes_and_rejects_bare_or_invalid_keys() {
        let parsed = parse_hotkey("alt + control + o").unwrap();
        assert_eq!(parsed.canonical, "Ctrl+Alt+O");
        assert_eq!(parsed.vk, u32::from(b'O'));
        assert_eq!(
            parsed.modifiers,
            MOD_CTRL_FLAG | MOD_ALT_FLAG | MOD_NOREPEAT_FLAG
        );

        let fn_key = parse_hotkey("Ctrl+Shift+F9").unwrap();
        assert_eq!(fn_key.canonical, "Ctrl+Shift+F9");
        assert_eq!(fn_key.vk, 0x78);

        assert!(parse_hotkey("O").is_err(), "bare keys must be rejected");
        assert!(parse_hotkey("Ctrl+Alt").is_err(), "modifier-only must be rejected");
        assert!(parse_hotkey("Ctrl+A+B").is_err(), "multiple keys must be rejected");
        assert!(parse_hotkey("Ctrl+UnknownKey").is_err());
    }

    #[test]
    fn test_validate_hotkey_bindings_rejects_duplicates() {
        let defaults = HotkeyBindings::default();
        let (specs, norm) = validate_hotkey_bindings(&defaults).unwrap();
        assert_eq!(specs.len(), 3);
        assert_eq!(norm.toggle_output, "Ctrl+Alt+O");

        let dup = HotkeyBindings {
            toggle_output: "Ctrl+Alt+D".into(),
            toggle_direct: "ctrl+alt+d".into(),
            toggle_mic_mute: "Ctrl+Alt+M".into(),
        };
        assert!(validate_hotkey_bindings(&dup).is_err());
    }
}
