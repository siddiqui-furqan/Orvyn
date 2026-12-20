use crate::config::{self, Action, ConfigV1, StorageKind, Trigger, Workspace};
use crate::icons::{self, SliceIcon};
use crate::mouse_hook;
use crate::render::{self, round_rect_path, solid, Scene, TextEngine, WheelTile};
use crate::selection::{compute_radial_layout, hit_test_tiles, HitResult};
use crate::ui_theme::{
    apply_dark_titlebar, current_process_memory, draw_button_ex, draw_card, draw_toggle,
    middle_truncate, open_external_url, present_pixmap_to_hdc, FRect, ProcessMemoryInfo, UiPalette,
};
use crate::vector_icons;
use std::cell::RefCell;
use std::mem::size_of;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const TIMER_MEM: usize = 1;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const GITHUB_URL: &str = "https://github.com/siddiqui-furqan";

pub const WM_DASHBOARD_TRY_WHEEL: u32 = WM_APP + 30;
pub const WM_DASHBOARD_OPEN_SETTINGS: u32 = WM_APP + 31;
pub const WM_DASHBOARD_FINISH_ONBOARDING: u32 = WM_APP + 32;
pub const WM_DASHBOARD_SELECT_WORKSPACE: u32 = WM_APP + 33;
pub const WM_DASHBOARD_TOGGLE_ENABLED: u32 = WM_APP + 34;
pub const WM_DASHBOARD_TOGGLE_AUTOSTART: u32 = WM_APP + 35;
pub const WM_DASHBOARD_TOGGLE_SHOW_ON_LAUNCH: u32 = WM_APP + 36;
pub const WM_DASHBOARD_OPEN_ABOUT: u32 = WM_APP + 37;
pub const WM_DASHBOARD_QUIT: u32 = WM_APP + 38;

const CLS_DASHBOARD: PCWSTR = w!("OrvynDashboardWnd");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DashboardMode {
    Welcome,
    Dashboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitTarget {
    TryWheel,
    OpenSettings,
    FinishSetup,
    ToggleEnabled,
    ToggleAutostart,
    ToggleShowOnLaunch,
    OpenAbout,
    GitHubLink,
    StartTour,
    TourPrev,
    TourNext,
    Quit,
    WorkspacePill(usize),
}

const TOUR_STEPS: &[(&str, &str, &[&str])] = &[
    (
        "1. Radial Wheel Interaction",
        "Hold your mouse trigger anywhere to summon the wheel.",
        &[
            "• Hold Trigger + Move + Release: launch the aimed tile.",
            "• Flick quickly beyond the threshold to open immediately.",
            "• Quick tap passes through as a normal mouse click.",
            "• Center hub cancels or returns up one folder level.",
        ],
    ),
    (
        "2. Adding & Editing Slices",
        "Customize up to 12 slices per wheel level in Settings -> Slices.",
        &[
            "• Click '+ Add Slice' and type the label immediately.",
            "• Choose Shortcut, App, File, URL/URI, Folder, or Workspace.",
            "• Drag rows to reorder or use Up / Down buttons.",
            "• Select Auto, Native, Vector, or Custom icons with live preview.",
        ],
    ),
    (
        "3. Folders & Nested Submenus",
        "Organize related tools cleanly up to 4 levels deep.",
        &[
            "• Add a Folder slice or change any slice's type to Folder.",
            "• Hover or release on a Folder tile to open its submenu.",
            "• Click 'Open Folder >' in Settings to edit nested slices.",
            "• Press Esc, Backspace, or Right-Click to go back up.",
        ],
    ),
    (
        "4. Workspaces & Contexts",
        "Switch between separate wheel layouts for Work, Gaming, or Coding.",
        &[
            "• Create, duplicate, rename, or delete in Settings -> Workspaces.",
            "• Assign per-workspace icons, accent colors, and hotkeys.",
            "• Switch via Dashboard pills, Tray menu, Scroll Wheel, or keys 1-9.",
        ],
    ),
    (
        "5. Shortcuts & Input Settings",
        "Record multi-key shortcuts or browse built-in Windows suggestions.",
        &[
            "• Supports Ctrl, Alt, Shift, Win combos + manual chord entry.",
            "• Note: Windows reserves Ctrl+Shift+Esc (Task Manager) & Win+L.",
            "• Supports web URLs and Windows URIs like ms-settings:bluetooth.",
        ],
    ),
    (
        "6. Settings & System Tray",
        "Orvyn stays lightweight in your Windows system tray.",
        &[
            "• Closing Dashboard or Settings keeps Orvyn running in the tray.",
            "• Right-click the tray icon for Quick Settings, Workspaces, or Quit.",
            "• You can replay this tour anytime from Dashboard or Advanced.",
        ],
    ),
];

struct DashboardState {
    hwnd: HWND,
    ctl_hwnd: HWND,
    mode: DashboardMode,
    cfg: ConfigV1,
    autostart: bool,
    hook_enabled: bool,
    hook_error: Option<String>,
    mem_info: ProcessMemoryInfo,
    dpi: f32,
    text: TextEngine,
    pm: Option<Pixmap>,
    bgra: Vec<u8>,
    hovered: Option<HitTarget>,
    pressed: Option<HitTarget>,
    kbd_focus: Option<HitTarget>,
    tour_step: usize,
    preview_hover: Option<usize>,
    preview_center_hover: bool,
    preview_icons: Vec<SliceIcon>,
    hit_boxes: Vec<(FRect, HitTarget)>,
    preview_rect: Option<FRect>,
}

thread_local! {
    static DASH: RefCell<Option<DashboardState>> = const { RefCell::new(None) };
}

fn trigger_label(t: Trigger) -> &'static str {
    match t {
        Trigger::Middle => "Middle Mouse Button",
        Trigger::XButton1 => "Custom: Mouse Back (XButton1)",
        Trigger::XButton2 => "Custom: Mouse Forward (XButton2)",
        Trigger::ShiftRight => "Custom: Shift + Right Hold",
    }
}

