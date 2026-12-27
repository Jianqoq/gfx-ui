use super::{
    TreeNode,
    projection::{TreeProjection, content_extent},
};
use crate::devtools::widgets::scroll_area::ScrollAreaController;
use gfx_ui::var::StateCell;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

/// Cloneable control surface; a retired view is an absent target, not retained mutable UI state.
pub struct VirtualTreeViewController<T: 'static> {
    projection: Weak<TreeProjection<T>>,
    scroll: Rc<RefCell<Option<ScrollAreaController>>>,
    requested_scroll_offset: Rc<Cell<Option<f32>>>,
}

impl<T: 'static> Clone for VirtualTreeViewController<T> {
    fn clone(&self) -> Self {
        Self {
            projection: self.projection.clone(),
            scroll: self.scroll.clone(),
            requested_scroll_offset: self.requested_scroll_offset.clone(),
        }
    }
}

impl<T: 'static> VirtualTreeViewController<T> {
    pub(super) fn new(
        projection: &Rc<TreeProjection<T>>,
        scroll: Rc<RefCell<Option<ScrollAreaController>>>,
        requested_scroll_offset: Rc<Cell<Option<f32>>>,
    ) -> Self {
        Self {
            projection: Rc::downgrade(projection),
            scroll,
            requested_scroll_offset,
        }
    }

    /// Expand ancestors and align the selected row with the bottom of the inspector.
    /// Missing, retired, or unmeasured targets return false.
    pub fn reveal_node(&self, node_id: &str) -> anyhow::Result<bool> {
        let Some(projection) = self.projection.upgrade() else {
            return Ok(false);
        };
        projection.errors.check()?;
        let Some(items) = projection.items_source.borrow().clone() else {
            return Ok(false);
        };
        let Some(scroll) = self.scroll.borrow().clone() else {
            return Ok(false);
        };
        let vertical = scroll.vertical_controller();
        let viewport = vertical.viewport_extent();
        anyhow::ensure!(
            viewport.is_finite() && viewport >= 0.0,
            "virtual tree reveal requires a finite nonnegative viewport"
        );
        if viewport == 0.0 {
            return Ok(false);
        }
        let ancestors = {
            let items = items.get_ref();
            ancestor_expansions(items.as_slice(), node_id)
        };
        let Some(ancestors) = ancestors else {
            return Ok(false);
        };
        // Release the source borrow before expansion synchronously publishes projection edits.
        for expanded in ancestors {
            expanded.set_if_changed(true);
            projection.errors.check()?;
        }
        let rows = projection.flat_rows.get_ref();
        let Some(index) = rows.iter().position(|row| row.node_id == node_id) else {
            return Ok(false);
        };
        let bottom = content_extent(index + 1, projection.row_height.get())?;
        drop(rows);
        // Expanding ancestors can grow the scroll range. Keep the full request for layout
        // even if the current scrollbar still clamps to the previous range.
        let requested = (bottom - viewport).max(0.0);
        self.requested_scroll_offset.set(Some(requested));
        vertical.set_offset(requested)?;
        projection.errors.check()?;
        Ok(true)
    }
}

fn ancestor_expansions<T>(nodes: &[TreeNode<T>], target: &str) -> Option<Vec<StateCell<bool>>> {
    fn find<T>(nodes: &[TreeNode<T>], target: &str, ancestors: &mut Vec<StateCell<bool>>) -> bool {
        for node in nodes {
            if node.id == target {
                return true;
            }
            if node.children.is_empty() {
                continue;
            }
            ancestors.push(node.expanded.clone());
            if find(&node.children, target, ancestors) {
                return true;
            }
            ancestors.pop();
        }
        false
    }

    let mut ancestors = Vec::new();
    find(nodes, target, &mut ancestors).then_some(ancestors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestor_search_returns_only_the_target_path() {
        let nodes = vec![
            TreeNode::branch("left", (), false, vec![TreeNode::leaf("left-child", ())]),
            TreeNode::branch(
                "right",
                (),
                false,
                vec![TreeNode::branch(
                    "right-child",
                    (),
                    false,
                    vec![TreeNode::leaf("target", ())],
                )],
            ),
        ];

        let path = ancestor_expansions(&nodes, "target").unwrap();

        assert_eq!(path.len(), 2);
        for expanded in path {
            expanded.set(true);
        }
        assert!(!nodes[0].is_expanded());
        assert!(nodes[1].is_expanded());
        assert!(nodes[1].children[0].is_expanded());
    }

    #[test]
    fn missing_target_does_not_expand_any_branch() {
        let nodes = vec![TreeNode::branch(
            "root",
            (),
            false,
            vec![TreeNode::leaf("child", ())],
        )];

        assert!(ancestor_expansions(&nodes, "missing").is_none());
        assert!(!nodes[0].is_expanded());
    }
}
