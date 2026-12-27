use super::*;
use crate::layout::LayoutSlot;

#[test]
fn generated_slots_participate_in_flex_without_numeric_order_sentinels() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.);
    let before = leaf(&mut tree, 30.);
    let content = leaf(&mut tree, 30.);
    let after = leaf(&mut tree, 30.);
    tree.set_children(root, &[after, content, before]).unwrap();
    let topology = tree.structure_generation();
    tree.set_layout_slot(before, LayoutSlot::Before).unwrap();
    tree.set_layout_slot(after, LayoutSlot::After).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (x(&tree, before), x(&tree, content), x(&tree, after)),
        (0., 30., 60.)
    );
    assert_eq!(tree.children(root).unwrap(), [after, content, before]);
    assert_eq!(tree.structure_generation(), topology);
    tree.set_layout_order(content, i32::MIN).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (x(&tree, content), x(&tree, before), x(&tree, after)),
        (0., 30., 60.)
    );
    tree.set_layout_order(content, i32::MAX).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (x(&tree, before), x(&tree, after), x(&tree, content)),
        (0., 30., 60.)
    );
}

#[test]
fn generated_slots_apply_in_block_flow_and_retire_independently_of_numeric_order() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.);
    let before = leaf(&mut tree, 30.);
    let content = leaf(&mut tree, 30.);
    let after = leaf(&mut tree, 30.);
    tree.set_children(root, &[after, content, before]).unwrap();
    tree.set_layout_slot(before, LayoutSlot::Before).unwrap();
    tree.set_layout_slot(after, LayoutSlot::After).unwrap();
    tree.set_layout_order(content, -3).unwrap();
    tree.set_taffy_style(
        root,
        taffy::Style {
            display: taffy::Display::Block,
            ..Default::default()
        },
    )
    .unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (
            tree.layout(before).unwrap().location.y,
            tree.layout(content).unwrap().location.y,
            tree.layout(after).unwrap().location.y
        ),
        (0., 10., 20.)
    );
    tree.set_layout_slot(before, LayoutSlot::Content).unwrap();
    assert_eq!(tree.layout_order(content).unwrap(), -3);
    tree.set_layout_order(content, 0).unwrap();
    assert_eq!(tree.layout_slot(after).unwrap(), LayoutSlot::After);
    tree.set_layout_slot(after, LayoutSlot::Content).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (
            tree.layout(after).unwrap().location.y,
            tree.layout(content).unwrap().location.y,
            tree.layout(before).unwrap().location.y
        ),
        (0., 10., 20.)
    );
    assert!(tree.item_placements.is_empty());
}

#[test]
fn generated_slot_reparenting_removal_and_unchanged_values_preserve_tree_invariants() {
    let mut tree = LayoutTree::new();
    let a = leaf(&mut tree, 90.);
    let b = leaf(&mut tree, 90.);
    let before = leaf(&mut tree, 30.);
    let content = leaf(&mut tree, 30.);
    tree.set_children(a, &[content, before]).unwrap();
    tree.set_layout_slot(before, LayoutSlot::Before).unwrap();
    tree.compute_layout(a, Size::MAX_CONTENT).unwrap();
    tree.set_layout_slot(before, LayoutSlot::Before).unwrap();
    assert!(!tree.is_dirty(a).unwrap());
    tree.add_child(b, before).unwrap();
    tree.compute_layout(a, Size::MAX_CONTENT).unwrap();
    tree.compute_layout(b, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.children(a).unwrap(), [content]);
    assert_eq!(tree.parent(before).unwrap(), Some(b));
    assert_eq!(tree.layout_slot(before).unwrap(), LayoutSlot::Before);
    tree.remove(before).unwrap();
    assert!(tree.layout_slot(before).is_err());
    assert!(tree.set_layout_slot(before, LayoutSlot::After).is_err());
    assert!(tree.item_placements.is_empty());
}

