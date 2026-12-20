use crate::config::{Action, CenterAction};
use std::mem::size_of;
use std::path::Path;
use std::sync::Mutex;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_BAD_EXE_FORMAT, ERROR_ELEVATION_REQUIRED, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};

/// Marker placed on input we generate ourselves so our mouse hook ignores it.
pub const MAGIC: usize = 0x5257_4C31;

/// Posted to the control window when a background action fails.
pub const WM_ACTION_ERROR: u32 = WM_APP + 20;

static LAST_ACTION_ERROR: Mutex<Option<String>> = Mutex::new(None);

pub fn take_last_action_error() -> Option<String> {
    LAST_ACTION_ERROR.lock().ok().and_then(|mut g| g.take())
}

fn record_action_error(err: String, notify_hwnd: Option<isize>) {
    if let Ok(mut g) = LAST_ACTION_ERROR.lock() {
        *g = Some(err);
    }
    if let Some(raw) = notify_hwnd {
        let hwnd = HWND(raw as *mut std::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_ACTION_ERROR, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Run a typed `Action` on a helper thread so the UI never stalls.
/// Note: `Action::SwitchWorkspace` is handled synchronously on the UI thread before reaching here.
pub fn execute_action(action: Action, notify_hwnd: Option<isize>) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(15));
        if let Err(err) = execute_action_sync(&action) {
            record_action_error(err, notify_hwnd);
        }
    });
}

pub fn execute_action_sync(action: &Action) -> Result<(), String> {
    match action {
        Action::Shortcut { chord } => send_shortcut(chord),
        Action::Launch {
            executable,
            args,
            working_directory,
        }
        | Action::Command {
            executable,
            args,
            working_directory,
        } => launch_process(executable, args, working_directory.as_deref()),
        Action::OpenTarget { target } => open_target(target),
        Action::Url { url } => open_url(url),
        Action::LegacyCommand { raw } => execute_legacy_command(raw),
        Action::SwitchWorkspace { .. } | Action::Folder | Action::WorkspacePicker => Ok(()),
        Action::UnsupportedLegacy { diagnostic, .. } => Err(format!(
            "Cannot run unsupported legacy action: {diagnostic}"
        )),
    }
}

pub fn execute_center_action(center: &CenterAction, notify_hwnd: Option<isize>) {
    let action = match center {
        CenterAction::None | CenterAction::Cancel | CenterAction::WorkspacePicker => return,
        CenterAction::Shortcut { chord } => Action::Shortcut {
            chord: chord.clone(),
        },
        CenterAction::Launch {
            executable,
            args,
            working_directory,
        } => Action::Launch {
            executable: executable.clone(),
            args: args.clone(),
            working_directory: working_directory.clone(),
        },
        CenterAction::OpenTarget { target } => Action::OpenTarget {
            target: target.clone(),
        },
        CenterAction::Url { url } => Action::Url { url: url.clone() },
    };
    execute_action(action, notify_hwnd);
}

fn open_target(target: &Path) -> Result<(), String> {
    let s = target.to_string_lossy();
    if s.trim().is_empty() {
        return Err("Target path is empty".into());
    }
    shell_execute_open(&s, None, None)
}

fn open_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    crate::config::validate_action_url(trimmed)?;
    shell_execute_open(trimmed, None, None)
}

