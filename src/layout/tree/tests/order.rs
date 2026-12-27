use super::*;
use taffy::{Dimension, Size, prelude::TaffyMaxContent};

fn leaf(tree: &mut LayoutTree, width: f32) -> ElementId {
    let mut style = Style::default();
    style.width.set_value(Dimension::length(width));
    style.height.set_value(Dimension::length(10.0));
    tree.new_leaf(style).unwrap()
}
fn x(tree: &LayoutTree, id: ElementId) -> f32 {
    tree.layout(id).unwrap().location.x
}

#[test]
fn native_layout_order_changes_placement_without_changing_authored_children_or_ancestry() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    let c = leaf(&mut tree, 30.0);
    tree.set_children(root, &[a, b, c]).unwrap();
    let topology = tree.structure_generation();
    tree.set_layout_order(b, -1).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b), x(&tree, c)), (30.0, 0.0, 60.0));
    assert_eq!(tree.children(root).unwrap(), [a, b, c]);
    assert_eq!(tree.parent(b).unwrap(), Some(root));
    assert_eq!(tree.structure_generation(), topology);
    assert!(!tree.is_dirty(root).unwrap());
    tree.set_layout_order(b, -1).unwrap();
    assert!(
        !tree.is_dirty(root).unwrap(),
        "unchanged order must retain the computed layout"
    );
    tree.set_layout_order(b, 0).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b), x(&tree, c)), (0.0, 30.0, 60.0));
    assert_eq!(tree.children(root).unwrap(), [a, b, c]);
}

mod bindings;
mod topology;

#[test]
fn native_layout_order_is_stable_for_ties_and_integer_extremes() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    let c = leaf(&mut tree, 30.0);
    tree.set_layout_order(a, i32::MAX).unwrap();
    tree.set_layout_order(b, i32::MIN).unwrap();
    tree.set_layout_order(c, i32::MAX).unwrap();
    tree.set_children(root, &[a, b, c]).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b), x(&tree, c)), (30.0, 0.0, 60.0));
    tree.set_children(root, &[c, a, b]).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b), x(&tree, c)), (60.0, 0.0, 30.0));
    assert_eq!(tree.children(root).unwrap(), [c, a, b]);
}

#[test]
fn native_layout_order_participates_in_real_flex_line_breaking() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 60.0);
    tree.set_taffy_style(
        root,
        taffy::Style {
            size: Size {
                width: Dimension::length(60.0),
                height: Dimension::auto(),
            },
            flex_wrap: taffy::FlexWrap::Wrap,
            ..Default::default()
        },
    )
    .unwrap();
    let a = leaf(&mut tree, 40.0);
    let b = leaf(&mut tree, 30.0);
    let c = leaf(&mut tree, 20.0);
    tree.set_children(root, &[a, b, c]).unwrap();
    tree.set_layout_order(b, -1).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    let position = |id| {
        let p = tree.layout(id).unwrap().location;
        (p.x, p.y)
    };
    assert_eq!(
        (position(a), position(b), position(c)),
        ((0.0, 10.0), (0.0, 0.0), (40.0, 10.0))
    );
    assert_eq!(tree.children(root).unwrap(), [a, b, c]);
}

#[test]
fn native_layout_order_applies_to_grid_auto_placement_and_retires_on_block_display() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.0);
    let a = leaf(&mut tree, 30.0);
    let b = leaf(&mut tree, 30.0);
    let c = leaf(&mut tree, 30.0);
    tree.set_children(root, &[a, b, c]).unwrap();
    tree.set_layout_order(b, -1).unwrap();
    let grid = taffy::Style {
        display: taffy::Display::Grid,
        size: Size {
            width: Dimension::length(90.0),
            height: Dimension::auto(),
        },
        grid_template_columns: vec![taffy::prelude::length(30.0); 3],
        ..Default::default()
    };
    tree.set_taffy_style(root, grid.clone()).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b), x(&tree, c)), (30.0, 0.0, 60.0));
    let mut block = grid.clone();
    block.display = taffy::Display::Block;
    tree.set_taffy_style(root, block).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.layout(a).unwrap().location.y, 0.0);
    assert_eq!(tree.layout(b).unwrap().location.y, 10.0);
    assert_eq!(tree.layout(c).unwrap().location.y, 20.0);
    assert_eq!(tree.children(root).unwrap(), [a, b, c]);
    tree.set_taffy_style(root, grid).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!((x(&tree, a), x(&tree, b), x(&tree, c)), (30.0, 0.0, 60.0));
}

mod generated;
