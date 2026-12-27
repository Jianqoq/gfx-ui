use super::*;
use taffy::{AlignSelf, Dimension};

fn flex(tree: &LayoutTree, id: ElementId) -> (f32, f32, Dimension) {
    let style = tree.node(id).unwrap().style();
    (style.flex_grow, style.flex_shrink, style.flex_basis)
}

fn set_flex(tree: &mut LayoutTree, id: ElementId, grow: f32, shrink: f32, basis: Dimension) {
    let mut style = tree.authored_taffy_style(id).unwrap();
    style.flex_grow = grow;
    style.flex_shrink = shrink;
    style.flex_basis = basis;
    tree.set_taffy_style(id, style).unwrap();
}

#[test]
fn inflexible_descendants_restore_live_flex_and_preserve_other_projections() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    let peer = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(owner, &[child, peer]).unwrap();
    set_flex(&mut tree, child, 1., 2., Dimension::percent(0.5));
    set_flex(&mut tree, peer, 1., 1., Dimension::length(30.));
    let none = (0., 0., Dimension::auto());

    assert!(tree.set_owned_inflexible_children(owner, [child]).unwrap());
    assert!(!tree.set_owned_inflexible_children(owner, [child]).unwrap());
    tree.set_owned_child_sizes(owner, [(child, [96., 24.])])
        .unwrap();
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    set_flex(&mut tree, child, 3., 4., Dimension::length(42.));
    assert_eq!(flex(&tree, child), none);
    assert_eq!(flex(&tree, peer), (1., 1., Dimension::length(30.)));
    assert_eq!(tree.authored_taffy_style(child).unwrap().flex_grow, 3.);

    assert!(tree.set_owned_inflexible_children(owner, []).unwrap());
    assert_eq!(flex(&tree, child), (3., 4., Dimension::length(42.)));
    let projected = tree.node(child).unwrap().style();
    assert_eq!(projected.size.width, Dimension::length(96.));
    assert_eq!(projected.align_self, Some(AlignSelf::END));
}

#[test]
fn inflexible_selection_is_atomic_and_expires_with_the_owner_subtree() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let other = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[owner, other]).unwrap();
    tree.set_children(owner, &[child]).unwrap();
    set_flex(&mut tree, child, 1., 2., Dimension::percent(0.4));

    tree.set_owned_inflexible_children(root, [child]).unwrap();
    tree.set_owned_inflexible_children(owner, [child]).unwrap();
    assert!(
        tree.set_owned_inflexible_children(owner, [child, other])
            .is_err()
    );
    assert!(
        tree.set_owned_inflexible_children(owner, [child, child])
            .is_err()
    );
    assert_eq!(flex(&tree, child), (0., 0., Dimension::auto()));
    tree.set_children(other, &[child]).unwrap();
    tree.reconcile_child_styles().unwrap();
    assert_eq!(flex(&tree, child), (0., 0., Dimension::auto()));
    tree.remove(root).unwrap();
    assert_eq!(flex(&tree, child), (1., 2., Dimension::percent(0.4)));
    assert!(tree.inflexible_children.is_empty());
}
