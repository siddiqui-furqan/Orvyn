pub mod color_picker;
pub mod pages_actions;
pub mod pages_appearance;
pub mod pages_editor;
pub mod pages_file_tools;
pub mod pages_help;
pub mod pages_home;
pub mod pages_input;
pub mod pages_settings;
pub mod pages_workspaces;
pub mod preview;
pub mod state;

use crate::actions::wide;
use crate::config::{
    self, Action, CenterAction, ConfigV1, IconMode, IconRef, Trigger, WheelSlice, Workspace,
};
use crate::discovery::{discover_installed_apps, DiscoveredApp};
use crate::render::{round_rect_path, solid, TextEngine};
use crate::ui_design::{
    draw_ambient_canvas_glow, draw_badge, draw_button_v2, draw_confirm_dialog, draw_dropdown_menu,
    draw_glass_pill, draw_panel, draw_separator, draw_spatial_rail, draw_status_badge,
    draw_tooltip, draw_tooltip_right, mix_rgb, BadgeTone, ButtonVariant, ControlState, ThemeTokens,
    TypeScale,
};
use crate::ui_theme::{
    apply_dark_titlebar, apply_window_app_icon, current_process_memory, draw_scrollbar,
    load_class_app_icons, open_external_url, open_file_dialog, present_pixmap_to_hdc,
    set_edit_cue, with_comctl6_actctx, FRect, UiPalette,
};
use crate::vector_icons;
use state::{
    all_vector_icon_names, default_slice_for_action_kind, make_unique_slice_id, ConfirmAction,
    ConfirmDialog, DropdownId, EditId, EditorTab, HitId, Page, RecordTarget, V2State,
};
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use tiny_skia::{FillRule, Pixmap, Transform};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, InvalidateRect, SetBkColor,
    SetTextColor, HBRUSH, HDC, HGDIOBJ, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent,
    TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN,
    VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLS_ORVYN_V2: PCWSTR = w!("OrvynV2MainWindow");
const TIMER_MEM: usize = 10;
const TIMER_PREVIEW_ANIM: usize = 11;
const TIMER_FT_POLL: usize = 12;
const TIMER_FT_BANNER: usize = 13;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const WM_APPS_DISCOVERED: u32 = WM_APP + 55;
const WM_FFMPEG_INSTALL_DONE: u32 = WM_APP + 74;
const EN_CHANGE_CODE: u32 = 0x0300;
static ORIG_EDIT_PROC: AtomicIsize = AtomicIsize::new(0);

// Messages routed back to the host control loop (main.rs)
pub const WM_V2_APPLIED: u32 = WM_APP + 60;
pub const WM_V2_REQUEST_TRY_WHEEL: u32 = WM_APP + 61;
pub const WM_V2_TOGGLE_ENABLED: u32 = WM_APP + 62;
pub const WM_V2_TOGGLE_AUTOSTART: u32 = WM_APP + 63;
pub const WM_V2_TOGGLE_SHOW_ON_LAUNCH: u32 = WM_APP + 64;
pub const WM_V2_SELECT_WORKSPACE: u32 = WM_APP + 65;
pub const WM_V2_FINISH_ONBOARDING: u32 = WM_APP + 66;
pub const WM_V2_QUIT: u32 = WM_APP + 67;
pub const WM_V2_RELOAD: u32 = WM_APP + 68;
pub const WM_V2_RECORDING_STATE: u32 = WM_APP + 69;
const WM_V2_RECORD_CAPTURED: u32 = WM_APP + 72;

static REC_HOOK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static REC_TARGET_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static REC_CAPTURED_CHORD: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

fn rec_chord_slot() -> &'static std::sync::Mutex<Option<String>> {
    REC_CAPTURED_CHORD.get_or_init(|| std::sync::Mutex::new(None))
}

unsafe fn install_record_hook(hwnd: HWND) {
    uninstall_record_hook();
    REC_TARGET_HWND.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = rec_chord_slot().lock() {
        *g = None;
    }
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    if let Ok(hhk) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(record_ll_keyboard_proc), hinst, 0) {
        REC_HOOK.store(hhk.0 as isize, std::sync::atomic::Ordering::Relaxed);
    }
}

unsafe fn uninstall_record_hook() {
    let raw = REC_HOOK.swap(0, std::sync::atomic::Ordering::Relaxed);
    if raw != 0 {
        let _ = UnhookWindowsHookEx(HHOOK(raw as *mut _));
    }
    REC_TARGET_HWND.store(0, std::sync::atomic::Ordering::Relaxed);
}