fn execute_legacy_command(raw: &str) -> Result<(), String> {
    let cmd = raw.trim();
    if cmd.is_empty() {
        return Err("Legacy command is empty".into());
    }
    let (file, args) = if let Some(rest) = cmd.strip_prefix('"') {
        match rest.find('"') {
            Some(i) => (rest[..i].to_string(), rest[i + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        }
    } else {
        match cmd.split_once(char::is_whitespace) {
            Some((f, a)) => (f.to_string(), a.trim().to_string()),
            None => (cmd.to_string(), String::new()),
        }
    };
    let arg_opt = if args.is_empty() {
        None
    } else {
        Some(args.as_str())
    };
    shell_execute_open(&file, arg_opt, None)
}

fn shell_execute_open(
    file: &str,
    args: Option<&str>,
    working_dir: Option<&Path>,
) -> Result<(), String> {
    let f = wide(file);
    let a = args.map(wide);
    let d = working_dir.map(|p| wide(&p.to_string_lossy()));
    let res = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(f.as_ptr()),
            a.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            d.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    let code = res.0 as isize;
    if code <= 32 {
        Err(format!(
            "Failed to open '{file}' (ShellExecuteW code {code})"
        ))
    } else {
        Ok(())
    }
}

/// Quote a single Windows command-line argument according to `CommandLineToArgvW` rules.
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .bytes()
            .any(|b| b == b' ' || b == b'\t' || b == b'\n' || b == b'\x0b' || b == b'"')
    {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

pub fn build_windows_command_line(executable: &Path, args: &[String]) -> String {
    let exe_str = executable.to_string_lossy();
    let mut cmd = quote_windows_arg(&exe_str);
    for arg in args {
        cmd.push(' ');
        cmd.push_str(&quote_windows_arg(arg));
    }
    cmd
}

fn launch_process(
    executable: &Path,
    args: &[String],
    working_directory: Option<&Path>,
) -> Result<(), String> {
    let exe_str = executable.to_string_lossy();
    if exe_str.trim().is_empty() {
        return Err("Executable path is empty".into());
    }
    let cmd_line = build_windows_command_line(executable, args);
    let mut cmd_wide = wide(&cmd_line);
    let dir_wide = working_directory.map(|p| wide(&p.to_string_lossy()));

    let mut si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    let ok = unsafe {
        CreateProcessW(
            PCWSTR::null(),
            PWSTR(cmd_wide.as_mut_ptr()),
            None,
            None,
            false,
            Default::default(),
            None,
            dir_wide
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            &mut si,
            &mut pi,
        )
    };

    if ok.is_ok() {
        unsafe {
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
        }
        return Ok(());
    }

    let err = unsafe { GetLastError() };
    if err == ERROR_ELEVATION_REQUIRED || err == ERROR_BAD_EXE_FORMAT {
        let joined = if args.is_empty() {
            None
        } else {
            Some(
                args.iter()
                    .map(|a| quote_windows_arg(a))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        };
        return shell_execute_open(&exe_str, joined.as_deref(), working_directory);
    }

    Err(format!(
        "Failed to launch '{}' (Win32 error {})",
        executable.display(),
        err.0
    ))
}

// ------------------------------------------------------------------ strict shortcut parser + SendInput

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub modifiers: Vec<(u16, bool)>,
    pub key: (u16, bool),
}

pub fn parse_shortcut(chord: &str) -> Result<ParsedShortcut, String> {
    let trimmed = chord.trim();
    if trimmed.is_empty() {
        return Err("Shortcut cannot be empty".into());
    }
    let mut modifiers: Vec<(u16, bool)> = Vec::new();
    let mut key: Option<(u16, bool)> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim().to_ascii_lowercase();
        if part.is_empty() {
            return Err(format!("Empty key token in shortcut '{chord}'"));
        }
        let mod_vk = match part.as_str() {
            "ctrl" | "control" => Some((0x11u16, false)),
            "alt" => Some((0x12u16, false)),
            "shift" => Some((0x10u16, false)),
            "win" | "super" | "meta" => Some((0x5Bu16, true)),
            _ => None,
        };
        if let Some(m) = mod_vk {
            if modifiers.iter().any(|&(vk, _)| vk == m.0) {
                return Err(format!("Duplicate modifier '{part}' in shortcut '{chord}'"));
            }
            modifiers.push(m);
        } else {
            if key.is_some() {
                return Err(format!(
                    "Multiple primary keys in shortcut '{chord}' (found '{part}')"
                ));
            }
            key = Some(
                vk_for(&part)
                    .ok_or_else(|| format!("Unknown key '{part}' in shortcut '{chord}'"))?,
            );
        }
    }

    let key = key.ok_or_else(|| format!("Shortcut '{chord}' is missing a primary key"))?;
    Ok(ParsedShortcut { modifiers, key })
}

fn key_input(vk: u16, up: bool, extended: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MAGIC,
            },
        },
    }
}

