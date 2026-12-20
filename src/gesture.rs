use crate::config::Trigger;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerButton {
    XButton1,
    XButton2,
    Middle,
    ShiftRight,
}
impl From<Trigger> for TriggerButton {
    fn from(value: Trigger) -> Self {
        match value {
            Trigger::XButton1 => Self::XButton1,
            Trigger::XButton2 => Self::XButton2,
            Trigger::Middle => Self::Middle,
            Trigger::ShiftRight => Self::ShiftRight,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub hold_ms: u64,
    pub flick_px: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelReason {
    Disabled,
    TriggerChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Pending,
    Visible,
    Closing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub token: u64,
    pub button: TriggerButton,
    pub origin: Point,
    pub started_ms: u64,
    pub phase: Phase,
}

/// Every event carries the token minted by the native hook. The reducer never invents tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    DownWithToken {
        token: u64,
        button: TriggerButton,
        point: Point,
        at_ms: u64,
    },
    MoveWithToken {
        token: u64,
        point: Point,
        at_ms: u64,
    },
    UpWithToken {
        token: u64,
        button: TriggerButton,
        point: Point,
        at_ms: u64,
    },
    Tick {
        at_ms: u64,
    },
    CancelToken {
        token: u64,
        reason: CancelReason,
    },
    Finish {
        token: u64,
    },
    SetTrigger(TriggerButton),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Show {
        token: u64,
        origin: Point,
    },
    ReplayClick {
        token: u64,
        button: TriggerButton,
        point: Point,
        at_ms: u64,
    },
    ReleaseWheel {
        token: u64,
        point: Point,
    },
    CancelWheel {
        token: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub consumed: bool,
    pub effect: Effect,
}
impl Transition {
    const fn none(consumed: bool) -> Self {
        Self {
            consumed,
            effect: Effect::None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Reducer {
    trigger: TriggerButton,
    thresholds: Thresholds,
    gesture: Option<Gesture>,
    last_replay: Option<(TriggerButton, u64, Point)>,
    double_click_ms: u64,
    double_click_radius: u32,
}

impl Reducer {
    pub fn new(trigger: TriggerButton, thresholds: Thresholds) -> Self {
        Self {
            trigger,
            thresholds,
            gesture: None,
            last_replay: None,
            double_click_ms: 500,
            double_click_radius: 4,
        }
    }
    pub fn phase(&self) -> Phase {
        self.gesture.map_or(Phase::Idle, |g| g.phase)
    }
    pub fn active_gesture(&self) -> Option<Gesture> {
        self.gesture
    }
    pub fn set_thresholds(&mut self, thresholds: Thresholds) {
        self.thresholds = thresholds;
    }

    pub fn reduce(&mut self, event: Event) -> Transition {
        match event {
            Event::DownWithToken {
                token,
                button,
                point,
                at_ms,
            } => self.down(button, point, at_ms, token),
            Event::MoveWithToken {
                token,
                point,
                at_ms,
            } => self.move_to(point, at_ms, token),
            Event::UpWithToken {
                token,
                button,
                point,
                at_ms,
            } => self.up(button, point, at_ms, token),
            Event::Tick { at_ms } => self.tick(at_ms),
            Event::CancelToken { token, reason } => {
                if self.gesture.is_some_and(|g| g.token == token) {
                    self.cancel(reason)
                } else {
                    Transition::none(true)
                }
            }
            Event::Finish { token } => {
                if self
                    .gesture
                    .is_some_and(|g| g.token == token && g.phase == Phase::Closing)
                {
                    self.gesture = None;
                }
                Transition::none(true)
            }
            Event::SetTrigger(button) => {
                if self.trigger != button {
                    self.trigger = button;
                    self.cancel(CancelReason::TriggerChanged)
                } else {
                    Transition::none(true)
                }
            }
        }
    }

    fn down(&mut self, button: TriggerButton, point: Point, at_ms: u64, token: u64) -> Transition {
        // The hook already swallowed this Down, so ownership is honored even if settings changed
        // before the UI dequeued the message.
        if self.gesture.is_some() {
            return Transition::none(true);
        }
        self.gesture = Some(Gesture {
            token,
            button,
            origin: point,
            started_ms: at_ms,
            phase: Phase::Pending,
        });
        Transition::none(true)
    }

    fn move_to(&mut self, point: Point, at_ms: u64, token: u64) -> Transition {
        let Some(mut gesture) = self.gesture else {
            return Transition::none(false);
        };
        if token != gesture.token || gesture.phase != Phase::Pending {
            return Transition::none(true);
        }
        if distance_sq(gesture.origin, point) >= (self.thresholds.flick_px as u64).pow(2) {
            gesture.phase = Phase::Visible;
            self.gesture = Some(gesture);
            Transition {
                consumed: true,
                effect: Effect::Show {
                    token: gesture.token,
                    origin: gesture.origin,
                },
            }
        } else {
            self.gesture = Some(gesture);
            let _ = at_ms;
            Transition::none(true)
        }
    }

    fn tick(&mut self, at_ms: u64) -> Transition {
        let Some(mut gesture) = self.gesture else {
            return Transition::none(false);
        };
        if gesture.phase == Phase::Pending
            && at_ms.saturating_sub(gesture.started_ms) >= self.thresholds.hold_ms
        {
            gesture.phase = Phase::Visible;
            self.gesture = Some(gesture);
            Transition {
                consumed: true,
                effect: Effect::Show {
                    token: gesture.token,
                    origin: gesture.origin,
                },
            }
        } else {
            Transition::none(self.gesture.is_some())
        }
    }

    fn up(&mut self, button: TriggerButton, point: Point, at_ms: u64, token: u64) -> Transition {
        let Some(mut gesture) = self.gesture else {
            return Transition::none(false);
        };
        if button != gesture.button || token != gesture.token || gesture.phase == Phase::Closing {
            return Transition::none(false);
        }
        match gesture.phase {
            Phase::Pending => {
                // A tap ends here. The click is replayed; the gesture is cleared at once.
                self.gesture = None;
                self.last_replay = Some((gesture.button, at_ms, point));
                Transition {
                    consumed: true,
                    effect: Effect::ReplayClick {
                        token: gesture.token,
                        button: gesture.button,
                        point,
                        at_ms,
                    },
                }
            }
            Phase::Visible => {
                gesture.phase = Phase::Closing;
                self.gesture = Some(gesture);
                Transition {
                    consumed: true,
                    effect: Effect::ReleaseWheel {
                        token: gesture.token,
                        point,
                    },
                }
            }
            Phase::Idle | Phase::Closing => Transition::none(false),
        }
    }

    fn cancel(&mut self, _reason: CancelReason) -> Transition {
        let Some(gesture) = self.gesture.take() else {
            return Transition::none(true);
        };
        self.last_replay = None;
        let effect = match gesture.phase {
            Phase::Visible | Phase::Closing => Effect::CancelWheel {
                token: gesture.token,
            },
            Phase::Pending | Phase::Idle => Effect::None,
        };
        Transition {
            consumed: true,
            effect,
        }
    }

    /// Double-click relation for a replayed click. Replay stays a pair of tagged events per
    /// physical click; Windows applies double-click timing at the target window. Reserved for the
    /// upcoming routing work, so no production caller exists yet.
    #[allow(dead_code)]
    pub fn is_double_click(&self, button: TriggerButton, at_ms: u64, point: Point) -> bool {
        self.last_replay
            .is_some_and(|(last_button, last_at, last_point)| {
                button == last_button
                    && at_ms.saturating_sub(last_at) <= self.double_click_ms
                    && distance_sq(last_point, point) <= (self.double_click_radius as u64).pow(2)
            })
    }
}

fn distance_sq(a: Point, b: Point) -> u64 {
    let dx = i64::from(a.x) - i64::from(b.x);
    let dy = i64::from(a.y) - i64::from(b.y);
    (dx * dx + dy * dy) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }
    fn reducer() -> Reducer {
        Reducer::new(
            TriggerButton::XButton1,
            Thresholds {
                hold_ms: 180,
                flick_px: 26,
            },
        )
    }
    fn down(r: &mut Reducer, token: u64, b: TriggerButton, at: u64) {
        r.reduce(Event::DownWithToken {
            token,
            button: b,
            point: p(100, 100),
            at_ms: at,
        });
    }
    fn up(r: &mut Reducer, token: u64, b: TriggerButton, point: Point, at: u64) -> Transition {
        r.reduce(Event::UpWithToken {
            token,
            button: b,
            point,
            at_ms: at,
        })
    }
    fn mv(r: &mut Reducer, token: u64, point: Point, at: u64) -> Transition {
        r.reduce(Event::MoveWithToken {
            token,
            point,
            at_ms: at,
        })
    }

    #[test]
    fn tap_replays_once_and_never_shows() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        let t = up(&mut r, 1, TriggerButton::XButton1, p(100, 100), 80);
        assert!(matches!(t.effect, Effect::ReplayClick { token: 1, .. }));
        assert_eq!(r.phase(), Phase::Idle);
        assert_eq!(
            up(&mut r, 1, TriggerButton::XButton1, p(100, 100), 81).effect,
            Effect::None
        );
    }

    #[test]
    fn double_tap_replays_both_clicks_in_order() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        let a = up(&mut r, 1, TriggerButton::XButton1, p(100, 100), 50);
        assert_eq!(
            a.effect,
            Effect::ReplayClick {
                token: 1,
                button: TriggerButton::XButton1,
                point: p(100, 100),
                at_ms: 50,
            }
        );
        down(&mut r, 2, TriggerButton::XButton1, 200);
        let b = up(&mut r, 2, TriggerButton::XButton1, p(101, 100), 250);
        assert_eq!(
            b.effect,
            Effect::ReplayClick {
                token: 2,
                button: TriggerButton::XButton1,
                point: p(101, 100),
                at_ms: 250,
            }
        );
    }

    #[test]
    fn hold_threshold_boundary_is_exact() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 100);
        assert_eq!(r.reduce(Event::Tick { at_ms: 279 }).effect, Effect::None);
        assert!(matches!(
            r.reduce(Event::Tick { at_ms: 280 }).effect,
            Effect::Show { token: 1, .. }
        ));
    }

