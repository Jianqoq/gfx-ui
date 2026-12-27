use super::*;

#[test]
fn native_layout_order_preserves_authored_lists_across_reparent_add_detach_and_retirement() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.0);
    let other = leaf(&mut tree, 90.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    let c = leaf(&mut tree, 30.0);
    tree.set_children(root, &[a, b, c]).unwrap();
    tree.set_layout_order(b, -1).unwrap();
    tree.set_children(other, &[c, b]).unwrap();
    assert_eq!(tree.children(root).unwrap(), [a]);
    assert_eq!(tree.children(other).unwrap(), [c, b]);
    tree.compute_layout(other, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, b), x(&tree, c)), (0.0, 30.0));
    tree.remove_child(other, b).unwrap();
    assert_eq!(tree.children(other).unwrap(), [c]);
    tree.add_child(root, b).unwrap();
    assert_eq!(tree.children(root).unwrap(), [a, b]);
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b)), (30.0, 0.0));
    tree.remove(b).unwrap();
    assert!(tree.layout_order(b).is_err());
    assert!(tree.set_layout_order(b, 2).is_err());
    assert_eq!(tree.children(root).unwrap(), [a]);
    tree.set_layout_order(c, -2).unwrap();
    tree.remove(other).unwrap();
    assert_eq!(tree.parent(c).unwrap(), None);
    tree.add_child(root, c).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, c)), (30.0, 0.0));
    assert_eq!(tree.children(root).unwrap(), [a, c]);
}

#[test]
fn native_layout_order_retains_cached_layout_when_authored_topology_is_unchanged() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 60.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    tree.set_children(root, &[a, b]).unwrap();
    tree.set_layout_order(b, -1).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    let topology = tree.structure_generation();
    tree.set_children(root, &[a, b]).unwrap();
    tree.add_child(root, b).unwrap();
    assert!(!tree.is_dirty(root).unwrap());
    assert_eq!(tree.structure_generation(), topology);
    assert_eq!(tree.children(root).unwrap(), [a, b]);
}

#[test]
fn native_layout_order_candidate_commit_uses_authored_order_and_rejects_foreign_changes() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    tree.set_children(root, &[a, b]).unwrap();
    tree.set_layout_order(b, -1).unwrap();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = leaf(&mut tree, 10.0);
    tree.set_layout_order(candidate, -2).unwrap();
    assert!(tree.set_layout_order(b, 3).is_err());
    assert_eq!(tree.layout_order(b).unwrap(), -1);
    tree.commit_candidate_children(transaction, root, &[a, b], &[a, candidate, b])
        .unwrap();
    assert_eq!(tree.children(root).unwrap(), [a, candidate, b]);
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (x(&tree, a), x(&tree, candidate), x(&tree, b)),
        (40.0, 0.0, 10.0)
    );
}

#[test]
fn native_layout_order_candidate_rollback_preserves_committed_projection_and_revision() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 60.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    tree.set_children(root, &[a, b]).unwrap();
    tree.set_layout_order(b, -1).unwrap();
    let topology = tree.structure_generation();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = leaf(&mut tree, 20.0);
    let child = leaf(&mut tree, 10.0);
    let sibling = leaf(&mut tree, 10.0);
    tree.set_layout_order(sibling, -2).unwrap();
    tree.set_children(candidate, &[child, sibling]).unwrap();
    tree.rollback_candidate_transaction(transaction).unwrap();
    assert!(!tree.has_node(candidate) && !tree.has_node(child) && !tree.has_node(sibling));
    assert_eq!(tree.structure_generation(), topology);
    assert_eq!(tree.children(root).unwrap(), [a, b]);
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b)), (30.0, 0.0));
}
