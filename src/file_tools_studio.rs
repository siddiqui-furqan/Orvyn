//! Separate native Win32 + `tiny-skia` + `fontdue` window for Orvyn File Tools Studio.
//! Visually unified with Obsidian Mist, Frosted Alabaster, and Windows System themes.

use crate::config::ConfigV1;
use crate::file_tools::api;
use crate::file_tools::builtin_workers::normalize_ext;
use crate::file_tools::engine::{EngineHealth, EngineKind};
use crate::file_tools::queue::JobState;
use crate::file_tools::output::summarize_error;
use crate::file_tools::{self, FileToolsRuntime};
use crate::render::{round_rect_path, solid, TextEngine};
use crate::ui_design::{
    draw_button_v2, draw_glass_pill, draw_group_heading, draw_segmented_track, draw_separator,
    draw_toggle_v2, ButtonVariant, ControlState, ThemeTokens, TypeScale,
};
use crate::ui_theme::{apply_dark_titlebar, FRect};
use crate::vector_icons;
use std::cell::RefCell;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, SHBrowseForFolderW, SHGetPathFromIDListW,
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, HDROP,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLS_STUDIO: PCWSTR = w!("OrvynFileToolsStudio");
const WM_STUDIO_REFRESH: u32 = WM_APP + 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioPage {
    Overview,
    Convert,
    Edit,
    Batch,
    WatchFolders,
    JobQueue,
    History,
    Engines,
    Preferences,
}

impl StudioPage {
    pub const ALL: &'static [StudioPage] = &[
        StudioPage::Overview,
        StudioPage::Convert,
        StudioPage::Edit,
        StudioPage::Batch,
        StudioPage::WatchFolders,
        StudioPage::JobQueue,
        StudioPage::History,
        StudioPage::Engines,
        StudioPage::Preferences,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StudioPage::Overview => "Overview",
            StudioPage::Convert => "Convert",
            StudioPage::Edit => "Edit",
            StudioPage::Batch => "Batch",
            StudioPage::WatchFolders => "Watch Folders",
            StudioPage::JobQueue => "Job Queue",
            StudioPage::History => "History",
            StudioPage::Engines => "Engines",
            StudioPage::Preferences => "Preferences",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            StudioPage::Overview => "home",
            StudioPage::Convert => "redo",
            StudioPage::Edit => "cut",
            StudioPage::Batch => "copy",
            StudioPage::WatchFolders => "folder",
            StudioPage::JobQueue => "task_mgr",
            StudioPage::History => "file",
            StudioPage::Engines => "settings",
            StudioPage::Preferences => "workspace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StudioHit {
    Nav(StudioPage),
    AddFiles,
    ClearFiles,
    SelectTargetFmt(usize),
    SelectQuality(usize),
    StartConvert,
    SelectEditTool(usize),
    RunEditTool,
    ToggleEngine(usize),
    RefreshEngines,
    ClearHistory,
    ClearCompletedJobs,
    ClearFailedJobs,
    CancelJob(usize),
    RetryJob(usize),
    ToggleJobDetails(usize),
    CopyJobDetails(usize),
    OpenJobFolder(usize),
    OpenFolder(usize),
    OpenDataDir,
    PickOutputDir,
    ResetOutputDir,
    RemoveFile(usize),
    ToggleExplorerMenu,
    ToggleWatchRule(usize),
}

const JPEG_QUALITIES: &[u8] = &[70, 85, 92, 100];

const EDIT_TOOLS: &[(&str, &str, &str, &str)] = &[
    ("Resize Image 50%", "Downscale image width & height by 50% (Lanczos3)", "Built-in · MIT", "img.resize50"),
    ("Rotate Image 90°", "Lossless clockwise rotation (PNG/JPG/WebP/BMP/TIFF)", "Built-in · MIT", "img.rot90"),
    ("Flip Image Horizontal", "Mirror image left-to-right", "Built-in · MIT", "img.fliph"),
    ("Strip EXIF / GPS Metadata", "Clean pixel re-encode removing location & camera tags", "Built-in · MIT", "img.strip"),
    ("Watermark Image (ORVYN)", "Composite semi-transparent brand watermark", "Built-in · MIT", "img.watermark"),
    ("Create ZIP Archive", "Compress selected files into a single Deflate ZIP", "Built-in · MIT", "archive.zip"),
    ("Extract Archive", "Extract ZIP (native) or 7z/RAR/TAR (via 7-Zip)", "Built-in / 7-Zip", "archive.extract"),
    ("Merge PDFs", "Combine 2+ selected PDFs into one document", "Built-in · MIT", "pdf.merge"),
    ("Rotate PDF 90°", "Rotate all pages clockwise", "Built-in · MIT", "pdf.rot90"),
    ("Inspect PDF / File Hash", "Page count, object count, magic header & FNV-1a", "Built-in · MIT", "file.inspect"),
];

struct StudioState {
    hwnd: HWND,
    page: StudioPage,
    dark: bool,
    accent: [u8; 3],
    k: f32,
    text: TextEngine,
    hits: Vec<(FRect, StudioHit)>,
    hovered: Option<StudioHit>,
    selected_files: Vec<PathBuf>,
    target_format_idx: usize,
    quality_idx: usize,
    edit_tool_idx: usize,
    status_banner: Option<(String, bool)>,
    expanded_job_id: Option<String>,
    custom_output_dir: Option<PathBuf>,
    scroll_y: f32,
    rt: Arc<Mutex<FileToolsRuntime>>,
    pm: Option<Pixmap>,
    fb: Vec<u8>,
}

const TARGET_FORMATS: &[&str] = &["png", "jpg", "webp", "bmp", "ico", "pdf", "zip", "vtt", "srt", "txt", "json"];

impl StudioState {
    fn tokens(&self) -> ThemeTokens {
        ThemeTokens::for_theme(self.dark, self.accent)
    }

    fn is_hov(&self, id: StudioHit) -> bool {
        self.hovered == Some(id)
    }
}

thread_local! {
    static STUDIO: RefCell<Option<StudioState>> = const { RefCell::new(None) };
}

pub fn open_studio(cfg: &ConfigV1) {
    let dark = cfg.effective_dark();
    let accent = cfg.effective_accent_rgb();

    let existing = STUDIO.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = existing {
        unsafe {
            if IsWindow(hwnd).as_bool() {
                STUDIO.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.dark = dark;
                        st.accent = accent;
                    }
                });
                apply_dark_titlebar(hwnd, dark);
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
        }
    }

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let (h_icon, _h_icon_sm) = crate::ui_theme::load_class_app_icons(hinst.into());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(studio_wnd_proc),
            hInstance: hinst.into(),
            hIcon: h_icon,
            lpszClassName: CLS_STUDIO,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            style: CS_HREDRAW | CS_VREDRAW,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLS_STUDIO,
            w!("Orvyn File Tools Studio"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1280,
            820,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default();
        if hwnd.0.is_null() {
            return;
        }
        crate::ui_theme::apply_window_app_icon(hwnd);
        DragAcceptFiles(hwnd, true);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let k = dpi as f32 / 96.0;
        let rt = file_tools::runtime();

        STUDIO.with(|s| {
            *s.borrow_mut() = Some(StudioState {
                hwnd,
                page: StudioPage::Overview,
                dark,
                accent,
                k,
                text: TextEngine::new(),
                hits: Vec::new(),
                hovered: None,
                selected_files: Vec::new(),
                target_format_idx: 0,
                quality_idx: 1,
                edit_tool_idx: 0,
                status_banner: None,
                expanded_job_id: None,
                custom_output_dir: None,
                scroll_y: 0.0,
                rt,
                pm: None,
                fb: Vec::new(),
            });
        });

        apply_dark_titlebar(hwnd, dark);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

pub fn on_system_theme_change(cfg: &ConfigV1) {
    let dark = cfg.effective_dark();
    let accent = cfg.effective_accent_rgb();
    STUDIO.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.dark = dark;
            st.accent = accent;
            unsafe {
                apply_dark_titlebar(st.hwnd, dark);
                let _ = InvalidateRect(st.hwnd, None, false);
            }
        }
    });
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub unsafe fn pick_files_dialog(hwnd: HWND) -> Vec<PathBuf> {
    let mut buf = vec![0u16; 8192];
    let filter: Vec<u16> = "All Files (*.*)\0*.*\0Subtitles (*.srt;*.vtt)\0*.srt;*.vtt\0Data (*.csv;*.json;*.toml)\0*.csv;*.json;*.toml\0\0"
        .encode_utf16()
        .collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT,
        ..Default::default()
    };
    if !GetOpenFileNameW(&mut ofn).as_bool() {
        return Vec::new();
    }
    let parts: Vec<String> = buf
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    match parts.len() {
        0 => Vec::new(),
        1 => vec![PathBuf::from(&parts[0])],
        _ => {
            let dir = PathBuf::from(&parts[0]);
            parts[1..].iter().map(|n| dir.join(n)).collect()
        }
    }
}

