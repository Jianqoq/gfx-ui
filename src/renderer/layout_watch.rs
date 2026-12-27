use crate::{ids::ElementId, layout::LayoutTree};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LayoutWatchSnapshot {
    id: ElementId,
    was_dirty: bool,
    size: (f32, f32),
}

pub(super) fn capture(
    tree: &LayoutTree,
    ids: impl IntoIterator<Item = ElementId>,
) -> anyhow::Result<Vec<LayoutWatchSnapshot>> {
    let mut snapshots = Vec::new();
    for id in ids {
        let node = tree.node(id)?;
        snapshots.push(LayoutWatchSnapshot {
            id,
            was_dirty: node.is_dirty(),
            size: node.size(),
        });
    }
    Ok(snapshots)
}

/// Readiness depends on committed geometry and visible ancestry, not another layout change.
pub(super) fn ready_visible(
    tree: &LayoutTree,
    positions: &rustc_hash::FxHashMap<ElementId, (f32, f32)>,
    ids: impl IntoIterator<Item = ElementId>,
) -> anyhow::Result<Vec<ElementId>> {
    let mut ready = Vec::new();
    for id in ids {
        let node = tree.node(id)?;
        if positions.contains_key(&id)
            && node
                .ancestors()
                .all(|ancestor| ancestor.is_visible() && !ancestor.is_dirty())
        {
            ready.push(id);
        }
    }
    Ok(ready)
}

pub(super) fn changed(
    tree: &LayoutTree,
    snapshots: Vec<LayoutWatchSnapshot>,
) -> anyhow::Result<Vec<ElementId>> {
    let mut changed = Vec::new();
    for snapshot in snapshots {
        let node = tree.node(snapshot.id)?;
        // A clean descendant can resize from new root available space. A dirty node counts only
        // when layout consumed its invalidation: unvisited display:none subtrees stay dirty.
        if (snapshot.was_dirty && !node.is_dirty()) || snapshot.size != node.size() {
            changed.push(snapshot.id);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use taffy::prelude::{AvailableSpace, Dimension, Size};

    #[test]
    fn detects_parent_extent_changes_with_a_clean_child_cache() {
        let mut tree = LayoutTree::new();
        let child = tree.new_leaf(Default::default()).unwrap();
        tree.set_taffy_style(
            child,
            taffy::Style {
                size: Size {
                    width: Dimension::percent(1.0),
                    height: Dimension::length(10.0),
                },
                ..Default::default()
            },
        )
        .unwrap();
        let root = tree.new_leaf(Default::default()).unwrap();
        tree.set_taffy_style(
            root,
            taffy::Style {
                size: Size {
                    width: Dimension::percent(1.0),
                    height: Dimension::length(20.0),
                },
                ..Default::default()
            },
        )
        .unwrap();
        tree.set_children(root, &[child]).unwrap();
        tree.compute_layout(
            root,
            Size {
                width: AvailableSpace::Definite(100.0),
                height: AvailableSpace::Definite(20.0),
            },
        )
        .unwrap();
        assert!(!tree.is_dirty(child).unwrap());
        let snapshots = capture(&tree, [child]).unwrap();

        tree.compute_layout(
            root,
            Size {
                width: AvailableSpace::Definite(200.0),
                height: AvailableSpace::Definite(20.0),
            },
        )
        .unwrap();

        assert_eq!(changed(&tree, snapshots).unwrap(), vec![child]);
        assert_eq!(tree.size(child).unwrap().0, 200.0);
    }

    #[test]
    fn does_not_dispatch_for_dirty_nodes_that_layout_did_not_process() {
        let mut tree = LayoutTree::new();
        let node = tree.new_leaf(Default::default()).unwrap();
        tree.mark_dirty(node).unwrap();
        let snapshots = capture(&tree, [node]).unwrap();

        // A display:none/unreachable subtree can remain dirty because Taffy did not visit it.
        // Reporting that as completed layout work makes persistent hooks request redraw forever.
        assert!(tree.is_dirty(node).unwrap());
        assert!(changed(&tree, snapshots).unwrap().is_empty());
    }

    #[test]
    fn dispatches_when_layout_consumes_a_dirty_node_without_resizing_it() {
        let mut tree = LayoutTree::new();
        let node = tree.new_leaf(Default::default()).unwrap();
        tree.compute_layout(
            node,
            Size {
                width: AvailableSpace::Definite(100.0),
                height: AvailableSpace::Definite(100.0),
            },
        )
        .unwrap();
        tree.mark_dirty(node).unwrap();
        let snapshots = capture(&tree, [node]).unwrap();

        tree.compute_layout(
            node,
            Size {
                width: AvailableSpace::Definite(100.0),
                height: AvailableSpace::Definite(100.0),
            },
        )
        .unwrap();

        assert!(!tree.is_dirty(node).unwrap());
        assert_eq!(changed(&tree, snapshots).unwrap(), vec![node]);
    }
    #[test]
    fn missing_layout_watch_does_not_fabricate_a_dirty_snapshot() {
        let mut tree = LayoutTree::new();
        let retired = tree.new_leaf(Default::default()).unwrap();
        tree.remove(retired).unwrap();
        for id in [retired, ElementId::new(u64::MAX)] {
            assert!(capture(&tree, [id]).is_err());
            assert!(ready_visible(&tree, &rustc_hash::FxHashMap::default(), [id]).is_err());
        }
    }

    #[test]
    fn missing_post_layout_watch_is_an_error_instead_of_a_size_change() {
        let mut tree = LayoutTree::new();
        let id = tree.new_leaf(Default::default()).unwrap();
        let snapshots = capture(&tree, [id]).unwrap();
        tree.remove(id).unwrap();
        assert!(changed(&tree, snapshots).is_err());
    }
    #[test]
    fn empty_watch_sets_are_valid_and_hidden_nodes_are_explicitly_filtered() {
        let mut tree = LayoutTree::new();
        let visible = tree.new_leaf(Default::default()).unwrap();
        let hidden = tree.new_leaf(Default::default()).unwrap();
        tree.set_taffy_style(
            hidden,
            taffy::Style {
                display: taffy::Display::None,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(capture(&tree, []).unwrap().is_empty());
        assert!(changed(&tree, vec![]).unwrap().is_empty());
        for id in [hidden, visible] {
            tree.compute_layout(
                id,
                Size {
                    width: AvailableSpace::Definite(100.0),
                    height: AvailableSpace::Definite(100.0),
                },
            )
            .unwrap();
        }
        let positions =
            rustc_hash::FxHashMap::from_iter([(hidden, (0.0, 0.0)), (visible, (0.0, 0.0))]);
        assert_eq!(
            ready_visible(&tree, &positions, [hidden, visible]).unwrap(),
            [visible]
        );
    }
}

#[cfg(test)]
mod ready_tests;
