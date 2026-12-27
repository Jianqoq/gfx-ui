use gfx_ui::motion::Ease;
use std::time::Duration;

use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, Widget},
    motion::binding::{NumberMotion, property::Keyframe},
    var::StateCell,
};

fn progress_keyframes(start: f32, end: f32) -> [Keyframe; 2] {
    [
        Keyframe {
            time: 0.0,
            value: start.into(),
        },
        Keyframe {
            time: 1.0,
            value: end.into(),
        },
    ]
}

/// Reusable callback-safe progress transition for components that must also reset during pooled
/// rebinding or external state writes where no `EventCtx` is available.
#[derive(Clone)]
pub(crate) enum FeedbackProgress {
    Omitted,
    Instant(StateCell<f32>),
    Animated {
        progress: StateCell<f32>,
        trigger: NumberMotion,
        duration: Duration,
    },
}

impl FeedbackProgress {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        target: &mut impl Widget,
        progress: StateCell<f32>,
        transition: Option<MotionPolicy>,
    ) -> Self {
        match transition.map(MotionPolicy::normalized) {
            None => Self::Omitted,
            Some(MotionPolicy::Instant) => Self::Instant(progress),
            Some(MotionPolicy::Animated(duration)) => {
                let output = progress.clone();
                let (_, trigger) = ctx
                    .motion_manager
                    .binding(target.id(), duration)
                    .property(progress_keyframes(0.0, 1.0), move |value| {
                        output.set_if_changed(value)
                    })
                    .build_with_trigger();
                Self::Animated {
                    progress,
                    trigger,
                    duration,
                }
            }
        }
    }

    pub(crate) fn is_present(&self) -> bool {
        !matches!(self, Self::Omitted)
    }

    pub(crate) fn apply(&self, active: bool) {
        let target = if active { 1.0 } else { 0.0 };
        match self {
            Self::Omitted => {}
            Self::Instant(progress) => {
                progress.set_if_changed(target);
            }
            Self::Animated {
                progress,
                trigger,
                duration,
            } => {
                let current = progress.get_val();
                if current == target {
                    trigger.cancel();
                    return;
                }
                // Finite internal unit endpoints define a valid track. A removed owner makes
                // its trigger inert; it must not publish a synchronous fallback sample.
                trigger.animate(
                    Ease::EaseOut,
                    *duration,
                    Duration::ZERO,
                    progress_keyframes(current, target),
                );
            }
        }
    }

    pub(crate) fn settle(&self, active: bool) {
        let value = if active { 1.0 } else { 0.0 };
        match self {
            Self::Omitted => {}
            Self::Instant(progress) => progress.set_if_changed(value),
            Self::Animated {
                progress, trigger, ..
            } => {
                trigger.cancel();
                progress.set_if_changed(value);
            }
        }
    }
}

#[cfg(test)]
mod tests;
