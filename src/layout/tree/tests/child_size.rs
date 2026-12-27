use super::*;
use taffy::{AlignSelf, Dimension, Size};

fn fixed(width: f32, height: f32) -> Size<Dimension> {
    Size {
        width: Dimension::length(width),
        height: Dimension::length(height),
    }
}

#[test]
fn owned_size_overlays_leave_dimensions_live_and_alignment_independent() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(owner, &[child]).unwrap();
    assert!(
        tree.set_owned_child_sizes(owner, [(child, [24., 24.])])
            .unwrap()
    );
    tree.set_owned_child_alignments(owner, [(child, Some(AlignSelf::END))])
        .unwrap();
    let mut authored = tree.authored_taffy_style(child).unwrap();
    authored.size = fixed(20., 18.);
    authored.flex_grow = 2.;
    tree.set_taffy_style(child, authored).unwrap();
    let effective = tree.node(child).unwrap().style();
    assert_eq!(effective.size, fixed(24., 24.));
    assert_eq!(effective.align_self, Some(AlignSelf::END));
    assert_eq!(effective.flex_grow, 2.);
    assert_eq!(
        tree.authored_taffy_style(child).unwrap().size,
        fixed(20., 18.)
    );
    assert!(
        !tree
            .set_owned_child_sizes(owner, [(child, [24., 24.])])
            .unwrap()
    );
    assert!(tree.set_owned_child_sizes(owner, []).unwrap());
    let effective = tree.node(child).unwrap().style();
    assert_eq!(effective.size, fixed(20., 18.));
    assert_eq!(effective.align_self, Some(AlignSelf::END));
}

#[test]
fn owned_size_replacements_validate_and_retire_with_ancestry() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    let other = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[owner, other]).unwrap();
    tree.set_children(owner, &[child]).unwrap();
    let authored = tree.authored_taffy_style(child).unwrap().size;
    tree.set_owned_child_sizes(root, [(child, [28., 20.])])
        .unwrap();
    tree.set_owned_child_sizes(owner, [(child, [24., 24.])])
        .unwrap();
    tree.set_owned_child_sizes(root, [(child, [30., 22.])])
        .unwrap();
    assert!(
        tree.set_owned_child_sizes(owner, [(child, [f32::NAN, 16.])])
            .is_err()
    );
    assert!(
        tree.set_owned_child_sizes(owner, [(other, [18., 18.])])
            .is_err()
    );
    assert_eq!(tree.node(child).unwrap().style().size, fixed(24., 24.));
    tree.set_children(other, &[child]).unwrap();
    tree.reconcile_child_styles().unwrap();
    assert_eq!(tree.node(child).unwrap().style().size, fixed(30., 22.));
    tree.remove(root).unwrap();
    assert_eq!(tree.node(child).unwrap().style().size, authored);
    assert!(tree.child_sizes.is_empty());
}