fn theme_label(theme: &str) -> &'static str {
    match theme {
        "light" => "Frosted Light",
        "auto" => "Auto (System)",
        _ => "Midnight Dark",
    }
}

pub unsafe fn open_dashboard_window(
    ctl_hwnd: HWND,
    cfg: &ConfigV1,
    mode: DashboardMode,
    autostart: bool,
    hook_enabled: bool,
    hook_error: Option<String>,
) {
    let existing = DASH.with(|d| d.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        if IsWindow(hwnd).as_bool() {
            DASH.with(|d| {
                if let Some(st) = d.borrow_mut().as_mut() {
                    st.mode = mode;
                    if mode == DashboardMode::Welcome {
                        st.tour_step = 0;
                    }
                    st.cfg = cfg.clone();
                    st.autostart = autostart;
                    st.hook_enabled = hook_enabled;
                    st.hook_error = hook_error.clone();
                    st.mem_info = current_process_memory();
                    st.preview_icons = icons::resolve_slice_icons(
                        &st.cfg.active_workspace_ref().slices,
                        Some(hwnd.0 as isize),
                        st.cfg.settings.show_icons,
                    );
                }
            });
            apply_dark_titlebar(hwnd, cfg.effective_dark());
            let title = if mode == DashboardMode::Welcome {
                w!("Welcome to Orvyn")
            } else {
                w!("Orvyn")
            };
            let _ = SetWindowTextW(hwnd, title);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetTimer(hwnd, TIMER_MEM, 2500, None);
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
        lpfnWndProc: Some(dashboard_proc),
        hInstance: hinst,
        hIcon: app_icon,
        hIconSm: app_icon,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        lpszClassName: CLS_DASHBOARD,
        ..Default::default()
    };
    RegisterClassExW(&wc);

    let title = if mode == DashboardMode::Welcome {
        w!("Welcome to Orvyn")
    } else {
        w!("Orvyn")
    };
    let Ok(hwnd) = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        CLS_DASHBOARD,
        title,
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        920,
        640,
        None,
        None,
        hinst,
        None,
    ) else {
        return;
    };

    let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
    let w = (920.0 * dpi).round() as i32;
    let h = (640.0 * dpi).round() as i32;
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
    apply_dark_titlebar(hwnd, cfg.effective_dark());

    let preview_icons = icons::resolve_slice_icons(
        &cfg.active_workspace_ref().slices,
        Some(hwnd.0 as isize),
        cfg.settings.show_icons,
    );
    let mut text = TextEngine::new();
    text.set_font(&cfg.settings.font_family);

    let st = DashboardState {
        hwnd,
        ctl_hwnd,
        mode,
        cfg: cfg.clone(),
        autostart,
        hook_enabled,
        hook_error,
        mem_info: current_process_memory(),
        dpi,
        text,
        pm: None,
        bgra: Vec::new(),
        hovered: None,
        pressed: None,
        kbd_focus: None,
        tour_step: 0,
        preview_hover: None,
        preview_center_hover: false,
        preview_icons,
        hit_boxes: Vec::new(),
        preview_rect: None,
    };
    DASH.with(|d| *d.borrow_mut() = Some(st));
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetTimer(hwnd, TIMER_MEM, 2500, None);
}

pub unsafe fn refresh_dashboard_if_open(
    cfg: &ConfigV1,
    autostart: bool,
    hook_enabled: bool,
    hook_error: Option<String>,
) {
    DASH.with(|d| {
        let mut guard = d.borrow_mut();
        let Some(st) = guard.as_mut() else { return };
        if !IsWindow(st.hwnd).as_bool() {
            return;
        }
        st.cfg = cfg.clone();
        st.autostart = autostart;
        st.hook_enabled = hook_enabled;
        st.hook_error = hook_error;
        st.preview_icons = icons::resolve_slice_icons(
            &st.cfg.active_workspace_ref().slices,
            Some(st.hwnd.0 as isize),
            st.cfg.settings.show_icons,
        );
        apply_dark_titlebar(st.hwnd, cfg.effective_dark());
        let _ = InvalidateRect(st.hwnd, None, false);
    });
}

#[allow(dead_code)]
pub unsafe fn hide_dashboard_window() {
    DASH.with(|d| {
        if let Some(st) = d.borrow().as_ref() {
            if IsWindow(st.hwnd).as_bool() {
                let _ = ShowWindow(st.hwnd, SW_HIDE);
            }
        }
    });
}

