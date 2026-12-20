//! Lightweight Explorer drag-modifier detector for `Shift + Drag` (Convert wheel)
//! and `Ctrl + Shift + Drag` (Edit wheel).
//!
//! Uses only documented Win32 APIs (`GetAsyncKeyState`, `GetCursorPos`, `WindowFromPoint`,
//! `GetAncestor`, `GetClassNameW`) on a gentle 40 ms timer — never intercepts or blocks
//! ordinary mouse drags, text selection, or Windows context menus.

use crate::file_tools_wheel::FileWheelMode;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_MENU, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetCursorPos, WindowFromPoint, GA_ROOT,
};

const MIN_DRAG_PX: i32 = 16;
const MIN_HOLD_MS: u64 = 90;

#[derive(Default)]
pub struct ExplorerDragTracker {
    drag_origin: Option<(i32, i32, Instant, bool)>,
    triggered_this_drag: bool,
}

/// Pure gesture decision helper (unit-tested independently of Win32 globals).
pub fn classify_drag_gesture(
    lbutton: bool,
    rbutton: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
    is_file_window: bool,
    dist_sq: i64,
    held_ms: u64,
) -> Option<FileWheelMode> {
    if !lbutton || rbutton || !shift || alt || !is_file_window {
        return None;
    }
    if dist_sq < (MIN_DRAG_PX as i64 * MIN_DRAG_PX as i64) || held_ms < MIN_HOLD_MS {
        return None;
    }
    if ctrl {
        Some(FileWheelMode::Edit)
    } else {
        Some(FileWheelMode::Convert)
    }
}

pub fn is_file_source_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW" | "#32770"
    )
}

unsafe fn vk_down(vk: i32) -> bool {
    (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
}

unsafe fn window_class_at(pt: POINT) -> String {
    let hwnd = WindowFromPoint(pt);
    if hwnd.0.is_null() {
        return String::new();
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let target = if root.0.is_null() { hwnd } else { root };
    let mut buf = [0u16; 128];
    let len = GetClassNameW(target, &mut buf);
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

impl ExplorerDragTracker {
    /// Called every ~40 ms from the main `ctl` timer. Returns `Some(mode)` exactly once per
    /// qualifying Explorer/Desktop drag so the layered OLE `IDropTarget` wheel opens right under
    /// the cursor while the user is still dragging.
    pub fn poll(&mut self, wheel_already_open: bool) -> Option<FileWheelMode> {
        let lbtn = unsafe { vk_down(VK_LBUTTON.0 as i32) };
        if !lbtn {
            self.drag_origin = None;
            self.triggered_this_drag = false;
            return None;
        }
        if wheel_already_open || self.triggered_this_drag {
            return None;
        }

        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return None;
        }

        let (ox, oy, started_at, started_in_file_win) = match self.drag_origin {
            Some(o) => o,
            None => {
                let cls = unsafe { window_class_at(pt) };
                let ok = is_file_source_class(&cls);
                let rec = (pt.x, pt.y, Instant::now(), ok);
                self.drag_origin = Some(rec);
                rec
            }
        };

        let rbtn = unsafe { vk_down(VK_RBUTTON.0 as i32) };
        let shift = unsafe { vk_down(VK_SHIFT.0 as i32) };
        let ctrl = unsafe { vk_down(VK_CONTROL.0 as i32) };
        let alt = unsafe { vk_down(VK_MENU.0 as i32) };

        let dx = i64::from(pt.x - ox);
        let dy = i64::from(pt.y - oy);
        let dist_sq = dx * dx + dy * dy;
        let held_ms = started_at.elapsed().min(Duration::from_secs(60)).as_millis() as u64;

        let mode = classify_drag_gesture(
            lbtn,
            rbtn,
            shift,
            ctrl,
            alt,
            started_in_file_win,
            dist_sq,
            held_ms,
        )?;
        self.triggered_this_drag = true;
        Some(mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_drag_and_non_file_windows_never_trigger() {
        // No Shift (ordinary drag)
        assert_eq!(classify_drag_gesture(true, false, false, false, false, true, 900, 200), None);
        // Right button down (Shift+Right menu/launcher gesture)
        assert_eq!(classify_drag_gesture(true, true, true, false, false, true, 900, 200), None);
        // Text selection in Chrome/VS Code
        assert_eq!(classify_drag_gesture(true, false, true, false, false, false, 900, 200), None);
        // Too short drag
        assert_eq!(classify_drag_gesture(true, false, true, false, false, true, 25, 200), None);
        // Alt held
        assert_eq!(classify_drag_gesture(true, false, true, false, true, true, 900, 200), None);
    }

    #[test]
    fn shift_and_ctrl_shift_distinguished_cleanly() {
        assert_eq!(
            classify_drag_gesture(true, false, true, false, false, true, 1600, 200),
            Some(FileWheelMode::Convert)
        );
        assert_eq!(
            classify_drag_gesture(true, false, true, true, false, true, 1600, 200),
            Some(FileWheelMode::Edit)
        );
    }

    #[test]
    fn recognizes_explorer_and_desktop_classes_only() {
        assert!(is_file_source_class("CabinetWClass"));
        assert!(is_file_source_class("ExploreWClass"));
        assert!(is_file_source_class("Progman"));
        assert!(is_file_source_class("WorkerW"));
        assert!(is_file_source_class("#32770"));
        assert!(!is_file_source_class("Chrome_WidgetWin_1"));
        assert!(!is_file_source_class("Notepad"));
    }
}
