use super::{BuildContext, EventHandler, Widget};
use crate::{
    ids::ElementId,
    input::{KeyInput, ModifiersState},
    interaction::component_event::Activated,
    layout::LayoutTreeScope,
    scene::{event_ctx::EventCtx, event_hooks::EventHooks},
};
use std::{cell::Cell, rc::Rc};

/// Owns a component's callbacks on an authored widget independently of its other handlers.
#[derive(Default)]
pub struct WidgetEventBindings(Option<Binding>);

struct Binding {
    owner: ElementId,
    window: LayoutTreeScope,
    active: Rc<Cell<bool>>,
}

impl Drop for Binding {
    fn drop(&mut self) {
        self.active.set(false);
    }
}

/// Registers ordinary Widget event methods into a single owned binding.
pub struct WidgetEventWriter<'a>(&'a mut EventHooks);

impl WidgetEventWriter<'_> {
    /// Run the component's owned action after the origin's authored activation handlers.
    /// `EventCtx::prevent_component_action` skips this phase. `EventCtx::prevent_default`
    /// independently controls the native default after the route. A replacement during
    /// dispatch takes effect on the next activation.
    pub fn set_component_action(
        &mut self,
        action: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) {
        self.0.set_scoped_activation_component_action(action);
    }

    /// Run this binding's keyboard default after the focused widget's raw handlers.
    /// Any of those handlers can cancel it through prevent_keyboard_activation, regardless
    /// of registration order. Replacement during dispatch takes effect on the next key.
    pub fn set_keyboard_default(
        &mut self,
        action: impl Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()> + 'static,
    ) {
        self.0.set_scoped_keyboard_default(action);
    }

    /// Install this binding's native default. Retiring the binding reveals the previous active
    /// default on the same widget again.
    pub fn set_activation_default(
        &mut self,
        action: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) {
        self.0.set_scoped_activation_default(action);
    }
}

impl EventHandler for WidgetEventWriter<'_> {
    fn hooks_mut(&mut self) -> &mut EventHooks {
        self.0
    }
}

impl Drop for WidgetEventWriter<'_> {
    fn drop(&mut self) {
        self.0.widget_binding = None;
    }
}

impl BuildContext<'_> {
    /// Retire the previous callbacks from this binding and begin registering their replacements.
    /// Pass only `owner` to Widget event methods while the writer is live. Authored callbacks
    /// and independently owned bindings on the same widget keep their registration order.
    pub fn replace_widget_event_bindings(
        &mut self,
        owner: &impl Widget,
        bindings: &mut WidgetEventBindings,
    ) -> anyhow::Result<WidgetEventWriter<'_>> {
        self.validate_widget_owner(owner)?;
        let id = owner.id();
        if let Some(binding) = &bindings.0 {
            anyhow::ensure!(
                binding.owner == id,
                "Widget events are bound to another owner"
            );
        }
        self.clear_widget_event_bindings(bindings)?;
        let active = Rc::new(Cell::new(true));
        bindings.0 = Some(Binding {
            owner: id,
            window: self.tree.scope().clone(),
            active: active.clone(),
        });
        self.event_hooks.widget_binding = Some((id, active));
        Ok(WidgetEventWriter(self.event_hooks))
    }

    /// Retire and prune only this binding. Dropping the binding also cancels captured callbacks.
    pub fn clear_widget_event_bindings(
        &mut self,
        bindings: &mut WidgetEventBindings,
    ) -> anyhow::Result<()> {
        if let Some(binding) = &bindings.0 {
            let owner = binding.owner;
            anyhow::ensure!(
                &binding.window == self.tree.scope(),
                "Widget events are bound to another window"
            );
            if self.tree.has_node(owner) {
                self.validate_owner(owner)?;
            }
            bindings.0 = None;
            self.event_hooks.prune_widget_bindings(owner);
        }
        Ok(())
    }
}
