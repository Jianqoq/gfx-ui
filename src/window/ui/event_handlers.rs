use crate::{
    build::Widget,
    ids::ElementId,
    interaction::component_event::{
        AccessibilityFocusRequested, Activated, Blurred, Clicked, Deselected, DismissRequested,
        DragEnded, DragStarted, Dragging, Focused, Hovered, HoveredOut, MouseDown, MouseMove,
        MouseUp, ScrollBy, ScrollKey, ScrollToIndex, Selected, SetValueRequested, Wheel,
    },
    layout::LayoutTree,
    scene::{
        event_ctx::EventCtx,
        event_hooks::{EventHandler, EventHooks},
    },
    utils::async_executor::AsyncExecutor,
};
use peniko::kurbo::Vec2;

use std::rc::Rc;

use super::UI;

fn descendant_focus_route(
    tree: &LayoutTree,
    hooks: &EventHooks,
    target: ElementId,
) -> Vec<ElementId> {
    tree.local_ancestor_ids(Some(target))
        .skip(1)
        .filter(|id| hooks.on_descendant_focused.contains_key(id))
        .collect()
}

impl<W: Widget> UI<W> {
    pub(super) fn event_context<'a, Event>(
        &'a mut self,
        event: Event,
        remaining_scroll_delta: (f32, f32),
        async_executor: &'a AsyncExecutor,
    ) -> EventCtx<'a, Event> {
        EventCtx {
            tree: &mut self.tree,
            global_pos: &mut self.global_pos,
            layout_global_pos: &mut self.layout_global_pos,
            font_system: &mut self.font_system,
            default_font: self.default_font,
            event_hooks: &mut self.event_hooks,
            command_registry: &mut self.command_registry,
            motion_manager: &mut self.motion_manager,
            scene: &mut self.scene,
            caret_blink_timer: &mut self.caret_blink_timer,
            window: &self.window,
            event,
            remaining_scroll_delta,
            focus_reveal_translation: Vec2::ZERO,
            click_propagation_stopped: false,
            keyboard_activation_prevented: false,
            activation_cancellation: Default::default(),
            release_click_device: None,
            async_executor,
            redraw_signal: &self.redraw_signal,
        }
    }
}

macro_rules! handle_event {
    ($self:ident, $event_ty:ty, $trait_func:ident, $func:ident) => {
        pub(crate) fn $trait_func(
            &mut self,
            event: $event_ty,
            async_executor: &AsyncExecutor,
        ) -> anyhow::Result<()> {
            if let Some(funcs) = self.event_hooks.$func.get(&event.id).cloned() {
                funcs.callbacks().try_for_each(|func| {
                    func(&mut self.event_context(event.clone(), (0.0, 0.0), async_executor))
                })?;
            }
            Ok(())
        }
    };
}

macro_rules! handle_scroll_event {
    ($self:ident, $event_ty:ty, $trait_func:ident, $func:ident) => {
        pub(crate) fn $trait_func(
            &mut self,
            mut event: $event_ty,
            async_executor: &AsyncExecutor,
        ) -> anyhow::Result<$event_ty> {
            if !self.scene.scroll_input_allowed(&self.tree, event.id) {
                event.delta_x = 0.0;
                event.delta_y = 0.0;
                return Ok(event);
            }
            let mut remaining = (event.delta_x, event.delta_y);
            if let Some(funcs) = self.event_hooks.$func.get(&event.id).cloned() {
                for func in funcs.callbacks() {
                    let mut event_ctx = self.event_context(event, remaining, async_executor);
                    func(&mut event_ctx)?;
                    remaining = event_ctx.remaining_scroll_delta;
                }
            }
            event.delta_x = remaining.0;
            event.delta_y = remaining.1;
            // Scrolling moves existing hit targets beneath a stationary pointer. Reconcile the
            // committed scene after layout even when virtualization keeps each row's identity.
            self.scene.request_pointer_boundary_refresh();
            Ok(event)
        }
    };
}

