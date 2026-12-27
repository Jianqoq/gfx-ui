use super::*;
use taffy::{AvailableSpace, Dimension, LengthPercentageAuto, Position, Size};

#[test]
fn widgets_default_to_relative_positioning_and_honor_insets() {
    let mut tree = LayoutTree::new();
    let mut root_style = Style::default();
    root_style.width.set_value(Dimension::length(300.0));
    root_style.height.set_value(Dimension::length(200.0));
    let root = tree.new_leaf(root_style).unwrap();
    let mut child_style = Style::default();
    assert_eq!(child_style.position.get(), Position::Relative);
    child_style.width.set_value(Dimension::length(40.0));
    child_style.height.set_value(Dimension::length(20.0));
    child_style
        .inset_left
        .set_value(LengthPercentageAuto::length(17.0));
    child_style
        .inset_top
        .set_value(LengthPercentageAuto::length(13.0));
    let child = tree.new_leaf(child_style).unwrap();
    tree.add_child(root, child).unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(300.0),
            height: AvailableSpace::Definite(200.0),
        },
    )
    .unwrap();
    let layout = tree.layout(child).unwrap();
    assert_eq!((layout.location.x, layout.location.y), (17.0, 13.0));
}

#[test]
fn absolute_children_resolve_percentages_against_their_widget_parent() {
    let mut tree = LayoutTree::new();
    let mut root_style = Style::default();
    root_style.width.set_value(Dimension::length(300.0));
    root_style.height.set_value(Dimension::length(200.0));
    let root = tree.new_leaf(root_style).unwrap();
    let mut parent_style = Style::default();
    parent_style.width.set_value(Dimension::length(100.0));
    parent_style.height.set_value(Dimension::length(80.0));
    let parent = tree.new_leaf(parent_style).unwrap();
    let mut popup_style = Style::default();
    popup_style.position.set_value(Position::Absolute);
    popup_style.width.set_value(Dimension::percent(1.0));
    popup_style.height.set_value(Dimension::percent(1.0));
    popup_style
        .inset_left
        .set_value(LengthPercentageAuto::length(0.0));
    popup_style
        .inset_top
        .set_value(LengthPercentageAuto::length(0.0));
    let popup = tree.new_leaf(popup_style).unwrap();
    tree.add_child(root, parent).unwrap();
    tree.add_child(parent, popup).unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(300.0),
            height: AvailableSpace::Definite(200.0),
        },
    )
    .unwrap();
    assert_eq!(tree.size(popup).unwrap(), (100.0, 80.0));
}

#[test]
fn hoisted_positions_share_one_scene_and_layout_basis_across_nested_wrappers() {
    use crate::{
        build::Widget,
        elements::Rect,
        hit_test::result::BoxHitTestResult,
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
    };

    #[component(hierarchy:viewport {panel {wrapper {nested {target}}} projection})]
    struct Scene {
        #[child]
        viewport: Rect,
        #[child]
        panel: Rect,
        #[child]
        wrapper: Rect,
        #[child]
        nested: Rect,
        #[child]
        target: Rect,
        #[child]
        projection: Rect,
    }

    let mut mismatches = Vec::new();
    for projected in [false, true] {
        with_build_context(|ctx| {
            let mut scene = Scene::build(ctx).unwrap();
            scene
                .viewport
                .width(px(460.))
                .height(px(260.))
                .flex_direction(flex_column())
                .align_items(align_start());
            scene
                .panel
                .width(px(240.))
                .height(px(100.))
                .margin_left(px(46.))
                .margin_top(px(32.));
            scene
                .wrapper
                .width(px(128.))
                .height(px(54.))
                .margin_left(px(24.))
                .margin_top(px(18.));
            scene
                .nested
                .position(Position::Static)
                .width(px(52.))
                .height(px(36.))
                .margin_left(px(13.))
                .margin_top(px(9.));
            scene
                .target
                .width(px(14.))
                .height(px(12.))
                .inset_left(px(32.))
                .inset_top(px(16.))
                .automation_id("target");
            scene
                .projection
                .width(px(0.))
                .height(px(0.))
                .contain_inline_size(projected);

            let id = scene.target.id();
            let geometry = scene.target.geometry_handle(ctx).unwrap();
            let scroll_geometry = geometry.layout_reader(ctx.tree).unwrap();
            for (target_position, wrapper_position, (x, y)) in [
                (Position::Absolute, Position::Static, (78., 48.)),
                (Position::Absolute, Position::Relative, (102., 66.)),
                (Position::Fixed, Position::Relative, (32., 16.)),
                (Position::Absolute, Position::Static, (78., 48.)),
            ] {
                scene.wrapper.position(wrapper_position);
                scene.target.position(target_position);
                let snapshot =
                    settled_semantic_snapshot(scene.as_mut(), ctx, (460., 260.)).unwrap();
                let semantic = snapshot
                    .unique_node_by_automation_id("target")
                    .unwrap()
                    .bounds;
                let surface = scene.target.get_base().world_bounds();
                let layout = scroll_geometry.get().unwrap().bounds;
                let mut hits = BoxHitTestResult::new();
                scene
                    .hit_test(&mut hits, (x as f32 + 7., y as f32 + 6.), None)
                    .unwrap();
                let hit = hits.entries().iter().any(|entry| entry.target == id);
                if (surface.x0, surface.y0) != (x, y)
                    || (layout.x0, layout.y0) != (x, y)
                    || (f64::from(semantic.x), f64::from(semantic.y)) != (x, y)
                    || !hit
                {
                    mismatches.push(format!("{projected} {target_position:?} {wrapper_position:?}: scene {surface:?}, layout {layout:?}, semantics {semantic:?}, hit {hit}, expected ({x}, {y})"));
                }
                assert_eq!(ctx.tree.parent(id).unwrap(), Some(scene.nested.id()));
            }
        });
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn positioned_descendant_reads_stop_at_their_physical_window_root() {
    use crate::{
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
    };

    #[component(hierarchy:root {owner {surface {wrapper {target}}}})]
    struct Scene {
        #[child]
        root: Rect,
        #[child]
        owner: Rect,
        #[child]
        #[portal]
        surface: Rect,
        #[child]
        wrapper: Rect,
        #[child]
        target: Rect,
    }

    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene.root.width(px(340.)).height(px(240.));
        scene
            .owner
            .position(absolute())
            .inset_left(px(35.))
            .inset_top(px(45.))
            .width(px(140.))
            .height(px(114.));
        scene
            .surface
            .position(absolute())
            .inset_left(px(12.))
            .inset_top(px(9.))
            .width(px(100.))
            .height(px(82.));
        scene
            .wrapper
            .position(Position::Static)
            .margin_left(px(18.))
            .margin_top(px(14.))
            .width(px(62.))
            .height(px(44.));
        scene
            .target
            .inset_left(px(7.))
            .inset_top(px(5.))
            .width(px(10.))
            .height(px(8.))
            .automation_id("target");

        let target = scene.target.id();
        let geometry = scene.target.geometry_handle(ctx).unwrap();
        let layout = geometry.layout_reader(ctx.tree).unwrap();
        for (independent, position, expected) in [
            (false, Position::Absolute, (54., 59.)),
            (true, Position::Absolute, (19., 14.)),
            (true, Position::Fixed, (7., 5.)),
            (false, Position::Fixed, (7., 5.)),
        ] {
            ctx.set_window_layout_root(scene.surface.as_ref(), independent)
                .unwrap();
            scene.target.position(position);
            let snapshot = settled_semantic_snapshot(scene.as_mut(), ctx, (340., 240.)).unwrap();
            let bounds = snapshot
                .unique_node_by_automation_id("target")
                .unwrap()
                .bounds;
            assert_eq!((f64::from(bounds.x), f64::from(bounds.y)), expected);
            let read = layout.get().unwrap();
            assert_eq!((read.bounds.x0, read.bounds.y0), expected);
            assert_eq!(
                read.root,
                if independent {
                    scene.surface.id()
                } else {
                    scene.root.id()
                }
            );
            assert_eq!(ctx.tree.parent(target).unwrap(), Some(scene.wrapper.id()));
        }
    });
}

