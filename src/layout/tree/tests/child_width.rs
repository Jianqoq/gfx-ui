use super::*;
use crate::{
    build::Widget, elements::Rect, layout::StyleExt, testing::with_build_context, var::StateCell,
};
use taffy::Dimension;

#[test]
fn child_width_rules_preserve_inline_width_and_restore_the_latest_default() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let wrapper = Rect::build(ctx).unwrap();
        let mut child = Rect::build(ctx).unwrap();
        let defaults = StateCell::new(Dimension::length(16.));
        let explicit = StateCell::new(Dimension::length(16.));
        let child_id = child.id();
        let width = |tree: &LayoutTree| tree.taffy_style(child_id).unwrap().size.width;
        ctx.tree
            .set_children(owner.id(), &[child_id, wrapper.id()])
            .unwrap();
        child
            .default_width(&defaults)
            .height(Dimension::length(22.));
        ctx.tree.set_widget_style(child_id, child.style()).unwrap();
        assert_eq!(width(ctx.tree), Dimension::length(16.));

        ctx.tree
            .set_owned_child_widths(owner.id(), [(child_id, Dimension::percent(1.))])
            .unwrap();
        assert_eq!(width(ctx.tree), Dimension::percent(1.));
        assert_eq!(
            ctx.tree.taffy_style(child_id).unwrap().size.height,
            Dimension::length(22.)
        );

        child.width(&explicit);
        ctx.tree.set_widget_style(child_id, child.style()).unwrap();
        assert_eq!(
            width(ctx.tree),
            Dimension::length(16.),
            "an equal authored value still wins"
        );
        explicit.set(Dimension::auto());
        ctx.tree.set_widget_style(child_id, child.style()).unwrap();
        assert_eq!(
            width(ctx.tree),
            Dimension::auto(),
            "explicit auto still wins"
        );
        defaults.set(Dimension::length(19.));
        child.clear_width();
        ctx.tree.set_widget_style(child_id, child.style()).unwrap();
        assert_eq!(width(ctx.tree), Dimension::percent(1.));
        assert_eq!(
            ctx.tree.authored_taffy_style(child_id).unwrap().size.width,
            Dimension::length(19.)
        );

        ctx.tree.set_children(wrapper.id(), &[child_id]).unwrap();
        ctx.tree.set_children(owner.id(), &[]).unwrap();
        ctx.tree.reconcile_child_styles().unwrap();
        assert_eq!(width(ctx.tree), Dimension::length(19.));
    });
}

#[test]
fn normal_child_width_and_important_child_size_share_one_rollback_safe_projection() {
    let mut tree = LayoutTree::new();
    let outer = tree.new_leaf(Style::default()).unwrap();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    let unrelated = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(outer, &[owner, unrelated]).unwrap();
    tree.set_children(owner, &[child]).unwrap();

    let mut style = tree.authored_taffy_style(child).unwrap();
    style.size.height = Dimension::length(13.);
    tree.set_taffy_style(child, style).unwrap();
    tree.set_owned_child_sizes(outer, [(child, [24., 24.])])
        .unwrap();
    tree.set_owned_child_widths(owner, [(child, Dimension::percent(1.))])
        .unwrap();
    assert_eq!(
        tree.taffy_style(child).unwrap().size.width,
        Dimension::length(24.)
    );
    assert_eq!(
        tree.taffy_style(child).unwrap().size.height,
        Dimension::length(24.)
    );

    tree.set_owned_child_sizes(outer, []).unwrap();
    assert_eq!(
        tree.taffy_style(child).unwrap().size.width,
        Dimension::percent(1.)
    );
    assert_eq!(
        tree.taffy_style(child).unwrap().size.height,
        Dimension::length(13.)
    );
    assert!(
        tree.set_owned_child_widths(
            owner,
            [(child, Dimension::auto()), (unrelated, Dimension::auto())]
        )
        .is_err()
    );
    assert_eq!(
        tree.taffy_style(child).unwrap().size.width,
        Dimension::percent(1.)
    );

    let candidate = tree.begin_candidate_transaction().unwrap();
    let candidate_owner = tree.new_leaf(Style::default()).unwrap();
    let candidate_child = tree.new_leaf(Style::default()).unwrap();
    tree.set_children(candidate_owner, &[candidate_child])
        .unwrap();
    tree.set_owned_child_widths(
        candidate_owner,
        [(candidate_child, Dimension::percent(0.5))],
    )
    .unwrap();
    tree.rollback_candidate_transaction(candidate).unwrap();
    assert_eq!(
        tree.taffy_style(child).unwrap().size.width,
        Dimension::percent(1.)
    );
    tree.set_owned_child_widths(owner, []).unwrap();
    assert_eq!(
        tree.taffy_style(child).unwrap().size.width,
        Dimension::auto()
    );
    assert!(tree.child_sizes.is_empty());
}