    #[test]
    fn flick_threshold_boundary_is_exact() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        assert_eq!(mv(&mut r, 1, p(125, 100), 1).effect, Effect::None);
        assert!(matches!(
            mv(&mut r, 1, p(126, 100), 2).effect,
            Effect::Show { .. }
        ));
    }

    #[test]
    fn jitter_below_threshold_keeps_gesture_pending() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        for i in 0..20 {
            assert_eq!(mv(&mut r, 1, p(100 + i, 99), i as u64).effect, Effect::None);
        }
        assert_eq!(r.phase(), Phase::Pending);
    }

    #[test]
    fn duplicate_down_and_stray_up_do_not_duplicate_effects() {
        let mut r = reducer();
        assert!(!up(&mut r, 1, TriggerButton::XButton1, p(0, 0), 0).consumed);
        down(&mut r, 1, TriggerButton::XButton1, 1);
        down(&mut r, 2, TriggerButton::XButton1, 2);
        assert!(matches!(
            up(&mut r, 1, TriggerButton::XButton1, p(2, 2), 3).effect,
            Effect::ReplayClick { token: 1, .. }
        ));
    }

    #[test]
    fn wrong_button_release_does_not_finish_gesture() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        assert_eq!(
            up(&mut r, 1, TriggerButton::Middle, p(0, 0), 10).effect,
            Effect::None
        );
        assert_eq!(r.phase(), Phase::Pending);
    }

    #[test]
    fn trigger_change_cancels_without_replay_or_action() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        assert_eq!(
            r.reduce(Event::SetTrigger(TriggerButton::Middle)).effect,
            Effect::None
        );
        assert_eq!(r.phase(), Phase::Idle);
    }

    #[test]
    fn cancel_token_while_visible_hides_and_disable_never_replays() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        mv(&mut r, 1, p(130, 100), 1);
        assert_eq!(
            r.reduce(Event::CancelToken {
                token: 1,
                reason: CancelReason::Disabled,
            })
            .effect,
            Effect::CancelWheel { token: 1 }
        );
        down(&mut r, 2, TriggerButton::XButton1, 10);
        assert_eq!(
            r.reduce(Event::CancelToken {
                token: 2,
                reason: CancelReason::Disabled,
            })
            .effect,
            Effect::None
        );
        assert_eq!(r.phase(), Phase::Idle);
        assert_eq!(
            up(&mut r, 2, TriggerButton::XButton1, p(0, 0), 20).effect,
            Effect::None
        );
    }

    #[test]
    fn stale_tokens_and_closing_releases_are_ignored() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        mv(&mut r, 1, p(130, 100), 1);
        assert_eq!(r.active_gesture().map(|g| g.token), Some(1));
        assert!(matches!(
            up(&mut r, 1, TriggerButton::XButton1, p(130, 100), 2).effect,
            Effect::ReleaseWheel { token: 1, .. }
        ));
        assert_eq!(
            up(&mut r, 1, TriggerButton::XButton1, p(130, 100), 3).effect,
            Effect::None
        );
    }

    #[test]
    fn stale_cancel_token_is_ignored() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        assert_eq!(
            r.reduce(Event::CancelToken {
                token: 9,
                reason: CancelReason::Disabled,
            })
            .effect,
            Effect::None
        );
        assert_eq!(r.phase(), Phase::Pending);
    }

    #[test]
    fn cancel_token_during_visible_gesture_releases_nothing_later() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        mv(&mut r, 1, p(130, 100), 1);
        assert_eq!(
            r.reduce(Event::CancelToken {
                token: 1,
                reason: CancelReason::TriggerChanged,
            })
            .effect,
            Effect::CancelWheel { token: 1 }
        );
        // After cancellation the same token can no longer release or replay.
        assert_eq!(
            up(&mut r, 1, TriggerButton::XButton1, p(130, 100), 2).effect,
            Effect::None
        );
    }

    #[test]
    fn cancel_during_pending_gesture_emits_no_wheel_effect() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        assert_eq!(
            r.reduce(Event::CancelToken {
                token: 1,
                reason: CancelReason::Disabled,
            })
            .effect,
            Effect::None
        );
        assert_eq!(r.phase(), Phase::Idle);
    }

    #[test]
    fn action_release_is_emitted_exactly_once() {
        let mut r = reducer();
        down(&mut r, 1, TriggerButton::XButton1, 0);
        mv(&mut r, 1, p(130, 100), 1);
        assert!(matches!(
            up(&mut r, 1, TriggerButton::XButton1, p(130, 100), 2).effect,
            Effect::ReleaseWheel { .. }
        ));
        assert_eq!(
            up(&mut r, 1, TriggerButton::XButton1, p(130, 100), 3).effect,
            Effect::None
        );
    }
}
