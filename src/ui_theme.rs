use crate::actions::wide;
use crate::render::{readable_foreground, round_rect_path, solid, TextEngine};
use crate::vector_icons;
use std::mem::size_of;
use std::path::PathBuf;
use tiny_skia::{FillRule, PathBuilder, Pixmap, Stroke, Transform};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

const EM_SETCUEBANNER: u32 = 0x1501;

#[derive(Clone, Copy, Debug)]
pub struct UiPalette {
    pub dark: bool,
    pub bg: [u8; 3],
    pub sidebar: [u8; 3],
    pub card: [u8; 3],
    pub elevated: [u8; 3],
    pub border: [u8; 3],
    pub text: [u8; 3],
    pub text_dim: [u8; 3],
    pub text_muted: [u8; 3],
    pub accent: [u8; 3],
    pub danger: [u8; 3],
    pub success: [u8; 3],
    pub warning: [u8; 3],
}

impl UiPalette {
    pub fn for_theme(dark: bool, accent: [u8; 3]) -> Self {
        if dark {
            Self {
                dark: true,
                bg: [12, 14, 19],
                sidebar: [15, 18, 25],
                card: [21, 25, 34],
                elevated: [31, 36, 49],
                border: [44, 51, 68],
                text: [241, 245, 249],
                text_dim: [168, 179, 198],
                text_muted: [110, 123, 146],
                accent,
                danger: [239, 68, 68],
                success: [34, 197, 94],
                warning: [245, 158, 11],
            }
        } else {
            Self {
                dark: false,
                bg: [242, 245, 250],
                sidebar: [231, 236, 245],
                card: [255, 255, 255],
                elevated: [239, 244, 250],
                border: [209, 217, 230],
                text: [15, 23, 42],
                text_dim: [68, 82, 102],
                text_muted: [112, 125, 146],
                accent,
                danger: [220, 38, 38],
                success: [22, 163, 74],
                warning: [217, 119, 6],
            }
        }
    }
}

pub unsafe fn apply_dark_titlebar(hwnd: HWND, dark: bool) {
    let val: BOOL = BOOL::from(dark);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &val as *const _ as *const _,
        size_of::<BOOL>() as u32,
    );
}

pub unsafe fn set_edit_cue(hwnd: HWND, cue: &str) {
    let w = wide(cue);
    // wParam = 1 shows cue banner even while the edit control has focus (until text is typed).
    let _ = SendMessageW(
        hwnd,
        EM_SETCUEBANNER,
        WPARAM(1),
        LPARAM(w.as_ptr() as isize),
    );
}

pub fn middle_truncate(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 9 {
        return text.to_string();
    }
    let keep = (max_chars - 3) / 2;
    let head: String = text.chars().take(keep).collect();
    let tail: String = text.chars().skip(count - (max_chars - 3 - keep)).collect();
    format!("{head}...{tail}")
}

/// Blit a `tiny_skia::Pixmap` (premultiplied RGBA) cleanly to a Win32 GDI `HDC`.
pub unsafe fn present_pixmap_to_hdc(hdc: HDC, pm: &Pixmap, bgra_scratch: &mut Vec<u8>) {
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    if w <= 0 || h <= 0 {
        return;
    }
    let len = (w * h * 4) as usize;
    bgra_scratch.resize(len, 0);
    for (s, d) in pm
        .data()
        .chunks_exact(4)
        .zip(bgra_scratch.chunks_exact_mut(4))
    {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = 255;
    }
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
    let _ = SetDIBitsToDevice(
        hdc,
        0,
        0,
        w as u32,
        h as u32,
        0,
        0,
        0,
        h as u32,
        bgra_scratch.as_ptr() as *const _,
        &bi,
        DIB_RGB_COLORS,
    );
}

#[derive(Clone, Copy, Debug)]
pub struct FRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    #[allow(dead_code)]
    pub fn to_win_rect(&self) -> RECT {
        RECT {
            left: self.x.round() as i32,
            top: self.y.round() as i32,
            right: (self.x + self.w).round() as i32,
            bottom: (self.y + self.h).round() as i32,
        }
    }
}

