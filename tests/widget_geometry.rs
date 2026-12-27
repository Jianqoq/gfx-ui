//! Native geometry readers keep the source affine and actual padding viewport.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    lib::{
        peniko::kurbo::{Affine, Rect as Bounds},
        taffy::BoxSizing,
    },
    macros::component,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};
#[component(hierarchy:root {child})]
struct Parent {
    #[child]
    #[view_transform]
    root: Rect,
    #[child]
    child: Rect,
}
#[test]
fn readers_preserve_local_boxes_and_full_world_transforms_without_rounding() {
    with_build_context(|ctx| {
        let mut view = Parent::build(ctx).unwrap();
        view.root
            .width(px(250.))
            .height(px(180.))
            .pad_left(px(7.25))
            .pad_top(px(9.5))
            .translate(
                Affine::translate((11.25, 18.5)) * Affine::rotate(0.2) * Affine::scale(1.25),
            );
        view.child
            .width(px(120.5))
            .height(px(63.25))
            .border(px(2.25))
            .pad_top(px(5.5))
            .clip_children(true);
        let reader = view.child.geometry_handle(ctx).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        let geometry = reader.snapshot(ctx.tree).unwrap().unwrap();
        assert_eq!(geometry.transform, view.child.get_base().world_transform());
        assert_eq!(geometry.border_box, Bounds::new(0., 0., 120.5, 63.25));
        assert_eq!(geometry.padding_box, Bounds::new(2.25, 2.25, 118.25, 61.));
        assert!(geometry.clips_children);
        let late = view.child.geometry_handle(ctx).unwrap();
        assert_eq!(late.snapshot(ctx.tree).unwrap(), Some(geometry));
        view.child.width(px(145.5));
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert_eq!(
            reader
                .snapshot(ctx.tree)
                .unwrap()
                .unwrap()
                .border_box
                .width(),
            145.5
        );
        view.child.visible(false);
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
    });
}
#[test]
fn box_sizing_projects_authored_dimensions_through_the_regular_layout_binding() {
    with_build_context(|ctx| {
        let mut widget = Rect::build(ctx).unwrap();
        let sizing = StateCell::new(BoxSizing::BorderBox);
        widget
            .width(px(100.0))
            .height(px(50.0))
            .pad(px(10.0))
            .border(px(2.0))
            .box_sizing(&sizing);
        let id = widget.id();
        let reader = widget.geometry_handle(ctx).unwrap();
        semantic_snapshot(widget.as_mut(), ctx, (200.0, 160.0)).unwrap();
        assert_eq!(
            reader.snapshot(ctx.tree).unwrap().unwrap().border_box,
            Bounds::new(0.0, 0.0, 100.0, 50.0)
        );

        sizing.set(BoxSizing::ContentBox);
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        semantic_snapshot(widget.as_mut(), ctx, (200.0, 160.0)).unwrap();
        let resolved = reader.snapshot(ctx.tree).unwrap().unwrap();
        assert_eq!(resolved.border_box, Bounds::new(0.0, 0.0, 124.0, 74.0));
        assert_eq!(resolved.padding_box, Bounds::new(2.0, 2.0, 122.0, 72.0));
        assert_eq!(widget.id(), id);

        widget.box_sizing(BoxSizing::ContentBox);
        assert_eq!(reader.snapshot(ctx.tree).unwrap(), Some(resolved));
        sizing.set(BoxSizing::BorderBox);
        assert_eq!(reader.snapshot(ctx.tree).unwrap(), Some(resolved));
        semantic_snapshot(widget.as_mut(), ctx, (200.0, 160.0)).unwrap();
        assert_eq!(reader.snapshot(ctx.tree).unwrap(), Some(resolved));
    });
}

