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

/// Placement of a programmatically revealed virtual-tree row within its viewport.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VirtualTreeRevealAlignment {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Keep all tested reveal alignments; inspector selection uses nearest."
        )
    )]
    Start,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Keep all tested reveal alignments; inspector selection uses nearest."
        )
    )]
    Center,
    End,
    #[default]
    Nearest,
}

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

    /// Expand ancestors and reveal the node; missing, retired, or unmeasured targets return false.
    /// Invalid source/viewport geometry is an error before scroll state changes.
    pub fn reveal_node(
        &self,
        node_id: &str,
        alignment: VirtualTreeRevealAlignment,
    ) -> anyhow::Result<bool> {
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
        let current = scroll.offset().1;
        anyhow::ensure!(
            viewport.is_finite() && viewport >= 0.0 && current.is_finite(),
            "virtual tree reveal requires a finite nonnegative viewport and finite offset"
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
        let row_height = projection.row_height.get();
        let content_height = content_extent(rows.len(), row_height)?;
        let top = (index as f64 * f64::from(row_height)) as f32;
        drop(rows);
        let requested = aligned_row_offset(
            top,
            row_height,
            viewport,
            content_height,
            current,
            alignment,
        );
        self.requested_scroll_offset.set(Some(requested));
        vertical.set_offset(requested)?;
        projection.errors.check()?;
        Ok(true)
    }
}

fn aligned_row_offset(
    top: f32,
    row_height: f32,
    viewport: f32,
    content_height: f32,
    current: f32,
    alignment: VirtualTreeRevealAlignment,
) -> f32 {
    let [top, row_height, viewport, content_height, current] =
        [top, row_height, viewport, content_height, current].map(f64::from);
    let bottom = top + row_height;
    match alignment {
        VirtualTreeRevealAlignment::Start => top,
        VirtualTreeRevealAlignment::Center => top + (row_height - viewport) * 0.5,
        VirtualTreeRevealAlignment::End => bottom - viewport,
        VirtualTreeRevealAlignment::Nearest if top < current => top,
        VirtualTreeRevealAlignment::Nearest if bottom > current + viewport => bottom - viewport,
        VirtualTreeRevealAlignment::Nearest => current,
    }
    .clamp(0.0, (content_height - viewport).max(0.0)) as f32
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

    #[test]
    fn reveal_alignments_clamp_to_content_and_keep_visible_rows_stable() {
        let offset = |alignment| aligned_row_offset(100.0, 20.0, 60.0, 240.0, 80.0, alignment);

        assert_eq!(offset(VirtualTreeRevealAlignment::Start), 100.0);
        assert_eq!(offset(VirtualTreeRevealAlignment::Center), 80.0);
        assert_eq!(offset(VirtualTreeRevealAlignment::End), 60.0);
        assert_eq!(offset(VirtualTreeRevealAlignment::Nearest), 80.0);
        assert_eq!(
            aligned_row_offset(
                10.0,
                20.0,
                60.0,
                240.0,
                100.0,
                VirtualTreeRevealAlignment::End
            ),
            0.0
        );
        assert_eq!(
            aligned_row_offset(
                220.0,
                20.0,
                60.0,
                240.0,
                0.0,
                VirtualTreeRevealAlignment::Start,
            ),
            180.0
        );
    }
}
