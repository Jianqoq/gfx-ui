use super::*;
use crate::{
    elements::Rect,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
use gfx_motion::{Ease, tween};

#[crate::macros::component(hierarchy: root { outer { inner { target } } })]
struct ClippedInView {
    #[child]
    root: Rect,
    #[child]
    outer: crate::elements::DynChildren,
    #[child]
    #[clip]
    inner: Rect,
    #[child]
    target: Motion<Rect>,
}

#[test]
fn while_in_view_intersects_all_ancestor_clips_before_the_viewport() {
    with_build_context(|ctx| {
        let mut widget = ClippedInView::build(ctx).unwrap();
        widget.root.width(px(300.0)).height(px(100.0));
        widget
            .outer
            .width(px(20.0))
            .height(px(20.0))
            .clip_children(true);
        widget
            .inner
            .position(absolute())
            .inset_left(px(10.0))
            .width(px(30.0))
            .height(px(20.0));
        widget
            .target
            .position(absolute())
            .inset_top(px(0.0))
            .width(px(10.0))
            .height(px(10.0));
        widget
            .target
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(super::super::visual().opacity(0.25))
                    .animate(super::super::visual().opacity(0.25))
                    .while_in_view(super::super::visual().opacity(1.0))
                    .transition(tween(0.0)),
            )
            .unwrap();
        let controller = widget.target.controller();
        for (x, opacity) in [
            (15.0, 0.25),
            (10.0, 1.0),
            (7.0, 1.0),
            (40.0, 0.25),
            (1.0, 1.0),
            (-15.0, 0.25),
        ] {
            widget.target.inset_left(px(x));
            settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
            ctx.motion_manager.update_animations().unwrap();
            assert_eq!(
                controller.current(Property::Opacity).unwrap(),
                opacity,
                "left offset {x}"
            );
        }
    });
}

#[crate::macros::component(hierarchy:root {container {child}})]
struct MotionChildren {
    #[child]
    root: Rect,
    #[child]
    container: Motion<Rect>,
    #[child]
    child: Rect,
}
#[test]
fn motion_root_transports_external_hierarchy_children_without_an_extra_layout_node() {
    with_build_context(|ctx| {
        let mut view = MotionChildren::build(ctx).unwrap();
        view.root.width(px(200.0)).height(px(100.0));
        view.container
            .position(absolute())
            .width(px(60.0))
            .height(px(30.0));
        view.child
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(5.0))
            .width(px(10.0))
            .height(px(10.0));
        view.container
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(gfx_motion::variants::visual().x(0.0))
                    .animate(gfx_motion::variants::visual().x(40.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        view.container.controller().pause().unwrap();
        view.container.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!((view.child.get_base().world_bounds().x0 - 30.0).abs() < 1e-8);
        assert!(view.child.contains_point((35.0, 10.0)).unwrap());
        assert!(!view.child.contains_point((15.0, 10.0)).unwrap());
    });
}

#[test]
fn size_projection_corrects_rounded_paint_hit_and_child_clip_geometry() {
    with_build_context(|ctx| {
        let mut view = Parent::build(ctx).unwrap();
        view.root.width(px(500.0)).height(px(200.0));
        view.child
            .position(absolute())
            .width(px(100.0))
            .height(px(40.0));
        view.child
            .view
            .border_radius(crate::props::BorderRadius::all(10.0));
        view.child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .layout(Layout::PositionAndSize)
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (500.0, 200.0)).unwrap();
        view.child.width(px(200.0)).height(px(60.0));
        settled_semantic_snapshot(view.as_mut(), ctx, (500.0, 200.0)).unwrap();
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&view.child.id(), std::time::Duration::ZERO)
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (500.0, 200.0)).unwrap();
        assert!((view.child.get_base().world_bounds().width() - 100.0).abs() < 1e-8);
        // Root cause: transforming a circular local radius also scales its visible radius.
        assert!(!view.child.contains_point((2.0, 2.0)).unwrap());
        assert!(view.child.contains_point((10.0, 2.0)).unwrap());
        let clip = crate::build::Clippable::get_clip_region(view.child.view.as_ref()).unwrap();
        assert!(!clip.region.contains_point(2.0, 2.0));
        assert!(clip.region.contains_point(10.0, 2.0));
    });
}

#[crate::macros::component(hierarchy:root {child})]
struct Parent {
    #[child]
    #[view_transform]
    root: Rect,
    #[child]
    child: Motion<Rect>,
}

#[test]
fn scrolling_or_moving_a_projection_basis_does_not_scale_its_motion() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(500.0)).height(px(200.0));
        fixture
            .parent
            .position(absolute())
            .inset_left(px(10.0))
            .width(px(300.0))
            .height(px(50.0));
        fixture
            .parent
            .view
            .child
            .position(absolute())
            .inset_left(px(20.0))
            .width(px(10.0))
            .height(px(10.0));
        fixture
            .parent
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .layout(Layout::PositionAndSize)
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (500.0, 200.0)).unwrap();
        fixture
            .parent
            .view
            .child
            .inset_left(px(120.0))
            .width(px(20.0));
        settled_semantic_snapshot(fixture.as_mut(), ctx, (500.0, 200.0)).unwrap();
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&fixture.parent.view.child.id(), std::time::Duration::ZERO)
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (500.0, 200.0)).unwrap();
        let before = fixture.parent.view.child.get_base().world_bounds();
        fixture
            .parent
            .view
            .root
            .translate(Affine::translate((-40.0, 0.0)));
        settled_semantic_snapshot(fixture.as_mut(), ctx, (500.0, 200.0)).unwrap();
        let after = fixture.parent.view.child.get_base().world_bounds();
        assert!(
            (after.x0 - (before.x0 - 40.0)).abs() < 1e-8,
            "basis motion was scaled: {before:?} -> {after:?}"
        );
        assert_eq!(after.width(), before.width());
    });
}

