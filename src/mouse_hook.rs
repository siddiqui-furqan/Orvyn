//! Global trigger capture. No internal event queue: accepted Down/Up/Move records use the
//! Win32 message queue directly. Policy: swallow Down only after PostMessage accepts it; pass
//! Down through when posting fails or an emergency Up is pending. Up after an accepted Down is
//! always swallowed: if posting fails, publish it into the single-slot atomic Up fallback. The UI
//! polls that fallback from the already-active gesture timer. While it is occupied, new Downs pass
//! through. Moves are never swallowed; only one threshold-crossing move is posted per gesture.
use crate::gesture::{Point, TriggerButton};
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, LLMHF_INJECTED,
    MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_APP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

pub const WM_HOOK_DOWN: u32 = WM_APP + 10;
pub const WM_HOOK_UP: u32 = WM_APP + 11;
pub const WM_HOOK_MOVE: u32 = WM_APP + 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HookButton {
    XButton1 = 1,
    XButton2 = 2,
    Middle = 3,
    ShiftRight = 4,
}
impl From<TriggerButton> for HookButton {
    fn from(value: TriggerButton) -> Self {
        match value {
            TriggerButton::XButton1 => Self::XButton1,
            TriggerButton::XButton2 => Self::XButton2,
            TriggerButton::Middle => Self::Middle,
            TriggerButton::ShiftRight => Self::ShiftRight,
        }
    }
}
impl From<HookButton> for TriggerButton {
    fn from(value: HookButton) -> Self {
        match value {
            HookButton::XButton1 => Self::XButton1,
            HookButton::XButton2 => Self::XButton2,
            HookButton::Middle => Self::Middle,
            HookButton::ShiftRight => Self::ShiftRight,
        }
    }
}

static RIGHT_CAPTURED: AtomicBool = AtomicBool::new(false);

