use super::property_tests::IntrinsicFixture;
use super::*;
use crate::{
    motion::{Ease, tween, visual},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
fn frame(f: &mut IntrinsicFixture, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(f, ctx, (300.0, 200.0)).unwrap();
}
fn fixture(ctx: &mut BuildContext<'_>) -> Box<IntrinsicFixture> {
    let mut f = IntrinsicFixture::build(ctx).unwrap();
    f.root.width(px(300.0)).height(px(200.0));
    f.body.position(absolute());
    f.body.view.content.width(px(80.0)).height(px(40.0));
    f
}
fn linear() -> crate::motion::Transition {
    tween(100.0).easing(Ease::Linear)
}
#[test]
fn intrinsic_auto_to_numeric_uses_real_initial_layout_even_before_the_first_scene() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().width(160.0))
                    .transition(linear()),
            )
            .unwrap();
        f.body.controller().pause().unwrap();
        f.body.controller().seek(50.0).unwrap();
        frame(&mut f, ctx);
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 120.0);
        assert_eq!(f.body.style().width.get(), taffy::Dimension::auto());
    });
}
#[test]
fn numeric_to_auto_measures_final_padding_and_releases_to_live_intrinsic_content() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        f.body.width(px(160.0));
        frame(&mut f, ctx);
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().padding(10.0))
                    .width_auto()
                    .transition(linear()),
            )
            .unwrap();
        f.body.controller().pause().unwrap();
        f.body.controller().seek(50.0).unwrap();
        frame(&mut f, ctx);
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 130.0);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().padding.left, 5.0);
        f.body.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 100.0);
        f.body.view.content.width(px(120.0));
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 140.0);
        assert_eq!(f.body.controller().current(Property::Width).unwrap(), 140.0);
        assert_eq!(f.body.style().width.get(), taffy::Dimension::length(160.0));
        f.body
            .configure_motion(ctx, MotionProps::new().transition(tween(0.0)))
            .unwrap();
        frame(&mut f, ctx);
        f.body.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 160.0);
    });
}
#[test]
fn auto_mount_block_waits_for_measurement_without_exposing_or_starting_a_transition() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        f.body.width(px(160.0));
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initially_target()
                    .width_auto()
                    .height_auto()
                    .transition(crate::motion::spring().velocity(50.0)),
            )
            .unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 80.0);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.height, 40.0);
        assert!(!f.body.controller().is_animating());
    });
}
#[test]
fn a_replaced_measurement_does_not_commit_an_obsolete_target_and_seek_rejects_nan_when_empty() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        assert!(f.body.controller().seek(f64::NAN).is_err());
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().width(160.0))
                    .transition(linear()),
            )
            .unwrap();
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().width(240.0))
                    .transition(linear()),
            )
            .unwrap();
        frame(&mut f, ctx);
        f.body.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 240.0);
    });
}

#[test]
fn parent_auto_size_completion_releases_children_through_the_same_accepted_join() {
    use super::orchestration_tests::{Fixture, prepare, props};
    with_build_context(|ctx| {
        let mut f = Fixture::build(ctx).unwrap();
        f.root.width(px(300.0)).height(px(100.0));
        f.parent.width(px(160.0));
        f.parent.view.first.width(px(40.0)).height(px(20.0));
        f.parent.view.second.width(px(40.0)).height(px(20.0));
        f.parent
            .configure_motion(
                ctx,
                props()
                    .animate_variant("open")
                    .width_auto()
                    .when(crate::motion::When::BeforeChildren),
            )
            .unwrap();
        f.parent.view.first.configure_motion(ctx, props()).unwrap();
        f.parent.view.second.configure_motion(ctx, props()).unwrap();
        prepare(&mut f, ctx);
        assert!(f.parent.controller().is_animating());
        assert!(!f.parent.view.second.controller().is_animating());
        f.parent.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert!(!f.parent.controller().is_animating());
        assert!(f.parent.view.second.controller().is_animating());
    });
}

#[test]
fn intrinsic_measurement_uses_css_content_dimensions_for_content_box_sizing() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        f.body.style_mut().box_sizing = taffy::BoxSizing::ContentBox.into();
        f.body.pad_left(px(10.0)).pad_right(px(10.0));
        frame(&mut f, ctx);
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().width(160.0))
                    .transition(linear()),
            )
            .unwrap();
        f.body.controller().pause().unwrap();
        f.body.controller().seek(50.0).unwrap();
        frame(&mut f, ctx);
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(f.body.controller().current(Property::Width).unwrap(), 120.0);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.width, 140.0);
    });
}
#[crate::macros::component(hierarchy:root {parent {child {content}}})]
struct Coupled {
    #[child]
    root: crate::elements::Rect,
    #[child]
    parent: Motion<crate::elements::Rect>,
    #[child]
    child: Motion<crate::elements::Rect>,
    #[child]
    content: crate::elements::Rect,
}
#[test]
fn nested_auto_endpoints_are_measured_together_from_the_final_subtree() {
    with_build_context(|ctx| {
        let mut f = Coupled::build(ctx).unwrap();
        f.root.width(px(300.0)).height(px(200.0));
        f.parent
            .position(absolute())
            .width(px(80.0))
            .height(px(80.0));
        f.child.height(px(60.0));
        f.content.height(px(40.0));
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        for child in [&mut f.parent, &mut f.child] {
            child
                .configure_motion(ctx, MotionProps::new().height_auto().transition(linear()))
                .unwrap();
        }
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        f.parent.controller().complete().unwrap();
        f.child.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        assert_eq!(ctx.tree.layout(f.parent.id()).unwrap().size.height, 40.0);
        assert_eq!(ctx.tree.layout(f.child.id()).unwrap().size.height, 40.0);
    });
}

#[test]
fn rejected_feedback_during_measurement_preserves_the_accepted_pending_request() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        f.body.height(px(100.0));
        frame(&mut f, ctx);
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .height_auto()
                    .variant_resolver("invalid", |_| Ok(visual().opacity(f64::NAN)))
                    .while_hover_variant("invalid")
                    .transition(linear()),
            )
            .unwrap();
        assert!(
            f.body
                .controller()
                .set_active(ctx, crate::motion::AnimationType::Hover, true)
                .is_err()
        );
        frame(&mut f, ctx);
        f.body.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(ctx.tree.layout(f.body.id()).unwrap().size.height, 40.0);
    });
}

#[test]
fn queued_measurement_controls_follow_a_superseding_numeric_target() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx);
        f.body.width(px(160.0));
        frame(&mut f, ctx);
        f.body
            .configure_motion(ctx, MotionProps::new().width_auto().transition(linear()))
            .unwrap();
        f.body.controller().pause().unwrap();
        f.body.controller().seek(50.0).unwrap();
        f.body
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().width(240.0))
                    .transition(linear()),
            )
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        frame(&mut f, ctx);
        assert_eq!(f.body.controller().current(Property::Width).unwrap(), 200.0);
    });
}
