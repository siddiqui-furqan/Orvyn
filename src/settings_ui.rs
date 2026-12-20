use crate::actions::wide;
use crate::config::{
    self, config_path, load_v1, parse_hex_rgb, save_v1, Action, CenterAction, ConfigV1,
    FullscreenPolicy, IconMode, IconRef, SelectionMode, StorageKind, Trigger, WheelSlice,
    WorkspaceSwitchMode, APP_VERSION, THEME_PRESETS,
};
use crate::discovery::{discover_installed_apps, DiscoveredApp};
use crate::hotkeys::plan_hotkeys;
use crate::icons::{self, SliceIcon};
use crate::mouse_hook::{self, MouseHook};
use crate::render::{
    self, readable_foreground, round_rect_path, solid, Scene, TextEngine, WheelTile,
};
use crate::selection::{compute_radial_layout, hit_test_tiles, HitResult};
use crate::ui_theme::{
    apply_dark_titlebar, current_process_memory, draw_button, draw_button_ex, draw_card,
    draw_color_swatch, draw_info_badge, draw_input_box, draw_nav_item, draw_scrollbar,
    draw_segmented, draw_slider, draw_toggle, middle_truncate, open_external_url, open_file_dialog,
    present_pixmap_to_hdc, set_edit_cue, with_comctl6_actctx, FRect, ProcessMemoryInfo, UiPalette,
};
use crate::vector_icons;
use std::cell::RefCell;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, InvalidateRect,
    MapWindowPoints, RedrawWindow, SetBkColor, SetTextColor, HBRUSH, HDC, HFONT, PAINTSTRUCT,
    RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent,
    TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_LWIN, VK_MENU,
    VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_SETTINGS_APPLIED: u32 = WM_APP + 22;
pub const WM_SETTINGS_REQUEST_TRY_WHEEL: u32 = WM_APP + 23;
pub const WM_SETTINGS_REQUEST_ONBOARDING: u32 = WM_APP + 24;
const WM_APPS_DISCOVERED: u32 = WM_APP + 25;
pub const WM_SETTINGS_RECORDING_STATE: u32 = WM_APP + 26;
static ORIG_EDIT_PROC: AtomicIsize = AtomicIsize::new(0);
const TIMER_MEM: usize = 2;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const GITHUB_URL: &str = "https://github.com/siddiqui-furqan";

const CLS_SETTINGS: PCWSTR = w!("OrvynSettingsV2Wnd");
const EN_CHANGE_CODE: u32 = 0x0300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Home,
    Workspaces,
    Slices,
    Appearance,
    Input,
    Actions,
    System,
    About,
}

impl Section {
    const ALL: &'static [Section] = &[
        Section::Home,
        Section::Workspaces,
        Section::Slices,
        Section::Appearance,
        Section::Input,
        Section::Actions,
        Section::System,
        Section::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Workspaces => "Workspaces",
            Section::Slices => "Wheel & Slices",
            Section::Appearance => "Appearance",
            Section::Input => "Input & Shortcuts",
            Section::Actions => "Actions & Apps",
            Section::System => "System & Startup",
            Section::About => "About Orvyn",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Section::Home => "Overview, active workspace, and quick controls.",
            Section::Workspaces => "Create, customize, and switch contexts.",
            Section::Slices => "Arrange tiles, nested folders, icons, and actions.",
            Section::Appearance => "Themes, accent colors, tile geometry, and live preview.",
            Section::Input => "Mouse trigger, gesture thresholds, and global shortcuts.",
            Section::Actions => "Browse installed Windows apps and quick action templates.",
            Section::System => "Startup behavior, storage mode, and configuration files.",
            Section::About => "Orvyn version, diagnostics, and shortcuts reference.",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Home => "home",
            Section::Workspaces => "workspace",
            Section::Slices => "app",
            Section::Appearance => "star",
            Section::Input => "bolt",
            Section::Actions => "search",
            Section::System => "settings",
            Section::About => "orvyn",
        }
    }

    fn keywords(self) -> &'static str {
        match self {
            Section::Home => "home overview status preview",
            Section::Workspaces => "workspace profile context color icon hotkey rename duplicate",
            Section::Slices => "slice tile folder nested submenu label icon action center",
            Section::Appearance => "theme dark light accent color opacity blur size spacing font animation reduced motion preview",
            Section::Input => "trigger mouse xbutton middle hold flick direction pointer hotkey shortcut injected diagnostics",
            Section::Actions => "apps installed start menu discovery template launch url shortcut",
            Section::System => "startup autostart portable installed config folder dashboard onboarding",
            Section::About => "about version branding diagnostics help shortcuts",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum EditId {
    Search = 1001,
    WsName = 1002,
    WsHotkey = 1003,
    WsAccent = 1004,
    SliceLabel = 1005,
    SliceDesc = 1006,
    SliceTarget = 1007,
    SliceArgs = 1008,
    SliceWorkDir = 1009,
    WheelHotkey = 1010,
    AccentHex = 1011,
    AppSearch = 1012,
    IconSearch = 1013,
    CenterTarget = 1014,
}

impl EditId {
    const ALL: &'static [EditId] = &[
        EditId::Search,
        EditId::WsName,
        EditId::WsHotkey,
        EditId::WsAccent,
        EditId::SliceLabel,
        EditId::SliceDesc,
        EditId::SliceTarget,
        EditId::SliceArgs,
        EditId::SliceWorkDir,
        EditId::WheelHotkey,
        EditId::AccentHex,
        EditId::AppSearch,
        EditId::IconSearch,
        EditId::CenterTarget,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecordTarget {
    SliceShortcut,
    WheelHotkey,
    WorkspaceHotkey,
    CenterShortcut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SliderKind {
    WheelSize,
    TileSize,
    TileSpacing,
    Opacity,
    BlurRadius,
    FontSize,
    InnerRatio,
    AnimOpen,
    AnimClose,
    HoldMs,
    FlickPx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InfoTopic {
    CustomTrigger,
    HoldMs,
    FlickPx,
    FullscreenPolicy,
    AllowInjected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Nav(Section),
    QuickNav(Section),
    BtnSave,
    BtnReload,
    BtnDefaults,
    BtnClose,
    ConfirmSaveClose,
    ConfirmDiscardClose,
    ConfirmKeepEditing,
    ConfirmResetSection,
    CancelResetSection,
    RestoreAllDefaults,
    ConfirmRestoreAll,
    CancelRestoreAll,
    InfoToggle(InfoTopic),
    TryWheel,
    PreviewPrevWs,
    PreviewNextWs,
    PreviewBack,
    // Workspaces
    WsRow(usize),
    WsNew,
    WsDup,
    WsDel,
    WsRecordHotkey,
    WsClearHotkey,
    WsIconChoice(usize),
    WsAccentClear,
    // Slices
    SlicePrevWs,
    SliceNextWs,
    SliceRow(usize),
    SliceAdd,
    SliceAddFolder,
    SliceDel,
    SliceUp,
    SliceDown,
    SlicesPrevPage,
    SlicesNextPage,
    SliceEnterFolder(usize),
    SliceFolderBack,
    SliceBreadcrumb(usize), // 0 = root
    SliceActionType(usize), // 0..6
    SliceWsTarget(usize),
    SliceBrowseExe,
    SliceRecordShortcut,
    SliceClearHotkey,
    SliceIconMode(usize), // 0..3
    SliceToggleIconPicker,
    SlicePickVectorIcon(usize),
    SliceBrowseIconFile,
    // Appearance
    ThemeCard(usize),
    AccentSwatch(usize),
    ToggleShowIcons,
    ToggleShowLabels,
    ToggleAlwaysLabels,
    ToggleReducedMotion,
    CenterActionKind(usize), // 0..5
    CenterRecordShortcut,
    CenterBrowseExe,
    Slider(SliderKind),
    // Input
    TriggerModeSeg(usize),   // 0 = Middle (Default), 1 = Custom Trigger
    CustomTriggerSeg(usize), // 0 = Back (XButton1), 1 = Forward (XButton2)
    TriggerTest,
    SelModeSeg(usize),
    WsSwitchSeg(usize),
    FullscreenSeg(usize),
    ToggleAllowInjected,
    WheelRecordHotkey,
    WheelClearHotkey,
    // Actions
    AddApp(usize),
    ShortcutCat(usize),
    AddTemplate(usize),
    RefreshApps,
    AppsPrevPage,
    AppsNextPage,
    // System
    ToggleAutostart,
    ToggleShowDashboard,
    OpenConfigFolder,
    OpenConfigToml,
    RerunOnboarding,
    GitHubLink,
    GitHubRepoLink,
}

struct SettingsState {
    hwnd: HWND,
    ctl_hwnd: HWND,
    dpi: f32,
    font: HFONT,
    edit_bg_brush: Option<HBRUSH>,
    edit_bg_dark: bool,
    section: Section,
    saved: ConfigV1,
    draft: ConfigV1,
    ws_idx: usize,
    folder_path: Vec<usize>,
    slice_idx: usize,
    preview_ws_idx: usize,
    preview_folder_path: Vec<usize>,
    preview_hover: Option<usize>,
    preview_center_hover: bool,
    preview_icons: Vec<SliceIcon>,
    text: TextEngine,
    pm: Option<Pixmap>,
    bgra: Vec<u8>,
    edits: [HWND; 14],
    search_query: String,
    app_search: String,
    icon_search: String,
    icon_picker_open: bool,
    recording: Option<RecordTarget>,
    recording_modifiers: String,
    confirm_unsaved_close: bool,
    confirm_reset_section: bool,
    confirm_restore_all: bool,
    custom_trigger_open: bool,
    trigger_test_rect: Option<FRect>,
    trigger_test_msg: Option<String>,
    open_info: Option<InfoTopic>,
    mem_info: ProcessMemoryInfo,
    status_msg: Option<(String, bool)>,
    discovered: Vec<DiscoveredApp>,
    apps_loading: bool,
    autostart: bool,
    scroll_y: f32,
    max_scroll: f32,
    drag_slider: Option<(SliderKind, FRect)>,
    drag_slice: Option<(usize, f32, usize)>, // (from_idx, start_y, target_idx)
    hovered: Option<Hit>,
    pressed: Option<Hit>,
    kbd_focus: Option<Hit>,
    app_page: usize,
    shortcut_cat: usize,
    slice_scroll: usize,
    hits: Vec<(FRect, Hit)>,
    preview_rect: Option<FRect>,
    slice_row_rects: Vec<FRect>,
}

static SUPPRESS_EVENTS: AtomicBool = AtomicBool::new(false);
static DISCOVERED_ASYNC: std::sync::Mutex<Option<Vec<DiscoveredApp>>> = std::sync::Mutex::new(None);

struct SuppressGuard;
impl SuppressGuard {
    fn enter() -> Self {
        SUPPRESS_EVENTS.store(true, Ordering::Release);
        Self
    }
}
impl Drop for SuppressGuard {
    fn drop(&mut self) {
        SUPPRESS_EVENTS.store(false, Ordering::Release);
    }
}

thread_local! {
    static STATE: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
    static PENDING_DRAFT: RefCell<Option<ConfigV1>> = const { RefCell::new(None) };
}

pub fn take_pending_config() -> Option<ConfigV1> {
    PENDING_DRAFT.with(|p| p.borrow_mut().take())
}

pub unsafe fn open_settings_window(ctl_hwnd: HWND, current: &ConfigV1) {
    open_settings_at_section(ctl_hwnd, current, None);
}

pub unsafe fn open_settings_at_section(
    ctl_hwnd: HWND,
    current: &ConfigV1,
    initial_section: Option<Section>,
) {
    let existing = STATE.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = existing {
        if IsWindow(hwnd).as_bool() {
            if let Some(sec) = initial_section {
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.section = sec;
                        st.scroll_y = 0.0;
                    }
                });
                sync_edits_from_state();
            }
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            return;
        }
    }

    let hinst = GetModuleHandleW(None)
        .map(|m| HINSTANCE(m.0))
        .unwrap_or_default();
    let app_icon = LoadIconW(hinst, PCWSTR(1 as *const u16)).unwrap_or_default();

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(settings_proc),
        hInstance: hinst,
        hIcon: app_icon,
        hIconSm: app_icon,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        lpszClassName: CLS_SETTINGS,
        ..Default::default()
    };
    RegisterClassExW(&wc);

    let Ok(hwnd) = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        CLS_SETTINGS,
        w!("Orvyn Settings"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        1040,
        680,
        None,
        None,
        hinst,
        None,
    ) else {
        return;
    };

    let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
    let w = (1040.0 * dpi).round() as i32;
    let h = (680.0 * dpi).round() as i32;
    let mut rc = RECT::default();
    let _ = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some(&mut rc as *mut _ as *mut _),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    );
    let sx = rc.left + ((rc.right - rc.left) - w) / 2;
    let sy = rc.top + ((rc.bottom - rc.top) - h) / 2;
    let _ = SetWindowPos(hwnd, HWND::default(), sx, sy, w, h, SWP_NOZORDER);
    apply_dark_titlebar(hwnd, current.effective_dark());

    let font = CreateFontW(
        -(13.5 * dpi).round() as i32,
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
        5,
        0,
        w!("Segoe UI"),
    );

    let mut edits = [HWND::default(); 14];
    with_comctl6_actctx(hinst, || {
        for (idx, eid) in EditId::ALL.iter().enumerate() {
            let eh = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WINDOW_STYLE(WS_CHILD.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32),
                0,
                0,
                10,
                10,
                hwnd,
                HMENU(*eid as isize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            SendMessageW(eh, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            let prev_proc =
                SetWindowLongPtrW(eh, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
            if ORIG_EDIT_PROC.load(Ordering::Relaxed) == 0 && prev_proc != 0 {
                ORIG_EDIT_PROC.store(prev_proc, Ordering::Relaxed);
            }
            match eid {
                EditId::Search => set_edit_cue(eh, "Search settings... (Ctrl+F)"),
                EditId::WsHotkey => set_edit_cue(eh, "e.g. alt+1"),
                EditId::WsAccent => set_edit_cue(eh, "Optional (#F59E0B)"),
                EditId::SliceDesc => set_edit_cue(eh, "Optional subtitle..."),
                EditId::AccentHex => set_edit_cue(eh, "#2563EB"),
                EditId::WheelHotkey => set_edit_cue(eh, "Optional e.g. ctrl+alt+space"),
                EditId::AppSearch => set_edit_cue(eh, "Search Start Menu apps..."),
                EditId::IconSearch => set_edit_cue(eh, "Search vector icons..."),
                _ => {}
            }
            edits[idx] = eh;
        }
    });

    let ws_idx = current
        .workspaces
        .iter()
        .position(|w| w.id == current.active_workspace)
        .unwrap_or(0);

    let preview_icons = icons::resolve_slice_icons(
        &current.active_workspace_ref().slices,
        Some(hwnd.0 as isize),
        current.settings.show_icons,
    );
    let mut text = TextEngine::new();
    text.set_font(&current.settings.font_family);

    let st = SettingsState {
        hwnd,
        ctl_hwnd,
        dpi,
        font,
        edit_bg_brush: None,
        edit_bg_dark: current.effective_dark(),
        section: initial_section.unwrap_or(Section::Home),
        saved: current.clone(),
        draft: current.clone(),
        ws_idx,
        folder_path: Vec::new(),
        slice_idx: 0,
        preview_ws_idx: ws_idx,
        preview_folder_path: Vec::new(),
        preview_hover: None,
        preview_center_hover: false,
        preview_icons,
        text,
        pm: None,
        bgra: Vec::new(),
        edits,
        search_query: String::new(),
        app_search: String::new(),
        icon_search: String::new(),
        icon_picker_open: false,
        recording: None,
        recording_modifiers: String::new(),
        confirm_unsaved_close: false,
        confirm_reset_section: false,
        confirm_restore_all: false,
        custom_trigger_open: current.trigger != Trigger::Middle,
        trigger_test_rect: None,
        trigger_test_msg: None,
        open_info: None,
        mem_info: current_process_memory(),
        status_msg: None,
        discovered: Vec::new(),
        apps_loading: true,
        autostart: crate::autostart_enabled(),
        scroll_y: 0.0,
        max_scroll: 0.0,
        drag_slider: None,
        drag_slice: None,
        hovered: None,
        pressed: None,
        kbd_focus: None,
        app_page: 0,
        shortcut_cat: 0,
        slice_scroll: 0,
        hits: Vec::new(),
        preview_rect: None,
        slice_row_rects: Vec::new(),
    };
    STATE.with(|s| *s.borrow_mut() = Some(st));
    sync_edits_from_state();

    // Load Start Menu apps asynchronously so opening Settings never stalls.
    let raw_hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let apps = discover_installed_apps();
        if let Ok(mut g) = DISCOVERED_ASYNC.lock() {
            *g = Some(apps);
        }
        let target = HWND(raw_hwnd as *mut _);
        let _ = PostMessageW(target, WM_APPS_DISCOVERED, WPARAM(0), LPARAM(0));
    });

    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetTimer(hwnd, TIMER_MEM, 2500, None);
}

pub unsafe fn refresh_settings_if_open(current: &ConfigV1) {
    let hwnd = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return None;
        };
        if !IsWindow(st.hwnd).as_bool() {
            return None;
        }
        let dirty = st.draft != st.saved;
        st.saved = current.clone();
        if !dirty {
            let prev_ws_id = st.draft.workspaces.get(st.ws_idx).map(|w| w.id.clone());
            st.draft = current.clone();
            st.ws_idx = prev_ws_id
                .and_then(|id| st.draft.workspaces.iter().position(|w| w.id == id))
                .or_else(|| {
                    st.draft
                        .workspaces
                        .iter()
                        .position(|w| w.id == st.draft.active_workspace)
                })
                .unwrap_or(0);
            st.preview_ws_idx = st.ws_idx;
            if slice_list_at(&st.draft.workspaces[st.ws_idx].slices, &st.folder_path).is_empty() {
                st.folder_path.clear();
            }
            st.preview_folder_path = st.folder_path.clone();
            refresh_preview_icons(st);
        }
        st.autostart = crate::autostart_enabled();
        Some(st.hwnd)
    });
    if let Some(h) = hwnd {
        sync_edits_from_state();
        let _ = InvalidateRect(h, None, false);
    }
}

pub unsafe fn destroy_settings_window() {
    let hwnd = STATE.with(|s| s.borrow_mut().take().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

// ------------------------------------------------------------------ slice tree helpers

fn slice_list_at<'a>(slices: &'a [WheelSlice], path: &[usize]) -> &'a [WheelSlice] {
    let mut cur = slices;
    for &idx in path {
        if let Some(s) = cur.get(idx) {
            cur = &s.children;
        } else {
            break;
        }
    }
    cur
}

fn folder_breadcrumb_label(slices: &[WheelSlice], path: &[usize]) -> String {
    let mut cur = slices;
    let mut parts = Vec::new();
    for &idx in path {
        if let Some(s) = cur.get(idx) {
            parts.push(s.label.clone());
            cur = &s.children;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        "Folder".into()
    } else {
        parts.join(" > ")
    }
}

fn slice_list_mut_at<'a>(
    slices: &'a mut Vec<WheelSlice>,
    path: &[usize],
) -> &'a mut Vec<WheelSlice> {
    let mut cur = slices;
    for &idx in path {
        if idx < cur.len() {
            cur = &mut cur[idx].children;
        } else {
            break;
        }
    }
    cur
}

fn current_slices(st: &SettingsState) -> &[WheelSlice] {
    if let Some(ws) = st.draft.workspaces.get(st.ws_idx) {
        slice_list_at(&ws.slices, &st.folder_path)
    } else {
        &[]
    }
}

fn current_slices_mut(st: &mut SettingsState) -> Option<&mut Vec<WheelSlice>> {
    let path = st.folder_path.clone();
    let ws = st.draft.workspaces.get_mut(st.ws_idx)?;
    Some(slice_list_mut_at(&mut ws.slices, &path))
}

fn current_slice(st: &SettingsState) -> Option<&WheelSlice> {
    current_slices(st).get(st.slice_idx)
}

fn current_slice_mut(st: &mut SettingsState) -> Option<&mut WheelSlice> {
    let idx = st.slice_idx;
    current_slices_mut(st)?.get_mut(idx)
}

fn preview_slices(st: &SettingsState) -> &[WheelSlice] {
    if let Some(ws) = st.draft.workspaces.get(st.preview_ws_idx) {
        slice_list_at(&ws.slices, &st.preview_folder_path)
    } else {
        &[]
    }
}

fn refresh_preview_icons(st: &mut SettingsState) {
    let list = preview_slices(st).to_vec();
    let show = st.draft.settings.show_icons;
    let hwnd_raw = st.hwnd.0 as isize;
    st.preview_icons = icons::resolve_slice_icons(&list, Some(hwnd_raw), show);
}

fn validation_summary(st: &SettingsState) -> Option<String> {
    let diags = st.draft.validate();
    if let Some(first) = diags.first() {
        return Some(format!("{}: {}", first.path, first.message));
    }
    let (_, hk_errs) = plan_hotkeys(&st.draft);
    hk_errs.into_iter().next()
}

// ------------------------------------------------------------------ Win32 EDIT helpers

fn edit_hwnd(st: &SettingsState, id: EditId) -> HWND {
    let idx = EditId::ALL.iter().position(|&e| e == id).unwrap_or(0);
    st.edits[idx]
}

unsafe fn set_edit_text(hwnd: HWND, text: &str) {
    let w = wide(text);
    let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
}

unsafe fn get_edit_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let got = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..got as usize])
}

unsafe fn place_edit(parent: HWND, hwnd: HWND, r: FRect, k: f32) {
    let px = (r.x + 8.0 * k).round() as i32;
    let py = (r.y + 6.0 * k).round() as i32;
    let pw = (r.w - 16.0 * k).max(16.0).round() as i32;
    let ph = (r.h - 12.0 * k).max(16.0).round() as i32;
    let was_vis = IsWindowVisible(hwnd).as_bool();
    let mut rc = RECT::default();
    let same_rect = if was_vis && GetWindowRect(hwnd, &mut rc).is_ok() {
        let mut pts = [
            POINT {
                x: rc.left,
                y: rc.top,
            },
            POINT {
                x: rc.right,
                y: rc.bottom,
            },
        ];
        let _ = MapWindowPoints(None, parent, &mut pts);
        pts[0].x == px
            && pts[0].y == py
            && (pts[1].x - pts[0].x) == pw
            && (pts[1].y - pts[0].y) == ph
    } else {
        false
    };
    if !same_rect {
        let _ = MoveWindow(hwnd, px, py, pw, ph, true);
    }
    if !was_vis {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
}

/// Compute the start index (in UTF-16 code units) of the word immediately preceding `caret`.
fn previous_word_start_u16(units: &[u16], caret: usize) -> usize {
    let mut i = caret.min(units.len());
    if i == 0 {
        return 0;
    }
    let is_space = |u: u16| u == b' ' as u16 || u == b'\t' as u16;
    let is_word =
        |u: u16| char::from_u32(u as u32).is_some_and(|c| c.is_alphanumeric() || c == '_');
    while i > 0 && is_space(units[i - 1]) {
        i -= 1;
    }
    if i == 0 {
        return 0;
    }
    if is_word(units[i - 1]) {
        while i > 0 && is_word(units[i - 1]) {
            i -= 1;
        }
    } else {
        while i > 0 && !is_space(units[i - 1]) && !is_word(units[i - 1]) {
            i -= 1;
        }
    }
    i
}

unsafe fn delete_prev_word_in_edit(hwnd: HWND) {
    const EM_GETSEL_MSG: u32 = 0x00B0;
    const EM_SETSEL_MSG: u32 = 0x00B1;
    const EM_REPLACESEL_MSG: u32 = 0x00C2;
    let mut sel_start: u32 = 0;
    let mut sel_end: u32 = 0;
    SendMessageW(
        hwnd,
        EM_GETSEL_MSG,
        WPARAM(&mut sel_start as *mut u32 as usize),
        LPARAM(&mut sel_end as *mut u32 as isize),
    );
    let empty_u16 = [0u16];
    if sel_start != sel_end {
        SendMessageW(
            hwnd,
            EM_REPLACESEL_MSG,
            WPARAM(1),
            LPARAM(empty_u16.as_ptr() as isize),
        );
        return;
    }
    let caret = sel_start as usize;
    if caret == 0 {
        return;
    }
    let len = GetWindowTextLengthW(hwnd).max(0) as usize;
    let mut buf = vec![0u16; len + 1];
    let got = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
    let word_start = previous_word_start_u16(&buf[..got], caret);
    SendMessageW(
        hwnd,
        EM_SETSEL_MSG,
        WPARAM(word_start),
        LPARAM(caret as isize),
    );
    SendMessageW(
        hwnd,
        EM_REPLACESEL_MSG,
        WPARAM(1),
        LPARAM(empty_u16.as_ptr() as isize),
    );
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    const EM_SETSEL_MSG: u32 = 0x00B1;
    let orig_raw = ORIG_EDIT_PROC.load(Ordering::Relaxed);
    let call_orig = |h, m, w, l| -> LRESULT {
        if orig_raw != 0 {
            let orig: WNDPROC = std::mem::transmute(orig_raw);
            CallWindowProcW(orig, h, m, w, l)
        } else {
            DefWindowProcW(h, m, w, l)
        }
    };
    match msg {
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) & 0x8000u16 as i16) != 0;
            let alt = (GetKeyState(VK_MENU.0 as i32) & 0x8000u16 as i16) != 0;
            if ctrl && !alt {
                if vk == VK_BACK.0 {
                    delete_prev_word_in_edit(hwnd);
                    return LRESULT(0);
                }
                if vk == b'A' as u16 {
                    SendMessageW(hwnd, EM_SETSEL_MSG, WPARAM(0), LPARAM(-1isize));
                    return LRESULT(0);
                }
            }
            if vk == VK_TAB.0 || vk == VK_ESCAPE.0 {
                if let Ok(parent) = GetParent(hwnd) {
                    if !parent.is_invalid() {
                        let _ = SendMessageW(parent, WM_KEYDOWN, wp, lp);
                        return LRESULT(0);
                    }
                }
            }
            call_orig(hwnd, msg, wp, lp)
        }
        WM_CHAR => {
            let ch = wp.0 as u32;
            // Swallow DEL (0x7F from Ctrl+Backspace), Ctrl+A (0x01), Tab (0x09), Esc (0x1B), Enter (0x0D)
            if ch == 0x7F || ch == 0x01 || ch == 0x09 || ch == 0x1B || ch == 0x0D {
                return LRESULT(0);
            }
            call_orig(hwnd, msg, wp, lp)
        }
        _ => call_orig(hwnd, msg, wp, lp),
    }
}