#[test]
fn equal_static_visibility_releases_the_previous_source_without_invalidating_layout() {
    with_build_context(|ctx| {
        let mut widget = Rect::build(ctx).unwrap();
        let shown = StateCell::new(true);
        widget.width(px(40.0)).height(px(20.0)).visible(&shown);
        let reader = widget.geometry_handle(ctx).unwrap();
        semantic_snapshot(widget.as_mut(), ctx, (100.0, 100.0)).unwrap();
        let geometry = reader.snapshot(ctx.tree).unwrap().unwrap();
        widget.visible(true);
        shown.set(false);
        assert!(widget.is_visible());
        assert_eq!(reader.snapshot(ctx.tree).unwrap(), Some(geometry));
    });
}

#[test]
fn motion_and_ancestor_layout_changes_refresh_the_existing_reader() {
    with_build_context(|ctx| {
        let mut view = Parent::build(ctx).unwrap();
        view.root.width(px(200.)).height(px(200.));
        view.child.width(pct(50.)).height(px(50.));
        let motion = StateCell::new(Affine::IDENTITY);
        view.child.bind_interaction_transform(&motion);
        let reader = view.child.geometry_handle(ctx).unwrap();
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        let old = reader.snapshot(ctx.tree).unwrap().unwrap();
        motion.set(Affine::translate((13.25, 8.5)));
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        let moved = reader.snapshot(ctx.tree).unwrap().unwrap();
        assert_eq!(
            moved.transform,
            Affine::translate((13.25, 8.5)) * old.transform
        );
        view.root.width(px(300.));
        // The ancestor has not flushed its style to Taffy yet. After preparation, a pending
        // Taffy ancestor must also prevent consumers from reusing the former child size.
        view.before_compute_layout(ctx, true).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert_eq!(
            reader
                .snapshot(ctx.tree)
                .unwrap()
                .unwrap()
                .border_box
                .width(),
            150.
        );
    });
}
#[test]
fn geometry_readers_are_window_local_and_retire_on_source_or_native_owner_removal() {
    with_build_context(|ctx| {
        let mut source = Rect::build(ctx).unwrap();
        source.width(px(60.)).height(px(40.));
        let reader = source.geometry_handle(ctx).unwrap();
        semantic_snapshot(source.as_mut(), ctx, (200., 200.)).unwrap();
        with_build_context(|foreign| {
            let _collision = Rect::build(foreign).unwrap();
            assert!(source.geometry_handle(foreign).is_err());
            assert!(reader.snapshot(foreign.tree).is_err());
        });
        assert!(reader.snapshot(ctx.tree).unwrap().is_some());
        let paint_copy = source.get_base().clone();
        drop(source);
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        drop(paint_copy);
        let mut source = Rect::build(ctx).unwrap();
        source.width(px(60.)).height(px(40.));
        let reader = source.geometry_handle(ctx).unwrap();
        semantic_snapshot(source.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.remove(source.id()).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
    });
    let (reader, mut retained) = with_build_context(|ctx| {
        let mut source = Rect::build(ctx).unwrap();
        source.width(px(60.)).height(px(40.));
        let reader = source.geometry_handle(ctx).unwrap();
        semantic_snapshot(source.as_mut(), ctx, (200., 200.)).unwrap();
        (reader, source)
    });
    with_build_context(|ctx| {
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        assert!(retained.geometry_handle(ctx).is_err());
    });
}

#[test]
fn late_first_registration_visibility_rebinding_and_singular_geometry_are_not_stale() {
    with_build_context(|ctx| {
        let mut view = Parent::build(ctx).unwrap();
        view.root.width(px(200.)).height(px(200.));
        view.child.width(px(70.)).height(px(40.));
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        let reader = view.child.geometry_handle(ctx).unwrap();
        assert_eq!(
            reader
                .snapshot(ctx.tree)
                .unwrap()
                .unwrap()
                .border_box
                .width(),
            70.
        );
        let shown = StateCell::new(false);
        view.child.visible(&shown);
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        shown.set(true);
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_some());
        view.child.translate(Affine::scale_non_uniform(0., 1.));
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
        view.child.translate(Affine::IDENTITY);
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_some());
        view.root.visible(false);
        semantic_snapshot(view.as_mut(), ctx, (400., 400.)).unwrap();
        assert!(reader.snapshot(ctx.tree).unwrap().is_none());
    });
}
