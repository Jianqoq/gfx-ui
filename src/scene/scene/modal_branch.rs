//! Explicit global surfaces may join modal input/semantic domains without owning the modal.
use super::{Scene, focus_scope::is_descendant_or_self};
use crate::{ids::ElementId, interaction::flags::Interaction, layout::LayoutTree};

impl Scene {
    fn live_modal_branch(&self, tree: &LayoutTree, id: ElementId) -> bool {
        self.flags.get(&id).is_some_and(|flags| {
            flags
                .interaction_flags
                .get()
                .contains(Interaction::MODAL_BRANCH)
        }) && self.node_is_live_available(tree, id)
    }

    pub(super) fn is_in_modal_branch(
        &self,
        tree: &LayoutTree,
        id: ElementId,
        boundary: ElementId,
    ) -> bool {
        if self.modal_branches.is_empty() {
            return false;
        }
        tree.node(id).is_ok_and(|node| {
            node.ancestors().any(|node| {
                self.modal_branches.contains(&node.id())
                    && self.live_modal_branch(tree, node.id())
                    && !is_descendant_or_self(tree, boundary, node.id())
            })
        })
    }

    pub(super) fn modal_branch_roots(&self, tree: &LayoutTree, modal: ElementId) -> Vec<ElementId> {
        let mut roots: Vec<_> = self
            .modal_branches
            .iter()
            .copied()
            .filter(|id| {
                self.live_modal_branch(tree, *id)
                    && !is_descendant_or_self(tree, *id, modal)
                    && !is_descendant_or_self(tree, modal, *id)
                    && !self.modal_branches.iter().any(|parent| {
                        parent != id
                            && self.live_modal_branch(tree, *parent)
                            && !is_descendant_or_self(tree, modal, *parent)
                            && is_descendant_or_self(tree, *id, *parent)
                    })
            })
            .collect();
        roots.sort_unstable_by_key(|id| id.as_u64());
        roots
    }
}

#[cfg(test)]
mod tests;
