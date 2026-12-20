#![windows_subsystem = "windows"]

mod actions;
mod config;
mod dashboard_ui;
mod discovery;
pub mod file_tools;
pub mod file_tools_drag;
pub mod file_tools_studio;
pub mod file_tools_wheel;
mod gesture;
mod hotkeys;
mod icons;
mod monitor;
mod mouse_hook;
mod render;
mod runtime;
mod selection;
mod settings_ui;
mod toast_ui;
mod ui_design;
mod ui_theme;
pub mod v2_ui;
mod vector_icons;

use actions::{
    execute_action, execute_center_action, replay_click, take_last_action_error, wide,
    WM_ACTION_ERROR,
};
use config::{
    Action, CenterAction, ConfigV1, IconMode, IconRef, Trigger, WheelSlice, WorkspaceSwitchMode,
};
use dashboard_ui::DashboardMode;
use gesture::{
    CancelReason, Event as GestureEvent, Phase as GesturePhase, Point as GesturePoint, Reducer,
    Thresholds, TriggerButton,
};
use hotkeys::{HotkeyAction, HotkeyManager};
use icons::SliceIcon;
use mouse_hook::MouseHook;
use render::{Scene, TextEngine, WheelTile};
use runtime::{EffectRouter, RuntimeCommand};
use selection::{compute_radial_layout, hit_test_tiles, HitResult, RadialLayout};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::time::Instant;
use tiny_skia::Pixmap;
use toast_ui::ToastKind;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, VK_BACK, VK_DOWN, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
    VK_UP,
};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 3;
const WM_ACTIVATE_EXISTING: u32 = WM_APP + 50;
const ID_OPEN_DASHBOARD: usize = 1000;
const ID_OPEN_STUDIO: usize = 1007;
const ID_ENABLE: usize = 1001;
const ID_AUTOSTART: usize = 1002;
const ID_RELOAD: usize = 1004;
const ID_QUIT: usize = 1005;
const ID_SETTINGS: usize = 1006;
const ID_WORKSPACE_BASE: usize = 2000;
const TIMER_ID: usize = 1;

static TASKBAR_MSG: AtomicU32 = AtomicU32::new(0);
static TRAY_ICON: AtomicIsize = AtomicIsize::new(0);
static HOOK_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn hook_error() -> Option<String> {
    HOOK_ERROR.lock().ok().and_then(|g| g.clone())
}