/// Build the `INPUT` sequence for a shortcut, skipping modifiers that are already physically held.
/// Returns `(inputs, pressed_modifiers)` so callers can clean up on partial `SendInput` failure.
pub fn build_shortcut_inputs(
    shortcut: &ParsedShortcut,
    already_held: impl Fn(u16) -> bool,
) -> (Vec<INPUT>, Vec<(u16, bool)>) {
    let mut pressed_mods = Vec::new();
    let mut inputs = Vec::new();

    for &(vk, ext) in &shortcut.modifiers {
        if !already_held(vk) {
            pressed_mods.push((vk, ext));
            inputs.push(key_input(vk, false, ext));
        }
    }

    inputs.push(key_input(shortcut.key.0, false, shortcut.key.1));
    inputs.push(key_input(shortcut.key.0, true, shortcut.key.1));

    for &(vk, ext) in pressed_mods.iter().rev() {
        inputs.push(key_input(vk, true, ext));
    }

    (inputs, pressed_mods)
}

fn send_shortcut(chord: &str) -> Result<(), String> {
    let parsed = parse_shortcut(chord)?;
    let (inputs, pressed_mods) = build_shortcut_inputs(&parsed, |vk| unsafe {
        (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0
    });
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        // Release any keys we may have pressed before UIPI or partial send failure.
        let mut cleanup = vec![key_input(parsed.key.0, true, parsed.key.1)];
        for &(vk, ext) in pressed_mods.iter().rev() {
            cleanup.push(key_input(vk, true, ext));
        }
        unsafe {
            let _ = SendInput(&cleanup, size_of::<INPUT>() as i32);
        }
        return Err(format!(
            "Shortcut '{chord}' was blocked or partially sent ({sent}/{} events; target window may be elevated)",
            inputs.len()
        ));
    }
    Ok(())
}

pub fn vk_for(name: &str) -> Option<(u16, bool)> {
    let b = name.as_bytes();
    if b.len() == 1 {
        let c = b[0];
        if c.is_ascii_lowercase() {
            return Some((c.to_ascii_uppercase() as u16, false));
        }
        if c.is_ascii_digit() {
            return Some((c as u16, false));
        }
        let vk = match c {
            b'-' => 0xBD,
            b'=' => 0xBB,
            b'[' => 0xDB,
            b']' => 0xDD,
            b';' => 0xBA,
            b'\'' => 0xDE,
            b',' => 0xBC,
            b'.' => 0xBE,
            b'/' => 0xBF,
            b'`' => 0xC0,
            b'\\' => 0xDC,
            _ => return None,
        };
        return Some((vk, false));
    }
    if let Some(n) = name.strip_prefix('f') {
        if let Ok(n) = n.parse::<u16>() {
            if (1..=24).contains(&n) {
                return Some((0x70 + n - 1, false));
            }
        }
    }
    if let Some(n) = name.strip_prefix("numpad") {
        if let Ok(d) = n.parse::<u16>() {
            if d <= 9 {
                return Some((0x60 + d, false));
            }
        }
    }
    let (vk, ext) = match name {
        "enter" | "return" => (0x0D, false),
        "esc" | "escape" => (0x1B, false),
        "tab" => (0x09, false),
        "space" => (0x20, false),
        "backspace" => (0x08, false),
        "delete" | "del" => (0x2E, true),
        "insert" | "ins" => (0x2D, true),
        "home" => (0x24, true),
        "end" => (0x23, true),
        "pageup" | "pgup" => (0x21, true),
        "pagedown" | "pgdn" => (0x22, true),
        "left" => (0x25, true),
        "up" => (0x26, true),
        "right" => (0x27, true),
        "down" => (0x28, true),
        "printscreen" | "prtsc" => (0x2C, false),
        "pause" => (0x13, false),
        "capslock" => (0x14, false),
        "numlock" => (0x90, true),
        "scrolllock" => (0x91, false),
        "apps" | "menu" => (0x5D, true),
        "numpad_add" => (0x6B, false),
        "numpad_sub" => (0x6D, false),
        "numpad_mul" => (0x6A, false),
        "numpad_div" => (0x6F, true),
        "numpad_dec" => (0x6E, false),
        "media_play_pause" => (0xB3, false),
        "media_next" => (0xB0, false),
        "media_prev" => (0xB1, false),
        "media_stop" => (0xB2, false),
        "volume_up" => (0xAF, false),
        "volume_down" => (0xAE, false),
        "volume_mute" => (0xAD, false),
        _ => return None,
    };
    Some((vk, ext))
}

