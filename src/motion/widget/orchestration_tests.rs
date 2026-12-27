use super::*;
use crate::{
    elements::Rect,
    motion::{Ease, Variants, When, tween, visual},
    testing::{settled_semantic_snapshot, with_build_context},
};
#[crate::macros::component(hierarchy:root {first,second})]
pub(super) struct Children {
    #[child]
    pub(super) root: Rect,
    #[child]
    pub(super) first: Motion<Rect>,
    #[child]
    pub(super) second: Motion<Rect>,
}
#[crate::macros::component(hierarchy:root {parent})]
pub(super) struct Fixture {
    #[child]
    pub(super) root: Rect,
    #[child]
    pub(super) parent: Motion<Children>,
}
fn variants() -> Variants {
    [
        ("open".into(), visual().x(100.0)),
        ("closed".into(), visual().x(0.0)),
    ]
    .into()
}
pub(super) fn props() -> MotionProps {
    MotionProps::new()
        .variants(variants())
        .initial(visual().x(0.0))
        .transition(tween(100.0).easing(Ease::Linear))
}
pub(super) fn prepare(widget: &mut Fixture, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(widget, ctx, (300.0, 100.0)).unwrap();
}
fn fixture(ctx: &mut BuildContext<'_>, when: When) -> Box<Fixture> {
    let mut fixture = Fixture::build(ctx).unwrap();
    fixture
        .parent
        .configure_motion(ctx, props().animate_variant("open").when(when))
        .unwrap();
    fixture
        .parent
        .view
        .first
        .configure_motion(ctx, props())
        .unwrap();
    fixture
        .parent
        .view
        .second
        .configure_motion(ctx, props())
        .unwrap();
    prepare(&mut fixture, ctx);
    fixture
}
#[test]
fn before_children_waits_for_accepted_completion_and_preserves_initial_state() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx, When::BeforeChildren);
        let parent = f.parent.controller();
        let child = f.parent.view.first.controller();
        assert!(parent.is_animating());
        assert!(!child.is_animating());
        assert_eq!(child.current(Property::X).unwrap(), 0.0);
        parent.pause().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert!(
            !child.is_animating(),
            "a paused parent cannot release its children"
        );
        parent.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(parent.current(Property::X).unwrap(), 100.0);
        assert!(child.is_animating());
        child.complete().unwrap();
        f.parent.view.second.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(child.current(Property::X).unwrap(), 100.0);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn after_children_joins_all_children_and_delays_the_parent() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx, When::AfterChildren);
        let parent = f.parent.controller();
        assert!(!parent.is_animating());
        assert!(f.parent.view.first.controller().is_animating());
        f.parent.view.first.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert!(!parent.is_animating());
        f.parent.view.second.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert!(parent.is_animating());
        parent.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(parent.current(Property::X).unwrap(), 100.0);
    });
}
#[test]
fn child_delays_follow_document_order_and_explicit_zero_overrides_the_inherited_delay() {
    with_build_context(|ctx| {
        let mut f = Fixture::build(ctx).unwrap();
        f.parent
            .configure_motion(
                ctx,
                props()
                    .animate_variant("open")
                    .delay_children(20.0)
                    .stagger_children(50.0),
            )
            .unwrap();
        f.parent.view.first.configure_motion(ctx, props()).unwrap();
        f.parent.view.second.configure_motion(ctx, props()).unwrap();
        prepare(&mut f, ctx);
        // Seeking is in content time and intentionally excludes startup delay. Check the
        // installed native transition; Playback's injected-clock delay behavior is tested in core.
        assert_eq!(
            f.parent.view.first.controller().0.borrow().channels[&Property::X]
                .transition
                .playback
                .delay,
            20.0
        );
        assert_eq!(
            f.parent.view.second.controller().0.borrow().channels[&Property::X]
                .transition
                .playback
                .delay,
            70.0
        );
        f.parent
            .view
            .second
            .configure_motion(
                ctx,
                props().transition(tween(100.0).easing(Ease::Linear).delay(0.0)),
            )
            .unwrap();
        prepare(&mut f, ctx);
        let second = f.parent.view.second.controller();
        second.pause().unwrap();
        second.seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(second.current(Property::X).unwrap(), 50.0);
    });
}
#[test]
fn child_function_target_is_resolved_only_when_its_gate_opens() {
    use std::{cell::Cell, rc::Rc};
    with_build_context(|ctx| {
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let mut f = Fixture::build(ctx).unwrap();
        f.parent
            .configure_motion(
                ctx,
                props().animate_variant("open").when(When::BeforeChildren),
            )
            .unwrap();
        f.parent
            .view
            .first
            .configure_motion(
                ctx,
                props().variant_resolver("open", move |_| {
                    observed.set(observed.get() + 1);
                    Ok(visual().x(80.0))
                }),
            )
            .unwrap();
        prepare(&mut f, ctx);
        assert_eq!(calls.get(), 0);
        f.parent.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(calls.get(), 1);
        prepare(&mut f, ctx);
        assert_eq!(calls.get(), 1);
    });
}