fn wrap_text_lines(
    text: &mut TextEngine,
    raw: &str,
    px: f32,
    max_w: f32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let max_w = max_w.max(40.0);
    for para in raw.split('\n') {
        let trimmed = para.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cur = String::new();
        for word in trimmed.split_whitespace() {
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
                    cur = String::new();
                }
                // Break overly long tokens (e.g. Windows paths without spaces) cleanly.
                let mut chunk = String::new();
                for ch in word.chars() {
                    let test = format!("{chunk}{ch}");
                    if !chunk.is_empty() && text.width(&test, px) > max_w {
                        lines.push(chunk);
                        if lines.len() >= max_lines {
                            if let Some(last) = lines.last_mut() {
                                if !last.ends_with('…') {
                                    last.push('…');
                                }
                            }
                            return lines;
                        }
                        chunk = ch.to_string();
                    } else {
                        chunk = test;
                    }
                }
                cur = chunk;
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
            if lines.len() >= max_lines {
                return lines;
            }
        }
    }
    lines
}

unsafe fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    if OpenClipboard(hwnd).is_err() {
        return false;
    }
    let _ = EmptyClipboard();
    let ok = if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
        let ptr = GlobalLock(hmem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(13, windows::Win32::Foundation::HANDLE(hmem.0)).is_ok()
        } else {
            false
        }
    } else {
        false
    };
    let _ = CloseClipboard();
    ok
}

