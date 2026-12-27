use super::*;
use crate::{
    elements::Rect,
    motion::{Ease, LayoutGroup, tween},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
use std::time::Duration;

#[crate::macros::component(hierarchy:root {a b})]
struct Pair {
    #[child]
    root: Rect,
    #[child]
    a: Motion<Rect>,
    #[child]
    b: Motion<Rect>,
}
fn pair(ctx: &mut BuildContext<'_>) -> Box<Pair> {
    let mut pair = Pair::build(ctx).unwrap();
    pair.root.width(px(400.0)).height(px(100.0));
    pair.a
        .position(absolute())
        .inset_left(px(10.0))
        .width(px(40.0))
        .height(px(20.0));
    pair.b
        .position(absolute())
        .inset_left(px(110.0))
        .width(px(80.0))
        .height(px(20.0));
    pair
}
fn props() -> MotionProps {
    MotionProps::new()
        .layout_id("selection")
        .transition(tween(100.0).easing(Ease::Linear))
}
fn prepare(pair: &mut Pair, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(pair, ctx, (400.0, 100.0)).unwrap();
}
fn alpha(node: &Motion<Rect>) -> f64 {
    let node = node.controller.0.borrow();
    node.shared
        .as_ref()
        .unwrap()
        .state
        .alpha(node.values.get_val().get(Property::Opacity))
        .unwrap()
}

#[test]
fn shared_elements_handoff_geometry_alpha_and_pointer_ownership_before_paint() {
    with_build_context(|ctx| {
        let mut pair = pair(ctx);
        pair.a.configure_motion(ctx, props()).unwrap();
        prepare(pair.as_mut(), ctx);
        pair.b.configure_motion(ctx, props()).unwrap();
        prepare(pair.as_mut(), ctx);
        for node in [&pair.a, &pair.b] {
            assert!((node.get_base().world_bounds().x0 - 10.0).abs() < 1e-8);
            assert!((node.get_base().world_bounds().width() - 40.0).abs() < 1e-8);
        }
        assert_eq!(alpha(&pair.a), 1.0);
        assert_eq!(alpha(&pair.b), 0.0);
        assert!(!pair.a.contains_point((30.0, 10.0)).unwrap());
        assert!(pair.b.contains_point((30.0, 10.0)).unwrap());
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&pair.b.id(), Duration::from_millis(50))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(pair.as_mut(), ctx);
        for node in [&pair.a, &pair.b] {
            assert!(
                (node.get_base().world_bounds().x0 - 60.0).abs() < 1e-8,
                "{:?}",
                node.get_base().world_bounds()
            );
            assert!((node.get_base().world_bounds().width() - 60.0).abs() < 1e-8);
        }
        assert_eq!(alpha(&pair.a), 1.0);
        assert_eq!(alpha(&pair.b), 1.0);
        pair.b.controller().complete().unwrap();
        // Controller channels do not own layout projection; the real owner scope does.
        ctx.motion_manager
            .seek_component_animations(&pair.b.id(), Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(pair.as_mut(), ctx);
        assert_eq!(alpha(&pair.a), 0.0);
        assert_eq!(alpha(&pair.b), 1.0);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn independent_layout_groups_do_not_share_identical_ids() {
    let mut retained = None;
    with_build_context(|ctx| {
        let mut pair = pair(ctx);
        let a = LayoutGroup::new(ctx);
        let b = LayoutGroup::new(ctx);
        retained = Some(a.clone());
        pair.a
            .configure_motion(ctx, props().layout_group(&a))
            .unwrap();
        prepare(pair.as_mut(), ctx);
        pair.b
            .configure_motion(ctx, props().layout_group(&b))
            .unwrap();
        prepare(pair.as_mut(), ctx);
        assert_eq!(pair.a.get_base().world_bounds().x0, 10.0);
        assert_eq!(pair.b.get_base().world_bounds().x0, 110.0);
        assert_eq!(alpha(&pair.a), 1.0);
        assert_eq!(alpha(&pair.b), 1.0);
        assert!(!ctx.motion_manager.has_running_animations());
        with_build_context(|other| {
            let mut widget = Motion::<Rect>::build(other).unwrap();
            assert!(
                widget
                    .configure_motion(other, props().layout_group(&a))
                    .is_err()
            );
        });
    });
    assert!(!retained.unwrap().is_alive());
}

#[test]
fn disabling_crossfade_preserves_lead_alpha_and_equal_dependencies_skip_resume() {
    for equal_dependency in [false, true] {
        with_build_context(|ctx| {
            let mut pair = pair(ctx);
            pair.a
                .configure_motion(ctx, props().layout_dependency(7))
                .unwrap();
            prepare(pair.as_mut(), ctx);
            pair.b
                .configure_motion(
                    ctx,
                    props()
                        .layout_dependency(if equal_dependency { 7 } else { 8 })
                        .crossfade(false),
                )
                .unwrap();
            prepare(pair.as_mut(), ctx);
            assert_eq!(alpha(&pair.a), 0.0);
            assert_eq!(alpha(&pair.b), 1.0);
            assert_eq!(
                pair.b.get_base().world_bounds().x0,
                if equal_dependency { 110.0 } else { 10.0 }
            );
            assert_eq!(
                ctx.motion_manager.has_running_animations(),
                !equal_dependency
            );
        });
    }
}

#[test]
fn replacing_a_lead_or_retargeting_layout_resumes_its_current_projected_box() {
    for remove_lead in [false, true] {
        with_build_context(|ctx| {
            let mut pair = pair(ctx);
            pair.a.configure_motion(ctx, props()).unwrap();
            prepare(pair.as_mut(), ctx);
            pair.b.configure_motion(ctx, props()).unwrap();
            prepare(pair.as_mut(), ctx);
            ctx.motion_manager.pause_all();
            ctx.motion_manager
                .seek_component_animations(&pair.b.id(), Duration::from_millis(50))
                .unwrap();
            ctx.motion_manager.update_animations().unwrap();
            prepare(pair.as_mut(), ctx);
            let current = pair.b.get_base().world_bounds();
            if remove_lead {
                pair.b.configure_motion(ctx, MotionProps::new()).unwrap();
            } else {
                pair.b.inset_left(px(210.0)).width(px(100.0));
            }
            prepare(pair.as_mut(), ctx);
            let next = if remove_lead {
                pair.a.get_base().world_bounds()
            } else {
                pair.b.get_base().world_bounds()
            };
            assert!(
                (next.x0 - current.x0).abs() < 1e-8,
                "{current:?} -> {next:?}"
            );
            assert!((next.width() - current.width()).abs() < 1e-8);
        });
    }
}

#[test]
fn presence_keeps_the_old_shared_element_until_the_new_layout_animation_finishes() {
    use crate::motion::{AnimatePresence, PresenceChild};
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.width(px(300.0)).height(px(100.0));
        let child = |left, width| {
            PresenceChild::new::<Rect>(move |view, ctx| {
                view.position(absolute())
                    .inset_left(px(left))
                    .width(px(width))
                    .height(px(20.0));
                view.configure_motion(ctx, props())?;
                Ok(())
            })
        };
        host.reconcile([(1, child(10.0, 40.0))]).unwrap();
        // Native structural mutations commit at the next safe-phase snapshot, independently
        // of scene stabilization within one frame. Use the same mount phases as AnimatePresence.
        for _ in 0..3 {
            settled_semantic_snapshot(host.as_mut(), ctx, (300.0, 100.0)).unwrap();
        }
        let old = host.element(&1).unwrap();
        host.reconcile([(2, child(110.0, 80.0))]).unwrap();
        for _ in 0..3 {
            settled_semantic_snapshot(host.as_mut(), ctx, (300.0, 100.0)).unwrap();
        }
        let new = host.element(&2).unwrap();
        assert_eq!(host.element(&1), Some(old));
        assert!(ctx.tree.has_node(old));
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&new, Duration::from_millis(50))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(host.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert_eq!(
            host.element(&1),
            Some(old),
            "paused shared layout still owns the exit join"
        );
        ctx.motion_manager
            .seek_component_animations(&new, Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        for _ in 0..3 {
            settled_semantic_snapshot(host.as_mut(), ctx, (300.0, 100.0)).unwrap();
        }
        assert!(host.element(&1).is_none());
        assert!(!ctx.tree.has_node(old));
        assert_eq!(host.element(&2), Some(new));
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn shared_corners_and_rotation_follow_live_progress_and_interrupted_handoffs() {
    with_build_context(|ctx| {
        let mut pair = pair(ctx);
        pair.a
            .view
            .border_radius(crate::props::BorderRadius::all(2.0));
        pair.b
            .view
            .border_radius(crate::props::BorderRadius::all(8.0));
        pair.a
            .configure_motion(ctx, props().animate(crate::motion::visual().rotate(0.0)))
            .unwrap();
        prepare(pair.as_mut(), ctx);
        pair.b
            .configure_motion(ctx, props().animate(crate::motion::visual().rotate(90.0)))
            .unwrap();
        prepare(pair.as_mut(), ctx);
        let sampled = |node: &Motion<Rect>| {
            let node = node.controller.0.borrow();
            let values = super::super::shared_layout::Values {
                radius: Some([8.0; 4]),
                rotate: node.values.get_val().get(Property::Rotate),
            };
            node.shared
                .as_ref()
                .unwrap()
                .state
                .sample_values(values)
                .unwrap()
        };
        assert_eq!(sampled(&pair.b).radius, Some([2.0; 4]));
        assert_eq!(sampled(&pair.b).rotate, 0.0);
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&pair.b.id(), Duration::from_millis(50))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(pair.as_mut(), ctx);
        assert_eq!(sampled(&pair.b).radius, Some([5.0; 4]));
        assert_eq!(pair.b.controller().current(Property::Rotate).unwrap(), 45.0);
        assert_eq!(sampled(&pair.b).rotate, 22.5);
        // The own rotate tween is at 45 degrees; shared mix-values interpolates that live
        // endpoint at p=.5, yielding 22.5 degrees. Projection separately scales x by 60/80.
        let [a, b, _, _, _, _] = pair.b.get_base().world_transform().as_coeffs();
        assert!((a - 0.75 * std::f64::consts::FRAC_PI_8.cos()).abs() < 1e-8);
        assert!((b - std::f64::consts::FRAC_PI_8.sin()).abs() < 1e-8);
        pair.b.configure_motion(ctx, MotionProps::new()).unwrap();
        prepare(pair.as_mut(), ctx);
        let node = pair.a.controller.0.borrow();
        let mixed = node
            .shared
            .as_ref()
            .unwrap()
            .state
            .sample_values(super::super::shared_layout::Values {
                radius: Some([2.0; 4]),
                rotate: 0.0,
            })
            .unwrap();
        assert_eq!(mixed.radius, Some([5.0; 4]));
        assert_eq!(mixed.rotate, 22.5);
    });
}

#[test]
fn a_shared_uniform_radius_target_overrides_the_authored_corner_defaults() {
    with_build_context(|ctx| {
        let mut pair = pair(ctx);
        pair.a
            .view
            .border_radius(crate::props::BorderRadius::all(2.0));
        pair.a
            .configure_motion(
                ctx,
                props()
                    .initially_target()
                    .animate(crate::motion::visual().border_radius(12.0)),
            )
            .unwrap();
        prepare(pair.as_mut(), ctx);
        assert!(
            !pair.a.contains_point((11.0, 1.0)).unwrap(),
            "the uniform Motion radius must reach real hit/clip geometry"
        );
    });
}

#[test]
fn shared_corner_output_rejects_unrepresentable_progress_even_when_boxes_are_identical() {
    with_build_context(|ctx| {
        let mut pair = pair(ctx);
        pair.b.inset_left(px(10.0)).width(px(40.0));
        pair.a
            .view
            .border_radius(crate::props::BorderRadius::all(2.0));
        pair.b
            .view
            .border_radius(crate::props::BorderRadius::all(8.0));
        pair.a.configure_motion(ctx, props()).unwrap();
        prepare(pair.as_mut(), ctx);
        let transition = tween(100.0).easing(Ease::Custom(|p| if p > 0.0 { 1e40 } else { 0.0 }));
        pair.b
            .configure_motion(ctx, props().transition(transition))
            .unwrap();
        prepare(pair.as_mut(), ctx);
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&pair.b.id(), Duration::from_millis(50))
            .unwrap();
        assert!(
            ctx.motion_manager.update_animations().is_err(),
            "a finite f64 corner must still fit native f32 before progress commits"
        );
        assert_eq!(pair.b.layout.progress().get_val(), 0.0);
    });
}
