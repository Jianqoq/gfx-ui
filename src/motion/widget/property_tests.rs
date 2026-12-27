use super::*;
use crate::{
    elements::Rect,
    motion::{Ease, tween, visual},
    prelude::*,
    props::BorderRadius,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
fn prepare<W: Widget + StyleExt>(widget: &mut Motion<W>, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(widget, ctx, (300.0, 200.0)).unwrap();
}
#[test]
fn numeric_size_and_spacing_animate_real_taffy_layout_without_replacing_sources() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let width = StateCell::new(taffy::Dimension::length(40.0));
        widget.width(&width).height(px(20.0));
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().width(40.0).height(20.0).padding(0.0))
                    .animate(
                        visual()
                            .width(100.0)
                            .height(60.0)
                            .padding(10.0)
                            .margin_left(12.0)
                            .gap(6.0),
                    )
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(widget.as_mut(), ctx);
        let layout = ctx.tree.layout(widget.id()).unwrap();
        assert_eq!((layout.size.width, layout.size.height), (70.0, 40.0));
        assert_eq!(layout.padding.left, 5.0);
        assert_eq!(
            widget.style().width.get(),
            taffy::Dimension::length(40.0),
            "the authored reactive endpoint is preserved"
        );
        width.set(taffy::Dimension::length(80.0));
        widget
            .configure_motion(ctx, MotionProps::new().transition(tween(0.0)))
            .unwrap();
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(ctx.tree.layout(widget.id()).unwrap().size.width, 80.0);
        width.set(taffy::Dimension::length(90.0));
        prepare(widget.as_mut(), ctx);
        assert_eq!(ctx.tree.layout(widget.id()).unwrap().size.width, 90.0);
    });
}
#[test]
fn rounded_paint_and_backdrop_use_the_same_sampled_values_and_restore_live_styles() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(100.0)).height(px(60.0));
        let radius = StateCell::new(BorderRadius::all(4.0));
        let sigma = StateCell::new(2.0);
        widget.view.border_radius(&radius).backdrop_blur(&sigma);
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().border_radius(4.0).backdrop_blur(2.0))
                    .animate(visual().border_radius(20.0).backdrop_blur(10.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(widget.view.get_backdrop_blur(), Some(6.0));
        assert!(!widget.contains_point((1.0, 1.0)).unwrap());
        assert!(widget.contains_point((12.0, 2.0)).unwrap());
        radius.set(BorderRadius::all(8.0));
        sigma.set(3.0);
        widget
            .configure_motion(ctx, MotionProps::new().transition(tween(0.0)))
            .unwrap();
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(widget.view.get_backdrop_blur(), Some(3.0));
        assert_eq!(
            widget.view.motion_base_values().get(Property::BorderRadius),
            8.0
        );
    });
}
#[test]
fn unsupported_or_unrepresentable_properties_reject_the_whole_configuration() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        for target in [
            visual().x(100.0).path_length(0.5),
            visual().width(f64::MAX),
            visual().height(f64::NAN),
        ] {
            assert!(
                widget
                    .configure_motion(ctx, MotionProps::new().animate(target))
                    .is_err()
            );
        }
        assert_eq!(widget.controller().current(Property::X).unwrap(), 0.0);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[crate::macros::component(hierarchy:root {content})]
pub(super) struct Intrinsic {
    #[child]
    pub(super) root: Rect,
    #[child]
    pub(super) content: Rect,
}
#[crate::macros::component(hierarchy:root {body})]
pub(super) struct IntrinsicFixture {
    #[child]
    pub(super) root: Rect,
    #[child]
    pub(super) body: Motion<Intrinsic>,
}
#[test]
fn an_auto_authored_size_does_not_read_its_animated_output_back_as_its_resting_target() {
    with_build_context(|ctx| {
        let mut fixture = IntrinsicFixture::build(ctx).unwrap();
        fixture.root.width(px(300.0)).height(px(100.0));
        fixture.body.position(absolute()).height(px(20.0));
        fixture.body.view.content.width(px(40.0)).height(px(20.0));
        settled_semantic_snapshot(fixture.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert_eq!(ctx.tree.layout(fixture.body.id()).unwrap().size.width, 40.0);
        let transition = tween(100.0).easing(Ease::Linear);
        fixture
            .body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().width(40.0))
                    .animate(visual().width(100.0))
                    .transition(transition),
            )
            .unwrap();
        fixture.body.controller().pause().unwrap();
        fixture.body.controller().seek(50.0).unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (300.0, 100.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (300.0, 100.0)).unwrap();
        fixture
            .body
            .configure_motion(ctx, MotionProps::new().transition(transition))
            .unwrap();
        fixture.body.controller().pause().unwrap();
        fixture.body.controller().seek(50.0).unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (300.0, 100.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert_eq!(
            ctx.tree.layout(fixture.body.id()).unwrap().size.width,
            55.0,
            "70 must return towards intrinsic 40, not its own sampled 70"
        );
    });
}

