use crate::motion::Ease;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use smallvec::SmallVec;

use super::property::{
    BrushKeyframe, Keyframe, NumberVelocity, valid_brush_keyframes, valid_property_keyframes,
};

pub(crate) enum BindingCommand {
    AnimateProperty {
        easing: Ease,
        duration: Duration,
        delay: Duration,
        keyframes: SmallVec<[Keyframe; 4]>,
    },
    AnimateBrush {
        easing: Ease,
        duration: Duration,
        delay: Duration,
        keyframes: SmallVec<[BrushKeyframe; 4]>,
    },
    RetargetNumber(Rc<dyn Fn() -> NumberMotionUpdate>),
    Cancel,
}

/// Result of resolving a numeric binding's latest target at the Motion update boundary.
#[derive(Clone, Copy, Debug)]
pub enum NumberMotionUpdate {
    /// Leave the installed track and its playhead intact.
    Keep,
    /// Stop the currently installed track.
    Cancel,
    /// Start the installed keyframes with new timing.
    Restart {
        easing: Ease,
        duration: Duration,
        delay: Duration,
    },
}

pub(crate) struct BindingCommandState {
    pub(crate) alive: Cell<bool>,
    pub(crate) command: RefCell<Option<BindingCommand>>,
    pub(crate) pending: Rc<Cell<usize>>,
}

impl BindingCommandState {
    pub(crate) fn new(pending: Rc<Cell<usize>>) -> Self {
        Self {
            alive: Cell::new(true),
            command: RefCell::new(None),
            pending,
        }
    }

    fn replace_command(&self, command: BindingCommand) {
        let retired = self.command.borrow_mut().replace(command);
        if retired.is_none() {
            self.pending.set(self.pending.get() + 1);
        }
    }
}

/// Starts or cancels one prebuilt property animation from callbacks that do not receive an
/// [`EventCtx`](crate::scene::event_ctx::EventCtx).
///
/// The animation manager consumes commands at the next update or global pause/resume. Repeated
/// commands coalesce to the latest command without allocating another runtime animation.
#[derive(Clone)]
pub struct NumberMotion {
    pub(crate) state: Rc<BindingCommandState>,
    pub(crate) velocity_frame: Option<Rc<Cell<Option<NumberVelocity>>>>,
}

impl NumberMotion {
    /// Whether the owning animation is still registered with its manager.
    pub fn is_alive(&self) -> bool {
        self.state.alive.get()
    }

    /// Motion rate in units per second for the last committed numeric sample.
    ///
    /// Enable it with the velocity trigger builder. Running linear and cubic
    /// tracks report a slope. A queued command does not replace the sample.
    pub fn velocity(&self) -> Option<f64> {
        if !self.is_alive() {
            return None;
        }
        self.velocity_frame.as_ref()?.get()?.units_per_second()
    }

    /// Retargets the animation and starts it on the next animation update.
    ///
    /// Returns `false` after removal or when duration/keyframes do not define a finite, strictly
    /// ordered `0..=1` property track.
    pub fn animate(
        &self,
        easing: Ease,
        duration: Duration,
        delay: Duration,
        keyframes: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        if !self.state.alive.get() || duration.is_zero() {
            return false;
        }
        let keyframes: SmallVec<[Keyframe; 4]> = keyframes.into_iter().collect();
        if !valid_property_keyframes(&keyframes) {
            return false;
        }
        self.state.replace_command(BindingCommand::AnimateProperty {
            easing,
            duration,
            delay,
            keyframes,
        });
        true
    }

    /// Resolve a retarget only when the manager consumes the latest command. Callers can
    /// read the committed visual state and their latest inputs from a reusable callback.
    /// Restart reuses the installed keyframes. A zero-duration restart leaves the track intact.
    pub fn retarget_with(&self, resolve: Rc<dyn Fn() -> NumberMotionUpdate>) -> bool {
        if !self.state.alive.get() {
            return false;
        }
        self.state
            .replace_command(BindingCommand::RetargetNumber(resolve));
        true
    }

    /// Cancels an active or queued transition on the next animation update.
    pub fn cancel(&self) -> bool {
        if !self.state.alive.get() {
            return false;
        }
        self.state.replace_command(BindingCommand::Cancel);
        true
    }
}

