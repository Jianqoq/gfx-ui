use gfx_ui::motion::Ease;
use std::time::Duration;

use gfx_ui::{
    MotionPolicy,
    build::{BuildContext, Widget},
    ids::ElementId,
    motion::binding::{BindingId, property::Keyframe},
    scene::event_ctx::EventCtx,
    var::StateCell,
};

/// Shared driver for an optional 0..1 component visual transition.
///
/// `None`, `Instant`, and animated feedback retain distinct semantics without forcing every
/// component to duplicate animation construction and event-direction handling.
#[derive(Clone)]
pub(crate) enum VisualProgress {
    Omitted,
    Instant(StateCell<f32>),
    Animated {
        animation: BindingId,
        progress: StateCell<f32>,
    },
}

impl VisualProgress {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        target: &mut impl Widget,
        progress: &StateCell<f32>,
        transition: Option<MotionPolicy>,
    ) -> Self {
        let id = target.id();
        progress.set_if_changed(0.0);
        let visual = match transition.map(MotionPolicy::normalized) {
            None => Self::Omitted,
            Some(MotionPolicy::Instant) => Self::Instant(progress.clone()),
            Some(MotionPolicy::Animated(duration)) => Self::Animated {
                animation: progress_animation(ctx, id, progress, duration),
                progress: progress.clone(),
            },
        };
        if visual.is_present() {
            let reset = visual.clone();
            target.on_visible(ctx, move |event_ctx| {
                if !event_ctx.event.visible {
                    reset.reset(event_ctx);
                }
                Ok(())
            });
        }
        visual
    }

    pub(crate) fn is_present(&self) -> bool {
        !matches!(self, Self::Omitted)
    }

    pub(crate) fn apply<Event>(&self, ctx: &mut EventCtx<Event>, active: bool) {
        if active {
            self.forward(ctx);
        } else {
            self.backward(ctx);
        }
    }

    pub(crate) fn forward<Event>(&self, ctx: &mut EventCtx<Event>) {
        if self.set_instant(1.0) {
            return;
        }
        if let Self::Animated { animation, .. } = self {
            ctx.forward_animation(*animation);
        }
    }

    pub(crate) fn backward<Event>(&self, ctx: &mut EventCtx<Event>) {
        if self.set_instant(0.0) {
            return;
        }
        if let Self::Animated { animation, .. } = self {
            ctx.backward_animation(*animation);
        }
    }

    /// Retire feedback owned by a subtree that just became hidden.
    ///
    /// Hidden nodes are deliberately skipped by animation updates. Cancelling and restoring the
    /// resting endpoint here prevents a partially displayed transition from remaining logically
    /// running forever or reappearing stale when the subtree is shown again.
    fn reset<Event>(&self, ctx: &mut EventCtx<Event>) {
        match self {
            Self::Omitted => {}
            Self::Instant(progress) => progress.set_if_changed(0.0),
            Self::Animated {
                animation,
                progress,
            } => {
                ctx.cancel_animation(*animation);
                progress.set_if_changed(0.0);
            }
        }
    }

    pub(crate) fn set_instant(&self, target: f32) -> bool {
        let Self::Instant(progress) = self else {
            return false;
        };
        progress.set_if_changed(target);
        true
    }
}

fn progress_animation(
    ctx: &mut BuildContext,
    id: ElementId,
    progress: &StateCell<f32>,
    duration: Duration,
) -> BindingId {
    let progress = progress.clone();
    ctx.motion_manager
        .binding(id, duration)
        .easing(Ease::EaseOut)
        .property(
            [
                Keyframe {
                    time: 0.0,
                    value: 0.0.into(),
                },
                Keyframe {
                    time: 1.0,
                    value: 1.0.into(),
                },
            ],
            move |value| progress.set_if_changed(value),
        )
        .build()
}