unsafe fn vk_down(vk: i32) -> bool {
    (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HookEvent {
    pub token: u64,
    pub button: HookButton,
    pub point: Point,
    pub at_ms: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownDelivery {
    PassThrough,
    Captured,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpDelivery {
    Posted,
    EmergencySlot,
    NotOwned,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveDelivery {
    Posted,
    Dropped,
}

pub fn decide_down(post_accepted: bool, emergency_up_pending: bool) -> DownDelivery {
    if post_accepted && !emergency_up_pending {
        DownDelivery::Captured
    } else {
        DownDelivery::PassThrough
    }
}
pub fn decide_up(
    active_token: u64,
    post_accepted: bool,
    emergency_slot_available: bool,
) -> UpDelivery {
    if active_token == 0 {
        UpDelivery::NotOwned
    } else if post_accepted {
        UpDelivery::Posted
    } else if emergency_slot_available {
        UpDelivery::EmergencySlot
    } else {
        UpDelivery::NotOwned
    }
}
pub fn decide_move(post_accepted: bool) -> MoveDelivery {
    if post_accepted {
        MoveDelivery::Posted
    } else {
        MoveDelivery::Dropped
    }
}

static TARGET_HWND: AtomicUsize = AtomicUsize::new(0);
static TRIGGER: AtomicU8 = AtomicU8::new(3);
static ENABLED: AtomicBool = AtomicBool::new(true);
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
static ACTIVE_TOKEN: AtomicU64 = AtomicU64::new(0);
static ACTIVE_BUTTON: AtomicU8 = AtomicU8::new(0);
static ACTIVE_X: AtomicI32 = AtomicI32::new(0);
static ACTIVE_Y: AtomicI32 = AtomicI32::new(0);
static FLICK_PX: AtomicU32 = AtomicU32::new(26);
static FLICK_SENT: AtomicBool = AtomicBool::new(false);
static CANCELLED_THROUGH: AtomicU64 = AtomicU64::new(0);
static IN_HOOK: AtomicBool = AtomicBool::new(false);
static UP_PENDING: AtomicBool = AtomicBool::new(false);
static UP_TOKEN: AtomicU64 = AtomicU64::new(0);
static UP_BUTTON: AtomicU8 = AtomicU8::new(0);
static UP_X: AtomicI32 = AtomicI32::new(0);
static UP_Y: AtomicI32 = AtomicI32::new(0);
static UP_AT: AtomicU64 = AtomicU64::new(0);
// Set once by prepare_shutdown. Latches: no fallback Up is drained and no hook event is handled after.
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static ALLOW_INJECTED: AtomicBool = AtomicBool::new(false);

// Lightweight lock-free diagnostics (read on UI thread / settings UI).
static DIAG_DOWN_PHYSICAL: AtomicU64 = AtomicU64::new(0);
static DIAG_DOWN_INJECTED: AtomicU64 = AtomicU64::new(0);
static DIAG_INJECTED_SKIPPED: AtomicU64 = AtomicU64::new(0);
static DIAG_MISMATCH_SKIPPED: AtomicU64 = AtomicU64::new(0);
static DIAG_POST_OK: AtomicU64 = AtomicU64::new(0);
static DIAG_POST_FAIL: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct HookDiagnostics {
    pub in_hook: bool,
    pub enabled: bool,
    pub allow_injected: bool,
    pub trigger_code: u8,
    pub down_physical: u64,
    pub down_injected: u64,
    pub injected_skipped: u64,
    pub mismatch_skipped: u64,
    pub post_ok: u64,
    pub post_fail: u64,
}

pub fn diagnostics() -> HookDiagnostics {
    HookDiagnostics {
        in_hook: IN_HOOK.load(Ordering::Acquire),
        enabled: ENABLED.load(Ordering::Acquire),
        allow_injected: ALLOW_INJECTED.load(Ordering::Acquire),
        trigger_code: configured_trigger(),
        down_physical: DIAG_DOWN_PHYSICAL.load(Ordering::Relaxed),
        down_injected: DIAG_DOWN_INJECTED.load(Ordering::Relaxed),
        injected_skipped: DIAG_INJECTED_SKIPPED.load(Ordering::Relaxed),
        mismatch_skipped: DIAG_MISMATCH_SKIPPED.load(Ordering::Relaxed),
        post_ok: DIAG_POST_OK.load(Ordering::Relaxed),
        post_fail: DIAG_POST_FAIL.load(Ordering::Relaxed),
    }
}

fn button_code(button: HookButton) -> u8 {
    button as u8
}
fn decode_button(code: u8) -> Option<HookButton> {
    match code {
        1 => Some(HookButton::XButton1),
        2 => Some(HookButton::XButton2),
        3 => Some(HookButton::Middle),
        4 => Some(HookButton::ShiftRight),
        _ => None,
    }
}
fn configured_trigger() -> u8 {
    TRIGGER.load(Ordering::Acquire)
}
fn pack_point(p: Point) -> LPARAM {
    LPARAM(((p.x as u32 as u64) << 32 | p.y as u32 as u64) as isize)
}
pub fn unpack_point(value: LPARAM) -> Point {
    let bits = value.0 as u64;
    Point {
        x: (bits >> 32) as u32 as i32,
        y: bits as u32 as i32,
    }
}
fn post(hwnd: HWND, msg: u32, token: u64, point: Point) -> bool {
    !hwnd.0.is_null()
        && unsafe { PostMessageW(hwnd, msg, WPARAM(token as usize), pack_point(point)).is_ok() }
}

/// Owns the WH_MOUSE_LL resource. Dropping always removes the hook.
pub struct MouseHook {
    hook: HHOOK,
}
impl MouseHook {
    /// # Safety
    /// `module` must remain loaded and `hwnd` valid until this owner is dropped after the message loop.
    pub unsafe fn install(
        hwnd: HWND,
        module: HINSTANCE,
        trigger: TriggerButton,
        flick_px: u32,
    ) -> windows::core::Result<Self> {
        Self::install_with(hwnd, module, trigger, flick_px, |m| unsafe {
            SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), m, 0)
        })
    }
    /// Seam for tests: `set_hook` stands in for SetWindowsHookExW. Production always passes the real call.
    unsafe fn install_with<F>(
        hwnd: HWND,
        module: HINSTANCE,
        trigger: TriggerButton,
        flick_px: u32,
        set_hook: F,
    ) -> windows::core::Result<Self>
    where
        F: FnOnce(HINSTANCE) -> windows::core::Result<HHOOK>,
    {
        TARGET_HWND.store(hwnd.0 as usize, Ordering::Release);
        TRIGGER.store(button_code(HookButton::from(trigger)), Ordering::Release);
        FLICK_PX.store(flick_px.max(1), Ordering::Release);
        ACTIVE_TOKEN.store(0, Ordering::Release);
        ACTIVE_BUTTON.store(0, Ordering::Release);
        FLICK_SENT.store(false, Ordering::Release);
        UP_PENDING.store(false, Ordering::Release);
        IN_HOOK.store(true, Ordering::Release);
        match set_hook(module) {
            Ok(hook) => Ok(Self { hook }),
            Err(error) => {
                IN_HOOK.store(false, Ordering::Release);
                TARGET_HWND.store(0, Ordering::Release);
                Err(error)
            }
        }
    }
    pub fn set_trigger(trigger: TriggerButton) {
        TRIGGER.store(button_code(HookButton::from(trigger)), Ordering::Release);
    }
    pub fn set_flick_px(value: u32) {
        FLICK_PX.store(value.max(1), Ordering::Release);
    }
    pub fn set_enabled(enabled: bool) {
        ENABLED.store(enabled, Ordering::Release);
    }
    pub fn set_allow_injected(allow: bool) {
        ALLOW_INJECTED.store(allow, Ordering::Release);
    }
    pub fn is_enabled() -> bool {
        ENABLED.load(Ordering::Acquire)
    }
    pub fn active_token() -> Option<u64> {
        let token = ACTIVE_TOKEN.load(Ordering::Acquire);
        (token != 0).then_some(token)
    }
    pub fn cancel_active(token: u64) {
        if Self::active_token() == Some(token) {
            CANCELLED_THROUGH.fetch_max(token, Ordering::AcqRel);
        }
    }
    pub fn is_shut_down() -> bool {
        SHUTDOWN.load(Ordering::Acquire)
    }
    /// Latch shutdown without touching the hook handle. Idempotent. Clears the fallback slot.
    pub fn latch_shutdown() {
        SHUTDOWN.store(true, Ordering::Release);
        IN_HOOK.store(false, Ordering::Release);
        UP_PENDING.store(false, Ordering::Release);
    }
    pub fn take_pending_up() -> Option<HookEvent> {
        // Clearing the flag here means a shutdown-time fallback is dropped, not replayed.
        let pending = UP_PENDING.swap(false, Ordering::AcqRel);
        if !pending || SHUTDOWN.load(Ordering::Acquire) {
            return None;
        }
        Some(HookEvent {
            token: UP_TOKEN.load(Ordering::Acquire),
            button: decode_button(UP_BUTTON.load(Ordering::Acquire))?,
            point: Point {
                x: UP_X.load(Ordering::Acquire),
                y: UP_Y.load(Ordering::Acquire),
            },
            at_ms: UP_AT.load(Ordering::Acquire),
        })
    }
    /// Stop capture and release a swallowed physical sequence without executing its selection.
    pub fn prepare_shutdown(&self) -> Option<HookButton> {
        SHUTDOWN.store(true, Ordering::Release);
        IN_HOOK.store(false, Ordering::Release);
        // Discard any occupied fallback Up so the UI timer cannot execute it after shutdown.
        UP_PENDING.store(false, Ordering::Release);
        let code = ACTIVE_BUTTON.swap(0, Ordering::AcqRel);
        let token = ACTIVE_TOKEN.swap(0, Ordering::AcqRel);
        CANCELLED_THROUGH.fetch_max(token, Ordering::AcqRel);
        ENABLED.store(false, Ordering::Release);
        decode_button(code)
    }
}
impl Drop for MouseHook {
    fn drop(&mut self) {
        let _ = self.prepare_shutdown();
        TARGET_HWND.store(0, Ordering::Release); /* SAFETY: owned hook handle from SetWindowsHookExW. */
        unsafe {
            let _ = UnhookWindowsHookEx(self.hook);
        }
    }
}

fn publish_emergency_up(event: HookEvent) -> bool {
    if UP_PENDING.load(Ordering::Acquire) {
        return false;
    }
    UP_TOKEN.store(event.token, Ordering::Relaxed);
    UP_BUTTON.store(button_code(event.button), Ordering::Relaxed);
    UP_X.store(event.point.x, Ordering::Relaxed);
    UP_Y.store(event.point.y, Ordering::Relaxed);
    UP_AT.store(event.at_ms, Ordering::Relaxed);
    UP_PENDING.store(true, Ordering::Release);
    true
}
unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code < 0 || !IN_HOOK.load(Ordering::Acquire) {
        return CallNextHookEx(None, code, wp, lp);
    }
    let msg = wp.0 as u32;
    if msg != WM_MOUSEMOVE
        && msg != WM_MBUTTONDOWN
        && msg != WM_MBUTTONUP
        && msg != WM_RBUTTONDOWN
        && msg != WM_RBUTTONDBLCLK
        && msg != WM_RBUTTONUP
        && msg != WM_XBUTTONDOWN
        && msg != WM_XBUTTONUP
    {
        return CallNextHookEx(None, code, wp, lp);
    }
    let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
    let is_injected = (info.flags & LLMHF_INJECTED) != 0;
    if info.dwExtraInfo == crate::actions::MAGIC
        || (!ALLOW_INJECTED.load(Ordering::Relaxed) && is_injected)
    {
        if msg == WM_MBUTTONDOWN || msg == WM_XBUTTONDOWN {
            DIAG_INJECTED_SKIPPED.fetch_add(1, Ordering::Relaxed);
        }
        return CallNextHookEx(None, code, wp, lp);
    }
    let point = Point {
        x: info.pt.x,
        y: info.pt.y,
    };
    if msg == WM_MOUSEMOVE {
        let token = ACTIVE_TOKEN.load(Ordering::Acquire);
        if token == 0 || FLICK_SENT.load(Ordering::Relaxed) {
            return CallNextHookEx(None, code, wp, lp);
        }
        let dx = i64::from(point.x) - i64::from(ACTIVE_X.load(Ordering::Relaxed));
        let dy = i64::from(point.y) - i64::from(ACTIVE_Y.load(Ordering::Relaxed));
        let threshold = FLICK_PX.load(Ordering::Relaxed) as u64;
        if (dx * dx + dy * dy) as u64 >= threshold * threshold {
            let hwnd = HWND(TARGET_HWND.load(Ordering::Acquire) as *mut _);
            // Movement is never swallowed. A dropped move only means the wheel opens later.
            if decide_move(post(hwnd, WM_HOOK_MOVE, token, point)) == MoveDelivery::Posted {
                FLICK_SENT.store(true, Ordering::Release);
            }
        }
        return CallNextHookEx(None, code, wp, lp);
    }
    let is_down = msg == WM_MBUTTONDOWN
        || msg == WM_XBUTTONDOWN
        || msg == WM_RBUTTONDOWN
        || msg == WM_RBUTTONDBLCLK;
    let button = if msg == WM_MBUTTONDOWN || msg == WM_MBUTTONUP {
        HookButton::Middle
    } else if msg == WM_RBUTTONDOWN || msg == WM_RBUTTONDBLCLK {
        if configured_trigger() != button_code(HookButton::ShiftRight)
            || !vk_down(VK_SHIFT.0 as i32)
            || vk_down(VK_CONTROL.0 as i32)
            || vk_down(VK_MENU.0 as i32)
            || vk_down(VK_LBUTTON.0 as i32)
        {
            return CallNextHookEx(None, code, wp, lp);
        }
        RIGHT_CAPTURED.store(true, Ordering::Release);
        HookButton::ShiftRight
    } else if msg == WM_RBUTTONUP {
        if !RIGHT_CAPTURED.swap(false, Ordering::AcqRel) {
            return CallNextHookEx(None, code, wp, lp);
        }
        HookButton::ShiftRight
    } else {
        match ((info.mouseData >> 16) & 0xffff) as u16 {
            1 => HookButton::XButton1,
            2 => HookButton::XButton2,
            _ => return CallNextHookEx(None, code, wp, lp),
        }
    };
    let bcode = button_code(button);
    if is_down {
        if is_injected {
            DIAG_DOWN_INJECTED.fetch_add(1, Ordering::Relaxed);
        } else {
            DIAG_DOWN_PHYSICAL.fetch_add(1, Ordering::Relaxed);
        }
        if !ENABLED.load(Ordering::Acquire)
            || bcode != configured_trigger()
            || UP_PENDING.load(Ordering::Acquire)
        {
            DIAG_MISMATCH_SKIPPED.fetch_add(1, Ordering::Relaxed);
            return CallNextHookEx(None, code, wp, lp);
        }
        let active = ACTIVE_TOKEN.load(Ordering::Acquire);
        if active != 0 {
            return if ACTIVE_BUTTON.load(Ordering::Acquire) == bcode {
                LRESULT(1)
            } else {
                CallNextHookEx(None, code, wp, lp)
            };
        }
        let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed).max(1);
        let hwnd = HWND(TARGET_HWND.load(Ordering::Acquire) as *mut _);
        // Post before swallowing. A full OS message queue means the physical event passes unchanged.
        let posted = post(hwnd, WM_HOOK_DOWN, token, point);
        if decide_down(posted, UP_PENDING.load(Ordering::Acquire)) == DownDelivery::PassThrough {
            DIAG_POST_FAIL.fetch_add(1, Ordering::Relaxed);
            return CallNextHookEx(None, code, wp, lp);
        }
        DIAG_POST_OK.fetch_add(1, Ordering::Relaxed);
        ACTIVE_X.store(point.x, Ordering::Relaxed);
        ACTIVE_Y.store(point.y, Ordering::Relaxed);
        ACTIVE_BUTTON.store(bcode, Ordering::Release);
        ACTIVE_TOKEN.store(token, Ordering::Release);
        FLICK_SENT.store(false, Ordering::Release);
        return LRESULT(1);
    }
    let token = ACTIVE_TOKEN.load(Ordering::Acquire);
    if token == 0 || ACTIVE_BUTTON.load(Ordering::Acquire) != bcode {
        return CallNextHookEx(None, code, wp, lp);
    }
    let event = HookEvent {
        token,
        button,
        point,
        at_ms: GetTickCount64(),
    };
    let hwnd = HWND(TARGET_HWND.load(Ordering::Acquire) as *mut _);
    let posted = post(hwnd, WM_HOOK_UP, token, point);
    match decide_up(token, posted, !UP_PENDING.load(Ordering::Acquire)) {
        UpDelivery::Posted => {
            ACTIVE_TOKEN.store(0, Ordering::Release);
            ACTIVE_BUTTON.store(0, Ordering::Release);
            FLICK_SENT.store(false, Ordering::Release);
        }
        UpDelivery::EmergencySlot => {
            // Down was swallowed, so matching Up must be swallowed too. Publish an atomic one-slot
            // fallback; further trigger Downs pass through until the UI timer consumes it.
            if publish_emergency_up(event) {
                ACTIVE_TOKEN.store(0, Ordering::Release);
                ACTIVE_BUTTON.store(0, Ordering::Release);
            }
        }
        // Slot occupied: the Up is still swallowed and the gesture stays active for the fallback.
        UpDelivery::NotOwned => {}
    }
    LRESULT(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn down_queue_saturation_passes_event_through() {
        assert_eq!(decide_down(false, false), DownDelivery::PassThrough);
        assert_eq!(decide_down(true, true), DownDelivery::PassThrough);
    }
    #[test]
    fn down_is_swallowed_only_after_acceptance() {
        assert_eq!(decide_down(true, false), DownDelivery::Captured);
    }
    #[test]
    fn up_saturation_uses_reserved_emergency_slot() {
        assert_eq!(decide_up(7, false, true), UpDelivery::EmergencySlot);
        assert_eq!(decide_up(7, true, false), UpDelivery::Posted);
        assert_eq!(decide_up(0, false, true), UpDelivery::NotOwned);
    }
    #[test]
    fn movement_saturation_drops_move_without_losing_up() {
        assert_eq!(decide_move(false), MoveDelivery::Dropped);
        assert_eq!(decide_up(3, true, true), UpDelivery::Posted);
    }
    #[test]
    fn latch_shutdown_is_idempotent_and_blocks_fallback_drain() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        assert!(publish_emergency_up(sample(11)));
        MouseHook::latch_shutdown();
        MouseHook::latch_shutdown();
        assert!(MouseHook::is_shut_down());
        assert!(MouseHook::take_pending_up().is_none());
        assert!(!UP_PENDING.load(Ordering::SeqCst));
        reset_state();
    }

    #[test]
    fn packed_coordinates_preserve_negative_physical_points() {
        let p = Point { x: -1800, y: 1200 };
        assert_eq!(unpack_point(pack_point(p)), p);
    }

    // The fallback slot and ACTIVE_* state are process-wide statics. Tests that touch them hold
    // this lock and reset the state first, so parallel test threads cannot interleave.
    static STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn reset_state() {
        UP_PENDING.store(false, Ordering::SeqCst);
        SHUTDOWN.store(false, Ordering::SeqCst);
        ACTIVE_TOKEN.store(0, Ordering::SeqCst);
        ACTIVE_BUTTON.store(0, Ordering::SeqCst);
        CANCELLED_THROUGH.store(0, Ordering::SeqCst);
        IN_HOOK.store(false, Ordering::SeqCst);
        ENABLED.store(true, Ordering::SeqCst);
    }

    fn sample(token: u64) -> HookEvent {
        HookEvent {
            token,
            button: HookButton::XButton1,
            point: Point { x: 5, y: 6 },
            at_ms: 42,
        }
    }

    #[test]
    fn fallback_slot_accepts_one_up_and_rejects_second() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        assert!(publish_emergency_up(sample(1)));
        assert!(
            !publish_emergency_up(sample(2)),
            "occupied slot must reject"
        );
        assert_eq!(MouseHook::take_pending_up().map(|e| e.token), Some(1));
    }

    #[test]
    fn fallback_drains_once_from_ui_timer() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        assert!(publish_emergency_up(sample(3)));
        let drained = MouseHook::take_pending_up().expect("timer must see the published Up");
        assert_eq!(drained, sample(3));
        assert_eq!(MouseHook::take_pending_up(), None, "drained slot is empty");
        // Slot is free again after draining.
        assert!(publish_emergency_up(sample(4)));
    }

    #[test]
    fn fallback_is_rejected_when_slot_occupied_and_trigger_down_passes_through() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        assert!(publish_emergency_up(sample(5)));
        // An occupied fallback forces new trigger Downs through, per decide_down.
        assert_eq!(
            decide_down(true, UP_PENDING.load(Ordering::SeqCst)),
            DownDelivery::PassThrough
        );
        reset_state();
    }

    #[test]
    fn stale_fallback_token_is_rejected_by_reducer() {
        use crate::gesture::{
            CancelReason, Effect, Event, Phase, Reducer, Thresholds, TriggerButton,
        };
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        let mut r = Reducer::new(
            TriggerButton::XButton1,
            Thresholds {
                hold_ms: 180,
                flick_px: 26,
            },
        );
        let p = Point { x: 0, y: 0 };
        r.reduce(Event::DownWithToken {
            token: 10,
            button: TriggerButton::XButton1,
            point: p,
            at_ms: 0,
        });
        // A fallback Up left over from token 9 must not finish token 10.
        let t = r.reduce(Event::UpWithToken {
            token: 9,
            button: TriggerButton::XButton1,
            point: p,
            at_ms: 1,
        });
        assert!(!t.consumed);
        assert_eq!(t.effect, Effect::None);
        assert_eq!(r.phase(), Phase::Pending);
        // Cancel for a stale token is also ignored.
        let c = r.reduce(Event::CancelToken {
            token: 9,
            reason: CancelReason::Disabled,
        });
        assert_eq!(c.effect, Effect::None);
        assert_eq!(r.phase(), Phase::Pending);
    }

    #[test]
    fn cancel_active_only_marks_current_token() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        ACTIVE_TOKEN.store(7, Ordering::SeqCst);
        MouseHook::cancel_active(3);
        assert_eq!(
            CANCELLED_THROUGH.load(Ordering::SeqCst),
            0,
            "stale token must not mark"
        );
        MouseHook::cancel_active(7);
        assert_eq!(CANCELLED_THROUGH.load(Ordering::SeqCst), 7);
        reset_state();
    }

    #[test]
    fn shutdown_with_occupied_fallback_reports_held_button() {
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        ACTIVE_TOKEN.store(8, Ordering::SeqCst);
        ACTIVE_BUTTON.store(button_code(HookButton::XButton2), Ordering::SeqCst);
        assert!(publish_emergency_up(sample(8)));
        let owner = MouseHook {
            hook: HHOOK::default(),
        };
        let released = owner.prepare_shutdown();
        std::mem::forget(owner); // HHOOK::default() is null; skip UnhookWindowsHookEx.
        assert_eq!(released, Some(HookButton::XButton2));
        assert_eq!(ACTIVE_TOKEN.load(Ordering::SeqCst), 0);
        // The occupied fallback must not be drained by a late timer tick after shutdown.
        assert!(MouseHook::take_pending_up().is_none());
        // A later publish may set the flag, but the timer must still not drain it after shutdown.
        publish_emergency_up(sample(9));
        assert!(MouseHook::take_pending_up().is_none());
        reset_state();
    }

    /// Install failure is reported to the caller and leaves no armed capture state. Uses the seam
    /// so the failure branch runs without relying on the OS rejecting a real hook.
    #[test]
    fn hook_install_failure_is_reported_and_clears_state() {
        use crate::gesture::TriggerButton;
        use windows::Win32::Foundation::{E_FAIL, HINSTANCE, HWND};
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        let result = unsafe {
            MouseHook::install_with(
                HWND(std::ptr::null_mut()),
                HINSTANCE(std::ptr::null_mut()),
                TriggerButton::XButton1,
                26,
                |_| Err(windows::core::Error::from(E_FAIL)),
            )
        };
        assert!(result.is_err(), "failed hook install must surface an error");
        assert!(
            !IN_HOOK.load(Ordering::SeqCst),
            "failed install must disarm capture"
        );
        assert_eq!(
            TARGET_HWND.load(Ordering::SeqCst),
            0,
            "failed install must clear target"
        );
        reset_state();
    }

    /// Real WH_MOUSE_LL install followed by drop leaves no armed capture state (Windows-only).
    #[test]
    fn hook_install_then_drop_clears_capture_state() {
        use crate::gesture::TriggerButton;
        use windows::Win32::Foundation::{HINSTANCE, HWND};
        let _g = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();
        let owner = unsafe {
            MouseHook::install(
                HWND(std::ptr::null_mut()),
                HINSTANCE(std::ptr::null_mut()),
                TriggerButton::XButton1,
                26,
            )
        }
        .expect("WH_MOUSE_LL install should succeed on this OS");
        assert!(
            IN_HOOK.load(Ordering::SeqCst),
            "installed hook must arm capture"
        );
        drop(owner);
        assert!(!IN_HOOK.load(Ordering::SeqCst), "drop must disarm capture");
        assert_eq!(
            TARGET_HWND.load(Ordering::SeqCst),
            0,
            "drop must clear target"
        );
        reset_state();
    }
}
