use super::*;
use crate::{
    build::{BuildContext, Widget},
    elements::Rect,
    layout::StyleExt,
    macros::component,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
use taffy::{
    Display, FlexDirection, Position, Style as TaffyStyle,
    prelude::{Dimension, Size, TaffyMaxContent, auto, fr, length, line, percent},
};

fn new_node(tree: &mut LayoutTree, style: TaffyStyle, contained: bool) -> ElementId {
    let id = tree
        .new_leaf(Style {
            contain_inline_size: contained.into(),
            ..Style::default()
        })
        .unwrap();
    tree.set_taffy_style(id, style).unwrap();
    id
}

#[test]
fn inline_containment_preserves_empty_grid_tracks_and_lays_out_real_children() {
    let mut tree = LayoutTree::new();
    tree.disable_rounding();
    let mut root_style = TaffyStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        size: Size {
            width: Dimension::max_content(),
            height: auto(),
        },
        ..TaffyStyle::default()
    };
    let root = new_node(&mut tree, root_style.clone(), false);
    let header = new_node(
        &mut tree,
        TaffyStyle {
            display: Display::Grid,
            grid_template_columns: vec![fr(1.0), auto()],
            padding: taffy::Rect {
                left: length(16.0),
                right: length(16.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            gap: Size {
                width: length(4.0),
                height: length(0.0),
            },
            ..TaffyStyle::default()
        },
        true,
    );
    let headline = new_node(
        &mut tree,
        TaffyStyle {
            size: Size {
                width: length(160.0),
                height: length(20.0),
            },
            ..TaffyStyle::default()
        },
        false,
    );
    let action = new_node(
        &mut tree,
        TaffyStyle {
            grid_column: taffy::Line {
                start: line(2),
                end: auto(),
            },
            size: Size {
                width: length(40.0),
                height: length(28.0),
            },
            ..TaffyStyle::default()
        },
        false,
    );
    tree.set_children(root, &[header]).unwrap();
    tree.set_children(header, &[headline, action]).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.size(root).unwrap(), (36.0, 28.0));
    assert_eq!(tree.size(header).unwrap(), (36.0, 28.0));
    assert_eq!(tree.size(headline).unwrap(), (160.0, 20.0));
    assert_eq!(tree.size(action).unwrap(), (40.0, 28.0));
    assert_eq!(tree.children(header).unwrap(), [headline, action]);

    root_style.size.width = length(280.0);
    tree.set_taffy_style(root, root_style).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.size(header).unwrap(), (280.0, 28.0));
    assert!(tree.layout(action).unwrap().location.x > 200.0);
}

#[component(hierarchy:root { query { child } })]
struct ReactiveScene {
    #[child]
    root: Rect,
    #[child]
    query: Rect,
    #[child]
    child: Rect,
}

#[test]
fn reactive_containment_retires_its_source_and_invalidates_ancestor_intrinsics() {
    with_build_context(|ctx| {
        let mut scene = ReactiveScene::build(ctx).unwrap();
        let first = StateCell::new(false);
        let second = StateCell::new(true);
        scene
            .root
            .width(Dimension::max_content())
            .flex_direction(flex_column());
        scene
            .query
            .contain_inline_size(&first)
            .pad_left(px(10.0))
            .pad_right(px(10.0));
        scene.child.width(px(90.0)).height(px(30.0));
        let owner = scene.query.id();
        let id = scene.id();
        let frame = |scene: &mut ReactiveScene, ctx: &mut BuildContext| {
            settled_semantic_snapshot(scene, ctx, (360.0, 200.0)).unwrap();
            ctx.tree.size(id).unwrap()
        };
        assert_eq!(frame(scene.as_mut(), ctx), (110.0, 30.0));
        first.set(true);
        assert_eq!(frame(scene.as_mut(), ctx), (20.0, 30.0));

        scene.query.contain_inline_size(&second);
        first.set(false);
        assert_eq!(frame(scene.as_mut(), ctx), (20.0, 30.0));
        second.set(false);
        assert_eq!(frame(scene.as_mut(), ctx), (110.0, 30.0));
        assert_eq!(scene.query.id(), owner);
    });
}

#[test]
fn opting_in_does_not_change_other_nodes_rounding_or_out_of_flow_layout() {
    fn run(opt_in: bool) -> Vec<taffy::Layout> {
        let mut tree = LayoutTree::new();
        let root = new_node(
            &mut tree,
            TaffyStyle {
                position: Position::Relative,
                display: Display::Grid,
                grid_template_columns: vec![fr(1.0), fr(2.0)],
                size: Size {
                    width: length(203.5),
                    height: length(101.5),
                },
                ..TaffyStyle::default()
            },
            false,
        );
        let child_style = TaffyStyle {
            position: Position::Static,
            display: Display::Block,
            ..TaffyStyle::default()
        };
        let child = new_node(&mut tree, child_style.clone(), false);
        let absolute = new_node(
            &mut tree,
            TaffyStyle {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: percent(0.11),
                    top: length(3.8),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: percent(0.37),
                    height: length(21.1),
                },
                ..TaffyStyle::default()
            },
            false,
        );
        tree.set_children(root, &[child]).unwrap();
        tree.set_children(child, &[absolute]).unwrap();
        tree.compute_layout(root, Size::MAX_CONTENT).unwrap();

        // Enable the extension after the stock runner populated its caches and geometry.
        if opt_in {
            let detached = new_node(&mut tree, TaffyStyle::default(), true);
            tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
            tree.remove(detached).unwrap();
        }
        let mut layouts = Vec::new();
        for display in [Display::Block, Display::None, Display::Block] {
            let mut style = child_style.clone();
            style.display = display;
            tree.set_taffy_style(child, style).unwrap();
            tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
            layouts.extend([root, child, absolute].map(|id| *tree.layout(id).unwrap()));
        }
        layouts
    }
    let stock = run(false);
    assert!(stock[2].size.width > 0.0);
    assert_eq!(stock[5].size, Size::ZERO);
    assert_eq!(stock[2], stock[8]);
    assert_eq!(run(true), stock);
}
