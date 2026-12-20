//! Native radial Conversion & Editing wheel overlay powered by Orvyn's shared
//! `render::draw` pipeline, real COM `IDropTarget` (for Explorer `Shift + Drag` and
//! `Ctrl + Shift + Drag`), and `file_tools::api` (single binary, zero web runtime).

use crate::config::{ConfigV1, SelectionMode, WheelAnimStyle};
use crate::file_tools::api::{
    compatible_convert_formats, compatible_edit_tools, execute_operation_sync,
    operation_display_title, WheelOption,
};
use crate::file_tools;
use crate::icons::SliceIcon;
use crate::render::{self, Scene, TextEngine, WheelTile};
use crate::selection::{compute_radial_layout, hit_test_tiles, HitResult};
use crate::toast_ui::{self, ToastKind};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;
use tiny_skia::Pixmap;
use windows::core::{implement, w, PCWSTR, Result as WinResult};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, POINTL, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW,
    MonitorFromPoint, ScreenToClient, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLS_FILE_WHEEL: PCWSTR = w!("OrvynFileWheelOverlay");
const TIMER_WHEEL_ANIM: usize = 71;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileWheelMode {
    Convert,
    Edit,
}

/// Clamps the complete `(size_px x size_px)` wheel rectangle inside `[left..right, top..bottom]`.
/// Supports negative virtual-screen coordinates and monitors smaller than `size_px`.
pub fn clamp_wheel_origin(
    cursor_x: i32,
    cursor_y: i32,
    size_px: i32,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
) -> (i32, i32) {
    let half = size_px / 2;
    let max_x = (work_right - size_px).max(work_left);
    let max_y = (work_bottom - size_px).max(work_top);
    let x = (cursor_x - half).clamp(work_left, max_x);
    let y = (cursor_y - half).clamp(work_top, max_y);
    (x, y)
}

unsafe fn monitor_work_area(pt: POINT) -> (i32, i32, i32, i32) {
    let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
    } else {
        (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    }
}

unsafe fn wheel_size_for_point(pt: POINT) -> (i32, f32) {
    // Estimate scale from primary/current system DPI; refined after window creation via GetDpiForWindow.
    let _ = pt;
    let k = (windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32) / 96.0;
    ((540.0 * k).round() as i32, k)
}

struct FileWheelState {
    hwnd: HWND,
    mode: FileWheelMode,
    files: Vec<PathBuf>,
    options: Vec<WheelOption>,
    hover_idx: Option<usize>,
    center_hover: bool,
    dark: bool,
    accent: [u8; 3],
    theme_name: String,
    anim_style: WheelAnimStyle,
    open_ms: u64,
    open_at: Instant,
    k: f32,
    size_px: i32,
    text: TextEngine,
    win_x: i32,
    win_y: i32,
    ole_registered: bool,
    opened_by_drag: bool,
}

thread_local! {
    static WHEEL: RefCell<Option<FileWheelState>> = const { RefCell::new(None) };
}

pub fn is_open() -> bool {
    WHEEL.with(|c| c.borrow().is_some())
}

