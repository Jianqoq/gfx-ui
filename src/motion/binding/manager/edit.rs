//! Mutable access publishes manager-owned scheduling and component-index changes together.
use super::{Binding, BindingId, ElementId};
use std::{
    collections::HashMap,
    ops::{Deref, DerefMut},
};

/// Exclusive animation edit. Releasing it synchronizes the manager's derived metadata.
pub struct BindingEdit<'a> {
    id: BindingId,
    animation: &'a mut Binding,
    active: &'a mut usize,
    owners: &'a mut HashMap<ElementId, Vec<BindingId>>,
    was_active: bool,
    owner: ElementId,
}

impl<'a> BindingEdit<'a> {
    pub(super) fn new(
        id: BindingId,
        animation: &'a mut Binding,
        active: &'a mut usize,
        owners: &'a mut HashMap<ElementId, Vec<BindingId>>,
    ) -> Self {
        let was_active = animation.needs_update();
        let owner = animation.node_id;
        Self {
            id,
            animation,
            active,
            owners,
            was_active,
            owner,
        }
    }
}

impl Deref for BindingEdit<'_> {
    type Target = Binding;
    fn deref(&self) -> &Binding {
        self.animation
    }
}

impl DerefMut for BindingEdit<'_> {
    fn deref_mut(&mut self) -> &mut Binding {
        self.animation
    }
}

impl Drop for BindingEdit<'_> {
    #[allow(
        clippy::expect_used,
        reason = "A managed animation's original owner index is private, inserted with the animation, and exclusively borrowed throughout this edit"
    )]
    fn drop(&mut self) {
        match (self.was_active, self.animation.needs_update()) {
            (false, true) => *self.active += 1,
            (true, false) => *self.active -= 1,
            _ => {}
        }
        let owner = self.animation.node_id;
        if owner != self.owner {
            let ids = self
                .owners
                .get_mut(&self.owner)
                .expect("managed animation owner index");
            ids.retain(|id| *id != self.id);
            if ids.is_empty() {
                self.owners.remove(&self.owner);
            }
            self.owners.entry(owner).or_default().push(self.id);
        }
    }
}