/// Starts or cancels one prebuilt brush animation from callbacks that do not receive an
/// [`EventCtx`](crate::scene::event_ctx::EventCtx).
#[derive(Clone)]
pub struct BrushMotion {
    pub(crate) state: Rc<BindingCommandState>,
}

impl BrushMotion {
    /// Whether the owning animation is still registered with its manager.
    pub fn is_alive(&self) -> bool {
        self.state.alive.get()
    }

    /// Retargets the animation and starts it on the next animation update.
    ///
    /// Returns `false` after removal or when duration/keyframes do not define a complete finite,
    /// strictly ordered `0..=1` brush track with compatible keyframe topologies.
    pub fn animate(
        &self,
        easing: Ease,
        duration: Duration,
        delay: Duration,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        if !self.state.alive.get() || duration.is_zero() {
            return false;
        }
        let keyframes: SmallVec<[BrushKeyframe; 4]> = keyframes.into_iter().collect();
        if !valid_brush_keyframes(&keyframes) {
            return false;
        }
        self.state.replace_command(BindingCommand::AnimateBrush {
            easing,
            duration,
            delay,
            keyframes,
        });
        true
    }

    /// Cancels an active or queued transition on the next animation update.
    pub fn cancel(&self) -> bool {
        if !self.state.alive.get() {
            return false;
        }
        self.state.replace_command(BindingCommand::Cancel);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Brush, Color};

    #[test]
    fn triggered_tracks_require_finite_complete_keyframes() {
        let valid = [
            Keyframe {
                time: 0.0,
                value: 0.0.into(),
            },
            Keyframe {
                time: 0.5,
                value: 2.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 1.0.into(),
            },
        ];
        assert!(valid_property_keyframes(&valid));

        let missing_end = &valid[..2];
        assert!(!valid_property_keyframes(missing_end));
        let non_finite = [
            valid[0].clone(),
            Keyframe {
                time: 1.0,
                value: f32::NAN.into(),
            },
        ];
        assert!(!valid_property_keyframes(&non_finite));
        assert!(!valid_property_keyframes(&[
            valid[0].clone(),
            Keyframe {
                time: 0.5,
                value: 1.0.into(),
            },
            Keyframe {
                time: 0.5,
                value: 2.0.into(),
            },
            valid[2].clone(),
        ]));
    }

    #[test]
    fn brush_tracks_require_finite_complete_compatible_keyframes() {
        let frame = |time| BrushKeyframe {
            time,
            brush: Brush::Solid(Color::BLACK).into(),
        };
        assert!(valid_brush_keyframes(&[frame(0.0), frame(0.5), frame(1.0)]));
        assert!(!valid_brush_keyframes(&[frame(0.0), frame(0.5)]));
        assert!(!valid_brush_keyframes(&[
            frame(0.0),
            frame(f64::NAN),
            frame(1.0)
        ]));
        assert!(!valid_brush_keyframes(&[
            frame(0.0),
            frame(0.5),
            frame(0.5),
            frame(1.0),
        ]));
        assert!(!valid_brush_keyframes(&[
            frame(0.0),
            BrushKeyframe {
                time: 1.0,
                brush: Brush::FourCorner {
                    top_left: Color::WHITE,
                    top_right: Color::WHITE,
                    bottom_right: Color::WHITE,
                    bottom_left: Color::WHITE,
                }
                .into(),
            },
        ]));
    }

    // Regression: rejected trigger requests used to collect their entire iterator before checking
    // liveness or duration, doing unnecessary caller-visible work on a guaranteed no-op path.
    #[test]
    fn rejected_triggers_do_not_consume_keyframes() {
        let pending = Rc::new(Cell::new(0));
        let state = Rc::new(BindingCommandState::new(pending));
        state.alive.set(false);
        let property = NumberMotion {
            state: Rc::clone(&state),
            velocity_frame: None,
        };
        assert!(!property.animate(
            Ease::Linear,
            Duration::from_millis(1),
            Duration::ZERO,
            std::iter::once_with(|| panic!("dead trigger consumed its keyframes")),
        ));

        state.alive.set(true);
        let brush = BrushMotion { state };
        assert!(!brush.animate(
            Ease::Linear,
            Duration::ZERO,
            Duration::ZERO,
            std::iter::once_with(|| panic!("zero-duration trigger consumed its keyframes")),
        ));
    }
}
