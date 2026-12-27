//! Gesture observers own individual leases, never a component's complete handler group.
use super::{AnimationType, MotionController};
use crate::{
    build::{BuildContext, Widget},
    interaction::flags::Interaction,
    scene::{event_ctx::EventCtx, event_hooks::HandlerLease, scene::MotionHover},
    var::Subscription,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Feedback {
    hooks: BTreeMap<AnimationType, [HandlerLease; 2]>,
    hover: Option<Hover>,
}
struct Hover {
    gesture: Rc<MotionHover>,
    applied: bool,
    _subscription: Subscription,
}
fn handler<E: 'static>(
    control: MotionController,
    kind: AnimationType,
    active: bool,
) -> impl Fn(&mut EventCtx<E>) -> anyhow::Result<()> {
    move |event| control.set_active(&mut event.build_context()?, kind, active)
}
impl Feedback {
    fn ensure_hover<W: Widget>(&self, view: &mut W) {
        if let Some(hover) = &self.hover
            && !view
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::HOVERABLE)
        {
            view.get_base_mut().add_interaction(Interaction::HOVERABLE);
            hover.gesture.owns_hoverable.set(true);
        }
    }
    pub fn apply_hover<W: Widget>(
        &mut self,
        view: &mut W,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
    ) -> anyhow::Result<()> {
        self.ensure_hover(view);
        if let Some(hover) = &mut self.hover {
            let active = hover.gesture.active.get_val();
            if hover.applied != active {
                control.set_active(ctx, AnimationType::Hover, active)?;
                hover.applied = active;
            }
        }
        Ok(())
    }
    pub fn configure<W: Widget>(
        &mut self,
        view: &mut W,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
        kinds: &BTreeSet<AnimationType>,
    ) {
        let id = view.id();
        if kinds.contains(&AnimationType::Hover) {
            if self.hover.is_none() {
                let gesture = ctx.scene.motion_hover.register(id);
                let subscription = view.get_base().motion_subscription(id, &gesture.active);
                self.hover = Some(Hover {
                    gesture,
                    applied: false,
                    _subscription: subscription,
                });
                ctx.scene.request_pointer_hover_refresh();
            }
        } else if let Some(hover) = self.hover.take()
            && Rc::strong_count(&hover.gesture) == 1
        {
            ctx.scene.motion_hover.remove(id);
            let hooks = &ctx.event_hooks;
            let authored = hooks.on_hovered.callback_count(&id) != 0
                || hooks.on_hovered_out.callback_count(&id) != 0
                || view
                    .get_base()
                    .get_interaction()
                    .get()
                    .contains(Interaction::MOUSE_MOVE);
            if hover.gesture.owns_hoverable.get() && !authored {
                view.get_base_mut()
                    .remove_interaction(Interaction::HOVERABLE);
            }
        }
        let retired: Vec<_> = self
            .hooks
            .iter()
            .filter(|(kind, leases)| {
                !kinds.contains(kind) || !leases.iter().all(HandlerLease::is_alive)
            })
            .map(|(kind, _)| *kind)
            .collect();
        for kind in retired {
            self.hooks.remove(&kind);
        }
        let hooks = &mut ctx.event_hooks;
        hooks.on_focused.prune_retired(id);
        hooks.on_blurred.prune_retired(id);
        hooks.on_drag_started.prune_retired(id);
        hooks.on_drag_ended.prune_retired(id);
        for &kind in kinds {
            if self.hooks.contains_key(&kind) {
                continue;
            }
            let leases = match kind {
                AnimationType::Focus => [
                    hooks
                        .on_focused
                        .register_owned(id, handler(control.clone(), kind, true)),
                    hooks
                        .on_blurred
                        .register_owned(id, handler(control.clone(), kind, false)),
                ],
                AnimationType::Drag => [
                    hooks
                        .on_drag_started
                        .register_owned(id, handler(control.clone(), kind, true)),
                    hooks
                        .on_drag_ended
                        .register_owned(id, handler(control.clone(), kind, false)),
                ],
                _ => continue,
            };
            self.hooks.insert(kind, leases);
        }
        self.ensure_hover(view);
    }
}
