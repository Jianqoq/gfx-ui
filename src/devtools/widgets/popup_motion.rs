//! Popup paint motion is independent of intrinsic layout and logical expanded state.
use crate::devtools::widgets::popover::PopoverPlacement;
use gfx_ui::motion::Ease;
use gfx_ui::{
    MotionPolicy,
    build::InteractionHandle,
    build::{BuildContext, Widget},
    motion::binding::{NumberMotion, property::Keyframe},
    rendering::backend::kurbo::Affine,
    var::{StateCell, WatchHandle, batch},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

pub(crate) const DEFAULT_TRANSITION: MotionPolicy =
    MotionPolicy::Animated(Duration::from_millis(200));

pub(crate) struct PopupMotion {
    control: Control,
    watch: Rc<RefCell<Option<WatchHandle>>>,
}

#[derive(Clone)]
struct Control {
    open: StateCell<bool>,
    presented: StateCell<bool>,
    progress: StateCell<f32>,
    trigger: Option<NumberMotion>,
    duration: Duration,
    interaction: InteractionHandle,
    semantics: gfx_ui::semantics::SemanticsHandle,
}

impl PopupMotion {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        owner: &mut impl Widget,
        open: StateCell<bool>,
        presented: StateCell<bool>,
        progress: StateCell<f32>,
        transition: MotionPolicy,
    ) -> gfx_ui::errors::Result<Self> {
        let interaction = owner.interaction_handle();
        let semantics = owner.semantics_handle();
        let owner = owner.id();
        let duration = transition.duration();
        let trigger = duration.map(|duration| {
            let (open, presented, progress) = (open.clone(), presented.clone(), progress.clone());
            ctx.motion_manager
                .binding(owner, duration)
                .property(frames(0.0, 0.0), move |value| {
                    batch(|| {
                        progress.set_if_changed(value);
                        if value == 0.0 && !open.get_val() {
                            presented.set_if_changed(false);
                        }
                    });
                })
                .build_with_trigger()
                .1
        });
        let control = Control {
            open: open.clone(),
            presented,
            progress,
            trigger,
            duration: duration.unwrap_or(Duration::ZERO),
            interaction,
            semantics,
        };
        let watch = Rc::new(RefCell::new(Some(open.watch({
            let control = control.clone();
            move |open| control.retarget(open)
        }))));
        ctx.on_unmount(owner, {
            let watch = watch.clone();
            let control = control.clone();
            move |_| {
                watch.borrow_mut().take();
                control.cancel();
                control.presented.set_if_changed(false);
                Ok(())
            }
        })?;
        control.retarget(open.get_val());
        Ok(Self { control, watch })
    }

    pub(crate) fn resume(&self) {
        self.control.retarget(self.control.open.get_val());
    }

    pub(crate) fn suspend(&self) {
        self.control.cancel();
        batch(|| {
            self.control.progress.set_if_changed(0.0);
            // Parent hiding cancels the exit track, so retire a logically closed popup here.
            // A logically open popup keeps presence and can resume when its parent returns.
            if !self.control.open.get_val() {
                self.control.presented.set_if_changed(false);
            }
        });
    }
}

impl Drop for PopupMotion {
    fn drop(&mut self) {
        self.watch.borrow_mut().take();
        self.control.cancel();
    }
}

impl Control {
    fn cancel(&self) {
        if let Some(trigger) = &self.trigger {
            trigger.cancel();
        }
    }

    fn retarget(&self, open: bool) {
        self.interaction.set_enabled(open);
        self.semantics.set_excluded(!open);
        let target = if open { 1.0 } else { 0.0 };
        let from = self.progress.get_val();
        let Some(trigger) = &self.trigger else {
            batch(|| {
                self.progress.set_if_changed(target);
                self.presented.set_if_changed(open);
            });
            return;
        };
        if from == target {
            trigger.cancel();
            self.presented.set_if_changed(open);
            return;
        }
        if open {
            self.presented.set_if_changed(true);
        }
        trigger.animate(
            if open { Ease::EaseOut } else { Ease::EaseIn },
            self.duration,
            Duration::ZERO,
            frames(from, target),
        );
    }
}

fn frames(from: f32, to: f32) -> [Keyframe; 2] {
    [
        Keyframe {
            time: 0.0,
            value: from.into(),
        },
        Keyframe {
            time: 1.0,
            value: to.into(),
        },
    ]
}

pub(crate) fn transform(
    placement: PopoverPlacement,
    (width, height): (f32, f32),
    p: f32,
) -> Affine {
    use PopoverPlacement::*;
    let scale = 0.8 + 0.2 * f64::from(p);
    let (width, height) = (f64::from(width), f64::from(height));
    match placement {
        BottomStart | Bottom | BottomEnd => Affine::scale_non_uniform(1.0, scale),
        TopStart | Top | TopEnd => {
            Affine::translate((0.0, height * (1.0 - scale))) * Affine::scale_non_uniform(1.0, scale)
        }
        RightStart | Right | RightEnd => Affine::scale_non_uniform(scale, 1.0),
        LeftStart | Left | LeftEnd => {
            Affine::translate((width * (1.0 - scale), 0.0)) * Affine::scale_non_uniform(scale, 1.0)
        }
    }
}

#[cfg(test)]
mod tests;
