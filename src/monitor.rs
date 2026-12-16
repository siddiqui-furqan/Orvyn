use crate::config::FullscreenPolicy;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
};

/// Return the effective DPI scale factor (`dpi / 96.0`) for the monitor containing `point`.
pub unsafe fn dpi_scale_for_point(x: i32, y: i32) -> f32 {
    let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0 {
        return dpi_x as f32 / 96.0;
    }
    GetDpiForSystem() as f32 / 96.0
}

/// Return the work-area rectangle `(left, top, right, bottom)` for the monitor containing `point`.
pub unsafe fn monitor_work_rect(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(mon, &mut mi).as_bool() {
        let r = mi.rcWork;
        Some((r.left, r.top, r.right, r.bottom))
    } else {
        None
    }
}

/// Clamp the wheel center inside a monitor work area without warping the user's cursor.
pub fn clamp_wheel_center(
    origin: (i32, i32),
    work_rect: (i32, i32, i32, i32),
    radius_px: i32,
    margin_px: i32,
) -> (i32, i32) {
    let (left, top, right, bottom) = work_rect;
    let pad = radius_px + margin_px;
    let cx = if right - left > 2 * pad {
        origin.0.clamp(left + pad, right - pad)
    } else {
        (left + right) / 2
    };
    let cy = if bottom - top > 2 * pad {
        origin.1.clamp(top + pad, bottom - pad)
    } else {
        (top + bottom) / 2
    };
    (cx, cy)
}

/// Check whether the wheel should be suppressed under the configured `FullscreenPolicy`.
pub unsafe fn should_suppress_wheel(policy: FullscreenPolicy) -> bool {
    if policy == FullscreenPolicy::Allow {
        return false;
    }
    if policy == FullscreenPolicy::SuppressGames {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN {
                return true;
            }
        }
    }

    let fg = GetForegroundWindow();
    if fg.0.is_null() || IsIconic(fg).as_bool() {
        return false;
    }

    let mut class_buf = [0u16; 64];
    let class_len = GetClassNameW(fg, &mut class_buf);
    if class_len > 0 {
        let cls = String::from_utf16_lossy(&class_buf[..class_len as usize]);
        if matches!(
            cls.as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
        ) {
            return false;
        }
    }

    let mut wr = RECT::default();
    if GetWindowRect(fg, &mut wr).is_err() {
        return false;
    }
    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return false;
    }
    let mr = mi.rcMonitor;
    let is_fullscreen =
        wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom;

    if !is_fullscreen {
        return false;
    }

    match policy {
        FullscreenPolicy::Allow => false,
        FullscreenPolicy::SuppressFullscreen => true,
        FullscreenPolicy::SuppressGames => !is_non_game_fullscreen_app(fg),
    }
}

unsafe fn is_non_game_fullscreen_app(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return false;
    }
    let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return false;
    };
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        proc,
        PROCESS_NAME_FORMAT(0),
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = CloseHandle(proc);
    if !ok || len == 0 {
        return false;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
    let exe = path.rsplit('\\').next().unwrap_or(&path);
    matches!(
        exe,
        "explorer.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "code.exe"
            | "devenv.exe"
            | "windowsterminal.exe"
            | "wt.exe"
            | "vlc.exe"
            | "mpv.exe"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_center_on_primary_and_negative_secondary_monitors() {
        // Primary 1920x1080 work area (with 40px taskbar at bottom)
        assert_eq!(
            clamp_wheel_center((10, 10), (0, 0, 1920, 1040), 190, 8),
            (198, 198)
        );
        assert_eq!(
            clamp_wheel_center((1910, 1030), (0, 0, 1920, 1040), 190, 8),
            (1722, 842)
        );

        // Secondary monitor to the left: [-1920, 0, 0, 1080]
        assert_eq!(
            clamp_wheel_center((-1915, 500), (-1920, 0, 0, 1080), 190, 8),
            (-1722, 500)
        );
        assert_eq!(
            clamp_wheel_center((-5, 500), (-1920, 0, 0, 1080), 190, 8),
            (-198, 500)
        );
    }
}