pub fn close_wheel() {
    let hwnd = WHEEL.with(|c| c.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = hwnd {
        unsafe {
            if IsWindow(h).as_bool() {
                let _ = DestroyWindow(h);
            }
        }
    }
}

fn default_options(mode: FileWheelMode) -> Vec<WheelOption> {
    match mode {
        FileWheelMode::Convert => vec![
            WheelOption { id: "webp".into(), label: "WebP".into(), icon: "file", is_edit: false },
            WheelOption { id: "png".into(), label: "PNG".into(), icon: "file", is_edit: false },
            WheelOption { id: "jpg".into(), label: "JPG".into(), icon: "file", is_edit: false },
            WheelOption { id: "pdf".into(), label: "PDF".into(), icon: "file", is_edit: false },
            WheelOption { id: "zip".into(), label: "ZIP".into(), icon: "folder", is_edit: false },
            WheelOption { id: "vtt".into(), label: "WebVTT".into(), icon: "file", is_edit: false },
        ],
        FileWheelMode::Edit => vec![
            WheelOption { id: "img.resize50".into(), label: "Resize 50%".into(), icon: "screenshot", is_edit: true },
            WheelOption { id: "img.rot90".into(), label: "Rotate 90°".into(), icon: "redo", is_edit: true },
            WheelOption { id: "img.fliph".into(), label: "Flip H".into(), icon: "copy", is_edit: true },
            WheelOption { id: "img.strip".into(), label: "Strip EXIF".into(), icon: "lock", is_edit: true },
            WheelOption { id: "pdf.merge".into(), label: "Merge PDFs".into(), icon: "copy", is_edit: true },
            WheelOption { id: "file.inspect".into(), label: "Inspect".into(), icon: "search", is_edit: true },
        ],
    }
}

/// Extracts `CF_HDROP` file paths directly from an active OLE `IDataObject` mid-drag.
unsafe fn extract_files_from_data_object(data_obj: &IDataObject) -> Vec<PathBuf> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = data_obj.GetData(&fmt) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let hglobal = medium.u.hGlobal;
    if !hglobal.is_invalid() {
        let ptr = GlobalLock(hglobal);
        if !ptr.is_null() {
            let hdrop = HDROP(ptr);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    out.push(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
                }
            }
            let _ = GlobalUnlock(hglobal);
        }
    }
    ReleaseStgMedium(&mut medium);
    out
}

#[implement(IDropTarget)]
struct FileWheelDropTarget {
    hwnd: HWND,
}

impl IDropTarget_Impl for FileWheelDropTarget_Impl {
    fn DragEnter(
        &self,
        p_data_obj: Option<&IDataObject>,
        _grf_key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdw_effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe {
            let files = p_data_obj
                .map(|d| extract_files_from_data_object(d))
                .unwrap_or_default();
            if files.is_empty() {
                // Not a file drag (e.g. text selection in browser/editor): dismiss immediately!
                *pdw_effect = DROPEFFECT_NONE;
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return Ok(());
            }
            WHEEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let new_opts = match st.mode {
                        FileWheelMode::Convert => compatible_convert_formats(&files),
                        FileWheelMode::Edit => compatible_edit_tools(&files),
                    };
                    if !new_opts.is_empty() {
                        st.options = new_opts;
                    }
                    st.files = files;
                }
            });
            update_hover_screen_pt(self.hwnd, pt.x, pt.y);
            *pdw_effect = DROPEFFECT_COPY;
            present_wheel();
            Ok(())
        }
    }

    fn DragOver(
        &self,
        _grf_key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdw_effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe {
            let on_slice = update_hover_screen_pt(self.hwnd, pt.x, pt.y);
            *pdw_effect = if on_slice {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
            Ok(())
        }
    }

    fn DragLeave(&self) -> WinResult<()> {
        unsafe {
            WHEEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.hover_idx = None;
                    st.center_hover = false;
                }
            });
            let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }

    fn Drop(
        &self,
        p_data_obj: Option<&IDataObject>,
        _grf_key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdw_effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe {
            let _ = update_hover_screen_pt(self.hwnd, pt.x, pt.y);
            let dropped = p_data_obj
                .map(|d| extract_files_from_data_object(d))
                .unwrap_or_default();
            let chosen = WHEEL.with(|cell| {
                cell.borrow().as_ref().and_then(|st| {
                    let files = if dropped.is_empty() {
                        st.files.clone()
                    } else {
                        dropped.clone()
                    };
                    st.hover_idx.and_then(|i| {
                        st.options
                            .get(i)
                            .map(|o| (files, o.id.clone(), o.label.clone(), st.dark))
                    })
                })
            });
            *pdw_effect = if chosen.is_some() {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
            let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            if let Some((files, op_id, label, dark)) = chosen {
                run_wheel_job(files, op_id, label, dark);
            }
            Ok(())
        }
    }
}

