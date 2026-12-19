use crate::wm::actions::WMAction;
use smithay::input::keyboard::{Keysym, ModifiersState};
use std::collections::HashMap;
use xkbcommon::xkb;

#[derive(Debug)]
pub struct WMConfig {
    pub outer_gap: i32,
    pub inner_gap: i32,
    pub border_width: i32,
    pub master_ratio: f32,
    pub keybinds: HashMap<(ModifiersState, Keysym), WMAction>,
    pub focused_border: [f32; 4],
    pub unfocused_border: [f32; 4],
    pub start_actions: Vec<WMAction>,
}

impl WMConfig {
    pub fn new() -> Self {
        Self {
            outer_gap: 0,
            inner_gap: 0,
            border_width: 4,
            master_ratio: 0.5,
            keybinds: HashMap::new(),
            focused_border: [0.2, 0.7, 0.95, 0.95],
            unfocused_border: [1.0, 1.0, 1.0, 0.12],
            start_actions: Vec::new(),
        }
    }

    pub fn parse(&mut self, input: &str) {
        for line in input.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with("/=") {
                continue;
            }

            let Some((key, val)) = line.split_once('=') else {
                continue;
            };

            let key = key.trim();
            let val = val.trim();

            if key.contains('+') {
                if let Some(combo) = parse_combo(key) {
                    if val.is_empty() {
                        self.keybinds.remove(&combo);
                    } else if let Some(action) = parse_action(val) {
                        self.keybinds.insert(combo, action);
                    } else {
                        tracing::error!("Invalid action for '{key}': '{val}'");
                    }
                } else {
                    tracing::error!("Invalid keybind combo: '{key}'");
                }
            } else {
                match key {
                    "start" => {
                        if let Some(action) = parse_action(val) {
                            self.start_actions.push(action);
                        } else {
                            tracing::error!("Invalid start action: '{val}'");
                        }
                    }
                    "outer-gap" => match val.parse() {
                        Ok(v) => self.outer_gap = v,
                        Err(_) => tracing::error!("Invalid {key}: '{val}'"),
                    },
                    "inner-gap" => match val.parse() {
                        Ok(v) => self.inner_gap = v,
                        Err(_) => tracing::error!("Invalid {key}: '{val}'"),
                    },
                    "border-width" => match val.parse() {
                        Ok(v) => self.border_width = v,
                        Err(_) => tracing::error!("Invalid {key}: '{val}'"),
                    },
                    "master-ratio" => match val.parse::<f32>() {
                        Ok(v) if v.is_finite() => self.master_ratio = v.clamp(0.1, 0.9),
                        _ => tracing::error!("Invalid {key}: '{val}'"),
                    },
                    "focused-border" => {
                        if let Some(c) = parse_color(val) {
                            self.focused_border = c;
                        } else {
                            tracing::error!("Invalid color for '{key}': '{val}'");
                        }
                    }
                    "unfocused-border" => {
                        if let Some(c) = parse_color(val) {
                            self.unfocused_border = c;
                        } else {
                            tracing::error!("Invalid color for '{key}': '{val}'");
                        }
                    }
                    _ => tracing::error!("Unknown config key: '{key}'"),
                }
            }
        }
    }
}

fn parse_combo(s: &str) -> Option<(ModifiersState, Keysym)> {
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let key_name = *parts.last()?;

    let keysym = xkb::keysym_from_name(key_name, xkb::KEYSYM_CASE_INSENSITIVE);
    if keysym.raw() == xkb::keysyms::KEY_NoSymbol {
        return None;
    }

    let mut mods = ModifiersState::default();
    for &m in &parts[..parts.len() - 1] {
        if m.is_empty() {
            continue;
        }
        match m {
            "super" => mods.logo = true,
            "alt" => mods.alt = true,
            "ctrl" => mods.ctrl = true,
            "shift" => mods.shift = true,
            _ => return None,
        }
    }

    Some((mods, keysym))
}

fn parse_action(s: &str) -> Option<WMAction> {
    let (verb, arg) = s.split_once(' ').unwrap_or((s, ""));
    match verb {
        "close" => Some(WMAction::Close),
        "minimize" => Some(WMAction::Minimize),
        "maximize" => Some(WMAction::Maximize),
        "swap-master" => Some(WMAction::SwapMaster),
        "focus-master" => Some(WMAction::FocusMaster),
        "focus-next" => Some(WMAction::FocusNext),
        "focus-prev" => Some(WMAction::FocusPrev),
        "swap-next" => Some(WMAction::SwapNext),
        "swap-prev" => Some(WMAction::SwapPrev),
        "resize-master" => arg
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(WMAction::AdjustMasterRatio),
        "toggle-stash" => Some(WMAction::ToggleStash),
        "restore-all" => Some(WMAction::RestoreAll),
        "close-all" => Some(WMAction::CloseAll),
        "reload-config" => Some(WMAction::ReloadConfig),
        "quit" => Some(WMAction::Quit),
        "spawn" if !arg.trim().is_empty() => Some(WMAction::Spawn(arg.trim().to_string())),
        _ => None,
    }
}

fn parse_color(s: &str) -> Option<[f32; 4]> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    let val = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some([
            ((val >> 16) & 0xff) as f32 / 255.0,
            ((val >> 8) & 0xff) as f32 / 255.0,
            (val & 0xff) as f32 / 255.0,
            1.0,
        ]),
        8 => Some([
            ((val >> 24) & 0xff) as f32 / 255.0,
            ((val >> 16) & 0xff) as f32 / 255.0,
            ((val >> 8) & 0xff) as f32 / 255.0,
            (val & 0xff) as f32 / 255.0,
        ]),
        _ => None,
    }
}
