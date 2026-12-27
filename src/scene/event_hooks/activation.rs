use super::{
    Activated, Cell, ElementId, EventCtx, EventHandler, EventHooks, KeyInput, ModifiersState, Rc,
};
use std::collections::hash_map::Entry;

type Action = Rc<EventHandler<Activated>>;
type KeyboardDefault = dyn Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()>;

#[derive(Default)]
pub(super) struct WidgetActions {
    authored_default: Option<Action>,
    scoped_default: ScopedActions<EventHandler<Activated>>,
    component: ScopedActions<EventHandler<Activated>>,
    keyboard_default: ScopedActions<KeyboardDefault>,
}

struct ScopedActions<C: ?Sized>(Vec<ScopedAction<C>>);

struct ScopedAction<C: ?Sized> {
    active: Rc<Cell<bool>>,
    action: Rc<C>,
}

impl<C: ?Sized> Default for ScopedActions<C> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<C: ?Sized> ScopedActions<C> {
    fn set(&mut self, active: &Rc<Cell<bool>>, action: Rc<C>) {
        self.0
            .retain(|binding| binding.active.get() && !Rc::ptr_eq(&binding.active, active));
        self.0.push(ScopedAction {
            active: active.clone(),
            action,
        });
    }

    fn selected(&self) -> Option<&Rc<C>> {
        self.0
            .iter()
            .rev()
            .find(|binding| binding.active.get())
            .map(|binding| &binding.action)
    }

    fn prune(&mut self) {
        self.0.retain(|binding| binding.active.get());
    }
}

impl EventHooks {
    pub(crate) fn set_activation_default(
        &mut self,
        owner: ElementId,
        action: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) {
        self.widget_actions
            .entry(owner)
            .or_default()
            .authored_default = Some(Rc::new(action));
    }

    pub(crate) fn set_scoped_activation_default(
        &mut self,
        action: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) {
        let (owner, active) = self.widget_binding.as_ref().expect("active event writer");
        self.widget_actions
            .entry(*owner)
            .or_default()
            .scoped_default
            .set(active, Rc::new(action));
    }

    pub(crate) fn set_scoped_activation_component_action(
        &mut self,
        action: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) {
        let (owner, active) = self.widget_binding.as_ref().expect("active event writer");
        self.widget_actions
            .entry(*owner)
            .or_default()
            .component
            .set(active, Rc::new(action));
    }

    pub(crate) fn set_scoped_keyboard_default(
        &mut self,
        action: impl Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()> + 'static,
    ) {
        let (owner, active) = self.widget_binding.as_ref().expect("active event writer");
        self.widget_actions
            .entry(*owner)
            .or_default()
            .keyboard_default
            .set(active, Rc::new(action));
    }

    pub(crate) fn keyboard_default(&self, owner: ElementId) -> Option<&Rc<KeyboardDefault>> {
        self.widget_actions.get(&owner)?.keyboard_default.selected()
    }

    pub(crate) fn activation_default(&self, owner: ElementId) -> Option<&Action> {
        let entry = self.widget_actions.get(&owner)?;
        entry
            .scoped_default
            .selected()
            .or(entry.authored_default.as_ref())
    }

    pub(crate) fn activation_component_action(&self, owner: ElementId) -> Option<&Action> {
        self.widget_actions.get(&owner)?.component.selected()
    }

    pub(crate) fn has_activation_handler(&self, owner: ElementId) -> bool {
        self.on_activated.contains_key(&owner)
            || self.activation_component_action(owner).is_some()
            || self.activation_default(owner).is_some()
    }

    pub(super) fn prune_widget_actions(&mut self, owner: ElementId) {
        if let Entry::Occupied(mut entry) = self.widget_actions.entry(owner) {
            let actions = entry.get_mut();
            actions.component.prune();
            actions.scoped_default.prune();
            actions.keyboard_default.prune();
            if actions.authored_default.is_none()
                && actions.scoped_default.0.is_empty()
                && actions.component.0.is_empty()
                && actions.keyboard_default.0.is_empty()
            {
                entry.remove();
            }
        }
    }
}
