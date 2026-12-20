use crate::monitor;
use crate::render::{round_rect_path, solid, TextEngine};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_ORVYN_TOAST: u32 = WM_APP + 95;

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static PENDING_TOASTS: OnceLock<Mutex<VecDeque<(ToastKind, String, Option<String>, bool)>>> =
    OnceLock::new();

fn toast_queue() -> &'static Mutex<VecDeque<(ToastKind, String, Option<String>, bool)>> {
    PENDING_TOASTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn register_main_hwnd(hwnd: HWND) {
    MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
}

/// Thread-safe toast dispatch: safe to call from background worker threads.
/// Queues the notification and posts `WM_ORVYN_TOAST` to the main UI message loop.
pub fn post_toast(kind: ToastKind, title: &str, detail: Option<&str>, dark: bool) {
    if let Ok(mut q) = toast_queue().lock() {
        q.push_back((kind, title.to_string(), detail.map(|s| s.to_string()), dark));
    }
    let raw = MAIN_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_ORVYN_TOAST, WPARAM(0), LPARAM(0));
        }
    }
}

/// Drains queued toasts on the main UI thread (called from `ctl_proc` on `WM_ORVYN_TOAST`).
pub unsafe fn drain_posted_toasts() {
    let last = toast_queue().lock().ok().and_then(|mut q| {
        let mut latest = None;
        while let Some(item) = q.pop_front() {
            latest = Some(item);
        }
        latest
    });
    if let Some((kind, title, detail, dark)) = last {
        show_toast(kind, &title, detail.as_deref(), dark);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

struct ToastState {
    hwnd: HWND,
    text: TextEngine,
}

thread_local! {
    static TOAST: RefCell<Option<ToastState>> = const { RefCell::new(None) };
}

const TIMER_HIDE: usize = 77;
const CLS_TOAST: windows::core::PCWSTR = w!("OrvynToastWnd");

pub unsafe fn show_toast(kind: ToastKind, title: &str, detail: Option<&str>, dark: bool) {
    let hinst = GetModuleHandleW(None)
        .map(|m| HINSTANCE(m.0))
        .unwrap_or_default();

    let hwnd = TOAST.with(|t| {
        let mut guard = t.borrow_mut();
        if let Some(st) = guard.as_ref() {
            if IsWindow(st.hwnd).as_bool() {
                return st.hwnd;
            }
        }
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(toast_proc),
            hInstance: hinst,
            lpszClassName: CLS_TOAST,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(h) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            CLS_TOAST,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            hinst,
            None,
        ) else {
            return HWND::default();
        };
        *guard = Some(ToastState {
            hwnd: h,
            text: TextEngine::new(),
        });
        h
    });

    if hwnd.is_invalid() {
        return;
    }

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let k = monitor::dpi_scale_for_point(pt.x, pt.y);
    let work_tuple = monitor::monitor_work_rect(pt.x, pt.y).unwrap_or((0, 0, 1920, 1040));
    let work = RECT {
        left: work_tuple.0,
        top: work_tuple.1,
        right: work_tuple.2,
        bottom: work_tuple.3,
    };

    TOAST.with(|t| {
        let mut guard = t.borrow_mut();
        let Some(st) = guard.as_mut() else { return };

        let title_px = 14.5 * k;
        let detail_px = 12.5 * k;
        let pad_x = 18.0 * k;
        let icon_gap = 18.0 * k;
        let text_x = pad_x + icon_gap;
        let max_card_w = ((work.right - work.left) as f32 * 0.56).clamp(320.0 * k, 560.0 * k);
        let max_text_w = (max_card_w - text_x - pad_x).max(160.0 * k);

        let wrapped_detail: Vec<String> = detail
            .filter(|d| !d.trim().is_empty())
            .map(|d| wrap_toast_text(&mut st.text, d.lines().next().unwrap_or(d), detail_px, max_text_w, 3))
            .unwrap_or_default();

        let tw = st.text.width_role(1, title, title_px);
        let dw = wrapped_detail
            .iter()
            .map(|line| st.text.width(line, detail_px))
            .fold(0.0f32, f32::max);

        let w = (tw.max(dw) + text_x + pad_x).clamp(280.0 * k, max_card_w).ceil() as i32;
        let line_h = 17.5 * k;
        let h = if wrapped_detail.is_empty() {
            (48.0 * k).ceil() as i32
        } else {
            (44.0 * k + wrapped_detail.len() as f32 * line_h + 12.0 * k).ceil() as i32
        };

        let Some(mut pm) = Pixmap::new(w as u32, h as u32) else {
            return;
        };

        let dot_rgb = match kind {
            ToastKind::Info => [59, 130, 246],
            ToastKind::Success => [34, 197, 94],
            ToastKind::Warning => [245, 158, 11],
            ToastKind::Error => [239, 68, 68],
        };
        let bg = if dark { [20, 23, 32] } else { [255, 255, 255] };
        let fg = if dark { [244, 246, 251] } else { [15, 23, 42] };
        let sub = if dark { [186, 196, 214] } else { [51, 65, 85] };
        let border = if kind == ToastKind::Error {
            [239, 68, 68]
        } else if kind == ToastKind::Warning {
            [245, 158, 11]
        } else if kind == ToastKind::Success {
            [34, 197, 94]
        } else if dark {
            [255, 255, 255]
        } else {
            [15, 23, 42]
        };
        let border_a = if kind == ToastKind::Error || kind == ToastKind::Warning { 0.58 } else if kind == ToastKind::Success { 0.42 } else { 0.18 };

        let r = if wrapped_detail.is_empty() { h as f32 / 2.0 } else { 14.0 * k };
        if let Some(p) = round_rect_path(
            2.0 * k,
            2.0 * k,
            w as f32 - 4.0 * k,
            h as f32 - 4.0 * k,
            r - 2.0 * k,
        ) {
            pm.fill_path(
                &p,
                &solid(bg, 0.97),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(border, border_a),
                &Stroke {
                    width: 1.4 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        let dot_cy = if wrapped_detail.is_empty() { h as f32 * 0.5 } else { 24.0 * k };
        if let Some(dot) = tiny_skia::PathBuilder::from_circle(pad_x + 4.0 * k, dot_cy, 5.0 * k) {
            pm.fill_path(
                &dot,
                &solid(dot_rgb, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }

        let draw_max_w = (w as f32 - text_x - pad_x).max(60.0);
        if !wrapped_detail.is_empty() {
            st.text.draw_heading_left(
                &mut pm,
                title,
                text_x,
                24.0 * k,
                title_px,
                draw_max_w,
                fg,
                0.98,
            );
            let mut dy = 46.0 * k;
            for line in &wrapped_detail {
                st.text.draw_left(
                    &mut pm,
                    line,
                    text_x,
                    dy,
                    detail_px,
                    draw_max_w,
                    sub,
                    0.94,
                );
                dy += line_h;
            }
        } else {
            st.text.draw_heading_left(
                &mut pm,
                title,
                text_x,
                h as f32 * 0.50,
                title_px,
                draw_max_w,
                fg,
                0.98,
            );
        }

        present_layered(hwnd, &pm, work, w, h, k);
        let _ = KillTimer(hwnd, TIMER_HIDE);
        let duration_ms = match kind {
            ToastKind::Error => 7500,
            ToastKind::Warning => 6000,
            ToastKind::Success => 4500,
            ToastKind::Info => 4200,
        };
        let _ = SetTimer(hwnd, TIMER_HIDE, duration_ms, None);
    });
}

pub unsafe fn destroy_toast() {
    let hwnd = TOAST.with(|t| t.borrow_mut().take().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        if IsWindow(hwnd).as_bool() {
            let _ = KillTimer(hwnd, TIMER_HIDE);
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn wrap_toast_text(
    text: &mut TextEngine,
    raw: &str,
    px: f32,
    max_w: f32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in raw.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if text.width(&candidate, px) <= max_w {
            cur = candidate;
        } else {
            if !cur.is_empty() {
                lines.push(cur);
                if lines.len() >= max_lines {
                    if let Some(last) = lines.last_mut() {
                        if !last.ends_with('…') {
                            last.push('…');
                        }
                    }
                    return lines;
                }
            }
            cur = word.to_string();
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

unsafe fn present_layered(hwnd: HWND, pm: &Pixmap, work: RECT, w: i32, h: i32, k: f32) {
    let hdc = CreateCompatibleDC(None);
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let Ok(bmp) = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(hdc);
        return;
    };
    let old = SelectObject(hdc, bmp);
    let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
    for (s, d) in pm.data().chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }

    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.bottom - h - (28.0 * k).round() as i32;
    let pos = POINT { x, y };
    let sz = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        x,
        y,
        w,
        h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    let _ = UpdateLayeredWindow(
        hwnd,
        None,
        Some(&pos),
        Some(&sz),
        hdc,
        Some(&src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );

    SelectObject(hdc, old);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(hdc);
}

unsafe extern "system" fn toast_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == TIMER_HIDE => {
            let _ = KillTimer(hwnd, TIMER_HIDE);
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