pub unsafe fn destroy_dashboard_window() {
    let hwnd = DASH.with(|d| d.borrow_mut().take().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

#[allow(dead_code)]
pub fn is_dashboard_visible() -> bool {
    DASH.with(|d| {
        d.borrow().as_ref().is_some_and(|st| unsafe {
            IsWindow(st.hwnd).as_bool() && IsWindowVisible(st.hwnd).as_bool()
        })
    })
}

fn render_dashboard(st: &mut DashboardState, width: u32, height: u32) {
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
    let Some(mut pm_owned) = st.pm.take() else {
        return;
    };
    let pm = &mut pm_owned;

    let k = st.dpi;
    let dark = st.cfg.effective_dark();
    let accent = st.cfg.effective_accent_rgb();
    let pal = UiPalette::for_theme(dark, accent);

    pm.fill(tiny_skia::Color::from_rgba8(
        pal.bg[0], pal.bg[1], pal.bg[2], 255,
    ));

    st.hit_boxes.clear();
    let w = width as f32;
    let h = height as f32;
    let pad = 24.0 * k;

    // Header strip: Orvyn logo lockup + Running status pill
    if let Some(logo) = vector_icons::brand_logo_pixmap(dark) {
        let lw = 128.0 * k;
        let lh = lw * (logo.height() as f32 / logo.width() as f32);
        vector_icons::draw_brand_pixmap(pm, logo, pad - 4.0 * k, pad - 4.0 * k, lw, lh, 1.0);
    } else {
        st.text.draw_left(
            pm,
            "Orvyn",
            pad,
            pad + 14.0 * k,
            22.0 * k,
            200.0 * k,
            pal.text,
            1.0,
        );
    }

    let status_ok = st.hook_enabled && st.hook_error.is_none();
    let status_text = if st.hook_error.is_some() {
        "Hook Failed"
    } else if st.hook_enabled {
        "Running in Background"
    } else {
        "Paused"
    };
    let status_col = if st.hook_error.is_some() {
        pal.danger
    } else if st.hook_enabled {
        pal.success
    } else {
        pal.warning
    };
    let pill_w = st.text.width(status_text, 11.5 * k) + 34.0 * k;
    let pill_h = 28.0 * k;
    let pill_x = w - pad - pill_w;
    let pill_y = pad + 4.0 * k;
    if let Some(pp) = round_rect_path(pill_x, pill_y, pill_w, pill_h, pill_h / 2.0) {
        pm.fill_path(
            &pp,
            &solid(pal.card, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &pp,
            &solid(pal.border, 0.9),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if let Some(dot) =
        tiny_skia::PathBuilder::from_circle(pill_x + 14.0 * k, pill_y + pill_h / 2.0, 4.0 * k)
    {
        pm.fill_path(
            &dot,
            &solid(status_col, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    st.text.draw_left(
        pm,
        status_text,
        pill_x + 24.0 * k,
        pill_y + pill_h / 2.0,
        11.5 * k,
        pill_w - 28.0 * k,
        pal.text,
        0.95,
    );

    // Unobtrusive process RAM pill beside status pill
    let ram_text = format!("RAM: {:.1} MB", st.mem_info.working_set_mb);
    let ram_w = st.text.width(&ram_text, 11.0 * k) + 22.0 * k;
    let ram_x = pill_x - 10.0 * k - ram_w;
    if let Some(rp) = round_rect_path(ram_x, pill_y, ram_w, pill_h, pill_h / 2.0) {
        pm.fill_path(
            &rp,
            &solid(pal.card, 0.92),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &rp,
            &solid(pal.border, 0.75),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    st.text.draw(
        pm,
        &ram_text,
        ram_x + ram_w / 2.0,
        pill_y + pill_h / 2.0,
        11.0 * k,
        ram_w - 10.0 * k,
        pal.text_dim,
        0.92,
    );

    // Split body
    let top_y = pad + 52.0 * k;
    let footer_h = 56.0 * k;
    let body_h = (h - top_y - footer_h - 10.0 * k).max(200.0 * k);
    let left_w = ((w - pad * 2.0) * 0.55 - 10.0 * k).max(280.0 * k);
    let right_x = pad + left_w + 16.0 * k;
    let right_w = (w - right_x - pad).max(220.0 * k);

    // Right Card: Live Radial Wheel Preview + Try Wheel button
    let preview_card = FRect::new(right_x, top_y, right_w, body_h);
    draw_card(pm, preview_card, 12.0 * k, k, &pal);
    st.text.draw_left(
        pm,
        "Live Wheel Preview",
        right_x + 18.0 * k,
        top_y + 22.0 * k,
        13.5 * k,
        right_w - 110.0 * k,
        pal.text,
        0.98,
    );
    let ws_ref = st.cfg.active_workspace_ref();
    let count_lbl = format!("{} tiles", ws_ref.slices.len());
    let cw = st.text.width(&count_lbl, 10.5 * k) + 16.0 * k;
    if let Some(cp) = round_rect_path(
        right_x + right_w - 18.0 * k - cw,
        top_y + 12.0 * k,
        cw,
        20.0 * k,
        10.0 * k,
    ) {
        pm.fill_path(
            &cp,
            &solid(pal.elevated, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    st.text.draw(
        pm,
        &count_lbl,
        right_x + right_w - 18.0 * k - cw / 2.0,
        top_y + 22.0 * k,
        10.5 * k,
        cw - 6.0 * k,
        pal.text_dim,
        0.94,
    );
    st.text.draw_left(
        pm,
        "Hover tiles to inspect labels and folder badges",
        right_x + 18.0 * k,
        top_y + 41.0 * k,
        11.0 * k,
        right_w - 36.0 * k,
        pal.text_muted,
        0.90,
    );

    let prev_box = FRect::new(
        right_x + 12.0 * k,
        top_y + 54.0 * k,
        right_w - 24.0 * k,
        (body_h - 116.0 * k).max(120.0 * k),
    );
    if let Some(well) = round_rect_path(prev_box.x, prev_box.y, prev_box.w, prev_box.h, 10.0 * k) {
        pm.fill_path(
            &well,
            &solid(pal.bg, 0.72),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &well,
            &solid(pal.border, 0.55),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    st.preview_rect = Some(prev_box);
    render_preview_wheel(pm, prev_box, st, k);

    let try_btn = FRect::new(
        right_x + 18.0 * k,
        top_y + body_h - 48.0 * k,
        right_w - 36.0 * k,
        34.0 * k,
    );
    draw_button_ex(
        pm,
        &mut st.text,
        try_btn,
        "Try Radial Wheel Now",
        false,
        false,
        st.hovered == Some(HitTarget::TryWheel),
        st.pressed == Some(HitTarget::TryWheel),
        !status_ok,
        k,
        &pal,
    );
    st.hit_boxes.push((try_btn, HitTarget::TryWheel));

    // Left Column (proportional 3-card stack)
    let gap = 14.0 * k;
    let c1_h = (body_h * 0.31).max(128.0 * k);
    let c2_h = (body_h * 0.27).max(110.0 * k);
    let c3_h = (body_h - c1_h - c2_h - gap * 2.0).max(110.0 * k);

    if st.mode == DashboardMode::Welcome {
        let step_idx = st.tour_step.min(TOUR_STEPS.len() - 1);
        let (step_title, step_sub, step_lines) = TOUR_STEPS[step_idx];
        let hero_h = (c1_h + c2_h * 0.55).max(188.0 * k);
        let hero = FRect::new(pad, top_y, left_w, hero_h);
        draw_card(pm, hero, 12.0 * k, k, &pal);
        st.text.draw_left(
            pm,
            &format!(
                "Guided Tour  •  Step {} of {}",
                step_idx + 1,
                TOUR_STEPS.len()
            ),
            hero.x + 18.0 * k,
            hero.y + 20.0 * k,
            11.0 * k,
            hero.w - 36.0 * k,
            pal.accent,
            0.98,
        );
        st.text.draw_left(
            pm,
            step_title,
            hero.x + 18.0 * k,
            hero.y + 42.0 * k,
            16.5 * k,
            hero.w - 36.0 * k,
            pal.text,
            1.0,
        );
        st.text.draw_left(
            pm,
            step_sub,
            hero.x + 18.0 * k,
            hero.y + 66.0 * k,
            11.5 * k,
            hero.w - 36.0 * k,
            pal.text_dim,
            0.95,
        );
        for (li, line) in step_lines.iter().enumerate() {
            st.text.draw_left(
                pm,
                line,
                hero.x + 18.0 * k,
                hero.y + 92.0 * k + li as f32 * 20.0 * k,
                11.0 * k,
                hero.w - 36.0 * k,
                pal.text_muted,
                0.94,
            );
        }

        let nav_y = hero.y + hero.h - 38.0 * k;
        let b_prev = FRect::new(hero.x + 18.0 * k, nav_y, 88.0 * k, 28.0 * k);
        let b_next = FRect::new(hero.x + 114.0 * k, nav_y, 96.0 * k, 28.0 * k);
        draw_button_ex(
            pm,
            &mut st.text,
            b_prev,
            "< Previous",
            false,
            false,
            st.hovered == Some(HitTarget::TourPrev),
            st.pressed == Some(HitTarget::TourPrev),
            step_idx == 0,
            k,
            &pal,
        );
        draw_button_ex(
            pm,
            &mut st.text,
            b_next,
            if step_idx + 1 >= TOUR_STEPS.len() {
                "Finish"
            } else {
                "Next >"
            },
            true,
            false,
            st.hovered == Some(HitTarget::TourNext),
            st.pressed == Some(HitTarget::TourNext),
            false,
            k,
            &pal,
        );
        st.hit_boxes.push((b_prev, HitTarget::TourPrev));
        st.hit_boxes.push((b_next, HitTarget::TourNext));

        let opt_y = top_y + hero_h + gap;
        let opt_h = (body_h - hero_h - gap).max(118.0 * k);
        let ws_card = FRect::new(pad, opt_y, left_w, opt_h);
        draw_card(pm, ws_card, 12.0 * k, k, &pal);
        st.text.draw_left(
            pm,
            &format!(
                "Active Workspace: {}  •  Trigger: {}",
                st.cfg.active_workspace_ref().name,
                trigger_label(st.cfg.trigger)
            ),
            ws_card.x + 18.0 * k,
            ws_card.y + 22.0 * k,
            12.0 * k,
            ws_card.w - 36.0 * k,
            pal.text,
            0.98,
        );
        draw_workspace_pills(
            pm,
            ws_card.x + 18.0 * k,
            ws_card.y + 44.0 * k,
            ws_card.w - 36.0 * k,
            st,
            k,
            &pal,
        );
        st.text.draw_left(
            pm,
            "Start automatically with Windows",
            ws_card.x + 18.0 * k,
            ws_card.y + opt_h - 24.0 * k,
            11.5 * k,
            ws_card.w - 90.0 * k,
            pal.text_dim,
            0.95,
        );
        let tog = FRect::new(
            ws_card.x + ws_card.w - 60.0 * k,
            ws_card.y + opt_h - 34.0 * k,
            42.0 * k,
            22.0 * k,
        );
        draw_toggle(
            pm,
            tog,
            st.autostart,
            st.hovered == Some(HitTarget::ToggleAutostart),
            k,
            &pal,
        );
        st.hit_boxes.push((tog, HitTarget::ToggleAutostart));
    } else {
        let status_card = FRect::new(pad, top_y, left_w, c1_h);
        draw_card(pm, status_card, 12.0 * k, k, &pal);
        st.text.draw_left(
            pm,
            "Mouse Trigger & Hook",
            status_card.x + 18.0 * k,
            status_card.y + 24.0 * k,
            14.0 * k,
            status_card.w - 90.0 * k,
            pal.text,
            0.98,
        );
        let tog_en = FRect::new(
            status_card.x + status_card.w - 60.0 * k,
            status_card.y + 15.0 * k,
            42.0 * k,
            22.0 * k,
        );
        draw_toggle(
            pm,
            tog_en,
            st.hook_enabled,
            st.hovered == Some(HitTarget::ToggleEnabled),
            k,
            &pal,
        );
        st.hit_boxes.push((tog_en, HitTarget::ToggleEnabled));

        st.text.draw_left(
            pm,
            &format!(
                "Trigger: {}  •  Hold {} ms",
                trigger_label(st.cfg.trigger),
                st.cfg.settings.hold_ms
            ),
            status_card.x + 18.0 * k,
            status_card.y + 52.0 * k,
            11.8 * k,
            status_card.w - 36.0 * k,
            pal.text_dim,
            0.95,
        );
        let diag = mouse_hook::diagnostics();
        let diag_str = if let Some(err) = &st.hook_error {
            format!("Hook error: {err}")
        } else {
            format!(
                "Hook active  •  Physical down: {}  •  Injected seen: {}",
                diag.down_physical, diag.down_injected
            )
        };
        st.text.draw_left(
            pm,
            &diag_str,
            status_card.x + 18.0 * k,
            status_card.y + 76.0 * k,
            11.0 * k,
            status_card.w - 36.0 * k,
            if st.hook_error.is_some() {
                pal.danger
            } else {
                pal.text_muted
            },
            0.92,
        );
        let storage = config::storage_info();
        let path_short = middle_truncate(&storage.data_dir.to_string_lossy(), 36);
        let mode_lbl = match storage.kind {
            StorageKind::Portable => "Portable",
            StorageKind::Installed => "Installed",
        };
        let env_str = format!(
            "Theme: {}  •  {} Mode ({})",
            theme_label(&st.cfg.settings.theme),
            mode_lbl,
            path_short
        );
        st.text.draw_left(
            pm,
            &env_str,
            status_card.x + 18.0 * k,
            status_card.y + 100.0 * k,
            10.6 * k,
            status_card.w - 36.0 * k,
            pal.text_muted,
            0.90,
        );

        let ws_card = FRect::new(pad, top_y + c1_h + gap, left_w, c2_h);
        draw_card(pm, ws_card, 12.0 * k, k, &pal);
        st.text.draw_left(
            pm,
            &format!("Active Workspace: {}", st.cfg.active_workspace_ref().name),
            ws_card.x + 18.0 * k,
            ws_card.y + 22.0 * k,
            13.0 * k,
            ws_card.w - 36.0 * k,
            pal.text,
            0.98,
        );
        draw_workspace_pills(
            pm,
            ws_card.x + 18.0 * k,
            ws_card.y + 46.0 * k,
            ws_card.w - 36.0 * k,
            st,
            k,
            &pal,
        );

        let pref_card = FRect::new(pad, ws_card.y + c2_h + gap, left_w, c3_h);
        draw_card(pm, pref_card, 12.0 * k, k, &pal);
        st.text.draw_left(
            pm,
            "Start with Windows",
            pref_card.x + 18.0 * k,
            pref_card.y + 26.0 * k,
            12.2 * k,
            pref_card.w - 90.0 * k,
            pal.text,
            0.96,
        );
        let tog_auto = FRect::new(
            pref_card.x + pref_card.w - 60.0 * k,
            pref_card.y + 15.0 * k,
            42.0 * k,
            22.0 * k,
        );
        draw_toggle(
            pm,
            tog_auto,
            st.autostart,
            st.hovered == Some(HitTarget::ToggleAutostart),
            k,
            &pal,
        );
        st.hit_boxes.push((tog_auto, HitTarget::ToggleAutostart));

        st.text.draw_left(
            pm,
            "Show dashboard on every launch",
            pref_card.x + 18.0 * k,
            pref_card.y + 64.0 * k,
            12.2 * k,
            pref_card.w - 90.0 * k,
            pal.text,
            0.96,
        );
        let tog_show = FRect::new(
            pref_card.x + pref_card.w - 60.0 * k,
            pref_card.y + 53.0 * k,
            42.0 * k,
            22.0 * k,
        );
        draw_toggle(
            pm,
            tog_show,
            st.cfg.settings.show_dashboard_on_launch,
            st.hovered == Some(HitTarget::ToggleShowOnLaunch),
            k,
            &pal,
        );
        st.hit_boxes.push((tog_show, HitTarget::ToggleShowOnLaunch));

        st.text.draw_left(
            pm,
            "Closing this window keeps Orvyn in the tray. Use Quit to exit.",
            pref_card.x + 18.0 * k,
            pref_card.y + pref_card.h - 20.0 * k,
            10.8 * k,
            pref_card.w - 36.0 * k,
            pal.text_muted,
            0.90,
        );
    }

    // Bottom Action Bar
    let bar_y = h - footer_h + 6.0 * k;
    let btn_h = 34.0 * k;
    let btn_settings = FRect::new(pad, bar_y, 134.0 * k, btn_h);
    draw_button_ex(
        pm,
        &mut st.text,
        btn_settings,
        "Open Settings",
        st.mode == DashboardMode::Dashboard,
        false,
        st.hovered == Some(HitTarget::OpenSettings),
        st.pressed == Some(HitTarget::OpenSettings),
        false,
        k,
        &pal,
    );
    st.hit_boxes.push((btn_settings, HitTarget::OpenSettings));

    let btn_about = FRect::new(pad + 144.0 * k, bar_y, 118.0 * k, btn_h);
    draw_button_ex(
        pm,
        &mut st.text,
        btn_about,
        "About & Help",
        false,
        false,
        st.hovered == Some(HitTarget::OpenAbout),
        st.pressed == Some(HitTarget::OpenAbout),
        false,
        k,
        &pal,
    );
    st.hit_boxes.push((btn_about, HitTarget::OpenAbout));

    let attr_x = if st.mode == DashboardMode::Dashboard {
        let btn_tour = FRect::new(btn_about.x + btn_about.w + 10.0 * k, bar_y, 96.0 * k, btn_h);
        draw_button_ex(
            pm,
            &mut st.text,
            btn_tour,
            "Start Tour",
            false,
            false,
            st.hovered == Some(HitTarget::StartTour),
            st.pressed == Some(HitTarget::StartTour),
            false,
            k,
            &pal,
        );
        st.hit_boxes.push((btn_tour, HitTarget::StartTour));
        btn_tour.x + btn_tour.w + 16.0 * k
    } else {
        btn_about.x + btn_about.w + 18.0 * k
    };
    let right_limit = if st.mode == DashboardMode::Welcome {
        w - pad - 172.0 * k
    } else {
        w - pad - 134.0 * k
    };
    if right_limit - attr_x > 165.0 * k {
        let by_text = "Created by Furqan  •  ";
        let by_w = st.text.width(by_text, 11.0 * k);
        st.text.draw_left(
            pm,
            by_text,
            attr_x,
            bar_y + btn_h / 2.0,
            11.0 * k,
            by_w + 4.0 * k,
            pal.text_muted,
            0.88,
        );
        let gh_text = "github.com/siddiqui-furqan";
        let gh_w = st.text.width(gh_text, 11.0 * k) + 8.0 * k;
        let gh_r = FRect::new(
            attr_x + by_w,
            bar_y + 4.0 * k,
            gh_w.min(right_limit - (attr_x + by_w)),
            btn_h - 8.0 * k,
        );
        let gh_hov = st.hovered == Some(HitTarget::GitHubLink);
        st.text.draw_left(
            pm,
            gh_text,
            gh_r.x + 2.0 * k,
            bar_y + btn_h / 2.0,
            11.0 * k,
            gh_r.w,
            if gh_hov { pal.text } else { pal.accent },
            if gh_hov { 1.0 } else { 0.92 },
        );
        st.hit_boxes.push((gh_r, HitTarget::GitHubLink));
    }

    if st.mode == DashboardMode::Welcome {
        let btn_finish = FRect::new(w - pad - 140.0 * k, bar_y, 140.0 * k, btn_h);
        draw_button_ex(
            pm,
            &mut st.text,
            btn_finish,
            "Skip / Finish",
            false,
            false,
            st.hovered == Some(HitTarget::FinishSetup),
            st.pressed == Some(HitTarget::FinishSetup),
            false,
            k,
            &pal,
        );
        st.hit_boxes.push((btn_finish, HitTarget::FinishSetup));
    } else {
        let btn_quit = FRect::new(w - pad - 118.0 * k, bar_y, 118.0 * k, btn_h);
        draw_button_ex(
            pm,
            &mut st.text,
            btn_quit,
            "Quit Orvyn",
            false,
            true,
            st.hovered == Some(HitTarget::Quit),
            st.pressed == Some(HitTarget::Quit),
            false,
            k,
            &pal,
        );
        st.hit_boxes.push((btn_quit, HitTarget::Quit));
    }
    if let Some(kf) = st.kbd_focus {
        if let Some((fr, _)) = st.hit_boxes.iter().rev().find(|(_, h)| *h == kf) {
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
                    &tiny_skia::Stroke {
                        width: 2.0 * k,
                        ..tiny_skia::Stroke::default()
                    },
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
    }
    st.pm = Some(pm_owned);
}

fn draw_workspace_pills(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    max_w: f32,
    st: &mut DashboardState,
    k: f32,
    pal: &UiPalette,
) {
    let mut cx = x;
    let mut cy = y;
    let ph = 30.0 * k;
    for (idx, ws) in st.cfg.workspaces.iter().take(6).enumerate() {
        let pw = (st.text.width(&ws.name, 11.5 * k) + 34.0 * k).min(140.0 * k);
        if cx + pw > x + max_w {
            cx = x;
            cy += ph + 6.0 * k;
        }
        let r = FRect::new(cx, cy, pw, ph);
        let active = ws.id == st.cfg.active_workspace;
        let hov = st.hovered == Some(HitTarget::WorkspacePill(idx));
        let ws_col = ws
            .accent
            .as_deref()
            .and_then(config::parse_hex_rgb)
            .unwrap_or(pal.accent);
        if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, 8.0 * k) {
            let bg = if active {
                ws_col
            } else if hov {
                pal.elevated
            } else {
                pal.bg
            };
            pm.fill_path(
                &p,
                &solid(bg, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            if !active {
                pm.stroke_path(
                    &p,
                    &solid(if hov { pal.text_muted } else { pal.border }, 0.9),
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
            render::readable_foreground(ws_col)
        } else {
            pal.text
        };
        let ico = ws.icon.as_deref().unwrap_or("workspace");
        vector_icons::draw_vector_icon(pm, ico, r.x + 15.0 * k, r.y + ph / 2.0, 13.0 * k, fg, 0.95);
        st.text.draw_left(
            pm,
            &ws.name,
            r.x + 26.0 * k,
            r.y + ph / 2.0,
            11.5 * k,
            (pw - 32.0 * k).max(16.0),
            fg,
            0.98,
        );
        st.hit_boxes.push((r, HitTarget::WorkspacePill(idx)));
        cx += pw + 8.0 * k;
    }
}

fn render_preview_wheel(pm: &mut Pixmap, rect: FRect, st: &mut DashboardState, k: f32) {
    let pw = (rect.w.round() as u32).max(64);
    let ph = (rect.h.round() as u32).max(64);
    let Some(mut sub_pm) = Pixmap::new(pw, ph) else {
        return;
    };

    let ws: &Workspace = st.cfg.active_workspace_ref();
    let max_dim = pw.min(ph) as f32;
    let scale_fit = (max_dim / (370.0 * k)).clamp(0.45, 0.88);
    let layout = compute_radial_layout(
        ws.slices.len(),
        st.cfg.effective_size() * scale_fit,
        st.cfg.settings.icon_size * scale_fit,
        st.cfg.settings.tile_spacing * scale_fit,
        st.cfg.settings.inner_ratio,
        max_dim / k,
    );

    let tiles: Vec<WheelTile> = ws
        .slices
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let fallback_icon =
                SliceIcon::Vector(vector_icons::smart_vector_icon_for_slice(s).into());
            let icon = st.preview_icons.get(i).unwrap_or(&fallback_icon);
            WheelTile {
                label: &s.label,
                description: s.description.as_deref(),
                icon: unsafe { &*(icon as *const SliceIcon) },
                is_folder: s.action == Action::Folder,
                shortcut_hint: None,
                hover: if st.preview_hover == Some(i) {
                    1.0
                } else {
                    0.0
                },
            }
        })
        .collect();

    let scene = Scene {
        tiles: &tiles,
        theme: st.cfg.effective_theme(),
        dark: st.cfg.effective_dark(),
        accent: st.cfg.effective_accent_rgb(),
        opacity: st.cfg.settings.opacity,
        blur_radius: 0.0,
        font_size: (st.cfg.settings.font_size * scale_fit.max(0.75)).max(10.0),
        anim: 1.0,
        anim_style: st.cfg.effective_anim_style(),
        anim_progress: 1.0,
        k,
        layout,
        center_hover: if st.preview_center_hover { 1.0 } else { 0.0 },
        is_submenu: false,
        center_icon: "orvyn",
        context_pill: Some(&ws.name),
        show_labels: st.cfg.settings.show_labels,
        always_show_labels: st.cfg.settings.always_show_labels,
        draw_scrim: false,
    };
    render::draw(&mut sub_pm, None, &scene, &mut st.text);
    let pp = tiny_skia::PixmapPaint::default();
    pm.draw_pixmap(
        rect.x.round() as i32,
        rect.y.round() as i32,
        sub_pm.as_ref(),
        &pp,
        Transform::identity(),
        None,
    );
}

unsafe extern "system" fn dashboard_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lp.0 as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            mmi.ptMinTrackSize.x = (780.0 * dpi).round() as i32;
            mmi.ptMinTrackSize.y = (540.0 * dpi).round() as i32;
            LRESULT(0)
        }
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            DASH.with(|d| {
                if let Some(st) = d.borrow_mut().as_mut() {
                    render_dashboard(st, w, h);
                    if let Some(pm) = &st.pm {
                        present_pixmap_to_hdc(hdc, pm, &mut st.bgra);
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lp.0 as i16) as f32;
            let y = ((lp.0 >> 16) as i16) as f32;
            let _ = SetCapture(hwnd);
            let changed = DASH.with(|d| {
                let mut guard = d.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };
                let hit = st
                    .hit_boxes
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|(_, t)| *t);
                let dirty = hit != st.pressed || st.kbd_focus.is_some();
                st.kbd_focus = None;
                st.pressed = hit;
                dirty
            });
            if changed {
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
            let changed = DASH.with(|d| {
                let mut guard = d.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };
                let new_hov = st
                    .hit_boxes
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|(_, t)| *t);

                let mut new_prev_hov = None;
                let mut new_prev_ctr = false;
                if let Some(pr) = st.preview_rect {
                    if pr.contains(x, y) {
                        let k = st.dpi;
                        let max_dim = pr.w.min(pr.h);
                        let scale_fit = (max_dim / (370.0 * k)).clamp(0.45, 0.88);
                        let ws = st.cfg.active_workspace_ref();
                        let layout = compute_radial_layout(
                            ws.slices.len(),
                            st.cfg.effective_size() * scale_fit,
                            st.cfg.settings.icon_size * scale_fit,
                            st.cfg.settings.tile_spacing * scale_fit,
                            st.cfg.settings.inner_ratio,
                            max_dim / k,
                        );
                        let cx = (pr.x + pr.w / 2.0).round() as i32;
                        let cy = (pr.y + pr.h / 2.0).round() as i32;
                        match hit_test_tiles(
                            st.cfg.settings.selection_mode,
                            (cx, cy),
                            (x.round() as i32, y.round() as i32),
                            layout,
                            k,
                            ws.slices.len(),
                        ) {
                            HitResult::Center => new_prev_ctr = true,
                            HitResult::Slice(i) => new_prev_hov = Some(i),
                            HitResult::None => {}
                        }
                    }
                }
                let dirty = new_hov != st.hovered
                    || new_prev_hov != st.preview_hover
                    || new_prev_ctr != st.preview_center_hover;
                st.hovered = new_hov;
                st.preview_hover = new_prev_hov;
                st.preview_center_hover = new_prev_ctr;
                dirty
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lp.0 as i16) as f32;
            let y = ((lp.0 >> 16) as i16) as f32;
            let _ = ReleaseCapture();
            let hit = DASH.with(|d| {
                let mut guard = d.borrow_mut();
                let st = guard.as_mut()?;
                st.pressed = None;
                let target = st
                    .hit_boxes
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|(_, t)| *t)?;
                Some((st.ctl_hwnd, target))
            });
            let _ = InvalidateRect(hwnd, None, false);
            if let Some((ctl, target)) = hit {
                match target {
                    HitTarget::TryWheel => {
                        let _ = PostMessageW(ctl, WM_DASHBOARD_TRY_WHEEL, WPARAM(0), LPARAM(0));
                    }
                    HitTarget::OpenSettings => {
                        let _ = PostMessageW(ctl, WM_DASHBOARD_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
                    }
                    HitTarget::OpenAbout => {
                        let _ = PostMessageW(ctl, WM_DASHBOARD_OPEN_ABOUT, WPARAM(0), LPARAM(0));
                    }
                    HitTarget::GitHubLink => {
                        open_external_url(GITHUB_URL);
                    }
                    HitTarget::StartTour => {
                        DASH.with(|d| {
                            if let Some(st) = d.borrow_mut().as_mut() {
                                st.mode = DashboardMode::Welcome;
                                st.tour_step = 0;
                            }
                        });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    HitTarget::TourPrev => {
                        DASH.with(|d| {
                            if let Some(st) = d.borrow_mut().as_mut() {
                                st.tour_step = st.tour_step.saturating_sub(1);
                            }
                        });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    HitTarget::TourNext => {
                        let finish = DASH.with(|d| {
                            if let Some(st) = d.borrow_mut().as_mut() {
                                if st.tour_step + 1 >= TOUR_STEPS.len() {
                                    true
                                } else {
                                    st.tour_step += 1;
                                    false
                                }
                            } else {
                                false
                            }
                        });
                        if finish {
                            let _ = KillTimer(hwnd, TIMER_MEM);
                            DASH.with(|d| {
                                if let Some(st) = d.borrow_mut().as_mut() {
                                    st.pm = None;
                                    st.bgra = Vec::new();
                                }
                            });
                            let _ = ShowWindow(hwnd, SW_HIDE);
                            let _ = PostMessageW(
                                ctl,
                                WM_DASHBOARD_FINISH_ONBOARDING,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        } else {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                    HitTarget::FinishSetup => {
                        let _ = KillTimer(hwnd, TIMER_MEM);
                        DASH.with(|d| {
                            if let Some(st) = d.borrow_mut().as_mut() {
                                st.pm = None;
                                st.bgra = Vec::new();
                            }
                        });
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        let _ =
                            PostMessageW(ctl, WM_DASHBOARD_FINISH_ONBOARDING, WPARAM(0), LPARAM(0));
                    }
                    HitTarget::ToggleEnabled => {
                        let _ =
                            PostMessageW(ctl, WM_DASHBOARD_TOGGLE_ENABLED, WPARAM(0), LPARAM(0));
                    }
                    HitTarget::ToggleAutostart => {
                        let _ =
                            PostMessageW(ctl, WM_DASHBOARD_TOGGLE_AUTOSTART, WPARAM(0), LPARAM(0));
                    }
                    HitTarget::ToggleShowOnLaunch => {
                        let _ = PostMessageW(
                            ctl,
                            WM_DASHBOARD_TOGGLE_SHOW_ON_LAUNCH,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    HitTarget::WorkspacePill(idx) => {
                        let _ = PostMessageW(
                            ctl,
                            WM_DASHBOARD_SELECT_WORKSPACE,
                            WPARAM(idx),
                            LPARAM(0),
                        );
                    }
                    HitTarget::Quit => {
                        let _ = PostMessageW(ctl, WM_DASHBOARD_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            if vk == VK_ESCAPE.0 {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            } else if vk == VK_TAB.0 {
                let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                DASH.with(|d| {
                    if let Some(st) = d.borrow_mut().as_mut() {
                        if !st.hit_boxes.is_empty() {
                            let cur = st
                                .kbd_focus
                                .and_then(|kf| st.hit_boxes.iter().position(|(_, h)| *h == kf));
                            let next = match cur {
                                Some(i) if shift => {
                                    if i == 0 {
                                        st.hit_boxes.len() - 1
                                    } else {
                                        i - 1
                                    }
                                }
                                Some(i) => (i + 1) % st.hit_boxes.len(),
                                None if shift => st.hit_boxes.len() - 1,
                                None => 0,
                            };
                            st.kbd_focus = Some(st.hit_boxes[next].1);
                        }
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
            } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                let hit = DASH.with(|d| d.borrow().as_ref().and_then(|st| st.kbd_focus));
                if let Some(h) = hit {
                    let ctl = DASH.with(|d| d.borrow().as_ref().map(|st| st.ctl_hwnd));
                    if let Some(ctl) = ctl {
                        match h {
                            HitTarget::TryWheel => {
                                let _ =
                                    PostMessageW(ctl, WM_DASHBOARD_TRY_WHEEL, WPARAM(0), LPARAM(0));
                            }
                            HitTarget::OpenSettings => {
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_OPEN_SETTINGS,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::OpenAbout => {
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_OPEN_ABOUT,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::GitHubLink => open_external_url(GITHUB_URL),
                            HitTarget::StartTour => {
                                DASH.with(|d| {
                                    if let Some(st) = d.borrow_mut().as_mut() {
                                        st.mode = DashboardMode::Welcome;
                                        st.tour_step = 0;
                                    }
                                });
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            HitTarget::TourPrev => {
                                DASH.with(|d| {
                                    if let Some(st) = d.borrow_mut().as_mut() {
                                        st.tour_step = st.tour_step.saturating_sub(1);
                                    }
                                });
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            HitTarget::TourNext => {
                                let finish = DASH.with(|d| {
                                    if let Some(st) = d.borrow_mut().as_mut() {
                                        if st.tour_step + 1 >= TOUR_STEPS.len() {
                                            true
                                        } else {
                                            st.tour_step += 1;
                                            false
                                        }
                                    } else {
                                        false
                                    }
                                });
                                if finish {
                                    let _ = KillTimer(hwnd, TIMER_MEM);
                                    let _ = ShowWindow(hwnd, SW_HIDE);
                                    let _ = PostMessageW(
                                        ctl,
                                        WM_DASHBOARD_FINISH_ONBOARDING,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                } else {
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            }
                            HitTarget::FinishSetup => {
                                let _ = KillTimer(hwnd, TIMER_MEM);
                                let _ = ShowWindow(hwnd, SW_HIDE);
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_FINISH_ONBOARDING,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::ToggleEnabled => {
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_TOGGLE_ENABLED,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::ToggleAutostart => {
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_TOGGLE_AUTOSTART,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::ToggleShowOnLaunch => {
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_TOGGLE_SHOW_ON_LAUNCH,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::WorkspacePill(idx) => {
                                let _ = PostMessageW(
                                    ctl,
                                    WM_DASHBOARD_SELECT_WORKSPACE,
                                    WPARAM(idx),
                                    LPARAM(0),
                                );
                            }
                            HitTarget::Quit => {
                                let _ = PostMessageW(ctl, WM_DASHBOARD_QUIT, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                }
            } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                let changed = DASH.with(|d| {
                    if let Some(st) = d.borrow_mut().as_mut() {
                        if st.mode == DashboardMode::Welcome {
                            if vk == VK_LEFT.0 && st.tour_step > 0 {
                                st.tour_step -= 1;
                                return true;
                            } else if vk == VK_RIGHT.0 && st.tour_step + 1 < TOUR_STEPS.len() {
                                st.tour_step += 1;
                                return true;
                            }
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
        icons::WM_ICONS_READY => {
            DASH.with(|d| {
                if let Some(st) = d.borrow_mut().as_mut() {
                    st.preview_icons = icons::resolve_slice_icons(
                        &st.cfg.active_workspace_ref().slices,
                        None,
                        st.cfg.settings.show_icons,
                    );
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_TIMER => {
            if wp.0 == TIMER_MEM && IsWindowVisible(hwnd).as_bool() {
                let changed = DASH.with(|d| {
                    if let Some(st) = d.borrow_mut().as_mut() {
                        let next = current_process_memory();
                        if (next.working_set_mb - st.mem_info.working_set_mb).abs() >= 0.05 {
                            st.mem_info = next;
                            return true;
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
        WM_MOUSELEAVE_MSG => {
            let changed = DASH.with(|d| {
                if let Some(st) = d.borrow_mut().as_mut() {
                    let dirty = st.hovered.is_some()
                        || st.preview_hover.is_some()
                        || st.preview_center_hover;
                    st.hovered = None;
                    st.preview_hover = None;
                    st.preview_center_hover = false;
                    dirty
                } else {
                    false
                }
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_MEM);
            let was_welcome = DASH.with(|d| {
                if let Some(st) = d.borrow_mut().as_mut() {
                    st.pm = None;
                    st.bgra = Vec::new();
                    st.mode == DashboardMode::Welcome
                } else {
                    false
                }
            });
            let ctl = DASH.with(|d| d.borrow().as_ref().map(|st| st.ctl_hwnd));
            let _ = ShowWindow(hwnd, SW_HIDE);
            if was_welcome {
                if let Some(ctl) = ctl {
                    let _ = PostMessageW(ctl, WM_DASHBOARD_FINISH_ONBOARDING, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
