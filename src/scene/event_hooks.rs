use std::{cell::Cell, rc::Rc};

mod activation;
mod registry;
pub use registry::HandlerScope;
pub(crate) use registry::{Handler, HandlerLease, HandlerRegistry, HandlerSnapshot};

use crate::{
    core::id::ElementId,
    interaction::{
        component_event::{
            AccessibilityFocusRequested, Activated, DismissRequested, LayoutUpdated,
            LayoutUpdatedAfterVisible, Mounted, MouseMove, MouseUp, PosUpdated, ScrollBy,
            ScrollKey, ScrollToIndex, SetValueRequested, ViewportResized, VisibleChanged, Wheel,
        },
        keyboard::input::KeyInput,
    },
    scene::event_ctx::EventCtx,
};
use rustc_hash::FxHashMap;

use crate::build::BuildContext;
use crate::input::{Ime, ModifiersState};
use crate::interaction::component_event::{
    Blurred, Clicked, Deselected, DragEnded, DragStarted, Dragging, Focused, Hovered, HoveredOut,
    MouseDown, Selected,
};

pub(crate) type EventHandler<E> = dyn Fn(&mut EventCtx<E>) -> anyhow::Result<()>;
pub(crate) type EventHandlerMap<E> = HandlerRegistry<EventHandler<E>>;
impl<E: 'static> EventHandlerMap<E> {
    pub(crate) fn register_owned(
        &mut self,
        id: ElementId,
        callback: impl Fn(&mut EventCtx<E>) -> anyhow::Result<()> + 'static,
    ) -> HandlerLease {
        let active = Rc::new(std::cell::Cell::new(true));
        self.register(id, Rc::new(Handler::owned(callback, active.clone())));
        HandlerLease::new(self.scope(id), active)
    }
}
// The boolean reports whether this callback is passive for default scroll navigation.
type KeyboardHandler = dyn Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<bool>;
pub(crate) type ScrollKeyHandler = dyn Fn(&mut EventCtx<ScrollKey>) -> anyhow::Result<bool>;
type KeyboardHandlerMap = HandlerRegistry<KeyboardHandler>;
type LayoutInputObserver = dyn Fn(&BuildContext<'_>) -> anyhow::Result<bool>;
type UnmountHandler = Box<dyn FnOnce(&mut BuildContext<'_>) -> anyhow::Result<()>>;
type UnmountHandlerMap = FxHashMap<ElementId, Vec<UnmountHandler>>;

#[derive(Default)]
pub struct EventHooks {
    pub(crate) widget_binding: Option<(ElementId, Rc<Cell<bool>>)>,
    pub(crate) on_clicked: EventHandlerMap<Clicked>,
    pub(crate) on_hovered: EventHandlerMap<Hovered>,
    pub(crate) on_mouse_move: EventHandlerMap<MouseMove>,
    pub(crate) on_hovered_out: EventHandlerMap<HoveredOut>,
    pub(crate) on_drag_started: EventHandlerMap<DragStarted>,
    pub(crate) on_drag: EventHandlerMap<Dragging>,
    pub(crate) on_drag_ended: EventHandlerMap<DragEnded>,
    pub(crate) on_selected: EventHandlerMap<Selected>,
    pub(crate) on_deselected: EventHandlerMap<Deselected>,
    pub(crate) on_mouse_down: EventHandlerMap<MouseDown>,
    pub(crate) on_mouse_up: EventHandlerMap<MouseUp>,
    pub(crate) on_activated: EventHandlerMap<Activated>,
    widget_actions: FxHashMap<ElementId, activation::WidgetActions>,
    pub(crate) on_accessibility_focus_requested: EventHandlerMap<AccessibilityFocusRequested>,
    pub(crate) on_dismiss_requested: EventHandlerMap<DismissRequested>,
    pub(crate) on_set_value_requested: EventHandlerMap<SetValueRequested>,
    pub(crate) on_focused: EventHandlerMap<Focused>,
    pub(crate) on_descendant_focused: EventHandlerMap<Focused>,
    pub(crate) on_blurred: EventHandlerMap<Blurred>,
    pub(crate) on_wheel: EventHandlerMap<Wheel>,
    pub(crate) on_scroll_by: EventHandlerMap<ScrollBy>,
    pub(crate) on_scroll_to_index: EventHandlerMap<ScrollToIndex>,
    pub(crate) on_keyboard_input: KeyboardHandlerMap,
    pub(crate) on_scroll_key: HandlerRegistry<ScrollKeyHandler>,
    pub(crate) on_ime_input: EventHandlerMap<Ime>,
    pub(crate) on_mount: EventHandlerMap<Mounted>,
    pub(crate) layout_input_observers: HandlerRegistry<LayoutInputObserver>,
    pub(crate) on_layout_paint_update: EventHandlerMap<LayoutUpdated>,
    pub(crate) on_layout_update: EventHandlerMap<LayoutUpdated>,
    pub(crate) on_layout_update_after_visible: EventHandlerMap<LayoutUpdatedAfterVisible>,
    pub(crate) on_pos_update: EventHandlerMap<PosUpdated>,
    pub(crate) on_viewport_resize_before_layout: EventHandlerMap<ViewportResized>,
    pub(crate) on_viewport_resize: EventHandlerMap<ViewportResized>,
    pub(crate) on_visible: EventHandlerMap<VisibleChanged>,
    pub(crate) on_unmount: UnmountHandlerMap,
}

impl EventHooks {
    fn widget_handler<C>(&self, id: ElementId, callback: C) -> Handler<C> {
        match &self.widget_binding {
            Some((owner, active)) => {
                assert_eq!(*owner, id, "Widget event writer used for a different owner");
                Handler::owned(callback, active.clone())
            }
            None => Handler::new(callback),
        }
    }

    pub(crate) fn prune_widget_bindings(&mut self, id: ElementId) {
        self.prune_widget_actions(id);
        self.on_ime_input.prune_retired(id);
        self.on_mount.prune_retired(id);
        self.on_layout_update.prune_retired(id);
        self.on_layout_paint_update.prune_retired(id);
        self.on_layout_update_after_visible.prune_retired(id);
        self.on_pos_update.prune_retired(id);
        self.on_viewport_resize.prune_retired(id);
        self.on_viewport_resize_before_layout.prune_retired(id);
        self.on_visible.prune_retired(id);
        self.on_mouse_move.prune_retired(id);
        self.on_clicked.prune_retired(id);
        self.on_focused.prune_retired(id);
        self.on_blurred.prune_retired(id);
        self.on_hovered.prune_retired(id);
        self.on_hovered_out.prune_retired(id);
        self.on_drag_started.prune_retired(id);
        self.on_drag.prune_retired(id);
        self.on_drag_ended.prune_retired(id);
        self.on_selected.prune_retired(id);
        self.on_deselected.prune_retired(id);
        self.on_mouse_down.prune_retired(id);
        self.on_mouse_up.prune_retired(id);
        self.on_activated.prune_retired(id);
        self.on_accessibility_focus_requested.prune_retired(id);
        self.on_dismiss_requested.prune_retired(id);
        self.on_set_value_requested.prune_retired(id);
        self.on_wheel.prune_retired(id);
        self.on_scroll_by.prune_retired(id);
        self.on_scroll_to_index.prune_retired(id);
        self.on_keyboard_input.prune_retired(id);
    }

    pub fn on_keyboard_input(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, move |e: &mut EventCtx<'_, KeyInput>, mods| {
            func(e, mods).map(|()| false)
        });
        self.on_keyboard_input.register(id, Rc::new(handler));
    }

    pub(crate) fn on_passive_keyboard_input(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, move |e: &mut EventCtx<'_, KeyInput>, mods| {
            func(e, mods).map(|()| true)
        });
        self.on_keyboard_input.register(id, Rc::new(handler));
    }

    pub fn on_ime_input(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Ime>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_ime_input.register(id, Rc::new(handler));
    }

    pub fn on_mounted(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Mounted>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_mount.register(id, Rc::new(handler));
    }

    pub fn on_layout_update(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<LayoutUpdated>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_layout_update.register(id, Rc::new(handler));
    }

    pub fn on_layout_paint_update(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<LayoutUpdated>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_layout_paint_update.register(id, Rc::new(handler));
    }

    pub fn on_layout_update_after_visible(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<LayoutUpdatedAfterVisible>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_layout_update_after_visible
            .register(id, Rc::new(handler));
    }

    pub fn on_pos_update(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<PosUpdated>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_pos_update.register(id, Rc::new(handler));
    }

    pub fn on_viewport_resize(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<ViewportResized>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_viewport_resize.register(id, Rc::new(handler));
    }

    pub fn on_viewport_resize_before_layout(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<ViewportResized>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_viewport_resize_before_layout
            .register(id, Rc::new(handler));
    }

    pub fn on_visible(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<VisibleChanged>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_visible.register(id, Rc::new(handler));
    }

    pub(crate) fn on_unmount(&mut self, id: ElementId, func: UnmountHandler) {
        self.on_unmount.entry(id).or_default().push(func);
    }

    pub(crate) fn take_unmount(&mut self, id: ElementId) -> Vec<UnmountHandler> {
        self.on_unmount.remove(&id).unwrap_or_default()
    }

    pub fn on_mouse_move(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<MouseMove>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_mouse_move.register(id, Rc::new(handler));
    }

    pub fn on_clicked(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Clicked>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_clicked.register(id, Rc::new(handler));
    }

    pub fn on_focused(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Focused>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_focused.register(id, Rc::new(handler));
    }

    pub fn on_blurred(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Blurred>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_blurred.register(id, Rc::new(handler));
    }

    pub fn on_hovered(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Hovered>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_hovered.register(id, Rc::new(handler));
    }

    pub fn on_hovered_out(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<HoveredOut>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_hovered_out.register(id, Rc::new(handler));
    }

    pub fn on_drag_started(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<DragStarted>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_drag_started.register(id, Rc::new(handler));
    }

    pub fn on_drag(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Dragging>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_drag.register(id, Rc::new(handler));
    }

    pub fn on_drag_ended(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<DragEnded>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_drag_ended.register(id, Rc::new(handler));
    }

    pub fn on_selected(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Selected>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_selected.register(id, Rc::new(handler));
    }

    pub fn on_deselected(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Deselected>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_deselected.register(id, Rc::new(handler));
    }

    pub fn on_mouse_down(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<MouseDown>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_mouse_down.register(id, Rc::new(handler));
    }

    pub fn on_mouse_up(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<MouseUp>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_mouse_up.register(id, Rc::new(handler));
    }

    pub fn on_activated(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_activated.register(id, Rc::new(handler));
    }

    pub fn on_accessibility_focus_requested(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<AccessibilityFocusRequested>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_accessibility_focus_requested
            .register(id, Rc::new(handler));
    }

    pub fn on_dismiss_requested(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<DismissRequested>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_dismiss_requested.register(id, Rc::new(handler));
    }

    pub fn on_set_value_requested(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<SetValueRequested>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_set_value_requested.register(id, Rc::new(handler));
    }

    pub fn on_wheel(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<Wheel>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_wheel.register(id, Rc::new(handler));
    }

    pub fn on_scroll_by(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<ScrollBy>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_scroll_by.register(id, Rc::new(handler));
    }

    pub fn on_scroll_to_index(
        &mut self,
        id: ElementId,
        func: impl Fn(&mut EventCtx<ScrollToIndex>) -> anyhow::Result<()> + 'static,
    ) {
        let handler = self.widget_handler(id, func);
        self.on_scroll_to_index.register(id, Rc::new(handler));
    }

    /// Remove ordinary event behavior owned by one element.
    ///
    /// Unmount callbacks deliberately survive this step because reconciliation may tear down
    /// input behavior before it removes the corresponding layout node.
    pub fn remove_component_events(&mut self, id: ElementId) {
        self.on_clicked.remove(&id);
        self.on_hovered.remove(&id);
        self.on_drag_started.remove(&id);
        self.on_drag.remove(&id);
        self.on_drag_ended.remove(&id);
        self.on_selected.remove(&id);
        self.on_deselected.remove(&id);
        self.on_focused.remove(&id);
        self.on_descendant_focused.remove(&id);
        self.on_blurred.remove(&id);
        self.on_mouse_down.remove(&id);
        self.on_mouse_up.remove(&id);
        self.on_activated.remove(&id);
        self.widget_actions.remove(&id);
        self.on_accessibility_focus_requested.remove(&id);
        self.on_dismiss_requested.remove(&id);
        self.on_set_value_requested.remove(&id);
        self.on_mount.remove(&id);
        self.on_layout_paint_update.remove(&id);
        self.on_layout_update.remove(&id);
        self.on_layout_update_after_visible.remove(&id);
        self.on_pos_update.remove(&id);
        self.on_viewport_resize_before_layout.remove(&id);
        self.on_viewport_resize.remove(&id);
        self.on_visible.remove(&id);
        self.on_mouse_move.remove(&id);
        self.on_hovered_out.remove(&id);
        self.on_wheel.remove(&id);
        self.on_scroll_by.remove(&id);
        self.on_scroll_to_index.remove(&id);
        self.on_keyboard_input.remove(&id);
        self.on_scroll_key.remove(&id);
        self.on_ime_input.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input::ModifiersState, interaction::component_event::HoveredOut};

    #[test]
    fn removing_component_clears_every_input_hook() {
        let id = ElementId::new(91);
        let mut hooks = EventHooks::default();
        hooks.on_mouse_up(id, |_| Ok(()));
        hooks.on_activated(id, |_| Ok(()));
        hooks.set_activation_default(id, |_| Ok(()));
        hooks.on_accessibility_focus_requested(id, |_| Ok(()));
        hooks.on_dismiss_requested(id, |_| Ok(()));
        hooks.on_set_value_requested(id, |_| Ok(()));
        hooks.on_hovered_out(id, |_: &mut EventCtx<HoveredOut>| Ok(()));
        hooks.on_wheel(id, |_| Ok(()));
        hooks.on_scroll_by(id, |_| Ok(()));
        hooks.on_scroll_to_index(id, |_| Ok(()));
        hooks.on_layout_paint_update(id, |_| Ok(()));
        hooks.on_viewport_resize_before_layout(id, |_| Ok(()));
        hooks.on_viewport_resize(id, |_| Ok(()));
        hooks.on_keyboard_input(id, |_: &mut EventCtx<KeyInput>, _: ModifiersState| Ok(()));

        hooks.remove_component_events(id);

        assert!(!hooks.on_mouse_up.contains_key(&id));
        assert!(!hooks.on_activated.contains_key(&id));
        assert!(!hooks.widget_actions.contains_key(&id));
        assert!(!hooks.on_accessibility_focus_requested.contains_key(&id));
        assert!(!hooks.on_dismiss_requested.contains_key(&id));
        assert!(!hooks.on_set_value_requested.contains_key(&id));
        assert!(!hooks.on_hovered_out.contains_key(&id));
        assert!(!hooks.on_wheel.contains_key(&id));
        assert!(!hooks.on_scroll_by.contains_key(&id));
        assert!(!hooks.on_scroll_to_index.contains_key(&id));
        assert!(!hooks.on_layout_paint_update.contains_key(&id));
        assert!(!hooks.on_viewport_resize_before_layout.contains_key(&id));
        assert!(!hooks.on_viewport_resize.contains_key(&id));
        assert!(!hooks.on_keyboard_input.contains_key(&id));
    }
}