#[test]
fn live_generated_slots_use_real_flex_geometry_without_changing_semantic_or_owner_order() {
    use crate::{build::Widget, elements::Rect, layout::StyleExt, prelude::*, var::StateCell};
    #[crate::macros::component(hierarchy:root {after body before})]
    struct Scene {
        #[child]
        root: Rect,
        #[child]
        after: Rect,
        #[child]
        body: Rect,
        #[child]
        before: Rect,
    }
    crate::testing::with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene
            .root
            .width(px(120.))
            .height(px(20.))
            .gap(px(8.))
            .align_items(align_center())
            .automation_id("root");
        scene
            .body
            .width(px(20.))
            .height(px(20.))
            .flex_shrink(0.)
            .automation_id("body");
        for (line, name) in [(&mut scene.before, "before"), (&mut scene.after, "after")] {
            line.height(px(1.))
                .min_width(px(0.))
                .flex_basis(pct(0.))
                .flex_grow(1.)
                .automation_id(name);
        }
        scene.before.margin_right(px(4.));
        scene
            .after
            .margin_left(px(4.))
            .layout_slot(LayoutSlot::After);
        let slot = StateCell::new(LayoutSlot::Before);
        scene.before.layout_slot(&slot);
        let id = scene.body.id();
        for (value, expected) in [(LayoutSlot::Before, 50.), (LayoutSlot::Content, 0.)] {
            slot.set(value);
            let snapshot =
                crate::testing::semantic_snapshot(scene.as_mut(), ctx, (120., 20.)).unwrap();
            assert_eq!(x(ctx.tree, scene.body.id()), expected);
            assert_eq!(scene.body.id(), id);
            let root = snapshot.unique_node_by_automation_id("root").unwrap();
            let names = root
                .children
                .iter()
                .map(|id| {
                    snapshot
                        .node(*id)
                        .unwrap()
                        .automation_id
                        .as_deref()
                        .unwrap()
                })
                .collect::<Vec<_>>();
            assert_eq!(names, ["after", "body", "before"]);
        }
        scene.before.layout_slot(LayoutSlot::Content);
        slot.set(LayoutSlot::Before);
        crate::testing::semantic_snapshot(scene.as_mut(), ctx, (120., 20.)).unwrap();
        assert_eq!(
            ctx.tree.layout_slot(scene.before.id()).unwrap(),
            LayoutSlot::Content
        );
    });
}

#[test]
fn generated_grid_slots_survive_candidate_rollback_and_reject_foreign_mutation() {
    let mut tree = LayoutTree::new();
    let root = leaf(&mut tree, 90.);
    let before = leaf(&mut tree, 30.);
    let content = leaf(&mut tree, 30.);
    let after = leaf(&mut tree, 30.);
    tree.set_layout_slot(before, LayoutSlot::Before).unwrap();
    tree.set_layout_slot(after, LayoutSlot::After).unwrap();
    tree.set_children(root, &[after, content, before]).unwrap();
    tree.set_taffy_style(
        root,
        taffy::Style {
            display: taffy::Display::Grid,
            grid_template_columns: vec![taffy::prelude::length(30.); 3],
            ..Default::default()
        },
    )
    .unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (x(&tree, before), x(&tree, content), x(&tree, after)),
        (0., 30., 60.)
    );
    let generation = tree.structure_generation();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let candidate = leaf(&mut tree, 10.);
    tree.set_layout_slot(candidate, LayoutSlot::After).unwrap();
    assert!(tree.set_layout_slot(before, LayoutSlot::After).is_err());
    assert_eq!(tree.layout_slot(before).unwrap(), LayoutSlot::Before);
    tree.rollback_candidate_transaction(transaction).unwrap();
    assert!(!tree.has_node(candidate));
    assert!(tree.layout_slot(candidate).is_err());
    assert_eq!(tree.structure_generation(), generation);
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!(
        (x(&tree, before), x(&tree, content), x(&tree, after)),
        (0., 30., 60.)
    );
    assert_eq!(tree.children(root).unwrap(), [after, content, before]);
}