unsafe fn update_hover_screen_pt(hwnd: HWND, sx: i32, sy: i32) -> bool {
    let mut cpt = POINT { x: sx, y: sy };
    let _ = ScreenToClient(hwnd, &mut cpt);
    let (changed, on_slice) = WHEEL.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            let layout = compute_radial_layout(
                st.options.len(),
                320.0,
                58.0,
                14.0,
                0.40,
                st.size_px as f32 / st.k,
            );
            let half = st.size_px / 2;
            let (nh, nc) = match hit_test_tiles(
                SelectionMode::Pointer,
                (half, half),
                (cpt.x, cpt.y),
                layout,
                st.k,
                st.options.len(),
            ) {
                HitResult::Slice(i) => (Some(i), false),
                HitResult::Center => (None, true),
                HitResult::None => (None, false),
            };
            let changed = nh != st.hover_idx || nc != st.center_hover;
            st.hover_idx = nh;
            st.center_hover = nc;
            return (changed, nh.is_some());
        }
        (false, false)
    });
    if changed {
        present_wheel();
    }
    on_slice
}

fn run_wheel_job(files: Vec<PathBuf>, op_id: String, label: String, dark: bool) {
    let title = operation_display_title(&op_id, &files);
    // Immediate acknowledgement on the main UI thread
    toast_ui::post_toast(
        ToastKind::Info,
        &format!("Starting {label}"),
        Some(&title),
        dark,
    );
    let rt = file_tools::runtime();
    std::thread::spawn(move || match execute_operation_sync(&rt, &files, &op_id, "wheel") {
        Ok(outs) => {
            let detail = if outs.len() == 1 {
                let name = outs[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("output");
                format!("Saved: {name}")
            } else {
                format!("Created {} output files via {label}", outs.len())
            };
            toast_ui::post_toast(ToastKind::Success, "File Tools — Done", Some(&detail), dark);
        }
        Err(e) => {
            toast_ui::post_toast(ToastKind::Error, "Operation failed", Some(&e), dark);
        }
    });
}

pub fn open_file_wheel(cfg: &ConfigV1, mode: FileWheelMode, files: Vec<PathBuf>) {
    open_file_wheel_with_origin(cfg, mode, files, false);
}

pub fn open_file_wheel_from_drag(cfg: &ConfigV1, mode: FileWheelMode) {
    open_file_wheel_with_origin(cfg, mode, Vec::new(), true);
}

fn open_file_wheel_with_origin(
    cfg: &ConfigV1,
    mode: FileWheelMode,
    files: Vec<PathBuf>,
    opened_by_drag: bool,
) {
    close_wheel();

    let options = if files.is_empty() {
        default_options(mode)
    } else {
        match mode {
            FileWheelMode::Convert => compatible_convert_formats(&files),
            FileWheelMode::Edit => compatible_edit_tools(&files),
        }
    };
    if options.is_empty() {
        unsafe {
            toast_ui::show_toast(
                ToastKind::Warning,
                "No compatible operations",
                Some("Drop supported files onto the wheel."),
                cfg.effective_dark(),
            );
        }
        return;
    }

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wheel_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: CLS_FILE_WHEEL,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let (size_px, est_k) = wheel_size_for_point(pt);
        let (wl, wt, wr, wb) = monitor_work_area(pt);
        let (win_x, win_y) = clamp_wheel_origin(pt.x, pt.y, size_px, wl, wt, wr, wb);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLS_FILE_WHEEL,
            w!("Orvyn File Wheel"),
            WS_POPUP,
            win_x,
            win_y,
            size_px,
            size_px,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default();
        if hwnd.0.is_null() {
            return;
        }

        // Register real COM IDropTarget first; fall back to WM_DROPFILES if OLE unavailable.
        let target: IDropTarget = FileWheelDropTarget { hwnd }.into();
        let ole_ok = RegisterDragDrop(hwnd, &target).is_ok();
        if !ole_ok {
            DragAcceptFiles(hwnd, true);
        }

        let dpi = GetDpiForWindow(hwnd).max(96);
        let k = (dpi as f32 / 96.0).max(est_k);
        let accent = cfg.effective_accent_rgb();
        let anim_style = cfg.effective_anim_style();
        let open_ms = cfg.effective_open_ms();

        WHEEL.with(|w| {
            *w.borrow_mut() = Some(FileWheelState {
                hwnd,
                mode,
                files,
                options,
                hover_idx: None,
                center_hover: false,
                dark: cfg.effective_dark(),
                accent,
                theme_name: cfg.effective_theme().to_string(),
                anim_style,
                open_ms,
                open_at: Instant::now(),
                k,
                size_px,
                text: TextEngine::new(),
                win_x,
                win_y,
                ole_registered: ole_ok,
                opened_by_drag,
            });
        });

        present_wheel();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // Keep timer running for entrance animation AND drag-release watchdog when opened by drag.
        if (anim_style != WheelAnimStyle::None && open_ms > 0) || opened_by_drag {
            let _ = SetTimer(hwnd, TIMER_WHEEL_ANIM, 16, None);
        }
    }
}

