use super::*;
use crate::{
    build::Widget, elements::Rect, layout::StyleExt, motion::visual, testing::with_build_context,
    var::StateCell,
};
use taffy::LengthPercentageAuto;

fn px(value: f32) -> LengthPercentageAuto {
    LengthPercentageAuto::length(value)
}

fn horizontal(tree: &LayoutTree, id: ElementId) -> [LengthPercentageAuto; 2] {
    let margin = tree.taffy_style(id).unwrap().margin;
    [margin.left, margin.right]
}

#[test]
fn horizontal_child_margins_preserve_live_inline_margins_and_motion() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let other = Rect::build(ctx).unwrap();
        let mut child = Rect::build(ctx).unwrap();
        let id = child.id();
        ctx.tree.set_children(owner.id(), &[id]).unwrap();
        ctx.tree
            .set_owned_child_horizontal_margins(owner.id(), [(id, [Some(px(0.)), Some(px(-8.))])])
            .unwrap();
        assert_eq!(horizontal(ctx.tree, id), [px(0.), px(-8.)]);

        let right = StateCell::new(px(0.));
        child.margin_right(&right).margin_top(px(7.));
        ctx.tree.set_widget_style(id, child.style()).unwrap();
        assert_eq!(horizontal(ctx.tree, id), [px(0.), px(0.)]);
        assert_eq!(ctx.tree.taffy_style(id).unwrap().margin.top, px(7.));
        right.set(LengthPercentageAuto::auto());
        child.style_mut().set_motion(1, visual().margin_left(3.0));
        ctx.tree.set_widget_style(id, child.style()).unwrap();
        assert_eq!(
            horizontal(ctx.tree, id),
            [px(3.), LengthPercentageAuto::auto()]
        );
        child.clear_margin_right();
        ctx.tree.set_widget_style(id, child.style()).unwrap();
        assert_eq!(horizontal(ctx.tree, id), [px(3.), px(-8.)]);
        child.style_mut().set_motion(1, visual());
        child.margin_left(px(4.));
        ctx.tree.set_widget_style(id, child.style()).unwrap();
        assert_eq!(horizontal(ctx.tree, id), [px(4.), px(-8.)]);

        ctx.tree.set_children(owner.id(), &[]).unwrap();
        ctx.tree.set_children(other.id(), &[id]).unwrap();
        ctx.tree.reconcile_child_styles().unwrap();
        assert_eq!(horizontal(ctx.tree, id), [px(4.), px(0.)]);
        assert!(ctx.tree.child_horizontal_margins.is_empty());
    });
}

#[test]
fn margin_rules_compose_per_side_and_reject_invalid_replacements_atomically() {
    let mut tree = LayoutTree::new();
    let root = tree.new_leaf(Style::default()).unwrap();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    let outsider = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(root, &[owner, outsider]).unwrap();
    tree.set_children(owner, &[child]).unwrap();
    tree.set_owned_child_horizontal_margins(root, [(child, [Some(px(-2.)), Some(px(3.))])])
        .unwrap();
    tree.set_owned_child_horizontal_margins(owner, [(child, [None, Some(px(-8.))])])
        .unwrap();
    assert_eq!(horizontal(&tree, child), [px(-2.), px(-8.)]);
    assert!(
        tree.set_owned_child_horizontal_margins(owner, [(child, [Some(px(f32::NAN)), None])])
            .is_err()
    );
    assert!(
        tree.set_owned_child_horizontal_margins(
            owner,
            [
                (child, [Some(px(2.)), None]),
                (outsider, [None, Some(px(-8.))])
            ]
        )
        .is_err()
    );
    assert_eq!(horizontal(&tree, child), [px(-2.), px(-8.)]);

    let candidate = tree.begin_candidate_transaction().unwrap();
    let candidate_owner = tree.new_leaf(Style::default()).unwrap();
    let candidate_child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(candidate_owner, &[candidate_child])
        .unwrap();
    tree.set_owned_child_horizontal_margins(
        candidate_owner,
        [(candidate_child, [None, Some(px(-3.))])],
    )
    .unwrap();
    assert_eq!(horizontal(&tree, candidate_child), [px(0.), px(-3.)]);
    tree.rollback_candidate_transaction(candidate).unwrap();
    assert_eq!(horizontal(&tree, child), [px(-2.), px(-8.)]);

    tree.set_owned_child_horizontal_margins(owner, []).unwrap();
    assert_eq!(horizontal(&tree, child), [px(-2.), px(3.)]);
    tree.set_owned_child_horizontal_margins(root, []).unwrap();
    assert_eq!(horizontal(&tree, child), [px(0.), px(0.)]);
    assert!(tree.child_horizontal_margins.is_empty());
}
