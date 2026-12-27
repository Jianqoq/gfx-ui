use super::*;
use crate::{
    elements::Rect,
    motion::{Ease, Variants, tween, visual},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};

#[crate::macros::component(hierarchy:root {child})]
struct Group {
    #[child]
    root: Rect,
    #[child]
    child: Motion<Rect>,
}
#[crate::macros::component(hierarchy:root {parent})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    parent: Motion<Group>,
}
fn variants() -> Variants {
    [
        ("closed".into(), visual().x(0.0).opacity(0.0)),
        ("open".into(), visual().x(100.0).opacity(1.0)),
        ("hover".into(), visual().x(150.0)),
        ("exit".into(), visual().opacity(0.0)),
    ]
    .into()
}
fn prepare(fixture: &mut Fixture, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(fixture, ctx, (300.0, 100.0)).unwrap();
}
#[test]
fn labels_resolve_in_each_child_and_parent_gestures_preserve_property_priority() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture.root.width(px(300.0)).height(px(100.0));
        fixture.parent.view.child.width(px(40.0)).height(px(20.0));
        fixture
            .parent
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial_variant("closed")
                    .animate_variant("open")
                    .while_hover_variant("hover")
                    .exit_variant("exit"),
            )
            .unwrap();
        fixture
            .parent
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variants(variants())
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        prepare(&mut fixture, ctx);
        let control = fixture.parent.view.child.controller();
        assert_eq!(control.current(Property::X).unwrap(), 0.0);
        assert_eq!(control.current(Property::Opacity).unwrap(), 0.0);
        control.pause().unwrap();
        control.seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut fixture, ctx);
        assert_eq!(control.current(Property::X).unwrap(), 50.0);
        prepare(&mut fixture, ctx);
        assert!(
            !ctx.motion_manager.has_running_animations(),
            "unchanged inherited labels cannot restart a paused track"
        );
        ctx.redraw_signal.set(false);
        fixture
            .parent
            .controller()
            .set_active(ctx, AnimationType::Hover, true)
            .unwrap();
        assert!(
            ctx.redraw_signal.get(),
            "a label-only parent must wake descendant preparation"
        );
        prepare(&mut fixture, ctx);
        control.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(control.current(Property::X).unwrap(), 150.0);
        assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
        fixture
            .parent
            .controller()
            .set_active(ctx, AnimationType::Exit, true)
            .unwrap();
        prepare(&mut fixture, ctx);
        control.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(control.current(Property::X).unwrap(), 150.0);
        assert_eq!(control.current(Property::Opacity).unwrap(), 0.0);
        fixture
            .parent
            .controller()
            .set_active(ctx, AnimationType::Exit, false)
            .unwrap();
        fixture
            .parent
            .controller()
            .set_active(ctx, AnimationType::Hover, false)
            .unwrap();
        prepare(&mut fixture, ctx);
        control.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(control.current(Property::X).unwrap(), 100.0);
        assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    });
}
#[test]
fn explicit_child_animate_replaces_inherited_animate_and_inherit_false_starts_a_new_scope() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture
            .parent
            .configure_motion(ctx, MotionProps::new().animate_variant("open"))
            .unwrap();
        fixture
            .parent
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variants(variants())
                    .initially_target()
                    .animate(visual().opacity(0.6)),
            )
            .unwrap();
        prepare(&mut fixture, ctx);
        let control = fixture.parent.view.child.controller();
        assert_eq!(control.current(Property::X).unwrap(), 0.0);
        assert_eq!(control.current(Property::Opacity).unwrap(), 0.6);
        fixture
            .parent
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variants(variants())
                    .inherit(false)
                    .animate_variant("closed")
                    .transition(tween(0.0)),
            )
            .unwrap();
        prepare(&mut fixture, ctx);
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(control.current(Property::X).unwrap(), 0.0);
        assert_eq!(control.current(Property::Opacity).unwrap(), 0.0);
        fixture
            .parent
            .configure_motion(ctx, MotionProps::new().animate_variant("hover"))
            .unwrap();
        prepare(&mut fixture, ctx);
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(control.current(Property::X).unwrap(), 0.0);
    });
}
#[test]
fn named_variants_are_validated_atomically_before_deferred_preparation() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let invalid: Variants = [("bad".into(), visual().x(f64::NAN))].into();
        assert!(
            widget
                .configure_motion(
                    ctx,
                    MotionProps::new().variants(invalid).animate_variant("bad")
                )
                .is_err()
        );
        assert!(!ctx.motion_manager.has_running_animations());
        assert_eq!(widget.controller().current(Property::X).unwrap(), 0.0);
    });
}
#[crate::macros::component(hierarchy:root {middle})]
struct Outer {
    #[child]
    root: Rect,
    #[child]
    middle: Motion<Group>,
}
#[test]
fn closest_controlling_ancestor_stops_outer_labels_and_active_gestures() {
    with_build_context(|ctx| {
        let mut outer = Motion::<Outer>::build(ctx).unwrap();
        outer
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate_variant("open")
                    .while_hover_variant("hover"),
            )
            .unwrap();
        outer
            .view
            .middle
            .configure_motion(ctx, MotionProps::new().animate_variant("closed"))
            .unwrap();
        outer
            .view
            .middle
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variants(variants())
                    .transition(tween(0.0)),
            )
            .unwrap();
        settled_semantic_snapshot(outer.as_mut(), ctx, (300.0, 100.0)).unwrap();
        let child = outer.view.middle.view.child.controller();
        assert_eq!(child.current(Property::X).unwrap(), 0.0);
        outer
            .controller()
            .set_active(ctx, AnimationType::Hover, true)
            .unwrap();
        settled_semantic_snapshot(outer.as_mut(), ctx, (300.0, 100.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(
            child.current(Property::X).unwrap(),
            0.0,
            "outer hover cannot cross a controlling variant node"
        );
    });
}
#[test]
fn releasing_a_gesture_restores_the_initial_base_when_animate_does_not_define_that_property() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().x(20.0))
                    .while_hover(visual().x(100.0))
                    .transition(tween(0.0)),
            )
            .unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 20.0);
        widget
            .controller()
            .set_active(ctx, AnimationType::Hover, true)
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 100.0);
        widget
            .controller()
            .set_active(ctx, AnimationType::Hover, false)
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 20.0);
    });
}

#[test]
fn a_controlling_child_does_not_inherit_an_outer_initial_variant() {
    with_build_context(|ctx| {
        let mut fixture = Fixture::build(ctx).unwrap();
        fixture
            .parent
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial_variant("closed")
                    .animate_variant("open"),
            )
            .unwrap();
        fixture
            .parent
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variants(variants())
                    .animate_variant("open")
                    .transition(tween(100.0)),
            )
            .unwrap();
        prepare(&mut fixture, ctx);
        assert_eq!(
            fixture
                .parent
                .view
                .child
                .controller()
                .current(Property::Opacity)
                .unwrap(),
            1.0,
            "a controller starts its own scope, including initial state"
        );
    });
}
