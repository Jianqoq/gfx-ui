use super::Scene;
use crate::{
    ids::ElementId, interaction::flags::Interaction, layout::LayoutTree,
    scene::scroll::ScrollParent,
};
impl Scene {
    pub(crate) fn set_scroll_parent(&mut self, owner: ElementId, parent: ScrollParent) {
        if parent == ScrollParent::Layout {
            self.scroll_parents.remove(&owner);
        } else {
            self.scroll_parents.insert(owner, parent);
        }
    }
    pub(crate) fn set_document_scroll_lock(&mut self, owner: ElementId, locked: bool) {
        if locked {
            self.document_scroll_locks.insert(owner);
        } else {
            self.document_scroll_locks.remove(&owner);
        }
    }
    pub(crate) fn document_scroll_locked(&self, tree: &LayoutTree) -> bool {
        self.document_scroll_locks
            .iter()
            .any(|owner| self.node_is_live_available(tree, *owner))
    }
    pub(crate) fn scroll_input_allowed(&self, tree: &LayoutTree, target: ElementId) -> bool {
        self.is_in_active_pointer_scope(tree, target)
            && (self.focus_root != Some(target) || !self.document_scroll_locked(tree))
    }
    fn window_scroll_target(
        &self,
        tree: &LayoutTree,
        from: ElementId,
        capability: Interaction,
    ) -> Option<ElementId> {
        self.focus_root
            .filter(|root| *root != from && self.accepts_interaction(tree, *root, capability))
    }
    /// Resolve the actual frontmost scroll route, including passive portal boundaries. Skipping
    /// a non-scrollable backdrop and choosing its logical parent leaks input into covered panels.
    pub(super) fn first_scroll_target(
        &self,
        tree: &LayoutTree,
        hits: &[ElementId],
    ) -> Option<ElementId> {
        for id in hits {
            if self.accepts_interaction(tree, *id, Interaction::SCROLLABLE) {
                return Some(*id);
            }
            match self.scroll_parents.get(id) {
                Some(ScrollParent::WindowRoot) => {
                    return self.window_scroll_target(tree, *id, Interaction::SCROLLABLE);
                }
                Some(ScrollParent::None) => return None,
                _ => {}
            }
        }
        None
    }
    /// Wheel and semantic scrolling share continuation. The explicit bubble path still visits
    /// the immediate observer, while a portal redirect skips its logical scrolling ancestors.
    pub(crate) fn next_scroll_target(
        &self,
        tree: &LayoutTree,
        from: ElementId,
        capability: Interaction,
        immediate_parent: bool,
    ) -> Option<ElementId> {
        let mut current = from;
        tree.node(current).ok()?;
        loop {
            match self.scroll_parents.get(&current) {
                Some(ScrollParent::WindowRoot) => {
                    return self.window_scroll_target(tree, current, capability);
                }
                Some(ScrollParent::None) => return None,
                _ => {}
            }
            let parent = tree.parent(current).ok()??;
            if !self.scroll_input_allowed(tree, parent) {
                return None;
            }
            if immediate_parent || self.accepts_interaction(tree, parent, capability) {
                return Some(parent);
            }
            current = parent;
        }
    }
}
#[cfg(test)]
mod tests;
