use super::*;
use taffy::{AvailableSpace, Display, FlexWrap, Size, Style as TaffyStyle, prelude::length};

fn node(tree: &mut LayoutTree, style: TaffyStyle) -> ElementId {
    let id = tree.new_leaf(Default::default()).unwrap();
    tree.set_taffy_style(id, style).unwrap();
    id
}

fn fixed_box(width: f32) -> TaffyStyle {
    TaffyStyle {
        size: Size {
            width: length(width),
            height: length(20.0),
        },
        ..Default::default()
    }
}

#[test]
fn intrinsic_inline_queries_follow_subtree_content_and_keep_the_real_layout() {
    let mut tree = LayoutTree::new();
    let root = node(
        &mut tree,
        TaffyStyle {
            display: Display::Flex,
            flex_direction: taffy::FlexDirection::Column,
            size: Size {
                width: length(80.0),
                height: taffy::Dimension::auto(),
            },
            ..Default::default()
        },
    );
    let measured = node(
        &mut tree,
        TaffyStyle {
            display: Display::Flex,
            flex_wrap: FlexWrap::Wrap,
            gap: Size {
                width: length(5.0),
                height: length(5.0),
            },
            ..Default::default()
        },
    );
    let first = node(&mut tree, fixed_box(60.0));
    let second = node(&mut tree, fixed_box(40.0));
    tree.set_children(root, &[measured]).unwrap();
    tree.set_children(measured, &[first, second]).unwrap();
    let space = Size {
        width: AvailableSpace::Definite(80.0),
        height: AvailableSpace::MaxContent,
    };
    tree.compute_layout(root, space).unwrap();
    let actual = [
        *tree.layout(measured).unwrap(),
        *tree.layout(first).unwrap(),
        *tree.layout(second).unwrap(),
    ];
    assert_eq!(
        actual[0].size,
        Size {
            width: 80.0,
            height: 45.0
        }
    );
    assert_eq!(actual[2].location.y, 25.0);

    tree.track_intrinsic_inline_sizes(measured, true);
    tree.compute_layout(root, space).unwrap();
    assert_eq!(
        tree.node(measured).unwrap().intrinsic_inline_sizes(),
        Some(IntrinsicInlineSizes {
            min_content: 60.0,
            max_content: 105.0,
        })
    );
    assert_eq!(
        [measured, first, second].map(|id| *tree.layout(id).unwrap()),
        actual
    );

    tree.set_taffy_style(first, fixed_box(71.0)).unwrap();
    tree.compute_layout(root, space).unwrap();
    assert_eq!(
        tree.node(measured).unwrap().intrinsic_inline_sizes(),
        Some(IntrinsicInlineSizes {
            min_content: 71.0,
            max_content: 116.0,
        })
    );
    assert_eq!(tree.layout(second).unwrap().location.y, 25.0);

    tree.track_intrinsic_inline_sizes(measured, false);
    assert_eq!(tree.node(measured).unwrap().intrinsic_inline_sizes(), None);
}