/// Re-send a click we swallowed (used when the button was only tapped).
pub fn replay_click(trigger: u8) {
    let (down, up, data): (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS, u32) = match trigger {
        0 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
        1 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
        3 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        _ => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
    };
    let mk = |flags: MOUSE_EVENT_FLAGS| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: MAGIC,
            },
        },
    };
    let inputs = [mk(down), mk(up)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_valid_shortcuts_and_aliases() {
        let p = parse_shortcut("Ctrl+Shift+Esc").unwrap();
        assert_eq!(p.modifiers, vec![(0x11, false), (0x10, false)]);
        assert_eq!(p.key, (0x1B, false));

        let p2 = parse_shortcut("win + shift + s").unwrap();
        assert_eq!(p2.modifiers, vec![(0x5B, true), (0x10, false)]);
        assert_eq!(p2.key, (b'S' as u16, false));

        let p3 = parse_shortcut("media_play_pause").unwrap();
        assert!(p3.modifiers.is_empty());
        assert_eq!(p3.key, (0xB3, false));
    }

    #[test]
    fn rejects_invalid_shortcuts() {
        assert!(parse_shortcut("").is_err());
        assert!(parse_shortcut("ctrl+").is_err());
        assert!(parse_shortcut("ctrl++c").is_err());
        assert!(parse_shortcut("ctrl+ctrl+c").is_err());
        assert!(parse_shortcut("ctrl+shift").is_err());
        assert!(parse_shortcut("ctrl+a+b").is_err());
        assert!(parse_shortcut("ctrl+unknown_key").is_err());
    }

    #[test]
    fn builds_inputs_preserving_physically_held_modifiers() {
        let parsed = parse_shortcut("ctrl+shift+c").unwrap();
        // Simulate Ctrl already physically held
        let (inputs, pressed) = build_shortcut_inputs(&parsed, |vk| vk == 0x11);
        assert_eq!(pressed, vec![(0x10, false)]);
        // Should emit: Shift down, C down, C up, Shift up (4 events, not 6)
        assert_eq!(inputs.len(), 4);
        unsafe {
            assert_eq!(inputs[0].Anonymous.ki.wVk, VIRTUAL_KEY(0x10));
            assert_eq!(inputs[0].Anonymous.ki.dwFlags, KEYBD_EVENT_FLAGS(0));
            assert_eq!(inputs[1].Anonymous.ki.wVk, VIRTUAL_KEY(b'C' as u16));
            assert_eq!(inputs[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(inputs[3].Anonymous.ki.wVk, VIRTUAL_KEY(0x10));
            assert_eq!(inputs[3].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn quotes_windows_command_lines_safely() {
        let cmd = build_windows_command_line(
            &PathBuf::from(r"C:\Program Files\App\app.exe"),
            &[
                "--flag".into(),
                "hello world".into(),
                r#"a"b\c"#.into(),
                r"C:\dir\".into(),
                r"C:\dir with space\".into(),
            ],
        );
        assert_eq!(
            cmd,
            r#""C:\Program Files\App\app.exe" --flag "hello world" "a\"b\c" C:\dir\ "C:\dir with space\\""#
        );
    }

    #[test]
    fn unsupported_legacy_action_never_executes() {
        let err = execute_action_sync(&Action::UnsupportedLegacy {
            raw: toml::Value::String("bad".into()),
            diagnostic: "broken".into(),
        })
        .unwrap_err();
        assert!(err.contains("broken"));
    }
}