#[test]
fn omitted_initial_animates_from_the_current_native_value() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(40.0)).height(px(20.0));
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0).width(100.0).opacity(0.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 0.0);
        assert_eq!(widget.controller().current(Property::Width).unwrap(), 40.0);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 1.0);
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::X).unwrap(), 50.0);
        assert_eq!(ctx.tree.layout(widget.id()).unwrap().size.width, 70.0);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 0.5);
    });
}

#[test]
fn an_explicit_target_initial_state_skips_only_the_mount_transition() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let props = MotionProps::new()
            .initially_target()
            .animate(visual().x(100.0).opacity(0.5))
            .transition(tween(100.0).easing(Ease::Linear));
        widget.configure_motion(ctx, props.clone()).unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::X).unwrap(), 100.0);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 0.5);
        assert!(!ctx.motion_manager.has_running_animations());
        widget
            .configure_motion(ctx, props.animate(visual().x(200.0).opacity(1.0)))
            .unwrap();
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::X).unwrap(), 150.0);
        assert_eq!(
            widget.controller().current(Property::Opacity).unwrap(),
            0.75
        );
    });
}

#[test]
fn a_finished_equal_target_does_not_restart_when_only_its_timing_changes() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().x(0.0))
                    .animate(visual().x(100.0))
                    .transition(tween(100.0)),
            )
            .unwrap();
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0))
                    .transition(tween(200.0)),
            )
            .unwrap();
        // Retired entries receive one ordinary cleanup/reassertion frame. No constant-value
        // driver may remain after that frame (the old implementation ran for another 200ms).
        ctx.motion_manager.update_animations().unwrap();
        assert!(
            !ctx.motion_manager.has_running_animations(),
            "equal settled targets must not create constant-value frame work"
        );
    });
}
#[test]
fn an_explicit_spring_velocity_animates_even_when_its_endpoints_are_equal() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let transition = gfx_motion::Transition {
            animation: gfx_motion::transition::Animation::Spring(gfx_motion::SpringOptions {
                velocity: 20.0,
                ..Default::default()
            }),
            ..gfx_motion::spring()
        };
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().x(0.0))
                    .animate(visual().x(0.0))
                    .transition(transition),
            )
            .unwrap();
        assert!(ctx.motion_manager.has_running_animations());
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert!(widget.controller().current(Property::X).unwrap() > 0.0);
    });
}

#[test]
fn target_initial_state_blocks_mount_velocity_but_later_velocity_changes_still_run() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let transition = gfx_motion::Transition {
            animation: gfx_motion::transition::Animation::Spring(gfx_motion::SpringOptions {
                velocity: 20.0,
                ..Default::default()
            }),
            ..gfx_motion::spring()
        };
        let props = MotionProps::new()
            .initially_target()
            .animate(visual().x(0.0))
            .transition(transition);
        widget.configure_motion(ctx, props.clone()).unwrap();
        prepare(widget.as_mut(), ctx);
        assert!(
            !ctx.motion_manager.has_running_animations(),
            "initial=false blocks the entire mount animation, including velocity"
        );
        widget
            .configure_motion(ctx, props.transition(transition.velocity(40.0)))
            .unwrap();
        assert!(ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn a_retired_equal_channel_still_releases_a_later_removed_target() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().x(0.0))
                    .animate(visual().x(100.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0))
                    .transition(tween(200.0).easing(Ease::Linear)),
            )
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new().transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 50.0);
    });
}

#[test]
fn nonuniform_scale_and_rotation_follow_the_pinned_css_transform_order() {
    let mut values = crate::motion::controller::Values::default();
    values.set(Property::ScaleX, 2.0);
    values.set(Property::Rotate, 90.0);
    let point = values.transform((0.0, 0.0)) * peniko::kurbo::Point::new(1.0, 0.0);
    // Motion emits scaleX(2) rotate(90deg): CSS composes scale * rotation.
    assert!(point.x.abs() < 1e-10);
    assert!((point.y - 1.0).abs() < 1e-10);
}

#[test]
fn percentage_gaps_use_the_container_content_axis_instead_of_its_parent() {
    with_build_context(|ctx| {
        let mut f = super::orchestration_tests::Fixture::build(ctx).unwrap();
        f.root.width(px(300.0)).height(px(200.0));
        f.parent
            .width(px(100.0))
            .height(px(80.0))
            .gap_width(pct(10.0))
            .gap_height(pct(25.0));
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        assert_eq!(f.parent.controller().current(Property::GapX).unwrap(), 10.0);
        assert_eq!(f.parent.controller().current(Property::GapY).unwrap(), 20.0);
    });
}
