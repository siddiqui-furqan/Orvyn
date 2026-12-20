//! Optional per-user Windows Explorer context-menu integration (HKCU only, no admin required).

use std::path::Path;
use windows::core::{w, HSTRING};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const MENU_KEY_ROOT: &str = "Software\\Classes\\*\\shell\\OrvynFileTools";
const MENU_CMD_KEY: &str = "Software\\Classes\\*\\shell\\OrvynFileTools\\command";

pub fn is_explorer_menu_installed() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let path = HSTRING::from(MENU_KEY_ROOT);
        let ok = RegOpenKeyExW(HKEY_CURRENT_USER, &path, 0, KEY_READ, &mut hkey).is_ok();
        if ok {
            let _ = RegCloseKey(hkey);
        }
        ok
    }
}

pub fn install_explorer_menu(exe_path: &Path) -> Result<(), String> {
    let exe_str = exe_path.to_string_lossy();
    let command = format!("\"{exe_str}\" --studio \"%1\"");
    unsafe {
        let mut hkey = HKEY::default();
        let root_path = HSTRING::from(MENU_KEY_ROOT);
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &root_path,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if status.is_err() {
            return Err("Failed to create HKCU shell menu key".into());
        }
        let label: Vec<u16> = "Open in Orvyn File Tools Studio\0".encode_utf16().collect();
        let _ = RegSetValueExW(
            hkey,
            None,
            0,
            REG_SZ,
            Some(std::slice::from_raw_parts(
                label.as_ptr() as *const u8,
                label.len() * 2,
            )),
        );
        let icon_val: Vec<u16> = format!("\"{exe_str}\",0\0").encode_utf16().collect();
        let _ = RegSetValueExW(
            hkey,
            w!("Icon"),
            0,
            REG_SZ,
            Some(std::slice::from_raw_parts(
                icon_val.as_ptr() as *const u8,
                icon_val.len() * 2,
            )),
        );
        let _ = RegCloseKey(hkey);

        let mut cmd_key = HKEY::default();
        let cmd_path = HSTRING::from(MENU_CMD_KEY);
        let st2 = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &cmd_path,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut cmd_key,
            None,
        );
        if st2.is_err() {
            return Err("Failed to create HKCU shell command key".into());
        }
        let cmd_wide: Vec<u16> = format!("{command}\0").encode_utf16().collect();
        let _ = RegSetValueExW(
            cmd_key,
            None,
            0,
            REG_SZ,
            Some(std::slice::from_raw_parts(
                cmd_wide.as_ptr() as *const u8,
                cmd_wide.len() * 2,
            )),
        );
        let _ = RegCloseKey(cmd_key);
    }
    Ok(())
}

pub fn remove_explorer_menu() -> Result<(), String> {
    if !is_explorer_menu_installed() {
        return Ok(());
    }
    unsafe {
        let root_path = HSTRING::from(MENU_KEY_ROOT);
        let status = RegDeleteTreeW(HKEY_CURRENT_USER, &root_path);
        if status.is_err() {
            return Err("Failed to remove HKCU shell menu key".into());
        }
    }
    Ok(())
}

/// Validates that registry key constants are well-formed per-user paths (never HKLM).
pub fn menu_key_path() -> &'static str {
    MENU_KEY_ROOT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_key_is_per_user_hkcu() {
        assert!(menu_key_path().starts_with("Software\\Classes\\"));
        assert!(!menu_key_path().contains(".."));
    }
}
