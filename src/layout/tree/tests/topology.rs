use super::*;

#[test]
fn add_child_reparents_without_leaving_a_second_parent_reference() {
    let mut tree = LayoutTree::new();
    let first = tree.new_leaf(Style::default()).unwrap();
    let second = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(first, child).unwrap();
    tree.add_child(second, child).unwrap();
    assert!(tree.children(first).unwrap().is_empty());
    assert_eq!(tree.children(second).unwrap(), [child]);
    assert_eq!(tree.parent(child).unwrap(), Some(second));
}

#[test]
fn adding_the_same_child_again_preserves_one_relation() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(parent, child).unwrap();
    let generation = tree.structure_generation();
    tree.add_child(parent, child).unwrap();
    assert_eq!(tree.children(parent).unwrap(), [child]);
    assert_eq!(tree.structure_generation(), generation);
}

#[test]
fn duplicate_child_lists_are_rejected_without_changing_the_tree() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let first = tree.new_leaf(Style::default()).unwrap();
    let second = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(parent, &[first]).unwrap();
    let generation = tree.structure_generation();
    assert!(tree.set_children(parent, &[second, second]).is_err());
    assert_eq!(tree.children(parent).unwrap(), [first]);
    assert_eq!(tree.parent(second).unwrap(), None);
    assert_eq!(tree.structure_generation(), generation);
}

#[test]
fn removing_an_unrelated_child_reports_an_error_without_mutation() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    let unrelated = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(parent, child).unwrap();
    let generation = tree.structure_generation();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tree.remove_child(parent, unrelated)
    }));
    assert!(result.is_ok());
    assert!(result.unwrap().is_err());
    assert_eq!(tree.children(parent).unwrap(), [child]);
    assert_eq!(tree.structure_generation(), generation);
}

#[test]
fn cyclic_child_updates_are_rejected_before_mutation() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[child]).unwrap();
    let generation = tree.structure_generation();
    assert!(tree.set_children(child, &[root]).is_err());
    assert!(tree.set_children(root, &[root]).is_err());
    assert!(tree.add_child(child, root).is_err());
    assert_eq!(tree.children(root).unwrap(), [child]);
    assert!(tree.children(child).unwrap().is_empty());
    assert_eq!(tree.structure_generation(), generation);
}

#[test]
fn structure_generation_changes_only_for_layout_topology_mutations() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let first = tree.new_leaf(Style::default()).unwrap();
    let second = tree.new_leaf(Style::default()).unwrap();

    tree.set_children(parent, &[first, second]).unwrap();
    let mounted = tree.structure_generation();
    tree.set_children(parent, &[first, second]).unwrap();
    assert_eq!(tree.structure_generation(), mounted);

    tree.set_children(parent, &[second, first]).unwrap();
    assert_eq!(tree.structure_generation(), mounted.wrapping_add(1));
    tree.remove(first).unwrap();
    assert_eq!(tree.structure_generation(), mounted.wrapping_add(2));
}

#[test]
fn renderer_removal_batches_are_consumed_once_without_changing_liveness() {
    let mut tree = LayoutTree::new();
    let node = tree.new_leaf(Style::default()).unwrap();
    tree.remove(node).unwrap();
    assert!(!tree.has_node(node));

    assert_eq!(tree.take_removed_nodes(), vec![node]);
    assert!(!tree.has_node(node));
    assert!(tree.take_removed_nodes().is_empty());
}

#[test]
fn missing_children_are_rejected_before_reparenting_any_valid_child() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let other = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    let missing = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(other, child).unwrap();
    tree.remove(missing).unwrap();
    let generation = tree.structure_generation();
    assert!(tree.set_children(parent, &[child, missing]).is_err());
    assert!(tree.add_child(parent, missing).is_err());
    assert!(tree.add_child(missing, child).is_err());
    assert!(tree.set_children(missing, &[]).is_err());
    assert!(tree.remove_child(parent, missing).is_err());
    assert!(tree.set_taffy_style(missing, Default::default()).is_err());
    assert_eq!(tree.children(other).unwrap(), [child]);
    assert!(tree.children(parent).unwrap().is_empty());
    assert_eq!(tree.parent(child).unwrap(), Some(other));
    assert_eq!(tree.structure_generation(), generation);
}

#[test]
fn replacing_children_reparents_a_branch_and_detaches_the_previous_child() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let old = tree.new_leaf(Style::default()).unwrap();
    let other = tree.new_leaf(Style::default()).unwrap();
    let branch = tree.new_leaf(Style::default()).unwrap();
    let leaf = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(branch, &[leaf]).unwrap();
    tree.set_children(other, &[branch]).unwrap();
    tree.set_children(parent, &[old]).unwrap();
    tree.set_children(parent, &[branch]).unwrap();
    assert!(tree.children(other).unwrap().is_empty());
    assert_eq!(tree.parent(old).unwrap(), None);
    assert_eq!(
        tree.node(leaf)
            .unwrap()
            .ancestors()
            .map(LayoutNode::id)
            .collect::<Vec<_>>(),
        [leaf, branch, parent]
    );
    let generation = tree.structure_generation();
    assert!(tree.set_children(leaf, &[parent]).is_err());
    assert_eq!(tree.structure_generation(), generation);
    assert_eq!(tree.children(parent).unwrap(), [branch]);
}
