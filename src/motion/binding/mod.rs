//! Native typed property bindings. Playback and interpolation execute in gfx_motion.
//!
//! The retired module is intentionally unavailable:
//! ```compile_fail
//! use gfx_ui::animation::Animation;
//! ```
//! ```compile_fail
//! use gfx_ui::motion::binding::easing;
//! ```
//! Native policy and reusable commands are part of Motion:
//! ```
//! use gfx_ui::motion::{MotionPolicy, binding::{BindingRepeat, NumberMotion}};
//! assert_eq!(MotionPolicy::Animated(std::time::Duration::ZERO).normalized(), MotionPolicy::Instant);
//! let _repeat = BindingRepeat::Reverse;
//! ```
pub(crate) mod manager;
pub mod property;
pub(crate) mod track;
mod transition;
mod trigger;
use crate::motion::Ease;
pub use manager::{BindingEdit, MotionManager};
pub use track::{Binding, BindingId, BindingRepeat, BindingState};
pub use transition::MotionPolicy;
pub use trigger::{BrushMotion, NumberMotion, NumberMotionUpdate};

/// Number/Brush tracks in one binding share timing and commit their outputs atomically.
pub struct BindingTrack<I> {
    pub easing: Ease,
    pub duration: std::time::Duration,
    pub keyframes: I,
}
impl<I> BindingTrack<I> {
    pub fn new(easing: Ease, duration: std::time::Duration, keyframes: I) -> Self {
        Self {
            easing,
            duration,
            keyframes,
        }
    }
}
