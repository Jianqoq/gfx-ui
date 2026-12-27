use gfx_ui::{
    build::Widget,
    elements::{DynChildren, Rect},
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    macros::component,
    prelude::*,
    props::BorderRadius,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[component(hierarchy:root {child})]
struct StaticChildren {
    #[child]
    root: DynChildren,
    #[child]
    child: Rect,
}
#[test]
fn declared_surface_clipping_also_constrains_external_static_children() {
    with_build_context(|ctx| {
        let mut surface = StaticChildren::build(ctx).unwrap();
        surface
            .root
            .width(px(100.0))
            .height(px(100.0))
            .clip_children(true);
        surface
            .root
            .surface_mut()
            .border_radius(BorderRadius::all(20.0));
        surface
            .child
            .position(absolute())
            .inset_left(px(0.0))
            .inset_top(px(0.0))
            .width(px(120.0))
            .height(px(120.0))
            .automation_id("static-child");
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        for point in [(110.0, 50.0), (1.0, 1.0)] {
            assert!(
                !surface
                    .hit_test(&mut BoxHitTestResult::default(), point, None)
                    .unwrap(),
                "static child escaped its declared surface clip at {point:?}"
            );
        }
        assert!(
            surface
                .hit_test(&mut BoxHitTestResult::default(), (50.0, 50.0), None)
                .unwrap()
        );
        surface.root.clip_children(false);
        assert!(
            surface
                .hit_test(&mut BoxHitTestResult::default(), (110.0, 50.0), None)
                .unwrap()
        );
    });
}

#[test]
fn runtime_child_mutations_preserve_externally_composed_static_siblings() {
    with_build_context(|ctx| {
        let mut surface = StaticChildren::build(ctx).unwrap();
        surface
            .root
            .width(px(100.0))
            .height(px(100.0))
            .clip_children(true);
        surface.child.width(px(30.0)).height(px(20.0));
        let static_id = surface.child.id();
        let (runtime, _) = surface
            .root
            .handle()
            .push_with::<Rect, _>(|child, _| {
                child.width(px(40.0)).height(px(10.0));
                Ok(())
            })
            .unwrap();
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        assert_eq!(
            ctx.tree.parent(static_id).unwrap(),
            Some(surface.id()),
            "runtime commit lost the authored static prefix"
        );
        assert_eq!(
            ctx.tree.node(surface.id()).unwrap().child_ids().next(),
            Some(static_id)
        );
        surface.root.handle().remove(runtime).unwrap();
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        assert_eq!(
            ctx.tree
                .node(surface.id())
                .unwrap()
                .child_ids()
                .collect::<Vec<_>>(),
            vec![static_id]
        );
    });
}

#[component(hierarchy:root)]
struct SurfaceAlias {
    #[child]
    root: DynChildren,
}
#[component(hierarchy:alias {child portal})]
struct AliasedChildren {
    #[child]
    alias: SurfaceAlias,
    #[child]
    child: Rect,
    #[child]
    #[portal]
    portal: Rect,
}
#[test]
fn declared_clips_forward_through_aliases_but_portals_escape_the_ordinary_boundary() {
    with_build_context(|ctx| {
        let mut surface = AliasedChildren::build(ctx).unwrap();
        surface
            .alias
            .root
            .width(px(100.0))
            .height(px(100.0))
            .clip_children(true);
        surface
            .child
            .position(absolute())
            .inset_left(px(120.0))
            .width(px(20.0))
            .height(px(20.0));
        surface
            .portal
            .position(absolute())
            .inset_left(px(120.0))
            .width(px(20.0))
            .height(px(20.0));
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        assert!(
            !surface
                .hit_test(&mut BoxHitTestResult::default(), (125.0, 10.0), None)
                .unwrap()
        );
        let mut portal = BoxHitTestResult::default();
        assert!(
            surface
                .hit_test_portals(&mut portal, (125.0, 10.0))
                .unwrap()
        );
        assert!(
            portal
                .entries()
                .iter()
                .any(|e| e.target == surface.portal.id())
        );
    });
}
#[component(hierarchy:root {child})]
struct RectChildren {
    #[child]
    root: Rect,
    #[child]
    child: Rect,
}
#[test]
fn rect_declarations_clip_to_the_padding_box_and_collapsed_boundaries_skip_children() {
    use gfx_ui::props::BorderWidths;
    with_build_context(|ctx| {
        let mut surface = RectChildren::build(ctx).unwrap();
        surface
            .root
            .width(px(100.0))
            .height(px(100.0))
            .border_widths(BorderWidths::all(8.0))
            .clip_children(true);
        surface
            .child
            .position(absolute())
            .inset_left(px(-10.0))
            .inset_top(px(-10.0))
            .width(px(120.0))
            .height(px(120.0));
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        let mut border = BoxHitTestResult::default();
        assert!(surface.hit_test(&mut border, (2.0, 50.0), None).unwrap());
        assert!(
            border
                .entries()
                .iter()
                .all(|e| e.target != surface.child.id()),
            "child painted/hit over the surface border"
        );
        surface
            .root
            .height(px(0.0))
            .border_widths(BorderWidths::all(0.0));
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        assert!(
            !surface
                .hit_test(&mut BoxHitTestResult::default(), (50.0, 10.0), None)
                .unwrap()
        );
    });
}

#[component(hierarchy:root {child})]
struct ExplicitBoundary {
    #[child]
    #[clip]
    root: Rect,
    #[child]
    child: Rect,
}
#[test]
fn explicit_clip_annotations_keep_the_root_box_as_the_hit_boundary() {
    with_build_context(|ctx| {
        let mut surface = ExplicitBoundary::build(ctx).unwrap();
        surface.root.width(px(100.0)).height(px(100.0));
        surface
            .child
            .position(absolute())
            .inset_left(px(90.0))
            .width(px(30.0))
            .height(px(20.0));
        settled_semantic_snapshot(&mut *surface, ctx, (200.0, 200.0)).unwrap();
        assert!(
            surface
                .hit_test(&mut BoxHitTestResult::default(), (95.0, 10.0), None)
                .unwrap()
        );
        assert!(
            !surface
                .hit_test(&mut BoxHitTestResult::default(), (110.0, 10.0), None)
                .unwrap()
        );
    });
}
