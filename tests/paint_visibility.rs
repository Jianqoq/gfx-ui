//! Paint visibility preserves current layout and supports explicit descendant overrides.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    layout::{PaintVisibility, StyleExt},
    macros::component,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};

#[component(hierarchy:root { under group { inherited explicit } following })]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    under: Rect,
    #[child]
    group: Rect,
    #[child]
    inherited: Rect,
    #[child]
    explicit: Rect,
    #[child]
    following: Rect,
}

#[test]
fn paint_hidden_boxes_keep_flow_and_only_visible_descendants_receive_hits_and_semantics() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture
            .root
            .width(px(140.))
            .height(px(100.))
            .flex_direction(flex_row());
        fixture
            .under
            .position(absolute())
            .inset(px(0.))
            .width(px(60.))
            .height(px(55.));
        fixture
            .group
            .width(px(60.))
            .height(px(50.))
            .flex_direction(flex_row());
        fixture.inherited.width(px(20.)).height(px(45.));
        fixture
            .explicit
            .width(px(20.))
            .height(px(45.))
            .paint_visibility(PaintVisibility::Visible);
        fixture.following.width(px(40.)).height(px(50.));
        for (id, widget) in [
            ("under", fixture.under.as_mut()),
            ("group", fixture.group.as_mut()),
            ("inherited", fixture.inherited.as_mut()),
            ("explicit", fixture.explicit.as_mut()),
            ("following", fixture.following.as_mut()),
        ] {
            widget.automation_id(id);
            widget.on_activated(ctx, |_| Ok(()));
        }

        let visibility = StateCell::new(PaintVisibility::Visible);
        fixture.group.paint_visibility(&visibility);
        let visible = settled_semantic_snapshot(fixture.as_mut(), ctx, (140., 100.)).unwrap();
        let following_bounds = visible
            .unique_node_by_automation_id("following")
            .unwrap()
            .bounds;
        let explicit_bounds = visible
            .unique_node_by_automation_id("explicit")
            .unwrap()
            .bounds;
        let generation = ctx.tree.structure_generation();

        visibility.set(PaintVisibility::Hidden);
        let hidden = settled_semantic_snapshot(fixture.as_mut(), ctx, (140., 100.)).unwrap();
        assert!(hidden.unique_node_by_automation_id("group").is_none());
        assert!(hidden.unique_node_by_automation_id("inherited").is_none());
        assert_eq!(
            hidden
                .unique_node_by_automation_id("explicit")
                .unwrap()
                .bounds,
            explicit_bounds
        );
        assert_eq!(
            hidden
                .unique_node_by_automation_id("following")
                .unwrap()
                .bounds,
            following_bounds
        );
        assert_eq!(fixture.group.get_base().get_size(), (60., 50.));
        assert_eq!(fixture.inherited.get_base().get_size(), (20., 45.));
        for (pos, target) in [
            ((10., 10.), fixture.under.id()),
            ((25., 10.), fixture.explicit.id()),
            ((50., 10.), fixture.under.id()),
        ] {
            let mut hit = BoxHitTestResult::new();
            assert!(fixture.hit_test(&mut hit, pos, None).unwrap());
            assert_eq!(hit.entries()[0].target, target);
        }

        fixture.group.paint_visibility(PaintVisibility::Inherit);
        visibility.set(PaintVisibility::Visible);
        visibility.set(PaintVisibility::Hidden);
        let restored = settled_semantic_snapshot(fixture.as_mut(), ctx, (140., 100.)).unwrap();
        assert_eq!(visible.nodes, restored.nodes);
        assert_eq!(ctx.tree.structure_generation(), generation);
    });
}

#[test]
fn window_layout_roots_resolve_paint_visibility_in_their_own_physical_tree() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(140.)).height(px(100.));
        fixture.group.width(px(60.)).height(px(50.));
        fixture
            .inherited
            .width(px(20.))
            .height(px(45.))
            .automation_id("surface");
        fixture.inherited.on_activated(ctx, |_| Ok(()));

        fixture.group.paint_visibility(PaintVisibility::Hidden);
        let ordinary = settled_semantic_snapshot(fixture.as_mut(), ctx, (140., 100.)).unwrap();
        assert!(ordinary.unique_node_by_automation_id("surface").is_none());

        ctx.set_window_layout_root(fixture.inherited.as_ref(), true)
            .unwrap();
        let detached = settled_semantic_snapshot(fixture.as_mut(), ctx, (140., 100.)).unwrap();
        assert!(detached.unique_node_by_automation_id("surface").is_some());
        assert_eq!(fixture.inherited.get_base().get_size(), (20., 45.));

        ctx.set_window_layout_root(fixture.inherited.as_ref(), false)
            .unwrap();
        fixture.group.paint_visibility(PaintVisibility::Inherit);
        fixture.group.visible(false);
        let collapsed = settled_semantic_snapshot(fixture.as_mut(), ctx, (140., 100.)).unwrap();
        assert!(collapsed.unique_node_by_automation_id("surface").is_none());
        assert_eq!(ctx.tree.size(fixture.group.id()).unwrap(), (0., 0.));
    });
}