thread_local! {
    static APP: RefCell<Option<App>> = RefCell::new(None);
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

// ------------------------------------------------------------------ GDI buffer

struct Dib {
    hdc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Dib {
    unsafe fn new(w: i32, h: i32) -> Option<Dib> {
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
        let bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(hdc, bmp);
        Some(Dib {
            hdc,
            bmp,
            old,
            bits: bits as *mut u8,
        })
    }

    unsafe fn free(self) {
        SelectObject(self.hdc, self.old);
        let _ = DeleteObject(self.bmp);
        let _ = DeleteDC(self.hdc);
    }
}

/// Grab the pixels under the wheel as RGBA into a reusable buffer using an existing `Dib`.
unsafe fn capture_into(dib: &Dib, x: i32, y: i32, w: i32, h: i32, out: &mut Vec<u8>) {
    let screen = GetDC(None);
    let _ = BitBlt(dib.hdc, 0, 0, w, h, screen, x, y, SRCCOPY);
    ReleaseDC(None, screen);
    let len = (w * h * 4) as usize;
    out.resize(len, 0);
    let src = std::slice::from_raw_parts(dib.bits, len);
    for (s, d) in src.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = 255;
    }
}

// ------------------------------------------------------------------ wheel navigation levels

#[derive(Clone, Debug)]
enum NavLevel {
    Folder {
        title: String,
        slices: Vec<WheelSlice>,
    },
    WorkspaceSlices {
        workspace_id: String,
        name: String,
    },
    WorkspacePicker,
}

// ------------------------------------------------------------------ app state

struct App {
    cfg: ConfigV1,
    read_only_config: bool,
    ctl: HWND,
    overlay: HWND,
    text: TextEngine,
    reducer: Reducer,
    effect_router: EffectRouter,
    hotkeys: HotkeyManager,
    interactive_open: bool,
    gesture_origin: Option<(u64, (i32, i32))>,
    nav_stack: Vec<NavLevel>,
    // while shown
    center: (i32, i32),
    half: i32,
    k: f32,
    layout: RadialLayout,
    pm: Option<Pixmap>,
    backdrop: Option<Pixmap>,
    dib: Option<Dib>,
    capture_buf: Vec<u8>,
    buf_size: i32,
    hover: Vec<f32>,
    center_hover: f32,
    tile_slices: Vec<WheelSlice>,
    tile_hints: Vec<Option<String>>,
    icons: Vec<SliceIcon>,
    open_at: Instant,
    last: Instant,
    closing: bool,
    close_at: Instant,
    close_sel: Option<usize>,
    terminal_token: Option<u64>,
    suppress_blur_close: bool,
    prev_foreground: Option<HWND>,
    kbd_sel: Option<usize>,
    last_cursor: (i32, i32),
}

fn ease_out_back(p: f32) -> f32 {
    let c1 = 0.72;
    let c3 = c1 + 1.0;
    let q = p - 1.0;
    1.0 + c3 * q * q * q + c1 * q * q
}

fn ease_out_cubic(p: f32) -> f32 {
    1.0 - (1.0 - p).powi(3)
}

impl App {
    fn trigger_button(cfg: &ConfigV1) -> TriggerButton {
        match cfg.trigger {
            Trigger::XButton2 => TriggerButton::XButton2,
            Trigger::Middle => TriggerButton::Middle,
            Trigger::XButton1 => TriggerButton::XButton1,
            Trigger::ShiftRight => TriggerButton::ShiftRight,
        }
    }

    fn apply_config(&mut self, cfg: ConfigV1, read_only: bool) {
        if let Some(g) = self.reducer.active_gesture() {
            self.cancel_gesture(g.token, CancelReason::TriggerChanged, true);
        }
        self.reducer.set_thresholds(Thresholds {
            hold_ms: cfg.settings.hold_ms,
            flick_px: (cfg.settings.flick_px * unsafe { GetDpiForSystem() as f32 / 96.0 })
                .round()
                .max(1.0) as u32,
        });
        MouseHook::set_trigger(Self::trigger_button(&cfg));
        MouseHook::set_allow_injected(cfg.settings.allow_injected);
        MouseHook::set_flick_px(
            (cfg.settings.flick_px * unsafe { GetDpiForSystem() as f32 / 96.0 })
                .round()
                .max(1.0) as u32,
        );
        self.reducer
            .reduce(GestureEvent::SetTrigger(Self::trigger_button(&cfg)));
        self.text.set_font(&cfg.settings.font_family);
        self.cfg = cfg;
        self.read_only_config = read_only;
        let hk_errors = unsafe { self.hotkeys.apply(self.ctl, &self.cfg) };
        if !hk_errors.is_empty() {
            unsafe {
                toast_ui::show_toast(
                    ToastKind::Warning,
                    "Hotkey conflict",
                    Some(&hk_errors.join(" | ")),
                    self.cfg.effective_dark(),
                );
            }
        }
        unsafe {
            dashboard_ui::refresh_dashboard_if_open(
                &self.cfg,
                autostart_enabled(),
                MouseHook::is_enabled(),
                hook_error(),
            );
            settings_ui::refresh_settings_if_open(&self.cfg);
            v2_ui::refresh_v2_if_open(
                &self.cfg,
                autostart_enabled(),
                MouseHook::is_enabled(),
                hook_error(),
            );
        }
    }

    fn handle_hotkey(&mut self, id: i32) {
        let Some(action) = self.hotkeys.lookup(id).cloned() else {
            return;
        };
        match action {
            HotkeyAction::SwitchWorkspace(ws_id) => {
                self.switch_workspace(&ws_id);
                if self.interactive_open {
                    self.hide();
                } else {
                    let name = self.cfg.active_workspace_ref().name.clone();
                    unsafe {
                        toast_ui::show_toast(
                            ToastKind::Info,
                            &format!("Workspace: {name}"),
                            None,
                            self.cfg.effective_dark(),
                        );
                    }
                }
            }
            HotkeyAction::ToggleWheel => {
                if self.interactive_open {
                    let cur = unsafe { Self::cursor() };
                    self.activate_interactive_at(cur);
                } else if self.reducer.phase() == GesturePhase::Idle {
                    let cur = unsafe { Self::cursor() };
                    self.open_interactive_at(cur);
                }
            }
        }
    }

    fn open_interactive_at(&mut self, cur: (i32, i32)) {
        self.gesture_origin = Some((0, cur));
        self.nav_stack.clear();
        self.interactive_open = true;
        unsafe {
            self.open();
            self.set_overlay_interactive(true);
            let _ = SetTimer(self.ctl, TIMER_ID, 16, None);
        }
    }

    fn switch_workspace(&mut self, workspace_id: &str) {
        if self.cfg.workspaces.iter().any(|w| w.id == workspace_id) {
            self.cfg.active_workspace = workspace_id.to_string();
            if !self.read_only_config {
                let _ = config::save_v1(&self.cfg);
            }
            unsafe {
                dashboard_ui::refresh_dashboard_if_open(
                    &self.cfg,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
                settings_ui::refresh_settings_if_open(&self.cfg);
                v2_ui::refresh_v2_if_open(
                    &self.cfg,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
            }
        }
    }

    unsafe fn cursor() -> (i32, i32) {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        (p.x, p.y)
    }

    unsafe fn ensure_overlay_window(&mut self) {
        if IsWindow(self.overlay).as_bool() {
            return;
        }
        let hinst = GetModuleHandleW(None)
            .map(|m| HINSTANCE(m.0))
            .unwrap_or_default();
        if let Ok(overlay) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("OrvynOverlay"),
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
        ) {
            self.overlay = overlay;
        }
    }

    unsafe fn set_overlay_interactive(&mut self, interactive: bool) {
        self.ensure_overlay_window();
        let base = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let style = if interactive {
            base
        } else {
            base | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT
        };
        if interactive {
            if self.prev_foreground.is_none() {
                let fg = GetForegroundWindow();
                if !fg.is_invalid() && fg != self.overlay {
                    self.prev_foreground = Some(fg);
                }
            }
        }
        let _ = SetWindowLongW(self.overlay, GWL_EXSTYLE, style.0 as i32);
        if interactive {
            self.suppress_blur_close = true;
            let _ = SetForegroundWindow(self.overlay);
            let _ = SetFocus(self.overlay);
            self.suppress_blur_close = false;
        }
    }

    unsafe fn restore_prev_foreground(&mut self) {
        if let Some(prev) = self.prev_foreground.take() {
            if IsWindow(prev).as_bool() && prev != self.overlay {
                let _ = SetForegroundWindow(prev);
            }
        }
    }

    fn resolve_level_slices(&self) -> (Vec<WheelSlice>, Vec<Option<String>>, Option<String>, bool) {
        if let Some(top) = self.nav_stack.last() {
            match top {
                NavLevel::Folder { title, slices } => {
                    let hints = vec![None; slices.len()];
                    let ws_name = &self.cfg.active_workspace_ref().name;
                    return (
                        slices.clone(),
                        hints,
                        Some(format!("{ws_name} › {title}  •  Esc / Back")),
                        true,
                    );
                }
                NavLevel::WorkspaceSlices { workspace_id, name } => {
                    let slices = self
                        .cfg
                        .workspaces
                        .iter()
                        .find(|w| w.id == *workspace_id)
                        .map(|w| w.slices.clone())
                        .unwrap_or_default();
                    let hints = vec![None; slices.len()];
                    return (
                        slices,
                        hints,
                        Some(format!("{name}  •  Center for Workspaces")),
                        true,
                    );
                }
                NavLevel::WorkspacePicker => {
                    return self.build_workspace_picker_level(true);
                }
            }
        }

        if self.cfg.settings.workspace_switch_mode == WorkspaceSwitchMode::Picker
            && self.cfg.workspaces.len() > 1
        {
            return self.build_workspace_picker_level(false);
        }

        let ws = self.cfg.active_workspace_ref();
        let hints = ws
            .slices
            .iter()
            .map(|s| {
                if s.action == Action::Folder {
                    Some(format!("{}", s.children.len()))
                } else {
                    None
                }
            })
            .collect();
        (ws.slices.clone(), hints, Some(ws.name.clone()), false)
    }

    fn build_workspace_picker_level(
        &self,
        is_submenu: bool,
    ) -> (Vec<WheelSlice>, Vec<Option<String>>, Option<String>, bool) {
        let mut slices = Vec::with_capacity(self.cfg.workspaces.len());
        let mut hints = Vec::with_capacity(self.cfg.workspaces.len());
        for (idx, ws) in self.cfg.workspaces.iter().enumerate() {
            let ico_name = ws.icon.clone().unwrap_or_else(|| "workspace".into());
            let mut s = WheelSlice::new(
                format!("__ws_pick__{}", ws.id),
                ws.name.clone(),
                Action::SwitchWorkspace {
                    workspace_id: ws.id.clone(),
                },
            );
            s.description = Some(format!("{} tiles", ws.slices.len()));
            s.icon = Some(IconRef::Builtin { name: ico_name });
            s.icon_mode = IconMode::Vector;
            slices.push(s);
            hints.push(if idx < 9 {
                Some(format!("{}", idx + 1))
            } else {
                None
            });
        }
        (
            slices,
            hints,
            Some("Choose Workspace  •  Keys 1-9".into()),
            is_submenu,
        )
    }

    fn refresh_level_visuals(&mut self) {
        let (slices, hints, _, _) = self.resolve_level_slices();
        let max_dim = self.buf_size.max(320) as f32 / self.k.max(0.5);
        self.layout = compute_radial_layout(
            slices.len(),
            self.cfg.effective_size(),
            self.cfg.settings.icon_size,
            self.cfg.settings.tile_spacing,
            self.cfg.settings.inner_ratio,
            max_dim,
        );
        self.icons = icons::resolve_slice_icons(
            &slices,
            Some(self.ctl.0 as isize),
            self.cfg.settings.show_icons,
        );
        self.hover = vec![0.0; slices.len()];
        self.tile_slices = slices;
        self.tile_hints = hints;
        self.center_hover = 0.0;
        self.kbd_sel = None;
        self.last_cursor = unsafe { Self::cursor() };
        if self.cfg.effective_anim_style() != config::WheelAnimStyle::None
            && self.cfg.effective_open_ms() > 0
        {
            self.open_at = Instant::now();
        }
    }

    fn hit_test_at(&self, cur: (i32, i32)) -> HitResult {
        let origin = match self.cfg.settings.selection_mode {
            config::SelectionMode::Direction => {
                if self.interactive_open {
                    self.center
                } else {
                    self.gesture_origin.map(|(_, o)| o).unwrap_or(self.center)
                }
            }
            config::SelectionMode::Pointer => self.center,
        };
        hit_test_tiles(
            self.cfg.settings.selection_mode,
            origin,
            cur,
            self.layout,
            self.k,
            self.tile_slices.len(),
        )
    }

    fn handle_slice_or_center(&mut self, hit: HitResult) -> bool {
        // Returns true if the wheel stays open (entered folder or popped back), false if closing.
        match hit {
            HitResult::Center => {
                if !self.nav_stack.is_empty() {
                    self.nav_stack.pop();
                    self.refresh_level_visuals();
                    return true;
                }
                match self.cfg.settings.center_action.clone() {
                    CenterAction::None => {
                        if self.interactive_open {
                            return true;
                        }
                        self.start_closing(None);
                        false
                    }
                    CenterAction::Cancel => {
                        self.start_closing(None);
                        false
                    }
                    CenterAction::WorkspacePicker => {
                        self.nav_stack.push(NavLevel::WorkspacePicker);
                        self.refresh_level_visuals();
                        true
                    }
                    other => {
                        self.start_closing(None);
                        execute_center_action(&other, Some(self.ctl.0 as isize));
                        false
                    }
                }
            }
            HitResult::Slice(index) => {
                let Some(slice) = self.tile_slices.get(index).cloned() else {
                    self.start_closing(None);
                    return false;
                };
                // Picking a workspace inside WorkspacePicker or root Picker mode
                if slice.id.starts_with("__ws_pick__") {
                    if let Action::SwitchWorkspace { workspace_id } = &slice.action {
                        self.switch_workspace(workspace_id);
                        let ws_name = self.cfg.active_workspace_ref().name.clone();
                        if matches!(self.nav_stack.last(), Some(NavLevel::WorkspacePicker)) {
                            self.nav_stack.pop();
                        }
                        self.nav_stack.push(NavLevel::WorkspaceSlices {
                            workspace_id: workspace_id.clone(),
                            name: ws_name,
                        });
                        self.refresh_level_visuals();
                        return true;
                    }
                }
                match slice.action {
                    Action::Folder => {
                        if !slice.children.is_empty() {
                            self.nav_stack.push(NavLevel::Folder {
                                title: slice.label,
                                slices: slice.children,
                            });
                            self.refresh_level_visuals();
                            return true;
                        }
                        self.start_closing(Some(index));
                        false
                    }
                    Action::WorkspacePicker => {
                        self.nav_stack.push(NavLevel::WorkspacePicker);
                        self.refresh_level_visuals();
                        true
                    }
                    Action::SwitchWorkspace { workspace_id } => {
                        self.switch_workspace(&workspace_id);
                        let name = self.cfg.active_workspace_ref().name.clone();
                        unsafe {
                            toast_ui::show_toast(
                                ToastKind::Info,
                                &format!("Workspace: {name}"),
                                None,
                                self.cfg.effective_dark(),
                            );
                        }
                        self.start_closing(Some(index));
                        false
                    }
                    other => {
                        self.start_closing(Some(index));
                        execute_action(other, Some(self.ctl.0 as isize));
                        false
                    }
                }
            }
            HitResult::None => {
                self.start_closing(None);
                false
            }
        }
    }

    fn start_closing(&mut self, sel: Option<usize>) {
        self.closing = true;
        self.close_at = Instant::now();
        self.close_sel = sel;
        self.interactive_open = false;
        unsafe {
            self.set_overlay_interactive(false);
            self.restore_prev_foreground();
            let _ = SetTimer(self.ctl, TIMER_ID, 16, None);
        }
    }

    fn activate_interactive_at(&mut self, cur: (i32, i32)) {
        let hit = if let Some(idx) = self.kbd_sel {
            HitResult::Slice(idx)
        } else {
            self.hit_test_at(cur)
        };
        if self.handle_slice_or_center(hit) {
            let (init_s, init_p) = if self.cfg.effective_anim_style() == config::WheelAnimStyle::None
                || self.cfg.effective_open_ms() == 0
            {
                (1.0, 1.0)
            } else {
                (0.86, 0.25)
            };
            unsafe { self.render_and_present(init_s, 1.0, init_p) };
        }
    }

    fn route_transition(&mut self, transition: gesture::Transition) {
        let Some(command) = self.effect_router.route(transition) else {
            return;
        };
        match command {
            RuntimeCommand::Show { token, origin } => {
                self.gesture_origin = Some((token, (origin.x, origin.y)));
                self.nav_stack.clear();
                self.interactive_open = false;
                unsafe {
                    self.set_overlay_interactive(false);
                    self.open();
                }
            }
            RuntimeCommand::ReplayClick { token, button, .. } => {
                replay_click(match button {
                    TriggerButton::XButton1 => 0,
                    TriggerButton::XButton2 => 1,
                    TriggerButton::Middle => 2,
                    TriggerButton::ShiftRight => 3,
                });
                self.reducer.reduce(GestureEvent::Finish { token });
                self.effect_router.reset_after_finish(token);
            }
            RuntimeCommand::ReleaseWheel { token, point } => {
                let hit = self.hit_test_at((point.x, point.y));
                let stay_open = self.handle_slice_or_center(hit);
                if stay_open {
                    self.interactive_open = true;
                    // Gesture physical button was released; finish token so hook is idle while submenu is open.
                    self.reducer.reduce(GestureEvent::Finish { token });
                    self.effect_router.reset_after_finish(token);
                    unsafe {
                        self.set_overlay_interactive(true);
                        self.render_and_present(1.0, 1.0, 1.0);
                        let _ = SetTimer(self.ctl, TIMER_ID, 16, None);
                    }
                } else {
                    self.terminal_token = Some(token);
                }
            }
            RuntimeCommand::CancelWheel { token } => {
                self.hide();
                self.reducer.reduce(GestureEvent::Finish { token });
                self.effect_router.reset_after_finish(token);
            }
        }
    }

    fn handle_hook_down(&mut self, token: u64, point: GesturePoint, at_ms: u64) {
        if self.interactive_open {
            self.hide();
        }
        if unsafe { monitor::should_suppress_wheel(self.cfg.settings.fullscreen_policy) } {
            MouseHook::cancel_active(token);
            replay_click(match Self::trigger_button(&self.cfg) {
                TriggerButton::XButton1 => 0,
                TriggerButton::XButton2 => 1,
                TriggerButton::Middle => 2,
                TriggerButton::ShiftRight => 3,
            });
            return;
        }
        let transition = self.reducer.reduce(GestureEvent::DownWithToken {
            token,
            button: Self::trigger_button(&self.cfg),
            point,
            at_ms,
        });
        self.gesture_origin = Some((token, (point.x, point.y)));
        if transition.consumed {
            unsafe {
                let _ = SetTimer(self.ctl, TIMER_ID, 16, None);
            }
        }
        self.route_transition(transition);
    }

    fn handle_hook_move(&mut self, token: u64, point: GesturePoint, at_ms: u64) {
        let transition = self.reducer.reduce(GestureEvent::MoveWithToken {
            token,
            point,
            at_ms,
        });
        self.route_transition(transition);
    }

    fn handle_hook_up(&mut self, token: u64, point: GesturePoint, at_ms: u64) {
        let button = self
            .reducer
            .active_gesture()
            .map(|g| g.button)
            .unwrap_or_else(|| Self::trigger_button(&self.cfg));
        let transition = self.reducer.reduce(GestureEvent::UpWithToken {
            token,
            button,
            point,
            at_ms,
        });
        if self.reducer.phase() == GesturePhase::Idle && !self.interactive_open && !self.closing {
            unsafe {
                let _ = KillTimer(self.ctl, TIMER_ID);
            }
        }
        self.route_transition(transition);
    }

    fn cancel_gesture(&mut self, token: u64, reason: CancelReason, replay_pending: bool) {
        if let Some(g) = self.reducer.active_gesture().filter(|g| g.token == token) {
            if replay_pending && g.phase == GesturePhase::Pending {
                replay_click(match g.button {
                    TriggerButton::XButton1 => 0,
                    TriggerButton::XButton2 => 1,
                    TriggerButton::Middle => 2,
                    TriggerButton::ShiftRight => 3,
                });
            }
        }
        MouseHook::cancel_active(token);
        let transition = self
            .reducer
            .reduce(GestureEvent::CancelToken { token, reason });
        self.route_transition(transition);
        if self.reducer.phase() == GesturePhase::Idle && !self.interactive_open && !self.closing {
            unsafe {
                let _ = KillTimer(self.ctl, TIMER_ID);
            }
        }
    }

    /// Shutdown path: cancel any gesture without replay or action, hide the overlay, and stop
    /// the timer. Idempotent. Runs before the hook is dropped so no later event can start a gesture.
    fn shutdown(&mut self) {
        MouseHook::latch_shutdown();
        if let Some(g) = self.reducer.active_gesture() {
            self.reducer.reduce(GestureEvent::CancelToken {
                token: g.token,
                reason: CancelReason::Disabled,
            });
        }
        self.hide();
        unsafe {
            dashboard_ui::destroy_dashboard_window();
            settings_ui::destroy_settings_window();
            v2_ui::destroy_v2_window();
            toast_ui::destroy_toast();
        }
        if let Some(d) = self.dib.take() {
            unsafe { d.free() };
        }
        self.pm = None;
        self.backdrop = None;
        self.capture_buf.clear();
        self.buf_size = 0;
        unsafe {
            self.hotkeys.unregister_all(self.ctl);
            let _ = KillTimer(self.ctl, TIMER_ID);
        }
    }

    fn on_timer(&mut self) {
        if MouseHook::is_shut_down() {
            return;
        }
        if let Some(up) = MouseHook::take_pending_up() {
            self.handle_hook_up(up.token, up.point, up.at_ms);
        }
        if self.interactive_open || self.closing {
            unsafe { self.frame() };
            if !self.interactive_open && !self.closing && self.reducer.phase() == GesturePhase::Idle
            {
                unsafe {
                    let _ = KillTimer(self.ctl, TIMER_ID);
                }
            }
            return;
        }
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let transition = self.reducer.reduce(GestureEvent::Tick { at_ms: now });
        self.route_transition(transition);
        match self.reducer.phase() {
            GesturePhase::Pending => {}
            GesturePhase::Visible | GesturePhase::Closing => unsafe { self.frame() },
            GesturePhase::Idle => unsafe {
                let _ = KillTimer(self.ctl, TIMER_ID);
            },
        }
    }

    unsafe fn open(&mut self) {
        self.ensure_overlay_window();
        let Some((_, origin)) = self.gesture_origin else {
            return;
        };
        let k = monitor::dpi_scale_for_point(origin.0, origin.1);
        self.k = k;

        let (slices, hints, _, _) = self.resolve_level_slices();
        let work_rect = monitor::monitor_work_rect(origin.0, origin.1);
        let max_vp_dim = work_rect
            .map(|(l, t, r, b)| ((r - l).min(b - t) as f32) / k)
            .unwrap_or(1000.0);

        self.layout = compute_radial_layout(
            slices.len(),
            self.cfg.effective_size(),
            self.cfg.settings.icon_size,
            self.cfg.settings.tile_spacing,
            self.cfg.settings.inner_ratio,
            max_vp_dim,
        );

        let outer_extent = (self.layout.menu_radius + self.layout.tile_size * 0.8 + 168.0) * k;
        let half = outer_extent.ceil() as i32;
        let size = half * 2;

        // Keep the entire wheel inside the monitor work area without warping the cursor.
        let clamp_r = ((self.layout.menu_radius + self.layout.tile_size * 0.65) * k).ceil() as i32;
        let (cx, cy) = if let Some(wr) = work_rect {
            monitor::clamp_wheel_center(origin, wr, clamp_r, (12.0 * k) as i32)
        } else {
            origin
        };

        if self.buf_size != size
            || self.dib.is_none()
            || self.pm.is_none()
            || self.backdrop.is_none()
        {
            if let Some(old) = self.dib.take() {
                old.free();
            }
            let (Some(backdrop), Some(pm), Some(dib)) = (
                Pixmap::new(size as u32, size as u32),
                Pixmap::new(size as u32, size as u32),
                Dib::new(size, size),
            ) else {
                let _ = KillTimer(self.ctl, TIMER_ID);
                return;
            };
            self.backdrop = Some(backdrop);
            self.pm = Some(pm);
            self.dib = Some(dib);
            self.buf_size = size;
        }

        if self.cfg.settings.blur_radius > 0.5 {
            if let Some(dib) = self.dib.as_ref() {
                capture_into(dib, cx - half, cy - half, size, size, &mut self.capture_buf);
            }
            render::frost(
                &mut self.capture_buf,
                size as usize,
                size as usize,
                (self.cfg.settings.blur_radius * k).round().max(0.0) as usize,
            );
            if let Some(backdrop) = self.backdrop.as_mut() {
                backdrop.data_mut().copy_from_slice(&self.capture_buf);
            }
        }

        self.center = (cx, cy);
        self.half = half;
        self.tile_slices = slices;
        self.tile_hints = hints;
        self.icons = icons::resolve_slice_icons(
            &self.tile_slices,
            Some(self.ctl.0 as isize),
            self.cfg.settings.show_icons,
        );
        self.hover = vec![0.0; self.tile_slices.len()];
        self.center_hover = 0.0;
        self.closing = false;
        self.close_sel = None;
        self.open_at = Instant::now();
        self.last = Instant::now();
        self.last_cursor = Self::cursor();

        let (init_scale, init_alpha, init_p) =
            if self.cfg.effective_anim_style() == config::WheelAnimStyle::None
                || self.cfg.effective_open_ms() == 0
            {
                (1.0, 1.0, 1.0)
            } else {
                (0.65, 0.0, 0.0)
            };
        self.render_and_present(init_scale, init_alpha, init_p);
        let _ = SetWindowPos(
            self.overlay,
            HWND_TOPMOST,
            cx - half,
            cy - half,
            size,
            size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }

    unsafe fn frame(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.05);
        self.last = now;

        let cur = Self::cursor();
        let cursor_moved = if self.kbd_sel.is_some() {
            (cur.0 - self.last_cursor.0).abs() > 4 || (cur.1 - self.last_cursor.1).abs() > 4
        } else {
            cur != self.last_cursor
        };
        if cursor_moved {
            self.kbd_sel = None;
            self.last_cursor = cur;
        }
        let hit = if self.closing {
            match self.close_sel {
                Some(i) => HitResult::Slice(i),
                None => HitResult::None,
            }
        } else if let Some(idx) = self.kbd_sel {
            HitResult::Slice(idx)
        } else {
            self.hit_test_at(cur)
        };
        let sel_idx = match hit {
            HitResult::Slice(i) => Some(i),
            _ => None,
        };
        let f = if self.cfg.settings.reduced_motion {
            1.0
        } else {
            1.0 - (-dt * 24.0).exp()
        };
        let mut hover_changed = false;
        for (i, h) in self.hover.iter_mut().enumerate() {
            let target = if Some(i) == sel_idx { 1.0 } else { 0.0 };
            let next = *h + (target - *h) * f;
            if (next - *h).abs() > 0.002 || (target - next).abs() > 0.002 {
                hover_changed = true;
            }
            *h = if (target - next).abs() <= 0.002 {
                target
            } else {
                next
            };
        }
        let ct = if matches!(hit, HitResult::Center) {
            1.0
        } else {
            0.0
        };
        let next_ct = self.center_hover + (ct - self.center_hover) * f;
        if (next_ct - self.center_hover).abs() > 0.002 || (ct - next_ct).abs() > 0.002 {
            hover_changed = true;
        }
        self.center_hover = if (ct - next_ct).abs() <= 0.002 {
            ct
        } else {
            next_ct
        };

        let eff_style = self.cfg.effective_anim_style();
        let eff_open_ms = self.cfg.effective_open_ms();
        let eff_close_ms = self.cfg.effective_close_ms();
        let (scale, alpha, anim_progress, done, animating);
        if !self.closing {
            if eff_style == config::WheelAnimStyle::None || eff_open_ms == 0 {
                scale = 1.0;
                alpha = 1.0;
                anim_progress = 1.0;
                done = false;
                animating = false;
            } else {
                let open_secs = (eff_open_ms as f32 / 1000.0).max(0.001);
                let p = (now.duration_since(self.open_at).as_secs_f32() / open_secs).min(1.0);
                scale = 0.72 + 0.28 * ease_out_back(p);
                let x = (p * 1.9).min(1.0);
                alpha = x * x * (3.0 - 2.0 * x);
                anim_progress = p;
                done = false;
                animating = p < 1.0;
            }
        } else if eff_style == config::WheelAnimStyle::None || eff_close_ms == 0 {
            scale = 1.0;
            alpha = 0.0;
            anim_progress = 1.0;
            done = true;
            animating = true;
        } else {
            let close_secs = (eff_close_ms as f32 / 1000.0).max(0.001);
            let q = (now.duration_since(self.close_at).as_secs_f32() / close_secs).min(1.0);
            scale = if self.close_sel.is_some() {
                1.0 + 0.04 * ease_out_cubic(q)
            } else {
                1.0 - 0.08 * ease_out_cubic(q)
            };
            alpha = 1.0 - q;
            anim_progress = 1.0;
            done = q >= 1.0;
            animating = true;
        }
        if done {
            let token = self.terminal_token.take();
            self.hide();
            if let Some(token) = token {
                self.reducer.reduce(GestureEvent::Finish { token });
                self.effect_router.reset_after_finish(token);
            }
            return;
        }
        if animating || hover_changed || cursor_moved {
            self.render_and_present(scale, alpha, anim_progress);
        }
    }

    unsafe fn render_and_present(&mut self, scale: f32, alpha: f32, anim_progress: f32) {
        let (_, _, ctx_pill, is_sub) = self.resolve_level_slices();
        let center_icon = match &self.cfg.settings.center_action {
            CenterAction::WorkspacePicker => "workspace",
            _ => "orvyn",
        };
        let theme = self.cfg.effective_theme().to_string();
        let dark = self.cfg.effective_dark();
        let accent = self.cfg.effective_accent_rgb();
        let opacity = self.cfg.settings.opacity;
        let blur_radius = self.cfg.settings.blur_radius;
        let font_size = self.cfg.settings.font_size;
        let show_labels = self.cfg.settings.show_labels;
        let always_show_labels = self.cfg.settings.always_show_labels;
        let layout = self.layout;
        let k = self.k;
        let center_hover = self.center_hover;

        let (Some(pm), Some(backdrop), Some(dib)) =
            (self.pm.as_mut(), self.backdrop.as_ref(), self.dib.as_ref())
        else {
            return;
        };

        let tiles: Vec<WheelTile> = self
            .tile_slices
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let fallback =
                    SliceIcon::Vector(vector_icons::smart_vector_icon_for_slice(s).into());
                let icon = self.icons.get(i).unwrap_or(&fallback);
                let hint = self.tile_hints.get(i).and_then(|h| h.as_deref());
                WheelTile {
                    label: &s.label,
                    description: s.description.as_deref(),
                    icon: unsafe { &*(icon as *const SliceIcon) },
                    is_folder: s.action == Action::Folder,
                    shortcut_hint: hint,
                    hover: self.hover.get(i).copied().unwrap_or(0.0),
                }
            })
            .collect();

        let scene = Scene {
            tiles: &tiles,
            theme: &theme,
            dark,
            accent,
            opacity,
            blur_radius,
            font_size,
            anim: scale,
            anim_style: self.cfg.effective_anim_style(),
            anim_progress,
            k,
            layout,
            center_hover,
            is_submenu: is_sub,
            center_icon,
            context_pill: ctx_pill.as_deref(),
            show_labels,
            always_show_labels,
            draw_scrim: true,
        };
        render::draw(pm, Some(backdrop), &scene, &mut self.text);

        let ga = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        let len = pm.data().len();
        let dst = std::slice::from_raw_parts_mut(dib.bits, len);
        for (s, d) in pm.data().chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = ((s[2] as u32 * ga) >> 8) as u8;
            d[1] = ((s[1] as u32 * ga) >> 8) as u8;
            d[2] = ((s[0] as u32 * ga) >> 8) as u8;
            d[3] = ((s[3] as u32 * ga) >> 8) as u8;
        }

        let size = (self.half * 2) as i32;
        let pos = POINT {
            x: self.center.0 - self.half,
            y: self.center.1 - self.half,
        };
        let sz = SIZE { cx: size, cy: size };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            self.overlay,
            None,
            Some(&pos),
            Some(&sz),
            dib.hdc,
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
    }

    fn hide(&mut self) {
        unsafe {
            self.set_overlay_interactive(false);
            self.restore_prev_foreground();
            let _ = ShowWindow(self.overlay, SW_HIDE);
        }
        self.closing = false;
        self.interactive_open = false;
        self.nav_stack.clear();
        self.gesture_origin = None;
        self.kbd_sel = None;
    }

    fn process_hook_event(&mut self, msg: u32, token: u64, point: GesturePoint) {
        if MouseHook::is_shut_down() {
            return;
        }
        let at_ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        match msg {
            mouse_hook::WM_HOOK_DOWN => self.handle_hook_down(token, point, at_ms),
            mouse_hook::WM_HOOK_MOVE => self.handle_hook_move(token, point, at_ms),
            mouse_hook::WM_HOOK_UP => self.handle_hook_up(token, point, at_ms),
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ tray + autostart

pub(crate) unsafe fn taskbar_uses_light_theme() -> bool {
    let mut key = HKEY::default();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        0,
        KEY_READ,
        &mut key,
    )
    .is_err()
    {
        return false;
    }
    let mut val: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let r = RegQueryValueExW(
        key,
        w!("SystemUsesLightTheme"),
        None,
        None,
        Some(&mut val as *mut u32 as *mut u8),
        Some(&mut size),
    );
    let _ = RegCloseKey(key);
    r.is_ok() && val != 0
}

pub(crate) unsafe fn autostart_enabled() -> bool {
    let mut key = HKEY::default();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
        0,
        KEY_READ,
        &mut key,
    )
    .is_err()
    {
        return false;
    }
    let r = RegQueryValueExW(key, w!("Orvyn"), None, None, None, None);
    let _ = RegCloseKey(key);
    r.is_ok()
}