unsafe fn sync_edits_from_state() {
    let _guard = SuppressGuard::enter();
    STATE.with(|s| {
        let guard = s.borrow();
        let Some(st) = guard.as_ref() else { return };

        set_edit_text(edit_hwnd(st, EditId::Search), &st.search_query);
        set_edit_text(edit_hwnd(st, EditId::AppSearch), &st.app_search);
        set_edit_text(edit_hwnd(st, EditId::IconSearch), &st.icon_search);
        set_edit_text(
            edit_hwnd(st, EditId::WheelHotkey),
            st.draft.settings.wheel_hotkey.as_deref().unwrap_or(""),
        );
        set_edit_text(edit_hwnd(st, EditId::AccentHex), &st.draft.settings.accent);

        if let Some(ws) = st.draft.workspaces.get(st.ws_idx) {
            set_edit_text(edit_hwnd(st, EditId::WsName), &ws.name);
            set_edit_text(
                edit_hwnd(st, EditId::WsHotkey),
                ws.hotkey.as_deref().unwrap_or(""),
            );
            set_edit_text(
                edit_hwnd(st, EditId::WsAccent),
                ws.accent.as_deref().unwrap_or(""),
            );
        }

        if let Some(sl) = current_slice(st) {
            set_edit_text(edit_hwnd(st, EditId::SliceLabel), &sl.label);
            set_edit_text(
                edit_hwnd(st, EditId::SliceDesc),
                sl.description.as_deref().unwrap_or(""),
            );
            match &sl.action {
                Action::Shortcut { chord } => {
                    set_edit_text(edit_hwnd(st, EditId::SliceTarget), chord);
                    set_edit_text(edit_hwnd(st, EditId::SliceArgs), "");
                    set_edit_text(edit_hwnd(st, EditId::SliceWorkDir), "");
                }
                Action::Launch {
                    executable,
                    args,
                    working_directory,
                }
                | Action::Command {
                    executable,
                    args,
                    working_directory,
                } => {
                    set_edit_text(
                        edit_hwnd(st, EditId::SliceTarget),
                        &executable.to_string_lossy(),
                    );
                    set_edit_text(edit_hwnd(st, EditId::SliceArgs), &args.join(" "));
                    set_edit_text(
                        edit_hwnd(st, EditId::SliceWorkDir),
                        &working_directory
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    );
                }
                Action::OpenTarget { target } => {
                    set_edit_text(
                        edit_hwnd(st, EditId::SliceTarget),
                        &target.to_string_lossy(),
                    );
                    set_edit_text(edit_hwnd(st, EditId::SliceArgs), "");
                    set_edit_text(edit_hwnd(st, EditId::SliceWorkDir), "");
                }
                Action::Url { url } => {
                    set_edit_text(edit_hwnd(st, EditId::SliceTarget), url);
                    set_edit_text(edit_hwnd(st, EditId::SliceArgs), "");
                    set_edit_text(edit_hwnd(st, EditId::SliceWorkDir), "");
                }
                Action::LegacyCommand { raw } => {
                    set_edit_text(edit_hwnd(st, EditId::SliceTarget), raw);
                    set_edit_text(edit_hwnd(st, EditId::SliceArgs), "");
                    set_edit_text(edit_hwnd(st, EditId::SliceWorkDir), "");
                }
                _ => {
                    set_edit_text(edit_hwnd(st, EditId::SliceTarget), "");
                    set_edit_text(edit_hwnd(st, EditId::SliceArgs), "");
                    set_edit_text(edit_hwnd(st, EditId::SliceWorkDir), "");
                }
            }
        } else {
            set_edit_text(edit_hwnd(st, EditId::SliceLabel), "");
            set_edit_text(edit_hwnd(st, EditId::SliceDesc), "");
            set_edit_text(edit_hwnd(st, EditId::SliceTarget), "");
            set_edit_text(edit_hwnd(st, EditId::SliceArgs), "");
            set_edit_text(edit_hwnd(st, EditId::SliceWorkDir), "");
        }

        let ct = match &st.draft.settings.center_action {
            CenterAction::Shortcut { chord } => chord.clone(),
            CenterAction::Launch { executable, .. } => executable.to_string_lossy().into_owned(),
            CenterAction::OpenTarget { target } => target.to_string_lossy().into_owned(),
            CenterAction::Url { url } => url.clone(),
            _ => String::new(),
        };
        set_edit_text(edit_hwnd(st, EditId::CenterTarget), &ct);
    });
}

// ------------------------------------------------------------------ Rendering