#[test]
fn layout_easing_rejects_unrepresentable_geometry_before_accepting_progress() {
    with_build_context(|ctx| {
        let mut view = Motion::<Rect>::build(ctx).unwrap();
        view.width(px(40.0)).height(px(20.0));
        view.configure_motion(
            ctx,
            MotionProps::new()
                .layout(Layout::PositionAndSize)
                .transition(tween(100.0).easing(Ease::Custom(|_| 1e308))),
        )
        .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (400.0, 100.0)).unwrap();
        view.width(px(80.0));
        settled_semantic_snapshot(view.as_mut(), ctx, (400.0, 100.0)).unwrap();
        let accepted = view.get_base().world_bounds();
        assert!(ctx.motion_manager.update_animations().is_err());
        assert_eq!(view.layout.progress().get_val(), 0.0);
        assert_eq!(view.get_base().world_bounds(), accepted);
        view.configure_motion(ctx, MotionProps::new()).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[crate::macros::component(hierarchy:root {parent})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    parent: Motion<Parent>,
}

// Independent local deltas applied below a projecting parent double-scaled children.
// A child's projection must be resolved against the parent's current presentation.
#[test]
fn nested_layout_changes_preserve_the_childs_actual_old_rectangle() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(500.0)).height(px(200.0));
        fixture
            .parent
            .position(absolute())
            .inset_left(px(10.0))
            .width(px(100.0))
            .height(px(50.0));
        fixture
            .parent
            .view
            .child
            .position(absolute())
            .inset_left(px(20.0))
            .width(px(10.0))
            .height(px(10.0));
        let props = MotionProps::new()
            .layout(Layout::PositionAndSize)
            .transition(tween(100.0).easing(Ease::Linear));
        fixture.parent.configure_motion(ctx, props.clone()).unwrap();
        fixture
            .parent
            .view
            .child
            .configure_motion(ctx, props)
            .unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (500.0, 200.0)).unwrap();
        let old = fixture.parent.view.child.get_base().world_bounds();
        fixture.parent.inset_left(px(110.0)).width(px(200.0));
        fixture
            .parent
            .view
            .child
            .inset_left(px(40.0))
            .width(px(20.0));
        settled_semantic_snapshot(fixture.as_mut(), ctx, (500.0, 200.0)).unwrap();
        let actual = fixture.parent.view.child.get_base().world_bounds();
        assert!(
            (actual.x0 - old.x0).abs() < 0.001,
            "child moved: {old:?} -> {actual:?}"
        );
        assert!(
            (actual.width() - old.width()).abs() < 0.001,
            "child scaled twice: {old:?} -> {actual:?}"
        );
    });
}

#[crate::macros::component(hierarchy:root {wrapper {target}})]
struct HoistedMotion {
    #[child]
    root: Rect,
    #[child]
    wrapper: Rect,
    #[child]
    target: Motion<Rect>,
}

#[test]
fn positioned_descendant_motion_starts_from_the_previous_containing_block_position() {
    with_build_context(|ctx| {
        let mut view = HoistedMotion::build(ctx).unwrap();
        view.root.width(px(340.)).height(px(180.));
        view.wrapper
            .position(crate::lib::taffy::Position::Static)
            .margin_left(px(24.))
            .width(px(120.))
            .height(px(70.));
        view.target
            .position(absolute())
            .inset_left(px(32.))
            .width(px(20.))
            .height(px(18.));
        view.target
            .configure_motion(
                ctx,
                MotionProps::new()
                    .layout(Layout::Position)
                    .transition(tween(100.).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), ctx, (340., 180.)).unwrap();
        assert_eq!(view.target.get_base().world_bounds().x0, 32.);

        view.wrapper.margin_left(px(40.));
        view.target.inset_left(px(52.));
        settled_semantic_snapshot(view.as_mut(), ctx, (340., 180.)).unwrap();
        ctx.motion_manager.pause_all();
        for (ms, expected_x) in [(0, 32.), (50, 42.), (100, 52.)] {
            ctx.motion_manager
                .seek_component_animations(&view.target.id(), std::time::Duration::from_millis(ms))
                .unwrap();
            ctx.motion_manager.update_animations().unwrap();
            settled_semantic_snapshot(view.as_mut(), ctx, (340., 180.)).unwrap();
            assert!(
                (view.target.get_base().world_bounds().x0 - expected_x).abs() < 0.001,
                "t={ms} ms x={}",
                view.target.get_base().world_bounds().x0
            );
        }
    });
}
