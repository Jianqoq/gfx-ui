use super::*;
use taffy::{
    AvailableSpace, Dimension, Direction, Display, LengthPercentageAuto, Point, Position, Size,
};

fn rect(tree: &mut LayoutTree, display: Display, width: Dimension, height: f32) -> ElementId {
    let id = tree.new_leaf(Style::default()).unwrap();
    tree.set_taffy_style(
        id,
        taffy::Style {
            display,
            size: Size {
                width,
                height: Dimension::length(height),
            },
            ..Default::default()
        },
    )
    .unwrap();
    id
}

fn frame(tree: &mut LayoutTree, root: ElementId) {
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(120.0),
            height: AvailableSpace::MaxContent,
        },
    )
    .unwrap();
}

#[test]
fn mixed_blocks_group_inline_runs_without_changing_native_ancestry() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let mut root_style = taffy::Style {
        display: Display::FlowRoot,
        size: Size {
            width: Dimension::length(120.0),
            height: Dimension::auto(),
        },
        position: Position::Relative,
        ..Default::default()
    };
    tree.set_taffy_style(root, root_style.clone()).unwrap();
    let first = rect(&mut tree, Display::Flex, Dimension::length(60.0), 20.0);
    let second = rect(&mut tree, Display::Flex, Dimension::length(50.0), 20.0);
    let mut second_style = tree.taffy_style(second).unwrap().clone();
    second_style.flex_grow = 1.0;
    second_style.flex_basis = Dimension::length(40.0);
    tree.set_taffy_style(second, second_style).unwrap();
    let absolute = rect(&mut tree, Display::Flex, Dimension::length(220.0), 70.0);
    let mut overlay = tree.taffy_style(absolute).unwrap().clone();
    overlay.position = Position::Absolute;
    overlay.inset.left = LengthPercentageAuto::length(4.0);
    overlay.inset.top = LengthPercentageAuto::length(6.0);
    tree.set_taffy_style(absolute, overlay).unwrap();
    let block = rect(&mut tree, Display::Block, Dimension::percent(0.5), 22.0);
    let third = rect(&mut tree, Display::Flex, Dimension::length(70.0), 20.0);
    let fourth = rect(&mut tree, Display::Flex, Dimension::length(75.0), 20.0);
    let children = [first, absolute, second, block, third, fourth];
    tree.set_children(root, &children).unwrap();
    let generation = tree.structure_generation();
    tree.track_intrinsic_inline_sizes(root, true);
    let policy = BlockInlineLayout {
        wrap: false,
        minimum_run_height: 20.0,
    };
    tree.set_block_inline_layout(root, Some(policy)).unwrap();
    frame(&mut tree, root);
    let location = |tree: &LayoutTree, id| tree.node(id).unwrap().location_in_parent();
    let point = |x, y| Point { x, y };
    assert_eq!(tree.children(root).unwrap(), children);
    assert!(
        children
            .iter()
            .all(|&child| tree.parent(child).unwrap() == Some(root))
    );
    assert_eq!(tree.node_count(), children.len() + 1);
    assert_eq!(tree.structure_generation(), generation);
    assert_eq!(tree.size(root).unwrap(), (120.0, 62.0));
    assert_eq!(tree.size(block).unwrap().0, 60.0);
    assert_eq!(tree.size(second).unwrap().0, 50.0);
    assert_eq!(location(&tree, second), point(60.0, 0.0));
    assert_eq!(location(&tree, block), point(0.0, 20.0));
    assert_eq!(location(&tree, fourth), point(70.0, 42.0));
    assert_eq!(tree.size(fourth).unwrap().0, 75.0);
    assert_eq!(location(&tree, absolute), point(4.0, 6.0));
    assert_eq!(
        tree.node(root)
            .unwrap()
            .intrinsic_inline_sizes()
            .unwrap()
            .max_content,
        145.0
    );

    root_style.direction = Direction::Rtl;
    tree.set_taffy_style(root, root_style).unwrap();
    tree.set_block_inline_layout(
        root,
        Some(BlockInlineLayout {
            wrap: true,
            ..policy
        }),
    )
    .unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 82.0));
    assert_eq!(location(&tree, first), point(60.0, 0.0));
    assert_eq!(location(&tree, second), point(10.0, 0.0));
    assert_eq!(location(&tree, block), point(60.0, 20.0));
    assert_eq!(location(&tree, fourth), point(45.0, 62.0));

    let mut resize = tree.taffy_style(third).unwrap().clone();
    resize.size.width = Dimension::length(45.0);
    tree.set_taffy_style(third, resize).unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 62.0));
    assert_eq!(location(&tree, fourth), point(0.0, 42.0));
    assert_eq!(tree.structure_generation(), generation);

    tree.set_block_inline_layout(root, None).unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.children(root).unwrap(), children);
    assert_eq!(tree.structure_generation(), generation);
    assert_eq!(tree.size(root).unwrap(), (120.0, 102.0));
}

#[test]
fn removing_or_hiding_children_reconciles_anonymous_rows() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    tree.set_taffy_style(
        root,
        taffy::Style {
            display: Display::Block,
            size: Size {
                width: Dimension::length(120.0),
                height: Dimension::auto(),
            },
            ..Default::default()
        },
    )
    .unwrap();
    let lead = rect(&mut tree, Display::Flex, Dimension::length(40.0), 20.0);
    let block = rect(&mut tree, Display::Block, Dimension::length(90.0), 17.0);
    let trail = rect(&mut tree, Display::Flex, Dimension::length(35.0), 20.0);
    tree.set_children(root, &[lead, block, trail]).unwrap();
    tree.set_block_inline_layout(
        root,
        Some(BlockInlineLayout {
            wrap: true,
            minimum_run_height: 20.0,
        }),
    )
    .unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 57.0));

    let original = tree.taffy_style(block).unwrap().clone();
    tree.set_taffy_style(
        block,
        taffy::Style {
            display: Display::None,
            ..original.clone()
        },
    )
    .unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 20.0));
    assert_eq!(
        tree.node(trail).unwrap().location_in_parent(),
        Point { x: 40.0, y: 0.0 }
    );
    assert_eq!(tree.children(root).unwrap(), [lead, block, trail]);

    tree.set_taffy_style(block, original).unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 57.0));
    tree.remove(lead).unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 37.0));
    assert_eq!(tree.children(root).unwrap(), [block, trail]);
    assert_eq!(
        tree.node(trail).unwrap().location_in_parent(),
        Point { x: 0.0, y: 17.0 }
    );

    tree.remove(trail).unwrap();
    frame(&mut tree, root);
    assert_eq!(tree.size(root).unwrap(), (120.0, 17.0));
    assert_eq!(tree.children(root).unwrap(), [block]);
    assert_eq!(tree.node_count(), 2);
}
