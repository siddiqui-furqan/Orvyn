use crate::actions::parse_shortcut;
use crate::config::ConfigV1;
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleWheel,
    SwitchWorkspace(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedHotkey {
    pub id: i32,
    pub chord: String,
    pub mods: u32,
    pub vk: u32,
    pub action: HotkeyAction,
}

pub fn parse_win32_hotkey(chord: &str) -> Result<(HOT_KEY_MODIFIERS, u32), String> {
    let parsed = parse_shortcut(chord)?;
    let mut mods = MOD_NOREPEAT;
    for &(vk, _) in &parsed.modifiers {
        match vk {
            0x11 => mods |= MOD_CONTROL,
            0x12 => mods |= MOD_ALT,
            0x10 => mods |= MOD_SHIFT,
            0x5B => mods |= MOD_WIN,
            _ => {}
        }
    }
    Ok((mods, parsed.key.0 as u32))
}

pub fn plan_hotkeys(cfg: &ConfigV1) -> (Vec<PlannedHotkey>, Vec<String>) {
    let mut planned = Vec::new();
    let mut errors = Vec::new();
    let mut seen: HashMap<(u32, u32), String> = HashMap::new();
    let mut next_id = 1i32;

    if let Some(chord) = cfg
        .settings
        .wheel_hotkey
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match parse_win32_hotkey(chord) {
            Ok((mods, vk)) => {
                seen.insert((mods.0, vk), "Open Wheel".into());
                planned.push(PlannedHotkey {
                    id: next_id,
                    chord: chord.to_string(),
                    mods: mods.0,
                    vk,
                    action: HotkeyAction::ToggleWheel,
                });
                next_id += 1;
            }
            Err(e) => errors.push(format!("Wheel hotkey '{chord}': {e}")),
        }
    }

    for ws in &cfg.workspaces {
        let Some(chord) = ws
            .hotkey
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        match parse_win32_hotkey(chord) {
            Ok((mods, vk)) => {
                if let Some(existing) = seen.get(&(mods.0, vk)) {
                    errors.push(format!(
                        "Hotkey conflict: '{chord}' for workspace '{}' conflicts with '{existing}'",
                        ws.name
                    ));
                    continue;
                }
                seen.insert((mods.0, vk), format!("Workspace '{}'", ws.name));
                planned.push(PlannedHotkey {
                    id: next_id,
                    chord: chord.to_string(),
                    mods: mods.0,
                    vk,
                    action: HotkeyAction::SwitchWorkspace(ws.id.clone()),
                });
                next_id += 1;
            }
            Err(e) => errors.push(format!("Workspace '{}' hotkey '{chord}': {e}", ws.name)),
        }
    }

    (planned, errors)
}

#[derive(Default)]
pub struct HotkeyManager {
    registered: Vec<PlannedHotkey>,
}

impl HotkeyManager {
    pub unsafe fn apply(&mut self, hwnd: HWND, cfg: &ConfigV1) -> Vec<String> {
        self.unregister_all(hwnd);
        let (planned, mut errors) = plan_hotkeys(cfg);
        for item in planned {
            if RegisterHotKey(hwnd, item.id, HOT_KEY_MODIFIERS(item.mods), item.vk).is_ok() {
                self.registered.push(item);
            } else {
                let target = match &item.action {
                    HotkeyAction::ToggleWheel => "Open Wheel".to_string(),
                    HotkeyAction::SwitchWorkspace(id) => format!("workspace '{id}'"),
                };
                errors.push(format!(
                    "Could not register hotkey '{}' for {target} (already in use by another app or Windows)",
                    item.chord
                ));
            }
        }
        errors
    }

    pub unsafe fn unregister_all(&mut self, hwnd: HWND) {
        for item in self.registered.drain(..) {
            let _ = UnregisterHotKey(hwnd, item.id);
        }
    }

    pub fn lookup(&self, id: i32) -> Option<&HotkeyAction> {
        self.registered
            .iter()
            .find(|item| item.id == id)
            .map(|item| &item.action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_duplicate_hotkey_conflicts() {
        let mut cfg = ConfigV1::with_presets();
        cfg.settings.wheel_hotkey = Some("ctrl+alt+r".into());
        cfg.workspaces[0].hotkey = Some("Alt+Ctrl+R".into());
        let (planned, errors) = plan_hotkeys(&cfg);
        assert_eq!(planned.len(), 1);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("conflicts"));
    }

    #[test]
    fn plans_distinct_wheel_and_workspace_hotkeys() {
        let mut cfg = ConfigV1::with_presets();
        cfg.settings.wheel_hotkey = Some("ctrl+alt+space".into());
        cfg.workspaces[0].hotkey = Some("ctrl+alt+1".into());
        cfg.workspaces[1].hotkey = Some("ctrl+alt+2".into());
        let (planned, errors) = plan_hotkeys(&cfg);
        assert!(errors.is_empty());
        assert_eq!(planned.len(), 3);
        assert_eq!(planned[0].action, HotkeyAction::ToggleWheel);
        assert_eq!(
            planned[1].action,
            HotkeyAction::SwitchWorkspace("general".into())
        );
        assert_eq!(
            planned[2].action,
            HotkeyAction::SwitchWorkspace("gaming".into())
        );
    }
}