impl<W: Widget> UI<W> {
    pub(crate) fn handle_clicked(
        &mut self,
        event: Clicked,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<bool> {
        let Some(handlers) = self.event_hooks.on_clicked.get(&event.id).cloned() else {
            return Ok(false);
        };
        let mut context = self.event_context(event, (0.0, 0.0), async_executor);
        for handler in handlers.callbacks() {
            handler(&mut context)?;
            context.event = event;
        }
        Ok(context.click_propagation_stopped)
    }

    pub(crate) fn handle_activated(
        &mut self,
        event: Activated,
        is_origin: bool,
        default_prevented: bool,
        release_click_device: Option<crate::interaction::PointerDevice>,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<bool> {
        let component = is_origin
            .then(|| {
                self.event_hooks
                    .activation_component_action(event.id)
                    .cloned()
            })
            .flatten();
        let handlers = self.event_hooks.on_activated.get(&event.id).cloned();
        if component.is_none() && handlers.is_none() {
            return Ok(default_prevented);
        }
        let mut context = self.event_context(event, (0.0, 0.0), async_executor);
        context.activation_cancellation.default_prevented = default_prevented;
        context.release_click_device = release_click_device;
        if let Some(handlers) = handlers {
            for handler in handlers.callbacks() {
                handler(&mut context)?;
                context.event = event;
            }
        }
        // A retained component may be removed or reconfigured by an authored callback.
        // Never run a replacement on the activation that caused its installation.
        if !context.component_action_prevented()
            && let Some(action) = component
            && context.tree.has_node(event.id)
            && context
                .event_hooks
                .activation_component_action(event.id)
                .is_some_and(|current| Rc::ptr_eq(current, &action))
        {
            action(&mut context)?;
        }
        Ok(context.default_prevented())
    }

    pub(crate) fn activation_default(&self, id: ElementId) -> Option<Rc<EventHandler<Activated>>> {
        self.event_hooks.activation_default(id).cloned()
    }

    pub(crate) fn run_activation_default(
        &mut self,
        event: Activated,
        action: Rc<EventHandler<Activated>>,
        release_click_device: Option<crate::interaction::PointerDevice>,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        if self.tree.has_node(event.id)
            && self
                .event_hooks
                .activation_default(event.id)
                .is_some_and(|current| Rc::ptr_eq(current, &action))
        {
            let mut context = self.event_context(event, (0.0, 0.0), async_executor);
            context.release_click_device = release_click_device;
            action(&mut context)?;
        }
        Ok(())
    }

    handle_event!(
        self,
        AccessibilityFocusRequested,
        handle_accessibility_focus_requested,
        on_accessibility_focus_requested
    );
    handle_event!(
        self,
        DismissRequested,
        handle_dismiss_requested,
        on_dismiss_requested
    );
    handle_event!(
        self,
        SetValueRequested,
        handle_set_value_requested,
        on_set_value_requested
    );
    handle_event!(self, MouseDown, handle_mouse_down, on_mouse_down);
    handle_event!(self, MouseUp, handle_mouse_up, on_mouse_up);
    handle_event!(self, MouseMove, handle_mouse_move, on_mouse_move);
    handle_event!(self, Hovered, handle_hovered, on_hovered);
    handle_event!(self, HoveredOut, handle_hovered_out, on_hovered_out);
    handle_event!(self, DragStarted, handle_drag_started, on_drag_started);
    handle_event!(self, Dragging, handle_dragging, on_drag);
    handle_event!(self, DragEnded, handle_drag_ended, on_drag_ended);
    handle_event!(self, Selected, handle_selected, on_selected);
    handle_event!(self, Deselected, handle_deselected, on_deselected);
    handle_event!(self, Focused, handle_focused, on_focused);
    handle_event!(self, Blurred, handle_blurred, on_blurred);

    pub(crate) fn handle_descendant_focus(
        &mut self,
        event: Focused,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        if self.event_hooks.on_descendant_focused.is_empty()
            || self.scene.focused_component != Some(event.id)
            || event.related_target == Some(event.id)
        {
            return Ok(());
        }
        let route = descendant_focus_route(&self.tree, &self.event_hooks, event.id);
        let mut context = self.event_context(event, (0.0, 0.0), async_executor);
        // Inner scrollplanes can move the target before the next scene. Carry their
        // projected displacement outward as part of this one focus transfer.
        for owner in route {
            if let Some(handlers) = context
                .event_hooks
                .on_descendant_focused
                .get(&owner)
                .cloned()
            {
                for callback in handlers.callbacks() {
                    context.event = event;
                    callback(&mut context)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn handle_scroll_key(
        &mut self,
        event: ScrollKey,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        let route: Vec<_> = self
            .tree
            .local_ancestor_ids(Some(event.focused))
            .filter(|id| self.event_hooks.on_scroll_key.contains_key(id))
            .collect();
        for owner in route {
            if !self.scene.scroll_input_allowed(&self.tree, owner) {
                break;
            }
            if let Some(handlers) = self.event_hooks.on_scroll_key.get(&owner).cloned() {
                for callback in handlers.callbacks() {
                    if callback(&mut self.event_context(event, (0., 0.), async_executor))? {
                        self.scene.request_pointer_boundary_refresh();
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }
    handle_scroll_event!(self, Wheel, handle_wheel, on_wheel);
    handle_scroll_event!(self, ScrollBy, handle_scroll_by, on_scroll_by);
    handle_event!(
        self,
        ScrollToIndex,
        dispatch_scroll_to_index,
        on_scroll_to_index
    );

    pub(crate) fn handle_scroll_to_index(
        &mut self,
        event: ScrollToIndex,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        self.dispatch_scroll_to_index(event, async_executor)?;
        self.scene.request_pointer_boundary_refresh();
        Ok(())
    }
}

#[cfg(test)]
mod descendant_focus_tests {
    use super::*;
    use crate::elements::Rect;

    #[test]
    fn horizontal_key_scroll_registers_and_retires_without_creating_focus() {
        crate::testing::with_build_context(|ctx| {
            let viewport = Rect::build(ctx).unwrap();
            let button = Rect::build(ctx).unwrap();
            ctx.tree
                .set_children(viewport.id(), &[button.id()])
                .unwrap();
            let previous = viewport.get_base().get_interaction().get();
            let scope = ctx.on_scroll_key(viewport.id(), |_| Ok(true)).unwrap();
            assert_eq!(viewport.get_base().get_interaction().get(), previous);
            let route = || {
                ctx.tree
                    .local_ancestor_ids(Some(button.id()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(route(), [button.id(), viewport.id()]);
            ctx.tree.set_window_layout_root(button.id(), true).unwrap();
            assert_eq!(
                ctx.tree
                    .local_ancestor_ids(Some(button.id()))
                    .collect::<Vec<_>>(),
                [button.id()]
            );
            ctx.remove_events(viewport.id()).unwrap();
            assert!(!scope.is_alive());
            assert!(ctx.event_hooks.on_scroll_key.is_empty());
        });
    }

    #[test]
    fn descendant_focus_is_scoped_to_registered_ancestors_in_the_same_layout_domain() {
        crate::testing::with_build_context(|ctx| {
            let outer = Rect::build(ctx).unwrap();
            let viewport = Rect::build(ctx).unwrap();
            let item = Rect::build(ctx).unwrap();
            let peer = Rect::build(ctx).unwrap();
            ctx.tree
                .set_children(outer.id(), &[viewport.id(), peer.id()])
                .unwrap();
            ctx.tree.set_children(viewport.id(), &[item.id()]).unwrap();

            let outer_scope = ctx
                .observe_descendant_focus(outer.id(), |_| Ok(()))
                .unwrap();
            let viewport_scope = ctx
                .observe_descendant_focus(viewport.id(), |_| Ok(()))
                .unwrap();
            let item_scope = ctx.observe_descendant_focus(item.id(), |_| Ok(())).unwrap();
            assert!(item_scope.is_alive());
            assert_eq!(
                descendant_focus_route(ctx.tree, ctx.event_hooks, item.id()),
                [viewport.id(), outer.id()]
            );
            assert_eq!(
                descendant_focus_route(ctx.tree, ctx.event_hooks, peer.id()),
                [outer.id()]
            );
            ctx.tree
                .set_window_layout_root(viewport.id(), true)
                .unwrap();
            assert_eq!(
                descendant_focus_route(ctx.tree, ctx.event_hooks, item.id()),
                [viewport.id()]
            );
            assert!(descendant_focus_route(ctx.tree, ctx.event_hooks, viewport.id()).is_empty());

            ctx.remove_events(viewport.id()).unwrap();
            assert!(outer_scope.is_alive());
            assert!(!viewport_scope.is_alive());
            assert!(descendant_focus_route(ctx.tree, ctx.event_hooks, item.id()).is_empty());
            assert!(
                ctx.observe_descendant_focus(ElementId::new(u64::MAX), |_| Ok(()))
                    .is_err()
            );
        });
    }
}
