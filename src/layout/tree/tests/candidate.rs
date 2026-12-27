use super::*;

#[test]
fn candidate_rollback_removes_new_nodes_without_publishing_structure_changes() {
    let mut tree = LayoutTree::new();
    let committed = tree.new_leaf(Style::default()).unwrap();
    let generation = tree.structure_generation();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = tree.new_leaf(Style::default()).unwrap();
    let descendant = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(candidate, &[descendant]).unwrap();

    let created = tree.rollback_candidate_transaction(transaction).unwrap();

    assert_eq!(created, vec![candidate, descendant]);
    assert!(tree.has_node(committed));
    assert!(!tree.has_node(candidate));
    assert!(!tree.has_node(descendant));
    assert_eq!(tree.tree.total_node_count(), 1);
    assert_eq!(tree.structure_generation(), generation);
    assert!(tree.take_removed_nodes().is_empty());
}

#[test]
fn candidate_rollback_does_not_publish_candidate_removals() {
    let mut tree = LayoutTree::new();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = tree.new_leaf(Style::default()).unwrap();
    tree.remove(candidate).unwrap();
    assert!(!tree.has_node(candidate));

    tree.rollback_candidate_transaction(transaction).unwrap();

    assert!(!tree.has_node(candidate));
    assert!(tree.take_removed_nodes().is_empty());
}

#[test]
fn candidate_transaction_rejects_committed_tree_mutation_before_change() {
    let mut tree = LayoutTree::new();
    let committed_parent = tree.new_leaf(Style::default()).unwrap();
    let committed_child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(committed_parent, &[committed_child])
        .unwrap();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = tree.new_leaf(Style::default()).unwrap();

    assert!(tree.add_child(committed_parent, candidate).is_err());
    assert_eq!(
        tree.children(committed_parent).unwrap(),
        vec![committed_child]
    );
    assert_eq!(tree.parent(candidate).unwrap(), None);

    assert!(tree.set_children(candidate, &[committed_child]).is_err());
    assert_eq!(
        tree.children(committed_parent).unwrap(),
        vec![committed_child]
    );
    assert!(tree.children(candidate).unwrap().is_empty());

    assert!(tree.remove(committed_child).is_err());
    assert!(tree.has_node(committed_child));
    assert_eq!(
        tree.children(committed_parent).unwrap(),
        vec![committed_child]
    );

    tree.rollback_candidate_transaction(transaction).unwrap();
}

#[test]
fn candidate_child_commit_rejects_foreign_nodes_without_changing_the_host() {
    let mut tree = LayoutTree::new();
    let host = tree.new_leaf(Style::default()).unwrap();
    let old = tree.new_leaf(Style::default()).unwrap();
    let foreign = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(host, &[old]).unwrap();
    let committed_nodes = tree.tree.total_node_count();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = tree.new_leaf(Style::default()).unwrap();

    assert!(
        tree.commit_candidate_children(transaction, host, &[old], &[candidate, foreign])
            .is_err()
    );
    assert_eq!(tree.children(host).unwrap(), vec![old]);

    tree.rollback_candidate_transaction(transaction).unwrap();
    assert_eq!(tree.tree.total_node_count(), committed_nodes);
    assert_eq!(tree.children(host).unwrap(), vec![old]);
}

#[test]
fn candidate_child_commit_supports_mixed_replace_and_move_only_batches() {
    let mut tree = LayoutTree::new();
    let host = tree.new_leaf(Style::default()).unwrap();
    let first = tree.new_leaf(Style::default()).unwrap();
    let second = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(host, &[first, second]).unwrap();

    let replace = tree.begin_candidate_transaction().unwrap();
    let replacement = tree.new_leaf(Style::default()).unwrap();
    tree.commit_candidate_children(replace, host, &[first, second], &[replacement, second])
        .unwrap();
    assert_eq!(tree.children(host).unwrap(), vec![replacement, second]);
    assert_eq!(tree.parent(first).unwrap(), None);

    let move_only = tree.begin_candidate_transaction().unwrap();
    tree.commit_candidate_children(
        move_only,
        host,
        &[replacement, second],
        &[second, replacement],
    )
    .unwrap();
    assert_eq!(tree.children(host).unwrap(), vec![second, replacement]);
}

#[test]
fn candidate_child_commit_rejects_detached_candidate_orphans() {
    let mut tree = LayoutTree::new();
    let host = tree.new_leaf(Style::default()).unwrap();
    let old = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(host, &[old]).unwrap();
    let committed_nodes = tree.tree.total_node_count();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let replacement = tree.new_leaf(Style::default()).unwrap();
    let _orphan = tree.new_leaf(Style::default()).unwrap();

    assert!(
        tree.commit_candidate_children(transaction, host, &[old], &[replacement])
            .is_err()
    );
    assert_eq!(tree.children(host).unwrap(), vec![old]);

    tree.rollback_candidate_transaction(transaction).unwrap();
    assert_eq!(tree.tree.total_node_count(), committed_nodes);
}

#[test]
fn candidate_child_commit_accepts_a_deep_candidate_chain_without_recursive_ancestry_walks() {
    let mut tree = LayoutTree::new();
    let host = tree.new_leaf(Style::default()).unwrap();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let root = tree.new_leaf(Style::default()).unwrap();
    let mut parent = root;
    for _ in 0..2048 {
        let child = tree.new_leaf(Style::default()).unwrap();
        tree.set_children(parent, &[child]).unwrap();
        parent = child;
    }

    tree.commit_candidate_children(transaction, host, &[], &[root])
        .unwrap();

    assert_eq!(tree.children(host).unwrap(), vec![root]);
    assert_eq!(tree.tree.total_node_count(), 2050);
}

#[test]
fn a_retired_transaction_cannot_consume_the_current_candidate() {
    let mut tree = LayoutTree::new();
    let old = tree.begin_candidate_transaction().unwrap();
    tree.rollback_candidate_transaction(old).unwrap();
    let current = tree.begin_candidate_transaction().unwrap();
    let id = tree.new_leaf(Style::default()).unwrap();
    assert!(tree.rollback_candidate_transaction(old).is_err());
    assert_eq!(tree.candidate_nodes(current).unwrap(), [id]);
    tree.rollback_candidate_transaction(current).unwrap();
    assert!(!tree.has_node(id));
}
