use crate::{
    build::Widget,
    interaction::component_event::{
        AccessibilityFocusRequested, Activated, Blurred, Clicked, Deselected, DismissRequested,
        DragEnded, DragStarted, Dragging, Focused, Hovered, HoveredOut, MouseDown, MouseMove,
        MouseUp, ScrollBy, ScrollToIndex, Selected, SetValueRequested, Wheel,
    },
    scene::event_ctx::EventCtx,
    utils::async_executor::AsyncExecutor,
};

use super::UI;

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
            self.scene.request_pointer_hover_refresh();
            Ok(event)
        }
    };
}

impl<W: Widget> UI<W> {
    handle_event!(self, Clicked, handle_clicked, on_clicked);
    handle_event!(self, Activated, handle_activated, on_activated);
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
        self.scene.request_pointer_hover_refresh();
        Ok(())
    }
}