unsafe extern "system" fn record_ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let vk = kb.vkCode;
            let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let win = (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;

            let is_mod = matches!(
                vk as u16,
                0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
            );
            if !is_mod {
                let any_mod = ctrl || alt || shift || win;
                let target_raw = REC_TARGET_HWND.load(std::sync::atomic::Ordering::Relaxed);
                if vk == VK_ESCAPE.0 as u32 && !any_mod {
                    // Standalone Escape cancels recording
                    if let Ok(mut g) = rec_chord_slot().lock() {
                        *g = Some(String::new());
                    }
                    if target_raw != 0 {
                        let _ = PostMessageW(HWND(target_raw as *mut _), WM_V2_RECORD_CAPTURED, WPARAM(0), LPARAM(0));
                    }
                    return LRESULT(1);
                }
                if let Some(chord) = normalize_vk_with_mods(vk, ctrl, alt, shift, win) {
                    if let Ok(mut g) = rec_chord_slot().lock() {
                        *g = Some(chord);
                    }
                    if target_raw != 0 {
                        let _ = PostMessageW(HWND(target_raw as *mut _), WM_V2_RECORD_CAPTURED, WPARAM(1), LPARAM(0));
                    }
                    // Suppress OS-level trigger (e.g. Win+Shift+S, Ctrl+Shift+Esc, Win+E) while recording
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

thread_local! {
    static V2_GLOBAL: RefCell<Option<V2State>> = const { RefCell::new(None) };
    static PENDING_DRAFT: RefCell<Option<ConfigV1>> = const { RefCell::new(None) };
    static SYNCING_EDITS: Cell<bool> = const { Cell::new(false) };
    // (dark, fg_colorref, bg_colorref, hbrush_raw) cached outside V2_GLOBAL so WM_CTLCOLOREDIT never re-enters V2_GLOBAL
    static EDIT_THEME: Cell<(bool, u32, u32, isize)> = const { Cell::new((true, 0x00FAF5F2, 0x002E211C, 0)) };
    static EDIT_FONT: Cell<isize> = const { Cell::new(0) };
}

pub fn diag_log(msg: &str) {
    use std::sync::OnceLock;
    static DIAG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    let Some(path) = DIAG_PATH.get_or_init(|| {
        std::env::var("ORVYN_DIAG_LOG").ok().map(|target| {
            if target == "1" || target.eq_ignore_ascii_case("true") {
                std::env::temp_dir().join("orvyn-v2-diag.log")
            } else {
                PathBuf::from(target)
            }
        })
    }) else {
        return;
    };
    #[link(name = "kernel32")]
    extern "system" {
        fn OutputDebugStringW(lp_output_string: *const u16);
    }
    let line = format!("[OrvynV2] {msg}\n");
    unsafe {
        let w = wide(&line);
        OutputDebugStringW(w.as_ptr());
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
    }
}

unsafe fn update_edit_theme(dark: bool, accent: [u8; 3]) {
    let tok = ThemeTokens::for_theme(dark, accent);
    let fg = tok.text_primary[0] as u32
        | ((tok.text_primary[1] as u32) << 8)
        | ((tok.text_primary[2] as u32) << 16);
    let bg =
        tok.input_bg[0] as u32 | ((tok.input_bg[1] as u32) << 8) | ((tok.input_bg[2] as u32) << 16);
    EDIT_THEME.with(|cell| {
        let (cur_dark, cur_fg, cur_bg, cur_brush) = cell.get();
        if cur_brush != 0 && cur_dark == dark && cur_fg == fg && cur_bg == bg {
            return;
        }
        if cur_brush != 0 {
            let _ = DeleteObject(HGDIOBJ(cur_brush as *mut _));
        }
        let nb = CreateSolidBrush(COLORREF(bg)).0 as isize;
        cell.set((dark, fg, bg, nb));
    });
}

pub fn take_pending_config() -> Option<ConfigV1> {
    PENDING_DRAFT.with(|p| p.borrow_mut().take())
}

pub fn is_v2_visible() -> bool {
    V2_GLOBAL.with(|g| {
        if let Some(st) = g.borrow().as_ref() {
            unsafe { IsWindow(st.hwnd).as_bool() && IsWindowVisible(st.hwnd).as_bool() }
        } else {
            false
        }
    })
}

pub unsafe fn destroy_v2_window() {
    diag_log("destroy_v2_window");
    let hwnd = V2_GLOBAL.with(|g| g.borrow_mut().take().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub unsafe fn open_v2_window(
    ctl_hwnd: HWND,
    cfg: &ConfigV1,
    initial_page: Option<Page>,
    autostart: bool,
    hook_enabled: bool,
    hook_error: Option<String>,
) {
    diag_log(&format!("open_v2_window initial_page={initial_page:?}"));
    let existing = V2_GLOBAL.with(|g| g.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = existing {
        if IsWindow(hwnd).as_bool() {
            if let Some(p) = initial_page {
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        st.active_page = p;
                        st.onboarding_active = false;
                        st.scroll_y = 0.0;
                    }
                });
                sync_edits_outside_borrow();
            }
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            return;
        }
    }

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    register_v2_class(hinst.into());

    let mut wa = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let _ = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some((&mut wa as *mut RECT).cast()),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    );
    let sys_dpi = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
    let wa_w = (wa.right - wa.left).max(800);
    let wa_h = (wa.bottom - wa.top).max(600);
    let target_w = (1440.0 * sys_dpi).round() as i32;
    let target_h = (900.0 * sys_dpi).round() as i32;
    let base_w = target_w.min((wa_w as f32 * 0.94).round() as i32).max(960);
    let base_h = target_h.min((wa_h as f32 * 0.94).round() as i32).max(640);
    let pos_x = wa.left + (wa_w - base_w) / 2;
    let pos_y = wa.top + (wa_h - base_h) / 2;

    let hwnd = CreateWindowExW(
        WS_EX_APPWINDOW,
        CLS_ORVYN_V2,
        w!("Orvyn"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        pos_x,
        pos_y,
        base_w,
        base_h,
        None,
        None,
        hinst,
        None,
    )
    .unwrap_or_default();

    if hwnd.is_invalid() {
        diag_log("open_v2_window CreateWindowExW failed");
        return;
    }

    let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
    let dark = cfg.effective_dark();
    let accent = cfg.effective_accent_rgb();
    apply_dark_titlebar(hwnd, dark);
    apply_window_app_icon(hwnd);
    windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
    update_edit_theme(dark, accent);

    let show_onb =
        !cfg.settings.onboarding_completed && initial_page.unwrap_or(Page::Home) == Page::Home;
    let active_page = initial_page.unwrap_or(Page::Home);

    let mut st = V2State {
        hwnd,
        ctl_hwnd,
        cfg: cfg.clone(),
        saved_cfg: cfg.clone(),
        autostart,
        hook_enabled,
        hook_error,
        mem_info: current_process_memory(),
        active_page,
        onboarding_active: show_onb,
        onboarding_step: 0,
        dpi,
        pm: None,
        bgra: Vec::new(),
        text: TextEngine::new(),
        scroll_y: 0.0,
        max_scroll: 0.0,
        hovered: None,
        pressed: None,
        focused: None,
        hit_boxes: Vec::new(),
        focus_order: Vec::new(),
        tooltips: Vec::new(),
        mouse_pos: (-1.0, -1.0),
        confirm: None,
        dropdown: None,
        dropdown_anchor: None,
        dropdown_rects: Vec::new(),
        dropdown_hover: None,
        active_slider: None,
        edits: Vec::new(),
        edit_rects: Vec::new(),
        last_edit_geom: Vec::new(),
        syncing_edits: false,
        global_search: String::new(),
        preview_hover: None,
        preview_center_hover: false,
        preview_icons: Vec::new(),
        preview_rect: None,
        preview_anim_start: None,
        editor_folder_path: Vec::new(),
        editor_selected_slice: 0,
        editor_tab: EditorTab::Basic,
        icon_picker_open: false,
        icon_picker_backup: None,
        icon_category: 0,
        icon_search: String::new(),
        editor_row_rects: Vec::new(),
        editor_dragging_slice: None,
        wheel_dragging: None,
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
        ws_selected: 0,
        actions_category: 0,
        app_search: String::new(),
        discovered_apps: Vec::new(),
        apps_loaded: false,
        trigger_test_rect: None,
        trigger_test_msg: None,
        recording_custom_trigger: false,
        show_advanced_settings: false,
        help_topic: 0,
        ft: state::FileToolsUiState::default(),
        color_picker: None,
        recording: None,
    };

    st.text.set_font(&cfg.settings.font_family);
    diag_log("open_v2_window: refresh_preview_icons");
    st.refresh_preview_icons();
    diag_log("open_v2_window: create_edit_controls");
    create_edit_controls(hwnd, &mut st);
    diag_log("open_v2_window: collect_edit_texts");
    let pairs = collect_edit_texts(&st);

    V2_GLOBAL.with(|g| *g.borrow_mut() = Some(st));
    diag_log("open_v2_window: apply_edit_texts");
    apply_edit_texts(&pairs);
    let _ = SetTimer(hwnd, TIMER_MEM, 2000, None);

    let hwnd_raw = hwnd.0 as isize;
    // Async app discovery
    std::thread::spawn(move || {
        let apps = discover_installed_apps();
        unsafe {
            let target = HWND(hwnd_raw as *mut _);
            if IsWindow(target).as_bool() {
                let raw = Box::into_raw(Box::new(apps));
                if PostMessageW(target, WM_APPS_DISCOVERED, WPARAM(0), LPARAM(raw as isize))
                    .is_err()
                {
                    drop(Box::from_raw(raw));
                }
            }
        }
    });

    diag_log("open_v2_window: ShowWindow");
    let _ = ShowWindow(hwnd, SW_SHOW);
    diag_log("open_v2_window: SetForegroundWindow");
    let _ = SetForegroundWindow(hwnd);
    diag_log("open_v2_window: done");
}

pub unsafe fn open_v2_onboarding(
    ctl_hwnd: HWND,
    cfg: &ConfigV1,
    autostart: bool,
    hook_enabled: bool,
    hook_error: Option<String>,
) {
    open_v2_window(
        ctl_hwnd,
        cfg,
        Some(Page::Home),
        autostart,
        hook_enabled,
        hook_error,
    );
    V2_GLOBAL.with(|g| {
        if let Some(st) = g.borrow_mut().as_mut() {
            st.onboarding_active = true;
            st.onboarding_step = 0;
            let _ = InvalidateRect(st.hwnd, None, false);
        }
    });
    sync_edits_outside_borrow();
}

pub unsafe fn refresh_v2_if_open(
    cfg: &ConfigV1,
    autostart: bool,
    hook_enabled: bool,
    hook_error: Option<String>,
) {
    let mut hwnd_to_inval = None;
    let mut dark_accent = None;
    V2_GLOBAL.with(|g| {
        let mut guard = g.borrow_mut();
        let Some(st) = guard.as_mut() else { return };
        if !IsWindow(st.hwnd).as_bool() {
            return;
        }
        let has_unsaved = st.has_unsaved_changes();
        if !has_unsaved {
            st.cfg = cfg.clone();
            st.saved_cfg = cfg.clone();
            st.text.set_font(&cfg.settings.font_family);
            st.refresh_preview_icons();
        } else {
            // Preserve unsaved user edits; only sync active_workspace/runtime metadata
            st.saved_cfg = cfg.clone();
            if st
                .cfg
                .workspaces
                .iter()
                .any(|w| w.id == cfg.active_workspace)
            {
                st.cfg.active_workspace = cfg.active_workspace.clone();
            }
            st.refresh_preview_icons();
        }
        st.autostart = autostart;
        st.hook_enabled = hook_enabled;
        st.hook_error = hook_error;
        dark_accent = Some((st.is_dark(), st.tokens().accent));
        hwnd_to_inval = Some(st.hwnd);
    });
    if let Some((dark, accent)) = dark_accent {
        update_edit_theme(dark, accent);
    }
    if let Some(hwnd) = hwnd_to_inval {
        sync_edits_outside_borrow();
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe fn register_v2_class(hinst: HINSTANCE) {
    let (h_icon, h_icon_sm) = load_class_app_icons(hinst);
    let mut wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(v2_wnd_proc),
        hInstance: hinst,
        hIcon: h_icon,
        hIconSm: h_icon_sm,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hbrBackground: HBRUSH(std::ptr::null_mut()),
        lpszClassName: CLS_ORVYN_V2,
        ..Default::default()
    };
    let _ = RegisterClassExW(&mut wc);
}

unsafe fn update_edit_font_dpi(st: &V2State) {
    let px = -(14.5 * st.dpi).round() as i32;
    let edit_font = CreateFontW(
        px,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5, // CLEARTYPE_QUALITY
        0,
        w!("Segoe UI"),
    );
    EDIT_FONT.with(|f| {
        let old = f.get();
        if old != 0 {
            let _ = DeleteObject(HGDIOBJ(old as *mut _));
        }
        f.set(edit_font.0 as isize);
    });
    for &(_, eh) in &st.edits {
        if IsWindow(eh).as_bool() {
            let _ = SendMessageW(eh, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));
        }
    }
}

unsafe fn create_edit_controls(parent: HWND, st: &mut V2State) {
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    update_edit_font_dpi(st);
    let edit_font_raw = EDIT_FONT.with(|f| f.get());

    with_comctl6_actctx(hinst.into(), || {
        for &id in EditId::ALL {
            let eh = CreateWindowExW(
                WS_EX_LEFT,
                w!("EDIT"),
                PCWSTR::null(),
                WINDOW_STYLE(WS_CHILD.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_LEFT as u32),
                -1000,
                -1000,
                100,
                24,
                parent,
                HMENU(id as isize as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();
            if !eh.is_invalid() {
                let _ = SendMessageW(eh, WM_SETFONT, WPARAM(edit_font_raw as usize), LPARAM(1));
                let old = SetWindowLongPtrW(
                    eh,
                    GWLP_WNDPROC,
                    edit_subclass_proc as *const () as usize as isize,
                );
                ORIG_EDIT_PROC.store(old, Ordering::Relaxed);
                st.edits.push((id, eh));
            }
        }
    });

    for &(id, eh) in &st.edits {
        let cue = match id {
            EditId::GlobalSearch => "Search... (Ctrl+F)",
            EditId::SliceLabel => "Slice title...",
            EditId::SliceDesc => "Optional subtitle...",
            EditId::SliceTarget => "Path, command, URL or URI...",
            EditId::SliceArgs => "Arguments...",
            EditId::SliceWorkDir => "Working directory...",
            EditId::WsName => "Workspace name...",
            EditId::WsAccent => "#HEX accent...",
            EditId::AccentHex => "#HEX accent...",
            EditId::AppSearch => "Search templates or installed apps...",
            EditId::IconSearch => "Filter icons by name...",
            EditId::CenterTarget => "Center target...",
        };
        set_edit_cue(eh, cue);
    }
}

fn collect_edit_texts(st: &V2State) -> Vec<(HWND, String)> {
    let mut out = Vec::with_capacity(st.edits.len());
    for &(id, eh) in &st.edits {
        let text = match id {
            EditId::GlobalSearch => st.global_search.clone(),
            EditId::SliceLabel => st
                .current_slice()
                .map(|s| s.label.clone())
                .unwrap_or_default(),
            EditId::SliceDesc => st
                .current_slice()
                .and_then(|s| s.description.clone())
                .unwrap_or_default(),
            EditId::SliceTarget => match st.current_slice().map(|s| &s.action) {
                Some(
                    Action::Launch { executable, .. }
                    | Action::Command { executable, .. }
                    | Action::OpenTarget { target: executable },
                ) => executable.to_string_lossy().into_owned(),
                Some(Action::Url { url }) => url.clone(),
                _ => String::new(),
            },
            EditId::SliceArgs => match st.current_slice().map(|s| &s.action) {
                Some(Action::Launch { args, .. } | Action::Command { args, .. }) => args.join(" "),
                _ => String::new(),
            },
            EditId::SliceWorkDir => match st.current_slice().map(|s| &s.action) {
                Some(
                    Action::Launch {
                        working_directory, ..
                    }
                    | Action::Command {
                        working_directory, ..
                    },
                ) => working_directory
                    .as_ref()
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                _ => String::new(),
            },
            EditId::WsName => st
                .cfg
                .workspaces
                .get(st.ws_selected)
                .map(|w| w.name.clone())
                .unwrap_or_default(),
            EditId::WsAccent => st
                .cfg
                .workspaces
                .get(st.ws_selected)
                .and_then(|w| w.accent.clone())
                .unwrap_or_default(),
            EditId::AccentHex => st.cfg.settings.accent.clone(),
            EditId::AppSearch => st.app_search.clone(),
            EditId::IconSearch => st.icon_search.clone(),
            EditId::CenterTarget => match &st.cfg.settings.center_action {
                CenterAction::Launch { executable, .. }
                | CenterAction::OpenTarget { target: executable } => {
                    executable.to_string_lossy().into_owned()
                }
                CenterAction::Url { url } => url.clone(),
                _ => String::new(),
            },
        };
        out.push((eh, text));
    }
    out
}

unsafe fn apply_edit_texts(pairs: &[(HWND, String)]) {
    SYNCING_EDITS.with(|s| s.set(true));
    for (eh, text) in pairs {
        if IsWindow(*eh).as_bool() {
            let cur = read_edit_text(*eh);
            if cur != *text {
                let w = wide(text);
                let _ = SetWindowTextW(*eh, PCWSTR(w.as_ptr()));
            }
        }
    }
    SYNCING_EDITS.with(|s| s.set(false));
}

unsafe fn sync_edits_outside_borrow() {
    let pairs = V2_GLOBAL.with(|g| {
        g.borrow()
            .as_ref()
            .map(collect_edit_texts)
            .unwrap_or_default()
    });
    if !pairs.is_empty() {
        apply_edit_texts(&pairs);
    }
}

unsafe fn read_edit_text(eh: HWND) -> String {
    let len = GetWindowTextLengthW(eh) as usize;
    let mut buf = vec![0u16; len + 1];
    GetWindowTextW(eh, &mut buf);
    String::from_utf16_lossy(&buf[..len])
}

unsafe fn sync_state_from_edit(st: &mut V2State, id: EditId, val: &str) {
    if st.syncing_edits {
        return;
    }
    match id {
        EditId::GlobalSearch => st.global_search = val.to_string(),
        EditId::SliceLabel => {
            if let Some(s) = st.current_slice_mut() {
                s.label = val.to_string();
            }
        }
        EditId::SliceDesc => {
            if let Some(s) = st.current_slice_mut() {
                s.description = if val.trim().is_empty() {
                    None
                } else {
                    Some(val.to_string())
                };
            }
        }
        EditId::SliceTarget => {
            if let Some(s) = st.current_slice_mut() {
                match &mut s.action {
                    Action::Launch { executable, .. }
                    | Action::Command { executable, .. }
                    | Action::OpenTarget { target: executable } => {
                        *executable = PathBuf::from(val);
                    }
                    Action::Url { url } => {
                        *url = val.to_string();
                    }
                    _ => {}
                }
            }
        }
        EditId::SliceArgs => {
            if let Some(s) = st.current_slice_mut() {
                if let Action::Launch { args, .. } | Action::Command { args, .. } = &mut s.action {
                    *args = val.split_whitespace().map(|s| s.to_string()).collect();
                }
            }
        }
        EditId::SliceWorkDir => {
            if let Some(s) = st.current_slice_mut() {
                if let Action::Launch {
                    working_directory, ..
                }
                | Action::Command {
                    working_directory, ..
                } = &mut s.action
                {
                    *working_directory = if val.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(val))
                    };
                }
            }
        }
        EditId::WsName => {
            if let Some(w) = st.cfg.workspaces.get_mut(st.ws_selected) {
                w.name = val.to_string();
            }
        }
        EditId::WsAccent => {
            if let Some(w) = st.cfg.workspaces.get_mut(st.ws_selected) {
                w.accent = if val.trim().is_empty() {
                    None
                } else {
                    Some(val.to_string())
                };
            }
        }
        EditId::AccentHex => {
            if config::parse_hex_rgb(val).is_some() {
                st.cfg.settings.accent = val.to_string();
            }
        }
        EditId::AppSearch => st.app_search = val.to_string(),
        EditId::IconSearch => st.icon_search = val.to_string(),
        EditId::CenterTarget => match &mut st.cfg.settings.center_action {
            CenterAction::Launch { executable, .. }
            | CenterAction::OpenTarget { target: executable } => {
                *executable = PathBuf::from(val);
            }
            CenterAction::Url { url } => {
                *url = val.to_string();
            }
            _ => {}
        },
    }
}

#[derive(Clone, Debug)]
struct EditMove {
    id: EditId,
    hwnd: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    visible: bool,
}

fn compute_edit_moves(st: &mut V2State) -> Vec<EditMove> {
    let active_rects = st.edit_rects.clone();
    let head_h = 56.0 * st.dpi;
    let win_h = st
        .pm
        .as_ref()
        .map(|p| p.height() as f32)
        .unwrap_or(2400.0);
    // Allow generous vertical height so font ascenders and descenders (g, j, p, q, y) never clip.
    let font_h = (22.0 * st.dpi).round();
    let mut out = Vec::new();
    for &(id, eh) in &st.edits {
        let (x, y, w, h, visible) =
            if let Some(&(_, r)) = active_rects.iter().find(|(rid, _)| *rid == id) {
                // Note: page renderers already offset `r.y` by `-st.scroll_y`, so do NOT
                // subtract `st.scroll_y` a second time here.
                let actual_y = r.y;
                let eh_px = font_h.min(r.h - 4.0).max(16.0);
                let pad_y = ((r.h - eh_px) * 0.5).max(2.0).round() as i32;
                let is_header_or_modal = matches!(id, EditId::GlobalSearch | EditId::IconSearch);
                let min_y = if is_header_or_modal { 0.0 } else { head_h + 2.0 };
                let max_y = win_h - 4.0;
                if actual_y >= min_y && actual_y + r.h <= max_y {
                    (
                        r.x as i32 + (8.0 * st.dpi).round() as i32,
                        actual_y.round() as i32 + pad_y,
                        (r.w - 14.0 * st.dpi).max(20.0) as i32,
                        eh_px as i32,
                        true,
                    )
                } else {
                    (-1000, -1000, 10, 10, false)
                }
            } else {
                (-1000, -1000, 10, 10, false)
            };
        let geom = (id, x, y, w, h, visible);
        let changed = !st.last_edit_geom.contains(&geom);
        if changed {
            out.push(EditMove {
                id,
                hwnd: eh,
                x,
                y,
                w,
                h,
                visible,
            });
        }
    }
    st.last_edit_geom = st
        .edits
        .iter()
        .map(|&(id, _)| {
            if let Some(m) = out.iter().find(|m| m.id == id) {
                (id, m.x, m.y, m.w, m.h, m.visible)
            } else if let Some(&prev) = st.last_edit_geom.iter().find(|g| g.0 == id) {
                prev
            } else {
                (id, -1000, -1000, 10, 10, false)
            }
        })
        .collect();
    out
}

unsafe fn apply_edit_moves(moves: &[EditMove]) {
    for m in moves {
        if !IsWindow(m.hwnd).as_bool() {
            continue;
        }
        if m.visible {
            let _ = MoveWindow(m.hwnd, m.x, m.y, m.w, m.h, false);
            let _ = ShowWindow(m.hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(m.hwnd, None, true);
        } else {
            let _ = ShowWindow(m.hwnd, SW_HIDE);
            let _ = MoveWindow(m.hwnd, -1000, -1000, 10, 10, false);
        }
    }
}

// ----------------- Shell Layout & Frame Renderer -----------------

unsafe fn render_v2_shell(st: &mut V2State, width: u32, height: u32) {
    if width == 0 || height == 0 {
        return;
    }
    let mut pm_owned = match st.pm.take() {
        Some(p) if p.width() == width && p.height() == height => p,
        _ => match Pixmap::new(width, height) {
            Some(p) => p,
            None => return,
        },
    };
    let pm = &mut pm_owned;

    let tok = st.tokens();
    let ts = TypeScale::scaled(st.dpi);
    let k = st.dpi;
    pm.fill(tiny_skia::Color::from_rgba8(
        tok.bg[0], tok.bg[1], tok.bg[2], 255,
    ));

    st.hit_boxes.clear();
    st.focus_order.clear();
    st.tooltips.clear();
    st.edit_rects.clear();
    st.dropdown_anchor = None;
    st.dropdown_rects.clear();
    st.preview_rect = None;
    st.trigger_test_rect = None;

    if st.onboarding_active {
        pages_home::render_onboarding(pm, st, k, &tok);
        st.pm = Some(pm_owned);
        return;
    }

    // Subtle Spatial Studio ambient canvas illumination
    let glow_a_top = if tok.dark { 18 } else { 8 };
    draw_ambient_canvas_glow(
        pm,
        width as f32 * 0.54,
        height as f32 * 0.36,
        (width.max(height) as f32) * 0.40,
        tok.accent,
        glow_a_top,
    );

    // --- 1. Compact Top Command Bar ---
    let head_h = 56.0 * k;
    let bar_bg_a = if tok.dark { 0.72 } else { 0.82 };
    if let Some(p) = round_rect_path(0.0, 0.0, width as f32, head_h, 0.0) {
        pm.fill_path(
            &p,
            &solid(tok.bg, bar_bg_a),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    draw_separator(pm, 0.0, head_h - 1.0 * k, width as f32, k, &tok);

    // Left: Brand mark + Workspace switcher pill
    vector_icons::draw_orvyn_symbol(pm, 30.0 * k, head_h * 0.5, 22.0 * k, tok.accent, 1.0);
    st.text.draw_heading_left(
        pm,
        "Orvyn",
        49.0 * k,
        head_h * 0.5 - 1.0 * k,
        ts.section_title,
        74.0 * k,
        tok.text_primary,
        0.98,
    );

    let active_ws_name = st.active_ws().name.clone();
    let ws_accent = st
        .active_ws()
        .accent
        .as_deref()
        .and_then(config::parse_hex_rgb)
        .unwrap_or(tok.accent);
    let ws_pill_w =
        (st.text.width(&active_ws_name, ts.supporting) + 38.0 * k).clamp(92.0 * k, 186.0 * k);
    let ws_pill_h = 28.0 * k;
    let ws_pill_r = FRect::new(112.0 * k, (head_h - ws_pill_h) * 0.5, ws_pill_w, ws_pill_h);
    let ws_hov = st.is_hovered(HitId::HomeOpenWorkspaces);
    draw_glass_pill(pm, ws_pill_r, false, ws_hov, k, &tok);
    if let Some(dp) = round_rect_path(
        ws_pill_r.x + 11.0 * k,
        ws_pill_r.y + (ws_pill_h - 8.0 * k) * 0.5,
        8.0 * k,
        8.0 * k,
        4.0 * k,
    ) {
        pm.fill_path(
            &dp,
            &solid(ws_accent, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    st.text.draw_left(
        pm,
        &active_ws_name,
        ws_pill_r.x + 25.0 * k,
        ws_pill_r.y + ws_pill_h * 0.5,
        ts.supporting,
        ws_pill_w - 34.0 * k,
        tok.text_primary,
        0.96,
    );
    st.register_hit(ws_pill_r, HitId::HomeOpenWorkspaces, true);
    st.tooltips.push((ws_pill_r, "Switch or manage workspaces"));

    // Right: Contextual Save & Apply, Revert, Unsaved (only shown when there are actual changes)
    let dirty = st.has_unsaved_changes();
    let mut right_edge = width as f32 - 18.0 * k;
    if dirty {
        let save_r = FRect::new(
            right_edge - 130.0 * k,
            (head_h - 32.0 * k) * 0.5,
            130.0 * k,
            32.0 * k,
        );
        let save_hov = st.is_hovered(HitId::HeaderPrimaryCta);
        let save_foc = st.is_focused(HitId::HeaderPrimaryCta);
        draw_button_v2(
            pm,
            &mut st.text,
            save_r,
            "Save & Apply",
            Some("check"),
            ButtonVariant::Primary,
            ControlState {
                hovered: save_hov,
                focused: save_foc,
                ..ControlState::normal()
            },
            k,
            &tok,
        );
        st.register_hit(save_r, HitId::HeaderPrimaryCta, true);
        right_edge = save_r.x - 10.0 * k;

        let rev_r = FRect::new(
            right_edge - 66.0 * k,
            (head_h - 30.0 * k) * 0.5,
            66.0 * k,
            30.0 * k,
        );
        let rev_hov = st.is_hovered(HitId::HeaderRevert);
        draw_button_v2(
            pm,
            &mut st.text,
            rev_r,
            "Revert",
            None,
            ButtonVariant::Ghost,
            ControlState {
                hovered: rev_hov,
                ..ControlState::normal()
            },
            k,
            &tok,
        );
        st.register_hit(rev_r, HitId::HeaderRevert, true);
        right_edge = rev_r.x - 8.0 * k;

        let _uw = draw_status_badge(
            pm,
            &mut st.text,
            right_edge - 76.0 * k,
            head_h * 0.5,
            "Unsaved",
            BadgeTone::Warning,
            true,
            k,
            &tok,
        );
        right_edge -= 86.0 * k;
    } else {
        let _sw = draw_status_badge(
            pm,
            &mut st.text,
            right_edge - 66.0 * k,
            head_h * 0.5,
            "Saved",
            BadgeTone::Success,
            true,
            k,
            &tok,
        );
        right_edge -= 78.0 * k;
    }

    // Center: Floating Global Search Capsule (Ctrl+F)
    let search_left_bound = ws_pill_r.x + ws_pill_r.w + 18.0 * k;
    let search_right_bound = right_edge - 18.0 * k;
    let avail_search_w = (search_right_bound - search_left_bound).max(160.0 * k);
    let search_w = avail_search_w.min(340.0 * k);
    let search_h = 32.0 * k;
    let search_x = (search_left_bound + (avail_search_w - search_w) * 0.5).max(search_left_bound);
    let search_r = FRect::new(search_x, (head_h - search_h) * 0.5, search_w, search_h);
    crate::ui_design::draw_input_field(pm, search_r, search_h * 0.5, false, k, &tok);
    vector_icons::draw_vector_icon(
        pm,
        "search",
        search_r.x + 16.0 * k,
        search_r.y + search_h * 0.5,
        13.0 * k,
        tok.text_muted,
        0.92,
    );
    st.edit_rects.push((
        EditId::GlobalSearch,
        FRect::new(
            search_r.x + 26.0 * k,
            search_r.y + 3.0 * k,
            (search_r.w - 38.0 * k).max(60.0 * k),
            search_h - 6.0 * k,
        ),
    ));

    // --- 2. Slim Floating Icon Navigation Rail ---
    let rail_margin_x = 14.0 * k;
    let rail_w = 56.0 * k;
    let rail_top = head_h + 18.0 * k;
    let rail_h = (height as f32 - rail_top - 18.0 * k).max(320.0 * k);
    let rail_r = FRect::new(rail_margin_x, rail_top, rail_w, rail_h);
    draw_spatial_rail(pm, rail_r, k, &tok);

    let btn_s = 38.0 * k;
    let btn_x = rail_r.x + (rail_w - btn_s) * 0.5;
    let mut ny = rail_r.y + 12.0 * k;
    let nav_gap = if rail_h < 500.0 * k { 4.0 * k } else { 7.0 * k };

    for &page in Page::ALL {
        let is_sel = st.active_page == page;
        let id = HitId::Nav(page);
        let hov = st.is_hovered(id);
        let nr = FRect::new(btn_x, ny, btn_s, btn_s);

        if is_sel || hov {
            if let Some(p) = round_rect_path(nr.x, nr.y, nr.w, nr.h, 11.0 * k) {
                let bg = if is_sel {
                    mix_rgb(
                        tok.surface_elevated,
                        tok.accent,
                        if tok.dark { 0.24 } else { 0.16 },
                    )
                } else {
                    tok.surface_hover
                };
                pm.fill_path(
                    &p,
                    &solid(bg, if is_sel { 0.98 } else { 0.72 }),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                if is_sel {
                    pm.stroke_path(
                        &p,
                        &solid(tok.accent, 0.42),
                        &tiny_skia::Stroke {
                            width: 1.0 * k,
                            ..tiny_skia::Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        if is_sel {
            if let Some(bar) = round_rect_path(
                rail_r.x + 2.5 * k,
                nr.y + 10.0 * k,
                3.0 * k,
                nr.h - 20.0 * k,
                1.5 * k,
            ) {
                pm.fill_path(
                    &bar,
                    &solid(tok.accent, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }

        let fg = if is_sel {
            tok.accent
        } else if hov {
            tok.text_primary
        } else {
            tok.text_secondary
        };
        vector_icons::draw_vector_icon(
            pm,
            page.icon(),
            nr.x + nr.w * 0.5,
            nr.y + nr.h * 0.5,
            17.0 * k,
            fg,
            1.0,
        );
        st.register_hit(nr, id, true);
        if !is_sel {
            let tip = match page {
                Page::Home => "Home",
                Page::WheelEditor => "Editor",
                Page::Workspaces => "Workspaces",
                Page::Actions => "Actions",
                Page::Appearance => "Appearance",
                Page::Input => "Input",
                Page::Settings => "Settings",
                Page::Help => "Help",
                Page::FileTools => "File Tools",
            };
            st.tooltips.push((nr, tip));
        }
        ny += btn_s + nav_gap;
    }

    // Bottom Utility Icons inside the Floating Rail (File Tools above Live Wheel)
    let util_div_y = rail_r.y + rail_r.h - 138.0 * k;
    draw_separator(
        pm,
        rail_r.x + 12.0 * k,
        util_div_y,
        rail_w - 24.0 * k,
        k,
        &tok,
    );

    let ft_sel = st.active_page == Page::FileTools;
    let ft_id = HitId::Nav(Page::FileTools);
    let ft_hov = st.is_hovered(ft_id);
    let ft_r = FRect::new(btn_x, util_div_y + 10.0 * k, btn_s, btn_s);
    if ft_sel || ft_hov {
        if let Some(p) = round_rect_path(ft_r.x, ft_r.y, ft_r.w, ft_r.h, 11.0 * k) {
            let bg = if ft_sel {
                mix_rgb(tok.surface_elevated, tok.accent, if tok.dark { 0.24 } else { 0.16 })
            } else {
                tok.surface_hover
            };
            pm.fill_path(&p, &solid(bg, if ft_sel { 0.98 } else { 0.72 }), FillRule::Winding, Transform::identity(), None);
            if ft_sel {
                pm.stroke_path(
                    &p,
                    &solid(tok.accent, 0.42),
                    &tiny_skia::Stroke { width: 1.0 * k, ..tiny_skia::Stroke::default() },
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    if ft_sel {
        if let Some(bar) = round_rect_path(rail_r.x + 2.5 * k, ft_r.y + 10.0 * k, 3.0 * k, ft_r.h - 20.0 * k, 1.5 * k) {
            pm.fill_path(&bar, &solid(tok.accent, 1.0), FillRule::Winding, Transform::identity(), None);
        }
    }
    vector_icons::draw_vector_icon(
        pm,
        Page::FileTools.icon(),
        ft_r.x + ft_r.w * 0.5,
        ft_r.y + ft_r.h * 0.5,
        17.0 * k,
        if ft_sel { tok.accent } else if ft_hov { tok.text_primary } else { tok.text_secondary },
        1.0,
    );
    st.register_hit(ft_r, ft_id, true);
    if !ft_sel {
        st.tooltips.push((ft_r, "File Tools"));
    }

    let try_r = FRect::new(btn_x, ft_r.y + btn_s + 6.0 * k, btn_s, btn_s);
    let try_hov = st.is_hovered(HitId::SidebarTryWheel);
    if let Some(p) = round_rect_path(try_r.x, try_r.y, try_r.w, try_r.h, 11.0 * k) {
        pm.fill_path(
            &p,
            &solid(
                if try_hov {
                    tok.accent_hover
                } else {
                    tok.accent
                },
                if try_hov { 0.30 } else { 0.16 },
            ),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    vector_icons::draw_vector_icon(
        pm,
        "orvyn",
        try_r.x + try_r.w * 0.5,
        try_r.y + try_r.h * 0.5,
        18.0 * k,
        tok.accent,
        1.0,
    );
    st.register_hit(try_r, HitId::SidebarTryWheel, true);
    st.tooltips.push((try_r, "Try Live Wheel"));

    let tog_r = FRect::new(btn_x, try_r.y + btn_s + 6.0 * k, btn_s, 30.0 * k);
    let tog_hov = st.is_hovered(HitId::SidebarToggleWheel);
    if tog_hov {
        if let Some(p) = round_rect_path(tog_r.x, tog_r.y, tog_r.w, tog_r.h, 9.0 * k) {
            pm.fill_path(
                &p,
                &solid(tok.surface_hover, 0.85),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    let status_dot_col = if st.hook_error.is_some() {
        tok.danger
    } else if st.hook_enabled {
        tok.success
    } else {
        tok.warning
    };
    if let Some(dp) = round_rect_path(
        tog_r.x + (tog_r.w - 10.0 * k) * 0.5,
        tog_r.y + (tog_r.h - 10.0 * k) * 0.5,
        10.0 * k,
        10.0 * k,
        5.0 * k,
    ) {
        pm.fill_path(
            &dp,
            &solid(status_dot_col, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    st.register_hit(tog_r, HitId::SidebarToggleWheel, true);
    st.tooltips.push((
        tog_r,
        if st.hook_enabled {
            "Engine Active (click to pause)"
        } else {
            "Engine Paused (click to resume)"
        },
    ));

    let pal = UiPalette::for_theme(tok.dark, tok.accent);

    // --- 3. Main Open Spatial Canvas Area ---
    let content_x = rail_r.x + rail_r.w + 22.0 * k;
    let content_y = head_h + 16.0 * k - st.scroll_y;
    let content_w = (width as f32 - content_x - 24.0 * k).max(400.0 * k);
    let view_h = height as f32 - head_h;

    // Preserve the fixed top header strip and hits count so scrolled page content never paints over the header.
    let head_rows = (head_h.ceil() as usize).min(height as usize);
    let head_bytes = head_rows * (width as usize) * 4;
    let saved_header = pm.data()[..head_bytes].to_vec();
    let header_hits_len = st.hit_boxes.len();

    let content_bottom = match st.active_page {
        Page::Home => pages_home::render_home(pm, st, content_x, content_y, content_w, k, &tok),
        Page::WheelEditor => pages_editor::render_wheel_editor(
            pm, st, content_x, content_y, content_w, view_h, k, &tok,
        ),
        Page::Workspaces => {
            pages_workspaces::render_workspaces(pm, st, content_x, content_y, content_w, k, &tok)
        }
        Page::Actions => {
            pages_actions::render_actions(pm, st, content_x, content_y, content_w, k, &tok)
        }
        Page::Appearance => {
            pages_appearance::render_appearance(pm, st, content_x, content_y, content_w, k, &tok)
        }
        Page::Input => pages_input::render_input(pm, st, content_x, content_y, content_w, k, &tok),
        Page::Settings => {
            pages_settings::render_settings(pm, st, content_x, content_y, content_w, k, &tok)
        }
        Page::Help => pages_help::render_help(pm, st, content_x, content_y, content_w, k, &tok),
        Page::FileTools => {
            pages_file_tools::render_file_tools(pm, st, content_x, content_y, content_w, k, &tok)
        }
    };

    // Clip any scrolled content hitboxes that drifted above the fixed header line.
    if st.hit_boxes.len() > header_hits_len {
        let mut kept = st.hit_boxes.split_off(header_hits_len);
        kept.retain(|(rect, _)| rect.y + rect.h > head_h && rect.y < height as f32);
        for (rect, _) in &mut kept {
            if rect.y < head_h {
                let delta = head_h - rect.y;
                rect.y = head_h;
                rect.h = (rect.h - delta).max(0.0);
            }
        }
        st.hit_boxes.extend(kept);
    }
    // Restore crisp fixed top header pixels on top of any scrolled content.
    pm.data_mut()[..head_bytes].copy_from_slice(&saved_header);

    let total_h = content_bottom + st.scroll_y - head_h;
    st.max_scroll = (total_h - view_h + 30.0 * k).max(0.0);
    if st.max_scroll > 0.0 {
        draw_scrollbar(
            pm,
            FRect::new(width as f32 - 12.0 * k, head_h, 8.0 * k, view_h),
            st.scroll_y,
            st.max_scroll,
            view_h,
            k,
            &pal,
        );
    }

    // --- 4. Floating Overlays (Dropdowns, Global Search Results, Tooltips, Confirm Modal) ---
    if let (Some(dd_id), Some(anchor)) = (st.dropdown, st.dropdown_anchor) {
        if dd_id == DropdownId::FontFamily {
            let labels: Vec<&str> = pages_appearance::FONT_FAMILIES
                .iter()
                .map(|(l, _)| *l)
                .collect();
            let cur_sel = pages_appearance::FONT_FAMILIES
                .iter()
                .position(|(_, f)| f.eq_ignore_ascii_case(&st.cfg.settings.font_family))
                .unwrap_or(0);
            let rects = draw_dropdown_menu(
                pm,
                &mut st.text,
                anchor,
                &labels,
                cur_sel,
                st.dropdown_hover,
                k,
                &tok,
            );
            for (ir, idx) in rects {
                st.dropdown_rects.push((ir, idx));
                st.register_hit(ir, HitId::DropdownItem(idx), false);
            }
        }
    }

    let q = st.global_search.trim().to_ascii_lowercase();
    if !q.is_empty() {
        render_global_search_popover(pm, st, search_r, &q, k, &tok);
    }

    if st.confirm.is_none() && st.dropdown.is_none() && !st.icon_picker_open {
        let (mx, my) = st.mouse_pos;
        if let Some((tr, tip)) = st
            .tooltips
            .iter()
            .rev()
            .find(|(r, _)| r.contains(mx, my))
            .copied()
        {
            if tr.x < 75.0 * k {
                draw_tooltip_right(
                    pm,
                    &mut st.text,
                    rail_r.x + rail_r.w + 10.0 * k,
                    tr.y + tr.h * 0.5,
                    tip,
                    k,
                    &tok,
                );
            } else {
                draw_tooltip(pm, &mut st.text, tr.x + tr.w * 0.5, tr.y, tip, k, &tok);
            }
        }
    }

    if let Some(dlg) = st.confirm.clone() {
        let hov_c = st.is_hovered(HitId::ConfirmCancel);
        let hov_a = st.is_hovered(HitId::ConfirmAccept);
        let (c_cancel, c_ok) = draw_confirm_dialog(
            pm,
            &mut st.text,
            &dlg.title,
            &dlg.body,
            &dlg.confirm_label,
            dlg.danger,
            hov_c,
            hov_a,
            k,
            &tok,
        );
        st.register_hit(c_cancel, HitId::ConfirmCancel, true);
        st.register_hit(c_ok, HitId::ConfirmAccept, true);
    }

    if st.color_picker.is_some() {
        color_picker::render_color_picker_modal(pm, st, k, &tok);
    }

    if st.confirm.is_some() || st.color_picker.is_some() {
        st.edit_rects.clear();
    } else if st.icon_picker_open {
        st.edit_rects.retain(|(id, _)| *id == EditId::IconSearch);
    }

    let _ = draw_badge;
    st.pm = Some(pm_owned);
}

fn render_global_search_popover(
    pm: &mut Pixmap,
    st: &mut V2State,
    search_r: FRect,
    q: &str,
    k: f32,
    tok: &ThemeTokens,
) {
    let ts = TypeScale::scaled(k);
    let mut results: Vec<(String, String, Page, Option<usize>)> = Vec::new();
    for &p in Page::ALL {
        if p.title().to_ascii_lowercase().contains(q)
            || p.subtitle().to_ascii_lowercase().contains(q)
            || p.keywords().contains(q)
        {
            results.push((
                p.title().to_string(),
                format!("Section • {}", p.subtitle()),
                p,
                None,
            ));
        }
    }
    for (si, s) in st.active_ws().slices.iter().enumerate() {
        if s.label.to_ascii_lowercase().contains(q) {
            results.push((
                s.label.clone(),
                "Slice in active wheel".into(),
                Page::WheelEditor,
                Some(si),
            ));
        }
    }
    for (wi, w) in st.cfg.workspaces.iter().enumerate() {
        if w.name.to_ascii_lowercase().contains(q) {
            results.push((
                w.name.clone(),
                "Workspace".into(),
                Page::Workspaces,
                Some(wi),
            ));
        }
    }
    results.truncate(6);

    let pop_w = 320.0 * k;
    let row_h = 40.0 * k;
    let pop_h = if results.is_empty() {
        54.0 * k
    } else {
        results.len() as f32 * row_h + 12.0 * k
    };
    let pop_x = search_r.x + search_r.w + 18.0 * k;
    let pop_y = search_r.y;
    let pr = FRect::new(pop_x, pop_y, pop_w, pop_h);
    draw_panel(pm, pr, 10.0 * k, true, false, false, k, tok);

    if results.is_empty() {
        st.text.draw(
            pm,
            "No matching settings, slices, or pages",
            pr.x + pr.w * 0.5,
            pr.y + pr.h * 0.5,
            ts.supporting,
            pr.w - 20.0 * k,
            tok.text_muted,
            0.9,
        );
        return;
    }

    for (ri, (title, sub, page, extra)) in results.into_iter().enumerate() {
        let rr = FRect::new(
            pr.x + 6.0 * k,
            pr.y + 6.0 * k + ri as f32 * row_h,
            pr.w - 12.0 * k,
            row_h - 2.0 * k,
        );
        let id = HitId::SearchResult(page, extra);
        let hov = st.is_hovered(id);
        if hov {
            draw_panel(pm, rr, 7.0 * k, true, false, false, k, tok);
        }
        vector_icons::draw_vector_icon(
            pm,
            page.icon(),
            rr.x + 16.0 * k,
            rr.y + rr.h * 0.5,
            14.0 * k,
            tok.accent,
            1.0,
        );
        st.text.draw_left(
            pm,
            &title,
            rr.x + 34.0 * k,
            rr.y + 13.0 * k,
            ts.body,
            rr.w - 44.0 * k,
            tok.text_primary,
            0.98,
        );
        st.text.draw_left(
            pm,
            &sub,
            rr.x + 34.0 * k,
            rr.y + 28.0 * k,
            ts.meta,
            rr.w - 44.0 * k,
            tok.text_muted,
            0.9,
        );
        st.register_hit(rr, id, false);
    }
}

#[derive(Clone, Debug)]
enum DeferredEffect {
    None,
    SyncEdits,
    RecordFinished {
        ctl_hwnd: HWND,
    },
    SaveAndApply {
        ctl_hwnd: HWND,
        cfg: ConfigV1,
    },
    PostCtl {
        ctl_hwnd: HWND,
        msg: u32,
        wp: usize,
        draft: Option<ConfigV1>,
    },
    BrowseTarget {
        hwnd: HWND,
    },
    BrowseWorkDir {
        hwnd: HWND,
    },
    BrowseCustomIcon {
        hwnd: HWND,
    },
    FtPickFiles {
        hwnd: HWND,
        batch: bool,
    },
    FtPickOutputFolder {
        hwnd: HWND,
    },
    FtStartPoll {
        hwnd: HWND,
    },
    FtOpenDir(PathBuf),
    FtOpenUrl(String),
    FtOpenWindowsSecurity,
    FtCopyText {
        hwnd: HWND,
        text: String,
    },
    FtInstallFfmpeg {
        hwnd: HWND,
    },
    FtSetBannerTimer {
        hwnd: HWND,
        ms: u32,
    },
    ApplyThemeTitlebar {
        hwnd: HWND,
        dark: bool,
        accent: [u8; 3],
        sync_edits: bool,
    },
    OpenConfigFolder,
    OpenUrl(String),
}

// ----------------- Win32 Window Procedure & Event Handlers -----------------

unsafe extern "system" fn v2_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            diag_log("v2_wnd_proc WM_CREATE");
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            mmi.ptMinTrackSize.x = (920.0 * dpi).round() as i32;
            mmi.ptMinTrackSize.y = (620.0 * dpi).round() as i32;
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32 / 96.0;
            V2_GLOBAL.with(|g| {
                if let Some(st) = g.borrow_mut().as_mut() {
                    st.dpi = new_dpi.max(1.0);
                    st.last_edit_geom.clear();
                    update_edit_font_dpi(st);
                }
            });
            let suggested = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_PAINT => {
            diag_log("v2_wnd_proc WM_PAINT start");
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            let mut edit_moves = Vec::new();
            let mut theme_info = None;
            V2_GLOBAL.with(|g| {
                if let Some(st) = g.borrow_mut().as_mut() {
                    diag_log(&format!(
                        "WM_PAINT render_v2_shell page={:?} w={w} h={h}",
                        st.active_page
                    ));
                    render_v2_shell(st, w, h);
                    if let Some(pm) = &st.pm {
                        present_pixmap_to_hdc(hdc, pm, &mut st.bgra);
                    }
                    edit_moves = compute_edit_moves(st);
                    theme_info = Some((st.is_dark(), st.tokens().accent));
                }
            });
            let _ = EndPaint(hwnd, &ps);
            if let Some((dark, accent)) = theme_info {
                update_edit_theme(dark, accent);
            }
            if !edit_moves.is_empty() {
                apply_edit_moves(&edit_moves);
            }
            diag_log("v2_wnd_proc WM_PAINT end");
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xffff) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xffff) as i16 as f32;

            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);

            let need_inval = V2_GLOBAL.with(|g| {
                let mut guard = g.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };
                st.mouse_pos = (px, py);

                // Custom HSV Color Picker dragging
                if let Some(ref mut cp) = st.color_picker {
                    if cp.dragging_sv {
                        cp.update_sv(px, py);
                        return true;
                    }
                    if cp.dragging_hue {
                        cp.update_hue(px);
                        return true;
                    }
                }

                // Slider dragging
                if let Some((kind, r)) = st.active_slider {
                    let frac = ((px - r.x) / r.w).clamp(0.0, 1.0);
                    pages_appearance::apply_slider_fraction(&mut st.cfg, kind, frac);
                    return true;
                }

                // Direct Radial Wheel Drag-and-Drop Reordering
                if let Some((_from_idx, _sx, _sy, cur_target)) = st.wheel_dragging {
                    if let Some(pr) = st.preview_rect {
                        let count = st.current_slices().len();
                        if let Some(new_target) =
                            preview::slot_from_angle(pr, px, py, &st.cfg, count, st.dpi)
                        {
                            if new_target != cur_target {
                                if let Some(wd) = st.wheel_dragging.as_mut() {
                                    wd.3 = new_target;
                                }
                            }
                        }
                    }
                    return true;
                }

                // Slice Drag-and-Drop Reordering
                if let Some((from_idx, _, ref mut target_idx)) = st.editor_dragging_slice {
                    let local_target = st
                        .editor_row_rects
                        .iter()
                        .position(|r| py < r.y + r.h * 0.5)
                        .unwrap_or(st.editor_row_rects.len());
                    if local_target != *target_idx {
                        *target_idx = local_target;
                        let _ = from_idx;
                        return true;
                    }
                    return false;
                }

                // Dropdown hover
                let mut dd_hov_changed = false;
                if st.dropdown.is_some() {
                    let new_dd_hov = st
                        .dropdown_rects
                        .iter()
                        .find(|(r, _)| r.contains(px, py))
                        .map(|(_, idx)| *idx);
                    if new_dd_hov != st.dropdown_hover {
                        st.dropdown_hover = new_dd_hov;
                        dd_hov_changed = true;
                    }
                }

                // Hit testing
                let mut hit = None;
                for &(r, id) in st.hit_boxes.iter().rev() {
                    if r.contains(px, py) {
                        hit = Some(id);
                        break;
                    }
                }

                // Interactive wheel preview hover
                let mut prev_changed = false;
                if let Some(pr) = st.preview_rect {
                    if pr.contains(px, py) {
                        let slices = st.current_slices().len();
                        let (h_slice, h_ctr) =
                            preview::hit_test_wheel_preview(pr, px, py, &st.cfg, slices, st.dpi);
                        if h_slice != st.preview_hover || h_ctr != st.preview_center_hover {
                            st.preview_hover = h_slice;
                            st.preview_center_hover = h_ctr;
                            prev_changed = true;
                        }
                    } else if st.preview_hover.is_some() || st.preview_center_hover {
                        st.preview_hover = None;
                        st.preview_center_hover = false;
                        prev_changed = true;
                    }
                }

                let tip_was = st.tooltips.iter().any(|(r, _)| r.contains(px, py));
                if hit != st.hovered || prev_changed || dd_hov_changed || tip_was {
                    st.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if need_inval {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            let need_inval = V2_GLOBAL.with(|g| {
                if let Some(st) = g.borrow_mut().as_mut() {
                    let changed = st.hovered.is_some()
                        || st.preview_hover.is_some()
                        || st.preview_center_hover
                        || st.dropdown_hover.is_some();
                    st.hovered = None;
                    st.preview_hover = None;
                    st.preview_center_hover = false;
                    st.dropdown_hover = None;
                    st.mouse_pos = (-1.0, -1.0);
                    changed
                } else {
                    false
                }
            });
            if need_inval {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_RBUTTONDOWN => {
            let px = (lparam.0 & 0xffff) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
            let shift_down = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let detected: Option<(crate::config::Trigger, &'static str)> = if msg == WM_MBUTTONDOWN {
                Some((crate::config::Trigger::Middle, "Middle Mouse Button"))
            } else if msg == WM_XBUTTONDOWN {
                if ((wparam.0 >> 16) & 0xFFFF) == 1 {
                    Some((crate::config::Trigger::XButton1, "Side Button Back (X1)"))
                } else {
                    Some((crate::config::Trigger::XButton2, "Side Button Forward (X2)"))
                }
            } else if msg == WM_RBUTTONDOWN && shift_down {
                Some((crate::config::Trigger::ShiftRight, "Shift + Right Hold"))
            } else {
                None
            };
            if let Some((trig, btn_name)) = detected {
                let hit_pad = V2_GLOBAL.with(|g| {
                    let mut guard = g.borrow_mut();
                    let Some(st) = guard.as_mut() else {
                        return false;
                    };
                    if st.recording_custom_trigger {
                        st.cfg.trigger = trig;
                        st.recording_custom_trigger = false;
                        st.trigger_test_msg = Some(format!(
                            "Recorded {btn_name}! Click Save & Apply to persist."
                        ));
                        true
                    } else if st.trigger_test_rect.is_some_and(|r| r.contains(px, py)) {
                        st.trigger_test_msg = Some(format!(
                            "Detected {btn_name}!"
                        ));
                        true
                    } else {
                        false
                    }
                });
                if hit_pad {
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            let px = (lparam.0 & 0xffff) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xffff) as i16 as f32;

            V2_GLOBAL.with(|g| {
                let mut guard = g.borrow_mut();
                let Some(st) = guard.as_mut() else { return };

                let mut hit = None;
                for &(r, id) in st.hit_boxes.iter().rev() {
                    if r.contains(px, py) {
                        hit = Some((r, id));
                        break;
                    }
                }

                if let Some((r, HitId::Slider(sk))) = hit {
                    st.active_slider = Some((sk, r));
                    let frac = ((px - r.x) / r.w).clamp(0.0, 1.0);
                    pages_appearance::apply_slider_fraction(&mut st.cfg, sk, frac);
                } else if let Some((_, HitId::ColorPickerSv)) = hit {
                    if let Some(ref mut cp) = st.color_picker {
                        cp.dragging_sv = true;
                        cp.update_sv(px, py);
                    }
                } else if let Some((_, HitId::ColorPickerHue)) = hit {
                    if let Some(ref mut cp) = st.color_picker {
                        cp.dragging_hue = true;
                        cp.update_hue(px);
                    }
                } else if st.active_page == Page::WheelEditor
                    && st.confirm.is_none()
                    && !st.icon_picker_open
                    && st.dropdown.is_none()
                {
                    if let Some((idx, _)) = st
                        .editor_row_rects
                        .iter()
                        .enumerate()
                        .find(|(_, r)| r.contains(px, py) && px < r.x + r.w - 66.0 * st.dpi)
                    {
                        st.editor_dragging_slice = Some((idx, py, idx));
                        st.editor_selected_slice = idx;
                    } else if let Some(pr) = st.preview_rect {
                        if pr.contains(px, py) {
                            let count = st.current_slices().len();
                            let (h_slice, h_ctr) =
                                preview::hit_test_wheel_preview(pr, px, py, &st.cfg, count, st.dpi);
                            if !h_ctr {
                                if let Some(idx) = h_slice {
                                    st.wheel_dragging = Some((idx, px, py, idx));
                                    st.editor_selected_slice = idx;
                                }
                            }
                        }
                    }
                }

                st.pressed = hit.map(|(_, id)| id);
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let px = (lparam.0 & 0xffff) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xffff) as i16 as f32;

            let effect = V2_GLOBAL.with(|g| {
                let mut guard = g.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return DeferredEffect::None;
                };
                st.active_slider = None;
                if let Some(ref mut cp) = st.color_picker {
                    cp.dragging_sv = false;
                    cp.dragging_hue = false;
                }

                // Finish Direct Radial Wheel Drag-and-Drop Reorder
                if let Some((from_idx, start_x, start_y, target_slot)) = st.wheel_dragging.take() {
                    let dist_sq = (px - start_x).powi(2) + (py - start_y).powi(2);
                    let threshold = 8.0 * st.dpi;
                    if dist_sq > threshold * threshold && target_slot != from_idx {
                        st.push_undo();
                        if let Some(list) = st.current_slices_mut() {
                            if from_idx < list.len() && target_slot < list.len() {
                                let item = list.remove(from_idx);
                                let dest = target_slot.min(list.len());
                                list.insert(dest, item);
                                st.editor_selected_slice = dest;
                                st.preview_hover = Some(dest);
                                st.refresh_preview_icons();
                            }
                        }
                        st.pressed = None;
                        return DeferredEffect::SyncEdits;
                    }
                }

                // Finish Drag-and-Drop slice reorder
                if let Some((from_idx, start_y, target_idx)) = st.editor_dragging_slice.take() {
                    if (py - start_y).abs() > 6.0 * st.dpi {
                        st.push_undo();
                        if let Some(list) = st.current_slices_mut() {
                            if from_idx < list.len() {
                                let item = list.remove(from_idx);
                                let mut dest = target_idx;
                                if dest > from_idx {
                                    dest = dest.saturating_sub(1);
                                }
                                let dest = dest.min(list.len());
                                list.insert(dest, item);
                                st.editor_selected_slice = dest;
                                st.refresh_preview_icons();
                            }
                        }
                        st.pressed = None;
                        return DeferredEffect::SyncEdits;
                    }
                }

                // Close dropdown if clicked outside dropdown menu and outside trigger
                let pressed = st.pressed.take();
                let mut hit = None;
                for &(r, id) in st.hit_boxes.iter().rev() {
                    if r.contains(px, py) {
                        hit = Some(id);
                        break;
                    }
                }

                if st.dropdown.is_some()
                    && !matches!(
                        hit,
                        Some(HitId::DropdownItem(_)) | Some(HitId::AppDropdown(_))
                    )
                {
                    st.dropdown = None;
                    st.dropdown_hover = None;
                }

                if let Some(p_id) = pressed {
                    if Some(p_id) == hit {
                        diag_log(&format!("click HitId={p_id:?}"));
                        return handle_action(st, p_id);
                    }
                }

                // Interactive radial preview click (only if no overlay button captured the click)
                if hit.is_none()
                    && st.confirm.is_none()
                    && !st.icon_picker_open
                    && st.dropdown.is_none()
                    && st.preview_rect.is_some_and(|pr| pr.contains(px, py))
                {
                    if st.preview_center_hover && !st.editor_folder_path.is_empty() {
                        st.editor_folder_path.pop();
                        st.editor_selected_slice = 0;
                        st.refresh_preview_icons();
                        return DeferredEffect::SyncEdits;
                    } else if let Some(idx) = st.preview_hover {
                        let is_folder = st
                            .current_slices()
                            .get(idx)
                            .is_some_and(|s| matches!(s.action, Action::Folder));
                        if st.active_page == Page::WheelEditor {
                            if is_folder
                                && st.editor_selected_slice == idx
                                && st.editor_folder_path.len() < 4
                            {
                                st.editor_folder_path.push(idx);
                                st.editor_selected_slice = 0;
                            } else {
                                st.editor_selected_slice = idx;
                            }
                            st.refresh_preview_icons();
                            return DeferredEffect::SyncEdits;
                        } else if is_folder && st.editor_folder_path.len() < 4 {
                            st.editor_folder_path.push(idx);
                            st.editor_selected_slice = 0;
                            st.refresh_preview_icons();
                            return DeferredEffect::SyncEdits;
                        }
                    }
                }

                DeferredEffect::None
            });
            run_deferred_effect(hwnd, effect);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xffff) as i16 as f32;
            V2_GLOBAL.with(|g| {
                if let Some(st) = g.borrow_mut().as_mut() {
                    st.scroll_y = (st.scroll_y - delta * 0.55).clamp(0.0, st.max_scroll);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_V2_RECORD_CAPTURED => {
            uninstall_record_hook();
            let captured = rec_chord_slot().lock().ok().and_then(|mut g| g.take());
            let mut ctl_to_notify = None;
            if let Some(chord) = captured {
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        if let Some(rec) = st.recording {
                            if !chord.is_empty() {
                                apply_recorded_chord(st, rec, chord);
                            }
                            st.recording = None;
                            ctl_to_notify = Some(st.ctl_hwnd);
                        }
                    }
                });
            }
            if let Some(ctl) = ctl_to_notify {
                let _ = PostMessageW(ctl, WM_V2_RECORDING_STATE, WPARAM(0), LPARAM(0));
            }
            sync_edits_outside_borrow();
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u32;
            let mut focus_edit_hwnd = None;
            let effect = V2_GLOBAL.with(|g| {
                let mut guard = g.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return DeferredEffect::None;
                };

                // Handle Shortcut Recording
                if let Some(rec) = st.recording {
                    let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                    let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let win = (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
                        || (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;
                    let any_mod = ctrl || alt || shift || win;
                    if vk == VK_ESCAPE.0 as u32 && !any_mod {
                        st.recording = None;
                        uninstall_record_hook();
                        return DeferredEffect::PostCtl {
                            ctl_hwnd: st.ctl_hwnd,
                            msg: WM_V2_RECORDING_STATE,
                            wp: 0,
                            draft: None,
                        };
                    }
                    if let Some(chord) = normalize_vk_with_mods(vk, ctrl, alt, shift, win) {
                        apply_recorded_chord(st, rec, chord);
                        st.recording = None;
                        uninstall_record_hook();
                        let ctl = st.ctl_hwnd;
                        return DeferredEffect::RecordFinished { ctl_hwnd: ctl };
                    }
                    return DeferredEffect::None;
                }

                let ctrl_down = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                if ctrl_down && vk == b'F' as u32 {
                    focus_edit_hwnd = st
                        .edits
                        .iter()
                        .find(|(id, _)| *id == EditId::GlobalSearch)
                        .map(|(_, h)| *h);
                    return DeferredEffect::None;
                }
                if ctrl_down && vk == b'Z' as u32 && st.active_page == Page::WheelEditor {
                    if st.undo_slices() {
                        return DeferredEffect::SyncEdits;
                    }
                    return DeferredEffect::None;
                }
                if ctrl_down && vk == b'Y' as u32 && st.active_page == Page::WheelEditor {
                    if st.redo_slices() {
                        return DeferredEffect::SyncEdits;
                    }
                    return DeferredEffect::None;
                }

                // Keyboard Tab navigation & Enter/Escape
                if vk == VK_TAB.0 as u32 {
                    let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    if !st.focus_order.is_empty() {
                        let cur_idx = st
                            .focused
                            .and_then(|f| st.focus_order.iter().position(|&x| x == f));
                        let next_idx = match cur_idx {
                            Some(idx) => {
                                if shift {
                                    if idx == 0 {
                                        st.focus_order.len() - 1
                                    } else {
                                        idx - 1
                                    }
                                } else {
                                    (idx + 1) % st.focus_order.len()
                                }
                            }
                            None => 0,
                        };
                        st.focused = Some(st.focus_order[next_idx]);
                    }
                } else if vk == VK_RETURN.0 as u32 || vk == VK_SPACE.0 as u32 {
                    if let Some(foc) = st.focused {
                        return handle_action(st, foc);
                    }
                } else if vk == VK_ESCAPE.0 as u32 {
                    if st.recording_custom_trigger {
                        st.recording_custom_trigger = false;
                        st.trigger_test_msg = Some("Custom trigger recording cancelled.".into());
                    } else if st.confirm.is_some() {
                        st.confirm = None;
                    } else if st.color_picker.is_some() {
                        st.color_picker = None;
                        return DeferredEffect::SyncEdits;
                    } else if st.icon_picker_open {
                        if let Some((orig_mode, orig_icon)) = st.icon_picker_backup.take() {
                            if let Some(s) = st.current_slice_mut() {
                                s.icon_mode = orig_mode;
                                s.icon = orig_icon;
                            }
                            st.refresh_preview_icons();
                        }
                        st.icon_picker_open = false;
                        return DeferredEffect::SyncEdits;
                    } else if st.dropdown.is_some() {
                        st.dropdown = None;
                        st.dropdown_hover = None;
                    } else if !st.global_search.is_empty() {
                        st.global_search.clear();
                        return DeferredEffect::SyncEdits;
                    }
                }
                DeferredEffect::None
            });
            if let Some(eh) = focus_edit_hwnd {
                let _ = SetFocus(eh);
            }
            run_deferred_effect(hwnd, effect);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CHAR | WM_SYSCHAR => {
            let rec =
                V2_GLOBAL.with(|g| g.borrow().as_ref().is_some_and(|st| st.recording.is_some()));
            if rec {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SYSCOMMAND => {
            const SC_KEYMENU_CMD: usize = 0xF100;
            let rec =
                V2_GLOBAL.with(|g| g.borrow().as_ref().is_some_and(|st| st.recording.is_some()));
            if (wparam.0 & 0xFFF0) == SC_KEYMENU_CMD && rec {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            if SYNCING_EDITS.with(|s| s.get()) {
                return LRESULT(0);
            }
            let id_code = (wparam.0 & 0xffff) as i32;
            let notif = ((wparam.0 >> 16) & 0xffff) as u32;
            if notif == EN_CHANGE_CODE {
                if let Some(&edit_id) = EditId::ALL.iter().find(|&&e| e as i32 == id_code) {
                    let eh = HWND(lparam.0 as *mut _);
                    let val = read_edit_text(eh);
                    let changed = V2_GLOBAL.with(|g| {
                        let mut guard = g.borrow_mut();
                        let Some(st) = guard.as_mut() else {
                            return false;
                        };
                        sync_state_from_edit(st, edit_id, &val);
                        if matches!(edit_id, EditId::SliceTarget | EditId::SliceLabel | EditId::WsAccent) {
                            st.refresh_preview_icons();
                        }
                        true
                    });
                    if changed {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            let (_, fg, bg, brush_raw) = EDIT_THEME.with(|cell| {
                let mut v = cell.get();
                if v.3 == 0 {
                    v.3 = CreateSolidBrush(COLORREF(v.2)).0 as isize;
                    cell.set(v);
                }
                v
            });
            let _ = SetTextColor(hdc, COLORREF(fg));
            let _ = SetBkColor(hdc, COLORREF(bg));
            LRESULT(brush_raw)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_MEM {
                let changed = V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        let next = current_process_memory();
                        if (next.working_set_mb - st.mem_info.working_set_mb).abs() >= 0.05 {
                            st.mem_info = next;
                            return st.active_page == Page::Home;
                        }
                    }
                    false
                });
                if changed {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if wparam.0 == TIMER_FT_POLL {
                let any_running = crate::file_tools::runtime()
                    .lock()
                    .map(|rt| rt.queue.jobs.iter().any(|j| !j.state.is_terminal()))
                    .unwrap_or(false);
                if !any_running {
                    let _ = KillTimer(hwnd, TIMER_FT_POLL);
                }
                let _ = InvalidateRect(hwnd, None, false);
            } else if wparam.0 == TIMER_FT_BANNER {
                let _ = KillTimer(hwnd, TIMER_FT_BANNER);
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        let _ = st.ft.prune_expired_banner();
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
            } else if wparam.0 == TIMER_PREVIEW_ANIM {
                let done = V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        if let Some(start) = st.preview_anim_start {
                            let open_ms = st.cfg.effective_open_ms();
                            if open_ms == 0
                                || start.elapsed().as_secs_f32() >= (open_ms as f32 / 1000.0)
                            {
                                st.preview_anim_start = None;
                                return true;
                            }
                            return false;
                        }
                    }
                    true
                });
                if done {
                    let _ = KillTimer(hwnd, TIMER_PREVIEW_ANIM);
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_APPS_DISCOVERED => {
            let raw = lparam.0 as *mut Vec<DiscoveredApp>;
            if !raw.is_null() {
                let apps = *Box::from_raw(raw);
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        st.discovered_apps = apps;
                        st.apps_loaded = true;
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_FFMPEG_INSTALL_DONE => {
            let raw = lparam.0 as *mut Result<String, String>;
            if !raw.is_null() {
                let res = *Box::from_raw(raw);
                // Re-discover engines so FFmpeg status updates via `ffmpeg -version` verification
                if let Ok(mut rt) = crate::file_tools::runtime().lock() {
                    rt.registry = crate::file_tools::engine::CapabilityRegistry::discover(
                        &crate::file_tools::engines_dir(),
                        &crate::file_tools::engines_config_path(),
                    );
                }
                let healthy = crate::file_tools::runtime()
                    .lock()
                    .map(|rt| {
                        rt.registry
                            .engines
                            .iter()
                            .any(|e| e.manifest.id == "media-ffmpeg" && e.health == crate::file_tools::engine::EngineHealth::Healthy)
                    })
                    .unwrap_or(false);
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        st.ft.ffmpeg_installing = false;
                        match res {
                            Ok(_) if healthy => {
                                st.ft.ffmpeg_status_msg = Some(("FFmpeg installed and verified with ffmpeg -version.".into(), false));
                                st.ft.set_banner("FFmpeg is ready for media operations.", false);
                            }
                            Ok(_) => {
                                st.ft.ffmpeg_status_msg = Some(("FFmpeg installation finished. Click Re-check or restart Orvyn to refresh PATH.".into(), false));
                                st.ft.set_banner("FFmpeg installed — click Re-check if status has not updated.", false);
                            }
                            Err(e) => {
                                let short = e.lines().last().unwrap_or(&e).trim().to_string();
                                st.ft.ffmpeg_status_msg = Some((format!("Install failed: {short}"), true));
                                st.ft.set_banner("FFmpeg installation failed. See Engines tab for details.", true);
                            }
                        }
                    }
                });
                let _ = SetTimer(hwnd, TIMER_FT_BANNER, 4500, None);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        crate::icons::WM_ICONS_READY => {
            V2_GLOBAL.with(|g| {
                if let Some(st) = g.borrow_mut().as_mut() {
                    let slices = st.current_slices().to_vec();
                    let show = st.cfg.settings.show_icons;
                    st.preview_icons = crate::icons::resolve_slice_icons(&slices, None, show);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CLOSE => {
            diag_log("v2_wnd_proc WM_CLOSE -> hiding window to tray");
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DROPFILES => {
            use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
            let hdrop = HDROP(wparam.0 as *mut _);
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
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        let n = dropped.len();
                        if st.active_page == Page::FileTools && st.ft.tab == state::FileToolsTab::Batch {
                            st.ft.batch_files.extend(dropped);
                        } else {
                            st.active_page = Page::FileTools;
                            st.ft.tab = state::FileToolsTab::Overview;
                            st.ft.selected_files.extend(dropped);
                        }
                        st.ft.refresh_ops();
                        st.ft.set_banner(format!("Added {n} file(s). Pick an operation below."), false);
                        st.scroll_y = 0.0;
                        let _ = SetTimer(hwnd, TIMER_FT_BANNER, 3900, None);
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            diag_log("v2_wnd_proc WM_DESTROY -> cleaning up resources");
            uninstall_record_hook();
            let _ = KillTimer(hwnd, TIMER_MEM);
            let _ = KillTimer(hwnd, TIMER_PREVIEW_ANIM);
            V2_GLOBAL.with(|g| {
                *g.borrow_mut() = None;
            });
            EDIT_FONT.with(|f| {
                let h = f.replace(0);
                if h != 0 {
                    let _ = DeleteObject(HGDIOBJ(h as *mut _));
                }
            });
            EDIT_THEME.with(|cell| {
                let v = cell.get();
                if v.3 != 0 {
                    let _ = DeleteObject(HGDIOBJ(v.3 as *mut _));
                    cell.set((v.0, v.1, v.2, 0));
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn run_deferred_effect(hwnd: HWND, effect: DeferredEffect) {
    match effect {
        DeferredEffect::None => {}
        DeferredEffect::SyncEdits => {
            sync_edits_outside_borrow();
        }
        DeferredEffect::RecordFinished { ctl_hwnd } => {
            uninstall_record_hook();
            let _ = PostMessageW(ctl_hwnd, WM_V2_RECORDING_STATE, WPARAM(0), LPARAM(0));
            sync_edits_outside_borrow();
        }
        DeferredEffect::SaveAndApply { ctl_hwnd, cfg } => {
            diag_log("SaveAndApply validating and persisting config");
            let issues = cfg.validate();
            if !issues.is_empty() {
                let first = &issues[0];
                diag_log(&format!(
                    "SaveAndApply validation warning: {}: {}",
                    first.path, first.message
                ));
                let dark = cfg.effective_dark();
                crate::toast_ui::show_toast(
                    crate::toast_ui::ToastKind::Warning,
                    "Configuration issue",
                    Some(&first.message),
                    dark,
                );
            }
            match config::save_v1(&cfg) {
                Ok(()) => {
                    let dark = cfg.effective_dark();
                    let accent = cfg.effective_accent_rgb();
                    V2_GLOBAL.with(|g| {
                        if let Some(st) = g.borrow_mut().as_mut() {
                            st.saved_cfg = cfg.clone();
                            st.cfg = cfg.clone();
                            apply_dark_titlebar(st.hwnd, dark);
                            st.text.set_font(&cfg.settings.font_family);
                            st.refresh_preview_icons();
                        }
                    });
                    update_edit_theme(dark, accent);
                    PENDING_DRAFT.with(|p| *p.borrow_mut() = Some(cfg));
                    let _ = PostMessageW(ctl_hwnd, WM_V2_APPLIED, WPARAM(0), LPARAM(0));
                }
                Err(err) => {
                    let dark = cfg.effective_dark();
                    crate::toast_ui::show_toast(
                        crate::toast_ui::ToastKind::Error,
                        "Failed to save settings",
                        Some(&err),
                        dark,
                    );
                }
            }
        }
        DeferredEffect::PostCtl {
            ctl_hwnd,
            msg,
            wp,
            draft,
        } => {
            if msg == WM_V2_RECORDING_STATE {
                if wp != 0 {
                    install_record_hook(hwnd);
                } else {
                    uninstall_record_hook();
                }
            }
            if let Some(d) = draft {
                PENDING_DRAFT.with(|p| *p.borrow_mut() = Some(d));
            }
            let _ = PostMessageW(ctl_hwnd, msg, WPARAM(wp), LPARAM(0));
        }
        DeferredEffect::BrowseTarget { hwnd: parent } => {
            diag_log("open_file_dialog BrowseTarget");
            if let Some(p) = open_file_dialog(
                parent,
                "Select Application or Target",
                &[("Executables & Files (*.*)", "*.*")],
            ) {
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        if let Some(s) = st.current_slice_mut() {
                            match &mut s.action {
                                Action::Launch { executable, .. }
                                | Action::Command { executable, .. }
                                | Action::OpenTarget { target: executable } => {
                                    *executable = p;
                                }
                                _ => {
                                    s.action = Action::Launch {
                                        executable: p,
                                        args: Vec::new(),
                                        working_directory: None,
                                    };
                                }
                            }
                        }
                        st.refresh_preview_icons();
                    }
                });
                sync_edits_outside_borrow();
            }
        }
        DeferredEffect::BrowseWorkDir { hwnd: parent } => {
            diag_log("open_file_dialog BrowseWorkDir");
            if let Some(p) = open_file_dialog(
                parent,
                "Select Working Directory Anchor File",
                &[("All Files (*.*)", "*.*")],
            ) {
                let dir = if p.is_dir() {
                    p
                } else {
                    p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
                };
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        if let Some(s) = st.current_slice_mut() {
                            if let Action::Launch {
                                working_directory, ..
                            }
                            | Action::Command {
                                working_directory, ..
                            } = &mut s.action
                            {
                                *working_directory = Some(dir);
                            }
                        }
                    }
                });
                sync_edits_outside_borrow();
            }
        }
        DeferredEffect::BrowseCustomIcon { hwnd: parent } => {
            diag_log("open_file_dialog BrowseCustomIcon");
            if let Some(p) = open_file_dialog(
                parent,
                "Choose Icon Image (PNG or ICO)",
                &[
                    ("Supported Icons (*.png, *.ico)", "*.png;*.ico"),
                    ("All Files (*.*)", "*.*"),
                ],
            ) {
                let ext = std::path::Path::new(&p)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let validation = if !matches!(ext.as_str(), "png" | "ico") {
                    Err(format!(
                        "Unsupported icon format '.{}'. Please select a PNG or ICO image.",
                        ext.to_ascii_uppercase()
                    ))
                } else {
                    match image::open(&p) {
                        Ok(img) => {
                            if img.width() == 0 || img.height() == 0 {
                                Err("Selected icon image has zero dimensions.".into())
                            } else if img.width() > 4096 || img.height() > 4096 {
                                Err(format!(
                                    "Icon image is too large ({}×{}). Max supported size is 4096×4096.",
                                    img.width(),
                                    img.height()
                                ))
                            } else {
                                Ok(())
                            }
                        }
                        Err(e) => Err(format!("Could not decode icon image: {e}")),
                    }
                };
                match validation {
                    Ok(()) => {
                        crate::icons::invalidate_file_icon_cache(&p);
                        V2_GLOBAL.with(|g| {
                            if let Some(st) = g.borrow_mut().as_mut() {
                                if let Some(s) = st.current_slice_mut() {
                                    s.icon = Some(IconRef::File { path: p });
                                    s.icon_mode = IconMode::Custom;
                                }
                                st.refresh_preview_icons();
                                st.icon_picker_backup = None;
                                st.icon_picker_open = false;
                            }
                        });
                        let _ = InvalidateRect(parent, None, false);
                    }
                    Err(err_msg) => {
                        let dark = V2_GLOBAL
                            .with(|g| g.borrow().as_ref().map(|st| st.is_dark()))
                            .unwrap_or(true);
                        crate::toast_ui::post_toast(
                            crate::toast_ui::ToastKind::Error,
                            "Invalid icon file",
                            Some(&err_msg),
                            dark,
                        );
                    }
                }
            }
        }
        DeferredEffect::FtPickFiles { hwnd: wnd, batch } => {
            let picked = crate::file_tools_studio::pick_files_dialog(wnd);
            if !picked.is_empty() {
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        let n = picked.len();
                        if batch {
                            st.ft.batch_files.extend(picked);
                        } else {
                            st.ft.selected_files.extend(picked);
                        }
                        st.ft.refresh_ops();
                        st.ft.set_banner(format!("Added {n} file(s). Pick an operation below."), false);
                    }
                });
                let _ = SetTimer(wnd, TIMER_FT_BANNER, 3900, None);
                let _ = InvalidateRect(wnd, None, false);
            }
        }
        DeferredEffect::FtPickOutputFolder { hwnd: wnd } => {
            if let Some(folder) = crate::file_tools_studio::pick_folder_dialog(wnd) {
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        st.ft.set_banner(format!("Output folder set to {}", folder.display()), false);
                        st.ft.output_dir_override = Some(folder);
                    }
                });
                let _ = SetTimer(wnd, TIMER_FT_BANNER, 3900, None);
                let _ = InvalidateRect(wnd, None, false);
            }
        }
        DeferredEffect::FtStartPoll { hwnd: wnd } => {
            let _ = SetTimer(wnd, TIMER_FT_POLL, 350, None);
            let _ = SetTimer(wnd, TIMER_FT_BANNER, 3900, None);
            let _ = InvalidateRect(wnd, None, false);
        }
        DeferredEffect::FtSetBannerTimer { hwnd: wnd, ms } => {
            let _ = SetTimer(wnd, TIMER_FT_BANNER, ms, None);
            let _ = InvalidateRect(wnd, None, false);
        }
        DeferredEffect::FtOpenUrl(url) => {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide(&url).as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
        DeferredEffect::FtOpenWindowsSecurity => {
            // Try direct Ransomware protection page first; fall back to Windows Security home if unsupported.
            let direct = ShellExecuteW(
                None,
                w!("open"),
                w!("windowsdefender://ransomware"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if direct.0 as isize <= 32 {
                let _ = ShellExecuteW(
                    None,
                    w!("open"),
                    w!("windowsdefender://"),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            }
        }
        DeferredEffect::FtCopyText { hwnd: wnd, text } => {
            if copy_text_to_clipboard(wnd, &text) {
                V2_GLOBAL.with(|g| {
                    if let Some(st) = g.borrow_mut().as_mut() {
                        st.ft.set_banner("Diagnostic details copied to clipboard.", false);
                    }
                });
                let _ = SetTimer(wnd, TIMER_FT_BANNER, 3500, None);
                let _ = InvalidateRect(wnd, None, false);
            }
        }
        DeferredEffect::FtInstallFfmpeg { hwnd: wnd } => {
            let hwnd_raw = wnd.0 as isize;
            std::thread::spawn(move || {
                let res = crate::file_tools::engine::install_ffmpeg_via_winget();
                let boxed = Box::into_raw(Box::new(res));
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut core::ffi::c_void),
                        WM_FFMPEG_INSTALL_DONE,
                        WPARAM(0),
                        LPARAM(boxed as isize),
                    );
                }
            });
            let _ = SetTimer(wnd, TIMER_FT_BANNER, 4200, None);
            let _ = InvalidateRect(wnd, None, false);
        }
        DeferredEffect::FtOpenDir(dir) => {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide(&dir.to_string_lossy()).as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
        DeferredEffect::ApplyThemeTitlebar {
            hwnd: wnd,
            dark,
            accent,
            sync_edits,
        } => {
            apply_dark_titlebar(wnd, dark);
            update_edit_theme(dark, accent);
            if sync_edits {
                sync_edits_outside_borrow();
            }
            let edit_hwnds: Vec<HWND> = V2_GLOBAL.with(|g| {
                g.borrow()
                    .as_ref()
                    .map(|st| st.edits.iter().map(|&(_, h)| h).collect())
                    .unwrap_or_default()
            });
            for eh in edit_hwnds {
                if IsWindow(eh).as_bool() && IsWindowVisible(eh).as_bool() {
                    let _ = InvalidateRect(eh, None, true);
                }
            }
            let _ = InvalidateRect(wnd, None, false);
        }
        DeferredEffect::OpenConfigFolder => {
            let dir = config::config_path()
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default();
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide(&dir.to_string_lossy()).as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
        DeferredEffect::OpenUrl(url) => {
            open_external_url(&url);
        }
    }
    let _ = hwnd;
}

unsafe fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::Foundation::HANDLE;
    const CF_UNICODETEXT: u32 = 13;

    if !OpenClipboard(hwnd).is_ok() {
        return false;
    }
    let _ = EmptyClipboard();
    let utf16 = wide(text);
    let bytes = utf16.len() * 2;
    let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
        let _ = CloseClipboard();
        return false;
    };
    let ptr = GlobalLock(hmem) as *mut u16;
    if ptr.is_null() {
        let _ = CloseClipboard();
        return false;
    }
    std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
    let _ = GlobalUnlock(hmem);
    let ok = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok();
    let _ = CloseClipboard();
    ok
}

fn spawn_ft_job(
    hwnd: HWND,
    files: Vec<PathBuf>,
    out_dir_override: Option<PathBuf>,
    op_id: String,
    source: &'static str,
    jpeg_quality: u8,
    dark: bool,
    notify: bool,
) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let rt = crate::file_tools::runtime();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let title = crate::file_tools::api::operation_display_title(&op_id, &files);
        let res = crate::file_tools::api::execute_operation_with_options(
            &rt,
            &files,
            &op_id,
            source,
            &cancel,
            out_dir_override.as_deref(),
            Some(jpeg_quality),
            move || unsafe {
                let target = HWND(hwnd_raw as *mut _);
                if IsWindow(target).as_bool() {
                    let _ = InvalidateRect(target, None, false);
                }
            },
        );
        if notify {
            match res {
                Ok(outputs) => crate::toast_ui::post_toast(
                    crate::toast_ui::ToastKind::Success,
                    &title,
                    Some(&format!("Saved {} output file(s).", outputs.len())),
                    dark,
                ),
                Err(err) => crate::toast_ui::post_toast(
                    crate::toast_ui::ToastKind::Error,
                    &format!("{title} failed"),
                    Some(&err),
                    dark,
                ),
            }
        }
        unsafe {
            let target = HWND(hwnd_raw as *mut _);
            if IsWindow(target).as_bool() {
                let _ = InvalidateRect(target, None, false);
            }
        }
    });
}

unsafe fn handle_action(st: &mut V2State, id: HitId) -> DeferredEffect {
    match id {
        HitId::Nav(p) => {
            diag_log(&format!("navigate -> {p:?}"));
            st.active_page = p;
            st.scroll_y = 0.0;
            st.confirm = None;
            st.recording_custom_trigger = false;
            st.ft.clear_banner();
            st.icon_picker_open = false;
            st.dropdown = None;
            st.recording = None;
            DeferredEffect::SyncEdits
        }
        HitId::SearchResult(page, extra) => {
            st.active_page = page;
            st.scroll_y = 0.0;
            st.global_search.clear();
            if let Some(idx) = extra {
                match page {
                    Page::WheelEditor => {
                        st.editor_folder_path.clear();
                        if idx < st.current_slices().len() {
                            st.editor_selected_slice = idx;
                        }
                    }
                    Page::Workspaces => {
                        if idx < st.cfg.workspaces.len() {
                            st.ws_selected = idx;
                        }
                    }
                    _ => {}
                }
            }
            DeferredEffect::SyncEdits
        }
        HitId::HeaderPrimaryCta => DeferredEffect::SaveAndApply {
            ctl_hwnd: st.ctl_hwnd,
            cfg: st.cfg.clone(),
        },
        HitId::HeaderRevert => {
            st.cfg = st.saved_cfg.clone();
            st.editor_folder_path.clear();
            st.editor_selected_slice = 0;
            st.ws_selected = st.active_ws_index();
            st.text.set_font(&st.cfg.settings.font_family);
            st.refresh_preview_icons();
            let dark = st.is_dark();
            let accent = st.tokens().accent;
            DeferredEffect::ApplyThemeTitlebar {
                hwnd: st.hwnd,
                dark,
                accent,
                sync_edits: true,
            }
        }
        HitId::SidebarTryWheel | HitId::HomeTryWheel | HitId::OnbTryWheel => {
            DeferredEffect::PostCtl {
                ctl_hwnd: st.ctl_hwnd,
                msg: WM_V2_REQUEST_TRY_WHEEL,
                wp: 0,
                draft: Some(st.cfg.clone()),
            }
        }
        HitId::HomeToggleWheel | HitId::SidebarToggleWheel => DeferredEffect::PostCtl {
            ctl_hwnd: st.ctl_hwnd,
            msg: WM_V2_TOGGLE_ENABLED,
            wp: 0,
            draft: None,
        },
        HitId::HomeOpenEditor => {
            st.active_page = Page::WheelEditor;
            st.scroll_y = 0.0;
            DeferredEffect::SyncEdits
        }
        HitId::HomeOpenWorkspaces => {
            st.active_page = Page::Workspaces;
            st.scroll_y = 0.0;
            DeferredEffect::SyncEdits
        }
        HitId::HomeOpenInput => {
            st.active_page = Page::Input;
            st.scroll_y = 0.0;
            DeferredEffect::SyncEdits
        }
        HitId::HomeOpenAppearance => {
            st.active_page = Page::Appearance;
            st.scroll_y = 0.0;
            DeferredEffect::SyncEdits
        }
        HitId::HomeOpenSettings => {
            st.active_page = Page::Settings;
            st.scroll_y = 0.0;
            DeferredEffect::SyncEdits
        }
        HitId::HomeOpenStudio => {
            st.active_page = Page::FileTools;
            st.ft.tab = state::FileToolsTab::Overview;
            st.ft.refresh_ops();
            st.scroll_y = 0.0;
            DeferredEffect::SyncEdits
        }
        HitId::HomeSelectWorkspace(i) => {
            if let Some(w) = st.cfg.workspaces.get(i) {
                let target_id = w.id.clone();
                st.cfg.active_workspace = target_id;
                st.editor_folder_path.clear();
                st.editor_selected_slice = 0;
                st.ws_selected = i;
                st.refresh_preview_icons();
                let draft = st.cfg.clone();
                return DeferredEffect::PostCtl {
                    ctl_hwnd: st.ctl_hwnd,
                    msg: WM_V2_SELECT_WORKSPACE,
                    wp: i,
                    draft: Some(draft),
                };
            }
            DeferredEffect::None
        }
        HitId::HomeStartTour | HitId::HelpStartTour => {
            st.onboarding_active = true;
            st.onboarding_step = 0;
            DeferredEffect::None
        }
        HitId::OnbPrev => {
            if st.onboarding_step > 0 {
                st.onboarding_step -= 1;
            }
            DeferredEffect::None
        }
        HitId::OnbNext => {
            st.onboarding_step += 1;
            DeferredEffect::None
        }
        HitId::OnbSkip | HitId::OnbFinish => {
            st.onboarding_active = false;
            st.cfg.settings.onboarding_completed = true;
            st.saved_cfg.settings.onboarding_completed = true;
            DeferredEffect::PostCtl {
                ctl_hwnd: st.ctl_hwnd,
                msg: WM_V2_FINISH_ONBOARDING,
                wp: 0,
                draft: None,
            }
        }
        // Wheel Editor
        HitId::EditorAddSlice => {
            let count = st.current_slices().len();
            if count < 12 {
                st.push_undo();
                let id = make_unique_slice_id(st.current_slices(), "slice");
                let s = default_slice_for_action_kind(0, id);
                if let Some(list) = st.current_slices_mut() {
                    list.push(s);
                    st.editor_selected_slice = list.len() - 1;
                }
                st.refresh_preview_icons();
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::EditorAddFolder => {
            let count = st.current_slices().len();
            if count < 12 && st.editor_folder_path.len() < 4 {
                st.push_undo();
                let id = make_unique_slice_id(st.current_slices(), "folder");
                let s = default_slice_for_action_kind(4, id);
                if let Some(list) = st.current_slices_mut() {
                    list.push(s);
                    st.editor_selected_slice = list.len() - 1;
                }
                st.refresh_preview_icons();
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::EditorUndo => {
            if st.undo_slices() {
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::EditorRedo => {
            if st.redo_slices() {
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::EditorSelectSlice(i) => {
            st.editor_selected_slice = i;
            DeferredEffect::SyncEdits
        }
        HitId::EditorDuplicateSlice(i) => {
            let count = st.current_slices().len();
            if count < 12 {
                if let Some(orig) = st.current_slices().get(i).cloned() {
                    st.push_undo();
                    let id = make_unique_slice_id(st.current_slices(), &orig.id);
                    let mut dup = orig;
                    dup.id = id;
                    dup.label = format!("{} (Copy)", dup.label);
                    if let Some(list) = st.current_slices_mut() {
                        let insert_at = (i + 1).min(list.len());
                        list.insert(insert_at, dup);
                        st.editor_selected_slice = insert_at;
                    }
                    st.refresh_preview_icons();
                    return DeferredEffect::SyncEdits;
                }
            }
            DeferredEffect::None
        }
        HitId::EditorDeleteSlice(i) => {
            st.confirm = Some(ConfirmDialog {
                title: "Delete Slice?".into(),
                body: "Are you sure you want to remove this slice?".into(),
                confirm_label: "Delete".into(),
                danger: true,
                action: ConfirmAction::DeleteSlice(i),
            });
            DeferredEffect::None
        }
        HitId::EditorMoveSliceUp(i) => {
            if i > 0 {
                st.push_undo();
                if let Some(list) = st.current_slices_mut() {
                    list.swap(i, i - 1);
                    st.editor_selected_slice = i - 1;
                }
                st.refresh_preview_icons();
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::EditorMoveSliceDown(i) => {
            let len = st.current_slices().len();
            if i + 1 < len {
                st.push_undo();
                if let Some(list) = st.current_slices_mut() {
                    list.swap(i, i + 1);
                    st.editor_selected_slice = i + 1;
                }
                st.refresh_preview_icons();
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::EditorOpenFolder(i) => {
            st.editor_folder_path.push(i);
            st.editor_selected_slice = 0;
            st.undo_stack.clear();
            st.redo_stack.clear();
            st.refresh_preview_icons();
            DeferredEffect::SyncEdits
        }
        HitId::EditorBreadcrumb(depth) => {
            st.editor_folder_path.truncate(depth);
            st.editor_selected_slice = 0;
            st.undo_stack.clear();
            st.redo_stack.clear();
            st.refresh_preview_icons();
            DeferredEffect::SyncEdits
        }
        HitId::EditorTab(tab) => {
            st.editor_tab = tab;
            DeferredEffect::SyncEdits
        }
        HitId::EditorActionKind(kind) => {
            if let Some(s) = st.current_slice_mut() {
                let id = s.id.clone();
                let def = default_slice_for_action_kind(kind, id);
                s.label = def.label;
                s.action = def.action;
                s.icon = def.icon;
            }
            st.refresh_preview_icons();
            DeferredEffect::SyncEdits
        }
        HitId::EditorIconMode(m) => {
            if let Some(s) = st.current_slice_mut() {
                s.icon_mode = m;
                if m == IconMode::Auto {
                    s.icon = None;
                }
            }
            st.refresh_preview_icons();
            DeferredEffect::None
        }
        HitId::EditorOpenIconPicker => {
            st.icon_picker_backup = st.current_slice().map(|s| (s.icon_mode, s.icon.clone()));
            st.icon_picker_open = true;
            DeferredEffect::SyncEdits
        }
        HitId::EditorCloseIconPicker => {
            st.icon_picker_backup = None;
            st.icon_picker_open = false;
            DeferredEffect::SyncEdits
        }
        HitId::EditorCancelIconPicker => {
            if let Some((orig_mode, orig_icon)) = st.icon_picker_backup.take() {
                if let Some(s) = st.current_slice_mut() {
                    s.icon_mode = orig_mode;
                    s.icon = orig_icon;
                }
                st.refresh_preview_icons();
            }
            st.icon_picker_open = false;
            DeferredEffect::SyncEdits
        }
        HitId::EditorResetIcon => {
            if let Some(s) = st.current_slice_mut() {
                s.icon_mode = IconMode::Auto;
                s.icon = None;
            }
            st.refresh_preview_icons();
            DeferredEffect::None
        }
        HitId::EditorIconCategory(c) => {
            st.icon_category = c;
            DeferredEffect::None
        }
        HitId::EditorPickVectorIcon(i) => {
            let names = all_vector_icon_names();
            if let Some(&name) = names.get(i) {
                if let Some(s) = st.current_slice_mut() {
                    s.icon = Some(IconRef::Builtin { name: name.into() });
                    s.icon_mode = IconMode::Vector;
                }
                st.refresh_preview_icons();
            }
            DeferredEffect::None
        }
        HitId::EditorBrowseCustomIcon => DeferredEffect::BrowseCustomIcon { hwnd: st.hwnd },
        HitId::EditorBrowseTarget => DeferredEffect::BrowseTarget { hwnd: st.hwnd },
        HitId::EditorBrowseWorkDir => DeferredEffect::BrowseWorkDir { hwnd: st.hwnd },
        HitId::EditorRecordSliceShortcut => {
            st.recording = Some(RecordTarget::SliceShortcut);
            DeferredEffect::PostCtl {
                ctl_hwnd: st.ctl_hwnd,
                msg: WM_V2_RECORDING_STATE,
                wp: 1,
                draft: None,
            }
        }
        HitId::EditorSwitchWsTarget(wi) => {
            if let Some(ws_id) = st.cfg.workspaces.get(wi).map(|w| w.id.clone()) {
                if let Some(s) = st.current_slice_mut() {
                    s.action = Action::SwitchWorkspace {
                        workspace_id: ws_id,
                    };
                }
                st.refresh_preview_icons();
            }
            DeferredEffect::None
        }
        HitId::EditorPickWsPickerAction => {
            if let Some(s) = st.current_slice_mut() {
                s.action = Action::WorkspacePicker;
                s.icon = Some(IconRef::Builtin {
                    name: "workspace".into(),
                });
            }
            st.refresh_preview_icons();
            DeferredEffect::None
        }
        // Workspaces
        HitId::WsSelect(i) => {
            st.ws_selected = i;
            DeferredEffect::SyncEdits
        }
        HitId::WsActivate(i) => {
            if let Some(w) = st.cfg.workspaces.get(i) {
                let target_id = w.id.clone();
                st.cfg.active_workspace = target_id;
                st.editor_folder_path.clear();
                st.editor_selected_slice = 0;
                st.ws_selected = i;
                st.refresh_preview_icons();
                let draft = st.cfg.clone();
                return DeferredEffect::PostCtl {
                    ctl_hwnd: st.ctl_hwnd,
                    msg: WM_V2_SELECT_WORKSPACE,
                    wp: i,
                    draft: Some(draft),
                };
            }
            DeferredEffect::None
        }
        HitId::WsEditSlices(i) => {
            if let Some(w) = st.cfg.workspaces.get(i) {
                st.cfg.active_workspace = w.id.clone();
                st.editor_folder_path.clear();
                st.editor_selected_slice = 0;
                st.active_page = Page::WheelEditor;
                st.scroll_y = 0.0;
                st.refresh_preview_icons();
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::WsCreate => {
            let n = st.cfg.workspaces.len() + 1;
            st.cfg.workspaces.push(Workspace {
                id: format!("ws_{n}"),
                name: format!("Workspace {n}"),
                icon: Some("workspace".into()),
                slices: Vec::new(),
                hotkey: None,
                theme: None,
                accent: None,
                size: None,
            });
            st.ws_selected = st.cfg.workspaces.len() - 1;
            DeferredEffect::SyncEdits
        }
        HitId::WsDuplicate(i) => {
            if let Some(orig) = st.cfg.workspaces.get(i).cloned() {
                let mut dup = orig;
                dup.id = format!("{}_copy", dup.id);
                dup.name = format!("{} (Copy)", dup.name);
                st.cfg.workspaces.push(dup);
                st.ws_selected = st.cfg.workspaces.len() - 1;
                return DeferredEffect::SyncEdits;
            }
            DeferredEffect::None
        }
        HitId::WsDelete(i) => {
            st.confirm = Some(ConfirmDialog {
                title: "Delete Workspace?".into(),
                body: "Are you sure you want to delete this workspace and its wheel layout?".into(),
                confirm_label: "Delete".into(),
                danger: true,
                action: ConfirmAction::DeleteWorkspace(i),
            });
            DeferredEffect::None
        }
        HitId::WsIcon(ii) => {
            if let Some(w) = st.cfg.workspaces.get_mut(st.ws_selected) {
                w.icon = pages_workspaces::WS_ICONS.get(ii).map(|&s| s.to_string());
            }
            DeferredEffect::None
        }
        HitId::WsAccentPreset(ai) => {
            if let Some((_, hex)) = pages_workspaces::ACCENT_PRESETS.get(ai) {
                if let Some(w) = st.cfg.workspaces.get_mut(st.ws_selected) {
                    w.accent = Some((*hex).to_string());
                }
            }
            DeferredEffect::SyncEdits
        }
        HitId::WsPickCustomColor => {
            let initial = st
                .cfg
                .workspaces
                .get(st.ws_selected)
                .and_then(|w| w.accent.as_deref())
                .and_then(config::parse_hex_rgb)
                .unwrap_or_else(|| st.tokens().accent);
            st.color_picker = Some(color_picker::ColorPickerState::new(
                color_picker::ColorPickerTarget::WorkspaceAccent(st.ws_selected),
                initial,
            ));
            DeferredEffect::SyncEdits
        }
        HitId::WsRecordHotkey => {
            st.recording = Some(RecordTarget::WorkspaceHotkey);
            DeferredEffect::PostCtl {
                ctl_hwnd: st.ctl_hwnd,
                msg: WM_V2_RECORDING_STATE,
                wp: 1,
                draft: None,
            }
        }
        HitId::WsClearHotkey => {
            if let Some(w) = st.cfg.workspaces.get_mut(st.ws_selected) {
                w.hotkey = None;
            }
            DeferredEffect::None
        }
        // Actions & Apps
        HitId::ActionsCategory(ci) => {
            st.actions_category = ci;
            DeferredEffect::None
        }
        HitId::ActionsAddTemplate(ti) => {
            if st.current_slices().len() < 12 {
                if let Some(tpl) = pages_actions::TEMPLATES.get(ti) {
                    st.push_undo();
                    let id = make_unique_slice_id(st.current_slices(), tpl.label);
                    let lbl = tpl.label;
                    let slice = pages_actions::build_template_slice(tpl, id);
                    if let Some(list) = st.current_slices_mut() {
                        list.push(slice);
                    }
                    st.refresh_preview_icons();
                    st.editor_selected_slice = st.current_slices().len().saturating_sub(1);
                    let ws_name = st.active_ws().name.clone();
                    crate::toast_ui::show_toast(
                        crate::toast_ui::ToastKind::Success,
                        &format!("Added \"{lbl}\" to {ws_name}"),
                        Some("Open Wheel Editor to position it or click Save & Apply."),
                        st.is_dark(),
                    );
                    return DeferredEffect::SyncEdits;
                }
            }
            DeferredEffect::None
        }
        HitId::ActionsAddApp(ai) => {
            if st.current_slices().len() < 12 {
                if let Some(app) = st.discovered_apps.get(ai).cloned() {
                    st.push_undo();
                    let id = make_unique_slice_id(st.current_slices(), &app.name);
                    let app_name = app.name.clone();
                    let slice = WheelSlice {
                        id,
                        label: app.name,
                        description: None,
                        icon: Some(IconRef::Builtin { name: "app".into() }),
                        icon_mode: IconMode::Native,
                        action: Action::Launch {
                            executable: app.path,
                            args: Vec::new(),
                            working_directory: None,
                        },
                        children: Vec::new(),
                    };
                    if let Some(list) = st.current_slices_mut() {
                        list.push(slice);
                    }
                    st.refresh_preview_icons();
                    st.editor_selected_slice = st.current_slices().len().saturating_sub(1);
                    let ws_name = st.active_ws().name.clone();
                    crate::toast_ui::show_toast(
                        crate::toast_ui::ToastKind::Success,
                        &format!("Added \"{app_name}\" to {ws_name}"),
                        Some("Open Wheel Editor to position it or click Save & Apply."),
                        st.is_dark(),
                    );
                    return DeferredEffect::SyncEdits;
                }
            }
            DeferredEffect::None
        }
        HitId::ActionsRefreshApps => {
            let hwnd_raw = st.hwnd.0 as isize;
            std::thread::spawn(move || {
                let apps = discover_installed_apps();
                unsafe {
                    let target = HWND(hwnd_raw as *mut _);
                    if IsWindow(target).as_bool() {
                        let raw = Box::into_raw(Box::new(apps));
                        if PostMessageW(target, WM_APPS_DISCOVERED, WPARAM(0), LPARAM(raw as isize))
                            .is_err()
                        {
                            drop(Box::from_raw(raw));
                        }
                    }
                }
            });
            DeferredEffect::None
        }
        // Appearance
        HitId::AppTheme(idx) => {
            st.cfg.settings.theme = match idx {
                0 => "dark".into(),
                1 => "light".into(),
                _ => "system".into(),
            };
            let dark = st.is_dark();
            let accent = st.tokens().accent;
            DeferredEffect::ApplyThemeTitlebar {
                hwnd: st.hwnd,
                dark,
                accent,
                sync_edits: false,
            }
        }
        HitId::AppWheelStyle(si) => {
            if let Some((_, key)) = pages_appearance::WHEEL_STYLES.get(si) {
                st.cfg.settings.theme = (*key).to_string();
                let dark = st.is_dark();
                let accent = st.tokens().accent;
                return DeferredEffect::ApplyThemeTitlebar {
                    hwnd: st.hwnd,
                    dark,
                    accent,
                    sync_edits: false,
                };
            }
            DeferredEffect::None
        }
        HitId::AppAccentPreset(ai) => {
            if let Some((_, hex)) = pages_workspaces::ACCENT_PRESETS.get(ai) {
                st.cfg.settings.accent = (*hex).to_string();
                let dark = st.is_dark();
                let accent = st.tokens().accent;
                return DeferredEffect::ApplyThemeTitlebar {
                    hwnd: st.hwnd,
                    dark,
                    accent,
                    sync_edits: true,
                };
            }
            DeferredEffect::None
        }
        HitId::AppPickCustomColor => {
            let initial = config::parse_hex_rgb(&st.cfg.settings.accent)
                .unwrap_or_else(|| st.tokens().accent);
            st.color_picker = Some(color_picker::ColorPickerState::new(
                color_picker::ColorPickerTarget::GlobalAccent,
                initial,
            ));
            DeferredEffect::SyncEdits
        }
        HitId::AppToggleShowIcons => {
            st.cfg.settings.show_icons = !st.cfg.settings.show_icons;
            st.refresh_preview_icons();
            DeferredEffect::None
        }
        HitId::AppToggleShowLabels => {
            st.cfg.settings.show_labels = !st.cfg.settings.show_labels;
            DeferredEffect::None
        }
        HitId::AppToggleAlwaysLabels => {
            st.cfg.settings.always_show_labels = !st.cfg.settings.always_show_labels;
            DeferredEffect::None
        }
        HitId::AppToggleReducedMotion => {
            st.cfg.settings.reduced_motion = !st.cfg.settings.reduced_motion;
            st.preview_anim_start = None;
            DeferredEffect::None
        }
        HitId::AppAnimStyle(idx) => {
            if let Some(style) = crate::config::WheelAnimStyle::ALL.get(idx) {
                st.cfg.settings.wheel_animation = *style;
                if st.cfg.effective_anim_style() != crate::config::WheelAnimStyle::None
                    && st.cfg.effective_open_ms() > 0
                {
                    st.preview_anim_start = Some(std::time::Instant::now());
                    unsafe {
                        let _ = SetTimer(st.hwnd, TIMER_PREVIEW_ANIM, 16, None);
                    }
                } else {
                    st.preview_anim_start = None;
                }
            }
            DeferredEffect::None
        }
        HitId::AppAnimSpeed(idx) => {
            if let Some(sp) = crate::config::AnimSpeed::ALL.get(idx) {
                st.cfg.settings.anim_speed = *sp;
                if st.cfg.effective_anim_style() != crate::config::WheelAnimStyle::None
                    && st.cfg.effective_open_ms() > 0
                {
                    st.preview_anim_start = Some(std::time::Instant::now());
                    unsafe {
                        let _ = SetTimer(st.hwnd, TIMER_PREVIEW_ANIM, 16, None);
                    }
                }
            }
            DeferredEffect::None
        }
        HitId::AppReplayPreview => {
            if st.cfg.effective_anim_style() != crate::config::WheelAnimStyle::None
                && st.cfg.effective_open_ms() > 0
            {
                st.preview_anim_start = Some(std::time::Instant::now());
                unsafe {
                    let _ = SetTimer(st.hwnd, TIMER_PREVIEW_ANIM, 16, None);
                }
            } else {
                st.preview_anim_start = None;
            }
            DeferredEffect::None
        }
        HitId::AppDropdown(dd) => {
            if st.dropdown == Some(dd) {
                st.dropdown = None;
            } else {
                st.dropdown = Some(dd);
            }
            st.dropdown_hover = None;
            DeferredEffect::None
        }
        HitId::DropdownItem(idx) => {
            if st.dropdown == Some(DropdownId::FontFamily) {
                if let Some((_, file)) = pages_appearance::FONT_FAMILIES.get(idx) {
                    st.cfg.settings.font_family = (*file).to_string();
                    st.text.set_font(file);
                }
            }
            st.dropdown = None;
            st.dropdown_hover = None;
            DeferredEffect::None
        }
        // Input
        HitId::InputTrigger(t) => {
            st.cfg.trigger = t;
            st.recording_custom_trigger = false;
            st.trigger_test_msg = None;
            DeferredEffect::None
        }
        HitId::InputRecordCustomTrigger => {
            st.recording_custom_trigger = !st.recording_custom_trigger;
            st.trigger_test_msg = None;
            DeferredEffect::None
        }
        HitId::InputRestoreDefaultTrigger => {
            st.cfg.trigger = Trigger::Middle;
            st.cfg.settings.hold_ms = 180;
            st.cfg.settings.flick_px = 26.0;
            st.trigger_test_msg =
                Some("Restored default Middle Mouse trigger (180 ms hold, 26 px flick).".into());
            DeferredEffect::None
        }
        HitId::InputSelectionMode(idx) => {
            st.cfg.settings.selection_mode = if idx == 0 {
                crate::config::SelectionMode::Direction
            } else {
                crate::config::SelectionMode::Pointer
            };
            DeferredEffect::None
        }
        HitId::InputFullscreenPolicy(idx) => {
            st.cfg.settings.fullscreen_policy = match idx {
                0 => crate::config::FullscreenPolicy::Allow,
                1 => crate::config::FullscreenPolicy::SuppressFullscreen,
                _ => crate::config::FullscreenPolicy::SuppressGames,
            };
            DeferredEffect::None
        }
        HitId::InputRecordWheelHotkey => {
            st.recording = Some(RecordTarget::WheelHotkey);
            DeferredEffect::PostCtl {
                ctl_hwnd: st.ctl_hwnd,
                msg: WM_V2_RECORDING_STATE,
                wp: 1,
                draft: None,
            }
        }
        HitId::InputClearWheelHotkey => {
            st.cfg.settings.wheel_hotkey = None;
            DeferredEffect::None
        }
        HitId::InputCenterAction(idx) => {
            st.cfg.settings.center_action = match idx {
                0 => CenterAction::Cancel,
                1 => CenterAction::WorkspacePicker,
                2 => CenterAction::None,
                3 => CenterAction::Shortcut {
                    chord: "esc".into(),
                },
                _ => CenterAction::Url {
                    url: "https://example.com".into(),
                },
            };
            DeferredEffect::SyncEdits
        }
        HitId::InputRecordCenterShortcut => {
            st.recording = Some(RecordTarget::CenterShortcut);
            DeferredEffect::PostCtl {
                ctl_hwnd: st.ctl_hwnd,
                msg: WM_V2_RECORDING_STATE,
                wp: 1,
                draft: None,
            }
        }
        HitId::InputWorkspaceSwitchMode(idx) => {
            st.cfg.settings.workspace_switch_mode = if idx == 0 {
                crate::config::WorkspaceSwitchMode::Hotkeys
            } else {
                crate::config::WorkspaceSwitchMode::Picker
            };
            DeferredEffect::None
        }
        HitId::InputToggleAllowInjected => {
            st.cfg.settings.allow_injected = !st.cfg.settings.allow_injected;
            DeferredEffect::None
        }
        // Settings
        HitId::SettingsToggleAutostart => DeferredEffect::PostCtl {
            ctl_hwnd: st.ctl_hwnd,
            msg: WM_V2_TOGGLE_AUTOSTART,
            wp: 0,
            draft: None,
        },
        HitId::SettingsToggleShowOnLaunch => DeferredEffect::PostCtl {
            ctl_hwnd: st.ctl_hwnd,
            msg: WM_V2_TOGGLE_SHOW_ON_LAUNCH,
            wp: 0,
            draft: None,
        },
        HitId::SettingsToggleAdvanced => {
            st.show_advanced_settings = !st.show_advanced_settings;
            DeferredEffect::None
        }
        HitId::SettingsOpenConfigFolder => DeferredEffect::OpenConfigFolder,
        HitId::SettingsReloadConfig => DeferredEffect::PostCtl {
            ctl_hwnd: st.ctl_hwnd,
            msg: WM_V2_RELOAD,
            wp: 0,
            draft: None,
        },
        HitId::SettingsQuit => DeferredEffect::PostCtl {
            ctl_hwnd: st.ctl_hwnd,
            msg: WM_V2_QUIT,
            wp: 0,
            draft: None,
        },
        HitId::SettingsResetSection => {
            st.confirm = Some(ConfirmDialog {
                title: "Reset Section?".into(),
                body: "Reset preferences in this section back to standard defaults?".into(),
                confirm_label: "Reset".into(),
                danger: false,
                action: ConfirmAction::ResetSection(st.active_page),
            });
            DeferredEffect::None
        }
        HitId::SettingsRestoreAll => {
            st.confirm = Some(ConfirmDialog {
                title: "Restore All Defaults?".into(),
                body: "This will reset all settings and workspaces back to fresh factory state."
                    .into(),
                confirm_label: "Restore All".into(),
                danger: true,
                action: ConfirmAction::RestoreAllDefaults,
            });
            DeferredEffect::None
        }
        // Help
        HitId::HelpTopic(ti) => {
            st.help_topic = ti;
            DeferredEffect::None
        }
        HitId::HelpOpenGitHub => {
            DeferredEffect::OpenUrl("https://github.com/siddiqui-furqan/Orvyn".into())
        }
        // Unified File Tools actions
        HitId::FtTab(tab) => {
            st.ft.tab = tab;
            st.scroll_y = 0.0;
            if matches!(tab, state::FileToolsTab::Overview | state::FileToolsTab::Batch) {
                st.ft.refresh_ops();
            }
            DeferredEffect::None
        }
        HitId::FtAddFiles => DeferredEffect::FtPickFiles { hwnd: st.hwnd, batch: false },
        HitId::FtBatchAddFiles => DeferredEffect::FtPickFiles { hwnd: st.hwnd, batch: true },
        HitId::FtClearFiles => {
            st.ft.selected_files.clear();
            st.ft.refresh_ops();
            st.ft.clear_banner();
            DeferredEffect::None
        }
        HitId::FtBatchClearFiles => {
            st.ft.batch_files.clear();
            st.ft.refresh_ops();
            st.ft.clear_banner();
            DeferredEffect::None
        }
        HitId::FtBannerDismiss => {
            st.ft.clear_banner();
            DeferredEffect::None
        }
        HitId::FtRemoveFile(idx) => {
            if idx < st.ft.selected_files.len() {
                st.ft.selected_files.remove(idx);
                st.ft.refresh_ops();
            }
            DeferredEffect::None
        }
        HitId::FtBatchRemoveFile(idx) => {
            if idx < st.ft.batch_files.len() {
                st.ft.batch_files.remove(idx);
                st.ft.refresh_ops();
            }
            DeferredEffect::None
        }
        HitId::FtRunConvert(idx) => {
            if let Some(op) = st.ft.cached_convert_ops.get(idx).cloned() {
                let files = st.ft.selected_files.clone();
                let out_dir = st.ft.output_dir_override.clone();
                let dark = st.is_dark();
                let q = st.ft.jpeg_quality;
                let notify = st.ft.notify_on_complete;
                match crate::file_tools::api::validate_operation(&files, &op.id) {
                    Ok(()) => {
                        let title = crate::file_tools::api::operation_display_title(&op.id, &files);
                        spawn_ft_job(st.hwnd, files, out_dir, op.id, "ft", q, dark, notify);
                        st.ft.set_banner(format!("Started: {title}"), false);
                        st.ft.tab = state::FileToolsTab::Activity;
                        st.scroll_y = 0.0;
                        return DeferredEffect::FtStartPoll { hwnd: st.hwnd };
                    }
                    Err(e) => {
                        st.ft.set_banner(e, true);
                        return DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 4900 };
                    }
                }
            }
            DeferredEffect::None
        }
        HitId::FtRunEdit(idx) => {
            if let Some(op) = st.ft.cached_edit_ops.get(idx).cloned() {
                let files = st.ft.selected_files.clone();
                let out_dir = st.ft.output_dir_override.clone();
                let dark = st.is_dark();
                let q = st.ft.jpeg_quality;
                let notify = st.ft.notify_on_complete;
                match crate::file_tools::api::validate_operation(&files, &op.id) {
                    Ok(()) => {
                        let title = crate::file_tools::api::operation_display_title(&op.id, &files);
                        spawn_ft_job(st.hwnd, files, out_dir, op.id, "ft-edit", q, dark, notify);
                        st.ft.set_banner(format!("Started: {title}"), false);
                        st.ft.tab = state::FileToolsTab::Activity;
                        st.scroll_y = 0.0;
                        return DeferredEffect::FtStartPoll { hwnd: st.hwnd };
                    }
                    Err(e) => {
                        st.ft.set_banner(e, true);
                        return DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 4900 };
                    }
                }
            }
            DeferredEffect::None
        }
        HitId::FtBatchRunConvert(idx) => {
            if let Some(op) = st.ft.cached_batch_ops.get(idx).cloned() {
                let files = st.ft.batch_files.clone();
                let out_dir = st.ft.output_dir_override.clone();
                let dark = st.is_dark();
                let q = st.ft.jpeg_quality;
                let notify = st.ft.notify_on_complete;
                match crate::file_tools::api::validate_operation(&files, &op.id) {
                    Ok(()) => {
                        let title = crate::file_tools::api::operation_display_title(&op.id, &files);
                        spawn_ft_job(st.hwnd, files, out_dir, op.id, "ft-batch", q, dark, notify);
                        st.ft.set_banner(format!("Started batch: {title}"), false);
                        st.ft.tab = state::FileToolsTab::Activity;
                        st.scroll_y = 0.0;
                        return DeferredEffect::FtStartPoll { hwnd: st.hwnd };
                    }
                    Err(e) => {
                        st.ft.set_banner(e, true);
                        return DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 4900 };
                    }
                }
            }
            DeferredEffect::None
        }
        HitId::FtActivityFilter(f) => {
            st.ft.activity_filter = f;
            DeferredEffect::None
        }
        HitId::FtJobToggleExpand(idx) => {
            let job_id = crate::file_tools::runtime()
                .lock()
                .ok()
                .and_then(|rt| rt.queue.jobs.get(idx).map(|j| j.id.clone()));
            if let Some(id) = job_id {
                if st.ft.expanded_job_id.as_deref() == Some(id.as_str()) {
                    st.ft.expanded_job_id = None;
                } else {
                    st.ft.expanded_job_id = Some(id);
                }
            }
            DeferredEffect::None
        }
        HitId::FtJobCancel(idx) => {
            let job_id = crate::file_tools::runtime()
                .lock()
                .ok()
                .and_then(|rt| rt.queue.jobs.get(idx).map(|j| j.id.clone()));
            if let Some(id) = job_id {
                let _ = crate::file_tools::api::cancel_job_token(&id);
                st.ft.set_banner("Cancellation requested...", false);
                return DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 3900 };
            }
            DeferredEffect::None
        }
        HitId::FtJobRetry(idx) => {
            let retry_info = crate::file_tools::runtime()
                .lock()
                .ok()
                .and_then(|rt| {
                    rt.queue.jobs.get(idx).map(|j| {
                        (
                            j.inputs.iter().map(PathBuf::from).collect::<Vec<_>>(),
                            PathBuf::from(&j.output_dir),
                            j.target_format.clone(),
                        )
                    })
                });
            if let Some((files, out_dir, target)) = retry_info {
                let dark = st.is_dark();
                let q = st.ft.jpeg_quality;
                let notify = st.ft.notify_on_complete;
                spawn_ft_job(st.hwnd, files, Some(out_dir), target, "ft-retry", q, dark, notify);
                st.ft.set_banner("Retrying job...", false);
                return DeferredEffect::FtStartPoll { hwnd: st.hwnd };
            }
            DeferredEffect::None
        }
        HitId::FtJobOpenFolder(idx) => {
            let dir = crate::file_tools::runtime()
                .lock()
                .ok()
                .and_then(|rt| rt.queue.jobs.get(idx).map(|j| PathBuf::from(&j.output_dir)));
            if let Some(d) = dir {
                return DeferredEffect::FtOpenDir(d);
            }
            DeferredEffect::None
        }
        HitId::FtJobCopyDetails(idx) => {
            let text = crate::file_tools::runtime().lock().ok().and_then(|rt| {
                rt.queue.jobs.get(idx).map(|j| {
                    let status = match &j.state {
                        crate::file_tools::queue::JobState::Failed { message } => format!("Failed\n{message}"),
                        other => other.label().to_string(),
                    };
                    format!(
                        "Job ID: {}\nOperation: {}\nStatus: {}\nEngine: {}\nSource: {}\nDestination: {}\nTarget: {}",
                        j.id,
                        j.title(),
                        status,
                        j.engine_id,
                        j.inputs.join(", "),
                        j.output_dir,
                        j.target_format
                    )
                })
            });
            if let Some(t) = text {
                return DeferredEffect::FtCopyText { hwnd: st.hwnd, text: t };
            }
            DeferredEffect::None
        }
        HitId::FtOpenWindowsSecurity => DeferredEffect::FtOpenWindowsSecurity,
        HitId::FtInstallFfmpeg => {
            if !st.ft.ffmpeg_installing {
                st.ft.ffmpeg_installing = true;
                st.ft.ffmpeg_status_msg = Some(("Installing FFmpeg via winget (Gyan.FFmpeg)... This may take a minute.".into(), false));
                st.ft.set_banner("Installing FFmpeg via Windows Package Manager...", false);
                return DeferredEffect::FtInstallFfmpeg { hwnd: st.hwnd };
            }
            DeferredEffect::None
        }
        HitId::FtFfmpegDownloadPage => {
            DeferredEffect::FtOpenUrl(crate::file_tools::engine::FFMPEG_DOWNLOAD_URL.to_string())
        }
        HitId::FtRefreshEngines => {
            if let Ok(mut rt) = crate::file_tools::runtime().lock() {
                rt.registry = crate::file_tools::engine::CapabilityRegistry::discover(
                    &crate::file_tools::engines_dir(),
                    &crate::file_tools::engines_config_path(),
                );
            }
            st.ft.winget_available = Some(crate::file_tools::engine::is_winget_available());
            st.ft.set_banner("Engine status refreshed.", false);
            DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 3500 }
        }
        HitId::FtClearFinishedJobs => {
            if let Ok(mut rt) = crate::file_tools::runtime().lock() {
                rt.queue.clear_completed();
                rt.queue.clear_failed();
            }
            st.ft.expanded_job_id = None;
            DeferredEffect::None
        }
        HitId::FtEngineToggle(idx) => {
            if let Ok(mut rt) = crate::file_tools::runtime().lock() {
                if let Some(e) = rt.registry.engines.get_mut(idx) {
                    e.enabled = !e.enabled;
                }
            }
            DeferredEffect::None
        }
        HitId::FtPickOutputDir => DeferredEffect::FtPickOutputFolder { hwnd: st.hwnd },
        HitId::FtResetOutputDir => {
            st.ft.output_dir_override = None;
            st.ft.set_banner("Output folder reset to source directory.", false);
            DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 3800 }
        }
        HitId::FtQualityStep(delta) => {
            let next = (st.ft.jpeg_quality as i16 + delta as i16 * 5).clamp(40, 100) as u8;
            st.ft.jpeg_quality = next;
            DeferredEffect::None
        }
        HitId::FtToggleNotify => {
            st.ft.notify_on_complete = !st.ft.notify_on_complete;
            DeferredEffect::None
        }
        HitId::FtResetPrefs => {
            st.ft.output_dir_override = None;
            st.ft.jpeg_quality = 88;
            st.ft.notify_on_complete = true;
            st.ft.set_banner("File Tools preferences reset to defaults.", false);
            DeferredEffect::FtSetBannerTimer { hwnd: st.hwnd, ms: 3800 }
        }
        // Custom HSV Color Picker Modal
        HitId::ColorPickerSv | HitId::ColorPickerHue => DeferredEffect::None,
        HitId::ColorPickerPreset(ai) => {
            if let Some((_, hex)) = pages_workspaces::ACCENT_PRESETS.get(ai) {
                if let Some(rgb) = config::parse_hex_rgb(hex) {
                    if let Some(ref mut cp) = st.color_picker {
                        cp.set_rgb(rgb);
                    }
                }
            }
            DeferredEffect::None
        }
        HitId::ColorPickerCancel => {
            st.color_picker = None;
            DeferredEffect::SyncEdits
        }
        HitId::ColorPickerApply => {
            if let Some(cp) = st.color_picker.take() {
                let hex = cp.current_hex();
                match cp.target {
                    color_picker::ColorPickerTarget::GlobalAccent => {
                        st.cfg.settings.accent = hex;
                        let dark = st.is_dark();
                        let accent = st.tokens().accent;
                        return DeferredEffect::ApplyThemeTitlebar {
                            hwnd: st.hwnd,
                            dark,
                            accent,
                            sync_edits: true,
                        };
                    }
                    color_picker::ColorPickerTarget::WorkspaceAccent(ws_idx) => {
                        if let Some(w) = st.cfg.workspaces.get_mut(ws_idx) {
                            w.accent = Some(hex);
                        }
                        return DeferredEffect::SyncEdits;
                    }
                }
            }
            DeferredEffect::SyncEdits
        }
        // Confirmation Dialog
        HitId::ConfirmCancel => {
            st.confirm = None;
            DeferredEffect::None
        }
        HitId::ConfirmAccept => {
            if let Some(dlg) = st.confirm.take() {
                match dlg.action {
                    ConfirmAction::DeleteSlice(i) => {
                        st.push_undo();
                        if let Some(list) = st.current_slices_mut() {
                            if i < list.len() {
                                list.remove(i);
                            }
                        }
                        st.editor_selected_slice = st
                            .editor_selected_slice
                            .min(st.current_slices().len().saturating_sub(1));
                        st.refresh_preview_icons();
                        return DeferredEffect::SyncEdits;
                    }
                    ConfirmAction::DeleteWorkspace(i) => {
                        if st.cfg.workspaces.len() > 1 && i < st.cfg.workspaces.len() {
                            st.cfg.workspaces.remove(i);
                            st.ws_selected = st
                                .ws_selected
                                .min(st.cfg.workspaces.len().saturating_sub(1));
                            st.cfg.active_workspace = st.cfg.workspaces[st.ws_selected].id.clone();
                            st.refresh_preview_icons();
                            return DeferredEffect::SyncEdits;
                        }
                    }
                    ConfirmAction::ResetSection(p) => {
                        let def = config::SettingsV1::default();
                        match p {
                            Page::Appearance => {
                                st.cfg.settings.theme = def.theme;
                                st.cfg.settings.accent = def.accent;
                                st.cfg.settings.size = def.size;
                                st.cfg.settings.opacity = def.opacity;
                                st.cfg.settings.blur_radius = def.blur_radius;
                                st.cfg.settings.inner_ratio = def.inner_ratio;
                                st.cfg.settings.icon_size = def.icon_size;
                                st.cfg.settings.tile_spacing = def.tile_spacing;
                                st.cfg.settings.show_icons = def.show_icons;
                                st.cfg.settings.show_labels = def.show_labels;
                                st.cfg.settings.always_show_labels = def.always_show_labels;
                                st.cfg.settings.reduced_motion = def.reduced_motion;
                                st.cfg.settings.font_family = def.font_family;
                                st.cfg.settings.anim_open_ms = def.anim_open_ms;
                                st.cfg.settings.anim_close_ms = def.anim_close_ms;
                            }
                            Page::Input => {
                                st.cfg.trigger = Trigger::Middle;
                                st.cfg.settings.hold_ms = def.hold_ms;
                                st.cfg.settings.flick_px = def.flick_px;
                                st.cfg.settings.selection_mode = def.selection_mode;
                                st.cfg.settings.fullscreen_policy = def.fullscreen_policy;
                                st.cfg.settings.wheel_hotkey = def.wheel_hotkey;
                                st.cfg.settings.center_action = def.center_action;
                            }
                            Page::Settings => {
                                st.cfg.settings.show_dashboard_on_launch =
                                    def.show_dashboard_on_launch;
                                st.cfg.settings.allow_injected = def.allow_injected;
                            }
                            _ => {}
                        }
                        let dark = st.is_dark();
                        let accent = st.tokens().accent;
                        return DeferredEffect::ApplyThemeTitlebar {
                            hwnd: st.hwnd,
                            dark,
                            accent,
                            sync_edits: true,
                        };
                    }
                    ConfirmAction::RestoreAllDefaults => {
                        st.cfg = ConfigV1::with_presets();
                        st.editor_folder_path.clear();
                        st.editor_selected_slice = 0;
                        st.ws_selected = 0;
                        st.refresh_preview_icons();
                        let dark = st.is_dark();
                        let accent = st.tokens().accent;
                        return DeferredEffect::ApplyThemeTitlebar {
                            hwnd: st.hwnd,
                            dark,
                            accent,
                            sync_edits: true,
                        };
                    }
                }
            }
            DeferredEffect::None
        }
        _ => DeferredEffect::None,
    }
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let orig = ORIG_EDIT_PROC.load(Ordering::Relaxed);
    if msg == WM_KEYDOWN && wparam.0 as u32 == VK_RETURN.0 as u32 {
        if let Ok(parent) = GetParent(hwnd) {
            let _ = SetFocus(parent);
        }
        return LRESULT(0);
    }
    CallWindowProcW(Some(std::mem::transmute(orig)), hwnd, msg, wparam, lparam)
}

fn apply_recorded_chord(st: &mut V2State, rec: RecordTarget, chord: String) {
    match rec {
        RecordTarget::SliceShortcut => {
            if let Some(s) = st.current_slice_mut() {
                s.action = Action::Shortcut { chord };
            }
        }
        RecordTarget::WheelHotkey => {
            st.cfg.settings.wheel_hotkey = Some(chord);
        }
        RecordTarget::WorkspaceHotkey => {
            if let Some(w) = st.cfg.workspaces.get_mut(st.ws_selected) {
                w.hotkey = Some(chord);
            }
        }
        RecordTarget::CenterShortcut => {
            st.cfg.settings.center_action = CenterAction::Shortcut { chord };
        }
    }
}

fn normalize_vk_with_mods(vk: u32, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<String> {
    if [
        VK_CONTROL.0,
        VK_MENU.0,
        VK_SHIFT.0,
        VK_LWIN.0,
        VK_RWIN.0,
        0xA0,
        0xA1,
        0xA2,
        0xA3,
        0xA4,
        0xA5,
    ]
    .contains(&(vk as u16))
    {
        return None;
    }

    let key_str: String = match vk {
        0x1B => "esc".into(),
        0x30..=0x39 => ((vk as u8 as char).to_ascii_lowercase()).to_string(),
        0x41..=0x5A => ((vk as u8 as char).to_ascii_lowercase()).to_string(),
        0x70..=0x7B => format!("f{}", vk - 0x70 + 1),
        0x20 => "space".into(),
        0x0D => "enter".into(),
        0x08 => "backspace".into(),
        0x09 => "tab".into(),
        0x2E => "delete".into(),
        0x2D => "insert".into(),
        0x24 => "home".into(),
        0x23 => "end".into(),
        0x21 => "pageup".into(),
        0x22 => "pagedown".into(),
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => return None,
    };

    let mut parts = Vec::new();
    if ctrl {
        parts.push("ctrl");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    if win {
        parts.push("win");
    }
    parts.push(&key_str);
    Some(parts.join("+"))
}

/// Called by the host message loop on `WM_SETTINGCHANGE` so System theme and
/// Windows animation-effects changes take effect immediately without restart.
pub fn on_system_setting_change() {
    let info = V2_GLOBAL.with(|g| {
        g.borrow().as_ref().map(|st| (st.hwnd, st.is_dark(), st.tokens().accent))
    });
    if let Some((hwnd, dark, accent)) = info {
        unsafe {
            apply_dark_titlebar(hwnd, dark);
            update_edit_theme(dark, accent);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::SliceIcon;
    use state::{slice_list_at, slice_list_mut_at};

    #[test]
    fn v2_slider_round_trip_clamps_and_preserves_bounds() {
        let mut cfg = ConfigV1::default();
        for kind in [
            state::SliderKind::WheelSize,
            state::SliderKind::Opacity,
            state::SliderKind::BlurRadius,
            state::SliderKind::InnerRatio,
            state::SliderKind::IconSize,
            state::SliderKind::TileSpacing,
            state::SliderKind::FontSize,
            state::SliderKind::AnimOpen,
            state::SliderKind::AnimClose,
            state::SliderKind::HoldMs,
            state::SliderKind::FlickPx,
        ] {
            pages_appearance::apply_slider_fraction(&mut cfg, kind, 0.0);
            assert!((pages_appearance::slider_fraction(&cfg, kind) - 0.0).abs() < 0.02);
            pages_appearance::apply_slider_fraction(&mut cfg, kind, 1.0);
            assert!((pages_appearance::slider_fraction(&cfg, kind) - 1.0).abs() < 0.02);
            pages_appearance::apply_slider_fraction(&mut cfg, kind, 0.5);
            assert!((pages_appearance::slider_fraction(&cfg, kind) - 0.5).abs() < 0.06);
        }
    }

    #[test]
    fn v2_preview_draws_tiles_and_hit_tests_center_and_slices() {
        let cfg = ConfigV1::with_presets();
        let ws = cfg.active_workspace_ref();
        assert!(!ws.slices.is_empty());
        let icons: Vec<SliceIcon> = ws
            .slices
            .iter()
            .map(|_| SliceIcon::Vector("bolt".into()))
            .collect();
        let mut pm = Pixmap::new(420, 420).unwrap();
        let mut text = TextEngine::new();
        let tok = ThemeTokens::for_theme(true, [59, 130, 246]);
        let rect = FRect::new(10.0, 10.0, 400.0, 400.0);
        preview::draw_wheel_preview(
            &mut pm,
            rect,
            &cfg,
            &ws.slices,
            &icons,
            Some(0),
            Some(0),
            false,
            false,
            Some(&ws.name),
            None,
            1.0,
            &tok,
            &mut text,
        );
        // Center hub hit (stage is 400x370, center at 210, 195)
        let (sl, ctr) =
            preview::hit_test_wheel_preview(rect, 210.0, 195.0, &cfg, ws.slices.len(), 1.0);
        assert_eq!(sl, None);
        assert!(ctr);
        // Top tile (index 0) is straight up from center
        let (sl_top, ctr_top) =
            preview::hit_test_wheel_preview(rect, 210.0, 72.0, &cfg, ws.slices.len(), 1.0);
        assert_eq!(sl_top, Some(0));
        assert!(!ctr_top);
    }

    #[test]
    fn v2_nested_slice_paths_and_unique_ids_work() {
        let mut cfg = ConfigV1::with_presets();
        let root_len = cfg.workspaces[0].slices.len();
        assert!(root_len > 0);
        let id = make_unique_slice_id(&cfg.workspaces[0].slices, "slice");
        assert!(!cfg.workspaces[0].slices.iter().any(|s| s.id == id));

        let mut folder = default_slice_for_action_kind(4, "fld".into());
        folder
            .children
            .push(default_slice_for_action_kind(0, "child_1".into()));
        cfg.workspaces[0].slices.push(folder);
        let fld_idx = cfg.workspaces[0].slices.len() - 1;
        assert_eq!(
            slice_list_at(&cfg.workspaces[0].slices, &[fld_idx]).len(),
            1
        );
        let child_list = slice_list_mut_at(&mut cfg.workspaces[0].slices, &[fld_idx]).unwrap();
        child_list.push(default_slice_for_action_kind(1, "child_2".into()));
        assert_eq!(
            slice_list_at(&cfg.workspaces[0].slices, &[fld_idx]).len(),
            2
        );
    }

    #[test]
    fn v2_ui_chrome_vector_icons_all_render_pixels() {
        for id in [
            "check",
            "close",
            "plus",
            "trash",
            "up",
            "down",
            "arrow_right",
            "arrow_left",
            "moon",
            "sun",
            "save",
            "refresh",
            "info",
            "sliders",
            "grip",
            "play",
            "volume",
            "mute",
        ] {
            let mut pm = Pixmap::new(32, 32).unwrap();
            vector_icons::draw_vector_icon(&mut pm, id, 16.0, 16.0, 20.0, [255, 255, 255], 1.0);
            assert!(
                pm.data().chunks_exact(4).any(|px| px[3] > 0),
                "UI icon '{id}' drew zero pixels"
            );
        }
    }
}