#[test]
fn positioned_subtrees_follow_their_containing_block_ancestry() {
    use taffy::{Overflow, Point};

    let mut tree = LayoutTree::new();
    let mut new_node = |position, overflow| {
        let id = tree.new_leaf(Style::default()).unwrap();
        let mut style = tree.node(id).unwrap().style().clone();
        style.position = position;
        style.overflow = Point {
            x: overflow,
            y: overflow,
        };
        tree.set_taffy_style(id, style).unwrap();
        id
    };

    let viewport = new_node(Position::Static, Overflow::Visible);
    let outer = new_node(Position::Relative, Overflow::Hidden);
    let middle = new_node(Position::Static, Overflow::Hidden);
    let inner = new_node(Position::Static, Overflow::Hidden);
    let regular = new_node(Position::Static, Overflow::Visible);
    let absolute = new_node(Position::Absolute, Overflow::Visible);
    let absolute_child = new_node(Position::Relative, Overflow::Visible);
    let fixed = new_node(Position::Fixed, Overflow::Visible);

    for (parent, child) in [
        (viewport, outer),
        (outer, middle),
        (middle, inner),
        (inner, regular),
        (inner, absolute),
        (absolute, absolute_child),
        (absolute_child, fixed),
    ] {
        tree.add_child(parent, child).unwrap();
    }

    // Overflow ownership follows the coordinate ancestry of each subtree. Changing
    // containment must not reparent the native nodes or break their event ancestry.
    let clip_owners = |tree: &LayoutTree, node| {
        std::iter::successors(tree.node(node).unwrap().positioning_parent(), |node| {
            node.positioning_parent()
        })
        .filter(|node| node.style().overflow.x == Overflow::Hidden)
        .map(|node| node.id())
        .collect::<Vec<_>>()
    };
    assert_eq!(clip_owners(&tree, regular), [inner, middle, outer]);
    assert_eq!(clip_owners(&tree, absolute), [outer]);
    assert_eq!(clip_owners(&tree, absolute_child), [outer]);
    assert!(clip_owners(&tree, fixed).is_empty());

    for (changed, position, expected) in [
        (middle, Position::Relative, vec![middle, outer]),
        (inner, Position::Relative, vec![inner, middle, outer]),
        (inner, Position::Static, vec![middle, outer]),
    ] {
        let mut style = tree.node(changed).unwrap().style().clone();
        style.position = position;
        tree.set_taffy_style(changed, style).unwrap();
        assert_eq!(clip_owners(&tree, regular), [inner, middle, outer]);
        assert_eq!(clip_owners(&tree, absolute), expected);
        assert_eq!(clip_owners(&tree, absolute_child), expected);
        assert_eq!(tree.node(absolute).unwrap().parent().unwrap().id(), inner);
    }

    tree.set_window_layout_root(middle, true).unwrap();
    assert!(tree.node(middle).unwrap().positioning_parent().is_none());
    assert_eq!(tree.node(middle).unwrap().parent().unwrap().id(), outer);
    assert_eq!(clip_owners(&tree, absolute_child), [middle]);
    assert_eq!(clip_owners(&tree, fixed), [middle]);
}