unsafe fn present_wheel() {
    WHEEL.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return;
        };
        let s = st.size_px as u32;
        let Some(mut pm) = Pixmap::new(s, s) else {
            return;
        };
        let icons: Vec<SliceIcon> = st
            .options
            .iter()
            .map(|o| SliceIcon::Vector(o.icon.to_string()))
            .collect();
        let tiles: Vec<WheelTile> = st
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| WheelTile {
                label: &o.label,
                description: None,
                icon: &icons[i],
                is_folder: false,
                shortcut_hint: None,
                hover: if st.hover_idx == Some(i) { 1.0 } else { 0.0 },
            })
            .collect();
        let layout = compute_radial_layout(tiles.len(), 320.0, 58.0, 14.0, 0.40, s as f32 / st.k);

        let progress = if st.anim_style == WheelAnimStyle::None || st.open_ms == 0 {
            1.0
        } else {
            (st.open_at.elapsed().as_secs_f32() / (st.open_ms as f32 / 1000.0)).clamp(0.0, 1.0)
        };

        let mode_label = match (st.mode, st.files.len(), st.hover_idx.and_then(|i| st.options.get(i))) {
            (FileWheelMode::Convert, 0, _) => "Drop files to convert".to_string(),
            (FileWheelMode::Edit, 0, _) => "Drop files to edit".to_string(),
            (FileWheelMode::Convert, n, Some(o)) => format!("Convert {n} file(s) → {}", o.label),
            (FileWheelMode::Edit, n, Some(o)) => format!("Edit {n} file(s) → {}", o.label),
            (FileWheelMode::Convert, n, None) => format!("Convert {n} file(s)"),
            (FileWheelMode::Edit, n, None) => format!("Edit {n} file(s)"),
        };

        let scene = Scene {
            tiles: &tiles,
            theme: &st.theme_name,
            dark: st.dark,
            accent: st.accent,
            opacity: 0.94,
            blur_radius: 0.0,
            font_size: 13.0,
            anim: 1.0,
            anim_style: st.anim_style,
            anim_progress: progress,
            k: st.k,
            layout,
            center_hover: if st.center_hover { 1.0 } else { 0.0 },
            is_submenu: false,
            center_icon: if st.mode == FileWheelMode::Convert { "redo" } else { "cut" },
            context_pill: Some(&mode_label),
            show_labels: true,
            always_show_labels: true,
            draw_scrim: true,
        };
        render::draw(&mut pm, None, &scene, &mut st.text);

        let hdc_mem: HDC = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: st.size_px,
                biHeight: -st.size_px,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm: HBITMAP =
            CreateDIBSection(hdc_mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
        if !bits.is_null() {
            let len = pm.data().len();
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, len);
            for (src, d) in pm.data().chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                d[0] = src[2];
                d[1] = src[1];
                d[2] = src[0];
                d[3] = src[3];
            }
            let old: HGDIOBJ = SelectObject(hdc_mem, hbm);
            let dst_pt = POINT {
                x: st.win_x,
                y: st.win_y,
            };
            let wsize = SIZE {
                cx: st.size_px,
                cy: st.size_px,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                st.hwnd,
                None,
                Some(&dst_pt),
                Some(&wsize),
                hdc_mem,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbm);
        }
        let _ = DeleteDC(hdc_mem);
    });
}

