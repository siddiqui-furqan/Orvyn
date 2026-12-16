//! Pure adapter from reducer effects to one-shot runtime commands.
use crate::gesture::{Effect, Point, Transition, TriggerButton};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeCommand {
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

#[derive(Clone, Copy, Debug, Default)]
pub struct EffectRouter {
    high_water_token: u64,
    active_token: Option<u64>,
    shown: bool,
    terminal: bool,
}

impl EffectRouter {
    pub fn route(&mut self, transition: Transition) -> Option<RuntimeCommand> {
        let command = match transition.effect {
            Effect::None => return None,
            Effect::Show { token, origin } => RuntimeCommand::Show { token, origin },
            Effect::ReplayClick {
                token,
                button,
                point,
                at_ms,
            } => RuntimeCommand::ReplayClick {
                token,
                button,
                point,
                at_ms,
            },
            Effect::ReleaseWheel { token, point } => RuntimeCommand::ReleaseWheel { token, point },
            Effect::CancelWheel { token } => RuntimeCommand::CancelWheel { token },
        };
        let token = match command {
            RuntimeCommand::Show { token, .. }
            | RuntimeCommand::ReplayClick { token, .. }
            | RuntimeCommand::ReleaseWheel { token, .. }
            | RuntimeCommand::CancelWheel { token } => token,
        };
        if token < self.high_water_token || (token == self.high_water_token && self.terminal) {
            return None;
        }
        if token > self.high_water_token {
            self.high_water_token = token;
            self.active_token = Some(token);
            self.shown = false;
            self.terminal = false;
        }
        match command {
            RuntimeCommand::Show { .. } => {
                if self.active_token != Some(token) || self.shown || self.terminal {
                    return None;
                }
                self.shown = true;
            }
            RuntimeCommand::ReplayClick { .. }
            | RuntimeCommand::ReleaseWheel { .. }
            | RuntimeCommand::CancelWheel { .. } => {
                if self.active_token != Some(token) || self.terminal {
                    return None;
                }
                self.terminal = true;
            }
        }
        Some(command)
    }

    pub fn reset_after_finish(&mut self, token: u64) {
        if self.active_token == Some(token) && self.terminal {
            self.active_token = None;
            self.shown = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::Effect;
    fn t(effect: Effect) -> Transition {
        Transition {
            consumed: true,
            effect,
        }
    }
    fn p() -> Point {
        Point { x: 10, y: 20 }
    }

    #[test]
    fn show_routes_once_then_release_routes_once() {
        let mut r = EffectRouter::default();
        let show = t(Effect::Show {
            token: 1,
            origin: p(),
        });
        assert_eq!(
            r.route(show),
            Some(RuntimeCommand::Show {
                token: 1,
                origin: p()
            })
        );
        assert_eq!(r.route(show), None);
        let release = t(Effect::ReleaseWheel {
            token: 1,
            point: p(),
        });
        assert_eq!(
            r.route(release),
            Some(RuntimeCommand::ReleaseWheel {
                token: 1,
                point: p()
            })
        );
        assert_eq!(r.route(release), None);
    }

    #[test]
    fn replay_routes_once_per_gesture_and_next_token_still_routes() {
        let mut r = EffectRouter::default();
        let click = t(Effect::ReplayClick {
            token: 7,
            button: TriggerButton::Middle,
            point: p(),
            at_ms: 100,
        });
        assert_eq!(
            r.route(click),
            Some(RuntimeCommand::ReplayClick {
                token: 7,
                button: TriggerButton::Middle,
                point: p(),
                at_ms: 100
            })
        );
        assert_eq!(r.route(click), None);
        r.reset_after_finish(7);
        let next = t(Effect::ReplayClick {
            token: 8,
            button: TriggerButton::Middle,
            point: p(),
            at_ms: 150,
        });
        assert!(matches!(
            r.route(next),
            Some(RuntimeCommand::ReplayClick { token: 8, .. })
        ));
    }

    #[test]
    fn cancellation_prevents_later_release_action() {
        let mut r = EffectRouter::default();
        let show = t(Effect::Show {
            token: 2,
            origin: p(),
        });
        assert!(r.route(show).is_some());
        let cancel = t(Effect::CancelWheel { token: 2 });
        assert!(r.route(cancel).is_some());
        assert_eq!(
            r.route(t(Effect::ReleaseWheel {
                token: 2,
                point: p()
            })),
            None
        );
    }

    #[test]
    fn double_click_pair_routes_both_replays_in_order() {
        let mut r = EffectRouter::default();
        let first = r.route(t(Effect::ReplayClick {
            token: 20,
            button: TriggerButton::XButton1,
            point: p(),
            at_ms: 100,
        }));
        r.reset_after_finish(20);
        let second = r.route(t(Effect::ReplayClick {
            token: 21,
            button: TriggerButton::XButton1,
            point: p(),
            at_ms: 180,
        }));
        assert!(matches!(
            first,
            Some(RuntimeCommand::ReplayClick {
                token: 20,
                at_ms: 100,
                ..
            })
        ));
        assert!(matches!(
            second,
            Some(RuntimeCommand::ReplayClick {
                token: 21,
                at_ms: 180,
                ..
            })
        ));
    }

    #[test]
    fn stale_effects_cannot_replay_after_newer_gesture() {
        let mut r = EffectRouter::default();
        assert!(r
            .route(t(Effect::ReplayClick {
                token: 9,
                button: TriggerButton::XButton1,
                point: p(),
                at_ms: 9
            }))
            .is_some());
        r.reset_after_finish(9);
        assert!(r
            .route(t(Effect::ReplayClick {
                token: 10,
                button: TriggerButton::XButton1,
                point: p(),
                at_ms: 10
            }))
            .is_some());
        assert_eq!(
            r.route(t(Effect::ReplayClick {
                token: 9,
                button: TriggerButton::XButton1,
                point: p(),
                at_ms: 9
            })),
            None
        );
    }
}