#[test]
fn a_failed_deferred_start_retries_instead_of_consuming_its_join() {
    use std::{cell::Cell, rc::Rc};
    with_build_context(|ctx| {
        let reject = Rc::new(Cell::new(false));
        let fail = reject.clone();
        let mut f = Fixture::build(ctx).unwrap();
        let props = props()
            .animate_variant("open")
            .when(When::AfterChildren)
            .while_hover_variant("hover")
            .variant_resolver("hover", move |_| {
                if fail.replace(false) {
                    return Err(gfx_motion::Error::OutputRejected);
                }
                Ok(visual().opacity(0.5))
            });
        f.parent.configure_motion(ctx, props).unwrap();
        f.parent
            .view
            .first
            .configure_motion(ctx, self::props())
            .unwrap();
        prepare(&mut f, ctx);
        f.parent
            .controller()
            .set_active(ctx, AnimationType::Hover, true)
            .unwrap();
        prepare(&mut f, ctx);
        f.parent.view.first.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        reject.set(true);
        assert!(settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 100.0)).is_err());
        prepare(&mut f, ctx);
        assert!(f.parent.controller().is_animating());
        f.parent.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(f.parent.controller().current(Property::X).unwrap(), 100.0);
    });
}
#[test]
fn unrelated_hover_runs_while_animate_waits_and_keeps_its_property_priority() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx, When::AfterChildren);
        f.parent
            .configure_motion(
                ctx,
                props()
                    .animate_variant("open")
                    .when(When::AfterChildren)
                    .while_hover(visual().x(150.0)),
            )
            .unwrap();
        prepare(&mut f, ctx);
        let parent = f.parent.controller();
        parent.set_active(ctx, AnimationType::Hover, true).unwrap();
        prepare(&mut f, ctx);
        parent.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(parent.current(Property::X).unwrap(), 150.0);
        for child in [&f.parent.view.first, &f.parent.view.second] {
            child.controller().complete().unwrap();
        }
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(parent.current(Property::X).unwrap(), 150.0);
        parent.set_active(ctx, AnimationType::Hover, false).unwrap();
        prepare(&mut f, ctx);
        parent.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(parent.current(Property::X).unwrap(), 100.0);
    });
}

#[test]
fn a_rejected_plan_preserves_its_layer_and_unvisited_layers_for_retry() {
    use std::{cell::Cell, rc::Rc};
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let calls = Rc::new(Cell::new(0));
        let hover_calls = calls.clone();
        widget
            .configure_motion(
                ctx,
                props()
                    .animate_variant("closed")
                    .when(When::Together)
                    .while_hover_variant("hover")
                    .while_drag_variant("drag")
                    .variant_resolver("hover", move |_| {
                        let count = hover_calls.get();
                        hover_calls.set(count + 1);
                        Ok(visual().x(if count == 0 { f64::NAN } else { 80.0 }))
                    })
                    .variant_resolver("drag", |_| Ok(visual().opacity(0.5))),
            )
            .unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        let controller = widget.controller();
        controller
            .set_active(ctx, AnimationType::Hover, true)
            .unwrap();
        controller
            .set_active(ctx, AnimationType::Drag, true)
            .unwrap();
        assert!(settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).is_err());
        assert_eq!(calls.get(), 1);

        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert!(calls.get() >= 2);
        controller.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(controller.current(Property::X).unwrap(), 80.0);
        assert_eq!(controller.current(Property::Opacity).unwrap(), 0.5);
    });
}
#[test]
fn a_cancelled_parent_does_not_start_waiting_children_and_can_be_reconfigured() {
    with_build_context(|ctx| {
        let mut f = fixture(ctx, When::BeforeChildren);
        for channel in f.parent.controller().0.borrow().channels.values() {
            channel.handle.cancel().unwrap();
        }
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert!(!f.parent.view.first.controller().is_animating());
        assert!(
            f.parent
                .view
                .first
                .controller()
                .0
                .borrow()
                .suspended
                .is_empty()
        );
        f.parent
            .configure_motion(
                ctx,
                props().animate_variant("closed").when(When::BeforeChildren),
            )
            .unwrap();
        prepare(&mut f, ctx);
        f.parent.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut f, ctx);
        assert_eq!(
            f.parent
                .view
                .first
                .controller()
                .current(Property::X)
                .unwrap(),
            0.0
        );
    });
}

#[test]
fn orchestrated_initial_false_blocks_explicit_mount_velocity() {
    with_build_context(|ctx| {
        let mut f = Fixture::build(ctx).unwrap();
        f.parent
            .configure_motion(
                ctx,
                props()
                    .initially_target()
                    .animate_variant("open")
                    .when(When::BeforeChildren)
                    .transition(crate::motion::spring().velocity(20.0)),
            )
            .unwrap();
        f.parent.view.first.configure_motion(ctx, props()).unwrap();
        f.parent.view.second.configure_motion(ctx, props()).unwrap();
        prepare(&mut f, ctx);
        assert_eq!(f.parent.controller().current(Property::X).unwrap(), 100.0);
        assert!(!f.parent.controller().is_animating());
    });
}

#[test]
fn compiled_native_staggers_use_live_child_count_and_share_core_grid_easing() {
    use gfx_motion::timeline::{Stagger, StaggerOptions, StaggerOrigin};
    with_build_context(|ctx| {
        let options = StaggerOptions {
            from: StaggerOrigin::Last,
            ease: Some(Ease::EaseIn),
            grid: Some([2, 1]),
            ..Default::default()
        };
        let mut f = Fixture::build(ctx).unwrap();
        f.parent
            .configure_motion(
                ctx,
                props()
                    .animate_variant("open")
                    .delay_children(10.0)
                    .stagger_children_with(60.0, options),
            )
            .unwrap();
        f.parent.view.first.configure_motion(ctx, props()).unwrap();
        f.parent.view.second.configure_motion(ctx, props()).unwrap();
        prepare(&mut f, ctx);
        let expected = Stagger::new(60.0, 2, options).unwrap();
        for (index, child) in [
            f.parent.view.first.controller(),
            f.parent.view.second.controller(),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                child.0.borrow().channels[&Property::X]
                    .transition
                    .playback
                    .delay,
                10.0 + expected.delay(index).unwrap()
            );
        }
        assert!(
            f.parent
                .configure_motion(ctx, props().stagger_children_with(f64::NAN, options))
                .is_err()
        );
    });
}