#[test]
fn intrinsic_block_query_uses_committed_width_and_an_indefinite_height() {
    let mut tree = LayoutTree::new();
    let width = |width| TaffyStyle {
        display: Display::Flex,
        flex_direction: taffy::FlexDirection::Column,
        size: Size {
            width: length(width),
            height: length(160.0),
        },
        ..Default::default()
    };
    let root = node(&mut tree, width(120.0));
    let measured = node(
        &mut tree,
        TaffyStyle {
            display: Display::Flex,
            flex_wrap: FlexWrap::Wrap,
            align_items: taffy::AlignItems::START,
            size: Size {
                width: taffy::Dimension::auto(),
                height: length(100.0),
            },
            ..Default::default()
        },
    );
    let percent = node(
        &mut tree,
        TaffyStyle {
            display: Display::Block,
            size: Size {
                width: length(50.0),
                height: taffy::Dimension::percent(0.5),
            },
            ..Default::default()
        },
    );
    let box_style = |width, height| TaffyStyle {
        size: Size {
            width: length(width),
            height: length(height),
        },
        ..Default::default()
    };
    let content = node(&mut tree, box_style(36.0, 12.0));
    let sibling = node(&mut tree, box_style(45.0, 18.0));
    tree.set_children(percent, &[content]).unwrap();
    tree.set_children(measured, &[percent, sibling]).unwrap();
    tree.set_children(root, &[measured]).unwrap();
    tree.track_intrinsic_block_size(measured, true);
    let available = Size {
        width: AvailableSpace::Definite(120.0),
        height: AvailableSpace::Definite(160.0),
    };

    for (inline, height, expected) in [(120.0, 12.0, 18.0), (70.0, 12.0, 30.0), (70.0, 28.0, 46.0)]
    {
        tree.set_taffy_style(root, width(inline)).unwrap();
        tree.set_taffy_style(content, box_style(36.0, height))
            .unwrap();
        tree.compute_layout(root, available).unwrap();
        assert_eq!(
            tree.node(measured).unwrap().intrinsic_block_size(),
            Some(expected)
        );
        assert_eq!(tree.layout(measured).unwrap().size.height, 100.0);
        assert_eq!(tree.layout(percent).unwrap().size.height, 50.0);
    }
    // Retain a wider formatting basis without replacing the presentation layout.
    assert!(tree.track_intrinsic_block_size_at_width(measured, 120.0));
    tree.compute_layout(root, available).unwrap();
    assert_eq!(
        tree.node(measured).unwrap().intrinsic_block_size(),
        Some(28.0)
    );
    assert_eq!(tree.layout(measured).unwrap().size.width, 70.0);
    assert_eq!(tree.layout(percent).unwrap().size.height, 50.0);
    assert!(!tree.track_intrinsic_block_size_at_width(measured, 120.0));
    tree.set_taffy_style(content, box_style(36.0, 42.0))
        .unwrap();
    tree.compute_layout(root, available).unwrap();
    assert_eq!(
        tree.node(measured).unwrap().intrinsic_block_size(),
        Some(42.0)
    );
    assert!(tree.track_intrinsic_block_size(measured, true));
    tree.compute_layout(root, available).unwrap();
    assert_eq!(
        tree.node(measured).unwrap().intrinsic_block_size(),
        Some(60.0)
    );
    tree.track_intrinsic_block_size(measured, false);
    assert!(
        tree.node(measured)
            .unwrap()
            .intrinsic_block_size()
            .is_none()
    );
}

#[test]
fn an_indefinite_child_block_basis_releases_live_percentage_declarations() {
    let mut tree = LayoutTree::new();
    let root = node(
        &mut tree,
        TaffyStyle {
            display: Display::Flex,
            align_items: taffy::AlignItems::START,
            size: Size {
                width: length(80.0),
                height: length(100.0),
            },
            ..Default::default()
        },
    );
    let percentage = |factor| TaffyStyle {
        display: Display::Block,
        size: Size {
            width: length(36.0),
            height: taffy::Dimension::percent(factor),
        },
        min_size: Size {
            width: taffy::LengthPercentageAuto::auto(),
            height: taffy::LengthPercentageAuto::percent(0.25),
        },
        ..Default::default()
    };
    let child = node(&mut tree, percentage(0.5));
    let leaf = node(&mut tree, fixed_box(36.0));
    tree.set_children(child, &[leaf]).unwrap();
    tree.set_children(root, &[child]).unwrap();
    let available = Size {
        width: AvailableSpace::Definite(80.0),
        height: AvailableSpace::Definite(100.0),
    };
    for (indefinite, declared, expected) in [
        (false, 0.5, 50.0),
        (true, 0.5, 20.0),
        (true, 0.75, 20.0),
        (false, 0.75, 75.0),
    ] {
        tree.set_indefinite_child_block_basis(root, indefinite);
        tree.set_taffy_style(child, percentage(declared)).unwrap();
        tree.compute_layout(root, available).unwrap();
        assert_eq!(tree.layout(child).unwrap().size.height, expected);
        assert_eq!(
            tree.taffy_style(child).unwrap().size.height,
            percentage(declared).size.height
        );
        assert_eq!(tree.layout(root).unwrap().size.height, 100.0);
    }
}