pub unsafe fn pick_folder_dialog(hwnd: HWND) -> Option<PathBuf> {
    let title: Vec<u16> = "Choose output folder for Orvyn File Tools\0"
        .encode_utf16()
        .collect();
    let bi = BROWSEINFOW {
        hwndOwner: hwnd,
        lpszTitle: PCWSTR(title.as_ptr()),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    let pidl = SHBrowseForFolderW(&bi);
    if pidl.is_null() {
        return None;
    }
    let mut buf = [0u16; 260];
    let ok = SHGetPathFromIDListW(pidl, &mut buf).as_bool();
    if ok {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let p = String::from_utf16_lossy(&buf[..end]);
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    None
}

fn spawn_studio_operation(
    hwnd: HWND,
    rt: Arc<Mutex<FileToolsRuntime>>,
    files: Vec<PathBuf>,
    op_id: String,
    jpeg_quality: Option<u8>,
    output_dir_override: Option<PathBuf>,
    dark: bool,
) {
    let raw_hwnd = hwnd.0 as isize;
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    std::thread::spawn(move || {
        let res = api::execute_operation_with_options(
            &rt,
            &files,
            &op_id,
            "studio",
            &cancel,
            output_dir_override.as_deref(),
            jpeg_quality,
            || unsafe {
                let _ = PostMessageW(
                    HWND(raw_hwnd as *mut _),
                    WM_STUDIO_REFRESH,
                    WPARAM(0),
                    LPARAM(0),
                );
            },
        );
        match res {
            Ok(outs) => {
                let detail = if outs.len() == 1 {
                    format!(
                        "Saved: {}",
                        outs[0]
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("output")
                    )
                } else {
                    format!("Completed {} output file(s)", outs.len())
                };
                crate::toast_ui::post_toast(
                    crate::toast_ui::ToastKind::Success,
                    "File Tools — Completed",
                    Some(&detail),
                    dark,
                );
            }
            Err(e) => {
                let (summary, _) = summarize_error(&e);
                crate::toast_ui::post_toast(
                    crate::toast_ui::ToastKind::Error,
                    "Operation failed",
                    Some(&summary),
                    dark,
                );
            }
        }
        unsafe {
            let _ = PostMessageW(
                HWND(raw_hwnd as *mut _),
                WM_STUDIO_REFRESH,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

fn render_studio(st: &mut StudioState, w: u32, h: u32) {
    if w < 100 || h < 100 {
        return;
    }
    let need_new = st
        .pm
        .as_ref()
        .map(|p| p.width() != w || p.height() != h)
        .unwrap_or(true);
    if need_new {
        st.pm = Pixmap::new(w, h);
    }
    let Some(mut pm) = st.pm.take() else {
        return;
    };
    let k = st.k;
    let tok = st.tokens();
    let ts = TypeScale::scaled(k);
    st.hits.clear();

    // Base background
    pm.fill(tiny_skia::Color::from_rgba8(tok.bg[0], tok.bg[1], tok.bg[2], 255));

    let sidebar_w = 204.0 * k;
    let top_h = 52.0 * k;

    // Left navigation sidebar
    if let Some(sp) = round_rect_path(0.0, 0.0, sidebar_w, h as f32, 0.0) {
        pm.fill_path(&sp, &solid(tok.sidebar, 1.0), FillRule::Winding, Transform::identity(), None);
    }
    if let Some(div) = round_rect_path(sidebar_w - 1.0, 0.0, 1.0, h as f32, 0.0) {
        pm.fill_path(&div, &solid(tok.border_subtle, 0.9), FillRule::Winding, Transform::identity(), None);
    }

    // Brand mark
    vector_icons::draw_vector_icon(&mut pm, "orvyn", 26.0 * k, 26.0 * k, 18.0 * k, tok.accent, 1.0);
    st.text.draw_heading_left(&mut pm, "File Tools Studio", 44.0 * k, 26.0 * k, ts.card_title, sidebar_w - 52.0 * k, tok.text_primary, 0.98);

    // Nav items
    let mut ny = 64.0 * k;
    for page in StudioPage::ALL {
        let nr = FRect::new(10.0 * k, ny, sidebar_w - 20.0 * k, 34.0 * k);
        let id = StudioHit::Nav(*page);
        let sel = st.page == *page;
        let hov = st.is_hov(id);
        if sel || hov {
            if let Some(p) = round_rect_path(nr.x, nr.y, nr.w, nr.h, 8.0 * k) {
                let bg = if sel {
                    crate::ui_design::mix_rgb(tok.surface_elevated, tok.accent, if tok.dark { 0.22 } else { 0.12 })
                } else {
                    tok.surface_hover
                };
                pm.fill_path(&p, &solid(bg, 0.95), FillRule::Winding, Transform::identity(), None);
            }
        }
        if sel {
            if let Some(bar) = round_rect_path(nr.x + 2.0 * k, nr.y + 8.0 * k, 3.0 * k, nr.h - 16.0 * k, 1.5 * k) {
                pm.fill_path(&bar, &solid(tok.accent, 1.0), FillRule::Winding, Transform::identity(), None);
            }
        }
        let fg = if sel { tok.accent } else if hov { tok.text_primary } else { tok.text_secondary };
        vector_icons::draw_vector_icon(&mut pm, page.icon(), nr.x + 18.0 * k, nr.y + nr.h * 0.5, 15.0 * k, fg, 0.96);
        st.text.draw_heading_left(
            &mut pm,
            page.label(),
            nr.x + 36.0 * k,
            nr.y + nr.h * 0.5,
            ts.supporting,
            nr.w - 42.0 * k,
            if sel { tok.text_primary } else { tok.text_secondary },
            0.96,
        );
        st.hits.push((nr, id));
        ny += 38.0 * k;
    }

    // Content area header background is drawn at the end so scrolling content clips cleanly under it.
    let cx = sidebar_w + 28.0 * k;
    let cw = (w as f32 - sidebar_w - 56.0 * k).max(200.0);

    let mut cy = top_h + 20.0 * k - st.scroll_y;
    if let Some((ref msg, is_err)) = st.status_banner {
        let banner_lines = wrap_text_lines(&mut st.text, msg, ts.supporting, cw - 28.0 * k, 3);
        let line_h = 18.0 * k;
        let bh = (banner_lines.len().max(1) as f32 * line_h + 16.0 * k).max(36.0 * k);
        let br = FRect::new(cx, cy, cw, bh);
        if let Some(p) = round_rect_path(br.x, br.y, br.w, br.h, 10.0 * k) {
            let tint = if is_err { tok.danger } else { tok.success };
            pm.fill_path(&p, &solid(tint, 0.14), FillRule::Winding, Transform::identity(), None);
            pm.stroke_path(&p, &solid(tint, 0.45), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
        }
        let mut by = br.y + 8.0 * k + line_h * 0.5;
        for line in &banner_lines {
            st.text.draw_left(&mut pm, line, br.x + 14.0 * k, by, ts.supporting, br.w - 28.0 * k, tok.text_primary, 0.96);
            by += line_h;
        }
        cy += bh + 12.0 * k;
    }

    let (engines_snap, jobs_snap, history_snap, watch_snap) = st
        .rt
        .lock()
        .map(|g| {
            (
                g.registry.engines.clone(),
                g.queue.jobs.clone(),
                g.queue.history.clone(),
                g.watch_rules.clone(),
            )
        })
        .unwrap_or_default();

    match st.page {
        StudioPage::Overview => {
            let healthy = engines_snap.iter().filter(|e| e.health == EngineHealth::Healthy).count();
            let active = jobs_snap.iter().filter(|j| matches!(j.state, JobState::Running { .. })).count();
            let failed = jobs_snap.iter().filter(|j| matches!(j.state, JobState::Failed { .. })).count();

            let card_gap = 14.0 * k;
            let card_w = (cw - card_gap * 2.0) / 3.0;
            for (i, (title, val, col)) in [
                ("Healthy Engines", format!("{healthy} / {}", engines_snap.len()), tok.success),
                ("Active Jobs", active.to_string(), tok.accent),
                ("Completed / Failed", format!("{} / {}", history_snap.iter().filter(|h| h.success).count(), failed), if failed > 0 { tok.danger } else { tok.text_primary }),
            ]
            .into_iter()
            .enumerate()
            {
                let cr = FRect::new(cx + i as f32 * (card_w + card_gap), cy, card_w, 76.0 * k);
                if let Some(p) = round_rect_path(cr.x, cr.y, cr.w, cr.h, 12.0 * k) {
                    pm.fill_path(&p, &solid(tok.surface, 1.0), FillRule::Winding, Transform::identity(), None);
                    pm.stroke_path(&p, &solid(tok.border_subtle, 0.8), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                }
                st.text.draw_left(&mut pm, title, cr.x + 16.0 * k, cr.y + 22.0 * k, ts.supporting, cr.w - 32.0 * k, tok.text_muted, 0.94);
                st.text.draw_heading_left(&mut pm, &val, cr.x + 16.0 * k, cr.y + 52.0 * k, ts.page_title, cr.w - 32.0 * k, col, 0.98);
            }
            cy += 98.0 * k;

            // Drop zone
            let dr = FRect::new(cx, cy, cw, 112.0 * k);
            if let Some(p) = round_rect_path(dr.x, dr.y, dr.w, dr.h, 14.0 * k) {
                pm.fill_path(&p, &solid(tok.surface, 0.92), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &solid(tok.border_strong, 0.65), &Stroke { width: 1.2 * k, ..Stroke::default() }, Transform::identity(), None);
            }
            st.text.draw_heading(&mut pm, "Drop files anywhere in this window to convert", dr.x + dr.w * 0.5, dr.y + 44.0 * k, ts.card_title, dr.w - 40.0 * k, tok.text_primary, 0.96);
            st.text.draw(&mut pm, "Built-in: PNG/JPG/WebP/BMP/GIF/TIFF/ICO, PDF, ZIP, SRT/VTT/TXT, CSV→JSON. Optional: 7-Zip & FFmpeg.", dr.x + dr.w * 0.5, dr.y + 72.0 * k, ts.supporting, dr.w - 40.0 * k, tok.text_secondary, 0.92);
            st.hits.push((dr, StudioHit::AddFiles));
            cy += 134.0 * k;

            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, "Recent Activity", None, k, &tok);
            if history_snap.is_empty() {
                st.text.draw_left(&mut pm, "No conversions yet. Drop files or click Add Files to run your first job.", cx, cy + 12.0 * k, ts.body, cw, tok.text_muted, 0.92);
            } else {
                for h in history_snap.iter().rev().take(5) {
                    let st_lbl = if h.success { "Done" } else { "Failed" };
                    let col = if h.success { tok.success } else { tok.danger };
                    st.text.draw_heading_left(&mut pm, st_lbl, cx, cy + 12.0 * k, ts.supporting, 60.0 * k, col, 0.96);
                    st.text.draw_left(&mut pm, &format!("{}  →  {}", h.input_name, h.target_label), cx + 64.0 * k, cy + 12.0 * k, ts.body, cw - 70.0 * k, tok.text_primary, 0.96);
                    cy += 28.0 * k;
                }
            }
        }
        StudioPage::Convert | StudioPage::Batch => {
            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, "Target Format", None, k, &tok);
            let track = FRect::new(cx, cy, cw.min(700.0 * k), 34.0 * k);
            draw_segmented_track(&mut pm, track, 9.0 * k, k, &tok);
            let pad = 3.0 * k;
            let fw = (track.w - pad * 2.0 - 4.0 * k * (TARGET_FORMATS.len() - 1) as f32) / TARGET_FORMATS.len() as f32;
            for (i, fmt) in TARGET_FORMATS.iter().enumerate() {
                let fr = FRect::new(track.x + pad + i as f32 * (fw + 4.0 * k), track.y + pad, fw, track.h - pad * 2.0);
                let id = StudioHit::SelectTargetFmt(i);
                let sel = st.target_format_idx == i;
                let hov = st.is_hov(id);
                if sel || hov {
                    draw_glass_pill(&mut pm, fr, sel, hov, k, &tok);
                }
                st.text.draw_heading(&mut pm, &fmt.to_ascii_uppercase(), fr.x + fr.w * 0.5, fr.y + fr.h * 0.5, ts.meta, fw - 4.0 * k, if sel { tok.text_primary } else { tok.text_secondary }, 0.96);
                st.hits.push((fr, id));
            }
            let run_r = FRect::new(track.x + track.w + 14.0 * k, cy, 148.0 * k, 34.0 * k);
            let run_hov = st.is_hov(StudioHit::StartConvert);
            let run_dis = st.selected_files.is_empty();
            draw_button_v2(&mut pm, &mut st.text, run_r, "Start Conversion", None, ButtonVariant::Primary, ControlState { hovered: run_hov, disabled: run_dis, ..ControlState::normal() }, k, &tok);
            if !run_dis {
                st.hits.push((run_r, StudioHit::StartConvert));
            }
            if !st.selected_files.is_empty() {
                let clr_r = FRect::new(run_r.x + run_r.w + 10.0 * k, cy, 84.0 * k, 34.0 * k);
                let clr_hov = st.is_hov(StudioHit::ClearFiles);
                draw_button_v2(&mut pm, &mut st.text, clr_r, "Clear", None, ButtonVariant::Ghost, ControlState { hovered: clr_hov, ..ControlState::normal() }, k, &tok);
                st.hits.push((clr_r, StudioHit::ClearFiles));
            }
            cy += 50.0 * k;

            // Quality control when converting to JPG
            if TARGET_FORMATS[st.target_format_idx] == "jpg" {
                st.text.draw_left(&mut pm, "JPEG Quality:", cx, cy + 14.0 * k, ts.supporting, 104.0 * k, tok.text_secondary, 0.94);
                let mut qx = cx + 108.0 * k;
                for (qi, q) in JPEG_QUALITIES.iter().enumerate() {
                    let qr = FRect::new(qx, cy, 56.0 * k, 28.0 * k);
                    let qid = StudioHit::SelectQuality(qi);
                    let qsel = st.quality_idx == qi;
                    let qhov = st.is_hov(qid);
                    draw_glass_pill(&mut pm, qr, qsel, qhov, k, &tok);
                    st.text.draw_heading(&mut pm, &format!("{q}%"), qr.x + qr.w * 0.5, qr.y + qr.h * 0.5, ts.meta, qr.w - 4.0 * k, if qsel { tok.text_primary } else { tok.text_secondary }, 0.96);
                    st.hits.push((qr, qid));
                    qx += 64.0 * k;
                }
                cy += 40.0 * k;
            }

            // Live compatibility validation notice
            if !st.selected_files.is_empty() {
                let target = TARGET_FORMATS[st.target_format_idx];
                if let Err(reason) = api::validate_operation(&st.selected_files, target) {
                    let wr = FRect::new(cx, cy, cw, 30.0 * k);
                    if let Some(p) = round_rect_path(wr.x, wr.y, wr.w, wr.h, 8.0 * k) {
                        pm.fill_path(&p, &solid(tok.danger, 0.12), FillRule::Winding, Transform::identity(), None);
                        pm.stroke_path(&p, &solid(tok.danger, 0.42), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                    }
                    st.text.draw_left(&mut pm, &reason, wr.x + 12.0 * k, wr.y + 15.0 * k, ts.supporting, wr.w - 24.0 * k, tok.danger, 0.96);
                    cy += 38.0 * k;
                }
            }

            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, &format!("Selected Files ({})", st.selected_files.len()), None, k, &tok);
            if st.selected_files.is_empty() {
                st.text.draw_left(&mut pm, "Drag files onto this window or click Add Files. Output is saved beside originals with collision-safe names.", cx, cy + 16.0 * k, ts.body, cw, tok.text_muted, 0.94);
            } else {
                for (i, path) in st.selected_files.iter().take(12).enumerate() {
                    let row = FRect::new(cx, cy, cw, 34.0 * k);
                    if let Some(p) = round_rect_path(row.x, row.y, row.w, row.h, 8.0 * k) {
                        pm.fill_path(&p, &solid(tok.surface, 0.95), FillRule::Winding, Transform::identity(), None);
                        pm.stroke_path(&p, &solid(tok.border_subtle, 0.7), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                    }
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                    st.text.draw_left(&mut pm, name, row.x + 12.0 * k, row.y + 17.0 * k, ts.body, row.w - 92.0 * k, tok.text_primary, 0.96);
                    let rm_r = FRect::new(row.x + row.w - 68.0 * k, row.y + 5.0 * k, 58.0 * k, 24.0 * k);
                    let rm_id = StudioHit::RemoveFile(i);
                    let rm_hov = st.is_hov(rm_id);
                    draw_button_v2(&mut pm, &mut st.text, rm_r, "Remove", None, ButtonVariant::Ghost, ControlState { hovered: rm_hov, ..ControlState::normal() }, k, &tok);
                    st.hits.push((rm_r, rm_id));
                    cy += 40.0 * k;
                }
            }
        }
        StudioPage::Engines => {
            for (i, eng) in engines_snap.iter().enumerate() {
                let row = FRect::new(cx, cy, cw, 68.0 * k);
                if let Some(p) = round_rect_path(row.x, row.y, row.w, row.h, 10.0 * k) {
                    pm.fill_path(&p, &solid(tok.surface, 1.0), FillRule::Winding, Transform::identity(), None);
                    pm.stroke_path(&p, &solid(tok.border_subtle, 0.8), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                }
                let kind_lbl = match eng.manifest.kind {
                    EngineKind::Builtin => "Built-in",
                    EngineKind::SidecarIpc => "Sidecar IPC",
                    EngineKind::ExternalCli => {
                        if eng.status_note.starts_with("Bundled") {
                            "Bundled"
                        } else {
                            "Optional External"
                        }
                    }
                };
                st.text.draw_heading_left(&mut pm, &eng.manifest.name, row.x + 14.0 * k, row.y + 21.0 * k, ts.card_title, cw - 190.0 * k, tok.text_primary, 0.98);
                st.text.draw_left(
                    &mut pm,
                    &format!("{}  ·  {}  ·  {}  ·  {}", eng.manifest.version, kind_lbl, eng.manifest.license, eng.health.label()),
                    row.x + 14.0 * k,
                    row.y + 41.0 * k,
                    ts.supporting,
                    cw - 190.0 * k,
                    tok.text_secondary,
                    0.92,
                );
                st.text.draw_left(&mut pm, &eng.status_note, row.x + 14.0 * k, row.y + 57.0 * k, ts.meta, cw - 190.0 * k, tok.text_muted, 0.90);

                let tid = StudioHit::ToggleEngine(i);
                let tr = FRect::new(row.x + row.w - 60.0 * k, row.y + 23.0 * k, 44.0 * k, 22.0 * k);
                draw_toggle_v2(&mut pm, tr, eng.enabled, ControlState { hovered: st.is_hov(tid), ..ControlState::normal() }, k, &tok);
                st.hits.push((tr, tid));
                cy += 78.0 * k;
            }
        }
        StudioPage::JobQueue => {
            if jobs_snap.is_empty() {
                st.text.draw_left(&mut pm, "No active or queued jobs.", cx, cy + 16.0 * k, ts.body, cw, tok.text_muted, 0.94);
            } else {
                for (rev_i, j) in jobs_snap.iter().rev().take(24).enumerate() {
                    let is_failed = matches!(j.state, JobState::Failed { .. } | JobState::Interrupted);
                    let is_done = matches!(j.state, JobState::Completed { .. });
                    let is_running = matches!(j.state, JobState::Running { .. });
                    let is_expanded = st.expanded_job_id.as_deref() == Some(j.id.as_str());

                    let action_col_w = if is_failed || is_done { 188.0 * k } else { 104.0 * k };
                    let badge_w = 92.0 * k;
                    let text_x = cx + 16.0 * k + badge_w;
                    let text_w = (cw - (text_x - cx) - action_col_w - 16.0 * k).max(120.0 * k);

                    let summary_lines: Vec<String> = match &j.state {
                        JobState::Failed { message } => {
                            let (summary, _) = summarize_error(message);
                            wrap_text_lines(&mut st.text, &summary, ts.supporting, text_w, 3)
                        }
                        JobState::Interrupted => {
                            vec!["Interrupted by restart or exit. Click Retry to run again.".to_string()]
                        }
                        JobState::Completed { outputs } => {
                            let lbl = if outputs.len() == 1 {
                                let name = std::path::Path::new(&outputs[0])
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(&outputs[0]);
                                format!("Saved: {name}")
                            } else {
                                format!("Saved {} output file(s)", outputs.len())
                            };
                            wrap_text_lines(&mut st.text, &lbl, ts.supporting, text_w, 2)
                        }
                        JobState::Running { percent: Some(p), stage } => {
                            vec![format!("{stage} · {p:.0}% complete")]
                        }
                        JobState::Running { percent: None, stage } => {
                            vec![format!("{stage} · In progress…")]
                        }
                        JobState::WaitingForEngine { engine } => {
                            vec![format!("Waiting for engine: {engine}")]
                        }
                        JobState::Queued => vec!["Queued…".to_string()],
                        JobState::Cancelled => vec!["Cancelled by user".to_string()],
                        JobState::Paused => vec!["Paused".to_string()],
                    };

                    let line_h = 18.0 * k;
                    let base_h = (34.0 * k + summary_lines.len() as f32 * line_h + (if is_running { 14.0 * k } else { 10.0 * k })).max(62.0 * k);

                    let detail_lines: Vec<String> = if is_expanded {
                        let raw_detail = match &j.state {
                            JobState::Failed { message } => {
                                format!(
                                    "Job ID: {}\nOperation: {}\nSource(s): {}\nOutput Dir: {}\nError: {}",
                                    j.id,
                                    j.tool_id,
                                    j.inputs.join(", "),
                                    j.output_dir,
                                    message
                                )
                            }
                            JobState::Completed { outputs } => {
                                format!(
                                    "Job ID: {}\nOutput(s):\n{}",
                                    j.id,
                                    outputs.join("\n")
                                )
                            }
                            _ => format!(
                                "Job ID: {}\nOperation: {}\nSource(s): {}\nOutput Dir: {}",
                                j.id,
                                j.tool_id,
                                j.inputs.join(", "),
                                j.output_dir
                            ),
                        };
                        wrap_text_lines(&mut st.text, &raw_detail, ts.meta, cw - 48.0 * k, 10)
                    } else {
                        Vec::new()
                    };

                    let detail_box_h = if is_expanded {
                        (detail_lines.len() as f32 * 16.0 * k + 46.0 * k).max(66.0 * k)
                    } else {
                        0.0
                    };
                    let row_h = base_h + if is_expanded { detail_box_h + 10.0 * k } else { 0.0 };
                    let row = FRect::new(cx, cy, cw, row_h);

                    // Skip drawing rows completely outside the visible viewport
                    let visible = cy + row_h >= top_h && cy <= h as f32;
                    if visible {
                        let state_col = match j.state {
                            JobState::Completed { .. } => tok.success,
                            JobState::Failed { .. } | JobState::Interrupted => tok.danger,
                            JobState::Cancelled => tok.text_muted,
                            _ => tok.accent,
                        };
                        if let Some(p) = round_rect_path(row.x, row.y, row.w, row.h, 10.0 * k) {
                            pm.fill_path(&p, &solid(tok.surface, 1.0), FillRule::Winding, Transform::identity(), None);
                            pm.stroke_path(
                                &p,
                                &solid(if is_failed { tok.danger } else { tok.border_subtle }, if is_failed { 0.42 } else { 0.78 }),
                                &Stroke { width: 1.0 * k, ..Stroke::default() },
                                Transform::identity(),
                                None,
                            );
                        }

                        // Status pill badge
                        let badge_r = FRect::new(row.x + 12.0 * k, row.y + 14.0 * k, 80.0 * k, 24.0 * k);
                        if let Some(bp) = round_rect_path(badge_r.x, badge_r.y, badge_r.w, badge_r.h, 6.0 * k) {
                            pm.fill_path(&bp, &solid(state_col, 0.14), FillRule::Winding, Transform::identity(), None);
                        }
                        st.text.draw_heading(&mut pm, j.state.label(), badge_r.x + badge_r.w * 0.5, badge_r.y + badge_r.h * 0.5, ts.meta, badge_r.w - 6.0 * k, state_col, 0.98);

                        // Job title
                        st.text.draw_heading_left(&mut pm, &j.title(), text_x, row.y + 20.0 * k, ts.card_title, text_w, tok.text_primary, 0.98);

                        // Wrapped readable summary
                        let dcol = if is_failed { tok.danger } else if is_done { tok.text_secondary } else { tok.text_muted };
                        let mut sy = row.y + 39.0 * k;
                        for line in &summary_lines {
                            st.text.draw_left(&mut pm, line, text_x, sy, ts.supporting, text_w, dcol, 0.96);
                            sy += line_h;
                        }

                        // Real progress bar (determinate or subtle indeterminate pill)
                        if let JobState::Running { percent, .. } = &j.state {
                            let track_r = FRect::new(text_x, sy + 2.0 * k, text_w.min(260.0 * k), 5.0 * k);
                            if let Some(tp) = round_rect_path(track_r.x, track_r.y, track_r.w, track_r.h, 2.5 * k) {
                                pm.fill_path(&tp, &solid(tok.border_subtle, 0.55), FillRule::Winding, Transform::identity(), None);
                            }
                            let (fx, fw) = match percent {
                                Some(p) => (track_r.x, (track_r.w * (p.clamp(0.0, 100.0) / 100.0)).max(6.0 * k)),
                                None => {
                                    let phase = ((unix_now() % 4) as f32) / 4.0;
                                    let seg_w = track_r.w * 0.32;
                                    (track_r.x + (track_r.w - seg_w) * phase, seg_w)
                                }
                            };
                            if let Some(fp) = round_rect_path(fx, track_r.y, fw, track_r.h, 2.5 * k) {
                                pm.fill_path(&fp, &solid(tok.accent, 0.95), FillRule::Winding, Transform::identity(), None);
                            }
                        }

                        // Action buttons cleanly aligned on the right (never overlapping text)
                        let btn_y = row.y + 16.0 * k;
                        if !j.state.is_terminal() {
                            let cr = FRect::new(row.x + row.w - 94.0 * k, btn_y, 82.0 * k, 28.0 * k);
                            let cid = StudioHit::CancelJob(rev_i);
                            let chov = st.hovered == Some(cid);
                            draw_button_v2(&mut pm, &mut st.text, cr, "Cancel", None, ButtonVariant::Danger, ControlState { hovered: chov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((cr, cid));
                        } else if is_failed {
                            let dr = FRect::new(row.x + row.w - 178.0 * k, btn_y, 78.0 * k, 28.0 * k);
                            let did = StudioHit::ToggleJobDetails(rev_i);
                            let dhov = st.hovered == Some(did);
                            draw_button_v2(&mut pm, &mut st.text, dr, if is_expanded { "Hide" } else { "Details" }, None, ButtonVariant::Ghost, ControlState { hovered: dhov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((dr, did));

                            let rr = FRect::new(row.x + row.w - 94.0 * k, btn_y, 82.0 * k, 28.0 * k);
                            let rid = StudioHit::RetryJob(rev_i);
                            let rhov = st.hovered == Some(rid);
                            draw_button_v2(&mut pm, &mut st.text, rr, "Retry", None, ButtonVariant::Secondary, ControlState { hovered: rhov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((rr, rid));
                        } else if is_done {
                            let dr = FRect::new(row.x + row.w - 186.0 * k, btn_y, 74.0 * k, 28.0 * k);
                            let did = StudioHit::ToggleJobDetails(rev_i);
                            let dhov = st.hovered == Some(did);
                            draw_button_v2(&mut pm, &mut st.text, dr, if is_expanded { "Hide" } else { "Details" }, None, ButtonVariant::Ghost, ControlState { hovered: dhov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((dr, did));

                            let or = FRect::new(row.x + row.w - 106.0 * k, btn_y, 94.0 * k, 28.0 * k);
                            let oid = StudioHit::OpenJobFolder(rev_i);
                            let ohov = st.hovered == Some(oid);
                            draw_button_v2(&mut pm, &mut st.text, or, "Open Folder", None, ButtonVariant::Secondary, ControlState { hovered: ohov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((or, oid));
                        } else {
                            let rr = FRect::new(row.x + row.w - 94.0 * k, btn_y, 82.0 * k, 28.0 * k);
                            let rid = StudioHit::RetryJob(rev_i);
                            let rhov = st.hovered == Some(rid);
                            draw_button_v2(&mut pm, &mut st.text, rr, "Retry", None, ButtonVariant::Secondary, ControlState { hovered: rhov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((rr, rid));
                        }

                        // Expandable technical details drawer
                        if is_expanded {
                            let db = FRect::new(row.x + 14.0 * k, row.y + base_h, row.w - 28.0 * k, detail_box_h);
                            if let Some(dp) = round_rect_path(db.x, db.y, db.w, db.h, 8.0 * k) {
                                pm.fill_path(&dp, &solid(tok.bg, 0.96), FillRule::Winding, Transform::identity(), None);
                                pm.stroke_path(&dp, &solid(tok.border_subtle, 0.72), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                            }
                            let mut dy = db.y + 14.0 * k;
                            for line in &detail_lines {
                                st.text.draw_mono_left(&mut pm, line, db.x + 12.0 * k, dy, ts.meta, db.w - 24.0 * k, tok.text_secondary, 0.96);
                                dy += 16.0 * k;
                            }
                            let copy_r = FRect::new(db.x + db.w - 118.0 * k, db.y + db.h - 34.0 * k, 106.0 * k, 26.0 * k);
                            let copy_id = StudioHit::CopyJobDetails(rev_i);
                            let copy_hov = st.hovered == Some(copy_id);
                            draw_button_v2(&mut pm, &mut st.text, copy_r, "Copy Details", None, ButtonVariant::Secondary, ControlState { hovered: copy_hov, ..ControlState::normal() }, k, &tok);
                            st.hits.push((copy_r, copy_id));
                        }
                    }
                    cy += row_h + 10.0 * k;
                }
            }
        }
        StudioPage::History => {
            if history_snap.is_empty() {
                st.text.draw_left(&mut pm, "History is empty. Completed and failed jobs appear here.", cx, cy + 16.0 * k, ts.body, cw, tok.text_muted, 0.94);
            } else {
                for (rev_i, h) in history_snap.iter().rev().take(12).enumerate() {
                    let row = FRect::new(cx, cy, cw, 40.0 * k);
                    if let Some(p) = round_rect_path(row.x, row.y, row.w, row.h, 8.0 * k) {
                        pm.fill_path(&p, &solid(tok.surface, 1.0), FillRule::Winding, Transform::identity(), None);
                        pm.stroke_path(&p, &solid(tok.border_subtle, 0.75), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                    }
                    let col = if h.success { tok.success } else { tok.danger };
                    st.text.draw_heading_left(&mut pm, if h.success { "Done" } else { "Failed" }, row.x + 12.0 * k, row.y + 20.0 * k, ts.supporting, 58.0 * k, col, 0.96);
                    st.text.draw_left(&mut pm, &format!("{} → {}", h.input_name, h.target_label), row.x + 76.0 * k, row.y + 20.0 * k, ts.body, row.w - 190.0 * k, tok.text_primary, 0.96);
                    if h.output_path.is_some() {
                        let or = FRect::new(row.x + row.w - 102.0 * k, row.y + 7.0 * k, 90.0 * k, 26.0 * k);
                        let oid = StudioHit::OpenFolder(rev_i);
                        let ohov = st.is_hov(oid);
                        draw_button_v2(&mut pm, &mut st.text, or, "Reveal", None, ButtonVariant::Ghost, ControlState { hovered: ohov, ..ControlState::normal() }, k, &tok);
                        st.hits.push((or, oid));
                    }
                    cy += 46.0 * k;
                }
            }
        }
        StudioPage::Edit => {
            let sub = format!("Select a tool below ({} file(s) staged). Click Add Files or drop files onto this window.", st.selected_files.len());
            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, "Interactive Tools", Some(&sub), k, &tok);
            for (ti, (name, desc, badge, _op_id)) in EDIT_TOOLS.iter().enumerate() {
                let row = FRect::new(cx, cy, cw, 50.0 * k);
                let tid = StudioHit::SelectEditTool(ti);
                let sel = st.edit_tool_idx == ti;
                let hov = st.is_hov(tid);
                if let Some(p) = round_rect_path(row.x, row.y, row.w, row.h, 8.0 * k) {
                    let bg = if sel {
                        crate::ui_design::mix_rgb(tok.surface_elevated, tok.accent, if tok.dark { 0.22 } else { 0.12 })
                    } else if hov {
                        tok.surface_hover
                    } else {
                        tok.surface
                    };
                    pm.fill_path(&p, &solid(bg, 1.0), FillRule::Winding, Transform::identity(), None);
                    pm.stroke_path(
                        &p,
                        &solid(if sel { tok.accent } else { tok.border_subtle }, if sel { 0.72 } else { 0.75 }),
                        &Stroke { width: (if sel { 1.25 } else { 1.0 }) * k, ..Stroke::default() },
                        Transform::identity(),
                        None,
                    );
                }
                st.text.draw_heading_left(&mut pm, name, row.x + 14.0 * k, row.y + 18.0 * k, ts.body, cw - 150.0 * k, tok.text_primary, 0.96);
                st.text.draw_left(&mut pm, desc, row.x + 14.0 * k, row.y + 36.0 * k, ts.meta, cw - 150.0 * k, tok.text_muted, 0.90);
                st.text.draw_mono_left(&mut pm, badge, row.x + row.w - 134.0 * k, row.y + 25.0 * k, ts.meta, 124.0 * k, tok.text_secondary, 0.92);
                st.hits.push((row, tid));
                cy += 58.0 * k;
            }
        }
        StudioPage::WatchFolders => {
            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, "Watch Folder Rules", Some("Stored in file_tools/watch_folders.toml. Automatically skips temp files and duplicates."), k, &tok);
            if watch_snap.is_empty() {
                st.text.draw_left(&mut pm, "No watch folders configured yet. Edit file_tools/watch_folders.toml or add rules to automate folders.", cx, cy + 16.0 * k, ts.body, cw, tok.text_muted, 0.94);
            } else {
                for (wi, r) in watch_snap.iter().enumerate() {
                    let row = FRect::new(cx, cy, cw, 54.0 * k);
                    if let Some(p) = round_rect_path(row.x, row.y, row.w, row.h, 8.0 * k) {
                        pm.fill_path(&p, &solid(tok.surface, 1.0), FillRule::Winding, Transform::identity(), None);
                        pm.stroke_path(&p, &solid(tok.border_subtle, 0.75), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
                    }
                    st.text.draw_heading_left(&mut pm, &r.name, row.x + 14.0 * k, row.y + 18.0 * k, ts.body, cw - 90.0 * k, tok.text_primary, 0.96);
                    st.text.draw_left(&mut pm, &format!("{} → .{} ({} processed)", r.input_dir, r.target_format, r.processed_count), row.x + 14.0 * k, row.y + 37.0 * k, ts.meta, cw - 90.0 * k, tok.text_muted, 0.92);
                    let tid = StudioHit::ToggleWatchRule(wi);
                    let tr = FRect::new(row.x + row.w - 58.0 * k, row.y + 16.0 * k, 44.0 * k, 22.0 * k);
                    draw_toggle_v2(&mut pm, tr, r.enabled, ControlState { hovered: st.is_hov(tid), ..ControlState::normal() }, k, &tok);
                    st.hits.push((tr, tid));
                    cy += 62.0 * k;
                }
            }
        }
        StudioPage::Preferences => {
            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, "Output Folder", Some("Choose a custom folder if Windows Controlled Folder Access blocks saving beside originals (e.g. Pictures)."), k, &tok);
            let out_lbl = st
                .custom_output_dir
                .as_ref()
                .map(|p| format!("Custom: {}", p.display()))
                .unwrap_or_else(|| "Same folder as source file (default)".to_string());
            let out_row = FRect::new(cx, cy, cw, 46.0 * k);
            if let Some(p) = round_rect_path(out_row.x, out_row.y, out_row.w, out_row.h, 8.0 * k) {
                pm.fill_path(&p, &solid(tok.surface, 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &solid(tok.border_subtle, 0.78), &Stroke { width: 1.0 * k, ..Stroke::default() }, Transform::identity(), None);
            }
            let btn_space = if st.custom_output_dir.is_some() { 236.0 * k } else { 148.0 * k };
            st.text.draw_left(&mut pm, &out_lbl, out_row.x + 14.0 * k, out_row.y + 23.0 * k, ts.supporting, (out_row.w - btn_space - 20.0 * k).max(80.0), tok.text_primary, 0.96);
            let pick_r = FRect::new(out_row.x + out_row.w - 138.0 * k, out_row.y + 9.0 * k, 126.0 * k, 28.0 * k);
            let pick_id = StudioHit::PickOutputDir;
            let pick_hov = st.hovered == Some(pick_id);
            draw_button_v2(&mut pm, &mut st.text, pick_r, "Choose Folder", None, ButtonVariant::Secondary, ControlState { hovered: pick_hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((pick_r, pick_id));
            if st.custom_output_dir.is_some() {
                let rst_r = FRect::new(pick_r.x - 86.0 * k, out_row.y + 9.0 * k, 78.0 * k, 28.0 * k);
                let rst_id = StudioHit::ResetOutputDir;
                let rst_hov = st.hovered == Some(rst_id);
                draw_button_v2(&mut pm, &mut st.text, rst_r, "Reset", None, ButtonVariant::Ghost, ControlState { hovered: rst_hov, ..ControlState::normal() }, k, &tok);
                st.hits.push((rst_r, rst_id));
            }
            cy += 64.0 * k;

            cy = draw_group_heading(&mut pm, &mut st.text, cx, cy, cw, "Safety, Shell & Storage", None, k, &tok);
            let exp_on = file_tools::explorer::is_explorer_menu_installed();
            st.text.draw_left(&mut pm, "Windows Explorer context menu (per-user HKCU, no admin)", cx, cy + 11.0 * k, ts.body, cw - 60.0 * k, tok.text_primary, 0.96);
            let er = FRect::new(cx + cw - 44.0 * k, cy, 44.0 * k, 22.0 * k);
            let ehov = st.is_hov(StudioHit::ToggleExplorerMenu);
            draw_toggle_v2(&mut pm, er, exp_on, ControlState { hovered: ehov, ..ControlState::normal() }, k, &tok);
            st.hits.push((er, StudioHit::ToggleExplorerMenu));
            cy += 38.0 * k;
            st.text.draw_left(&mut pm, "Non-destructive collision-safe naming (photo (1).webp) is always enabled by default.", cx, cy + 11.0 * k, ts.supporting, cw, tok.text_secondary, 0.92);
            cy += 34.0 * k;
            let op_r = FRect::new(cx, cy, 188.0 * k, 32.0 * k);
            let op_hov = st.is_hov(StudioHit::OpenDataDir);
            draw_button_v2(&mut pm, &mut st.text, op_r, "Open File Tools Folder", None, ButtonVariant::Secondary, ControlState { hovered: op_hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((op_r, StudioHit::OpenDataDir));
        }
    }

    // Draw fixed top header AFTER scrollable body so rows never paint over the header.
    if let Some(hp) = round_rect_path(sidebar_w, 0.0, w as f32 - sidebar_w, top_h, 0.0) {
        pm.fill_path(&hp, &solid(tok.bg, 1.0), FillRule::Winding, Transform::identity(), None);
    }
    draw_separator(&mut pm, sidebar_w, top_h, w as f32 - sidebar_w, k, &tok);
    st.text.draw_heading_left(&mut pm, st.page.label(), cx, top_h * 0.5, ts.page_title, (cw - 320.0 * k).max(120.0 * k), tok.text_primary, 0.98);
    match st.page {
        StudioPage::Overview | StudioPage::Convert | StudioPage::Batch => {
            let br = FRect::new(w as f32 - 148.0 * k, 10.0 * k, 120.0 * k, 32.0 * k);
            let hov = st.hovered == Some(StudioHit::AddFiles);
            draw_button_v2(&mut pm, &mut st.text, br, "Add Files", None, ButtonVariant::Primary, ControlState { hovered: hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((br, StudioHit::AddFiles));
        }
        StudioPage::Edit => {
            let run_r = FRect::new(w as f32 - 280.0 * k, 10.0 * k, 122.0 * k, 32.0 * k);
            let run_dis = st.selected_files.is_empty();
            let run_hov = st.hovered == Some(StudioHit::RunEditTool);
            draw_button_v2(&mut pm, &mut st.text, run_r, "Run Tool", None, ButtonVariant::SoftAccent, ControlState { hovered: run_hov, disabled: run_dis, ..ControlState::normal() }, k, &tok);
            if !run_dis {
                st.hits.push((run_r, StudioHit::RunEditTool));
            }
            let br = FRect::new(w as f32 - 148.0 * k, 10.0 * k, 120.0 * k, 32.0 * k);
            let bhov = st.hovered == Some(StudioHit::AddFiles);
            draw_button_v2(&mut pm, &mut st.text, br, "Add Files", None, ButtonVariant::Primary, ControlState { hovered: bhov, ..ControlState::normal() }, k, &tok);
            st.hits.push((br, StudioHit::AddFiles));
        }
        StudioPage::JobQueue => {
            let clr_f_r = FRect::new(w as f32 - 304.0 * k, 10.0 * k, 128.0 * k, 32.0 * k);
            let cf_hov = st.hovered == Some(StudioHit::ClearFailedJobs);
            draw_button_v2(&mut pm, &mut st.text, clr_f_r, "Clear Failed", None, ButtonVariant::Ghost, ControlState { hovered: cf_hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((clr_f_r, StudioHit::ClearFailedJobs));
            let clr_r = FRect::new(w as f32 - 168.0 * k, 10.0 * k, 140.0 * k, 32.0 * k);
            let c_hov = st.hovered == Some(StudioHit::ClearCompletedJobs);
            draw_button_v2(&mut pm, &mut st.text, clr_r, "Clear Completed", None, ButtonVariant::Secondary, ControlState { hovered: c_hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((clr_r, StudioHit::ClearCompletedJobs));
        }
        StudioPage::History => {
            let clr_r = FRect::new(w as f32 - 156.0 * k, 10.0 * k, 128.0 * k, 32.0 * k);
            let c_hov = st.hovered == Some(StudioHit::ClearHistory);
            draw_button_v2(&mut pm, &mut st.text, clr_r, "Clear History", None, ButtonVariant::Danger, ControlState { hovered: c_hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((clr_r, StudioHit::ClearHistory));
        }
        StudioPage::Engines => {
            let ref_r = FRect::new(w as f32 - 166.0 * k, 10.0 * k, 138.0 * k, 32.0 * k);
            let r_hov = st.hovered == Some(StudioHit::RefreshEngines);
            draw_button_v2(&mut pm, &mut st.text, ref_r, "Refresh Health", None, ButtonVariant::Secondary, ControlState { hovered: r_hov, ..ControlState::normal() }, k, &tok);
            st.hits.push((ref_r, StudioHit::RefreshEngines));
        }
        _ => {}
    }

    // Copy RGBA -> BGRA for SetDIBitsToDevice
    let len = pm.data().len();
    if st.fb.len() != len {
        st.fb.resize(len, 0);
    }
    for (src, dst) in pm.data().chunks_exact(4).zip(st.fb.chunks_exact_mut(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = 255;
    }
    st.pm = Some(pm);
}

unsafe extern "system" fn studio_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(0) as u32;
            let h = (rc.bottom - rc.top).max(0) as u32;
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    render_studio(st, w, h);
                    if !st.fb.is_empty() {
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: w as i32,
                                biHeight: -(h as i32),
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
                            w,
                            h,
                            0,
                            0,
                            0,
                            h,
                            st.fb.as_ptr() as *const _,
                            &bmi,
                            DIB_RGB_COLORS,
                        );
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let x = (lp.0 & 0xFFFF) as i16 as f32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            let changed = STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    let hit = st.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, id)| *id);
                    if hit != st.hovered {
                        st.hovered = hit;
                        return true;
                    }
                }
                false
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lp.0 & 0xFFFF) as i16 as f32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            let hit = STUDIO.with(|s| {
                s.borrow()
                    .as_ref()
                    .and_then(|st| st.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, id)| *id))
            });
            if let Some(id) = hit {
                handle_studio_click(hwnd, id);
                let _ = InvalidateRect(hwnd, None, false);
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
                STUDIO.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        let n = dropped.len();
                        st.selected_files.extend(dropped);
                        st.page = StudioPage::Convert;
                        st.status_banner = Some((format!("Added {n} file(s). Pick a target format and click Start Conversion."), false));
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) as i16) as f32;
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.scroll_y = (st.scroll_y - delta * 0.45 * st.k).clamp(0.0, 2400.0 * st.k);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_STUDIO_REFRESH => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn handle_studio_click(hwnd: HWND, id: StudioHit) {
    match id {
        StudioHit::Nav(p) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.page = p;
                    st.scroll_y = 0.0;
                }
            });
        }
        StudioHit::AddFiles => {
            let files = pick_files_dialog(hwnd);
            if !files.is_empty() {
                STUDIO.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        let n = files.len();
                        st.selected_files.extend(files);
                        st.page = StudioPage::Convert;
                        st.status_banner = Some((format!("Added {n} file(s) ready to convert."), false));
                    }
                });
            }
        }
        StudioHit::ClearFiles => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.selected_files.clear();
                }
            });
        }
        StudioHit::RemoveFile(i) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if i < st.selected_files.len() {
                        st.selected_files.remove(i);
                    }
                }
            });
        }
        StudioHit::SelectTargetFmt(i) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.target_format_idx = i.min(TARGET_FORMATS.len() - 1);
                }
            });
        }
        StudioHit::SelectQuality(qi) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.quality_idx = qi.min(JPEG_QUALITIES.len() - 1);
                }
            });
        }
        StudioHit::StartConvert => {
            let job = STUDIO.with(|s| {
                s.borrow_mut().as_mut().and_then(|st| {
                    if st.selected_files.is_empty() {
                        return None;
                    }
                    let fmt = normalize_ext(TARGET_FORMATS[st.target_format_idx]);
                    if let Err(reason) = api::validate_operation(&st.selected_files, &fmt) {
                        st.status_banner = Some((reason, true));
                        return None;
                    }
                    let files = std::mem::take(&mut st.selected_files);
                    let quality = if fmt == "jpg" {
                        Some(JPEG_QUALITIES[st.quality_idx])
                    } else {
                        None
                    };
                    st.status_banner = Some((
                        format!("Started conversion of {} file(s) to .{}", files.len(), fmt.to_ascii_uppercase()),
                        false,
                    ));
                    st.page = StudioPage::JobQueue;
                    st.scroll_y = 0.0;
                    Some((Arc::clone(&st.rt), files, fmt, quality, st.custom_output_dir.clone(), st.dark))
                })
            });
            if let Some((rt, files, fmt, quality, out_dir, dark)) = job {
                spawn_studio_operation(hwnd, rt, files, fmt, quality, out_dir, dark);
            }
        }
        StudioHit::ToggleEngine(i) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        if let Some(eng) = g.registry.engines.get(i).cloned() {
                            let _ = g.registry.set_enabled(&eng.manifest.id, !eng.enabled);
                        }
                    }
                }
            });
        }
        StudioHit::RefreshEngines => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        g.registry = file_tools::engine::CapabilityRegistry::discover(
                            &file_tools::engines_dir(),
                            &file_tools::engines_config_path(),
                        );
                        st.status_banner = Some(("Engine health check completed.".into(), false));
                    }
                }
            });
        }
        StudioHit::ClearHistory => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        g.queue.clear_history();
                    }
                }
            });
        }
        StudioHit::OpenFolder(rev_i) => {
            let out_path = STUDIO.with(|s| {
                s.borrow().as_ref().and_then(|st| {
                    st.rt.lock().ok().and_then(|g| {
                        g.queue
                            .history
                            .iter()
                            .rev()
                            .nth(rev_i)
                            .and_then(|h| h.output_path.clone())
                    })
                })
            });
            if let Some(p) = out_path {
                let _ = std::process::Command::new("explorer")
                    .arg(format!("/select,{p}"))
                    .spawn();
            }
        }
        StudioHit::OpenDataDir => {
            let dir = file_tools::file_tools_data_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::process::Command::new("explorer").arg(dir).spawn();
        }
        StudioHit::ToggleExplorerMenu => {
            let res = if file_tools::explorer::is_explorer_menu_installed() {
                file_tools::explorer::remove_explorer_menu().map(|_| "Removed Explorer context menu entry.")
            } else {
                std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| file_tools::explorer::install_explorer_menu(&exe))
                    .map(|_| "Registered 'Open in Orvyn File Tools Studio' in Explorer (HKCU).")
            };
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.status_banner = Some(match res {
                        Ok(msg) => (msg.into(), false),
                        Err(e) => (e, true),
                    });
                }
            });
        }
        StudioHit::ToggleWatchRule(wi) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        if let Some(r) = g.watch_rules.get_mut(wi) {
                            r.enabled = !r.enabled;
                        }
                        let _ = g.save_watch_rules();
                    }
                }
            });
        }
        StudioHit::ClearCompletedJobs => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        g.queue.clear_completed();
                    }
                }
            });
        }
        StudioHit::ClearFailedJobs => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        g.queue.clear_failed();
                    }
                }
            });
        }
        StudioHit::CancelJob(rev_i) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Ok(mut g) = st.rt.lock() {
                        let maybe_id = g.queue.jobs.iter().rev().nth(rev_i).map(|j| j.id.clone());
                        if let Some(jid) = maybe_id {
                            let _ = api::cancel_job_token(&jid);
                            g.queue.mark_cancelled(&jid);
                            st.status_banner = Some(("Job cancelled.".into(), false));
                        }
                    }
                }
            });
        }
        StudioHit::RetryJob(rev_i) => {
            let payload = STUDIO.with(|s| {
                s.borrow_mut().as_mut().and_then(|st| {
                    st.rt.lock().ok().and_then(|g| {
                        g.queue.jobs.iter().rev().nth(rev_i).map(|j| {
                            let files: Vec<PathBuf> = j.inputs.iter().map(PathBuf::from).collect();
                            (Arc::clone(&st.rt), files, j.tool_id.clone(), st.custom_output_dir.clone(), st.dark)
                        })
                    })
                })
            });
            if let Some((rt, files, op_id, out_dir, dark)) = payload {
                spawn_studio_operation(hwnd, rt, files, op_id, None, out_dir, dark);
            }
        }
        StudioHit::ToggleJobDetails(rev_i) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    let target_id = st
                        .rt
                        .lock()
                        .ok()
                        .and_then(|g| g.queue.jobs.iter().rev().nth(rev_i).map(|j| j.id.clone()));
                    if let Some(id) = target_id {
                        if st.expanded_job_id.as_deref() == Some(id.as_str()) {
                            st.expanded_job_id = None;
                        } else {
                            st.expanded_job_id = Some(id);
                        }
                    }
                }
            });
        }
        StudioHit::CopyJobDetails(rev_i) => {
            let details = STUDIO.with(|s| {
                s.borrow().as_ref().and_then(|st| {
                    st.rt.lock().ok().and_then(|g| {
                        g.queue.jobs.iter().rev().nth(rev_i).map(|j| {
                            format!(
                                "Job ID: {}\nOperation: {}\nState: {}\nSources: {}\nOutput Dir: {}\nDetail: {}",
                                j.id,
                                j.tool_id,
                                j.state.label(),
                                j.inputs.join(", "),
                                j.output_dir,
                                j.state.detail().unwrap_or("-")
                            )
                        })
                    })
                })
            });
            if let Some(txt) = details {
                let ok = copy_text_to_clipboard(hwnd, &txt);
                STUDIO.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.status_banner = Some((
                            if ok { "Copied diagnostic details to clipboard." } else { "Failed to copy details to clipboard." }.into(),
                            !ok,
                        ));
                    }
                });
            }
        }
        StudioHit::OpenJobFolder(rev_i) => {
            let out_path = STUDIO.with(|s| {
                s.borrow().as_ref().and_then(|st| {
                    st.rt.lock().ok().and_then(|g| {
                        g.queue.jobs.iter().rev().nth(rev_i).and_then(|j| match &j.state {
                            JobState::Completed { outputs } => outputs.first().cloned(),
                            _ => None,
                        })
                    })
                })
            });
            if let Some(p) = out_path {
                let _ = std::process::Command::new("explorer")
                    .arg(format!("/select,{p}"))
                    .spawn();
            }
        }
        StudioHit::PickOutputDir => {
            if let Some(dir) = pick_folder_dialog(hwnd) {
                STUDIO.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.status_banner = Some((format!("Output folder set to: {}", dir.display()), false));
                        st.custom_output_dir = Some(dir);
                    }
                });
            }
        }
        StudioHit::ResetOutputDir => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.custom_output_dir = None;
                    st.status_banner = Some(("Output folder reset to same folder as source.".into(), false));
                }
            });
        }
        StudioHit::SelectEditTool(ti) => {
            STUDIO.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.edit_tool_idx = ti.min(EDIT_TOOLS.len() - 1);
                }
            });
        }
        StudioHit::RunEditTool => {
            let payload = STUDIO.with(|s| {
                s.borrow_mut().as_mut().and_then(|st| {
                    if st.selected_files.is_empty() {
                        st.status_banner = Some(("Add at least one file first.".into(), true));
                        return None;
                    }
                    let op_id = EDIT_TOOLS[st.edit_tool_idx].3.to_string();
                    if let Err(reason) = api::validate_operation(&st.selected_files, &op_id) {
                        st.status_banner = Some((reason, true));
                        return None;
                    }
                    let files = std::mem::take(&mut st.selected_files);
                    st.status_banner = Some((format!("Running {} on {} file(s)...", EDIT_TOOLS[st.edit_tool_idx].0, files.len()), false));
                    st.page = StudioPage::JobQueue;
                    st.scroll_y = 0.0;
                    Some((Arc::clone(&st.rt), files, op_id, st.custom_output_dir.clone(), st.dark))
                })
            });
            if let Some((rt, files, op_id, out_dir, dark)) = payload {
                spawn_studio_operation(hwnd, rt, files, op_id, None, out_dir, dark);
            }
        }
    }
}
