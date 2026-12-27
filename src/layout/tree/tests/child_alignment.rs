use super::*;
use taffy::AlignSelf;
fn family(tree: &mut LayoutTree) -> (ElementId, ElementId, ElementId) {
    let root = tree.new_leaf(Style::default()).unwrap();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[parent]).unwrap();
    tree.set_children(parent, &[child]).unwrap();
    (root, parent, child)
}
#[test]
fn child_alignment_preserves_live_authored_changes_and_unrelated_style_fields() {
    let mut tree = LayoutTree::new();
    let (_, owner, child) = family(&mut tree);
    assert!(
        tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
            .unwrap()
    );
    let mut authored = tree.authored_taffy_style(child).unwrap();
    authored.align_self = Some(AlignSelf::STRETCH);
    authored.flex_grow = 2.;
    tree.set_taffy_style(child, authored).unwrap();
    assert_eq!(
        tree.node(child).unwrap().style().align_self,
        Some(AlignSelf::END)
    );
    assert_eq!(
        tree.authored_taffy_style(child).unwrap().align_self,
        Some(AlignSelf::STRETCH)
    );
    assert!(
        !tree
            .set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
            .unwrap()
    );
    assert!(tree.set_owned_child_alignments(owner, []).unwrap());
    assert_eq!(
        tree.node(child).unwrap().style().align_self,
        Some(AlignSelf::STRETCH)
    );
    assert_eq!(tree.node(child).unwrap().style().flex_grow, 2.);
}
#[test]
fn child_alignment_owner_precedence_survives_updates_and_clears_in_layers() {
    let mut tree = LayoutTree::new();
    let (root, parent, child) = family(&mut tree);
    tree.set_owned_child_alignments(root, [(child, Some(AlignSelf::END))])
        .unwrap();
    tree.set_owned_child_alignments(parent, [(child, Some(AlignSelf::START))])
        .unwrap();
    tree.set_owned_child_alignments(root, [(child, Some(AlignSelf::STRETCH))])
        .unwrap();
    assert_eq!(
        tree.node(child).unwrap().style().align_self,
        Some(AlignSelf::START)
    );
    tree.set_owned_child_alignments(parent, []).unwrap();
    assert_eq!(
        tree.node(child).unwrap().style().align_self,
        Some(AlignSelf::STRETCH)
    );
    tree.set_owned_child_alignments(root, []).unwrap();
    assert_eq!(tree.node(child).unwrap().style().align_self, None);
}
#[test]
fn child_alignment_invalid_replacements_are_atomic() {
    let mut tree = LayoutTree::new();
    let (root, owner, child) = family(&mut tree);
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    assert!(
        tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::START)), (root, None)])
            .is_err()
    );
    assert!(
        tree.set_owned_child_alignments(owner, [(child, None), (child, None)])
            .is_err()
    );
    assert_eq!(
        tree.node(child).unwrap().style().align_self,
        Some(AlignSelf::END)
    );
}
#[test]
fn child_alignment_reparenting_releases_the_previous_ancestor_rule_before_layout() {
    let mut tree = LayoutTree::new();
    let (root, owner, child) = family(&mut tree);
    let other = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[owner, other]).unwrap();
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    tree.set_children(other, &[child]).unwrap();
    tree.reconcile_child_alignments().unwrap();
    assert_eq!(tree.node(child).unwrap().style().align_self, None);
    assert!(tree.child_alignments.is_empty());
}
#[test]
fn child_alignment_removing_owners_or_targets_retires_their_rules() {
    let mut tree = LayoutTree::new();
    let (_, owner, child) = family(&mut tree);
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    tree.remove(owner).unwrap();
    assert_eq!(tree.node(child).unwrap().style().align_self, None);
    assert!(tree.child_alignments.is_empty());
    let owner = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(owner, &[child]).unwrap();
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    tree.remove(child).unwrap();
    assert!(tree.child_alignments.is_empty());
}
#[test]
fn child_alignment_candidate_rollback_does_not_leak_rules() {
    let mut tree = LayoutTree::new();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let (_, owner, child) = family(&mut tree);
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    tree.rollback_candidate_transaction(transaction).unwrap();
    assert!(tree.child_alignments.is_empty());
}

#[test]
fn child_alignment_candidate_preparation_cannot_publish_unrelated_committed_rule_cleanup() {
    let mut tree = LayoutTree::new();
    let (root, owner, child) = family(&mut tree);
    let other = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[owner, other]).unwrap();
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    tree.set_children(other, &[child]).unwrap();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let (_, candidate, candidate_child) = family(&mut tree);
    tree.set_owned_child_alignments(candidate, [(candidate_child, Some(AlignSelf::START))])
        .unwrap();
    assert_eq!(
        tree.node(child).unwrap().style().align_self,
        Some(AlignSelf::END),
        "candidate work must not modify committed styles"
    );
    tree.rollback_candidate_transaction(transaction).unwrap();
    tree.reconcile_child_alignments().unwrap();
    assert_eq!(tree.node(child).unwrap().style().align_self, None);
}