pub(crate) unsafe fn set_autostart(on: bool) {
    let mut key = HKEY::default();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
        0,
        KEY_SET_VALUE,
        &mut key,
    )
    .is_err()
    {
        return;
    }
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let val = wide(&format!("\"{}\"", exe.display()));
            let bytes = std::slice::from_raw_parts(val.as_ptr() as *const u8, val.len() * 2);
            let _ = RegSetValueExW(key, w!("Orvyn"), 0, REG_SZ, Some(bytes));
        }
        let _ = RegDeleteValueW(key, w!("RadialWheel"));
    } else {
        let _ = RegDeleteValueW(key, w!("Orvyn"));
        let _ = RegDeleteValueW(key, w!("RadialWheel"));
    }
    let _ = RegCloseKey(key);
}

unsafe fn migrate_legacy_autostart() {
    let mut key = HKEY::default();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
        0,
        KEY_READ | KEY_SET_VALUE,
        &mut key,
    )
    .is_err()
    {
        return;
    }
    let has_new = RegQueryValueExW(key, w!("Orvyn"), None, None, None, None).is_ok();
    let has_old = RegQueryValueExW(key, w!("RadialWheel"), None, None, None, None).is_ok();
    let _ = RegCloseKey(key);
    if has_old && !has_new {
        set_autostart(true);
    }
}