pub fn draw_card(pm: &mut Pixmap, r: FRect, radius: f32, k: f32, pal: &UiPalette) {
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        pm.fill_path(
            &p,
            &solid(pal.card, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(pal.border, 0.92),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_input_box(
    pm: &mut Pixmap,
    r: FRect,
    radius: f32,
    focused: bool,
    k: f32,
    pal: &UiPalette,
) {
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        let fill = if pal.dark {
            [14, 17, 24]
        } else {
            [248, 250, 253]
        };
        pm.fill_path(
            &p,
            &solid(fill, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let border = if focused { pal.accent } else { pal.border };
        pm.stroke_path(
            &p,
            &solid(border, if focused { 0.95 } else { 0.90 }),
            &Stroke {
                width: (if focused { 1.5 } else { 1.0 }) * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_button(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    label: &str,
    primary: bool,
    danger: bool,
    hovered: bool,
    disabled: bool,
    k: f32,
    pal: &UiPalette,
) {
    draw_button_ex(
        pm, text, r, label, primary, danger, hovered, false, disabled, k, pal,
    );
}

pub fn draw_button_ex(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    label: &str,
    primary: bool,
    danger: bool,
    hovered: bool,
    pressed: bool,
    disabled: bool,
    k: f32,
    pal: &UiPalette,
) {
    let base_bg = if danger {
        pal.danger
    } else if primary {
        pal.accent
    } else {
        pal.elevated
    };
    let bg = if disabled {
        pal.elevated
    } else if pressed && !primary && !danger {
        if pal.dark {
            [25, 30, 41]
        } else {
            [214, 222, 234]
        }
    } else if hovered && !primary && !danger {
        if pal.dark {
            [43, 50, 68]
        } else {
            [226, 233, 243]
        }
    } else {
        base_bg
    };
    let alpha = if disabled {
        0.45
    } else if pressed && (primary || danger) {
        0.82
    } else if hovered && (primary || danger) {
        0.92
    } else {
        1.0
    };
    let inset = if pressed && !disabled { 0.8 * k } else { 0.0 };
    let draw_r = FRect::new(
        r.x + inset,
        r.y + inset,
        (r.w - inset * 2.0).max(4.0),
        (r.h - inset * 2.0).max(4.0),
    );
    let rad = 7.0 * k;
    if let Some(p) = round_rect_path(draw_r.x, draw_r.y, draw_r.w, draw_r.h, rad) {
        pm.fill_path(
            &p,
            &solid(bg, alpha),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if !primary && !danger {
            pm.stroke_path(
                &p,
                &solid(
                    if hovered && !disabled {
                        pal.text_muted
                    } else {
                        pal.border
                    },
                    if disabled { 0.45 } else { 0.95 },
                ),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
    let fg = if disabled {
        pal.text_muted
    } else if primary || danger {
        readable_foreground(base_bg)
    } else {
        pal.text
    };
    text.draw(
        pm,
        label,
        draw_r.x + draw_r.w / 2.0,
        draw_r.y + draw_r.h / 2.0,
        12.2 * k,
        (draw_r.w - 14.0 * k).max(16.0),
        fg,
        if disabled { 0.58 } else { 0.98 },
    );
}

pub fn draw_toggle(pm: &mut Pixmap, r: FRect, on: bool, hovered: bool, k: f32, pal: &UiPalette) {
    let rad = r.h / 2.0;
    let track = if on {
        pal.accent
    } else if hovered {
        if pal.dark {
            [56, 65, 86]
        } else {
            [176, 188, 206]
        }
    } else if pal.dark {
        [42, 49, 66]
    } else {
        [203, 213, 225]
    };
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, rad) {
        pm.fill_path(
            &p,
            &solid(track, if hovered && on { 0.92 } else { 1.0 }),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let knob_r = (r.h * 0.37).max(4.0);
    let knob_x = if on {
        r.x + r.w - r.h / 2.0
    } else {
        r.x + r.h / 2.0
    };
    let knob_y = r.y + r.h / 2.0;
    if let Some(kp) = PathBuilder::from_circle(knob_x, knob_y, knob_r) {
        let knob_col = if on {
            readable_foreground(pal.accent)
        } else {
            [255, 255, 255]
        };
        pm.fill_path(
            &kp,
            &solid(knob_col, 0.98),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let _ = k;
}

pub fn draw_slider(
    pm: &mut Pixmap,
    r: FRect,
    fraction: f32,
    hovered: bool,
    k: f32,
    pal: &UiPalette,
) {
    let f = fraction.clamp(0.0, 1.0);
    let track_h = 5.0 * k;
    let ty = r.y + (r.h - track_h) / 2.0;
    let track_bg = if pal.dark {
        [40, 47, 64]
    } else {
        [214, 221, 234]
    };
    if let Some(tp) = round_rect_path(r.x, ty, r.w, track_h, track_h / 2.0) {
        pm.fill_path(
            &tp,
            &solid(track_bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let fill_w = (r.w * f).max(track_h);
    if let Some(fp) = round_rect_path(r.x, ty, fill_w, track_h, track_h / 2.0) {
        pm.fill_path(
            &fp,
            &solid(pal.accent, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let knob_x = r.x + r.w * f;
    let knob_y = r.y + r.h / 2.0;
    let knob_r = (if hovered { 8.0 } else { 7.0 }) * k;
    if let Some(sh) = PathBuilder::from_circle(knob_x, knob_y + 1.0 * k, knob_r + 1.5 * k) {
        pm.fill_path(
            &sh,
            &solid([0, 0, 0], 0.28),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some(kp) = PathBuilder::from_circle(knob_x, knob_y, knob_r) {
        pm.fill_path(
            &kp,
            &solid([255, 255, 255], 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &kp,
            &solid(pal.accent, 0.92),
            &Stroke {
                width: 1.5 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_segmented(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    labels: &[&str],
    selected: usize,
    hovered_idx: Option<usize>,
    k: f32,
    pal: &UiPalette,
) {
    if labels.is_empty() {
        return;
    }
    let rad = 7.0 * k;
    let bg = if pal.dark {
        [14, 17, 24]
    } else {
        [234, 239, 247]
    };
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, rad) {
        pm.fill_path(
            &p,
            &solid(bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(pal.border, 0.85),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    let seg_w = r.w / labels.len() as f32;
    let pad = 2.5 * k;
    for (i, lbl) in labels.iter().enumerate() {
        let sx = r.x + i as f32 * seg_w + pad;
        let sy = r.y + pad;
        let sw = (seg_w - pad * 2.0).max(4.0);
        let sh = (r.h - pad * 2.0).max(4.0);
        let active = i == selected;
        let hov = hovered_idx == Some(i);
        if active || hov {
            if let Some(sp) = round_rect_path(sx, sy, sw, sh, 5.0 * k) {
                let sbg = if active {
                    pal.accent
                } else if pal.dark {
                    [32, 37, 50]
                } else {
                    [221, 228, 239]
                };
                pm.fill_path(
                    &sp,
                    &solid(sbg, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        let fg = if active {
            readable_foreground(pal.accent)
        } else if hov {
            pal.text
        } else {
            pal.text_dim
        };
        text.draw(
            pm,
            lbl,
            sx + sw / 2.0,
            sy + sh / 2.0,
            11.4 * k,
            (sw - 6.0 * k).max(8.0),
            fg,
            0.96,
        );
    }
}

pub fn draw_nav_item(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    icon_id: &str,
    label: &str,
    active: bool,
    hovered: bool,
    k: f32,
    pal: &UiPalette,
) {
    if active || hovered {
        let bg = if active {
            pal.elevated
        } else if pal.dark {
            [24, 28, 38]
        } else {
            [225, 231, 241]
        };
        if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, 8.0 * k) {
            pm.fill_path(
                &p,
                &solid(bg, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            if active {
                pm.stroke_path(
                    &p,
                    &solid(pal.border, 0.9),
                    &Stroke {
                        width: 1.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        if active {
            if let Some(bar) = round_rect_path(
                r.x + 3.0 * k,
                r.y + 7.0 * k,
                3.0 * k,
                r.h - 14.0 * k,
                1.5 * k,
            ) {
                pm.fill_path(
                    &bar,
                    &solid(pal.accent, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    let fg = if active || hovered {
        pal.text
    } else {
        pal.text_dim
    };
    let icon_col = if active { pal.accent } else { pal.text_dim };
    vector_icons::draw_vector_icon(
        pm,
        icon_id,
        r.x + 20.0 * k,
        r.y + r.h / 2.0,
        15.0 * k,
        icon_col,
        0.96,
    );
    text.draw_left(
        pm,
        label,
        r.x + 36.0 * k,
        r.y + r.h / 2.0,
        12.5 * k,
        (r.w - 44.0 * k).max(20.0),
        fg,
        0.98,
    );
}

pub fn draw_color_swatch(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    rgb: [u8; 3],
    selected: bool,
    hovered: bool,
    k: f32,
    pal: &UiPalette,
) {
    if selected || hovered {
        if let Some(ring) = PathBuilder::from_circle(cx, cy, radius + 3.0 * k) {
            pm.stroke_path(
                &ring,
                &solid(if selected { pal.text } else { pal.text_dim }, 0.9),
                &Stroke {
                    width: 1.6 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
    if let Some(p) = PathBuilder::from_circle(cx, cy, radius) {
        pm.fill_path(
            &p,
            &solid(rgb, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if rgb == [255, 255, 255] && !pal.dark {
            pm.stroke_path(
                &p,
                &solid(pal.border, 0.9),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
}

pub fn draw_scrollbar(
    pm: &mut Pixmap,
    track: FRect,
    scroll_y: f32,
    max_scroll: f32,
    view_h: f32,
    k: f32,
    pal: &UiPalette,
) {
    if max_scroll <= 1.0 || track.h <= 20.0 {
        return;
    }
    let total_h = view_h + max_scroll;
    let thumb_h = ((view_h / total_h) * track.h).clamp(24.0 * k, track.h);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + frac * (track.h - thumb_h);
    if let Some(p) = round_rect_path(track.x, thumb_y, track.w, thumb_h, track.w / 2.0) {
        pm.fill_path(
            &p,
            &solid(pal.text_muted, 0.45),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Open a standard Windows file chooser for executables or custom icons.
pub unsafe fn open_file_dialog(
    owner: HWND,
    title: &str,
    filter_pairs: &[(&str, &str)],
) -> Option<PathBuf> {
    let mut filter_u16: Vec<u16> = Vec::new();
    for (desc, pat) in filter_pairs {
        filter_u16.extend(desc.encode_utf16());
        filter_u16.push(0);
        filter_u16.extend(pat.encode_utf16());
        filter_u16.push(0);
    }
    filter_u16.push(0);

    let mut file_buf = vec![0u16; 1024];
    let wtitle = wide(title);
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter_u16.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(wtitle.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if GetOpenFileNameW(&mut ofn).as_bool() {
        let len = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..len]);
        if !path.trim().is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

/// Run a UI creation closure inside a Common Controls v6 activation context (resource #2)
/// so ComCtl32 v6 features like `EM_SETCUEBANNER` work without conflicting with rustc's #1 manifest.
pub unsafe fn with_comctl6_actctx<R>(
    hinst: windows::Win32::Foundation::HINSTANCE,
    f: impl FnOnce() -> R,
) -> R {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct ActCtxW {
        cbSize: u32,
        dwFlags: u32,
        lpSource: *const u16,
        wProcessorArchitecture: u16,
        wLangId: u16,
        lpAssemblyDirectory: *const u16,
        lpResourceName: *const u16,
        lpApplicationName: *const u16,
        hModule: isize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateActCtxW(pActCtx: *const ActCtxW) -> isize;
        fn ActivateActCtx(hActCtx: isize, lpCookie: *mut usize) -> i32;
        fn DeactivateActCtx(dwFlags: u32, ulCookie: usize) -> i32;
        fn ReleaseActCtx(hActCtx: isize);
    }

    const ACTCTX_FLAG_RESOURCE_NAME_VALID: u32 = 0x008;
    const ACTCTX_FLAG_HMODULE_VALID: u32 = 0x080;
    const INVALID_HANDLE: isize = -1;

    let ctx = ActCtxW {
        cbSize: size_of::<ActCtxW>() as u32,
        dwFlags: ACTCTX_FLAG_RESOURCE_NAME_VALID | ACTCTX_FLAG_HMODULE_VALID,
        lpSource: std::ptr::null(),
        wProcessorArchitecture: 0,
        wLangId: 0,
        lpAssemblyDirectory: std::ptr::null(),
        lpResourceName: 2 as *const u16,
        lpApplicationName: std::ptr::null(),
        hModule: hinst.0 as isize,
    };
    let h_act = CreateActCtxW(&ctx);
    let mut cookie: usize = 0;
    let activated = h_act != INVALID_HANDLE && ActivateActCtx(h_act, &mut cookie) != 0;
    let res = f();
    if activated {
        DeactivateActCtx(0, cookie);
    }
    if h_act != INVALID_HANDLE {
        ReleaseActCtx(h_act);
    }
    res
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProcessMemoryInfo {
    pub working_set_mb: f32,
    pub private_mb: f32,
}

/// Measure Orvyn's own process working-set and private memory in MiB via Win32 `GetProcessMemoryInfo`.
pub fn current_process_memory() -> ProcessMemoryInfo {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let ok =
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc as *mut _ as *mut _, pmc.cb) };
    if ok.is_ok() {
        const MB: f32 = 1024.0 * 1024.0;
        ProcessMemoryInfo {
            working_set_mb: pmc.WorkingSetSize as f32 / MB,
            private_mb: pmc.PrivateUsage as f32 / MB,
        }
    } else {
        ProcessMemoryInfo::default()
    }
}

/// Open an external http/https URL in the user's default browser.
pub unsafe fn open_external_url(url: &str) {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return;
    }
    let wide_url = crate::actions::wide(trimmed);
    let _ = windows::Win32::UI::Shell::ShellExecuteW(
        None,
        windows::core::w!("open"),
        windows::core::PCWSTR(wide_url.as_ptr()),
        windows::core::PCWSTR::null(),
        windows::core::PCWSTR::null(),
        windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
    );
}

/// Small circular info badge (`i`) used beside advanced settings for contextual help.
pub fn draw_info_badge(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    cx: f32,
    cy: f32,
    radius: f32,
    active: bool,
    hovered: bool,
    k: f32,
    pal: &UiPalette,
) {
    let r = FRect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        let bg = if active {
            pal.accent
        } else if hovered {
            pal.elevated
        } else {
            pal.card
        };
        pm.fill_path(
            &p,
            &solid(bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(
                if active || hovered {
                    pal.accent
                } else {
                    pal.border
                },
                0.9,
            ),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    let fg = if active {
        [255, 255, 255]
    } else {
        pal.text_dim
    };
    text.draw(pm, "i", cx, cy, radius * 1.35, radius * 2.0, fg, 0.96);
}

/// Load Orvyn's embedded application icon (resource ID 1) and apply both big and small
/// icons via `WM_SETICON` so title bars, taskbar, and Alt+Tab always display the crisp icon.
pub unsafe fn apply_window_app_icon(hwnd: windows::Win32::Foundation::HWND) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadImageW, SendMessageW, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON,
        LR_DEFAULTSIZE, LR_SHARED, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, WM_SETICON,
    };

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let cx_big = GetSystemMetrics(SM_CXICON).max(32);
    let cy_big = GetSystemMetrics(SM_CYICON).max(32);
    let cx_sm = GetSystemMetrics(SM_CXSMICON).max(16);
    let cy_sm = GetSystemMetrics(SM_CYSMICON).max(16);

    if let Ok(h) = LoadImageW(
        hinst,
        PCWSTR(1 as *const u16),
        IMAGE_ICON,
        cx_big,
        cy_big,
        LR_SHARED,
    ) {
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(h.0 as isize));
    } else if let Ok(h) = LoadImageW(
        hinst,
        PCWSTR(1 as *const u16),
        IMAGE_ICON,
        0,
        0,
        LR_DEFAULTSIZE | LR_SHARED,
    ) {
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(h.0 as isize));
    }

    if let Ok(h) = LoadImageW(
        hinst,
        PCWSTR(1 as *const u16),
        IMAGE_ICON,
        cx_sm,
        cy_sm,
        LR_SHARED,
    ) {
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            WPARAM(ICON_SMALL as usize),
            LPARAM(h.0 as isize),
        );
    } else {
        let icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(hinst, PCWSTR(1 as *const u16))
            .unwrap_or(HICON::default());
        if !icon.is_invalid() {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_SMALL as usize),
                LPARAM(icon.0 as isize),
            );
        }
    }
}

/// Load the shared app `(big_icon, small_icon)` handles for `WNDCLASSEXW`.
pub unsafe fn load_class_app_icons(
    hinst: windows::Win32::Foundation::HINSTANCE,
) -> (
    windows::Win32::UI::WindowsAndMessaging::HICON,
    windows::Win32::UI::WindowsAndMessaging::HICON,
) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadIconW, LoadImageW, HICON, IMAGE_ICON, LR_SHARED, SM_CXICON,
        SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    };

    let big = LoadImageW(
        hinst,
        PCWSTR(1 as *const u16),
        IMAGE_ICON,
        GetSystemMetrics(SM_CXICON).max(32),
        GetSystemMetrics(SM_CYICON).max(32),
        LR_SHARED,
    )
    .map(|h| HICON(h.0))
    .unwrap_or_else(|_| LoadIconW(hinst, PCWSTR(1 as *const u16)).unwrap_or_default());

    let small = LoadImageW(
        hinst,
        PCWSTR(1 as *const u16),
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON).max(16),
        GetSystemMetrics(SM_CYSMICON).max(16),
        LR_SHARED,
    )
    .map(|h| HICON(h.0))
    .unwrap_or(big);

    (big, small)
}

/// Open the native Windows Color Picker dialog (`ChooseColorW`), returning `Some([r, g, b])`
/// when the user clicks OK or `None` if cancelled.
pub unsafe fn pick_color_dialog(
    owner: windows::Win32::Foundation::HWND,
    initial: [u8; 3],
) -> Option<[u8; 3]> {
    use std::cell::RefCell;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::Controls::Dialogs::{
        ChooseColorW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
    };

    thread_local! {
        static CUSTOM_COLORS: RefCell<[COLORREF; 16]> = RefCell::new([COLORREF(0x00FFFFFF); 16]);
    }

    let init_ref = COLORREF(
        (initial[0] as u32) | ((initial[1] as u32) << 8) | ((initial[2] as u32) << 16),
    );

    CUSTOM_COLORS.with(|cell| {
        let mut custom = cell.borrow_mut();
        let mut cc = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: owner,
            rgbResult: init_ref,
            lpCustColors: custom.as_mut_ptr(),
            Flags: CC_FULLOPEN | CC_RGBINIT | CC_ANYCOLOR,
            ..Default::default()
        };
        if ChooseColorW(&mut cc).as_bool() {
            let c = cc.rgbResult.0;
            Some([(c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8])
        } else {
            None
        }
    })
}
