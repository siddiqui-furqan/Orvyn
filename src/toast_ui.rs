use crate::monitor;
use crate::render::{round_rect_path, solid, TextEngine};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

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

        let title_px = 13.0 * k;
        let detail_px = 11.0 * k;
        let tw = st.text.width(title, title_px);
        let dw = detail
            .filter(|d| !d.trim().is_empty())
            .map(|d| st.text.width(d, detail_px))
            .unwrap_or(0.0);

        let w = (tw.max(dw) + 56.0 * k).clamp(220.0 * k, 520.0 * k).ceil() as i32;
        let h = if detail.is_some_and(|d| !d.trim().is_empty()) {
            (58.0 * k).ceil() as i32
        } else {
            (40.0 * k).ceil() as i32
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
        let bg = if dark { [16, 18, 26] } else { [255, 255, 255] };
        let fg = if dark { [244, 246, 251] } else { [15, 23, 42] };
        let sub = if dark { [160, 172, 190] } else { [71, 85, 105] };
        let border = if kind == ToastKind::Error {
            [239, 68, 68]
        } else if dark {
            [255, 255, 255]
        } else {
            [15, 23, 42]
        };
        let border_a = if kind == ToastKind::Error { 0.55 } else { 0.16 };

        let r = h as f32 / 2.0;
        if let Some(p) = round_rect_path(
            2.0 * k,
            2.0 * k,
            w as f32 - 4.0 * k,
            h as f32 - 4.0 * k,
            r - 2.0 * k,
        ) {
            pm.fill_path(
                &p,
                &solid(bg, 0.96),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(border, border_a),
                &Stroke {
                    width: 1.2 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        if let Some(dot) = tiny_skia::PathBuilder::from_circle(20.0 * k, h as f32 / 2.0, 4.5 * k) {
            pm.fill_path(
                &dot,
                &solid(dot_rgb, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }

        let text_x = 34.0 * k;
        let max_tw = (w as f32 - text_x - 16.0 * k).max(40.0);
        if let Some(d) = detail.filter(|s| !s.trim().is_empty()) {
            st.text.draw_left(
                &mut pm,
                title,
                text_x,
                h as f32 * 0.36,
                title_px,
                max_tw,
                fg,
                0.98,
            );
            st.text.draw_left(
                &mut pm,
                d,
                text_x,
                h as f32 * 0.70,
                detail_px,
                max_tw,
                sub,
                0.90,
            );
        } else {
            st.text.draw_left(
                &mut pm,
                title,
                text_x,
                h as f32 * 0.50,
                title_px,
                max_tw,
                fg,
                0.98,
            );
        }

        present_layered(hwnd, &pm, work, w, h, k);
        let _ = KillTimer(hwnd, TIMER_HIDE);
        let duration_ms = if kind == ToastKind::Error { 4200 } else { 2800 };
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