unsafe fn make_tray_icon() -> HICON {
    let px = render::tray_icon_pixels(32, taskbar_uses_light_theme());
    let Some(dib) = Dib::new(32, 32) else {
        return HICON::default();
    };
    let dst = std::slice::from_raw_parts_mut(dib.bits, px.len());
    for (s, d) in px.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let a = s[3] as u32;
        let un = |c: u8| {
            if a == 0 {
                0
            } else {
                ((c as u32 * 255) / a).min(255) as u8
            }
        };
        d[0] = un(s[2]);
        d[1] = un(s[1]);
        d[2] = un(s[0]);
        d[3] = s[3];
    }
    let mask = CreateBitmap(32, 32, 1, 1, None);
    let ii = ICONINFO {
        fIcon: TRUE,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: dib.bmp,
    };
    let icon = CreateIconIndirect(&ii).unwrap_or_default();
    let _ = DeleteObject(mask);
    dib.free();
    icon
}

unsafe fn tray_add(hwnd: HWND) {
    let icon = HICON(TRAY_ICON.load(Relaxed) as *mut c_void);
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (i, c) in "Orvyn".encode_utf16().enumerate() {
        nid.szTip[i] = c;
    }
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn tray_update_icon(hwnd: HWND) {
    let icon = HICON(TRAY_ICON.load(Relaxed) as *mut c_void);
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON,
        hIcon: icon,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn tray_remove(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let chk = |b: bool| if b { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_DASHBOARD, w!("Open Orvyn"));
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_STUDIO, w!("Open File Tools"));
    let _ = SetMenuDefaultItem(menu, ID_OPEN_DASHBOARD as u32, 0);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    if let Ok(ws_menu) = CreatePopupMenu() {
        let workspaces = with_app(|a| {
            a.cfg
                .workspaces
                .iter()
                .map(|w| (w.name.clone(), w.id == a.cfg.active_workspace))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        for (idx, (name, active)) in workspaces.iter().enumerate() {
            let label = wide(name);
            let _ = AppendMenuW(
                ws_menu,
                MF_STRING | chk(*active),
                ID_WORKSPACE_BASE + idx,
                PCWSTR(label.as_ptr()),
            );
        }
        let _ = AppendMenuW(menu, MF_POPUP, ws_menu.0 as usize, w!("Workspaces"));
    }
    let _ = AppendMenuW(
        menu,
        MF_STRING | chk(MouseHook::is_enabled()),
        ID_ENABLE,
        if hook_error().is_some() {
            w!("Launcher Enabled (Hook Failed!)")
        } else {
            w!("Enable Launcher")
        },
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING | chk(autostart_enabled()),
        ID_AUTOSTART,
        w!("Start with Windows"),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Settings"));
    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        p.x,
        p.y,
        0,
        hwnd,
        None,
    );
    let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
}

unsafe fn reload() {
    let (cfg, err, read_only) = config::load_v1();
    let dark = cfg.effective_dark();
    with_app(|a| a.apply_config(cfg, read_only));
    if let Some(e) = err {
        toast_ui::show_toast(ToastKind::Warning, "Configuration warning", Some(&e), dark);
    } else {
        toast_ui::show_toast(ToastKind::Success, "Settings reloaded", None, dark);
    }
}

unsafe extern "system" fn ctl_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        mouse_hook::WM_HOOK_DOWN | mouse_hook::WM_HOOK_MOVE | mouse_hook::WM_HOOK_UP => {
            let point = mouse_hook::unpack_point(lp);
            let token = wp.0 as u64;
            with_app(|a| {
                a.process_hook_event(
                    msg,
                    token,
                    GesturePoint {
                        x: point.x,
                        y: point.y,
                    },
                )
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_DRAG_POLL => {
            let triggered = DRAG_TRACKER.with(|t| t.borrow_mut().poll(file_tools_wheel::is_open()));
            if let Some(mode) = triggered {
                if let Some(cfg) = with_app(|a| a.cfg.clone()) {
                    file_tools_wheel::open_file_wheel_from_drag(&cfg, mode);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            with_app(|a| a.on_timer());
            LRESULT(0)
        }
        WM_TRAY => {
            let sub = lp.0 as u32 & 0xFFFF;
            if sub == WM_LBUTTONDBLCLK {
                let cfg = with_app(|a| a.cfg.clone());
                if let Some(cfg) = cfg {
                    v2_ui::open_v2_window(
                        hwnd,
                        &cfg,
                        Some(v2_ui::state::Page::Home),
                        autostart_enabled(),
                        MouseHook::is_enabled(),
                        hook_error(),
                    );
                }
            } else if sub == WM_RBUTTONUP || sub == WM_LBUTTONUP {
                show_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let hk_id = wp.0 as i32;
            if hk_id == ID_HOTKEY_CONVERT_WHEEL {
                if let Some(cfg) = with_app(|a| a.cfg.clone()) {
                    file_tools_wheel::open_file_wheel(
                        &cfg,
                        file_tools_wheel::FileWheelMode::Convert,
                        Vec::new(),
                    );
                }
            } else if hk_id == ID_HOTKEY_EDIT_WHEEL {
                if let Some(cfg) = with_app(|a| a.cfg.clone()) {
                    file_tools_wheel::open_file_wheel(
                        &cfg,
                        file_tools_wheel::FileWheelMode::Edit,
                        Vec::new(),
                    );
                }
            } else {
                with_app(|a| a.handle_hotkey(hk_id));
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = wp.0 & 0xFFFF;
            match cmd_id {
                ID_OPEN_DASHBOARD => {
                    let cfg = with_app(|a| a.cfg.clone());
                    if let Some(cfg) = cfg {
                        v2_ui::open_v2_window(
                            hwnd,
                            &cfg,
                            Some(v2_ui::state::Page::Home),
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    }
                }
                ID_OPEN_STUDIO => {
                    let cfg = with_app(|a| a.cfg.clone());
                    if let Some(cfg) = cfg {
                        v2_ui::open_v2_window(
                            hwnd,
                            &cfg,
                            Some(v2_ui::state::Page::FileTools),
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    }
                }
                ID_ENABLE => {
                    let now = !MouseHook::is_enabled();
                    MouseHook::set_enabled(now);
                    let dark = with_app(|app| {
                        if !now {
                            if let Some(gesture) = app.reducer.active_gesture() {
                                app.cancel_gesture(gesture.token, CancelReason::Disabled, false);
                            }
                        }
                        dashboard_ui::refresh_dashboard_if_open(
                            &app.cfg,
                            autostart_enabled(),
                            now,
                            hook_error(),
                        );
                        v2_ui::refresh_v2_if_open(&app.cfg, autostart_enabled(), now, hook_error());
                        app.cfg.effective_dark()
                    })
                    .unwrap_or(true);
                    toast_ui::show_toast(
                        ToastKind::Info,
                        if now { "Orvyn enabled" } else { "Orvyn paused" },
                        None,
                        dark,
                    );
                }
                ID_AUTOSTART => {
                    set_autostart(!autostart_enabled());
                    with_app(|a| {
                        dashboard_ui::refresh_dashboard_if_open(
                            &a.cfg,
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                        v2_ui::refresh_v2_if_open(
                            &a.cfg,
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    });
                }
                ID_SETTINGS => {
                    let cfg = with_app(|a| a.cfg.clone());
                    if let Some(cfg) = cfg {
                        v2_ui::open_v2_window(
                            hwnd,
                            &cfg,
                            Some(v2_ui::state::Page::Settings),
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    }
                }
                ID_RELOAD => reload(),
                ID_QUIT => {
                    tray_remove(hwnd);
                    PostQuitMessage(0);
                }
                id if id >= ID_WORKSPACE_BASE => {
                    let idx = id - ID_WORKSPACE_BASE;
                    with_app(|a| {
                        if let Some(ws_id) = a.cfg.workspaces.get(idx).map(|w| w.id.clone()) {
                            a.switch_workspace(&ws_id);
                            let name = a.cfg.active_workspace_ref().name.clone();
                            toast_ui::show_toast(
                                ToastKind::Info,
                                &format!("Workspace: {name}"),
                                None,
                                a.cfg.effective_dark(),
                            );
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        v2_ui::WM_V2_APPLIED => {
            if let Some(cfg) = v2_ui::take_pending_config() {
                let dark = cfg.effective_dark();
                with_app(|a| a.apply_config(cfg, false));
                toast_ui::show_toast(ToastKind::Success, "Settings saved", None, dark);
            }
            LRESULT(0)
        }
        v2_ui::WM_V2_REQUEST_TRY_WHEEL => {
            if let Some(pending) = v2_ui::take_pending_config() {
                with_app(|a| {
                    a.cfg = pending;
                    let cur = App::cursor();
                    a.open_interactive_at(cur);
                });
            } else {
                with_app(|a| {
                    let cur = App::cursor();
                    a.open_interactive_at(cur);
                });
            }
            LRESULT(0)
        }
        v2_ui::WM_V2_TOGGLE_ENABLED => {
            let now = !MouseHook::is_enabled();
            MouseHook::set_enabled(now);
            with_app(|a| {
                if !now {
                    if let Some(g) = a.reducer.active_gesture() {
                        a.cancel_gesture(g.token, CancelReason::Disabled, false);
                    }
                }
                v2_ui::refresh_v2_if_open(&a.cfg, autostart_enabled(), now, hook_error());
            });
            LRESULT(0)
        }
        v2_ui::WM_V2_TOGGLE_AUTOSTART => {
            set_autostart(!autostart_enabled());
            with_app(|a| {
                v2_ui::refresh_v2_if_open(
                    &a.cfg,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
            });
            LRESULT(0)
        }
        v2_ui::WM_V2_TOGGLE_SHOW_ON_LAUNCH => {
            with_app(|a| {
                a.cfg.settings.show_dashboard_on_launch = !a.cfg.settings.show_dashboard_on_launch;
                if !a.read_only_config {
                    let _ = config::save_v1(&a.cfg);
                }
                v2_ui::refresh_v2_if_open(
                    &a.cfg,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
            });
            LRESULT(0)
        }
        v2_ui::WM_V2_SELECT_WORKSPACE => {
            let idx = wp.0;
            let pending = v2_ui::take_pending_config();
            with_app(|a| {
                if let Some(draft) = pending {
                    let target_id = draft
                        .workspaces
                        .get(idx)
                        .map(|w| w.id.clone())
                        .unwrap_or_else(|| draft.active_workspace.clone());
                    let mut next = draft;
                    if next.workspaces.iter().any(|w| w.id == target_id) {
                        next.active_workspace = target_id;
                    }
                    if !a.read_only_config {
                        let _ = config::save_v1(&next);
                    }
                    a.apply_config(next, a.read_only_config);
                    let name = a.cfg.active_workspace_ref().name.clone();
                    toast_ui::show_toast(
                        ToastKind::Info,
                        &format!("Workspace: {name}"),
                        None,
                        a.cfg.effective_dark(),
                    );
                } else if let Some(ws_id) = a.cfg.workspaces.get(idx).map(|w| w.id.clone()) {
                    a.switch_workspace(&ws_id);
                    let name = a.cfg.active_workspace_ref().name.clone();
                    toast_ui::show_toast(
                        ToastKind::Info,
                        &format!("Workspace: {name}"),
                        None,
                        a.cfg.effective_dark(),
                    );
                }
            });
            LRESULT(0)
        }
        v2_ui::WM_V2_FINISH_ONBOARDING => {
            with_app(|a| {
                a.cfg.settings.onboarding_completed = true;
                if !a.read_only_config {
                    let _ = config::save_v1(&a.cfg);
                }
                toast_ui::show_toast(
                    ToastKind::Success,
                    "Orvyn is ready in the system tray",
                    Some("Hold your mouse trigger anywhere to open the wheel."),
                    a.cfg.effective_dark(),
                );
            });
            LRESULT(0)
        }
        v2_ui::WM_V2_QUIT => {
            tray_remove(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        v2_ui::WM_V2_RELOAD => {
            reload();
            LRESULT(0)
        }
        v2_ui::WM_V2_RECORDING_STATE => {
            with_app(|a| {
                if wp.0 != 0 {
                    a.hotkeys.unregister_all(hwnd);
                } else {
                    let _ = a.hotkeys.apply(hwnd, &a.cfg);
                }
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_TRY_WHEEL => {
            with_app(|a| {
                let cur = App::cursor();
                a.open_interactive_at(cur);
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_OPEN_SETTINGS => {
            let cfg = with_app(|a| a.cfg.clone());
            if let Some(cfg) = cfg {
                settings_ui::open_settings_window(hwnd, &cfg);
            }
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_OPEN_ABOUT => {
            let cfg = with_app(|a| a.cfg.clone());
            if let Some(cfg) = cfg {
                settings_ui::open_settings_at_section(
                    hwnd,
                    &cfg,
                    Some(settings_ui::Section::About),
                );
            }
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_FINISH_ONBOARDING => {
            with_app(|a| {
                a.cfg.settings.onboarding_completed = true;
                if !a.read_only_config {
                    let _ = config::save_v1(&a.cfg);
                }
                toast_ui::show_toast(
                    ToastKind::Success,
                    "Orvyn is ready in the system tray",
                    Some("Hold your mouse trigger anywhere to open the wheel."),
                    a.cfg.effective_dark(),
                );
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_SELECT_WORKSPACE => {
            let idx = wp.0;
            with_app(|a| {
                if let Some(ws_id) = a.cfg.workspaces.get(idx).map(|w| w.id.clone()) {
                    a.switch_workspace(&ws_id);
                    let name = a.cfg.active_workspace_ref().name.clone();
                    toast_ui::show_toast(
                        ToastKind::Info,
                        &format!("Workspace: {name}"),
                        None,
                        a.cfg.effective_dark(),
                    );
                }
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_TOGGLE_ENABLED => {
            let now = !MouseHook::is_enabled();
            MouseHook::set_enabled(now);
            with_app(|a| {
                if !now {
                    if let Some(g) = a.reducer.active_gesture() {
                        a.cancel_gesture(g.token, CancelReason::Disabled, false);
                    }
                }
                dashboard_ui::refresh_dashboard_if_open(
                    &a.cfg,
                    autostart_enabled(),
                    now,
                    hook_error(),
                );
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_TOGGLE_AUTOSTART => {
            set_autostart(!autostart_enabled());
            with_app(|a| {
                dashboard_ui::refresh_dashboard_if_open(
                    &a.cfg,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_TOGGLE_SHOW_ON_LAUNCH => {
            with_app(|a| {
                a.cfg.settings.show_dashboard_on_launch = !a.cfg.settings.show_dashboard_on_launch;
                if !a.read_only_config {
                    let _ = config::save_v1(&a.cfg);
                }
                dashboard_ui::refresh_dashboard_if_open(
                    &a.cfg,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
            });
            LRESULT(0)
        }
        dashboard_ui::WM_DASHBOARD_QUIT => {
            tray_remove(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        settings_ui::WM_SETTINGS_REQUEST_TRY_WHEEL => {
            if let Some(pending) = settings_ui::take_pending_config() {
                with_app(|a| {
                    a.cfg = pending;
                    let cur = App::cursor();
                    a.open_interactive_at(cur);
                });
            } else {
                with_app(|a| {
                    let cur = App::cursor();
                    a.open_interactive_at(cur);
                });
            }
            LRESULT(0)
        }
        settings_ui::WM_SETTINGS_REQUEST_ONBOARDING => {
            let cfg = with_app(|a| a.cfg.clone());
            if let Some(cfg) = cfg {
                dashboard_ui::open_dashboard_window(
                    hwnd,
                    &cfg,
                    DashboardMode::Welcome,
                    autostart_enabled(),
                    MouseHook::is_enabled(),
                    hook_error(),
                );
            }
            LRESULT(0)
        }
        WM_ACTION_ERROR => {
            if let Some(err) = take_last_action_error() {
                let dark = with_app(|a| a.cfg.effective_dark()).unwrap_or(true);
                toast_ui::show_toast(ToastKind::Error, "Action failed", Some(&err), dark);
            }
            LRESULT(0)
        }
        icons::WM_ICONS_READY => {
            with_app(|a| {
                if a.cfg.settings.show_icons && !a.tile_slices.is_empty() {
                    a.icons = icons::resolve_slice_icons(&a.tile_slices, None, true);
                }
            });
            LRESULT(0)
        }
        toast_ui::WM_ORVYN_TOAST => {
            toast_ui::drain_posted_toasts();
            LRESULT(0)
        }
        settings_ui::WM_SETTINGS_APPLIED => {
            if let Some(cfg) = settings_ui::take_pending_config() {
                let dark = cfg.effective_dark();
                with_app(|a| a.apply_config(cfg, false));
                toast_ui::show_toast(ToastKind::Success, "Settings saved", None, dark);
            }
            LRESULT(0)
        }
        settings_ui::WM_SETTINGS_RECORDING_STATE => {
            with_app(|a| {
                if wp.0 != 0 {
                    a.hotkeys.unregister_all(hwnd);
                } else {
                    let _ = a.hotkeys.apply(hwnd, &a.cfg);
                }
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let new_icon = make_tray_icon();
            if !new_icon.is_invalid() {
                let old = TRAY_ICON.swap(new_icon.0 as isize, Relaxed);
                if old != 0 {
                    let _ = DestroyIcon(HICON(old as *mut c_void));
                }
                tray_update_icon(hwnd);
            }
            v2_ui::on_system_setting_change();
            if let Some(cfg) = with_app(|a| a.cfg.clone()) {
                file_tools_studio::on_system_theme_change(&cfg);
            }
            LRESULT(0)
        }
        m if m != 0 && m == TASKBAR_MSG.load(Relaxed) => {
            tray_add(hwnd);
            LRESULT(0)
        }
        WM_ACTIVATE_EXISTING => {
            match wp.0 {
                1 => {
                    let cfg = with_app(|a| a.cfg.clone());
                    if let Some(cfg) = cfg {
                        v2_ui::open_v2_window(
                            hwnd,
                            &cfg,
                            Some(v2_ui::state::Page::Settings),
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    }
                }
                2 => {
                    let cfg = with_app(|a| a.cfg.clone());
                    if let Some(cfg) = cfg {
                        v2_ui::open_v2_onboarding(
                            hwnd,
                            &cfg,
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    }
                }
                _ => {
                    let cfg = with_app(|a| a.cfg.clone());
                    if let Some(cfg) = cfg {
                        v2_ui::open_v2_window(
                            hwnd,
                            &cfg,
                            Some(v2_ui::state::Page::Home),
                            autostart_enabled(),
                            MouseHook::is_enabled(),
                            hook_error(),
                        );
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            tray_remove(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_ENDSESSION => {
            if wp.0 != 0 {
                tray_remove(hwnd);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONUP => {
            with_app(|a| {
                if a.interactive_open {
                    let cur = App::cursor();
                    a.activate_interactive_at(cur);
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            with_app(|a| {
                if a.interactive_open {
                    if !a.nav_stack.is_empty() {
                        a.nav_stack.pop();
                        a.refresh_level_visuals();
                        a.render_and_present(1.0, 1.0, 1.0);
                    } else {
                        a.start_closing(None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) as i16) as i32;
            with_app(|a| {
                if a.interactive_open && a.cfg.workspaces.len() > 1 {
                    let len = a.cfg.workspaces.len();
                    let cur_idx = a
                        .cfg
                        .workspaces
                        .iter()
                        .position(|w| w.id == a.cfg.active_workspace)
                        .unwrap_or(0);
                    let next_idx = if delta > 0 {
                        (cur_idx + len - 1) % len
                    } else {
                        (cur_idx + 1) % len
                    };
                    let next_id = a.cfg.workspaces[next_idx].id.clone();
                    a.switch_workspace(&next_id);
                    a.nav_stack.clear();
                    a.refresh_level_visuals();
                    a.render_and_present(1.0, 1.0, 1.0);
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            with_app(|a| {
                if !a.interactive_open {
                    return;
                }
                if vk == VK_ESCAPE.0 {
                    a.start_closing(None);
                } else if vk == VK_BACK.0 {
                    if !a.nav_stack.is_empty() {
                        a.nav_stack.pop();
                        a.refresh_level_visuals();
                        a.render_and_present(1.0, 1.0, 1.0);
                    } else {
                        a.start_closing(None);
                    }
                } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    if let Some(idx) = a.kbd_sel {
                        if a.handle_slice_or_center(HitResult::Slice(idx)) {
                            a.render_and_present(1.0, 1.0, 1.0);
                        }
                    } else {
                        let cur = App::cursor();
                        a.activate_interactive_at(cur);
                    }
                } else if vk == VK_HOME.0 {
                    if !a.tile_slices.is_empty() {
                        a.kbd_sel = Some(0);
                        for (i, h) in a.hover.iter_mut().enumerate() {
                            *h = if i == 0 { 1.0 } else { 0.0 };
                        }
                        a.render_and_present(1.0, 1.0, 1.0);
                    }
                } else if vk == VK_RIGHT.0 || vk == VK_DOWN.0 || vk == VK_TAB.0 {
                    let len = a.tile_slices.len();
                    if len > 0 {
                        let next = a.kbd_sel.map_or(0, |i| (i + 1) % len);
                        a.kbd_sel = Some(next);
                        for (i, h) in a.hover.iter_mut().enumerate() {
                            *h = if i == next { 1.0 } else { 0.0 };
                        }
                        a.render_and_present(1.0, 1.0, 1.0);
                    }
                } else if vk == VK_LEFT.0 || vk == VK_UP.0 {
                    let len = a.tile_slices.len();
                    if len > 0 {
                        let next = a.kbd_sel.map_or(len - 1, |i| (i + len - 1) % len);
                        a.kbd_sel = Some(next);
                        for (i, h) in a.hover.iter_mut().enumerate() {
                            *h = if i == next { 1.0 } else { 0.0 };
                        }
                        a.render_and_present(1.0, 1.0, 1.0);
                    }
                } else if (0x31..=0x39).contains(&vk) {
                    let idx = (vk - 0x31) as usize;
                    if let Some(ws_id) = a.cfg.workspaces.get(idx).map(|w| w.id.clone()) {
                        a.switch_workspace(&ws_id);
                        a.nav_stack.clear();
                        a.refresh_level_visuals();
                        a.render_and_present(1.0, 1.0, 1.0);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            let vk = wp.0 as u16;
            if vk == 0x73u16 && (lp.0 & (1 << 29)) != 0 {
                with_app(|a| {
                    if a.interactive_open {
                        a.start_closing(None);
                    } else {
                        a.hide();
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            with_app(|a| {
                if a.interactive_open {
                    a.start_closing(None);
                } else {
                    a.hide();
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) == WA_INACTIVE as usize {
                with_app(|a| {
                    if a.interactive_open && !a.suppress_blur_close {
                        a.prev_foreground = None;
                        a.start_closing(None);
                    }
                });
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ------------------------------------------------------------------ entry point

const ID_HOTKEY_CONVERT_WHEEL: i32 = 9001;
const ID_HOTKEY_EDIT_WHEEL: i32 = 9002;
const TIMER_DRAG_POLL: usize = 9003;

thread_local! {
    static DRAG_TRACKER: std::cell::RefCell<file_tools_drag::ExplorerDragTracker> =
        std::cell::RefCell::new(file_tools_drag::ExplorerDragTracker::default());
}

unsafe fn register_file_wheel_hotkeys(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, HOT_KEY_MODIFIERS, VK_F8, VK_F9};
    let _ = RegisterHotKey(hwnd, ID_HOTKEY_CONVERT_WHEEL, HOT_KEY_MODIFIERS(0), VK_F8.0 as u32);
    let _ = RegisterHotKey(hwnd, ID_HOTKEY_EDIT_WHEEL, HOT_KEY_MODIFIERS(0), VK_F9.0 as u32);
}

unsafe fn unregister_file_wheel_hotkeys(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
    let _ = UnregisterHotKey(hwnd, ID_HOTKEY_CONVERT_WHEEL);
    let _ = UnregisterHotKey(hwnd, ID_HOTKEY_EDIT_WHEEL);
}

fn extract_archive_cli(in_path: &std::path::Path, dest: &std::path::Path) -> Result<std::path::PathBuf, String> {
    if !in_path.exists() {
        return Err(format!("Archive file not found: {}", in_path.display()));
    }
    let ext = in_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "zip" {
        file_tools::archive_ops::extract_zip(in_path, dest)
    } else {
        let rt = file_tools::engine::CapabilityRegistry::discover(
            &file_tools::engines_dir(),
            &file_tools::engines_config_path(),
        );
        let exe = rt
            .engines
            .iter()
            .find(|e| e.manifest.id == "archive-7z")
            .and_then(|e| e.resolved_path.clone());
        match exe {
            Some(p) => {
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                file_tools::archive_ops::extract_with_7z(&p, in_path, dest, &cancel)
            }
            None => Err(format!(
                "Cannot extract '.{ext}': 7-Zip engine not found. Install 7-Zip or configure it in File Tools Studio."
            )),
        }
    }
}

fn try_run_cli(args: &[String]) -> Option<i32> {
    if args.len() < 2 {
        return None;
    }
    let cmd = args[1].to_ascii_lowercase();
    match cmd.as_str() {
        "--help" | "-h" | "help" => {
            println!("Orvyn V2 — Native Windows Radial Launcher & File Tools");
            println!("Usage:");
            println!("  orvyn [--portable] [--dashboard | --settings | --studio | --welcome]");
            println!("  orvyn convert <input> --to <ext> [--out <dir>] [--quality <1-100>]");
            println!("  orvyn convert <archive.zip|7z|rar|tar> --extract [--out <dir>]");
            println!("  orvyn image resize <input> --width <px> [--height <px>] [--out <dir>]");
            println!("  orvyn image rotate <input> --deg <90|180|270> [--out <dir>]");
            println!("  orvyn image strip-exif <input> [--out <dir>]");
            println!("  orvyn image watermark <input> --text <label> [--out <dir>]");
            println!("  orvyn pdf inspect <input.pdf>");
            println!("  orvyn pdf merge <a.pdf> <b.pdf> [...] --out <out.pdf>");
            println!("  orvyn pdf split <input.pdf> --pages <1,2,3> --out <out.pdf>");
            println!("  orvyn pdf rotate <input.pdf> --deg <90|180|270> --out <out.pdf>");
            println!("  orvyn archive create <file_or_dir>... --out <archive.zip>");
            println!("  orvyn archive inspect <archive.zip>");
            println!("  orvyn explorer <install | remove | status>");
            Some(0)
        }
        "explorer" if args.len() >= 3 => {
            match args[2].as_str() {
                "status" => {
                    println!(
                        "{}",
                        if file_tools::explorer::is_explorer_menu_installed() {
                            "installed"
                        } else {
                            "not_installed"
                        }
                    );
                    Some(0)
                }
                "install" => match std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| file_tools::explorer::install_explorer_menu(&exe))
                {
                    Ok(()) => { println!("installed"); Some(0) }
                    Err(e) => { eprintln!("Error: {e}"); Some(1) }
                },
                "remove" => match file_tools::explorer::remove_explorer_menu() {
                    Ok(()) => { println!("removed"); Some(0) }
                    Err(e) => { eprintln!("Error: {e}"); Some(1) }
                },
                other => { eprintln!("Unknown explorer command '{other}'"); Some(1) }
            }
        }
        "convert" => {
            let mut input: Option<String> = None;
            let mut to_fmt: Option<String> = None;
            let mut out_dir: Option<String> = None;
            let mut quality: Option<u8> = None;
            let mut extract = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--to" if i + 1 < args.len() => {
                        to_fmt = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--out" if i + 1 < args.len() => {
                        out_dir = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--quality" if i + 1 < args.len() => {
                        quality = args[i + 1].parse::<u8>().ok();
                        i += 2;
                    }
                    "--extract" => {
                        extract = true;
                        i += 1;
                    }
                    a if !a.starts_with('-') && input.is_none() => {
                        input = Some(a.to_string());
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
            let Some(in_p) = input else {
                eprintln!("Usage: orvyn convert <input> (--to <ext> | --extract) [--out <dir>] [--quality <1-100>]");
                return Some(1);
            };
            let in_path = std::path::PathBuf::from(&in_p);
            let dest = out_dir
                .map(std::path::PathBuf::from)
                .or_else(|| in_path.parent().map(|p| p.to_path_buf()))
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            if extract {
                return match extract_archive_cli(&in_path, &dest) {
                    Ok(p) => { println!("{}", p.display()); Some(0) }
                    Err(e) => { eprintln!("Error: {e}"); Some(1) }
                };
            }
            let Some(fmt) = to_fmt else {
                eprintln!("Usage: orvyn convert <input> --to <ext> [--out <dir>] [--quality <1-100>]");
                return Some(1);
            };
            let in_ext = in_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let in_norm = file_tools::builtin_workers::normalize_ext(&in_ext);
            let fmt_norm = file_tools::builtin_workers::normalize_ext(&fmt);
            let res = if in_norm == fmt_norm {
                Err(format!(
                    "Skipping no-op conversion: file is already '.{}'",
                    fmt_norm.to_ascii_uppercase()
                ))
            } else if file_tools::image_ops::is_supported_image_ext(&in_norm)
                && file_tools::image_ops::is_supported_image_ext(&fmt_norm)
            {
                file_tools::image_ops::convert_image(&in_path, &dest, &fmt_norm, quality)
            } else {
                let job_id = file_tools::queue::next_job_id("cli");
                file_tools::builtin_workers::run_builtin_conversion(&in_path, &dest, &fmt_norm, &job_id)
            };
            match res {
                Ok(out_path) => { println!("{}", out_path.display()); Some(0) }
                Err(e) => { eprintln!("Error: {e}"); Some(1) }
            }
        }
        "image" if args.len() >= 4 => {
            let sub = args[2].as_str();
            let in_path = std::path::PathBuf::from(&args[3]);
            let mut width: Option<u32> = None;
            let mut height: Option<u32> = None;
            let mut deg: u16 = 90;
            let mut wm_text: String = "ORVYN".into();
            let mut out_dir = in_path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| std::path::PathBuf::from("."));
            let mut i = 4;
            while i < args.len() {
                match args[i].as_str() {
                    "--width" if i + 1 < args.len() => { width = args[i + 1].parse().ok(); i += 2; }
                    "--height" if i + 1 < args.len() => { height = args[i + 1].parse().ok(); i += 2; }
                    "--deg" | "--degrees" if i + 1 < args.len() => {
                        match args[i + 1].parse::<u16>() {
                            Ok(v) if matches!(v % 360, 0 | 90 | 180 | 270) => deg = v % 360,
                            _ => {
                                eprintln!("Error: Invalid rotation degrees '{}'. Use 90, 180, or 270.", args[i + 1]);
                                return Some(1);
                            }
                        }
                        i += 2;
                    }
                    "--text" if i + 1 < args.len() => { wm_text = args[i + 1].clone(); i += 2; }
                    "--out" if i + 1 < args.len() => { out_dir = std::path::PathBuf::from(&args[i + 1]); i += 2; }
                    _ => i += 1,
                }
            }
            let res = match sub {
                "resize" => file_tools::image_ops::resize_image(&in_path, &out_dir, width, height, None, None),
                "rotate" => file_tools::image_ops::rotate_image(&in_path, &out_dir, deg),
                "strip-exif" => file_tools::image_ops::strip_metadata(&in_path, &out_dir, None),
                "watermark" => file_tools::image_ops::watermark_image(&in_path, &out_dir, &wm_text, 0.72),
                _ => Err(format!("Unknown image command '{sub}'")),
            };
            match res {
                Ok(p) => { println!("{}", p.display()); Some(0) }
                Err(e) => { eprintln!("Error: {e}"); Some(1) }
            }
        }
        "pdf" if args.len() >= 4 => {
            let sub = args[2].as_str();
            let mut files = Vec::new();
            let mut out_path: Option<std::path::PathBuf> = None;
            let mut pages: Vec<u32> = Vec::new();
            let mut deg: i64 = 90;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--out" if i + 1 < args.len() => { out_path = Some(std::path::PathBuf::from(&args[i + 1])); i += 2; }
                    "--pages" if i + 1 < args.len() => {
                        match file_tools::pdf_ops::parse_page_ranges(&args[i + 1]) {
                            Ok(parsed) => pages = parsed,
                            Err(e) => { eprintln!("Error: {e}"); return Some(1); }
                        }
                        i += 2;
                    }
                    "--deg" | "--degrees" if i + 1 < args.len() => {
                        match args[i + 1].parse::<u16>() {
                            Ok(v) if matches!(v % 360, 0 | 90 | 180 | 270) => deg = (v % 360) as i64,
                            _ => {
                                eprintln!("Error: Invalid rotation degrees '{}'. Use 90, 180, or 270.", args[i + 1]);
                                return Some(1);
                            }
                        }
                        i += 2;
                    }
                    a if !a.starts_with('-') => { files.push(std::path::PathBuf::from(a)); i += 1; }
                    _ => i += 1,
                }
            }
            match sub {
                "inspect" => match files.first().ok_or("Missing PDF path").and_then(|p| file_tools::pdf_ops::inspect_pdf(p).map_err(|e| Box::leak(e.into_boxed_str()) as &str)) {
                    Ok(info) => { println!("version={} pages={} objects={}", info.version, info.page_count, info.object_count); Some(0) }
                    Err(e) => { eprintln!("Error: {e}"); Some(1) }
                },
                "merge" => {
                    let out = out_path.unwrap_or_else(|| std::path::PathBuf::from("merged.pdf"));
                    match file_tools::pdf_ops::merge_pdfs(&files, &out) {
                        Ok(p) => { println!("{}", p.display()); Some(0) }
                        Err(e) => { eprintln!("Error: {e}"); Some(1) }
                    }
                }
                "split" => {
                    let Some(src) = files.first() else { eprintln!("Missing PDF path"); return Some(1); };
                    let out = out_path.unwrap_or_else(|| std::path::PathBuf::from("extracted.pdf"));
                    match file_tools::pdf_ops::extract_pdf_pages(src, &pages, &out) {
                        Ok(p) => { println!("{}", p.display()); Some(0) }
                        Err(e) => { eprintln!("Error: {e}"); Some(1) }
                    }
                }
                "rotate" => {
                    let Some(src) = files.first() else { eprintln!("Missing PDF path"); return Some(1); };
                    let out = out_path.unwrap_or_else(|| std::path::PathBuf::from("rotated.pdf"));
                    match file_tools::pdf_ops::rotate_pdf(src, deg, &out) {
                        Ok(p) => { println!("{}", p.display()); Some(0) }
                        Err(e) => { eprintln!("Error: {e}"); Some(1) }
                    }
                }
                _ => { eprintln!("Unknown pdf command '{sub}'"); Some(1) }
            }
        }
        "archive" if args.len() >= 4 => {
            let sub = args[2].as_str();
            let mut files = Vec::new();
            let mut out_path: Option<std::path::PathBuf> = None;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--out" if i + 1 < args.len() => { out_path = Some(std::path::PathBuf::from(&args[i + 1])); i += 2; }
                    a if !a.starts_with('-') => { files.push(std::path::PathBuf::from(a)); i += 1; }
                    _ => i += 1,
                }
            }
            match sub {
                "create" => {
                    let out = out_path.unwrap_or_else(|| std::path::PathBuf::from("archive.zip"));
                    match file_tools::archive_ops::create_zip(&files, &out) {
                        Ok(p) => { println!("{}", p.display()); Some(0) }
                        Err(e) => { eprintln!("Error: {e}"); Some(1) }
                    }
                }
                "inspect" => {
                    let Some(src) = files.first() else { eprintln!("Missing archive path"); return Some(1); };
                    match file_tools::archive_ops::inspect_zip(src) {
                        Ok(entries) => {
                            for e in entries {
                                println!("{} ({} bytes)", e.name, e.uncompressed_bytes);
                            }
                            Some(0)
                        }
                        Err(e) => { eprintln!("Error: {e}"); Some(1) }
                    }
                }
                "extract" => {
                    let Some(src) = files.first() else {
                        eprintln!("Usage: orvyn archive extract <archive> --out <directory>");
                        return Some(1);
                    };
                    let dest = out_path
                        .or_else(|| src.parent().map(|p| p.to_path_buf()))
                        .unwrap_or_else(|| std::path::PathBuf::from("."));
                    match extract_archive_cli(src, &dest) {
                        Ok(p) => { println!("{}", p.display()); Some(0) }
                        Err(e) => { eprintln!("Error: {e}"); Some(1) }
                    }
                }
                _ => { eprintln!("Unknown archive command '{sub}'. Use create, inspect, or extract."); Some(1) }
            }
        }
        _ => None,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = try_run_cli(&args) {
        std::process::exit(code);
    }
    let force_portable = args.iter().any(|a| a == "--portable");
    let force_welcome = args.iter().any(|a| a == "--welcome");
    let force_dashboard = args.iter().any(|a| a == "--dashboard");
    let force_settings = args.iter().any(|a| a == "--settings");
    let force_studio = args.iter().any(|a| a == "--studio");
    let force_convert_wheel = args.iter().any(|a| a == "--convert-wheel");
    let force_edit_wheel = args.iter().any(|a| a == "--edit-wheel");
    let wheel_files: Vec<std::path::PathBuf> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .map(std::path::PathBuf::from)
        .filter(|p| p.exists())
        .collect();

    let storage = config::init_storage_mode(force_portable);

    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(None, true, w!("Local\\OrvynSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(w!("OrvynCtl"), PCWSTR::null()) {
                if !existing.is_invalid() {
                    let wp = if force_settings {
                        1
                    } else if force_welcome {
                        2
                    } else {
                        0
                    };
                    let _ = PostMessageW(existing, WM_ACTIVATE_EXISTING, WPARAM(wp), LPARAM(0));
                }
            }
            return;
        }
        timeBeginPeriod(1);

        let hinst: HINSTANCE = GetModuleHandleW(None)
            .map(|m| HINSTANCE(m.0))
            .unwrap_or_default();

        let ctl_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(ctl_proc),
            hInstance: hinst,
            lpszClassName: w!("OrvynCtl"),
            ..Default::default()
        };
        RegisterClassExW(&ctl_class);
        let overlay_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_proc),
            hInstance: hinst,
            lpszClassName: w!("OrvynOverlay"),
            ..Default::default()
        };
        RegisterClassExW(&overlay_class);

        let Ok(ctl) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("OrvynCtl"),
            w!("Orvyn"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        toast_ui::register_main_hwnd(ctl);
        let Ok(overlay) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("OrvynOverlay"),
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
            return;
        };

        TASKBAR_MSG.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);

        if storage.kind == config::StorageKind::Installed {
            migrate_legacy_autostart();
        }
        let (cfg, err, read_only_config) = config::load_v1();
        TRAY_ICON.store(make_tray_icon().0 as isize, Relaxed);
        let now = Instant::now();
        let trigger = App::trigger_button(&cfg);
        let flick_px = (cfg.settings.flick_px * GetDpiForSystem() as f32 / 96.0)
            .round()
            .max(1.0) as u32;
        MouseHook::set_allow_injected(cfg.settings.allow_injected);
        let hook = match mouse_hook::MouseHook::install(ctl, hinst, trigger, flick_px) {
            Ok(hook) => Some(hook),
            Err(e) => {
                if let Ok(mut g) = HOOK_ERROR.lock() {
                    *g = Some(e.to_string());
                }
                None
            }
        };
        let mut hotkeys = HotkeyManager::default();
        let hk_errors = hotkeys.apply(ctl, &cfg);
        let mut text = TextEngine::new();
        text.set_font(&cfg.settings.font_family);

        let show_welcome = !force_studio
            && !force_convert_wheel
            && !force_edit_wheel
            && (force_welcome || !cfg.settings.onboarding_completed);
        let show_dash = !show_welcome && (force_dashboard || cfg.settings.show_dashboard_on_launch);
        let cfg_clone = cfg.clone();

        let app = App {
            reducer: Reducer::new(
                trigger,
                Thresholds {
                    hold_ms: cfg.settings.hold_ms,
                    flick_px,
                },
            ),
            effect_router: EffectRouter::default(),
            hotkeys,
            interactive_open: false,
            gesture_origin: None,
            nav_stack: Vec::new(),
            terminal_token: None,
            cfg,
            read_only_config,
            ctl,
            overlay,
            text,
            center: (0, 0),
            half: 0,
            k: 1.0,
            layout: compute_radial_layout(8, 360.0, 56.0, 14.0, 0.40, 1080.0),
            pm: None,
            backdrop: None,
            dib: None,
            capture_buf: Vec::new(),
            buf_size: 0,
            hover: Vec::new(),
            center_hover: 0.0,
            tile_slices: Vec::new(),
            tile_hints: Vec::new(),
            icons: Vec::new(),
            open_at: now,
            last: now,
            closing: false,
            close_at: now,
            close_sel: None,
            suppress_blur_close: false,
            prev_foreground: None,
            kbd_sel: None,
            last_cursor: (0, 0),
        };
        APP.with(|a| *a.borrow_mut() = Some(app));

        tray_add(ctl);

        if show_welcome {
            v2_ui::open_v2_onboarding(
                ctl,
                &cfg_clone,
                autostart_enabled(),
                MouseHook::is_enabled(),
                hook_error(),
            );
        } else if show_dash {
            v2_ui::open_v2_window(
                ctl,
                &cfg_clone,
                Some(v2_ui::state::Page::Home),
                autostart_enabled(),
                MouseHook::is_enabled(),
                hook_error(),
            );
        }
        if force_settings {
            v2_ui::open_v2_window(
                ctl,
                &cfg_clone,
                Some(v2_ui::state::Page::Settings),
                autostart_enabled(),
                MouseHook::is_enabled(),
                hook_error(),
            );
        }
        if force_studio {
            v2_ui::open_v2_window(
                ctl,
                &cfg_clone,
                Some(v2_ui::state::Page::FileTools),
                autostart_enabled(),
                MouseHook::is_enabled(),
                hook_error(),
            );
        }
        register_file_wheel_hotkeys(ctl);
        let _ = SetTimer(ctl, TIMER_DRAG_POLL, 40, None);
        if force_convert_wheel {
            file_tools_wheel::open_file_wheel(
                &cfg_clone,
                file_tools_wheel::FileWheelMode::Convert,
                wheel_files.clone(),
            );
        } else if force_edit_wheel {
            file_tools_wheel::open_file_wheel(
                &cfg_clone,
                file_tools_wheel::FileWheelMode::Edit,
                wheel_files.clone(),
            );
        }

        if let Some(fb) = &storage.fallback_reason {
            toast_ui::show_toast(
                ToastKind::Warning,
                "Portable fallback active",
                Some(fb),
                cfg_clone.effective_dark(),
            );
        } else if let Some(herr) = hook_error() {
            toast_ui::show_toast(
                ToastKind::Error,
                "Mouse trigger hook failed",
                Some(&herr),
                cfg_clone.effective_dark(),
            );
        } else if let Some(e) = err {
            toast_ui::show_toast(
                ToastKind::Warning,
                "Configuration notice",
                Some(&e),
                cfg_clone.effective_dark(),
            );
        } else if !hk_errors.is_empty() {
            toast_ui::show_toast(
                ToastKind::Warning,
                "Hotkey conflict",
                Some(&hk_errors.join(" | ")),
                cfg_clone.effective_dark(),
            );
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        with_app(|a| a.shutdown());
        drop(hook);
        let _ = KillTimer(ctl, TIMER_DRAG_POLL);
        unregister_file_wheel_hotkeys(ctl);
        tray_remove(ctl);
        windows::Win32::System::Ole::OleUninitialize();
        let icon_raw = TRAY_ICON.swap(0, Relaxed);
        if icon_raw != 0 {
            let _ = DestroyIcon(HICON(icon_raw as *mut c_void));
        }
        timeEndPeriod(1);
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn cli_image_rotate_degrees_and_archive_extract_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "orvyn_cli_reg_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("sample.png");
        image::RgbaImage::from_pixel(32, 20, image::Rgba([56, 189, 248, 255]))
            .save(&src)
            .unwrap();

        let rot180_args: Vec<String> = [
            "orvyn", "image", "rotate", src.to_str().unwrap(), "--degrees", "180",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(try_run_cli(&rot180_args), Some(0));
        assert!(dir.join("sample (rot180).png").exists());

        let bad_deg_args: Vec<String> = [
            "orvyn", "image", "rotate", src.to_str().unwrap(), "--degrees", "45",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(try_run_cli(&bad_deg_args), Some(1));

        let zip_path = dir.join("pack.zip");
        let create_args: Vec<String> = [
            "orvyn", "archive", "create", src.to_str().unwrap(), "--out", zip_path.to_str().unwrap(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(try_run_cli(&create_args), Some(0));
        assert!(zip_path.exists());

        let ext_dir = dir.join("out_dir");
        let extract_args: Vec<String> = [
            "orvyn", "archive", "extract", zip_path.to_str().unwrap(), "--out", ext_dir.to_str().unwrap(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(try_run_cli(&extract_args), Some(0));
        assert!(ext_dir.join("pack").join("sample.png").exists());

        let missing_args: Vec<String> = [
            "orvyn", "archive", "extract", dir.join("nope.zip").to_str().unwrap(), "--out", ext_dir.to_str().unwrap(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(try_run_cli(&missing_args), Some(1));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