fn render_settings(st: &mut SettingsState, width: u32, height: u32) {
    if width < 20 || height < 20 {
        return;
    }
    if st
        .pm
        .as_ref()
        .map_or(true, |p| p.width() != width || p.height() != height)
    {
        st.pm = Pixmap::new(width, height);
    }
    let Some(mut pm) = st.pm.take() else { return };

    let k = st.dpi;
    let dark = st.draft.effective_dark();
    let accent = st.draft.effective_accent_rgb();
    let pal = UiPalette::for_theme(dark, accent);

    pm.fill(tiny_skia::Color::from_rgba8(
        pal.bg[0], pal.bg[1], pal.bg[2], 255,
    ));
    st.hits.clear();
    st.slice_row_rects.clear();
    st.preview_rect = None;
    st.trigger_test_rect = None;

    let mut visible_edits: Vec<(EditId, FRect)> = Vec::new();
    let w = width as f32;
    let h = height as f32;
    let side_w = 232.0 * k;
    let bar_h = 56.0 * k;

    // 1. Sidebar
    if let Some(sp) = tiny_skia::Rect::from_xywh(0.0, 0.0, side_w, h) {
        pm.fill_rect(sp, &solid(pal.sidebar, 1.0), Transform::identity(), None);
    }
    if let Some(div) = tiny_skia::Rect::from_xywh(side_w - 1.0, 0.0, 1.0, h) {
        pm.fill_rect(div, &solid(pal.border, 0.9), Transform::identity(), None);
    }

    // Sidebar branding
    if let Some(logo) = vector_icons::brand_logo_pixmap(dark) {
        let lw = 114.0 * k;
        let lh = lw * (logo.height() as f32 / logo.width() as f32);
        vector_icons::draw_brand_pixmap(&mut pm, logo, 14.0 * k, 12.0 * k, lw, lh, 1.0);
    } else {
        st.text.draw_left(
            &mut pm,
            "Orvyn",
            18.0 * k,
            26.0 * k,
            18.0 * k,
            160.0 * k,
            pal.text,
            1.0,
        );
    }

    // Sidebar Search box
    let search_box = FRect::new(14.0 * k, 52.0 * k, side_w - 28.0 * k, 32.0 * k);
    draw_input_box(&mut pm, search_box, 8.0 * k, false, k, &pal);
    visible_edits.push((
        EditId::Search,
        FRect::new(
            search_box.x + 22.0 * k,
            search_box.y,
            search_box.w - 24.0 * k,
            search_box.h,
        ),
    ));
    vector_icons::draw_vector_icon(
        &mut pm,
        "search",
        search_box.x + 15.0 * k,
        search_box.y + search_box.h / 2.0,
        13.0 * k,
        pal.text_muted,
        0.9,
    );

    // Sidebar navigation items (filtered when search query present)
    let q = st.search_query.trim().to_ascii_lowercase();
    let mut ny = 96.0 * k;
    for &sec in Section::ALL {
        let matches = q.is_empty()
            || sec.title().to_ascii_lowercase().contains(&q)
            || sec.keywords().contains(&q);
        if !matches {
            continue;
        }
        let nr = FRect::new(12.0 * k, ny, side_w - 24.0 * k, 34.0 * k);
        draw_nav_item(
            &mut pm,
            &mut st.text,
            nr,
            sec.icon(),
            sec.title(),
            st.section == sec,
            st.hovered == Some(Hit::Nav(sec)),
            k,
            &pal,
        );
        st.hits.push((nr, Hit::Nav(sec)));
        ny += 38.0 * k;
    }

    // Sidebar footer version & storage badge
    let mode_tag = match config::storage_info().kind {
        StorageKind::Portable => "Portable",
        StorageKind::Installed => "Installed",
    };
    st.text.draw_left(
        &mut pm,
        &format!("Orvyn V{APP_VERSION} • {mode_tag}"),
        18.0 * k,
        h - 22.0 * k,
        11.0 * k,
        side_w - 32.0 * k,
        pal.text_muted,
        0.9,
    );

    // 2. Content Area (with optional vertical scroll)
    let content_x = side_w + 24.0 * k;
    let content_w = (w - content_x - 24.0 * k).max(200.0);
    let body_top = 74.0 * k;
    let body_bottom = h - bar_h - 6.0 * k;
    let sy = body_top - st.scroll_y;
    let hits_before_body = st.hits.len();
    let end_y = match st.section {
        Section::Home => draw_section_home(
            st,
            &mut pm,
            content_x,
            sy,
            content_w,
            body_bottom - body_top,
            k,
            &pal,
        ),
        Section::Workspaces => draw_section_workspaces(
            st,
            &mut pm,
            content_x,
            sy,
            content_w,
            k,
            &pal,
            &mut visible_edits,
        ),
        Section::Slices => draw_section_slices(
            st,
            &mut pm,
            content_x,
            sy,
            content_w,
            k,
            &pal,
            &mut visible_edits,
        ),
        Section::Appearance => draw_section_appearance(
            st,
            &mut pm,
            content_x,
            sy,
            content_w,
            k,
            &pal,
            &mut visible_edits,
        ),
        Section::Input => draw_section_input(
            st,
            &mut pm,
            content_x,
            sy,
            content_w,
            k,
            &pal,
            &mut visible_edits,
        ),
        Section::Actions => draw_section_actions(
            st,
            &mut pm,
            content_x,
            sy,
            content_w,
            k,
            &pal,
            &mut visible_edits,
        ),
        Section::System => draw_section_system(st, &mut pm, content_x, sy, content_w, k, &pal),
        Section::About => draw_section_about(st, &mut pm, content_x, sy, content_w, k, &pal),
    };
    let total_content_h = (end_y - sy).max(0.0);
    let view_h = (body_bottom - body_top).max(100.0);
    st.max_scroll = (total_content_h - view_h).max(0.0);
    st.scroll_y = st.scroll_y.clamp(0.0, st.max_scroll);

    // Clip body hitboxes so scrolled-off controls under the sidebar, header, or action bar never intercept clicks.
    let bar_y = h - bar_h;
    let mut hi = hits_before_body;
    while hi < st.hits.len() {
        let r = st.hits[hi].0;
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.5;
        if cx <= side_w || cy < body_top || cy > bar_y {
            st.hits.remove(hi);
        } else {
            hi += 1;
        }
    }

    // 2b. Pinned Live Wheel Preview on Home, Workspaces, and Appearance (remains visible while left column scrolls)
    match st.section {
        Section::Home => {
            let left_w = (content_w * 0.50).max(240.0 * k);
            let right_x = content_x + left_w + 16.0 * k;
            let right_w = content_w - left_w - 16.0 * k;
            draw_live_preview_card(
                st,
                &mut pm,
                FRect::new(right_x, body_top, right_w, view_h.max(340.0 * k)),
                k,
                &pal,
            );
        }
        Section::Workspaces => {
            let left_w = (content_w * 0.44).max(220.0 * k);
            let right_x = content_x + left_w + 16.0 * k;
            let right_w = content_w - left_w - 16.0 * k;
            draw_live_preview_card(
                st,
                &mut pm,
                FRect::new(
                    right_x,
                    body_top,
                    right_w,
                    view_h.clamp(340.0 * k, 514.0 * k),
                ),
                k,
                &pal,
            );
        }
        Section::Appearance => {}
        _ => {}
    }

    // Draw subtle vertical scrollbar when content overflows
    if st.max_scroll > 1.0 {
        let sb_track = FRect::new(
            w - 9.0 * k,
            body_top + 2.0 * k,
            5.0 * k,
            (view_h - 4.0 * k).max(24.0),
        );
        draw_scrollbar(
            &mut pm,
            sb_track,
            st.scroll_y,
            st.max_scroll,
            view_h,
            k,
            &pal,
        );
    }

    // 3. Main Header (drawn AFTER scrolled body so cards never bleed behind header text)
    if let Some(hr) = tiny_skia::Rect::from_xywh(side_w, 0.0, w - side_w, body_top - 4.0 * k) {
        pm.fill_rect(hr, &solid(pal.bg, 1.0), Transform::identity(), None);
    }
    if let Some(hdiv) = tiny_skia::Rect::from_xywh(side_w, body_top - 5.0 * k, w - side_w, 1.0) {
        pm.fill_rect(hdiv, &solid(pal.border, 0.65), Transform::identity(), None);
    }
    st.text.draw_left(
        &mut pm,
        st.section.title(),
        content_x,
        28.0 * k,
        21.0 * k,
        content_w,
        pal.text,
        1.0,
    );
    st.text.draw_left(
        &mut pm,
        st.section.subtitle(),
        content_x,
        50.0 * k,
        12.0 * k,
        content_w,
        pal.text_dim,
        0.92,
    );

    // 4. Bottom Action Bar (overdraws scrolled content cleanly)
    if let Some(br) = tiny_skia::Rect::from_xywh(side_w, bar_y, w - side_w, bar_h) {
        pm.fill_rect(br, &solid(pal.sidebar, 1.0), Transform::identity(), None);
    }
    if let Some(bdiv) = tiny_skia::Rect::from_xywh(side_w, bar_y, w - side_w, 1.0) {
        pm.fill_rect(bdiv, &solid(pal.border, 0.9), Transform::identity(), None);
    }

    if st.confirm_unsaved_close {
        st.text.draw_left(
            &mut pm,
            "You have unsaved changes. Save before closing?",
            content_x,
            bar_y + bar_h / 2.0,
            12.0 * k,
            340.0 * k,
            pal.warning,
            0.98,
        );
        let b_keep = FRect::new(w - 368.0 * k, bar_y + 11.0 * k, 106.0 * k, 34.0 * k);
        let b_disc = FRect::new(w - 252.0 * k, bar_y + 11.0 * k, 102.0 * k, 34.0 * k);
        let b_savec = FRect::new(w - 140.0 * k, bar_y + 11.0 * k, 120.0 * k, 34.0 * k);
        draw_button(
            &mut pm,
            &mut st.text,
            b_keep,
            "Keep Editing",
            false,
            false,
            st.hovered == Some(Hit::ConfirmKeepEditing),
            false,
            k,
            &pal,
        );
        draw_button(
            &mut pm,
            &mut st.text,
            b_disc,
            "Discard",
            false,
            true,
            st.hovered == Some(Hit::ConfirmDiscardClose),
            false,
            k,
            &pal,
        );
        draw_button(
            &mut pm,
            &mut st.text,
            b_savec,
            "Save & Close",
            true,
            false,
            st.hovered == Some(Hit::ConfirmSaveClose),
            false,
            k,
            &pal,
        );
        st.hits.push((b_keep, Hit::ConfirmKeepEditing));
        st.hits.push((b_disc, Hit::ConfirmDiscardClose));
        st.hits.push((b_savec, Hit::ConfirmSaveClose));
    } else if st.confirm_reset_section {
        st.text.draw_left(
            &mut pm,
            &format!(
                "Reset '{}' to defaults? Unsaved changes in this section will be lost.",
                st.section.title()
            ),
            content_x,
            bar_y + bar_h / 2.0,
            11.8 * k,
            (w - side_w - 250.0 * k).max(120.0),
            pal.warning,
            0.98,
        );
        let b_cancel = FRect::new(w - 228.0 * k, bar_y + 11.0 * k, 92.0 * k, 34.0 * k);
        let b_reset = FRect::new(w - 126.0 * k, bar_y + 11.0 * k, 110.0 * k, 34.0 * k);
        draw_button(
            &mut pm,
            &mut st.text,
            b_cancel,
            "Cancel",
            false,
            false,
            st.hovered == Some(Hit::CancelResetSection),
            false,
            k,
            &pal,
        );
        draw_button(
            &mut pm,
            &mut st.text,
            b_reset,
            "Reset Section",
            false,
            true,
            st.hovered == Some(Hit::ConfirmResetSection),
            false,
            k,
            &pal,
        );
        st.hits.push((b_cancel, Hit::CancelResetSection));
        st.hits.push((b_reset, Hit::ConfirmResetSection));
    } else {
        let diag = validation_summary(st);
        let dirty = st.draft != st.saved;
        let (status_txt, status_col) = if let Some(err) = &diag {
            (err.clone(), pal.danger)
        } else if let Some((msg, is_err)) = &st.status_msg {
            (msg.clone(), if *is_err { pal.danger } else { pal.success })
        } else if dirty {
            ("Unsaved changes".to_string(), pal.warning)
        } else {
            ("All settings valid".to_string(), pal.text_muted)
        };
        st.text.draw_left(
            &mut pm,
            &status_txt,
            content_x,
            bar_y + bar_h / 2.0,
            11.5 * k,
            (w - side_w - 430.0 * k).max(80.0),
            status_col,
            0.96,
        );

        let b_def = FRect::new(w - 410.0 * k, bar_y + 11.0 * k, 114.0 * k, 34.0 * k);
        let b_rel = FRect::new(w - 288.0 * k, bar_y + 11.0 * k, 78.0 * k, 34.0 * k);
        let b_sav = FRect::new(w - 202.0 * k, bar_y + 11.0 * k, 112.0 * k, 34.0 * k);
        let b_cls = FRect::new(w - 82.0 * k, bar_y + 11.0 * k, 66.0 * k, 34.0 * k);
        draw_button_ex(
            &mut pm,
            &mut st.text,
            b_def,
            "Reset Section",
            false,
            false,
            st.hovered == Some(Hit::BtnDefaults),
            st.pressed == Some(Hit::BtnDefaults),
            false,
            k,
            &pal,
        );
        draw_button_ex(
            &mut pm,
            &mut st.text,
            b_rel,
            "Reload",
            false,
            false,
            st.hovered == Some(Hit::BtnReload),
            st.pressed == Some(Hit::BtnReload),
            false,
            k,
            &pal,
        );
        draw_button_ex(
            &mut pm,
            &mut st.text,
            b_sav,
            "Save & Apply",
            true,
            false,
            st.hovered == Some(Hit::BtnSave),
            st.pressed == Some(Hit::BtnSave),
            diag.is_some(),
            k,
            &pal,
        );
        draw_button_ex(
            &mut pm,
            &mut st.text,
            b_cls,
            "Close",
            false,
            false,
            st.hovered == Some(Hit::BtnClose),
            st.pressed == Some(Hit::BtnClose),
            false,
            k,
            &pal,
        );
        st.hits.push((b_def, Hit::BtnDefaults));
        st.hits.push((b_rel, Hit::BtnReload));
        st.hits.push((b_sav, Hit::BtnSave));
        st.hits.push((b_cls, Hit::BtnClose));
    }

    // Draw keyboard focus ring if a control has keyboard focus
    if let Some(kf) = st.kbd_focus {
        if let Some((fr, _)) = st.hits.iter().rev().find(|(_, h)| *h == kf) {
            if let Some(p) = round_rect_path(
                fr.x - 2.0 * k,
                fr.y - 2.0 * k,
                fr.w + 4.0 * k,
                fr.h + 4.0 * k,
                8.0 * k,
            ) {
                pm.stroke_path(
                    &p,
                    &solid(pal.accent, 0.96),
                    &Stroke {
                        width: 2.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
    }

    // Position visible Win32 EDIT controls and hide hidden ones (filtering out those clipped under bottom bar)
    unsafe {
        for &eid in EditId::ALL {
            let eh = edit_hwnd(st, eid);
            if let Some((_, rect)) = visible_edits.iter().find(|(id, r)| {
                *id == eid
                    && (eid == EditId::Search
                        || (r.y >= body_top - 4.0 && r.y + r.h <= bar_y + 2.0))
            }) {
                place_edit(st.hwnd, eh, *rect, k);
            } else if IsWindowVisible(eh).as_bool() {
                let _ = ShowWindow(eh, SW_HIDE);
            }
        }
    }

    st.pm = Some(pm);
}

fn draw_live_preview_card(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    card: FRect,
    k: f32,
    pal: &UiPalette,
) {
    draw_card(pm, card, 12.0 * k, k, pal);
    if st.preview_ws_idx >= st.draft.workspaces.len() {
        st.preview_ws_idx = 0;
    }
    let ws_name = st
        .draft
        .workspaces
        .get(st.preview_ws_idx)
        .map(|w| w.name.as_str())
        .unwrap_or("Workspace");

    let preview_title = if card.w < 290.0 * k {
        "Preview"
    } else {
        "Live Wheel Preview"
    };
    st.text.draw_left(
        pm,
        preview_title,
        card.x + 16.0 * k,
        card.y + 20.0 * k,
        13.0 * k,
        card.w - 150.0 * k,
        pal.text,
        0.98,
    );

    // Workspace switcher controls in preview header
    let prev_b = FRect::new(
        card.x + card.w - 146.0 * k,
        card.y + 9.0 * k,
        26.0 * k,
        24.0 * k,
    );
    let next_b = FRect::new(
        card.x + card.w - 38.0 * k,
        card.y + 9.0 * k,
        26.0 * k,
        24.0 * k,
    );
    draw_button(
        pm,
        &mut st.text,
        prev_b,
        "<",
        false,
        false,
        st.hovered == Some(Hit::PreviewPrevWs),
        st.draft.workspaces.len() <= 1,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        next_b,
        ">",
        false,
        false,
        st.hovered == Some(Hit::PreviewNextWs),
        st.draft.workspaces.len() <= 1,
        k,
        pal,
    );
    st.hits.push((prev_b, Hit::PreviewPrevWs));
    st.hits.push((next_b, Hit::PreviewNextWs));
    st.text.draw(
        pm,
        ws_name,
        card.x + card.w - 79.0 * k,
        card.y + 21.0 * k,
        11.0 * k,
        74.0 * k,
        pal.text_dim,
        0.96,
    );

    let prev_box = FRect::new(
        card.x + 8.0 * k,
        card.y + 38.0 * k,
        card.w - 16.0 * k,
        card.h - 86.0 * k,
    );
    st.preview_rect = Some(prev_box);

    let pw = (prev_box.w.round() as u32).max(64);
    let ph = (prev_box.h.round() as u32).max(64);
    if let Some(mut sub_pm) = Pixmap::new(pw, ph) {
        let ws = &st.draft.workspaces[st.preview_ws_idx];
        let slices = slice_list_at(&ws.slices, &st.preview_folder_path);
        let max_dim = pw.min(ph) as f32;
        let scale_fit = (max_dim / (380.0 * k)).clamp(0.45, 0.90);
        let eff_size = ws.size.unwrap_or(st.draft.settings.size);
        let eff_theme = ws.theme.as_deref().unwrap_or(&st.draft.settings.theme);
        let eff_dark = !eff_theme.eq_ignore_ascii_case("light");
        let eff_accent = ws
            .accent
            .as_deref()
            .and_then(parse_hex_rgb)
            .or_else(|| parse_hex_rgb(&st.draft.settings.accent))
            .unwrap_or([37, 99, 235]);
        let layout = compute_radial_layout(
            slices.len(),
            eff_size * scale_fit,
            st.draft.settings.icon_size * scale_fit,
            st.draft.settings.tile_spacing * scale_fit,
            st.draft.settings.inner_ratio,
            max_dim / k,
        );
        let resolved_icons: Vec<SliceIcon> = slices
            .iter()
            .enumerate()
            .map(|(i, s)| {
                st.preview_icons.get(i).cloned().unwrap_or_else(|| {
                    SliceIcon::Vector(vector_icons::smart_vector_icon_for_slice(s).into())
                })
            })
            .collect();
        let tiles: Vec<WheelTile> = slices
            .iter()
            .enumerate()
            .map(|(i, s)| WheelTile {
                label: &s.label,
                description: s.description.as_deref(),
                icon: &resolved_icons[i],
                is_folder: s.action == Action::Folder,
                shortcut_hint: None,
                hover: if st.preview_hover == Some(i) {
                    1.0
                } else {
                    0.0
                },
            })
            .collect();
        let center_icon = match &st.draft.settings.center_action {
            CenterAction::WorkspacePicker => "workspace",
            _ => "orvyn",
        };
        let scene = Scene {
            tiles: &tiles,
            theme: eff_theme,
            dark: eff_dark,
            accent: eff_accent,
            opacity: st.draft.settings.opacity,
            blur_radius: 0.0,
            font_size: (st.draft.settings.font_size * scale_fit.max(0.75)).max(10.0),
            anim: 1.0,
            anim_style: st.draft.effective_anim_style(),
            anim_progress: 1.0,
            k,
            layout,
            center_hover: if st.preview_center_hover { 1.0 } else { 0.0 },
            is_submenu: !st.preview_folder_path.is_empty(),
            center_icon,
            context_pill: Some(ws_name),
            show_labels: st.draft.settings.show_labels,
            always_show_labels: st.draft.settings.always_show_labels,
            draw_scrim: false,
        };
        render::draw(&mut sub_pm, None, &scene, &mut st.text);
        let pp = tiny_skia::PixmapPaint::default();
        pm.draw_pixmap(
            prev_box.x.round() as i32,
            prev_box.y.round() as i32,
            sub_pm.as_ref(),
            &pp,
            Transform::identity(),
            None,
        );
    }

    if !st.preview_folder_path.is_empty() {
        let back_b = FRect::new(
            card.x + 14.0 * k,
            card.y + card.h - 42.0 * k,
            110.0 * k,
            30.0 * k,
        );
        draw_button(
            pm,
            &mut st.text,
            back_b,
            "Back to Root",
            false,
            false,
            st.hovered == Some(Hit::PreviewBack),
            false,
            k,
            pal,
        );
        st.hits.push((back_b, Hit::PreviewBack));
    }
    let try_b = FRect::new(
        card.x + card.w - 146.0 * k,
        card.y + card.h - 42.0 * k,
        132.0 * k,
        30.0 * k,
    );
    draw_button(
        pm,
        &mut st.text,
        try_b,
        "Try Live Wheel",
        false,
        false,
        st.hovered == Some(Hit::TryWheel),
        false,
        k,
        pal,
    );
    st.hits.push((try_b, Hit::TryWheel));
}

fn draw_section_home(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    _view_h: f32,
    k: f32,
    pal: &UiPalette,
) -> f32 {
    let left_w = (w * 0.50).max(240.0 * k);

    let c1 = FRect::new(x, y, left_w, 134.0 * k);
    draw_card(pm, c1, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Active Configuration",
        c1.x + 16.0 * k,
        c1.y + 24.0 * k,
        14.0 * k,
        left_w - 32.0 * k,
        pal.text,
        0.98,
    );
    let trig = match st.draft.trigger {
        Trigger::Middle => "Middle Mouse Button",
        Trigger::XButton1 => "Custom: Mouse Back (XButton1)",
        Trigger::XButton2 => "Custom: Mouse Forward (XButton2)",
        Trigger::ShiftRight => "Custom: Shift + Right Hold",
    };
    st.text.draw_left(
        pm,
        &format!("Trigger: {trig}"),
        c1.x + 16.0 * k,
        c1.y + 52.0 * k,
        12.0 * k,
        left_w - 32.0 * k,
        pal.accent,
        0.96,
    );
    st.text.draw_left(
        pm,
        &format!(
            "Workspace: {}  ({} slices)",
            st.draft.active_workspace_ref().name,
            st.draft.active_workspace_ref().slices.len()
        ),
        c1.x + 16.0 * k,
        c1.y + 76.0 * k,
        12.0 * k,
        left_w - 32.0 * k,
        pal.text_dim,
        0.95,
    );
    st.text.draw_left(
        pm,
        &format!(
            "Theme: {}  •  Workspaces: {}",
            st.draft.effective_theme(),
            st.draft.workspaces.len()
        ),
        c1.x + 16.0 * k,
        c1.y + 100.0 * k,
        11.5 * k,
        left_w - 32.0 * k,
        pal.text_muted,
        0.92,
    );

    let c2 = FRect::new(x, y + 148.0 * k, left_w, 212.0 * k);
    draw_card(pm, c2, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Quick Navigation",
        c2.x + 16.0 * k,
        c2.y + 24.0 * k,
        14.0 * k,
        left_w - 32.0 * k,
        pal.text,
        0.98,
    );
    let quick = [
        (
            Section::Slices,
            "Edit Wheel & Folders",
            "Add tiles, folders, icons & shortcuts",
        ),
        (
            Section::Workspaces,
            "Manage Workspaces",
            "Switch colors, hotkeys & contexts",
        ),
        (
            Section::Appearance,
            "Customize Appearance",
            "Themes, accent colors & spacing",
        ),
        (
            Section::Input,
            "Input & Shortcuts",
            "Configure trigger & sensitivity",
        ),
    ];
    for (i, (sec, title, sub)) in quick.iter().enumerate() {
        let ry = c2.y + 44.0 * k + i as f32 * 40.0 * k;
        let rr = FRect::new(c2.x + 12.0 * k, ry, left_w - 24.0 * k, 34.0 * k);
        let hov = st.hovered == Some(Hit::QuickNav(*sec));
        if hov {
            if let Some(p) = round_rect_path(rr.x, rr.y, rr.w, rr.h, 8.0 * k) {
                pm.fill_path(
                    &p,
                    &solid(pal.elevated, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        vector_icons::draw_vector_icon(
            pm,
            sec.icon(),
            rr.x + 16.0 * k,
            rr.y + rr.h / 2.0,
            14.0 * k,
            pal.accent,
            0.96,
        );
        st.text.draw_left(
            pm,
            title,
            rr.x + 34.0 * k,
            rr.y + 12.0 * k,
            12.0 * k,
            rr.w - 46.0 * k,
            pal.text,
            0.98,
        );
        st.text.draw_left(
            pm,
            sub,
            rr.x + 34.0 * k,
            rr.y + 25.0 * k,
            10.5 * k,
            rr.w - 46.0 * k,
            pal.text_muted,
            0.9,
        );
        st.hits.push((rr, Hit::QuickNav(*sec)));
    }

    c2.y + c2.h
}

fn draw_section_workspaces(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
    edits: &mut Vec<(EditId, FRect)>,
) -> f32 {
    if st.ws_idx >= st.draft.workspaces.len() {
        st.ws_idx = 0;
    }
    let left_w = (w * 0.44).max(220.0 * k);

    // Left: Workspace list + actions
    let ws_count = st.draft.workspaces.len().max(1);
    let list_card_h = (96.0 + ws_count as f32 * 36.0).max(240.0) * k;
    draw_card(pm, FRect::new(x, y, left_w, list_card_h), 12.0 * k, k, pal);
    let active_ws_name = st.draft.active_workspace_ref().name.clone();
    st.text.draw_left(
        pm,
        &format!("Your Workspaces (Active: {active_ws_name})"),
        x + 16.0 * k,
        y + 22.0 * k,
        13.0 * k,
        left_w - 32.0 * k,
        pal.text,
        0.98,
    );

    let mut ry = y + 40.0 * k;
    for (idx, ws) in st.draft.workspaces.iter().enumerate() {
        let rr = FRect::new(x + 12.0 * k, ry, left_w - 24.0 * k, 34.0 * k);
        let sel = idx == st.ws_idx;
        let is_active = ws.id == st.draft.active_workspace;
        let hov = st.hovered == Some(Hit::WsRow(idx));
        if sel || hov {
            if let Some(p) = round_rect_path(rr.x, rr.y, rr.w, rr.h, 8.0 * k) {
                pm.fill_path(
                    &p,
                    &solid(if sel { pal.elevated } else { pal.bg }, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                if sel {
                    pm.stroke_path(
                        &p,
                        &solid(pal.accent, 0.85),
                        &Stroke {
                            width: 1.2 * k,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        let ico = ws.icon.as_deref().unwrap_or("workspace");
        let wcol = ws
            .accent
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(pal.accent);
        vector_icons::draw_vector_icon(
            pm,
            ico,
            rr.x + 16.0 * k,
            rr.y + 17.0 * k,
            14.0 * k,
            wcol,
            0.98,
        );
        st.text.draw_left(
            pm,
            &ws.name,
            rr.x + 32.0 * k,
            rr.y + 17.0 * k,
            12.5 * k,
            rr.w - 108.0 * k,
            pal.text,
            0.98,
        );
        let meta = if is_active {
            format!("Active • {}", ws.slices.len())
        } else {
            format!("{} slices", ws.slices.len())
        };
        st.text.draw_left(
            pm,
            &meta,
            rr.x + rr.w - 78.0 * k,
            rr.y + 17.0 * k,
            10.5 * k,
            72.0 * k,
            if is_active {
                pal.accent
            } else {
                pal.text_muted
            },
            0.94,
        );
        st.hits.push((rr, Hit::WsRow(idx)));
        ry += 36.0 * k;
    }

    let b_new = FRect::new(
        x + 12.0 * k,
        y + list_card_h - 40.0 * k,
        (left_w - 40.0 * k) / 3.0,
        28.0 * k,
    );
    let b_dup = FRect::new(b_new.x + b_new.w + 8.0 * k, b_new.y, b_new.w, 28.0 * k);
    let b_del = FRect::new(b_dup.x + b_dup.w + 8.0 * k, b_new.y, b_new.w, 28.0 * k);
    draw_button(
        pm,
        &mut st.text,
        b_new,
        "+ New",
        true,
        false,
        st.hovered == Some(Hit::WsNew),
        false,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_dup,
        "Duplicate",
        false,
        false,
        st.hovered == Some(Hit::WsDup),
        false,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_del,
        "Delete",
        false,
        true,
        st.hovered == Some(Hit::WsDel),
        st.draft.workspaces.len() <= 1,
        k,
        pal,
    );
    st.hits.push((b_new, Hit::WsNew));
    st.hits.push((b_dup, Hit::WsDup));
    st.hits.push((b_del, Hit::WsDel));

    // Left bottom: Selected workspace properties
    let prop_y = y + list_card_h + 12.0 * k;
    let prop_h = 222.0 * k;
    draw_card(pm, FRect::new(x, prop_y, left_w, prop_h), 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Workspace Details",
        x + 16.0 * k,
        prop_y + 22.0 * k,
        13.5 * k,
        left_w - 32.0 * k,
        pal.text,
        0.98,
    );

    st.text.draw_left(
        pm,
        "Name",
        x + 16.0 * k,
        prop_y + 52.0 * k,
        11.5 * k,
        80.0 * k,
        pal.text_dim,
        0.95,
    );
    let name_r = FRect::new(
        x + 90.0 * k,
        prop_y + 38.0 * k,
        left_w - 106.0 * k,
        28.0 * k,
    );
    draw_input_box(pm, name_r, 6.0 * k, false, k, pal);
    edits.push((EditId::WsName, name_r));

    st.text.draw_left(
        pm,
        "Hotkey",
        x + 16.0 * k,
        prop_y + 88.0 * k,
        11.5 * k,
        80.0 * k,
        pal.text_dim,
        0.95,
    );
    let hk_r = FRect::new(
        x + 90.0 * k,
        prop_y + 74.0 * k,
        left_w - 234.0 * k,
        28.0 * k,
    );
    let rec = st.recording == Some(RecordTarget::WorkspaceHotkey);
    draw_input_box(pm, hk_r, 6.0 * k, rec, k, pal);
    if rec {
        let prompt = if st.recording_modifiers.is_empty() {
            "Press keys... (Esc)"
        } else {
            &st.recording_modifiers
        };
        st.text.draw_left(
            pm,
            prompt,
            hk_r.x + 10.0 * k,
            hk_r.y + hk_r.h / 2.0,
            11.5 * k,
            hk_r.w - 16.0 * k,
            pal.accent,
            0.98,
        );
    } else {
        edits.push((EditId::WsHotkey, hk_r));
    }
    let hk_rec = FRect::new(hk_r.x + hk_r.w + 6.0 * k, hk_r.y, 68.0 * k, 28.0 * k);
    let hk_clr = FRect::new(hk_rec.x + hk_rec.w + 4.0 * k, hk_r.y, 48.0 * k, 28.0 * k);
    let rec_lbl = if rec { "Cancel" } else { "Record" };
    draw_button(
        pm,
        &mut st.text,
        hk_rec,
        rec_lbl,
        st.recording == Some(RecordTarget::WorkspaceHotkey),
        false,
        st.hovered == Some(Hit::WsRecordHotkey),
        false,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        hk_clr,
        "Clear",
        false,
        false,
        st.hovered == Some(Hit::WsClearHotkey),
        st.draft.workspaces[st.ws_idx].hotkey.is_none(),
        k,
        pal,
    );
    st.hits.push((hk_rec, Hit::WsRecordHotkey));
    st.hits.push((hk_clr, Hit::WsClearHotkey));

    st.text.draw_left(
        pm,
        "Accent",
        x + 16.0 * k,
        prop_y + 124.0 * k,
        11.5 * k,
        80.0 * k,
        pal.text_dim,
        0.95,
    );
    let ac_r = FRect::new(
        x + 90.0 * k,
        prop_y + 110.0 * k,
        left_w - 186.0 * k,
        28.0 * k,
    );
    draw_input_box(pm, ac_r, 6.0 * k, false, k, pal);
    edits.push((EditId::WsAccent, ac_r));
    let ac_clr = FRect::new(ac_r.x + ac_r.w + 6.0 * k, ac_r.y, 74.0 * k, 28.0 * k);
    draw_button(
        pm,
        &mut st.text,
        ac_clr,
        "Global",
        false,
        false,
        st.hovered == Some(Hit::WsAccentClear),
        false,
        k,
        pal,
    );
    st.hits.push((ac_clr, Hit::WsAccentClear));

    st.text.draw_left(
        pm,
        "Workspace Icon",
        x + 16.0 * k,
        prop_y + 158.0 * k,
        11.5 * k,
        120.0 * k,
        pal.text_dim,
        0.95,
    );
    let ws_icons = [
        "home",
        "gamepad",
        "code",
        "media",
        "workspace",
        "star",
        "bolt",
        "terminal",
    ];
    let cur_ico = st.draft.workspaces[st.ws_idx]
        .icon
        .as_deref()
        .unwrap_or("workspace");
    for (i, ico) in ws_icons.iter().enumerate() {
        let ir = FRect::new(
            x + 16.0 * k + i as f32 * 34.0 * k,
            prop_y + 176.0 * k,
            28.0 * k,
            28.0 * k,
        );
        let active = cur_ico == *ico;
        let hov = st.hovered == Some(Hit::WsIconChoice(i));
        if let Some(p) = round_rect_path(ir.x, ir.y, ir.w, ir.h, 6.0 * k) {
            pm.fill_path(
                &p,
                &solid(
                    if active {
                        pal.accent
                    } else if hov {
                        pal.elevated
                    } else {
                        pal.bg
                    },
                    1.0,
                ),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        let fg = if active {
            readable_foreground(pal.accent)
        } else {
            pal.text_dim
        };
        vector_icons::draw_vector_icon(
            pm,
            ico,
            ir.x + 14.0 * k,
            ir.y + 14.0 * k,
            15.0 * k,
            fg,
            0.96,
        );
        st.hits.push((ir, Hit::WsIconChoice(i)));
    }

    prop_y + prop_h
}

fn draw_section_slices(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
    edits: &mut Vec<(EditId, FRect)>,
) -> f32 {
    if st.ws_idx >= st.draft.workspaces.len() {
        st.ws_idx = 0;
    }
    let list_w = (w * 0.38).max(220.0 * k);
    let ed_x = x + list_w + 16.0 * k;
    let ed_w = w - list_w - 16.0 * k;
    let card_h = if st.icon_picker_open {
        576.0 * k
    } else {
        432.0 * k
    };

    // Left: Slice list with breadcrumb & drag-and-drop reordering
    draw_card(pm, FRect::new(x, y, list_w, card_h), 12.0 * k, k, pal);
    let ws_name = st.draft.workspaces[st.ws_idx].name.clone();
    if st.folder_path.is_empty() {
        let multi_ws = st.draft.workspaces.len() > 1;
        let title_w = if multi_ws {
            list_w - 84.0 * k
        } else {
            list_w - 28.0 * k
        };
        st.text.draw_left(
            pm,
            &format!("{ws_name} Slices"),
            x + 14.0 * k,
            y + 20.0 * k,
            12.5 * k,
            title_w,
            pal.text,
            0.98,
        );
        if multi_ws {
            let b_prev = FRect::new(x + list_w - 66.0 * k, y + 9.0 * k, 26.0 * k, 22.0 * k);
            let b_next = FRect::new(x + list_w - 36.0 * k, y + 9.0 * k, 26.0 * k, 22.0 * k);
            draw_button(
                pm,
                &mut st.text,
                b_prev,
                "<",
                false,
                false,
                st.hovered == Some(Hit::SlicePrevWs),
                false,
                k,
                pal,
            );
            draw_button(
                pm,
                &mut st.text,
                b_next,
                ">",
                false,
                false,
                st.hovered == Some(Hit::SliceNextWs),
                false,
                k,
                pal,
            );
            st.hits.push((b_prev, Hit::SlicePrevWs));
            st.hits.push((b_next, Hit::SliceNextWs));
        }
    } else {
        let back_r = FRect::new(x + 10.0 * k, y + 9.0 * k, 58.0 * k, 24.0 * k);
        let root_r = FRect::new(x + 72.0 * k, y + 9.0 * k, 48.0 * k, 24.0 * k);
        draw_button(
            pm,
            &mut st.text,
            back_r,
            "< Back",
            false,
            false,
            st.hovered == Some(Hit::SliceFolderBack),
            false,
            k,
            pal,
        );
        draw_button(
            pm,
            &mut st.text,
            root_r,
            "Root",
            false,
            false,
            st.hovered == Some(Hit::SliceBreadcrumb(0)),
            false,
            k,
            pal,
        );
        st.hits.push((back_r, Hit::SliceFolderBack));
        st.hits.push((root_r, Hit::SliceBreadcrumb(0)));
        let crumb =
            folder_breadcrumb_label(&st.draft.workspaces[st.ws_idx].slices, &st.folder_path);
        st.text.draw_left(
            pm,
            &format!("{crumb} ({})", current_slices(st).len()),
            x + 126.0 * k,
            y + 21.0 * k,
            11.5 * k,
            list_w - 134.0 * k,
            pal.accent,
            0.98,
        );
    }

    let slices_snapshot: Vec<(String, bool, usize)> = current_slices(st)
        .iter()
        .enumerate()
        .map(|(i, s)| (s.label.clone(), s.action == Action::Folder, i))
        .collect();
    let max_visible_rows = (((card_h - 144.0 * k) / (34.0 * k)).floor().max(4.0)) as usize;
    if slices_snapshot.len() <= max_visible_rows {
        st.slice_scroll = 0;
    } else {
        st.slice_scroll = st
            .slice_scroll
            .min(slices_snapshot.len().saturating_sub(max_visible_rows));
    }
    let mut ry = y + 40.0 * k;
    for (label, is_folder, idx) in slices_snapshot
        .iter()
        .skip(st.slice_scroll)
        .take(max_visible_rows)
    {
        let rr = FRect::new(x + 10.0 * k, ry, list_w - 20.0 * k, 32.0 * k);
        st.slice_row_rects.push(rr);
        let sel = *idx == st.slice_idx;
        let hov = st.hovered == Some(Hit::SliceRow(*idx));
        if sel || hov {
            if let Some(p) = round_rect_path(rr.x, rr.y, rr.w, rr.h, 7.0 * k) {
                pm.fill_path(
                    &p,
                    &solid(if sel { pal.elevated } else { pal.bg }, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                if sel {
                    pm.stroke_path(
                        &p,
                        &solid(pal.accent, 0.85),
                        &Stroke {
                            width: 1.2 * k,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        // Drag handle dots
        st.text.draw_left(
            pm,
            "::",
            rr.x + 7.0 * k,
            rr.y + 16.0 * k,
            11.0 * k,
            16.0 * k,
            pal.text_muted,
            0.85,
        );
        st.text.draw_left(
            pm,
            label,
            rr.x + 22.0 * k,
            rr.y + 16.0 * k,
            12.0 * k,
            rr.w - (if *is_folder { 84.0 * k } else { 30.0 * k }),
            pal.text,
            0.98,
        );
        st.hits.push((rr, Hit::SliceRow(*idx)));
        if *is_folder {
            let open_r = FRect::new(rr.x + rr.w - 58.0 * k, rr.y + 4.0 * k, 52.0 * k, 24.0 * k);
            draw_button(
                pm,
                &mut st.text,
                open_r,
                "Open >",
                false,
                false,
                st.hovered == Some(Hit::SliceEnterFolder(*idx)),
                false,
                k,
                pal,
            );
            st.hits.push((open_r, Hit::SliceEnterFolder(*idx)));
        }
        ry += 34.0 * k;
    }
    if slices_snapshot.len() > max_visible_rows {
        let py = y + card_h - 102.0 * k;
        let b_prev = FRect::new(x + 10.0 * k, py, 56.0 * k, 22.0 * k);
        let b_next = FRect::new(x + list_w - 66.0 * k, py, 56.0 * k, 22.0 * k);
        draw_button(
            pm,
            &mut st.text,
            b_prev,
            "< Prev",
            false,
            false,
            st.hovered == Some(Hit::SlicesPrevPage),
            st.slice_scroll == 0,
            k,
            pal,
        );
        draw_button(
            pm,
            &mut st.text,
            b_next,
            "Next >",
            false,
            false,
            st.hovered == Some(Hit::SlicesNextPage),
            st.slice_scroll + max_visible_rows >= slices_snapshot.len(),
            k,
            pal,
        );
        st.text.draw(
            pm,
            &format!(
                "{}-{} of {}",
                st.slice_scroll + 1,
                (st.slice_scroll + max_visible_rows).min(slices_snapshot.len()),
                slices_snapshot.len()
            ),
            x + list_w * 0.5,
            py + 11.0 * k,
            10.5 * k,
            list_w - 136.0 * k,
            pal.text_muted,
            0.92,
        );
        st.hits.push((b_prev, Hit::SlicesPrevPage));
        st.hits.push((b_next, Hit::SlicesNextPage));
    }

    // Drag insertion indicator
    if let Some((_, _, target_idx)) = st.drag_slice {
        let local_target = target_idx.saturating_sub(st.slice_scroll);
        if let Some(tr) = st
            .slice_row_rects
            .get(local_target.min(st.slice_row_rects.len().saturating_sub(1)))
        {
            let iy = if local_target >= st.slice_row_rects.len() {
                tr.y + tr.h
            } else {
                tr.y
            };
            if let Some(line) = tiny_skia::Rect::from_xywh(tr.x, iy - 1.0, tr.w, 2.5 * k) {
                pm.fill_rect(line, &solid(pal.accent, 1.0), Transform::identity(), None);
            }
        }
    }

    // List action buttons
    let by1 = y + card_h - 72.0 * k;
    let by2 = y + card_h - 38.0 * k;
    let bw2 = (list_w - 30.0 * k) / 2.0;
    let b_add = FRect::new(x + 10.0 * k, by1, bw2, 28.0 * k);
    let b_fld = FRect::new(b_add.x + bw2 + 8.0 * k, by1, bw2, 28.0 * k);
    let b_up = FRect::new(x + 10.0 * k, by2, 54.0 * k, 28.0 * k);
    let b_dn = FRect::new(x + 70.0 * k, by2, 54.0 * k, 28.0 * k);
    let b_del = FRect::new(x + list_w - 84.0 * k, by2, 74.0 * k, 28.0 * k);
    let full = slices_snapshot.len() >= 12;
    draw_button(
        pm,
        &mut st.text,
        b_add,
        "+ Slice",
        true,
        false,
        st.hovered == Some(Hit::SliceAdd),
        full,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_fld,
        "+ Folder",
        false,
        false,
        st.hovered == Some(Hit::SliceAddFolder),
        full || st.folder_path.len() >= 4,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_up,
        "Up",
        false,
        false,
        st.hovered == Some(Hit::SliceUp),
        st.slice_idx == 0,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_dn,
        "Down",
        false,
        false,
        st.hovered == Some(Hit::SliceDown),
        st.slice_idx + 1 >= slices_snapshot.len(),
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_del,
        "Remove",
        false,
        true,
        st.hovered == Some(Hit::SliceDel),
        slices_snapshot.len() <= 1,
        k,
        pal,
    );
    st.hits.push((b_add, Hit::SliceAdd));
    st.hits.push((b_fld, Hit::SliceAddFolder));
    st.hits.push((b_up, Hit::SliceUp));
    st.hits.push((b_dn, Hit::SliceDown));
    st.hits.push((b_del, Hit::SliceDel));

    // Right: Selected Slice Editor
    draw_card(pm, FRect::new(ed_x, y, ed_w, card_h), 12.0 * k, k, pal);
    let Some(sl) = current_slice(st).cloned() else {
        st.text.draw_left(
            pm,
            "Select a slice to edit",
            ed_x + 20.0 * k,
            y + 36.0 * k,
            13.0 * k,
            ed_w - 40.0 * k,
            pal.text_muted,
            0.9,
        );
        return y + card_h;
    };

    st.text.draw_left(
        pm,
        "Edit Tile",
        ed_x + 16.0 * k,
        y + 22.0 * k,
        14.0 * k,
        ed_w - 32.0 * k,
        pal.text,
        0.98,
    );

    // Label & Description
    st.text.draw_left(
        pm,
        "Label",
        ed_x + 16.0 * k,
        y + 52.0 * k,
        11.5 * k,
        90.0 * k,
        pal.text_dim,
        0.95,
    );
    let lbl_r = FRect::new(ed_x + 104.0 * k, y + 38.0 * k, ed_w - 120.0 * k, 28.0 * k);
    draw_input_box(pm, lbl_r, 6.0 * k, false, k, pal);
    edits.push((EditId::SliceLabel, lbl_r));

    st.text.draw_left(
        pm,
        "Subtitle",
        ed_x + 16.0 * k,
        y + 86.0 * k,
        11.5 * k,
        90.0 * k,
        pal.text_dim,
        0.95,
    );
    let desc_r = FRect::new(ed_x + 104.0 * k, y + 72.0 * k, ed_w - 120.0 * k, 28.0 * k);
    draw_input_box(pm, desc_r, 6.0 * k, false, k, pal);
    edits.push((EditId::SliceDesc, desc_r));

    // Action Type segmented pills
    st.text.draw_left(
        pm,
        "Action Type",
        ed_x + 16.0 * k,
        y + 120.0 * k,
        11.5 * k,
        120.0 * k,
        pal.text_dim,
        0.95,
    );
    let type_idx = match &sl.action {
        Action::Shortcut { .. } => 0,
        Action::Launch { .. } | Action::Command { .. } | Action::LegacyCommand { .. } => 1,
        Action::OpenTarget { .. } => 2,
        Action::Url { .. } => 3,
        Action::Folder => 4,
        Action::SwitchWorkspace { .. } => 5,
        Action::WorkspacePicker => 6,
        Action::UnsupportedLegacy { .. } => 0,
    };
    let type_r = FRect::new(ed_x + 16.0 * k, y + 134.0 * k, ed_w - 32.0 * k, 30.0 * k);
    let types = ["Keys", "App", "File", "URL", "Folder", "Space", "Picker"];
    let hov_t = types.iter().enumerate().find_map(|(i, _)| {
        if st.hovered == Some(Hit::SliceActionType(i)) {
            Some(i)
        } else {
            None
        }
    });
    draw_segmented(pm, &mut st.text, type_r, &types, type_idx, hov_t, k, pal);
    let tw = type_r.w / types.len() as f32;
    for i in 0..types.len() {
        st.hits.push((
            FRect::new(type_r.x + i as f32 * tw, type_r.y, tw, type_r.h),
            Hit::SliceActionType(i),
        ));
    }

    // Dynamic Action fields
    let fy = y + 178.0 * k;
    match &sl.action {
        Action::Shortcut { .. } => {
            st.text.draw_left(
                pm,
                "Shortcut",
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let tr = FRect::new(ed_x + 104.0 * k, fy, ed_w - 252.0 * k, 28.0 * k);
            let rec = st.recording == Some(RecordTarget::SliceShortcut);
            draw_input_box(pm, tr, 6.0 * k, rec, k, pal);
            if rec {
                let prompt = if st.recording_modifiers.is_empty() {
                    "Press keys... (Esc cancels)"
                } else {
                    &st.recording_modifiers
                };
                st.text.draw_left(
                    pm,
                    prompt,
                    tr.x + 10.0 * k,
                    tr.y + tr.h / 2.0,
                    11.5 * k,
                    tr.w - 16.0 * k,
                    pal.accent,
                    0.98,
                );
            } else {
                edits.push((EditId::SliceTarget, tr));
            }
            let rec_b = FRect::new(tr.x + tr.w + 6.0 * k, fy, 74.0 * k, 28.0 * k);
            let clr_b = FRect::new(rec_b.x + rec_b.w + 4.0 * k, fy, 50.0 * k, 28.0 * k);
            draw_button(
                pm,
                &mut st.text,
                rec_b,
                if rec { "Cancel" } else { "Record" },
                rec,
                false,
                st.hovered == Some(Hit::SliceRecordShortcut),
                false,
                k,
                pal,
            );
            draw_button(
                pm,
                &mut st.text,
                clr_b,
                "Clear",
                false,
                false,
                st.hovered == Some(Hit::SliceClearHotkey),
                false,
                k,
                pal,
            );
            st.hits.push((rec_b, Hit::SliceRecordShortcut));
            st.hits.push((clr_b, Hit::SliceClearHotkey));
            let hint_txt = if rec {
                "Press key combo (e.g. Ctrl+Shift+K). Windows reserves Ctrl+Shift+Esc (type manually)."
            } else {
                "Click Record to capture a combo, or type directly (e.g. ctrl+shift+k)."
            };
            st.text.draw_left(
                pm,
                hint_txt,
                ed_x + 16.0 * k,
                fy + 42.0 * k,
                10.5 * k,
                ed_w - 32.0 * k,
                if rec { pal.accent } else { pal.text_muted },
                0.94,
            );
        }
        Action::Launch { .. } | Action::Command { .. } | Action::LegacyCommand { .. } => {
            st.text.draw_left(
                pm,
                "Program",
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let tr = FRect::new(ed_x + 104.0 * k, fy, ed_w - 208.0 * k, 28.0 * k);
            draw_input_box(pm, tr, 6.0 * k, false, k, pal);
            edits.push((EditId::SliceTarget, tr));
            let br = FRect::new(tr.x + tr.w + 8.0 * k, fy, 80.0 * k, 28.0 * k);
            draw_button(
                pm,
                &mut st.text,
                br,
                "Browse...",
                false,
                false,
                st.hovered == Some(Hit::SliceBrowseExe),
                false,
                k,
                pal,
            );
            st.hits.push((br, Hit::SliceBrowseExe));

            st.text.draw_left(
                pm,
                "Arguments",
                ed_x + 16.0 * k,
                fy + 50.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let ar = FRect::new(ed_x + 104.0 * k, fy + 36.0 * k, ed_w - 120.0 * k, 28.0 * k);
            draw_input_box(pm, ar, 6.0 * k, false, k, pal);
            edits.push((EditId::SliceArgs, ar));

            st.text.draw_left(
                pm,
                "Work Dir",
                ed_x + 16.0 * k,
                fy + 86.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let wr = FRect::new(ed_x + 104.0 * k, fy + 72.0 * k, ed_w - 120.0 * k, 28.0 * k);
            draw_input_box(pm, wr, 6.0 * k, false, k, pal);
            edits.push((EditId::SliceWorkDir, wr));
        }
        Action::OpenTarget { .. } => {
            st.text.draw_left(
                pm,
                "File/Folder",
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let tr = FRect::new(ed_x + 104.0 * k, fy, ed_w - 208.0 * k, 28.0 * k);
            draw_input_box(pm, tr, 6.0 * k, false, k, pal);
            edits.push((EditId::SliceTarget, tr));
            let br = FRect::new(tr.x + tr.w + 8.0 * k, fy, 80.0 * k, 28.0 * k);
            draw_button(
                pm,
                &mut st.text,
                br,
                "Browse...",
                false,
                false,
                st.hovered == Some(Hit::SliceBrowseExe),
                false,
                k,
                pal,
            );
            st.hits.push((br, Hit::SliceBrowseExe));
        }
        Action::Url { .. } => {
            st.text.draw_left(
                pm,
                "URL",
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let tr = FRect::new(ed_x + 104.0 * k, fy, ed_w - 120.0 * k, 28.0 * k);
            draw_input_box(pm, tr, 6.0 * k, false, k, pal);
            edits.push((EditId::SliceTarget, tr));
        }
        Action::Folder => {
            let child_count = sl.children.len();
            st.text.draw_left(
                pm,
                &format!("Nested Folder ({child_count} items)"),
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                12.0 * k,
                ed_w - 156.0 * k,
                pal.text_dim,
                0.96,
            );
            let open_btn = FRect::new(ed_x + ed_w - 134.0 * k, fy, 118.0 * k, 28.0 * k);
            draw_button(
                pm,
                &mut st.text,
                open_btn,
                "Open Folder >",
                true,
                false,
                st.hovered == Some(Hit::SliceEnterFolder(st.slice_idx)),
                st.folder_path.len() >= 4,
                k,
                pal,
            );
            st.hits
                .push((open_btn, Hit::SliceEnterFolder(st.slice_idx)));
        }
        Action::SwitchWorkspace { workspace_id } => {
            st.text.draw_left(
                pm,
                "Target Space",
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                88.0 * k,
                pal.text_dim,
                0.95,
            );
            let mut px = ed_x + 104.0 * k;
            for (wi, ws) in st.draft.workspaces.iter().enumerate().take(4) {
                let pw = (st.text.width(&ws.name, 11.0 * k) + 20.0 * k).min(94.0 * k);
                let pr = FRect::new(px, fy, pw, 26.0 * k);
                let act = ws.id == *workspace_id;
                draw_button(
                    pm,
                    &mut st.text,
                    pr,
                    &ws.name,
                    act,
                    false,
                    st.hovered == Some(Hit::SliceWsTarget(wi)),
                    false,
                    k,
                    pal,
                );
                st.hits.push((pr, Hit::SliceWsTarget(wi)));
                px += pw + 6.0 * k;
            }
        }
        Action::WorkspacePicker => {
            st.text.draw_left(
                pm,
                "Opens the radial Workspace Picker to switch contexts from the wheel.",
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                ed_w - 32.0 * k,
                pal.text_dim,
                0.95,
            );
        }
        Action::UnsupportedLegacy { diagnostic, .. } => {
            st.text.draw_left(
                pm,
                diagnostic,
                ed_x + 16.0 * k,
                fy + 14.0 * k,
                11.5 * k,
                ed_w - 32.0 * k,
                pal.danger,
                0.95,
            );
        }
    }

    // Icon Mode & Icon Picker section
    let iy = y + 296.0 * k;
    st.text.draw_left(
        pm,
        "Tile Icon",
        ed_x + 16.0 * k,
        iy + 14.0 * k,
        12.0 * k,
        66.0 * k,
        pal.text_dim,
        0.98,
    );
    let mode_r = FRect::new(ed_x + 84.0 * k, iy, ed_w - 194.0 * k, 28.0 * k);
    let modes = ["Auto", "Native", "Vector", "Custom"];
    let m_idx = match sl.icon_mode {
        IconMode::Auto => 0,
        IconMode::Native => 1,
        IconMode::Vector => 2,
        IconMode::Custom => 3,
    };
    let hov_m = modes.iter().enumerate().find_map(|(i, _)| {
        if st.hovered == Some(Hit::SliceIconMode(i)) {
            Some(i)
        } else {
            None
        }
    });
    draw_segmented(pm, &mut st.text, mode_r, &modes, m_idx, hov_m, k, pal);
    let mw = mode_r.w / 4.0;
    for i in 0..4 {
        st.hits.push((
            FRect::new(mode_r.x + i as f32 * mw, mode_r.y, mw, mode_r.h),
            Hit::SliceIconMode(i),
        ));
    }

    let pick_b = FRect::new(mode_r.x + mode_r.w + 8.0 * k, iy, 88.0 * k, 28.0 * k);
    draw_button(
        pm,
        &mut st.text,
        pick_b,
        if st.icon_picker_open {
            "Hide Picker"
        } else {
            "Icon Picker"
        },
        st.icon_picker_open,
        false,
        st.hovered == Some(Hit::SliceToggleIconPicker),
        false,
        k,
        pal,
    );
    st.hits.push((pick_b, Hit::SliceToggleIconPicker));

    // Icon preview + clear mode feedback strip
    let info_strip = FRect::new(ed_x + 16.0 * k, iy + 36.0 * k, ed_w - 32.0 * k, 44.0 * k);
    if let Some(p) = round_rect_path(
        info_strip.x,
        info_strip.y,
        info_strip.w,
        info_strip.h,
        8.0 * k,
    ) {
        pm.fill_path(
            &p,
            &solid(pal.bg, 0.72),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(pal.border, 0.65),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    let prev_box = FRect::new(
        info_strip.x + 6.0 * k,
        info_strip.y + 5.0 * k,
        34.0 * k,
        34.0 * k,
    );
    if let Some(p) = round_rect_path(prev_box.x, prev_box.y, prev_box.w, prev_box.h, 7.0 * k) {
        pm.fill_path(
            &p,
            &solid(pal.elevated, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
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
    let resolved_preview =
        if st.ws_idx == st.preview_ws_idx && st.folder_path == st.preview_folder_path {
            st.preview_icons.get(st.slice_idx).cloned()
        } else {
            None
        }
        .unwrap_or_else(|| {
            icons::resolve_slice_icons(&[sl.clone()], None, true)
                .into_iter()
                .next()
                .unwrap_or_else(|| {
                    SliceIcon::Vector(vector_icons::smart_vector_icon_for_slice(&sl).into())
                })
        });
    match &resolved_preview {
        SliceIcon::Raster(img) => {
            img.draw_into(
                pm,
                prev_box.x + prev_box.w * 0.5,
                prev_box.y + prev_box.h * 0.5,
                22.0 * k,
                1.0,
            );
        }
        SliceIcon::Vector(name) => {
            vector_icons::draw_vector_icon(
                pm,
                name,
                prev_box.x + prev_box.w * 0.5,
                prev_box.y + prev_box.h * 0.5,
                18.0 * k,
                pal.text,
                0.96,
            );
        }
    }

    let (mode_title, mode_desc, mode_col) = match sl.icon_mode {
        IconMode::Auto => (
            "Auto Mode",
            "Uses app/site icon if found, else vector.",
            pal.text_muted,
        ),
        IconMode::Native => (
            "Native Mode",
            "Extracts EXE icon or website favicon.",
            pal.text_muted,
        ),
        IconMode::Vector => (
            "Vector Mode",
            "Crisp monochrome symbol from library.",
            pal.text_muted,
        ),
        IconMode::Custom => match &sl.icon {
            Some(IconRef::File { path }) => {
                let fname = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("custom file");
                if !path.exists() {
                    (
                        "Custom File Missing",
                        "File not found (check path or pick again).",
                        pal.danger,
                    )
                } else if !matches!(resolved_preview, SliceIcon::Raster(_)) {
                    (
                        "Invalid Custom Icon",
                        "Could not decode file (use PNG, ICO, EXE).",
                        pal.danger,
                    )
                } else {
                    ("Custom Icon Active", fname, pal.text_dim)
                }
            }
            _ => (
                "Custom Mode (No File)",
                "Open Icon Picker -> Custom File... to choose.",
                pal.text_muted,
            ),
        },
    };
    let desc_x = prev_box.x + prev_box.w + 10.0 * k;
    let desc_w = (info_strip.x + info_strip.w - desc_x - 8.0 * k).max(80.0 * k);
    st.text.draw_left(
        pm,
        mode_title,
        desc_x,
        info_strip.y + 14.0 * k,
        11.2 * k,
        desc_w,
        if mode_col == pal.danger {
            pal.danger
        } else {
            pal.text
        },
        0.96,
    );
    st.text.draw_left(
        pm,
        mode_desc,
        desc_x,
        info_strip.y + 30.0 * k,
        10.5 * k,
        desc_w,
        mode_col,
        0.94,
    );

    if st.icon_picker_open {
        // Inline Icon Picker Grid (expandable on demand so Slices fits cleanly at min window height)
        let grid_y = iy + 90.0 * k;
        let sr = FRect::new(ed_x + 16.0 * k, grid_y, ed_w - 144.0 * k, 28.0 * k);
        draw_input_box(pm, sr, 6.0 * k, false, k, pal);
        edits.push((EditId::IconSearch, sr));
        let cf_b = FRect::new(sr.x + sr.w + 8.0 * k, grid_y, 108.0 * k, 28.0 * k);
        draw_button(
            pm,
            &mut st.text,
            cf_b,
            "Custom File...",
            false,
            false,
            st.hovered == Some(Hit::SliceBrowseIconFile),
            false,
            k,
            pal,
        );
        st.hits.push((cf_b, Hit::SliceBrowseIconFile));

        let icons_matched = vector_icons::search_vector_icons(&st.icon_search);
        let cols = ((ed_w - 32.0 * k) / (38.0 * k)).floor().max(6.0) as usize;
        let selected_vec = match &sl.icon {
            Some(IconRef::Builtin { name }) => Some(name.as_str()),
            _ => None,
        };
        for (gi, meta) in icons_matched.iter().take(cols * 3).enumerate() {
            let col = gi % cols;
            let row = gi / cols;
            let gx = ed_x + 16.0 * k + col as f32 * 38.0 * k;
            let gy = grid_y + 36.0 * k + row as f32 * 38.0 * k;
            let ir = FRect::new(gx, gy, 32.0 * k, 32.0 * k);
            let active = selected_vec == Some(meta.id);
            let hov = st.hovered == Some(Hit::SlicePickVectorIcon(gi));
            if let Some(p) = round_rect_path(ir.x, ir.y, ir.w, ir.h, 7.0 * k) {
                pm.fill_path(
                    &p,
                    &solid(
                        if active {
                            pal.accent
                        } else if hov {
                            pal.elevated
                        } else {
                            pal.bg
                        },
                        1.0,
                    ),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                if !active {
                    pm.stroke_path(
                        &p,
                        &solid(pal.border, 0.7),
                        &Stroke {
                            width: 1.0 * k,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
            let fg = if active {
                readable_foreground(pal.accent)
            } else {
                pal.text
            };
            vector_icons::draw_vector_icon(
                pm,
                meta.id,
                ir.x + 16.0 * k,
                ir.y + 16.0 * k,
                17.0 * k,
                fg,
                0.96,
            );
            st.hits.push((ir, Hit::SlicePickVectorIcon(gi)));
        }
    } else {
        // Closed-picker summary row with direct Custom File button & current icon badge
        let sum_y = iy + 38.0 * k;
        let cf_b = FRect::new(ed_x + 16.0 * k, sum_y, 128.0 * k, 28.0 * k);
        draw_button(
            pm,
            &mut st.text,
            cf_b,
            "Custom Icon File...",
            false,
            false,
            st.hovered == Some(Hit::SliceBrowseIconFile),
            false,
            k,
            pal,
        );
        st.hits.push((cf_b, Hit::SliceBrowseIconFile));
        let cur_desc = match &sl.icon {
            Some(IconRef::Builtin { name }) => format!("Current: vector \"{name}\""),
            Some(IconRef::File { path }) => format!(
                "Current: {}",
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("custom icon")
            ),
            _ => "Current: automatic from action / executable".to_string(),
        };
        st.text.draw_left(
            pm,
            &cur_desc,
            cf_b.x + cf_b.w + 12.0 * k,
            sum_y + 14.0 * k,
            11.0 * k,
            ed_w - cf_b.w - 44.0 * k,
            pal.text_muted,
            0.92,
        );
    }

    y + card_h
}

fn draw_section_appearance(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
    edits: &mut Vec<(EditId, FRect)>,
) -> f32 {
    let left_w = (w * 0.56).max(320.0 * k);

    // Card 1: Theme & Accent
    let c1 = FRect::new(x, y, left_w, 174.0 * k);
    draw_card(pm, c1, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Theme & Accent Color",
        c1.x + 16.0 * k,
        c1.y + 22.0 * k,
        13.5 * k,
        left_w - 32.0 * k,
        pal.text,
        0.98,
    );
    let tw = (left_w - 42.0 * k) / 3.0;
    for (i, (id, label, hex)) in THEME_PRESETS.iter().enumerate() {
        let col = i % 3;
        let row = i / 3;
        let tr = FRect::new(
            c1.x + 16.0 * k + col as f32 * (tw + 5.0 * k),
            c1.y + 40.0 * k + row as f32 * 34.0 * k,
            tw,
            28.0 * k,
        );
        let active = st.draft.settings.theme.eq_ignore_ascii_case(id);
        let hov = st.hovered == Some(Hit::ThemeCard(i));
        if let Some(p) = round_rect_path(tr.x, tr.y, tr.w, tr.h, 7.0 * k) {
            pm.fill_path(
                &p,
                &solid(if active { pal.elevated } else { pal.bg }, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(if active { pal.accent } else { pal.border }, 0.9),
                &Stroke {
                    width: if active { 1.4 } else { 1.0 } * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        if let Some(rgb) = parse_hex_rgb(hex) {
            if let Some(dot) =
                tiny_skia::PathBuilder::from_circle(tr.x + 14.0 * k, tr.y + 14.0 * k, 5.0 * k)
            {
                pm.fill_path(
                    &dot,
                    &solid(rgb, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        st.text.draw_left(
            pm,
            label,
            tr.x + 24.0 * k,
            tr.y + 14.0 * k,
            11.0 * k,
            tr.w - 28.0 * k,
            if hov || active {
                pal.text
            } else {
                pal.text_dim
            },
            0.96,
        );
        st.hits.push((tr, Hit::ThemeCard(i)));
    }

    let swatches = [
        "#2563EB", "#0A84FF", "#5E5CE6", "#FF375F", "#30D158", "#FF9F0A", "#FFFFFF",
    ];
    for (i, hex) in swatches.iter().enumerate() {
        if let Some(rgb) = parse_hex_rgb(hex) {
            let cx = c1.x + 28.0 * k + i as f32 * 30.0 * k;
            let cy = c1.y + 136.0 * k;
            let sel = st.draft.settings.accent.eq_ignore_ascii_case(hex);
            let sr = FRect::new(cx - 12.0 * k, cy - 12.0 * k, 24.0 * k, 24.0 * k);
            draw_color_swatch(
                pm,
                cx,
                cy,
                9.5 * k,
                rgb,
                sel,
                st.hovered == Some(Hit::AccentSwatch(i)),
                k,
                pal,
            );
            st.hits.push((sr, Hit::AccentSwatch(i)));
        }
    }
    let hex_r = FRect::new(
        c1.x + left_w - 104.0 * k,
        c1.y + 122.0 * k,
        88.0 * k,
        28.0 * k,
    );
    draw_input_box(pm, hex_r, 6.0 * k, false, k, pal);
    edits.push((EditId::AccentHex, hex_r));

    // Card 2: Sliders
    let c2_y = y + 186.0 * k;
    let c2 = FRect::new(x, c2_y, left_w, 358.0 * k);
    draw_card(pm, c2, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Wheel Geometry & Motion",
        c2.x + 16.0 * k,
        c2.y + 22.0 * k,
        13.5 * k,
        left_w - 32.0 * k,
        pal.text,
        0.98,
    );
    let sliders = [
        (
            SliderKind::WheelSize,
            "Wheel Size",
            format!("{:.0} px", st.draft.settings.size),
            (st.draft.settings.size - 240.0) / 400.0,
        ),
        (
            SliderKind::TileSize,
            "Tile Size",
            format!("{:.0} px", st.draft.settings.icon_size),
            (st.draft.settings.icon_size - 24.0) / 72.0,
        ),
        (
            SliderKind::TileSpacing,
            "Tile Spacing",
            format!("{:.0} px", st.draft.settings.tile_spacing),
            st.draft.settings.tile_spacing / 48.0,
        ),
        (
            SliderKind::InnerRatio,
            "Inner Hub Zone",
            format!("{:.0}%", st.draft.settings.inner_ratio * 100.0),
            (st.draft.settings.inner_ratio - 0.25) / 0.35,
        ),
        (
            SliderKind::Opacity,
            "Surface Opacity",
            format!("{:.0}%", st.draft.settings.opacity * 100.0),
            (st.draft.settings.opacity - 0.10) / 0.80,
        ),
        (
            SliderKind::BlurRadius,
            "Blur Radius",
            format!("{:.0} px", st.draft.settings.blur_radius),
            st.draft.settings.blur_radius / 24.0,
        ),
        (
            SliderKind::FontSize,
            "Label Font",
            format!("{:.0} px", st.draft.settings.font_size),
            (st.draft.settings.font_size - 10.0) / 14.0,
        ),
        (
            SliderKind::AnimOpen,
            "Open Animation",
            format!("{} ms", st.draft.settings.anim_open_ms),
            st.draft.settings.anim_open_ms as f32 / 600.0,
        ),
        (
            SliderKind::AnimClose,
            "Close Animation",
            format!("{} ms", st.draft.settings.anim_close_ms),
            st.draft.settings.anim_close_ms as f32 / 600.0,
        ),
    ];
    for (i, (kind, lbl, val, frac)) in sliders.iter().enumerate() {
        let sy = c2.y + 44.0 * k + i as f32 * 34.0 * k;
        st.text.draw_left(
            pm,
            lbl,
            c2.x + 16.0 * k,
            sy + 12.0 * k,
            11.5 * k,
            118.0 * k,
            pal.text_dim,
            0.96,
        );
        let sr = FRect::new(c2.x + 136.0 * k, sy + 2.0 * k, left_w - 210.0 * k, 22.0 * k);
        draw_slider(
            pm,
            sr,
            *frac,
            st.hovered == Some(Hit::Slider(*kind)),
            k,
            pal,
        );
        st.hits.push((sr, Hit::Slider(*kind)));
        st.text.draw_left(
            pm,
            val,
            c2.x + left_w - 64.0 * k,
            sy + 12.0 * k,
            11.0 * k,
            54.0 * k,
            pal.text,
            0.95,
        );
    }

    // Live Wheel Preview beside Cards 1 & 2 (scrolls with them so Card 3 is never overlapped)
    let right_x = x + left_w + 16.0 * k;
    let right_w = (w - left_w - 16.0 * k).max(180.0 * k);
    draw_live_preview_card(st, pm, FRect::new(right_x, y, right_w, 544.0 * k), k, pal);

    // Card 3: Toggles & Center Hub Action
    let c3_y = c2_y + 370.0 * k;
    let c3 = FRect::new(x, c3_y, w, 198.0 * k);
    draw_card(pm, c3, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Labels, Motion & Center Hub",
        c3.x + 16.0 * k,
        c3.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );
    let toggles = [
        (
            "Show Icons",
            st.draft.settings.show_icons,
            Hit::ToggleShowIcons,
        ),
        (
            "Show Labels",
            st.draft.settings.show_labels,
            Hit::ToggleShowLabels,
        ),
        (
            "Always Show Labels",
            st.draft.settings.always_show_labels,
            Hit::ToggleAlwaysLabels,
        ),
        (
            "Reduced Motion",
            st.draft.settings.reduced_motion,
            Hit::ToggleReducedMotion,
        ),
    ];
    let col_w = (w - 48.0 * k) / 2.0;
    for (i, (lbl, on, hit)) in toggles.iter().enumerate() {
        let tx = c3.x + 16.0 * k + (i % 2) as f32 * (col_w + 16.0 * k);
        let ty = c3.y + 44.0 * k + (i / 2) as f32 * 34.0 * k;
        st.text.draw_left(
            pm,
            lbl,
            tx,
            ty + 11.0 * k,
            12.0 * k,
            col_w - 54.0 * k,
            pal.text_dim,
            0.96,
        );
        let tr = FRect::new(tx + col_w - 44.0 * k, ty, 40.0 * k, 22.0 * k);
        draw_toggle(pm, tr, *on, st.hovered == Some(*hit), k, pal);
        st.hits.push((tr, *hit));
    }

    st.text.draw_left(
        pm,
        "Center Hub Action",
        c3.x + 16.0 * k,
        c3.y + 126.0 * k,
        12.0 * k,
        130.0 * k,
        pal.text_dim,
        0.96,
    );
    let ck_r = FRect::new(c3.x + 150.0 * k, c3.y + 114.0 * k, w - 166.0 * k, 28.0 * k);
    let ck_labels = ["Cancel", "None", "Spaces", "Shortcut", "App", "URL"];
    let ck_idx = match &st.draft.settings.center_action {
        CenterAction::Cancel => 0,
        CenterAction::None => 1,
        CenterAction::WorkspacePicker => 2,
        CenterAction::Shortcut { .. } => 3,
        CenterAction::Launch { .. } | CenterAction::OpenTarget { .. } => 4,
        CenterAction::Url { .. } => 5,
    };
    let hov_c = ck_labels.iter().enumerate().find_map(|(i, _)| {
        if st.hovered == Some(Hit::CenterActionKind(i)) {
            Some(i)
        } else {
            None
        }
    });
    draw_segmented(pm, &mut st.text, ck_r, &ck_labels, ck_idx, hov_c, k, pal);
    let ckw = ck_r.w / ck_labels.len() as f32;
    for i in 0..ck_labels.len() {
        st.hits.push((
            FRect::new(ck_r.x + i as f32 * ckw, ck_r.y, ckw, ck_r.h),
            Hit::CenterActionKind(i),
        ));
    }
    if matches!(
        st.draft.settings.center_action,
        CenterAction::Shortcut { .. }
            | CenterAction::Launch { .. }
            | CenterAction::OpenTarget { .. }
            | CenterAction::Url { .. }
    ) {
        let ctr = FRect::new(c3.x + 150.0 * k, c3.y + 152.0 * k, w - 256.0 * k, 28.0 * k);
        let rec_ctr = st.recording == Some(RecordTarget::CenterShortcut);
        draw_input_box(pm, ctr, 6.0 * k, rec_ctr, k, pal);
        if rec_ctr {
            let prompt = if st.recording_modifiers.is_empty() {
                "Press shortcut keys... (Esc to cancel)"
            } else {
                &st.recording_modifiers
            };
            st.text.draw_left(
                pm,
                prompt,
                ctr.x + 10.0 * k,
                ctr.y + ctr.h / 2.0,
                11.5 * k,
                ctr.w - 16.0 * k,
                pal.accent,
                0.98,
            );
        } else {
            edits.push((EditId::CenterTarget, ctr));
        }
        if matches!(
            st.draft.settings.center_action,
            CenterAction::Shortcut { .. }
        ) {
            let rb = FRect::new(ctr.x + ctr.w + 8.0 * k, ctr.y, 82.0 * k, 28.0 * k);
            draw_button(
                pm,
                &mut st.text,
                rb,
                if rec_ctr { "Cancel" } else { "Record" },
                rec_ctr,
                false,
                st.hovered == Some(Hit::CenterRecordShortcut),
                false,
                k,
                pal,
            );
            st.hits.push((rb, Hit::CenterRecordShortcut));
        } else if matches!(
            st.draft.settings.center_action,
            CenterAction::Launch { .. } | CenterAction::OpenTarget { .. }
        ) {
            let bb = FRect::new(ctr.x + ctr.w + 8.0 * k, ctr.y, 82.0 * k, 28.0 * k);
            draw_button(
                pm,
                &mut st.text,
                bb,
                "Browse...",
                false,
                false,
                st.hovered == Some(Hit::CenterBrowseExe),
                false,
                k,
                pal,
            );
            st.hits.push((bb, Hit::CenterBrowseExe));
        }
    }

    c3_y + 198.0 * k
}

fn info_help_text(topic: InfoTopic) -> &'static str {
    match topic {
        InfoTopic::CustomTrigger => {
            "Supported: Middle Mouse Button (all mice), Back (XButton1), Forward (XButton2), or a keyboard hotkey. Bare Left/Right click and Scroll Wheel are not offered because they interfere with normal dragging, context menus, and scrolling."
        }
        InfoTopic::HoldMs => {
            "How long you must hold the mouse button before the wheel appears. Short clicks pass through normally."
        }
        InfoTopic::FlickPx => {
            "How far you must move the mouse before Orvyn recognizes your selection."
        }
        InfoTopic::FullscreenPolicy => {
            "Choose whether Orvyn should appear while a game or fullscreen application is active."
        }
        InfoTopic::AllowInjected => {
            "Allow mouse events generated by macros, remote desktop tools or other software."
        }
    }
}

fn draw_info_help_box(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    msg: &str,
    k: f32,
    pal: &UiPalette,
) -> f32 {
    let box_h = 44.0 * k;
    let r = FRect::new(x, y, w, box_h);
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, 8.0 * k) {
        pm.fill_path(
            &p,
            &solid(pal.elevated, 0.96),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(pal.accent, 0.45),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    // Wrap into two lines if needed at ~92 chars
    let chars: Vec<char> = msg.chars().collect();
    if chars.len() <= 92 {
        text.draw_left(
            pm,
            msg,
            r.x + 12.0 * k,
            r.y + box_h / 2.0,
            11.0 * k,
            r.w - 24.0 * k,
            pal.text_dim,
            0.96,
        );
    } else {
        let split = msg[..msg
            .char_indices()
            .nth(92)
            .map(|(i, _)| i)
            .unwrap_or(msg.len())]
            .rfind(' ')
            .unwrap_or(92);
        let (l1, l2) = msg.split_at(split);
        text.draw_left(
            pm,
            l1.trim(),
            r.x + 12.0 * k,
            r.y + 14.0 * k,
            11.0 * k,
            r.w - 24.0 * k,
            pal.text_dim,
            0.96,
        );
        text.draw_left(
            pm,
            l2.trim(),
            r.x + 12.0 * k,
            r.y + 30.0 * k,
            11.0 * k,
            r.w - 24.0 * k,
            pal.text_dim,
            0.96,
        );
    }
    y + box_h + 8.0 * k
}

fn draw_section_input(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
    edits: &mut Vec<(EditId, FRect)>,
) -> f32 {
    let show_custom = st.custom_trigger_open || st.draft.trigger != Trigger::Middle;
    let info_h_c1 = match st.open_info {
        Some(InfoTopic::CustomTrigger | InfoTopic::HoldMs | InfoTopic::FlickPx) => 52.0 * k,
        _ => 0.0,
    };
    let custom_h = if show_custom { 118.0 * k } else { 0.0 };
    let c1_h = 248.0 * k + custom_h + info_h_c1;
    let c1 = FRect::new(x, y, w, c1_h);
    draw_card(pm, c1, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Mouse Trigger & Selection",
        c1.x + 16.0 * k,
        c1.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );

    let mut cy = c1.y + 42.0 * k;

    // Primary Trigger selector: Middle Button (Default) vs Custom Trigger
    st.text.draw_left(
        pm,
        "Mouse Trigger",
        c1.x + 16.0 * k,
        cy + 14.0 * k,
        12.0 * k,
        130.0 * k,
        pal.text_dim,
        0.96,
    );
    let ib_trig = FRect::new(c1.x + 142.0 * k, cy + 5.0 * k, 18.0 * k, 18.0 * k);
    draw_info_badge(
        pm,
        &mut st.text,
        ib_trig.x + 9.0 * k,
        ib_trig.y + 9.0 * k,
        8.5 * k,
        st.open_info == Some(InfoTopic::CustomTrigger),
        st.hovered == Some(Hit::InfoToggle(InfoTopic::CustomTrigger)),
        k,
        pal,
    );
    st.hits
        .push((ib_trig, Hit::InfoToggle(InfoTopic::CustomTrigger)));

    let trig_r = FRect::new(c1.x + 170.0 * k, cy, w - 186.0 * k, 28.0 * k);
    let mode_i = if show_custom { 1 } else { 0 };
    let hov_tr = (0..2).find(|&i| st.hovered == Some(Hit::TriggerModeSeg(i)));
    draw_segmented(
        pm,
        &mut st.text,
        trig_r,
        &["Middle Button (Default)", "Custom Trigger"],
        mode_i,
        hov_tr,
        k,
        pal,
    );
    for i in 0..2 {
        st.hits.push((
            FRect::new(
                trig_r.x + i as f32 * (trig_r.w / 2.0),
                trig_r.y,
                trig_r.w / 2.0,
                trig_r.h,
            ),
            Hit::TriggerModeSeg(i),
        ));
    }
    cy += 36.0 * k;

    if st.open_info == Some(InfoTopic::CustomTrigger) {
        cy = draw_info_help_box(
            pm,
            &mut st.text,
            c1.x + 16.0 * k,
            cy,
            w - 32.0 * k,
            info_help_text(InfoTopic::CustomTrigger),
            k,
            pal,
        );
    }

    if show_custom {
        let sub_r = FRect::new(c1.x + 16.0 * k, cy, w - 32.0 * k, 108.0 * k);
        if let Some(p) = round_rect_path(sub_r.x, sub_r.y, sub_r.w, sub_r.h, 8.0 * k) {
            pm.fill_path(
                &p,
                &solid(pal.bg, 0.72),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(pal.border, 0.75),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        st.text.draw_left(
            pm,
            "Custom Mouse Button",
            sub_r.x + 12.0 * k,
            sub_r.y + 20.0 * k,
            11.5 * k,
            142.0 * k,
            pal.text_dim,
            0.96,
        );
        let cust_r = FRect::new(
            sub_r.x + 154.0 * k,
            sub_r.y + 8.0 * k,
            sub_r.w - 166.0 * k,
            26.0 * k,
        );
        let cust_i = match st.draft.trigger {
            Trigger::XButton2 => 1,
            _ => 0,
        };
        let hov_cu = (0..2).find(|&i| st.hovered == Some(Hit::CustomTriggerSeg(i)));
        draw_segmented(
            pm,
            &mut st.text,
            cust_r,
            &["Mouse Back (XButton1)", "Mouse Forward (XButton2)"],
            cust_i,
            hov_cu,
            k,
            pal,
        );
        for i in 0..2 {
            st.hits.push((
                FRect::new(
                    cust_r.x + i as f32 * (cust_r.w / 2.0),
                    cust_r.y,
                    cust_r.w / 2.0,
                    cust_r.h,
                ),
                Hit::CustomTriggerSeg(i),
            ));
        }

        // Interactive Test Trigger pad
        let test_r = FRect::new(
            sub_r.x + 12.0 * k,
            sub_r.y + 42.0 * k,
            sub_r.w - 24.0 * k,
            32.0 * k,
        );
        if let Some(tp) = round_rect_path(test_r.x, test_r.y, test_r.w, test_r.h, 6.0 * k) {
            pm.fill_path(
                &tp,
                &solid(pal.elevated, 0.9),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &tp,
                &solid(
                    if st.hovered == Some(Hit::TriggerTest) {
                        pal.accent
                    } else {
                        pal.border
                    },
                    0.8,
                ),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        let test_lbl = st.trigger_test_msg.as_deref().unwrap_or(
            "Test Trigger Pad: Press Middle, Back, or Forward mouse button here to verify",
        );
        st.text.draw_left(
            pm,
            test_lbl,
            test_r.x + 12.0 * k,
            test_r.y + test_r.h / 2.0,
            11.0 * k,
            test_r.w - 24.0 * k,
            if st.trigger_test_msg.is_some() {
                pal.accent
            } else {
                pal.text_dim
            },
            0.96,
        );
        st.trigger_test_rect = Some(test_r);
        st.hits.push((test_r, Hit::TriggerTest));

        st.text.draw_left(
            pm,
            "Note: Bare Left/Right click & Scroll Wheel cannot be global hold triggers. Use Open Wheel Hotkey below for keyboard trigger.",
            sub_r.x + 12.0 * k,
            sub_r.y + 90.0 * k,
            10.3 * k,
            sub_r.w - 24.0 * k,
            pal.text_muted,
            0.90,
        );
        cy += 118.0 * k;
    }

    // Selection mode
    st.text.draw_left(
        pm,
        "Selection Mode",
        c1.x + 16.0 * k,
        cy + 14.0 * k,
        12.0 * k,
        150.0 * k,
        pal.text_dim,
        0.96,
    );
    let sel_r = FRect::new(c1.x + 170.0 * k, cy, w - 186.0 * k, 28.0 * k);
    let sel_i = match st.draft.settings.selection_mode {
        SelectionMode::Direction => 0,
        SelectionMode::Pointer => 1,
    };
    let hov_sm = (0..2).find(|&i| st.hovered == Some(Hit::SelModeSeg(i)));
    draw_segmented(
        pm,
        &mut st.text,
        sel_r,
        &["Direction (Angular)", "Pointer (Over Tile)"],
        sel_i,
        hov_sm,
        k,
        pal,
    );
    for i in 0..2 {
        st.hits.push((
            FRect::new(
                sel_r.x + i as f32 * (sel_r.w / 2.0),
                sel_r.y,
                sel_r.w / 2.0,
                sel_r.h,
            ),
            Hit::SelModeSeg(i),
        ));
    }
    cy += 36.0 * k;

    // Workspace switch mode
    st.text.draw_left(
        pm,
        "Root Wheel Mode",
        c1.x + 16.0 * k,
        cy + 14.0 * k,
        12.0 * k,
        150.0 * k,
        pal.text_dim,
        0.96,
    );
    let wm_r = FRect::new(c1.x + 170.0 * k, cy, w - 186.0 * k, 28.0 * k);
    let wm_i = match st.draft.settings.workspace_switch_mode {
        WorkspaceSwitchMode::Hotkeys => 0,
        WorkspaceSwitchMode::Picker => 1,
    };
    let hov_wm = (0..2).find(|&i| st.hovered == Some(Hit::WsSwitchSeg(i)));
    draw_segmented(
        pm,
        &mut st.text,
        wm_r,
        &["Active Workspace", "Workspace Picker First"],
        wm_i,
        hov_wm,
        k,
        pal,
    );
    for i in 0..2 {
        st.hits.push((
            FRect::new(
                wm_r.x + i as f32 * (wm_r.w / 2.0),
                wm_r.y,
                wm_r.w / 2.0,
                wm_r.h,
            ),
            Hit::WsSwitchSeg(i),
        ));
    }
    cy += 38.0 * k;

    // Hold duration + info icon
    st.text.draw_left(
        pm,
        "Hold Duration",
        c1.x + 16.0 * k,
        cy + 12.0 * k,
        12.0 * k,
        124.0 * k,
        pal.text_dim,
        0.96,
    );
    let ib_hold = FRect::new(c1.x + 142.0 * k, cy + 3.0 * k, 18.0 * k, 18.0 * k);
    draw_info_badge(
        pm,
        &mut st.text,
        ib_hold.x + 9.0 * k,
        ib_hold.y + 9.0 * k,
        8.5 * k,
        st.open_info == Some(InfoTopic::HoldMs),
        st.hovered == Some(Hit::InfoToggle(InfoTopic::HoldMs)),
        k,
        pal,
    );
    st.hits.push((ib_hold, Hit::InfoToggle(InfoTopic::HoldMs)));
    let h_sr = FRect::new(c1.x + 170.0 * k, cy + 2.0 * k, w - 258.0 * k, 22.0 * k);
    draw_slider(
        pm,
        h_sr,
        (st.draft.settings.hold_ms as f32 - 60.0) / 1440.0,
        st.hovered == Some(Hit::Slider(SliderKind::HoldMs)),
        k,
        pal,
    );
    st.hits.push((h_sr, Hit::Slider(SliderKind::HoldMs)));
    st.text.draw_left(
        pm,
        &format!("{} ms", st.draft.settings.hold_ms),
        c1.x + w - 76.0 * k,
        cy + 12.0 * k,
        11.5 * k,
        64.0 * k,
        pal.text,
        0.95,
    );
    cy += 34.0 * k;
    if st.open_info == Some(InfoTopic::HoldMs) {
        cy = draw_info_help_box(
            pm,
            &mut st.text,
            c1.x + 16.0 * k,
            cy,
            w - 32.0 * k,
            info_help_text(InfoTopic::HoldMs),
            k,
            pal,
        );
    }

    // Flick sensitivity + info icon
    st.text.draw_left(
        pm,
        "Flick Sensitivity",
        c1.x + 16.0 * k,
        cy + 12.0 * k,
        12.0 * k,
        124.0 * k,
        pal.text_dim,
        0.96,
    );
    let ib_flick = FRect::new(c1.x + 142.0 * k, cy + 3.0 * k, 18.0 * k, 18.0 * k);
    draw_info_badge(
        pm,
        &mut st.text,
        ib_flick.x + 9.0 * k,
        ib_flick.y + 9.0 * k,
        8.5 * k,
        st.open_info == Some(InfoTopic::FlickPx),
        st.hovered == Some(Hit::InfoToggle(InfoTopic::FlickPx)),
        k,
        pal,
    );
    st.hits
        .push((ib_flick, Hit::InfoToggle(InfoTopic::FlickPx)));
    let f_sr = FRect::new(c1.x + 170.0 * k, cy + 2.0 * k, w - 258.0 * k, 22.0 * k);
    draw_slider(
        pm,
        f_sr,
        (st.draft.settings.flick_px - 8.0) / 192.0,
        st.hovered == Some(Hit::Slider(SliderKind::FlickPx)),
        k,
        pal,
    );
    st.hits.push((f_sr, Hit::Slider(SliderKind::FlickPx)));
    st.text.draw_left(
        pm,
        &format!("{:.0} px", st.draft.settings.flick_px),
        c1.x + w - 76.0 * k,
        cy + 12.0 * k,
        11.5 * k,
        64.0 * k,
        pal.text,
        0.95,
    );
    cy += 34.0 * k;
    if st.open_info == Some(InfoTopic::FlickPx) {
        let _ = draw_info_help_box(
            pm,
            &mut st.text,
            c1.x + 16.0 * k,
            cy,
            w - 32.0 * k,
            info_help_text(InfoTopic::FlickPx),
            k,
            pal,
        );
    }

    // Card 2: Global Hotkey, Protection & Diagnostics
    let info_h_c2 = match st.open_info {
        Some(InfoTopic::FullscreenPolicy | InfoTopic::AllowInjected) => 52.0 * k,
        _ => 0.0,
    };
    let c2_y = y + c1_h + 14.0 * k;
    let c2 = FRect::new(x, c2_y, w, 244.0 * k + info_h_c2);
    draw_card(pm, c2, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Global Hotkey, Protection & Diagnostics",
        c2.x + 16.0 * k,
        c2.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );

    let mut c2y = c2.y + 42.0 * k;
    st.text.draw_left(
        pm,
        "Open Wheel Hotkey",
        c2.x + 16.0 * k,
        c2y + 14.0 * k,
        12.0 * k,
        150.0 * k,
        pal.text_dim,
        0.96,
    );
    let wh_r = FRect::new(c2.x + 170.0 * k, c2y, w - 322.0 * k, 28.0 * k);
    let rec = st.recording == Some(RecordTarget::WheelHotkey);
    draw_input_box(pm, wh_r, 6.0 * k, rec, k, pal);
    if rec {
        let prompt = if st.recording_modifiers.is_empty() {
            "Press shortcut keys... (Esc to cancel)"
        } else {
            &st.recording_modifiers
        };
        st.text.draw_left(
            pm,
            prompt,
            wh_r.x + 10.0 * k,
            wh_r.y + wh_r.h / 2.0,
            11.5 * k,
            wh_r.w - 16.0 * k,
            pal.accent,
            0.98,
        );
    } else {
        edits.push((EditId::WheelHotkey, wh_r));
    }
    let wh_rec = FRect::new(wh_r.x + wh_r.w + 6.0 * k, wh_r.y, 74.0 * k, 28.0 * k);
    let wh_clr = FRect::new(wh_rec.x + wh_rec.w + 4.0 * k, wh_r.y, 52.0 * k, 28.0 * k);
    draw_button(
        pm,
        &mut st.text,
        wh_rec,
        if rec { "Cancel" } else { "Record" },
        rec,
        false,
        st.hovered == Some(Hit::WheelRecordHotkey),
        false,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        wh_clr,
        "Clear",
        false,
        false,
        st.hovered == Some(Hit::WheelClearHotkey),
        st.draft.settings.wheel_hotkey.is_none(),
        k,
        pal,
    );
    st.hits.push((wh_rec, Hit::WheelRecordHotkey));
    st.hits.push((wh_clr, Hit::WheelClearHotkey));
    c2y += 38.0 * k;

    st.text.draw_left(
        pm,
        "Fullscreen Policy",
        c2.x + 16.0 * k,
        c2y + 14.0 * k,
        12.0 * k,
        124.0 * k,
        pal.text_dim,
        0.96,
    );
    let ib_fp = FRect::new(c2.x + 142.0 * k, c2y + 5.0 * k, 18.0 * k, 18.0 * k);
    draw_info_badge(
        pm,
        &mut st.text,
        ib_fp.x + 9.0 * k,
        ib_fp.y + 9.0 * k,
        8.5 * k,
        st.open_info == Some(InfoTopic::FullscreenPolicy),
        st.hovered == Some(Hit::InfoToggle(InfoTopic::FullscreenPolicy)),
        k,
        pal,
    );
    st.hits
        .push((ib_fp, Hit::InfoToggle(InfoTopic::FullscreenPolicy)));
    let fp_r = FRect::new(c2.x + 170.0 * k, c2y, w - 186.0 * k, 28.0 * k);
    let fp_i = match st.draft.settings.fullscreen_policy {
        FullscreenPolicy::Allow => 0,
        FullscreenPolicy::SuppressFullscreen => 1,
        FullscreenPolicy::SuppressGames => 2,
    };
    let hov_fp = (0..3).find(|&i| st.hovered == Some(Hit::FullscreenSeg(i)));
    draw_segmented(
        pm,
        &mut st.text,
        fp_r,
        &["Allow Everywhere", "Suppress Fullscreen", "Suppress Games"],
        fp_i,
        hov_fp,
        k,
        pal,
    );
    for i in 0..3 {
        st.hits.push((
            FRect::new(
                fp_r.x + i as f32 * (fp_r.w / 3.0),
                fp_r.y,
                fp_r.w / 3.0,
                fp_r.h,
            ),
            Hit::FullscreenSeg(i),
        ));
    }
    c2y += 38.0 * k;
    if st.open_info == Some(InfoTopic::FullscreenPolicy) {
        c2y = draw_info_help_box(
            pm,
            &mut st.text,
            c2.x + 16.0 * k,
            c2y,
            w - 32.0 * k,
            info_help_text(InfoTopic::FullscreenPolicy),
            k,
            pal,
        );
    }

    st.text.draw_left(
        pm,
        "Injected Mouse Events (macros / remote desktop)",
        c2.x + 16.0 * k,
        c2y + 11.0 * k,
        12.0 * k,
        w - 110.0 * k,
        pal.text_dim,
        0.96,
    );
    let ib_inj = FRect::new(c2.x + w - 86.0 * k, c2y + 2.0 * k, 18.0 * k, 18.0 * k);
    draw_info_badge(
        pm,
        &mut st.text,
        ib_inj.x + 9.0 * k,
        ib_inj.y + 9.0 * k,
        8.5 * k,
        st.open_info == Some(InfoTopic::AllowInjected),
        st.hovered == Some(Hit::InfoToggle(InfoTopic::AllowInjected)),
        k,
        pal,
    );
    st.hits
        .push((ib_inj, Hit::InfoToggle(InfoTopic::AllowInjected)));
    let inj_t = FRect::new(c2.x + w - 58.0 * k, c2y, 42.0 * k, 22.0 * k);
    draw_toggle(
        pm,
        inj_t,
        st.draft.settings.allow_injected,
        st.hovered == Some(Hit::ToggleAllowInjected),
        k,
        pal,
    );
    st.hits.push((inj_t, Hit::ToggleAllowInjected));
    c2y += 36.0 * k;
    if st.open_info == Some(InfoTopic::AllowInjected) {
        c2y = draw_info_help_box(
            pm,
            &mut st.text,
            c2.x + 16.0 * k,
            c2y,
            w - 32.0 * k,
            info_help_text(InfoTopic::AllowInjected),
            k,
            pal,
        );
    }

    let diag = mouse_hook::diagnostics();
    let hk_err = crate::hook_error();
    let diag_line = if let Some(err) = hk_err {
        format!("Diagnostics: Hook failed — {err}")
    } else {
        format!(
            "Diagnostics: Hook active  •  Physical down: {}  •  Injected seen: {}  •  While open: 1-9 switches workspace",
            diag.down_physical, diag.down_injected
        )
    };
    st.text.draw_left(
        pm,
        &diag_line,
        c2.x + 16.0 * k,
        c2y + 12.0 * k,
        11.2 * k,
        w - 32.0 * k,
        pal.text_muted,
        0.94,
    );
    st.text.draw_left(
        pm,
        &format!(
            "Active Trigger: {}  •  Enabled: {}",
            trig_i_name(st.draft.trigger),
            MouseHook::is_enabled()
        ),
        c2.x + 16.0 * k,
        c2y + 36.0 * k,
        11.2 * k,
        w - 32.0 * k,
        pal.text_dim,
        0.94,
    );

    c2_y + c2.h
}

fn trig_i_name(t: Trigger) -> &'static str {
    match t {
        Trigger::Middle => "Middle Mouse Button (Default)",
        Trigger::XButton1 => "Custom: Mouse Back (XButton1)",
        Trigger::XButton2 => "Custom: Mouse Forward (XButton2)",
        Trigger::ShiftRight => "Custom: Shift + Right Hold",
    }
}

fn draw_section_actions(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
    edits: &mut Vec<(EditId, FRect)>,
) -> f32 {
    let left_w = (w * 0.56).max(280.0 * k);
    let right_x = x + left_w + 16.0 * k;
    let right_w = w - left_w - 16.0 * k;
    let card_h = 500.0 * k;

    // Left: Searchable Start Menu Application Discovery
    draw_card(pm, FRect::new(x, y, left_w, card_h), 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Installed Windows Apps (Start Menu)",
        x + 16.0 * k,
        y + 22.0 * k,
        13.5 * k,
        left_w - 110.0 * k,
        pal.text,
        0.98,
    );
    let ref_b = FRect::new(x + left_w - 86.0 * k, y + 10.0 * k, 72.0 * k, 24.0 * k);
    draw_button(
        pm,
        &mut st.text,
        ref_b,
        "Refresh",
        false,
        false,
        st.hovered == Some(Hit::RefreshApps),
        st.apps_loading,
        k,
        pal,
    );
    st.hits.push((ref_b, Hit::RefreshApps));

    let sr = FRect::new(x + 16.0 * k, y + 40.0 * k, left_w - 32.0 * k, 28.0 * k);
    draw_input_box(pm, sr, 6.0 * k, false, k, pal);
    edits.push((EditId::AppSearch, sr));

    if st.apps_loading {
        st.text.draw_left(
            pm,
            "Scanning Start Menu shortcuts...",
            x + 16.0 * k,
            y + 96.0 * k,
            12.0 * k,
            left_w - 32.0 * k,
            pal.text_muted,
            0.9,
        );
    } else {
        let q = st.app_search.trim().to_ascii_lowercase();
        let all_matches: Vec<(usize, String)> = st
            .discovered
            .iter()
            .enumerate()
            .filter(|(_, a)| q.is_empty() || a.name.to_ascii_lowercase().contains(&q))
            .map(|(i, a)| (i, a.name.clone()))
            .collect();
        let per_page = 10usize;
        let total_matches = all_matches.len();
        let total_pages = total_matches.div_ceil(per_page).max(1);
        st.app_page = st.app_page.min(total_pages - 1);
        let start = st.app_page * per_page;
        let mut ay = y + 78.0 * k;
        if all_matches.is_empty() {
            st.text.draw_left(
                pm,
                "No matching apps found.",
                x + 16.0 * k,
                y + 96.0 * k,
                12.0 * k,
                left_w - 32.0 * k,
                pal.text_muted,
                0.9,
            );
        }
        for (orig_idx, name) in all_matches.iter().skip(start).take(per_page) {
            let rr = FRect::new(x + 14.0 * k, ay, left_w - 28.0 * k, 32.0 * k);
            let hov = st.hovered == Some(Hit::AddApp(*orig_idx));
            if hov {
                if let Some(p) = round_rect_path(rr.x, rr.y, rr.w, rr.h, 7.0 * k) {
                    pm.fill_path(
                        &p,
                        &solid(pal.elevated, 1.0),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
            st.text.draw_left(
                pm,
                name,
                rr.x + 10.0 * k,
                rr.y + 16.0 * k,
                12.0 * k,
                rr.w - 92.0 * k,
                pal.text,
                0.96,
            );
            let add_b = FRect::new(rr.x + rr.w - 72.0 * k, rr.y + 4.0 * k, 66.0 * k, 24.0 * k);
            draw_button(
                pm,
                &mut st.text,
                add_b,
                "+ Add",
                true,
                false,
                hov,
                false,
                k,
                pal,
            );
            st.hits.push((add_b, Hit::AddApp(*orig_idx)));
            ay += 35.0 * k;
        }
        if total_matches > 0 {
            let py = y + card_h - 38.0 * k;
            let b_prev = FRect::new(x + 14.0 * k, py, 64.0 * k, 26.0 * k);
            let b_next = FRect::new(x + left_w - 78.0 * k, py, 64.0 * k, 26.0 * k);
            draw_button(
                pm,
                &mut st.text,
                b_prev,
                "< Prev",
                false,
                false,
                st.hovered == Some(Hit::AppsPrevPage),
                st.app_page == 0,
                k,
                pal,
            );
            draw_button(
                pm,
                &mut st.text,
                b_next,
                "Next >",
                false,
                false,
                st.hovered == Some(Hit::AppsNextPage),
                st.app_page + 1 >= total_pages,
                k,
                pal,
            );
            st.text.draw(
                pm,
                &format!(
                    "Page {} of {} ({total_matches} apps)",
                    st.app_page + 1,
                    total_pages
                ),
                x + left_w * 0.5,
                py + 13.0 * k,
                11.0 * k,
                left_w - 160.0 * k,
                pal.text_muted,
                0.92,
            );
            st.hits.push((b_prev, Hit::AppsPrevPage));
            st.hits.push((b_next, Hit::AppsNextPage));
        }
    }

    // Right: Categorized Shortcut & Action Suggestions
    draw_card(
        pm,
        FRect::new(right_x, y, right_w, card_h),
        12.0 * k,
        k,
        pal,
    );
    st.text.draw_left(
        pm,
        "Shortcut & Action Suggestions",
        right_x + 16.0 * k,
        y + 22.0 * k,
        13.5 * k,
        right_w - 32.0 * k,
        pal.text,
        0.98,
    );
    let cats = ["Editing", "Window", "Nav", "System"];
    let cat_idx = st.shortcut_cat.min(cats.len() - 1);
    let cat_r = FRect::new(
        right_x + 14.0 * k,
        y + 40.0 * k,
        right_w - 28.0 * k,
        26.0 * k,
    );
    let hov_cat = (0..cats.len()).find(|&i| st.hovered == Some(Hit::ShortcutCat(i)));
    draw_segmented(pm, &mut st.text, cat_r, &cats, cat_idx, hov_cat, k, pal);
    let cw = cat_r.w / cats.len() as f32;
    for i in 0..cats.len() {
        st.hits.push((
            FRect::new(cat_r.x + i as f32 * cw, cat_r.y, cw, cat_r.h),
            Hit::ShortcutCat(i),
        ));
    }

    let suggestions = shortcut_suggestions_for_cat(cat_idx);
    for (i, (label, detail, ico)) in suggestions.iter().enumerate() {
        let ty = y + 78.0 * k + i as f32 * 46.0 * k;
        let br = FRect::new(right_x + 14.0 * k, ty, right_w - 28.0 * k, 38.0 * k);
        let hov = st.hovered == Some(Hit::AddTemplate(i));
        if let Some(p) = round_rect_path(br.x, br.y, br.w, br.h, 7.0 * k) {
            pm.fill_path(
                &p,
                &solid(if hov { pal.elevated } else { pal.bg }, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(pal.border, 0.8),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        vector_icons::draw_vector_icon(
            pm,
            ico,
            br.x + 18.0 * k,
            br.y + 19.0 * k,
            15.0 * k,
            pal.accent,
            0.96,
        );
        st.text.draw_left(
            pm,
            label,
            br.x + 34.0 * k,
            br.y + 13.0 * k,
            11.5 * k,
            br.w - 84.0 * k,
            pal.text,
            0.96,
        );
        st.text.draw_left(
            pm,
            detail,
            br.x + 34.0 * k,
            br.y + 27.0 * k,
            10.0 * k,
            br.w - 84.0 * k,
            pal.text_muted,
            0.92,
        );
        st.text.draw_left(
            pm,
            "+ Add",
            br.x + br.w - 44.0 * k,
            br.y + 19.0 * k,
            11.0 * k,
            40.0 * k,
            pal.accent,
            0.96,
        );
        st.hits.push((br, Hit::AddTemplate(i)));
    }
    st.text.draw_left(
        pm,
        "Note: Windows reserves Ctrl+Shift+Esc & Win+L. Task Manager uses taskmgr.exe.",
        right_x + 14.0 * k,
        y + card_h - 20.0 * k,
        10.0 * k,
        right_w - 28.0 * k,
        pal.text_muted,
        0.90,
    );

    y + card_h
}

fn shortcut_suggestions_for_cat(
    cat: usize,
) -> &'static [(&'static str, &'static str, &'static str)] {
    match cat {
        0 => &[
            ("Copy", "Ctrl + C  •  Clipboard", "copy"),
            ("Paste", "Ctrl + V  •  Clipboard", "paste"),
            ("Cut", "Ctrl + X  •  Clipboard", "cut"),
            ("Undo", "Ctrl + Z  •  Editing", "undo"),
            ("Select All", "Ctrl + A  •  Editing", "select_all"),
            ("Find", "Ctrl + F  •  Search", "search"),
        ],
        1 => &[
            ("Snap Left", "Win + Left  •  Window", "arrow_left"),
            ("Snap Right", "Win + Right  •  Window", "arrow_right"),
            ("Show Desktop", "Win + D  •  Window", "desktop"),
            ("Task View", "Win + Tab  •  Window", "workspace"),
            ("Maximize", "Win + Up  •  Window", "arrow_up"),
            ("Close Window", "Alt + F4  •  Window", "close"),
        ],
        2 => &[
            ("Back", "Alt + Left  •  Navigation", "arrow_left"),
            ("Forward", "Alt + Right  •  Navigation", "arrow_right"),
            ("New Tab", "Ctrl + T  •  Browser", "add"),
            ("Close Tab", "Ctrl + W  •  Browser", "close"),
            ("Reopen Tab", "Ctrl + Shift + T  •  Browser", "refresh"),
            ("Folder Submenu", "Nested radial group", "folder"),
        ],
        _ => &[
            (
                "Screenshot",
                "Win + Shift + S  •  Snipping Tool",
                "screenshot",
            ),
            ("Clipboard History", "Win + V  •  Windows", "paste"),
            ("Emoji Picker", "Win + .  •  Windows", "star"),
            (
                "Windows Settings",
                "ms-settings:  •  System URI",
                "settings",
            ),
            ("Task Manager", "taskmgr.exe  •  System App", "task_mgr"),
            ("Workspace Picker", "Switch active workspace", "workspace"),
        ],
    }
}

fn build_suggestion_slice(cat: usize, idx: usize, id: String) -> Option<WheelSlice> {
    let slice = match (cat, idx) {
        (0, 0) => WheelSlice::new(
            id,
            "Copy",
            Action::Shortcut {
                chord: "ctrl+c".into(),
            },
        ),
        (0, 1) => WheelSlice::new(
            id,
            "Paste",
            Action::Shortcut {
                chord: "ctrl+v".into(),
            },
        ),
        (0, 2) => WheelSlice::new(
            id,
            "Cut",
            Action::Shortcut {
                chord: "ctrl+x".into(),
            },
        ),
        (0, 3) => WheelSlice::new(
            id,
            "Undo",
            Action::Shortcut {
                chord: "ctrl+z".into(),
            },
        ),
        (0, 4) => WheelSlice::new(
            id,
            "Select All",
            Action::Shortcut {
                chord: "ctrl+a".into(),
            },
        ),
        (0, 5) => WheelSlice::new(
            id,
            "Find",
            Action::Shortcut {
                chord: "ctrl+f".into(),
            },
        ),
        (1, 0) => WheelSlice::new(
            id,
            "Snap Left",
            Action::Shortcut {
                chord: "win+left".into(),
            },
        ),
        (1, 1) => WheelSlice::new(
            id,
            "Snap Right",
            Action::Shortcut {
                chord: "win+right".into(),
            },
        ),
        (1, 2) => WheelSlice::new(
            id,
            "Desktop",
            Action::Shortcut {
                chord: "win+d".into(),
            },
        ),
        (1, 3) => WheelSlice::new(
            id,
            "Task View",
            Action::Shortcut {
                chord: "win+tab".into(),
            },
        ),
        (1, 4) => WheelSlice::new(
            id,
            "Maximize",
            Action::Shortcut {
                chord: "win+up".into(),
            },
        ),
        (1, 5) => WheelSlice::new(
            id,
            "Close",
            Action::Shortcut {
                chord: "alt+f4".into(),
            },
        ),
        (2, 0) => WheelSlice::new(
            id,
            "Back",
            Action::Shortcut {
                chord: "alt+left".into(),
            },
        ),
        (2, 1) => WheelSlice::new(
            id,
            "Forward",
            Action::Shortcut {
                chord: "alt+right".into(),
            },
        ),
        (2, 2) => WheelSlice::new(
            id,
            "New Tab",
            Action::Shortcut {
                chord: "ctrl+t".into(),
            },
        ),
        (2, 3) => WheelSlice::new(
            id,
            "Close Tab",
            Action::Shortcut {
                chord: "ctrl+w".into(),
            },
        ),
        (2, 4) => WheelSlice::new(
            id,
            "Reopen Tab",
            Action::Shortcut {
                chord: "ctrl+shift+t".into(),
            },
        ),
        (2, 5) => {
            let mut f = WheelSlice::new(id.clone(), "Utilities", Action::Folder);
            f.children.push(WheelSlice::new(
                format!("{id}-c1"),
                "Copy",
                Action::Shortcut {
                    chord: "ctrl+c".into(),
                },
            ));
            f
        }
        (3, 0) => WheelSlice::new(
            id,
            "Snip",
            Action::Shortcut {
                chord: "win+shift+s".into(),
            },
        ),
        (3, 1) => WheelSlice::new(
            id,
            "Clipboard",
            Action::Shortcut {
                chord: "win+v".into(),
            },
        ),
        (3, 2) => WheelSlice::new(
            id,
            "Emoji",
            Action::Shortcut {
                chord: "win+.".into(),
            },
        ),
        (3, 3) => WheelSlice::new(
            id,
            "Settings",
            Action::Url {
                url: "ms-settings:".into(),
            },
        ),
        (3, 4) => WheelSlice::new(
            id,
            "Task Mgr",
            Action::Launch {
                executable: PathBuf::from("taskmgr.exe"),
                args: vec![],
                working_directory: None,
            },
        ),
        (3, 5) => WheelSlice::new(id, "Workspaces", Action::WorkspacePicker),
        _ => return None,
    };
    Some(slice)
}

fn draw_section_system(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
) -> f32 {
    let c1 = FRect::new(x, y, w, 162.0 * k);
    draw_card(pm, c1, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Startup & Lifecycle",
        c1.x + 16.0 * k,
        c1.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );

    st.text.draw_left(
        pm,
        "Start Orvyn automatically with Windows",
        c1.x + 16.0 * k,
        c1.y + 58.0 * k,
        12.0 * k,
        w - 90.0 * k,
        pal.text_dim,
        0.96,
    );
    let t_auto = FRect::new(c1.x + w - 58.0 * k, c1.y + 47.0 * k, 42.0 * k, 22.0 * k);
    draw_toggle(
        pm,
        t_auto,
        st.autostart,
        st.hovered == Some(Hit::ToggleAutostart),
        k,
        pal,
    );
    st.hits.push((t_auto, Hit::ToggleAutostart));

    st.text.draw_left(
        pm,
        "Show Dashboard window on launch (otherwise start silently in tray)",
        c1.x + 16.0 * k,
        c1.y + 96.0 * k,
        12.0 * k,
        w - 90.0 * k,
        pal.text_dim,
        0.96,
    );
    let t_dash = FRect::new(c1.x + w - 58.0 * k, c1.y + 85.0 * k, 42.0 * k, 22.0 * k);
    draw_toggle(
        pm,
        t_dash,
        st.draft.settings.show_dashboard_on_launch,
        st.hovered == Some(Hit::ToggleShowDashboard),
        k,
        pal,
    );
    st.hits.push((t_dash, Hit::ToggleShowDashboard));

    let b_onb = FRect::new(c1.x + 16.0 * k, c1.y + 120.0 * k, 184.0 * k, 28.0 * k);
    draw_button(
        pm,
        &mut st.text,
        b_onb,
        "Open Welcome Tour",
        false,
        false,
        st.hovered == Some(Hit::RerunOnboarding),
        false,
        k,
        pal,
    );
    st.hits.push((b_onb, Hit::RerunOnboarding));

    let c2_y = y + 176.0 * k;
    let c2 = FRect::new(x, c2_y, w, 174.0 * k);
    draw_card(pm, c2, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Storage Mode & Configuration Files",
        c2.x + 16.0 * k,
        c2.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );
    let storage = config::storage_info();
    let mode_desc = match storage.kind {
        StorageKind::Portable => {
            "Portable Mode (configuration & icon cache stored beside orvyn.exe)"
        }
        StorageKind::Installed => {
            "Installed Mode (configuration & icon cache stored in %APPDATA%\\Orvyn)"
        }
    };
    st.text.draw_left(
        pm,
        mode_desc,
        c2.x + 16.0 * k,
        c2.y + 50.0 * k,
        12.0 * k,
        w - 32.0 * k,
        pal.accent,
        0.96,
    );
    let cfg_s = middle_truncate(&config_path().to_string_lossy(), 74);
    st.text.draw_left(
        pm,
        &format!("Config file: {cfg_s}"),
        c2.x + 16.0 * k,
        c2.y + 74.0 * k,
        11.2 * k,
        w - 32.0 * k,
        pal.text_dim,
        0.95,
    );
    let cache_s = middle_truncate(&config::icon_cache_dir().to_string_lossy(), 74);
    st.text.draw_left(
        pm,
        &format!("Icon cache: {cache_s}"),
        c2.x + 16.0 * k,
        c2.y + 94.0 * k,
        11.2 * k,
        w - 32.0 * k,
        pal.text_muted,
        0.92,
    );
    if let Some(fb) = &storage.fallback_reason {
        st.text.draw_left(
            pm,
            fb,
            c2.x + 16.0 * k,
            c2.y + 114.0 * k,
            10.8 * k,
            w - 32.0 * k,
            pal.warning,
            0.95,
        );
    }

    let b_dir = FRect::new(c2.x + 16.0 * k, c2.y + 128.0 * k, 146.0 * k, 28.0 * k);
    let b_toml = FRect::new(c2.x + 172.0 * k, c2.y + 128.0 * k, 146.0 * k, 28.0 * k);
    draw_button(
        pm,
        &mut st.text,
        b_dir,
        "Open Data Folder",
        false,
        false,
        st.hovered == Some(Hit::OpenConfigFolder),
        false,
        k,
        pal,
    );
    draw_button(
        pm,
        &mut st.text,
        b_toml,
        "Edit config.toml",
        false,
        false,
        st.hovered == Some(Hit::OpenConfigToml),
        false,
        k,
        pal,
    );
    st.hits.push((b_dir, Hit::OpenConfigFolder));
    st.hits.push((b_toml, Hit::OpenConfigToml));

    // Card 3: Advanced Reset (explicitly scoped to entire configuration)
    let c3_y = c2_y + 188.0 * k;
    let c3 = FRect::new(x, c3_y, w, 108.0 * k);
    draw_card(pm, c3, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Advanced: Factory Reset",
        c3.x + 16.0 * k,
        c3.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Restore ALL settings, workspaces, slices, and shortcuts to factory defaults (unlike 'Reset Section', which only resets the active tab).",
        c3.x + 16.0 * k,
        c3.y + 46.0 * k,
        11.2 * k,
        w - 32.0 * k,
        pal.text_dim,
        0.94,
    );
    if st.confirm_restore_all {
        let b_yes = FRect::new(c3.x + 16.0 * k, c3.y + 68.0 * k, 186.0 * k, 28.0 * k);
        let b_no = FRect::new(c3.x + 212.0 * k, c3.y + 68.0 * k, 88.0 * k, 28.0 * k);
        draw_button(
            pm,
            &mut st.text,
            b_yes,
            "Confirm Restore All",
            false,
            true,
            st.hovered == Some(Hit::ConfirmRestoreAll),
            false,
            k,
            pal,
        );
        draw_button(
            pm,
            &mut st.text,
            b_no,
            "Cancel",
            false,
            false,
            st.hovered == Some(Hit::CancelRestoreAll),
            false,
            k,
            pal,
        );
        st.hits.push((b_yes, Hit::ConfirmRestoreAll));
        st.hits.push((b_no, Hit::CancelRestoreAll));
    } else {
        let b_all = FRect::new(c3.x + 16.0 * k, c3.y + 68.0 * k, 196.0 * k, 28.0 * k);
        draw_button(
            pm,
            &mut st.text,
            b_all,
            "Restore All Defaults...",
            false,
            true,
            st.hovered == Some(Hit::RestoreAllDefaults),
            false,
            k,
            pal,
        );
        st.hits.push((b_all, Hit::RestoreAllDefaults));
    }

    c3_y + 108.0 * k
}

fn draw_section_about(
    st: &mut SettingsState,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    pal: &UiPalette,
) -> f32 {
    let c1 = FRect::new(x, y, w, 196.0 * k);
    draw_card(pm, c1, 12.0 * k, k, pal);
    if let Some(icon) = vector_icons::brand_app_icon_pixmap() {
        vector_icons::draw_brand_pixmap(
            pm,
            icon,
            c1.x + 20.0 * k,
            c1.y + 22.0 * k,
            64.0 * k,
            64.0 * k,
            1.0,
        );
    }
    st.text.draw_left(
        pm,
        &format!("Orvyn V{APP_VERSION}"),
        c1.x + 100.0 * k,
        c1.y + 34.0 * k,
        19.0 * k,
        w - 120.0 * k,
        pal.text,
        1.0,
    );
    st.text.draw_left(
        pm,
        "Native Windows Radial Launcher  •  Rust + Win32 + tiny-skia",
        c1.x + 100.0 * k,
        c1.y + 58.0 * k,
        12.0 * k,
        w - 120.0 * k,
        pal.accent,
        0.96,
    );
    st.text.draw_left(
        pm,
        &format!(
            "Process RAM: {:.1} MB Working Set  ({:.1} MB Private)  •  Zero WebView / Electron",
            st.mem_info.working_set_mb, st.mem_info.private_mb
        ),
        c1.x + 100.0 * k,
        c1.y + 80.0 * k,
        11.5 * k,
        w - 120.0 * k,
        pal.text_dim,
        0.94,
    );
    st.text.draw_left(
        pm,
        "Created by Furqan",
        c1.x + 20.0 * k,
        c1.y + 120.0 * k,
        12.0 * k,
        200.0 * k,
        pal.text,
        0.96,
    );
    let gh_lbl = "GitHub Profile: https://github.com/siddiqui-furqan";
    let gh_w = st.text.width(gh_lbl, 11.5 * k) + 8.0 * k;
    let gh_r = FRect::new(
        c1.x + 20.0 * k,
        c1.y + 134.0 * k,
        gh_w.min(w * 0.48),
        22.0 * k,
    );
    let gh_hov = st.hovered == Some(Hit::GitHubLink);
    st.text.draw_left(
        pm,
        gh_lbl,
        gh_r.x,
        gh_r.y + 11.0 * k,
        11.5 * k,
        gh_r.w,
        if gh_hov { pal.text } else { pal.accent },
        if gh_hov { 1.0 } else { 0.94 },
    );
    st.hits.push((gh_r, Hit::GitHubLink));

    let repo_lbl = "Orvyn Repo: github.com/siddiqui-furqan/Orvyn";
    let repo_w = st.text.width(repo_lbl, 11.5 * k) + 8.0 * k;
    let repo_r = FRect::new(
        gh_r.x + gh_r.w + 18.0 * k,
        c1.y + 134.0 * k,
        repo_w.min(w - gh_r.w - 58.0 * k),
        22.0 * k,
    );
    let repo_hov = st.hovered == Some(Hit::GitHubRepoLink);
    st.text.draw_left(
        pm,
        repo_lbl,
        repo_r.x,
        repo_r.y + 11.0 * k,
        11.5 * k,
        repo_r.w,
        if repo_hov { pal.text } else { pal.accent },
        if repo_hov { 1.0 } else { 0.94 },
    );
    st.hits.push((repo_r, Hit::GitHubRepoLink));

    st.text.draw_left(
        pm,
        "Brand Concept: Origami Orbit Vertex (#2563EB)  •  Config Schema v2",
        c1.x + 20.0 * k,
        c1.y + 170.0 * k,
        11.0 * k,
        w - 40.0 * k,
        pal.text_muted,
        0.92,
    );

    let c2_y = y + 210.0 * k;
    let c2 = FRect::new(x, c2_y, w, 174.0 * k);
    draw_card(pm, c2, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Quick Reference: Wheel Controls",
        c2.x + 16.0 * k,
        c2.y + 22.0 * k,
        13.5 * k,
        w - 32.0 * k,
        pal.text,
        0.98,
    );
    let tips = [
        "Hold Trigger + Move + Release   ->   Execute aimed tile (or open folder)",
        "Quick Tap Trigger              ->   Pass through as normal mouse button click",
        "1 - 9 Keys (while wheel open)  ->   Quick-switch workspaces",
        "Backspace / Center Hub         ->   Return to parent folder or cancel",
        "Scroll Wheel / Esc / Right-Click -> Cycle workspaces or close immediately",
    ];
    for (i, line) in tips.iter().enumerate() {
        st.text.draw_left(
            pm,
            line,
            c2.x + 16.0 * k,
            c2.y + 50.0 * k + i as f32 * 23.0 * k,
            11.2 * k,
            w - 32.0 * k,
            pal.text_dim,
            0.95,
        );
    }

    let c3_y = c2_y + 188.0 * k;
    let c3 = FRect::new(x, c3_y, w, 178.0 * k);
    draw_card(pm, c3, 12.0 * k, k, pal);
    st.text.draw_left(
        pm,
        "Help & Troubleshooting",
        c3.x + 16.0 * k,
        c3.y + 22.0 * k,
        13.5 * k,
        w - 180.0 * k,
        pal.text,
        0.98,
    );
    let tour_b = FRect::new(c3.x + w - 156.0 * k, c3.y + 12.0 * k, 140.0 * k, 26.0 * k);
    draw_button(
        pm,
        &mut st.text,
        tour_b,
        "Start Guided Tour",
        false,
        false,
        st.hovered == Some(Hit::RerunOnboarding),
        false,
        k,
        pal,
    );
    st.hits.push((tour_b, Hit::RerunOnboarding));

    let help_lines = [
        "• Reserved Windows shortcuts: Ctrl+Shift+Esc (Task Manager) and Win+L are intercepted by Windows; type 'ctrl+shift+esc' manually or launch taskmgr.exe.",
        "• Windows URIs: URL actions support both http/https and system URIs like ms-settings:bluetooth.",
        "• Elevated windows: Standard Orvyn cannot inject shortcuts into Administrator windows (Windows UIPI).",
        "• Config & Reset: Use Reset Section or Restore All Defaults in Advanced if needed.",
    ];
    for (i, line) in help_lines.iter().enumerate() {
        st.text.draw_left(
            pm,
            line,
            c3.x + 16.0 * k,
            c3.y + 52.0 * k + i as f32 * 28.0 * k,
            11.0 * k,
            w - 32.0 * k,
            pal.text_dim,
            0.94,
        );
    }

    c3_y + 178.0 * k
}

// ------------------------------------------------------------------ Event handling

fn slider_fraction(cfg: &ConfigV1, kind: SliderKind) -> f32 {
    match kind {
        SliderKind::WheelSize => (cfg.settings.size - 240.0) / 400.0,
        SliderKind::TileSize => (cfg.settings.icon_size - 24.0) / 72.0,
        SliderKind::TileSpacing => cfg.settings.tile_spacing / 48.0,
        SliderKind::Opacity => (cfg.settings.opacity - 0.10) / 0.80,
        SliderKind::BlurRadius => cfg.settings.blur_radius / 24.0,
        SliderKind::FontSize => (cfg.settings.font_size - 10.0) / 14.0,
        SliderKind::InnerRatio => (cfg.settings.inner_ratio - 0.25) / 0.35,
        SliderKind::AnimOpen => cfg.settings.anim_open_ms as f32 / 600.0,
        SliderKind::AnimClose => cfg.settings.anim_close_ms as f32 / 600.0,
        SliderKind::HoldMs => (cfg.settings.hold_ms as f32 - 60.0) / 1440.0,
        SliderKind::FlickPx => (cfg.settings.flick_px - 8.0) / 192.0,
    }
    .clamp(0.0, 1.0)
}

fn apply_slider_fraction(st: &mut SettingsState, kind: SliderKind, frac: f32) {
    let f = frac.clamp(0.0, 1.0);
    match kind {
        SliderKind::WheelSize => st.draft.settings.size = (240.0 + f * 400.0).round(),
        SliderKind::TileSize => st.draft.settings.icon_size = (24.0 + f * 72.0).round(),
        SliderKind::TileSpacing => st.draft.settings.tile_spacing = (f * 48.0).round(),
        SliderKind::Opacity => {
            st.draft.settings.opacity = ((0.10 + f * 0.80) * 100.0).round() / 100.0
        }
        SliderKind::BlurRadius => st.draft.settings.blur_radius = (f * 24.0).round(),
        SliderKind::FontSize => st.draft.settings.font_size = (10.0 + f * 14.0).round(),
        SliderKind::InnerRatio => {
            st.draft.settings.inner_ratio = ((0.25 + f * 0.35) * 100.0).round() / 100.0
        }
        SliderKind::AnimOpen => st.draft.settings.anim_open_ms = (f * 600.0).round() as u64,
        SliderKind::AnimClose => st.draft.settings.anim_close_ms = (f * 600.0).round() as u64,
        SliderKind::HoldMs => st.draft.settings.hold_ms = (60.0 + f * 1440.0).round() as u64,
        SliderKind::FlickPx => st.draft.settings.flick_px = (8.0 + f * 192.0).round(),
    }
}

fn reset_section_to_defaults(
    section: Section,
    draft: &mut ConfigV1,
    ws_idx: usize,
) -> &'static str {
    let def_cfg = ConfigV1::with_presets();
    let def_set = crate::config::SettingsV1::default();
    match section {
        Section::Workspaces => {
            draft.workspaces = def_cfg.workspaces;
            draft.active_workspace = def_cfg.active_workspace;
            "Reset Workspaces to defaults (click Save & Apply)"
        }
        Section::Slices => {
            if let Some(ws) = draft.workspaces.get_mut(ws_idx) {
                let preset_slices = def_cfg
                    .workspaces
                    .iter()
                    .find(|p| p.id == ws.id)
                    .or_else(|| def_cfg.workspaces.first())
                    .map(|p| p.slices.clone())
                    .unwrap_or_default();
                ws.slices = preset_slices;
            }
            "Reset current workspace slices to defaults (click Save & Apply)"
        }
        Section::Appearance => {
            draft.settings.theme = def_set.theme;
            draft.settings.accent = def_set.accent;
            draft.settings.size = def_set.size;
            draft.settings.opacity = def_set.opacity;
            draft.settings.blur_radius = def_set.blur_radius;
            draft.settings.inner_ratio = def_set.inner_ratio;
            draft.settings.icon_size = def_set.icon_size;
            draft.settings.tile_spacing = def_set.tile_spacing;
            draft.settings.font_size = def_set.font_size;
            draft.settings.font_family = def_set.font_family;
            draft.settings.anim_open_ms = def_set.anim_open_ms;
            draft.settings.anim_close_ms = def_set.anim_close_ms;
            draft.settings.show_icons = def_set.show_icons;
            draft.settings.show_labels = def_set.show_labels;
            draft.settings.always_show_labels = def_set.always_show_labels;
            draft.settings.reduced_motion = def_set.reduced_motion;
            draft.settings.center_action = def_set.center_action;
            "Reset Appearance to defaults (click Save & Apply)"
        }
        Section::Input => {
            draft.trigger = def_cfg.trigger;
            draft.settings.hold_ms = def_set.hold_ms;
            draft.settings.flick_px = def_set.flick_px;
            draft.settings.selection_mode = def_set.selection_mode;
            draft.settings.workspace_switch_mode = def_set.workspace_switch_mode;
            draft.settings.fullscreen_policy = def_set.fullscreen_policy;
            draft.settings.allow_injected = def_set.allow_injected;
            draft.settings.wheel_hotkey = def_set.wheel_hotkey;
            "Reset Input & Shortcuts to defaults (click Save & Apply)"
        }
        Section::System => {
            draft.settings.show_dashboard_on_launch = def_set.show_dashboard_on_launch;
            "Reset System preferences to defaults (click Save & Apply)"
        }
        Section::Home | Section::Actions | Section::About => {
            "No resettable settings in this section"
        }
    }
}

unsafe fn handle_click(hit: Hit) {
    #[derive(Clone, Copy)]
    enum BrowseKind {
        SliceExe,
        SliceIconFile,
        CenterExe,
    }
    let mut need_sync_edits = false;
    let mut need_refresh_icons = false;
    let mut need_redraw_children = false;
    let mut need_focus_main = false;
    let mut need_focus_slice_label = false;
    let mut close_win = false;
    let mut save_and_apply = false;
    let mut ctl_post: Option<(HWND, u32, usize)> = None;
    let mut browse_req: Option<(BrowseKind, HWND)> = None;

    STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else { return };
        st.status_msg = None;

        match hit {
            Hit::Nav(sec) | Hit::QuickNav(sec) => {
                if st.recording.is_some() {
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 0));
                }
                st.section = sec;
                st.scroll_y = 0.0;
                st.recording = None;
                st.recording_modifiers.clear();
                st.confirm_reset_section = false;
                st.confirm_restore_all = false;
                st.open_info = None;
                st.pressed = None;
                need_sync_edits = true;
            }
            Hit::BtnSave | Hit::ConfirmSaveClose => {
                if validation_summary(st).is_none() {
                    save_and_apply = true;
                    if hit == Hit::ConfirmSaveClose {
                        close_win = true;
                    }
                }
            }
            Hit::BtnReload => {
                let (cfg, err, _) = load_v1();
                st.saved = cfg.clone();
                st.draft = cfg;
                st.folder_path.clear();
                st.preview_folder_path.clear();
                st.slice_idx = 0;
                st.status_msg = Some(if let Some(e) = err {
                    (e, true)
                } else {
                    ("Reloaded from disk".into(), false)
                });
                need_sync_edits = true;
                need_refresh_icons = true;
                need_redraw_children = true;
            }
            Hit::BtnDefaults => {
                if st.draft != st.saved {
                    st.confirm_reset_section = true;
                } else {
                    let msg = reset_section_to_defaults(st.section, &mut st.draft, st.ws_idx);
                    if st.section == Section::Workspaces {
                        st.ws_idx = 0;
                        st.preview_ws_idx = 0;
                    }
                    if matches!(st.section, Section::Workspaces | Section::Slices) {
                        st.folder_path.clear();
                        st.preview_folder_path.clear();
                        st.slice_idx = 0;
                    }
                    if st.section == Section::Input {
                        st.custom_trigger_open = st.draft.trigger != Trigger::Middle;
                    }
                    st.status_msg = Some((msg.into(), false));
                    need_sync_edits = true;
                    need_refresh_icons = true;
                    need_redraw_children = true;
                }
            }
            Hit::ConfirmResetSection => {
                st.confirm_reset_section = false;
                let msg = reset_section_to_defaults(st.section, &mut st.draft, st.ws_idx);
                if st.section == Section::Workspaces {
                    st.ws_idx = 0;
                    st.preview_ws_idx = 0;
                }
                if matches!(st.section, Section::Workspaces | Section::Slices) {
                    st.folder_path.clear();
                    st.preview_folder_path.clear();
                    st.slice_idx = 0;
                }
                if st.section == Section::Input {
                    st.custom_trigger_open = st.draft.trigger != Trigger::Middle;
                }
                st.status_msg = Some((msg.into(), false));
                need_sync_edits = true;
                need_refresh_icons = true;
                need_redraw_children = true;
            }
            Hit::CancelResetSection => {
                st.confirm_reset_section = false;
            }
            Hit::RestoreAllDefaults => {
                st.confirm_restore_all = true;
            }
            Hit::ConfirmRestoreAll => {
                st.confirm_restore_all = false;
                st.draft = ConfigV1::with_presets();
                st.ws_idx = 0;
                st.preview_ws_idx = 0;
                st.folder_path.clear();
                st.preview_folder_path.clear();
                st.slice_idx = 0;
                st.custom_trigger_open = st.draft.trigger != Trigger::Middle;
                st.status_msg =
                    Some(("Restored all factory defaults (click Save & Apply)".into(), false));
                need_sync_edits = true;
                need_refresh_icons = true;
                need_redraw_children = true;
            }
            Hit::CancelRestoreAll => {
                st.confirm_restore_all = false;
            }
            Hit::InfoToggle(topic) => {
                st.open_info = if st.open_info == Some(topic) {
                    None
                } else {
                    Some(topic)
                };
            }
            Hit::BtnClose => {
                if st.draft != st.saved {
                    st.confirm_unsaved_close = true;
                } else {
                    close_win = true;
                }
            }
            Hit::ConfirmDiscardClose => {
                close_win = true;
            }
            Hit::ConfirmKeepEditing => {
                st.confirm_unsaved_close = false;
            }
            Hit::TryWheel => {
                PENDING_DRAFT.with(|p| *p.borrow_mut() = Some(st.draft.clone()));
                ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_REQUEST_TRY_WHEEL, 0));
            }
            Hit::PreviewPrevWs => {
                let len = st.draft.workspaces.len().max(1);
                st.preview_ws_idx = (st.preview_ws_idx + len - 1) % len;
                st.preview_folder_path.clear();
                need_refresh_icons = true;
            }
            Hit::PreviewNextWs => {
                let len = st.draft.workspaces.len().max(1);
                st.preview_ws_idx = (st.preview_ws_idx + 1) % len;
                st.preview_folder_path.clear();
                need_refresh_icons = true;
            }
            Hit::PreviewBack => {
                st.preview_folder_path.pop();
                need_refresh_icons = true;
            }
            Hit::WsRow(idx) => {
                if let Some(ws) = st.draft.workspaces.get(idx).cloned() {
                    st.ws_idx = idx;
                    st.preview_ws_idx = idx;
                    st.draft.active_workspace = ws.id;
                    st.folder_path.clear();
                    st.slice_idx = 0;
                    st.status_msg = Some((
                        format!("Active workspace: {} (click Save & Apply)", ws.name),
                        false,
                    ));
                    need_sync_edits = true;
                    need_refresh_icons = true;
                }
            }
            Hit::WsNew => {
                let n = st.draft.workspaces.len() + 1;
                let name = format!("Workspace {n}");
                let id = st.draft.create_workspace(&name);
                st.ws_idx = st
                    .draft
                    .workspaces
                    .iter()
                    .position(|w| w.id == id)
                    .unwrap_or(0);
                st.preview_ws_idx = st.ws_idx;
                st.draft.active_workspace = id;
                st.folder_path.clear();
                st.slice_idx = 0;
                st.status_msg = Some((
                    format!("Created & activated {name} (click Save & Apply)"),
                    false,
                ));
                need_sync_edits = true;
                need_refresh_icons = true;
            }
            Hit::WsDup => {
                if let Some(id) = st.draft.workspaces.get(st.ws_idx).map(|w| w.id.clone()) {
                    if let Some(new_id) = st.draft.duplicate_workspace(&id) {
                        st.ws_idx = st
                            .draft
                            .workspaces
                            .iter()
                            .position(|w| w.id == new_id)
                            .unwrap_or(0);
                        st.preview_ws_idx = st.ws_idx;
                        st.draft.active_workspace = new_id;
                        st.folder_path.clear();
                        st.slice_idx = 0;
                        let name = st.draft.workspaces[st.ws_idx].name.clone();
                        st.status_msg = Some((
                            format!("Duplicated & activated {name} (click Save & Apply)"),
                            false,
                        ));
                        need_sync_edits = true;
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::WsDel => {
                if let Some(id) = st.draft.workspaces.get(st.ws_idx).map(|w| w.id.clone()) {
                    if st.draft.delete_workspace(&id) {
                        st.ws_idx = st.ws_idx.min(st.draft.workspaces.len().saturating_sub(1));
                        st.preview_ws_idx = st.ws_idx;
                        st.folder_path.clear();
                        st.slice_idx = 0;
                        let active_name = st.draft.active_workspace_ref().name.clone();
                        st.status_msg = Some((
                            format!("Workspace deleted. Active: {active_name}"),
                            false,
                        ));
                        need_sync_edits = true;
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::WsRecordHotkey => {
                if st.recording == Some(RecordTarget::WorkspaceHotkey) {
                    st.recording = None;
                    st.recording_modifiers.clear();
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 0));
                } else {
                    st.recording = Some(RecordTarget::WorkspaceHotkey);
                    st.recording_modifiers.clear();
                    need_focus_main = true;
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 1));
                }
            }
            Hit::WsClearHotkey => {
                if let Some(ws) = st.draft.workspaces.get_mut(st.ws_idx) {
                    ws.hotkey = None;
                }
                need_sync_edits = true;
            }
            Hit::WsIconChoice(i) => {
                let ws_icons = [
                    "home",
                    "gamepad",
                    "code",
                    "media",
                    "workspace",
                    "star",
                    "bolt",
                    "terminal",
                ];
                if let (Some(ws), Some(&ico)) =
                    (st.draft.workspaces.get_mut(st.ws_idx), ws_icons.get(i))
                {
                    ws.icon = Some(ico.to_string());
                }
            }
            Hit::WsAccentClear => {
                if let Some(ws) = st.draft.workspaces.get_mut(st.ws_idx) {
                    ws.accent = None;
                }
                need_sync_edits = true;
            }
            Hit::SlicePrevWs => {
                let len = st.draft.workspaces.len().max(1);
                st.ws_idx = (st.ws_idx + len - 1) % len;
                st.preview_ws_idx = st.ws_idx;
                st.draft.active_workspace = st.draft.workspaces[st.ws_idx].id.clone();
                st.folder_path.clear();
                st.slice_idx = 0;
                need_sync_edits = true;
                need_refresh_icons = true;
            }
            Hit::SliceNextWs => {
                let len = st.draft.workspaces.len().max(1);
                st.ws_idx = (st.ws_idx + 1) % len;
                st.preview_ws_idx = st.ws_idx;
                st.draft.active_workspace = st.draft.workspaces[st.ws_idx].id.clone();
                st.folder_path.clear();
                st.slice_idx = 0;
                need_sync_edits = true;
                need_refresh_icons = true;
            }
            Hit::SliceRow(idx) => {
                st.slice_idx = idx;
                need_sync_edits = true;
            }
            Hit::SliceEnterFolder(idx) => {
                if st.folder_path.len() < 4
                    && current_slices(st)
                        .get(idx)
                        .is_some_and(|s| s.action == Action::Folder)
                {
                    st.folder_path.push(idx);
                    if st.preview_ws_idx == st.ws_idx {
                        st.preview_folder_path = st.folder_path.clone();
                        need_refresh_icons = true;
                    }
                    st.slice_idx = 0;
                    need_sync_edits = true;
                }
            }
            Hit::SliceFolderBack => {
                st.folder_path.pop();
                if st.preview_ws_idx == st.ws_idx {
                    st.preview_folder_path = st.folder_path.clone();
                    need_refresh_icons = true;
                }
                st.slice_idx = 0;
                need_sync_edits = true;
            }
            Hit::SliceBreadcrumb(_) => {
                st.folder_path.clear();
                if st.preview_ws_idx == st.ws_idx {
                    st.preview_folder_path.clear();
                    need_refresh_icons = true;
                }
                st.slice_idx = 0;
                need_sync_edits = true;
            }
            Hit::SliceAdd => {
                if let Some(list) = current_slices_mut(st) {
                    if list.len() < 12 {
                        let stamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis();
                        list.push(WheelSlice::new(
                            format!("slice-{stamp}-{}", list.len() + 1),
                            format!("Slice {}", list.len() + 1),
                            Action::Shortcut {
                                chord: "ctrl+c".into(),
                            },
                        ));
                        st.slice_idx = list.len() - 1;
                        if st.slice_idx >= st.slice_scroll + 6 {
                            st.slice_scroll = st.slice_idx.saturating_sub(5);
                        }
                        need_sync_edits = true;
                        need_refresh_icons = true;
                        need_focus_slice_label = true;
                    }
                }
            }
            Hit::SliceAddFolder => {
                if st.folder_path.len() < 4 {
                    if let Some(list) = current_slices_mut(st) {
                        if list.len() < 12 {
                            let stamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis();
                            let mut folder = WheelSlice::new(
                                format!("folder-{stamp}"),
                                "New Folder",
                                Action::Folder,
                            );
                            folder.icon = Some(IconRef::Builtin {
                                name: "folder".into(),
                            });
                            folder.icon_mode = IconMode::Vector;
                            folder.children.push(WheelSlice::new(
                                format!("folder-{stamp}-1"),
                                "Copy",
                                Action::Shortcut {
                                    chord: "ctrl+c".into(),
                                },
                            ));
                            list.push(folder);
                            st.slice_idx = list.len() - 1;
                            if st.slice_idx >= st.slice_scroll + 6 {
                                st.slice_scroll = st.slice_idx.saturating_sub(5);
                            }
                            need_sync_edits = true;
                            need_refresh_icons = true;
                            need_focus_slice_label = true;
                        }
                    }
                }
            }
            Hit::SliceDel => {
                let idx = st.slice_idx;
                if let Some(list) = current_slices_mut(st) {
                    if list.len() > 1 && idx < list.len() {
                        list.remove(idx);
                        st.slice_idx = idx.min(list.len().saturating_sub(1));
                        need_sync_edits = true;
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::SliceUp => {
                let idx = st.slice_idx;
                if idx > 0 {
                    if let Some(list) = current_slices_mut(st) {
                        list.swap(idx, idx - 1);
                        st.slice_idx = idx - 1;
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::SliceDown => {
                let idx = st.slice_idx;
                if let Some(list) = current_slices_mut(st) {
                    if idx + 1 < list.len() {
                        list.swap(idx, idx + 1);
                        st.slice_idx = idx + 1;
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::SlicesPrevPage => {
                st.slice_scroll = st.slice_scroll.saturating_sub(4);
            }
            Hit::SlicesNextPage => {
                let len = current_slices(st).len();
                if st.slice_scroll + 1 < len {
                    st.slice_scroll += 4;
                }
            }
            Hit::SliceActionType(t) => {
                let first_ws = st
                    .draft
                    .workspaces
                    .first()
                    .map(|w| w.id.clone())
                    .unwrap_or_else(|| "general".into());
                if let Some(sl) = current_slice_mut(st) {
                    sl.action = match t {
                        0 => Action::Shortcut {
                            chord: "ctrl+c".into(),
                        },
                        1 => Action::Launch {
                            executable: PathBuf::from("notepad.exe"),
                            args: vec![],
                            working_directory: None,
                        },
                        2 => Action::OpenTarget {
                            target: PathBuf::from("C:\\"),
                        },
                        3 => Action::Url {
                            url: "https://google.com".into(),
                        },
                        4 => {
                            if sl.children.is_empty() {
                                sl.children.push(WheelSlice::new(
                                    format!("{}-c1", sl.id),
                                    "Item 1",
                                    Action::Shortcut {
                                        chord: "ctrl+c".into(),
                                    },
                                ));
                            }
                            Action::Folder
                        }
                        5 => Action::SwitchWorkspace {
                            workspace_id: first_ws,
                        },
                        _ => Action::WorkspacePicker,
                    };
                    need_sync_edits = true;
                    need_refresh_icons = true;
                }
            }
            Hit::SliceWsTarget(wi) => {
                if let Some(id) = st.draft.workspaces.get(wi).map(|w| w.id.clone()) {
                    if let Some(sl) = current_slice_mut(st) {
                        sl.action = Action::SwitchWorkspace { workspace_id: id };
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::SliceBrowseExe => {
                browse_req = Some((BrowseKind::SliceExe, st.hwnd));
            }
            Hit::SliceRecordShortcut => {
                if st.recording == Some(RecordTarget::SliceShortcut) {
                    st.recording = None;
                    st.recording_modifiers.clear();
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 0));
                } else {
                    st.recording = Some(RecordTarget::SliceShortcut);
                    st.recording_modifiers.clear();
                    need_focus_main = true;
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 1));
                }
            }
            Hit::SliceClearHotkey => {
                if let Some(sl) = current_slice_mut(st) {
                    if matches!(sl.action, Action::Shortcut { .. }) {
                        sl.action = Action::Shortcut {
                            chord: String::new(),
                        };
                    }
                }
                need_sync_edits = true;
            }
            Hit::SliceIconMode(m) => {
                if let Some(sl) = current_slice_mut(st) {
                    sl.icon_mode = match m {
                        1 => IconMode::Native,
                        2 => IconMode::Vector,
                        3 => IconMode::Custom,
                        _ => IconMode::Auto,
                    };
                    need_refresh_icons = true;
                }
            }
            Hit::SliceToggleIconPicker => {
                st.icon_picker_open = !st.icon_picker_open;
            }
            Hit::SlicePickVectorIcon(gi) => {
                let matched = vector_icons::search_vector_icons(&st.icon_search);
                if let Some(meta) = matched.get(gi) {
                    if let Some(sl) = current_slice_mut(st) {
                        sl.icon = Some(IconRef::Builtin {
                            name: meta.id.to_string(),
                        });
                        sl.icon_mode = IconMode::Vector;
                        need_refresh_icons = true;
                    }
                }
            }
            Hit::SliceBrowseIconFile => {
                browse_req = Some((BrowseKind::SliceIconFile, st.hwnd));
            }
            Hit::ThemeCard(i) => {
                if let Some((id, _, acc)) = THEME_PRESETS.get(i) {
                    st.draft.settings.theme = (*id).to_string();
                    st.draft.settings.accent = (*acc).to_string();
                    apply_dark_titlebar(st.hwnd, st.draft.effective_dark());
                    need_sync_edits = true;
                    need_redraw_children = true;
                }
            }
            Hit::AccentSwatch(i) => {
                let swatches = [
                    "#2563EB", "#0A84FF", "#5E5CE6", "#FF375F", "#30D158", "#FF9F0A", "#FFFFFF",
                ];
                if let Some(&hex) = swatches.get(i) {
                    st.draft.settings.accent = hex.to_string();
                    need_sync_edits = true;
                }
            }
            Hit::ToggleShowIcons => {
                st.draft.settings.show_icons = !st.draft.settings.show_icons;
                need_refresh_icons = true;
            }
            Hit::ToggleShowLabels => st.draft.settings.show_labels = !st.draft.settings.show_labels,
            Hit::ToggleAlwaysLabels => {
                st.draft.settings.always_show_labels = !st.draft.settings.always_show_labels
            }
            Hit::ToggleReducedMotion => {
                st.draft.settings.reduced_motion = !st.draft.settings.reduced_motion;
                if st.draft.settings.reduced_motion {
                    st.draft.settings.anim_open_ms = 0;
                    st.draft.settings.anim_close_ms = 0;
                } else if st.draft.settings.anim_open_ms == 0 {
                    st.draft.settings.anim_open_ms = 200;
                    st.draft.settings.anim_close_ms = 130;
                }
            }
            Hit::CenterActionKind(i) => {
                st.draft.settings.center_action = match i {
                    1 => CenterAction::None,
                    2 => CenterAction::WorkspacePicker,
                    3 => CenterAction::Shortcut {
                        chord: "esc".into(),
                    },
                    4 => CenterAction::Launch {
                        executable: PathBuf::from("wt.exe"),
                        args: vec![],
                        working_directory: None,
                    },
                    5 => CenterAction::Url {
                        url: "https://google.com".into(),
                    },
                    _ => CenterAction::Cancel,
                };
                need_sync_edits = true;
            }
            Hit::CenterRecordShortcut => {
                if st.recording == Some(RecordTarget::CenterShortcut) {
                    st.recording = None;
                    st.recording_modifiers.clear();
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 0));
                } else {
                    st.recording = Some(RecordTarget::CenterShortcut);
                    st.recording_modifiers.clear();
                    need_focus_main = true;
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 1));
                }
            }
            Hit::CenterBrowseExe => {
                browse_req = Some((BrowseKind::CenterExe, st.hwnd));
            }
            Hit::TriggerModeSeg(i) => {
                if i == 0 {
                    st.custom_trigger_open = false;
                    st.draft.trigger = Trigger::Middle;
                } else {
                    st.custom_trigger_open = true;
                    if st.draft.trigger == Trigger::Middle {
                        st.draft.trigger = Trigger::XButton1;
                    }
                }
            }
            Hit::CustomTriggerSeg(i) => {
                st.custom_trigger_open = true;
                st.draft.trigger = if i == 1 {
                    Trigger::XButton2
                } else {
                    Trigger::XButton1
                };
            }
            Hit::TriggerTest => {
                st.trigger_test_msg = Some(format!(
                    "Ready — press Middle, Back, or Forward mouse button inside this box (current: {})",
                    trig_i_name(st.draft.trigger)
                ));
            }
            Hit::SelModeSeg(i) => {
                st.draft.settings.selection_mode = if i == 1 {
                    SelectionMode::Pointer
                } else {
                    SelectionMode::Direction
                };
            }
            Hit::WsSwitchSeg(i) => {
                st.draft.settings.workspace_switch_mode = if i == 1 {
                    WorkspaceSwitchMode::Picker
                } else {
                    WorkspaceSwitchMode::Hotkeys
                };
            }
            Hit::FullscreenSeg(i) => {
                st.draft.settings.fullscreen_policy = match i {
                    1 => FullscreenPolicy::SuppressFullscreen,
                    2 => FullscreenPolicy::SuppressGames,
                    _ => FullscreenPolicy::Allow,
                };
            }
            Hit::ToggleAllowInjected => {
                st.draft.settings.allow_injected = !st.draft.settings.allow_injected
            }
            Hit::WheelRecordHotkey => {
                if st.recording == Some(RecordTarget::WheelHotkey) {
                    st.recording = None;
                    st.recording_modifiers.clear();
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 0));
                } else {
                    st.recording = Some(RecordTarget::WheelHotkey);
                    st.recording_modifiers.clear();
                    need_focus_main = true;
                    ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_RECORDING_STATE, 1));
                }
            }
            Hit::WheelClearHotkey => {
                st.draft.settings.wheel_hotkey = None;
                need_sync_edits = true;
            }
            Hit::AppsPrevPage => {
                st.app_page = st.app_page.saturating_sub(1);
            }
            Hit::AppsNextPage => {
                st.app_page = st.app_page.saturating_add(1);
            }
            Hit::AddApp(orig_idx) => {
                if let Some(app) = st.discovered.get(orig_idx).cloned() {
                    if let Some(list) = current_slices_mut(st) {
                        if list.len() < 12 {
                            let stamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis();
                            list.push(WheelSlice::new(
                                format!("app-{stamp}-{}", list.len() + 1),
                                app.name,
                                Action::OpenTarget { target: app.path },
                            ));
                            st.slice_idx = list.len() - 1;
                            st.section = Section::Slices;
                            need_sync_edits = true;
                            need_refresh_icons = true;
                        } else {
                            st.status_msg =
                                Some(("Current wheel/folder already has 12 slices".into(), true));
                        }
                    }
                }
            }
            Hit::ShortcutCat(ci) => {
                st.shortcut_cat = ci;
            }
            Hit::AddTemplate(ti) => {
                let cat_idx = st.shortcut_cat;
                if let Some(list) = current_slices_mut(st) {
                    if list.len() < 12 {
                        let stamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis();
                        let id = format!("tpl-{stamp}-{}", list.len() + 1);
                        if let Some(slice) = build_suggestion_slice(cat_idx, ti, id) {
                            list.push(slice);
                            st.slice_idx = list.len() - 1;
                            st.section = Section::Slices;
                            need_sync_edits = true;
                            need_refresh_icons = true;
                            need_focus_slice_label = true;
                        }
                    }
                }
            }
            Hit::RefreshApps => {
                st.apps_loading = true;
                let raw_hwnd = st.hwnd.0 as isize;
                std::thread::spawn(move || {
                    let apps = discover_installed_apps();
                    if let Ok(mut g) = DISCOVERED_ASYNC.lock() {
                        *g = Some(apps);
                    }
                    let _ = PostMessageW(
                        HWND(raw_hwnd as *mut _),
                        WM_APPS_DISCOVERED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                });
            }
            Hit::ToggleAutostart => {
                crate::set_autostart(!st.autostart);
                st.autostart = crate::autostart_enabled();
            }
            Hit::ToggleShowDashboard => {
                st.draft.settings.show_dashboard_on_launch =
                    !st.draft.settings.show_dashboard_on_launch;
            }
            Hit::OpenConfigFolder => {
                let dir = wide(&config::config_dir().to_string_lossy());
                let _ = ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(dir.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            }
            Hit::OpenConfigToml => {
                let p = wide(&format!("\"{}\"", config_path().display()));
                let _ = ShellExecuteW(
                    None,
                    w!("open"),
                    w!("notepad.exe"),
                    PCWSTR(p.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            }
            Hit::RerunOnboarding => {
                ctl_post = Some((st.ctl_hwnd, WM_SETTINGS_REQUEST_ONBOARDING, 0));
            }
            Hit::GitHubLink => {
                open_external_url(GITHUB_URL);
            }
            Hit::GitHubRepoLink => {
                open_external_url("https://github.com/siddiqui-furqan/Orvyn");
            }
            Hit::Slider(_) => {}
        }
    });

    if let Some((kind, owner)) = browse_req {
        let picked = match kind {
            BrowseKind::SliceExe => open_file_dialog(
                owner,
                "Select Application or File",
                &[("Executables & Files", "*.exe;*.lnk;*.*")],
            ),
            BrowseKind::SliceIconFile => open_file_dialog(
                owner,
                "Select Custom Icon",
                &[
                    ("Images & Icons", "*.png;*.ico;*.exe"),
                    ("All Files", "*.*"),
                ],
            ),
            BrowseKind::CenterExe => open_file_dialog(
                owner,
                "Select Center Action Executable",
                &[("Executables", "*.exe;*.lnk;*.*")],
            ),
        };
        if let Some(path) = picked {
            STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else { return };
                match kind {
                    BrowseKind::SliceExe => {
                        if let Some(sl) = current_slice_mut(st) {
                            match &mut sl.action {
                                Action::Launch { executable, .. }
                                | Action::Command { executable, .. } => {
                                    *executable = path;
                                }
                                Action::OpenTarget { target } => {
                                    *target = path;
                                }
                                _ => {}
                            }
                            need_sync_edits = true;
                            need_refresh_icons = true;
                        }
                    }
                    BrowseKind::SliceIconFile => {
                        if let Some(sl) = current_slice_mut(st) {
                            sl.icon = Some(IconRef::File { path });
                            sl.icon_mode = IconMode::Custom;
                            need_refresh_icons = true;
                        }
                    }
                    BrowseKind::CenterExe => {
                        match &mut st.draft.settings.center_action {
                            CenterAction::Launch { executable, .. } => *executable = path,
                            CenterAction::OpenTarget { target } => *target = path,
                            _ => {}
                        }
                        need_sync_edits = true;
                    }
                }
            });
        }
    }

    if need_focus_main {
        let hwnd = STATE.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
        if let Some(hwnd) = hwnd {
            let _ = SetFocus(hwnd);
        }
    }
    if need_focus_slice_label {
        let label_eh = STATE.with(|s| {
            s.borrow()
                .as_ref()
                .map(|st| edit_hwnd(st, EditId::SliceLabel))
        });
        if let Some(eh) = label_eh {
            let _ = ShowWindow(eh, SW_SHOW);
            let _ = SetFocus(eh);
            const EM_SETSEL_MSG: u32 = 0x00B1;
            SendMessageW(eh, EM_SETSEL_MSG, WPARAM(0), LPARAM(-1isize));
        }
    }
    if save_and_apply {
        let res = STATE.with(|s| {
            let mut guard = s.borrow_mut();
            let st = guard.as_mut()?;
            match save_v1(&st.draft) {
                Ok(()) => {
                    st.saved = st.draft.clone();
                    let ws_name = st.draft.active_workspace_ref().name.clone();
                    st.status_msg = Some((
                        format!("Saved and applied! Active workspace: {ws_name}"),
                        false,
                    ));
                    PENDING_DRAFT.with(|p| *p.borrow_mut() = Some(st.draft.clone()));
                    Some((st.ctl_hwnd, st.hwnd))
                }
                Err(e) => {
                    st.status_msg = Some((format!("Save failed: {e}"), true));
                    None
                }
            }
        });
        if let Some((ctl, _)) = res {
            let _ = PostMessageW(ctl, WM_SETTINGS_APPLIED, WPARAM(0), LPARAM(0));
        }
    }

    if need_sync_edits {
        sync_edits_from_state();
    }
    if need_refresh_icons {
        STATE.with(|s| {
            if let Some(st) = s.borrow_mut().as_mut() {
                refresh_preview_icons(st);
            }
        });
    }
    if let Some((ctl, msg, wp)) = ctl_post {
        let _ = PostMessageW(ctl, msg, WPARAM(wp), LPARAM(0));
    }
    if close_win {
        let hwnd = STATE.with(|s| s.borrow().as_ref().map(|st| st.hwnd));
        if let Some(hwnd) = hwnd {
            if IsWindow(hwnd).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
        }
        return;
    }
    STATE.with(|s| {
        if let Some(st) = s.borrow().as_ref() {
            if IsWindow(st.hwnd).as_bool() {
                if need_redraw_children {
                    let _ = RedrawWindow(
                        st.hwnd,
                        None,
                        None,
                        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                    );
                } else {
                    let _ = InvalidateRect(st.hwnd, None, false);
                }
            }
        }
    });
}

unsafe fn handle_edit_change(edit_id: i32, ctrl: HWND) {
    if SUPPRESS_EVENTS.load(Ordering::Acquire) {
        return;
    }
    let val = get_edit_text(ctrl);
    let mut dirty_icons = false;
    let hwnd = STATE.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return None;
        };
        match edit_id {
            x if x == EditId::Search as i32 => st.search_query = val,
            x if x == EditId::AppSearch as i32 => {
                st.app_search = val;
                st.app_page = 0;
            }
            x if x == EditId::IconSearch as i32 => st.icon_search = val,
            x if x == EditId::WheelHotkey as i32 => {
                let t = val.trim();
                st.draft.settings.wheel_hotkey = if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                };
            }
            x if x == EditId::AccentHex as i32 => {
                st.draft.settings.accent = val.trim().to_string();
            }
            x if x == EditId::WsName as i32 => {
                if let Some(ws) = st.draft.workspaces.get_mut(st.ws_idx) {
                    ws.name = val;
                }
            }
            x if x == EditId::WsHotkey as i32 => {
                if let Some(ws) = st.draft.workspaces.get_mut(st.ws_idx) {
                    let t = val.trim();
                    ws.hotkey = if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    };
                }
            }
            x if x == EditId::WsAccent as i32 => {
                if let Some(ws) = st.draft.workspaces.get_mut(st.ws_idx) {
                    let t = val.trim();
                    ws.accent = if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    };
                }
            }
            x if x == EditId::SliceLabel as i32 => {
                if let Some(sl) = current_slice_mut(st) {
                    sl.label = val;
                }
            }
            x if x == EditId::SliceDesc as i32 => {
                if let Some(sl) = current_slice_mut(st) {
                    let t = val.trim();
                    sl.description = if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    };
                }
            }
            x if x == EditId::SliceTarget as i32 => {
                if let Some(sl) = current_slice_mut(st) {
                    match &mut sl.action {
                        Action::Shortcut { chord } => *chord = val.trim().to_string(),
                        Action::Launch { executable, .. } | Action::Command { executable, .. } => {
                            *executable = PathBuf::from(val.trim());
                            dirty_icons = true;
                        }
                        Action::OpenTarget { target } => {
                            *target = PathBuf::from(val.trim());
                            dirty_icons = true;
                        }
                        Action::Url { url } => {
                            *url = val.trim().to_string();
                            dirty_icons = true;
                        }
                        Action::LegacyCommand { raw } => *raw = val,
                        _ => {}
                    }
                }
            }
            x if x == EditId::SliceArgs as i32 => {
                if let Some(sl) = current_slice_mut(st) {
                    if let Action::Launch { args, .. } | Action::Command { args, .. } =
                        &mut sl.action
                    {
                        *args = val.split_whitespace().map(str::to_string).collect();
                    }
                }
            }
            x if x == EditId::SliceWorkDir as i32 => {
                if let Some(sl) = current_slice_mut(st) {
                    if let Action::Launch {
                        working_directory, ..
                    }
                    | Action::Command {
                        working_directory, ..
                    } = &mut sl.action
                    {
                        let t = val.trim();
                        *working_directory = if t.is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(t))
                        };
                    }
                }
            }
            x if x == EditId::CenterTarget as i32 => match &mut st.draft.settings.center_action {
                CenterAction::Shortcut { chord } => *chord = val.trim().to_string(),
                CenterAction::Launch { executable, .. } => *executable = PathBuf::from(val.trim()),
                CenterAction::OpenTarget { target } => *target = PathBuf::from(val.trim()),
                CenterAction::Url { url } => *url = val.trim().to_string(),
                _ => {}
            },
            _ => {}
        }
        if dirty_icons {
            refresh_preview_icons(st);
        }
        Some(st.hwnd)
    });
    if let Some(h) = hwnd {
        let _ = InvalidateRect(h, None, false);
    }
}

fn normalize_vk_chord(vk: u32, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<String> {
    let key = match vk {
        // Bare modifiers (including L/R variants)
        0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 => return None,
        0x41..=0x5A => ((vk as u8 as char).to_ascii_lowercase()).to_string(),
        0x30..=0x39 => (vk as u8 as char).to_string(),
        0x60..=0x69 => format!("numpad{}", vk - 0x60),
        0x70..=0x87 => format!("f{}", vk - 0x6F),
        0x08 => "backspace".into(),
        0x09 => "tab".into(),
        0x0D => "enter".into(),
        0x1B => "esc".into(),
        0x20 => "space".into(),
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
        0x2C => "printscreen".into(),
        0xBD => "-".into(),
        0xBB => "=".into(),
        0xDB => "[".into(),
        0xDD => "]".into(),
        0xBA => ";".into(),
        0xDE => "'".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDC => "\\".into(),
        _ => return None,
    };
    let mut parts: Vec<&str> = Vec::new();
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
    parts.push(&key);
    Some(parts.join("+"))
}

fn format_modifier_preview(ctrl: bool, alt: bool, shift: bool, win: bool) -> String {
    let mut parts = Vec::new();
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    if win {
        parts.push("Win");
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("{} + ...", parts.join(" + "))
    }
}

unsafe fn current_modifier_flags() -> (bool, bool, bool, bool) {
    // Use GetKeyState (synchronous message-time modifier state) rather than GetAsyncKeyState
    // so fast multi-key combos like Ctrl+Shift+K never lose modifiers before WM_KEYDOWN is processed.
    let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
    let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
    let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
    let win = (GetKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
        || (GetKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;
    (ctrl, alt, shift, win)
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lp.0 as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            mmi.ptMinTrackSize.x = (880.0 * dpi).round() as i32;
            mmi.ptMinTrackSize.y = (580.0 * dpi).round() as i32;
            LRESULT(0)
        }
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_KILLFOCUS => {
            let ctl_to_notify = STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return None;
                };
                if st.recording.is_some() {
                    let had_ctrl_shift = st.recording_modifiers.contains("Ctrl")
                        && st.recording_modifiers.contains("Shift");
                    st.recording = None;
                    st.recording_modifiers.clear();
                    if had_ctrl_shift {
                        st.status_msg = Some((
                            "Recording stopped — Windows reserves Ctrl+Shift+Esc (Task Manager). Type 'ctrl+shift+esc' manually if needed.".into(),
                            false,
                        ));
                    }
                    return Some(st.ctl_hwnd);
                }
                None
            });
            if let Some(ctl) = ctl_to_notify {
                let _ = PostMessageW(ctl, WM_SETTINGS_RECORDING_STATE, WPARAM(0), LPARAM(0));
                let _ = InvalidateRect(hwnd, None, false);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    render_settings(st, w, h);
                    if let Some(pm) = &st.pm {
                        present_pixmap_to_hdc(hdc, pm, &mut st.bgra);
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wp.0 as *mut _);
            let brush = STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return HBRUSH::default();
                };
                let dark = st.draft.effective_dark();
                let pal = UiPalette::for_theme(dark, st.draft.effective_accent_rgb());
                let bg_cr = COLORREF(
                    ((pal.bg[2] as u32) << 16) | ((pal.bg[1] as u32) << 8) | (pal.bg[0] as u32),
                );
                let fg_cr = COLORREF(
                    ((pal.text[2] as u32) << 16)
                        | ((pal.text[1] as u32) << 8)
                        | (pal.text[0] as u32),
                );
                if st.edit_bg_brush.is_none() || st.edit_bg_dark != dark {
                    if let Some(old) = st.edit_bg_brush.take() {
                        let _ = DeleteObject(old);
                    }
                    st.edit_bg_brush = Some(CreateSolidBrush(bg_cr));
                    st.edit_bg_dark = dark;
                }
                SetBkColor(hdc, bg_cr);
                SetTextColor(hdc, fg_cr);
                st.edit_bg_brush.unwrap_or_default()
            });
            LRESULT(brush.0 as isize)
        }
        WM_COMMAND => {
            let code = ((wp.0 >> 16) & 0xFFFF) as u32;
            let id = (wp.0 & 0xFFFF) as i32;
            if code == EN_CHANGE_CODE {
                handle_edit_change(id, HWND(lp.0 as *mut _));
            }
            LRESULT(0)
        }
        WM_APPS_DISCOVERED => {
            if let Ok(mut g) = DISCOVERED_ASYNC.lock() {
                if let Some(apps) = g.take() {
                    STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.discovered = apps;
                            st.apps_loading = false;
                        }
                    });
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        icons::WM_ICONS_READY => {
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    refresh_preview_icons(st);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) as i16) as f32;
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.scroll_y = (st.scroll_y - delta * 0.4).clamp(0.0, st.max_scroll);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp.0 as u32;
            let is_repeat = (lp.0 & (1 << 30)) != 0;
            let rec_target = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.recording));
            if let Some(target) = rec_target {
                if is_repeat {
                    return LRESULT(0);
                }
                let (ctrl, alt, shift, win) = current_modifier_flags();
                if vk == VK_ESCAPE.0 as u32 && !ctrl && !alt && !shift && !win {
                    let ctl = STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.recording = None;
                            st.recording_modifiers.clear();
                            Some(st.ctl_hwnd)
                        } else {
                            None
                        }
                    });
                    if let Some(ctl) = ctl {
                        let _ =
                            PostMessageW(ctl, WM_SETTINGS_RECORDING_STATE, WPARAM(0), LPARAM(0));
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if let Some(chord) = normalize_vk_chord(vk, ctrl, alt, shift, win) {
                    let ctl = STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.status_msg = Some((format!("Recorded shortcut: {chord}"), false));
                            match target {
                                RecordTarget::SliceShortcut => {
                                    if let Some(sl) = current_slice_mut(st) {
                                        sl.action = Action::Shortcut { chord };
                                    }
                                }
                                RecordTarget::WheelHotkey => {
                                    st.draft.settings.wheel_hotkey = Some(chord);
                                }
                                RecordTarget::WorkspaceHotkey => {
                                    if let Some(ws) = st.draft.workspaces.get_mut(st.ws_idx) {
                                        ws.hotkey = Some(chord);
                                    }
                                }
                                RecordTarget::CenterShortcut => {
                                    st.draft.settings.center_action =
                                        CenterAction::Shortcut { chord };
                                }
                            }
                            st.recording = None;
                            st.recording_modifiers.clear();
                            Some(st.ctl_hwnd)
                        } else {
                            None
                        }
                    });
                    if let Some(ctl) = ctl {
                        let _ =
                            PostMessageW(ctl, WM_SETTINGS_RECORDING_STATE, WPARAM(0), LPARAM(0));
                    }
                    sync_edits_from_state();
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                } else {
                    STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.recording_modifiers = format_modifier_preview(ctrl, alt, shift, win);
                        }
                    });
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }
            let ctrl_down = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            if ctrl_down && vk == b'F' as u32 {
                let se =
                    STATE.with(|s| s.borrow().as_ref().map(|st| edit_hwnd(st, EditId::Search)));
                if let Some(se) = se {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(se);
                }
                return LRESULT(0);
            }
            if vk == VK_TAB.0 as u32 {
                let shift_down = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let mut target_focus = None;
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        if !st.hits.is_empty() {
                            let cur_idx = st
                                .kbd_focus
                                .and_then(|kf| st.hits.iter().position(|(_, h)| *h == kf));
                            let next_idx = match cur_idx {
                                Some(i) if shift_down => {
                                    if i == 0 {
                                        st.hits.len() - 1
                                    } else {
                                        i - 1
                                    }
                                }
                                Some(i) => (i + 1) % st.hits.len(),
                                None if shift_down => st.hits.len() - 1,
                                None => 0,
                            };
                            let (fr, hit) = st.hits[next_idx];
                            st.kbd_focus = Some(hit);
                            let k = st.dpi;
                            let body_top = 64.0 * k;
                            let mut rc = RECT::default();
                            let _ = GetClientRect(hwnd, &mut rc);
                            let bar_y = (rc.bottom - rc.top) as f32 - 56.0 * k;
                            if fr.x > 224.0 * k {
                                if fr.y < body_top {
                                    st.scroll_y = (st.scroll_y - (body_top - fr.y) - 16.0 * k)
                                        .clamp(0.0, st.max_scroll);
                                } else if fr.y + fr.h > bar_y {
                                    st.scroll_y = (st.scroll_y + (fr.y + fr.h - bar_y) + 16.0 * k)
                                        .clamp(0.0, st.max_scroll);
                                }
                            }
                            target_focus = Some(hwnd);
                        }
                    }
                });
                if let Some(h) = target_focus {
                    let _ = SetFocus(h);
                    let _ = InvalidateRect(h, None, false);
                }
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 as u32 || vk == VK_SPACE.0 as u32 {
                let hit = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.kbd_focus));
                if let Some(h) = hit {
                    handle_click(h);
                    return LRESULT(0);
                }
            }
            if vk == VK_UP.0 as u32
                || vk == VK_DOWN.0 as u32
                || vk == VK_LEFT.0 as u32
                || vk == VK_RIGHT.0 as u32
            {
                let mut handled = false;
                let mut nav_hit: Option<Hit> = None;
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        match st.kbd_focus {
                            Some(Hit::Slider(kind)) => {
                                let delta = if vk == VK_RIGHT.0 as u32 || vk == VK_UP.0 as u32 {
                                    0.05
                                } else {
                                    -0.05
                                };
                                let cur = slider_fraction(&st.draft, kind);
                                apply_slider_fraction(st, kind, (cur + delta).clamp(0.0, 1.0));
                                handled = true;
                            }
                            Some(Hit::Nav(sec))
                                if vk == VK_UP.0 as u32 || vk == VK_DOWN.0 as u32 =>
                            {
                                if let Some(pos) = Section::ALL.iter().position(|&s| s == sec) {
                                    let next = if vk == VK_DOWN.0 as u32 {
                                        (pos + 1) % Section::ALL.len()
                                    } else {
                                        (pos + Section::ALL.len() - 1) % Section::ALL.len()
                                    };
                                    let nh = Hit::Nav(Section::ALL[next]);
                                    st.kbd_focus = Some(nh);
                                    nav_hit = Some(nh);
                                    handled = true;
                                }
                            }
                            Some(Hit::SliceRow(idx))
                                if vk == VK_UP.0 as u32 || vk == VK_DOWN.0 as u32 =>
                            {
                                let len = current_slices(st).len();
                                if len > 0 {
                                    let next = if vk == VK_DOWN.0 as u32 {
                                        (idx + 1).min(len - 1)
                                    } else {
                                        idx.saturating_sub(1)
                                    };
                                    let nh = Hit::SliceRow(next);
                                    st.kbd_focus = Some(nh);
                                    nav_hit = Some(nh);
                                    handled = true;
                                }
                            }
                            Some(Hit::WsRow(idx))
                                if vk == VK_UP.0 as u32 || vk == VK_DOWN.0 as u32 =>
                            {
                                let len = st.draft.workspaces.len();
                                if len > 0 {
                                    let next = if vk == VK_DOWN.0 as u32 {
                                        (idx + 1).min(len - 1)
                                    } else {
                                        idx.saturating_sub(1)
                                    };
                                    let nh = Hit::WsRow(next);
                                    st.kbd_focus = Some(nh);
                                    nav_hit = Some(nh);
                                    handled = true;
                                }
                            }
                            _ => {}
                        }
                    }
                });
                if let Some(nh) = nav_hit {
                    handle_click(nh);
                    return LRESULT(0);
                }
                if handled {
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }
            if vk == VK_ESCAPE.0 as u32 {
                let mut close_now = false;
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        if st.confirm_unsaved_close {
                            st.confirm_unsaved_close = false;
                        } else if st.confirm_reset_section {
                            st.confirm_reset_section = false;
                        } else if st.confirm_restore_all {
                            st.confirm_restore_all = false;
                        } else if st.icon_picker_open {
                            st.icon_picker_open = false;
                        } else if !st.search_query.is_empty() {
                            st.search_query.clear();
                            set_edit_text(edit_hwnd(st, EditId::Search), "");
                        } else if st.draft != st.saved {
                            st.confirm_unsaved_close = true;
                        } else {
                            close_now = true;
                        }
                    }
                });
                if close_now {
                    let _ = DestroyWindow(hwnd);
                } else {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CHAR | WM_SYSCHAR => {
            if STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.recording.is_some())) {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SYSCOMMAND => {
            const SC_KEYMENU_CMD: usize = 0xF100;
            if (wp.0 & 0xFFF0) == SC_KEYMENU_CMD
                && STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.recording.is_some()))
            {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_KEYUP | WM_SYSKEYUP => {
            let is_rec =
                STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.recording.is_some()));
            if is_rec {
                let (ctrl, alt, shift, win) = current_modifier_flags();
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.recording_modifiers = format_modifier_preview(ctrl, alt, shift, win);
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_TIMER => {
            if wp.0 == TIMER_MEM && IsWindowVisible(hwnd).as_bool() {
                let changed = STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        let next = current_process_memory();
                        if (next.working_set_mb - st.mem_info.working_set_mb).abs() >= 0.05 {
                            st.mem_info = next;
                            return st.section == Section::About;
                        }
                    }
                    false
                });
                if changed {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            let x = (lp.0 as i16) as f32;
            let y = ((lp.0 >> 16) as i16) as f32;
            let btn_name = if msg == WM_MBUTTONDOWN {
                "Middle Mouse Button"
            } else if ((wp.0 >> 16) & 0xFFFF) == 1 {
                "Mouse Back (XButton1)"
            } else {
                "Mouse Forward (XButton2)"
            };
            let hit_pad = STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };
                if st.trigger_test_rect.is_some_and(|r| r.contains(x, y)) {
                    st.trigger_test_msg = Some(format!(
                        "Detected {btn_name}! Click 'Save & Apply' to use your chosen trigger."
                    ));
                    true
                } else {
                    false
                }
            });
            if hit_pad {
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_LBUTTONDOWN => {
            let x = (lp.0 as i16) as f32;
            let y = ((lp.0 >> 16) as i16) as f32;
            let _ = SetCapture(hwnd);
            let mut need_sync = false;
            let mut need_paint = false;
            STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else { return };
                st.kbd_focus = None;
                st.pressed = st
                    .hits
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|(_, h)| *h);
                if st.pressed.is_some() {
                    need_paint = true;
                }
                if let Some((r, Hit::Slider(kind))) = st
                    .hits
                    .iter()
                    .rev()
                    .find(|(r, h)| matches!(h, Hit::Slider(_)) && r.contains(x, y))
                    .cloned()
                {
                    let frac = (x - r.x) / r.w.max(1.0);
                    apply_slider_fraction(st, kind, frac);
                    st.drag_slider = Some((kind, r));
                    need_sync = true;
                } else if st.section == Section::Slices {
                    if let Some((vis_idx, _)) = st
                        .slice_row_rects
                        .iter()
                        .enumerate()
                        .find(|(_, r)| r.contains(x, y) && x < r.x + r.w - 64.0 * st.dpi)
                    {
                        let idx = st.slice_scroll + vis_idx;
                        st.drag_slice = Some((idx, y, idx));
                        st.slice_idx = idx;
                        need_sync = true;
                    }
                }
            });
            if need_sync {
                sync_edits_from_state();
            }
            if need_sync || need_paint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            let x = (lp.0 as i16) as f32;
            let y = ((lp.0 >> 16) as i16) as f32;
            let dirty = STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };

                if let Some((kind, r)) = st.drag_slider {
                    apply_slider_fraction(st, kind, (x - r.x) / r.w.max(1.0));
                    return true;
                }

                if let Some((from_idx, _, ref mut target_idx)) = st.drag_slice {
                    let local_target = st
                        .slice_row_rects
                        .iter()
                        .position(|r| y < r.y + r.h * 0.5)
                        .unwrap_or(st.slice_row_rects.len());
                    let new_target = st.slice_scroll + local_target;
                    if new_target != *target_idx {
                        *target_idx = new_target;
                        let _ = from_idx;
                        return true;
                    }
                    return false;
                }

                let new_hov = st
                    .hits
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|(_, h)| *h);
                let mut new_prev_hov = None;
                let mut new_prev_ctr = false;
                if let Some(pr) = st.preview_rect {
                    if pr.contains(x, y) {
                        let k = st.dpi;
                        let ws = &st.draft.workspaces[st
                            .preview_ws_idx
                            .min(st.draft.workspaces.len().saturating_sub(1))];
                        let slices = slice_list_at(&ws.slices, &st.preview_folder_path);
                        let max_dim = pr.w.min(pr.h);
                        let scale_fit = (max_dim / (380.0 * k)).clamp(0.45, 0.90);
                        let layout = compute_radial_layout(
                            slices.len(),
                            ws.size.unwrap_or(st.draft.settings.size) * scale_fit,
                            st.draft.settings.icon_size * scale_fit,
                            st.draft.settings.tile_spacing * scale_fit,
                            st.draft.settings.inner_ratio,
                            max_dim / k,
                        );
                        let cx = (pr.x + pr.w / 2.0).round() as i32;
                        let cy = (pr.y + pr.h / 2.0).round() as i32;
                        match hit_test_tiles(
                            st.draft.settings.selection_mode,
                            (cx, cy),
                            (x.round() as i32, y.round() as i32),
                            layout,
                            k,
                            slices.len(),
                        ) {
                            HitResult::Center => new_prev_ctr = true,
                            HitResult::Slice(i) => new_prev_hov = Some(i),
                            HitResult::None => {}
                        }
                    }
                }
                let changed = new_hov != st.hovered
                    || new_prev_hov != st.preview_hover
                    || new_prev_ctr != st.preview_center_hover;
                st.hovered = new_hov;
                st.preview_hover = new_prev_hov;
                st.preview_center_hover = new_prev_ctr;
                changed
            });
            if dirty {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lp.0 as i16) as f32;
            let y = ((lp.0 >> 16) as i16) as f32;
            let _ = ReleaseCapture();
            let mut handled_drag = false;
            let mut preview_folder_clicked: Option<usize> = None;
            let mut preview_center_clicked = false;

            STATE.with(|s| {
                let mut guard = s.borrow_mut();
                let Some(st) = guard.as_mut() else { return };
                st.pressed = None;
                if st.drag_slider.take().is_some() {
                    handled_drag = true;
                    return;
                }
                if let Some((from_idx, start_y, target_idx)) = st.drag_slice.take() {
                    if (y - start_y).abs() > 6.0 * st.dpi {
                        if let Some(list) = current_slices_mut(st) {
                            if from_idx < list.len() {
                                let item = list.remove(from_idx);
                                let mut dest = target_idx;
                                if dest > from_idx {
                                    dest = dest.saturating_sub(1);
                                }
                                let dest = dest.min(list.len());
                                list.insert(dest, item);
                                st.slice_idx = dest;
                                refresh_preview_icons(st);
                            }
                        }
                        handled_drag = true;
                        return;
                    }
                }
                if st.preview_rect.is_some_and(|pr| pr.contains(x, y)) {
                    if st.preview_center_hover && !st.preview_folder_path.is_empty() {
                        preview_center_clicked = true;
                    } else if let Some(idx) = st.preview_hover {
                        if preview_slices(st)
                            .get(idx)
                            .is_some_and(|s| s.action == Action::Folder)
                        {
                            preview_folder_clicked = Some(idx);
                        }
                    }
                }
            });

            if preview_center_clicked {
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.preview_folder_path.pop();
                        refresh_preview_icons(st);
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            if let Some(idx) = preview_folder_clicked {
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.preview_folder_path.push(idx);
                        refresh_preview_icons(st);
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            if handled_drag {
                sync_edits_from_state();
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }

            let hit = STATE.with(|s| {
                s.borrow().as_ref().and_then(|st| {
                    st.hits
                        .iter()
                        .rev()
                        .find(|(r, _)| r.contains(x, y))
                        .map(|(_, h)| *h)
                })
            });
            if let Some(h) = hit {
                handle_click(h);
            } else {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let dirty = STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.draft != st.saved));
            if dirty {
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.confirm_unsaved_close = true;
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            } else {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
        }
        WM_MOUSELEAVE_MSG => {
            let dirty = STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    let changed = st.hovered.is_some()
                        || st.preview_hover.is_some()
                        || st.preview_center_hover;
                    st.hovered = None;
                    st.preview_hover = None;
                    st.preview_center_hover = false;
                    changed
                } else {
                    false
                }
            });
            if dirty {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_MEM);
            STATE.with(|s| {
                if let Some(mut st) = s.borrow_mut().take() {
                    if !st.font.is_invalid() {
                        let _ = DeleteObject(st.font);
                    }
                    if let Some(b) = st.edit_bg_brush.take() {
                        let _ = DeleteObject(b);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_shortcuts_and_rejects_bare_modifiers() {
        assert_eq!(normalize_vk_chord(0x11, true, false, false, false), None);
        assert_eq!(normalize_vk_chord(0x10, false, false, true, false), None);
        assert_eq!(normalize_vk_chord(0x5B, false, false, false, true), None);
        assert_eq!(
            normalize_vk_chord(b'C' as u32, true, false, false, false).as_deref(),
            Some("ctrl+c")
        );
        assert_eq!(
            normalize_vk_chord(b'S' as u32, true, false, true, false).as_deref(),
            Some("ctrl+shift+s")
        );
        assert_eq!(
            normalize_vk_chord(0x09, false, true, false, false).as_deref(),
            Some("alt+tab")
        );
        assert_eq!(
            normalize_vk_chord(0x44, false, false, false, true).as_deref(),
            Some("win+d")
        );
        assert_eq!(
            normalize_vk_chord(b'A' as u32, true, false, false, false).as_deref(),
            Some("ctrl+a")
        );
        assert_eq!(
            normalize_vk_chord(b'V' as u32, true, false, false, false).as_deref(),
            Some("ctrl+v")
        );
        assert_eq!(
            normalize_vk_chord(b'K' as u32, true, false, true, false).as_deref(),
            Some("ctrl+shift+k")
        );
        assert_eq!(
            normalize_vk_chord(b'N' as u32, true, false, true, false).as_deref(),
            Some("ctrl+shift+n")
        );
        assert_eq!(
            normalize_vk_chord(b'S' as u32, false, true, true, false).as_deref(),
            Some("alt+shift+s")
        );
        assert_eq!(
            normalize_vk_chord(0x2E, true, true, false, false).as_deref(),
            Some("ctrl+alt+delete")
        );
    }

    #[test]
    fn section_reset_preserves_unrelated_sections() {
        let mut cfg = ConfigV1::with_presets();
        cfg.trigger = Trigger::XButton2;
        cfg.settings.hold_ms = 420;
        cfg.settings.theme = "light".into();
        cfg.settings.size = 480.0;
        cfg.workspaces[0].slices[0].label = "Custom Label".into();

        // Resetting Input must NOT reset Appearance or Slices
        reset_section_to_defaults(Section::Input, &mut cfg, 0);
        assert_eq!(cfg.trigger, Trigger::Middle);
        assert_eq!(cfg.settings.hold_ms, 180);
        assert_eq!(cfg.settings.theme, "light");
        assert_eq!(cfg.settings.size, 480.0);
        assert_eq!(cfg.workspaces[0].slices[0].label, "Custom Label");

        // Resetting Appearance must NOT reset Slices
        reset_section_to_defaults(Section::Appearance, &mut cfg, 0);
        assert_eq!(cfg.settings.theme, "dark");
        assert_eq!(cfg.settings.size, 360.0);
        assert_eq!(cfg.workspaces[0].slices[0].label, "Custom Label");
    }

    #[test]
    fn folder_breadcrumb_formats_nested_paths() {
        let mut root = WheelSlice::new("f1", "Utilities", Action::Folder);
        let child = WheelSlice::new("f2", "Dev", Action::Folder);
        root.children.push(child);
        let slices = vec![root];
        assert_eq!(folder_breadcrumb_label(&slices, &[0]), "Utilities");
        assert_eq!(folder_breadcrumb_label(&slices, &[0, 0]), "Utilities > Dev");
    }

    #[test]
    fn ctrl_backspace_word_boundary_handles_words_spaces_and_punctuation() {
        let u16s = |s: &str| -> Vec<u16> { s.encode_utf16().collect() };
        assert_eq!(previous_word_start_u16(&u16s("hello world"), 11), 6);
        assert_eq!(previous_word_start_u16(&u16s("hello   "), 8), 0);
        assert_eq!(
            previous_word_start_u16(&u16s("ms-settings:bluetooth"), 21),
            12
        );
        assert_eq!(previous_word_start_u16(&u16s("ms-settings:"), 12), 11);
        assert_eq!(previous_word_start_u16(&u16s("ctrl+shift+k"), 12), 11);
        assert_eq!(previous_word_start_u16(&u16s(""), 0), 0);
    }
}
