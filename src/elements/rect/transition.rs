//! Automatic transitions sample live authored declarations without rebinding their properties.
mod fields;
mod frame;
mod surface;
use frame::Frame;
mod value;
use self::{
    fields::{Field, Paint},
    value::Value,
};
use super::{Rect, RectProps};
use crate::{
    build::{BuildContext, Widget},
    layout::{LayoutTreeScope, StyleExt, layout_style::Style},
    motion::{
        MotionPolicy, StyleTransition,
        binding::{BindingId, NumberMotion, property::Keyframe},
    },
    utils::flags::common::CommonFlag,
    var::Subscription,
};
pub(crate) use fields::Paint as TransitionPaint;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    time::Duration,
};
struct Track {
    id: BindingId,
    trigger: NumberMotion,
    frame: Rc<RefCell<Frame>>,
}
struct Lease {
    live: Rc<Cell<bool>>,
    policy: Rc<RefCell<Option<Subscription>>>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.live.set(false);
        self.policy.borrow_mut().take();
    }
}
pub(crate) struct Runtime {
    scope: LayoutTreeScope,
    live: Rc<Cell<bool>>,
    config: StyleTransition,
    policy: Rc<RefCell<Option<Subscription>>>,
    enabled: bool,
    initialized: bool,
    targets: [Option<Value>; 37],
    tracks: BTreeMap<Field, Track>,
}
impl Runtime {
    pub fn new(
        rect: &Rect,
        ctx: &mut BuildContext,
        config: StyleTransition,
    ) -> anyhow::Result<Self> {
        let live = Rc::new(Cell::new(true));
        let policy = Rc::new(RefCell::new(Some(config.policy.subscribe(
            rect.id(),
            rect.props.base.get_dirty(),
            rect.props.base.get_redraw_signal(),
            Rect::STYLE_TRANSITION_DIRTY,
        ))));
        let lease = Lease {
            live: live.clone(),
            policy: policy.clone(),
        };
        ctx.on_unmount(rect.id(), move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(Self {
            scope: ctx.tree.scope().clone(),
            live,
            config,
            policy,
            enabled: true,
            initialized: false,
            targets: [None; 37],
            tracks: BTreeMap::new(),
        })
    }
    pub fn validate(&self, ctx: &BuildContext) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.live.get() && self.scope == *ctx.tree.scope(),
            "style transition owner is retired or belongs to another window"
        );
        Ok(())
    }
    fn track(
        &mut self,
        field: Field,
        value: Value,
        props: &RectProps,
        owner: crate::ids::ElementId,
        ctx: &mut BuildContext,
    ) -> &mut Track {
        self.tracks.entry(field).or_insert_with(|| {
            let frame = Rc::new(RefCell::new(Frame::new(value)));
            let output: Weak<RefCell<Frame>> = Rc::downgrade(&frame);
            let live = self.live.clone();
            let dirty = props.base.get_dirty();
            let common = props.base.get_common_dirty();
            let redraw = props.base.get_redraw_signal();
            let (id, trigger) = ctx
                .motion_manager
                .binding(owner, Duration::ZERO)
                .property(
                    [
                        Keyframe {
                            time: 0.,
                            value: 0f32.into(),
                        },
                        Keyframe {
                            time: 1.,
                            value: 1f32.into(),
                        },
                    ],
                    move |progress| {
                        if live.get()
                            && let Some(output) = output.upgrade()
                            && output.borrow_mut().sample(progress)
                        {
                            if field.layout() {
                                common.set(common.get() | CommonFlag::LAYOUT_DIRTY);
                                if field.border_width() {
                                    dirty.set(
                                        dirty.get()
                                            | Rect::BORDER_DIRTY
                                            | Rect::COLOR_DIRTY
                                            | Rect::RING_DIRTY
                                            | Rect::SHADOW_DIRTY
                                            | Rect::BACKDROP_DIRTY,
                                    );
                                }
                            } else {
                                dirty.set(
                                    dirty.get()
                                        | Rect::STYLE_TRANSITION_DIRTY
                                        | Rect::COLOR_DIRTY
                                        | Rect::BORDER_DIRTY
                                        | Rect::OPACITY_DIRTY
                                        | Rect::BACKDROP_DIRTY,
                                );
                            }
                            redraw.set(true);
                        }
                    },
                )
                .build_with_trigger();
            ctx.motion_manager.pause_animation(id);
            Track { id, trigger, frame }
        })
    }
    pub fn prepare(
        &mut self,
        style: &Style,
        props: &RectProps,
        owner: crate::ids::ElementId,
        ctx: &mut BuildContext,
        visible: bool,
    ) -> anyhow::Result<()> {
        self.validate(ctx)?;
        if !self.enabled {
            return Ok(());
        }
        let policy = self.config.policy.get_val().normalized();
        let easing = self.config.easing;
        for (field, next) in fields::inputs(style, props) {
            let previous = std::mem::replace(&mut self.targets[field as usize], next);
            if !visible || !self.initialized || next.is_none() || previous.is_none() {
                if let Some(track) = self.tracks.remove(&field) {
                    ctx.motion_manager.remove_animation_id(track.id);
                }
                continue;
            }
            let next = next.unwrap();
            if policy == MotionPolicy::Instant {
                if let Some(track) = self.tracks.get_mut(&field) {
                    let mut frame = track.frame.borrow_mut();
                    if frame.active || frame.current != next {
                        // Instant changes are displayed endpoints too. Keep inactive drivers in
                        // sync so reenabling motion never resumes an obsolete earlier value.
                        frame.retarget(next, policy);
                        track.trigger.cancel();
                        if field.layout() {
                            let dirty = props.base.get_common_dirty();
                            dirty.set(dirty.get() | CommonFlag::LAYOUT_DIRTY);
                            if field.border_width() {
                                let flags = props.base.get_dirty();
                                flags.set(
                                    flags.get()
                                        | Rect::BORDER_DIRTY
                                        | Rect::COLOR_DIRTY
                                        | Rect::RING_DIRTY
                                        | Rect::SHADOW_DIRTY
                                        | Rect::BACKDROP_DIRTY,
                                );
                            }
                        } else {
                            let dirty = props.base.get_dirty();
                            dirty.set(
                                dirty.get()
                                    | Rect::COLOR_DIRTY
                                    | Rect::BORDER_DIRTY
                                    | Rect::OPACITY_DIRTY
                                    | Rect::BACKDROP_DIRTY,
                            );
                        }
                    }
                }
                continue;
            }
            if previous != Some(next) && !previous.unwrap().compatible(next) {
                // Official TaffyTree resolves calc handles to zero. Mixed-unit interpolation
                // cannot use a stale parent/own size as a substitute for native calc semantics.
                if let Some(track) = self.tracks.remove(&field) {
                    ctx.motion_manager.remove_animation_id(track.id);
                }
                continue;
            }
            if previous != Some(next) {
                let track = self.track(field, previous.unwrap(), props, owner, ctx);
                if let Some(duration) = track.frame.borrow_mut().retarget(next, policy) {
                    anyhow::ensure!(
                        track.trigger.animate(
                            easing,
                            duration,
                            Duration::ZERO,
                            [
                                Keyframe {
                                    time: 0.,
                                    value: 0f32.into()
                                },
                                Keyframe {
                                    time: 1.,
                                    value: 1f32.into()
                                }
                            ]
                        ),
                        "style transition driver is retired"
                    );
                } else {
                    track.trigger.cancel();
                }
            }
        }
        self.initialized = visible;
        Ok(())
    }
    pub fn layout(&self, style: &Style) -> Option<Style> {
        let mut result = None;
        for (field, track) in &self.tracks {
            let frame = track.frame.borrow();
            if field.layout() && frame.active && frame.current != frame.target {
                fields::apply(
                    result.get_or_insert_with(|| style.clone()),
                    *field,
                    frame.current,
                );
            }
        }
        result
    }
    pub fn paint(&self, props: &RectProps) -> Option<Paint> {
        let mut result = Paint::default();
        for (field, track) in &self.tracks {
            let frame = track.frame.borrow();
            if (!field.layout() || field.border_width())
                && frame.active
                && frame.current != frame.target
            {
                result.set(
                    *field,
                    frame.current,
                    props.border_radius.get(),
                    props.border_widths,
                );
            }
        }
        (result != Paint::default()).then_some(result)
    }
    pub fn retire(&mut self, ctx: &mut BuildContext) {
        self.enabled = false;
        self.initialized = false;
        self.targets.fill(None);
        self.policy.borrow_mut().take();
        for (_, track) in std::mem::take(&mut self.tracks) {
            ctx.motion_manager.remove_animation_id(track.id);
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.live.set(false);
        self.policy.borrow_mut().take();
        for track in self.tracks.values() {
            track.trigger.cancel();
        }
    }
}
#[cfg(test)]
mod tests;