unsafe extern "system" fn wheel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == TIMER_WHEEL_ANIM => {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON};
            let esc_down = (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0;
            let lbtn_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
            let (should_close, anim_done, keep_timer) = WHEEL.with(|cell| {
                cell.borrow().as_ref().map(|st| {
                    let close = esc_down
                        || (st.opened_by_drag
                            && !lbtn_down
                            && st.open_at.elapsed().as_millis() > 120);
                    let done = st.anim_style == WheelAnimStyle::None
                        || st.open_ms == 0
                        || st.open_at.elapsed().as_secs_f32() >= (st.open_ms as f32 / 1000.0);
                    (close, done, st.opened_by_drag)
                }).unwrap_or((true, true, false))
            });
            if should_close {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            if !anim_done {
                present_wheel();
            } else if !keep_timer {
                let _ = KillTimer(hwnd, TIMER_WHEEL_ANIM);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lp.0 & 0xFFFF) as i16 as i32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            let changed = WHEEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let layout = compute_radial_layout(
                        st.options.len(),
                        320.0,
                        58.0,
                        14.0,
                        0.40,
                        st.size_px as f32 / st.k,
                    );
                    let half = st.size_px / 2;
                    let (nh, nc) = match hit_test_tiles(
                        SelectionMode::Pointer,
                        (half, half),
                        (x, y),
                        layout,
                        st.k,
                        st.options.len(),
                    ) {
                        HitResult::Slice(i) => (Some(i), false),
                        HitResult::Center => (None, true),
                        HitResult::None => (None, false),
                    };
                    if nh != st.hover_idx || nc != st.center_hover {
                        st.hover_idx = nh;
                        st.center_hover = nc;
                        return true;
                    }
                }
                false
            });
            if changed {
                present_wheel();
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wp.0 as *mut _);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            let mut dropped = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    dropped.push(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
                }
            }
            DragFinish(hdrop);
            if !dropped.is_empty() {
                WHEEL.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.options = match st.mode {
                            FileWheelMode::Convert => compatible_convert_formats(&dropped),
                            FileWheelMode::Edit => compatible_edit_tools(&dropped),
                        };
                        st.files = dropped;
                    }
                });
                present_wheel();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let selected = WHEEL.with(|cell| {
                cell.borrow().as_ref().and_then(|st| {
                    st.hover_idx.and_then(|i| {
                        st.options
                            .get(i)
                            .map(|o| (st.files.clone(), o.id.clone(), o.label.clone(), st.dark))
                    })
                })
            });
            let _ = DestroyWindow(hwnd);
            if let Some((files, op_id, label, dark)) = selected {
                run_wheel_job(files, op_id, label, dark);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 as u16 == 0x1B => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_WHEEL_ANIM);
            let ole_reg = WHEEL.with(|cell| cell.borrow_mut().take().map(|s| s.ole_registered).unwrap_or(false));
            if ole_reg {
                let _ = RevokeDragDrop(hwnd);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_all_four_corners_and_negative_monitor_coordinates() {
        // Primary 1920x1080 work area (40px bottom taskbar)
        assert_eq!(clamp_wheel_origin(960, 540, 540, 0, 0, 1920, 1040), (690, 270));
        assert_eq!(clamp_wheel_origin(10, 10, 540, 0, 0, 1920, 1040), (0, 0));
        assert_eq!(clamp_wheel_origin(1910, 10, 540, 0, 0, 1920, 1040), (1380, 0));
        assert_eq!(clamp_wheel_origin(10, 1030, 540, 0, 0, 1920, 1040), (0, 500));
        assert_eq!(clamp_wheel_origin(1910, 1030, 540, 0, 0, 1920, 1040), (1380, 500));

        // Secondary monitor to the left with negative virtual coordinates (-1920..0)
        assert_eq!(clamp_wheel_origin(-1900, 100, 540, -1920, 0, 0, 1080), (-1920, 0));
        assert_eq!(clamp_wheel_origin(-10, 1070, 540, -1920, 0, 0, 1080), (-540, 540));

        // Monitor smaller than wheel size does not panic or invert bounds
        assert_eq!(clamp_wheel_origin(200, 200, 540, 0, 0, 400, 300), (0, 0));
    }
}
