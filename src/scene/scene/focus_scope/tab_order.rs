//! Logical keyboard order for portaled subtrees, independent of their layout/paint owners.
use super::{Scene, is_descendant_or_self};
use crate::{
    layout::LayoutTree,
    scene::scene::focus::{TabCandidate, TabStep},
};

impl Scene {
    pub(in crate::scene::scene) fn project_tab_order(
        &self,
        tree: &LayoutTree,
        candidates: &mut Vec<TabCandidate>,
    ) {
        for scope in &self.focus_scopes {
            if scope.suspended || scope.options.trap_focus {
                continue;
            }
            let Some(anchor) = scope.options.tab_anchor else {
                continue;
            };
            if is_descendant_or_self(tree, anchor, scope.root)
                || !candidates
                    .iter()
                    .any(|target| target.id == anchor && target.step != TabStep::Boundary)
            {
                continue;
            }
            let members: Vec<_> = candidates
                .iter()
                .filter(|target| is_descendant_or_self(tree, target.id, scope.root))
                .copied()
                .collect();
            if members.is_empty() {
                continue;
            }
            // This runs only during Tab traversal, not layout/paint. Include programmatic-only
            // nodes until after projection so a skipped current owner keeps its proper position.
            candidates.retain(|target| !is_descendant_or_self(tree, target.id, scope.root));
            let index = candidates
                .iter()
                .position(|target| target.id == anchor && target.step != TabStep::Boundary)
                .unwrap();
            candidates.splice(index + 1..index + 1, members);
        }
    }
}
