use super::*;
use rustc_hash::FxHashMap;
use taffy::{AvailableSpace, Size, Style};

#[test]
fn stable_visible_layout_is_ready_without_dirty_or_size_changes() {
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
    assert!(!tree.is_dirty(node).unwrap());
    let positions = FxHashMap::from_iter([(node, (0.0, 0.0))]);
    assert_eq!(ready_visible(&tree, &positions, [node]).unwrap(), [node]);
}

#[test]
fn hidden_ancestor_and_unpublished_geometry_keep_owner_unready() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Default::default()).unwrap();
    tree.set_taffy_style(
        parent,
        Style {
            display: taffy::Display::None,
            ..Style::default()
        },
    )
    .unwrap();
    let child = tree.new_leaf(Default::default()).unwrap();
    tree.set_children(parent, &[child]).unwrap();
    let positions = FxHashMap::from_iter([(child, (0.0, 0.0))]);
    assert!(
        ready_visible(&tree, &positions, [child])
            .unwrap()
            .is_empty()
    );
    tree.set_taffy_style(parent, Style::default()).unwrap();
    assert!(
        ready_visible(&tree, &positions, [child])
            .unwrap()
            .is_empty()
    );
    tree.compute_layout(
        parent,
        Size {
            width: AvailableSpace::Definite(100.0),
            height: AvailableSpace::Definite(100.0),
        },
    )
    .unwrap();
    assert_eq!(ready_visible(&tree, &positions, [child]).unwrap(), [child]);
    assert!(
        ready_visible(&tree, &FxHashMap::default(), [child])
            .unwrap()
            .is_empty()
    );
}

#[test]
fn stale_visible_registration_remains_an_ownership_error() {
    let tree = LayoutTree::new();
    assert!(ready_visible(&tree, &FxHashMap::default(), [ElementId::new(99)]).is_err());
}
