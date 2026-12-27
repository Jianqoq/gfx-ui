use super::*;
use crate::{
    elements::Rect,
    testing::{
        layout_node_count, pointer_handler_counts, settled_semantic_snapshot, with_build_context,
    },
};
use gfx_motion::{Ease, tween, variants::visual};

#[test]
fn omitted_transition_uses_motion_property_defaults() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().opacity(0.0).x(0.0).scale(1.0))
                    .animate(visual().opacity(1.0).x(100.0).scale(0.0)),
            )
            .unwrap();
        let controller = widget.controller();
        controller.pause().unwrap();
        controller.seek(150.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        // Root cause: a generic spring default bypassed Motion's per-property policy.
        let opacity = Ease::CubicBezier(0.25, 0.1, 0.35, 1.0).sample(0.5).unwrap();
        assert!((controller.current(Property::Opacity).unwrap() - opacity).abs() < 1e-12);
        let x = gfx_motion::Spring::new(
            0.0,
            100.0,
            gfx_motion::SpringOptions::default()
                .stiffness(500.0)
                .damping(25.0)
                .rest_speed(10.0),
        )
        .unwrap()
        .sample(150.0)
        .value;
        assert!((controller.current(Property::X).unwrap() - x).abs() < 1e-12);
        let scale = gfx_motion::Spring::new(
            1.0,
            0.0,
            gfx_motion::SpringOptions::default()
                .stiffness(550.0)
                .damping(2.0 * 550.0_f64.sqrt())
                .rest_speed(10.0),
        )
        .unwrap()
        .sample(150.0)
        .value;
        assert!((controller.current(Property::ScaleX).unwrap() - scale).abs() < 1e-12);
    });
}

// A reusable component may already animate its root. Adding Motion<Component> must retain
// both modifiers without adding a Taffy node or erasing the inner variant ancestor.
#[test]
fn nested_motion_wrappers_inherit_variants_without_changing_layout_identity() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Motion<Rect>>::build(ctx).unwrap();
        assert_eq!(widget.id(), widget.view.id());
        let nodes = layout_node_count(ctx);
        widget
            .configure_motion(ctx, MotionProps::new().animate_variant("open"))
            .unwrap();
        widget
            .view
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variants([("open".into(), visual().opacity(0.4))].into())
                    .transition(tween(100.0)),
            )
            .unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (200.0, 100.0)).unwrap();
        widget.view.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(
            widget.view.controller().current(Property::Opacity).unwrap(),
            0.4
        );
        assert_eq!(layout_node_count(ctx), nodes);
        widget
            .controller()
            .set_active(ctx, AnimationType::Exit, true)
            .unwrap();
        let subtree = super::super::registry::Registry::get(ctx)
            .subtree(ctx.tree, widget.id())
            .unwrap();
        assert_eq!(
            subtree.len(),
            2,
            "both controller lifetimes belong to the physical subtree"
        );
    });
}

#[test]
fn retained_motion_controller_retires_with_its_native_owner_context() {
    let mut retained = None;
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0))
                    .transition(tween(100.0)),
            )
            .unwrap();
        retained = Some(widget.controller());
    });
    let controller = retained.unwrap();
    assert!(!controller.is_alive());
    assert!(controller.current(Property::X).unwrap().is_finite());
    assert!(controller.pause().is_err());
}

#[test]
fn native_context_retirement_breaks_resolver_cycles_outside_the_controller_borrow() {
    use std::{cell::Cell, rc::Rc};
    struct Payload(super::super::MotionController, Rc<Cell<bool>>);
    impl Drop for Payload {
        fn drop(&mut self) {
            assert!(!self.0.is_alive());
            assert!(self.0.current(Property::X).unwrap().is_finite());
            self.1.set(true);
        }
    }
    let released = Rc::new(Cell::new(false));
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let payload = Payload(widget.controller(), released.clone());
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .variant_resolver("rest", move |_| {
                        let _ = &payload;
                        Ok(visual().x(1.0))
                    })
                    .animate_variant("rest"),
            )
            .unwrap();
    });
    assert!(released.get());
}

#[test]
fn keyboard_tap_is_opt_in_and_supplies_upstream_focusability_without_idle_tasks() {
    use crate::{interaction::flags::Interaction, motion::Drag};
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(ctx.scene.keyboard_observers.is_none());
        widget
            .configure_motion(ctx, MotionProps::new().drag(Drag::X))
            .unwrap();
        assert!(
            ctx.scene.keyboard_observers.is_none(),
            "drag-only input is not keyboard tap"
        );
        assert!(
            !widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::FOCUSABLE)
        );
        widget
            .configure_motion(ctx, MotionProps::new().while_tap(visual().opacity(0.5)))
            .unwrap();
        assert!(ctx.scene.keyboard_observers.is_some());
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::FOCUSABLE)
        );
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::FOCUSABLE),
            "upstream press leaves its added tabindex after listener cleanup"
        );
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn keyboard_tap_reconfiguration_retires_only_its_handlers_and_never_revives_an_old_press() {
    use crate::{
        input::{Key, KeyInput, ModifiersState, NamedKey},
        interaction::WindowKeyEvent,
        prelude::px,
    };
    fn frame(widget: &mut Motion<Rect>, ctx: &mut BuildContext<'_>) {
        settled_semantic_snapshot(widget, ctx, (200.0, 100.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(widget, ctx, (200.0, 100.0)).unwrap();
    }
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(80.0)).height(px(40.0));
        widget.view.on_focused(ctx, |_| Ok(()));
        widget.view.on_blurred(ctx, |_| Ok(()));
        let props = MotionProps::new()
            .while_tap(visual().opacity(0.5))
            .transition(tween(0.0));
        widget.configure_motion(ctx, props.clone()).unwrap();
        frame(widget.as_mut(), ctx);
        ctx.scene.set_focus_root(widget.id());
        ctx.scene.set_focused_state(widget.id(), true);
        frame(widget.as_mut(), ctx);
        let enter = KeyInput::pressed(Key::Named(NamedKey::Enter));
        let owner = widget.id();
        let notify = |ctx: &BuildContext<'_>| {
            ctx.scene
                .keyboard_observers
                .as_ref()
                .unwrap()
                .notify(
                    WindowKeyEvent::Input {
                        input: &enter,
                        target: Some(owner),
                        modifiers: ModifiersState::empty(),
                    },
                    |_| true,
                )
                .unwrap();
        };
        // Keep the callback independent of a mutable Widget borrow during native preparation.
        notify(ctx);
        frame(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 0.5);
        widget
            .configure_motion(ctx, MotionProps::new().transition(tween(0.0)))
            .unwrap();
        frame(widget.as_mut(), ctx);
        assert_eq!(ctx.event_hooks.on_focused.callback_count(&widget.id()), 1);
        assert_eq!(ctx.event_hooks.on_blurred.callback_count(&widget.id()), 1);
        notify(ctx);
        frame(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 1.0);
        widget.configure_motion(ctx, props.clone()).unwrap();
        ctx.event_hooks.on_focused.remove(&widget.id());
        widget.view.on_focused(ctx, |_| Ok(()));
        widget.configure_motion(ctx, props.clone()).unwrap();
        widget.configure_motion(ctx, props).unwrap();
        assert_eq!(ctx.event_hooks.on_focused.callback_count(&widget.id()), 2);
        assert_eq!(ctx.event_hooks.on_blurred.callback_count(&widget.id()), 2);
        frame(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 1.0);
        notify(ctx);
        frame(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 0.5);
    });
}

#[test]
fn keyboard_observer_owner_retirement_releases_resources_even_if_its_handle_survives() {
    use crate::interaction::WindowKeyEvent;
    use std::rc::Rc;
    with_build_context(|ctx| {
        let mut widget = Rect::build(ctx).unwrap();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let observer = ctx
            .keyboard_observer(widget.id(), move |_| {
                let _ = &resource;
                Ok(())
            })
            .unwrap();
        assert!(!observer.is_enabled());
        observer.set_enabled(true);
        widget.drop_widget(ctx).unwrap();
        assert!(!observer.is_alive());
        assert!(weak.upgrade().is_none());
        assert!(!observer.set_enabled(true));
        ctx.scene
            .keyboard_observers
            .as_ref()
            .unwrap()
            .notify(WindowKeyEvent::Cancelled, |_| true)
            .unwrap();
    });
}

#[test]
fn wrapper_keeps_one_native_layout_node_and_reconfiguration_is_idempotent() {
    with_build_context(|ctx| {
        let before = layout_node_count(ctx);
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        assert_eq!(layout_node_count(ctx), before + 1);
        assert_eq!(widget.id(), widget.view.id());
        let props = MotionProps::new()
            .initial(visual().opacity(0.0))
            .animate(visual().opacity(1.0))
            .transition(tween(100.0));
        widget.configure_motion(ctx, props.clone()).unwrap();
        let handle = widget.controller.0.borrow().channels[&Property::Opacity]
            .handle
            .clone();
        widget.configure_motion(ctx, props).unwrap();
        assert!(handle.is_alive());
        assert_eq!(layout_node_count(ctx), before + 1);
    });
}
#[test]
fn unused_gestures_register_no_handlers_or_animation_tasks() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(ctx, MotionProps::new().animate(visual().opacity(1.0)))
            .unwrap();
        let counts = pointer_handler_counts(ctx, widget.id());
        assert_eq!(counts.hovered, 0);
        assert_eq!(counts.hovered_out, 0);
        assert!(ctx.scene.motion_hover.get(widget.id()).is_none());
        assert_eq!(counts.drag_started, 0);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn removing_feedback_retires_only_its_handlers_and_clears_stale_active_state() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.view.on_hovered(ctx, |_| Ok(()));
        ctx.observe_focused(widget.id(), |_| Ok(())).unwrap();
        ctx.event_hooks.on_drag_started(widget.id(), |_| Ok(()));
        let props = MotionProps::new()
            .while_hover(visual().opacity(0.5))
            .while_focus(visual().scale(1.1))
            .while_drag(visual().x(10.0));
        widget.configure_motion(ctx, props.clone()).unwrap();
        for kind in [
            AnimationType::Hover,
            AnimationType::Focus,
            AnimationType::Drag,
        ] {
            widget.controller.set_active(ctx, kind, true).unwrap();
        }
        assert_eq!(ctx.event_hooks.on_hovered.callback_count(&widget.id()), 1);
        assert!(ctx.scene.motion_hover.get(widget.id()).is_some());
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(ctx.scene.motion_hover.get(widget.id()).is_none());
        assert_eq!(
            ctx.event_hooks.on_hovered.callback_count(&widget.id()),
            1,
            "keep the component callback, retire Motion's observer"
        );
        assert_eq!(
            ctx.event_hooks.on_hovered_out.callback_count(&widget.id()),
            0
        );
        assert_eq!(ctx.event_hooks.on_focused.callback_count(&widget.id()), 1);
        assert_eq!(ctx.event_hooks.on_blurred.callback_count(&widget.id()), 0);
        assert_eq!(
            ctx.event_hooks.on_drag_started.callback_count(&widget.id()),
            1
        );
        assert_eq!(
            ctx.event_hooks.on_drag_ended.callback_count(&widget.id()),
            0
        );
        for kind in [
            AnimationType::Hover,
            AnimationType::Focus,
            AnimationType::Drag,
        ] {
            assert!(!widget.controller.0.borrow().active.contains(&kind));
        }
        widget.configure_motion(ctx, props).unwrap();
        assert_eq!(ctx.event_hooks.on_hovered.callback_count(&widget.id()), 1);
        assert_eq!(
            ctx.event_hooks.on_hovered_out.callback_count(&widget.id()),
            0
        );
        assert!(ctx.scene.motion_hover.get(widget.id()).is_some());
    });
}
#[test]
fn removing_feedback_does_not_resolve_an_accepted_descriptor_twice() {
    use std::{cell::Cell, rc::Rc};
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(ctx, MotionProps::new().while_hover(visual().opacity(0.5)))
            .unwrap();
        widget
            .controller
            .set_active(ctx, AnimationType::Hover, true)
            .unwrap();
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let props = MotionProps::new()
            .variant_resolver("rest", move |_| {
                observed.set(observed.get() + 1);
                if observed.get() > 1 {
                    return Err(gfx_motion::Error::OutputRejected);
                }
                Ok(visual().opacity(1.0))
            })
            .animate_variant("rest");
        assert!(widget.configure_motion(ctx, props).is_ok());
        assert_eq!(calls.get(), 1);
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Hover)
        );
    });
}
#[test]
fn feedback_lease_is_independent_of_replacing_component_hover_handlers() {
    use std::rc::Rc;
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let props = MotionProps::new().while_hover(visual().opacity(0.5));
        widget.configure_motion(ctx, props.clone()).unwrap();
        let original = Rc::downgrade(&ctx.scene.motion_hover.get(widget.id()).unwrap());
        widget.view.on_hovered(ctx, |_| Ok(()));
        ctx.event_hooks.on_hovered.remove(&widget.id());
        widget.configure_motion(ctx, props.clone()).unwrap();
        widget.configure_motion(ctx, props).unwrap();
        assert!(Rc::ptr_eq(
            &original.upgrade().unwrap(),
            &ctx.scene.motion_hover.get(widget.id()).unwrap()
        ));
        assert_eq!(ctx.event_hooks.on_hovered.callback_count(&widget.id()), 0);
        assert_eq!(
            ctx.event_hooks.on_hovered_out.callback_count(&widget.id()),
            0
        );
    });
}
#[test]
fn feedback_releases_its_hover_capability_and_preserves_late_authored_pointer_tracking() {
    use crate::interaction::flags::Interaction;
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let props = MotionProps::new().while_hover(visual().opacity(0.5));
        widget.configure_motion(ctx, props.clone()).unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::HOVERABLE)
        );
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(
            !widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::HOVERABLE)
        );
        widget.configure_motion(ctx, props).unwrap();
        widget.interaction_handle().set_pointer_tracking(true);
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::HOVERABLE | Interaction::MOUSE_MOVE)
        );
    });
}
#[test]
fn tap_supplies_upstream_focusability_and_preserves_authored_press_handlers_after_removal() {
    use crate::{input::MouseButton, interaction::flags::Interaction};
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(ctx, MotionProps::new().while_tap(visual().opacity(0.5)))
            .unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::PRESSABLE)
        );
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::FOCUSABLE)
        );
        assert_eq!(
            ctx.event_hooks.on_mouse_down.callback_count(&widget.id()),
            0
        );
        assert_eq!(ctx.event_hooks.on_mouse_up.callback_count(&widget.id()), 0);
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::PRESSABLE)
        );
        assert!(!ctx.motion_manager.has_running_animations());
        // A raw handler added after feedback owns its own input capability.
        widget
            .configure_motion(ctx, MotionProps::new().while_tap(visual().opacity(0.5)))
            .unwrap();
        widget
            .view
            .on_mouse_down(ctx, MouseButton::Left, |_| Ok(()));
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::PRESSABLE)
        );
        assert_eq!(
            ctx.event_hooks.on_mouse_down.callback_count(&widget.id()),
            1
        );
    });
}
#[test]
fn tap_removal_preserves_a_focus_target_authored_after_motion_configuration() {
    use crate::interaction::flags::Interaction;
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(ctx, MotionProps::new().while_tap(visual().opacity(0.5)))
            .unwrap();
        widget.interaction_handle().set_focus_target(true);
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        let flags = widget.get_base().get_interaction().get();
        assert!(flags.contains(Interaction::PRESSABLE));
        assert!(flags.contains(Interaction::FOCUSABLE));
    });
}
#[test]
fn an_authored_focus_change_does_not_disable_a_declared_tap_surface() {
    use crate::interaction::flags::Interaction;
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.interaction_handle().set_focus_target(true);
        widget
            .configure_motion(ctx, MotionProps::new().while_tap(visual().opacity(0.5)))
            .unwrap();
        widget.interaction_handle().set_focus_target(false);
        widget.before_compute_layout(ctx, true).unwrap();
        assert!(
            widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::PRESSABLE)
        );
        widget.configure_motion(ctx, MotionProps::new()).unwrap();
        assert!(
            !widget
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::PRESSABLE)
        );
    });
}
#[test]
fn drag_feedback_observes_drag_without_making_a_static_widget_draggable() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(ctx, MotionProps::new().while_drag(visual().opacity(0.5)))
            .unwrap();
        assert!(
            !widget
                .get_base()
                .get_interaction()
                .get()
                .contains(crate::interaction::flags::Interaction::DRAGGABLE)
        );
        assert_eq!(pointer_handler_counts(ctx, widget.id()).drag_started, 1);
    });
}
#[test]
fn sampled_motion_updates_real_hit_geometry_and_unmount_retires_old_handles() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .width(taffy::Dimension::length(50.0))
            .height(taffy::Dimension::length(30.0));
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().x(0.0))
                    .animate(visual().x(100.0))
                    .transition(tween(100.0)),
            )
            .unwrap();
        let handle = widget.controller.0.borrow().channels[&Property::X]
            .handle
            .clone();
        handle.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(&mut *widget, ctx, (500.0, 500.0)).unwrap();
        assert!(!widget.contains_point((10.0, 10.0)).unwrap());
        assert!(widget.contains_point((110.0, 10.0)).unwrap());
        widget.drop_widget(ctx).unwrap();
        assert!(!handle.is_alive());
        assert!(!widget.controller().is_alive());
        assert!(handle.play().is_err());
    });
}
#[test]
fn a_controller_rejects_another_window_even_when_numeric_element_ids_match() {
    with_build_context(|a| {
        let mut widget = Motion::<Rect>::build(a).unwrap();
        widget
            .configure_motion(
                a,
                MotionProps::new()
                    .animate(visual().opacity(1.0))
                    .while_hover(visual().opacity(0.5)),
            )
            .unwrap();
        let controller = widget.controller();
        with_build_context(|b| {
            let other = Rect::build(b).unwrap();
            assert_eq!(other.id(), widget.id());
            assert!(
                controller
                    .set_active(b, AnimationType::Hover, true)
                    .is_err()
            );
            assert!(!b.motion_manager.has_running_animations());
        });
    });
}
#[test]
fn repeated_configuration_cannot_resurrect_an_unmounted_wrapper() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let props = MotionProps::new().animate(visual().opacity(1.0));
        widget.configure_motion(ctx, props.clone()).unwrap();
        widget.drop_widget(ctx).unwrap();
        assert!(widget.configure_motion(ctx, props).is_err());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[crate::macros::component(hierarchy:root {child})]
struct LayoutFixture {
    #[child]
    root: Rect,
    #[child]
    child: Motion<Rect>,
}
#[test]
fn layout_projection_preserves_the_old_visual_position_and_disabling_retires_it() {
    use crate::prelude::*;
    with_build_context(|ctx| {
        let mut fixture = LayoutFixture::build(ctx).unwrap();
        fixture.root.width(px(200.0)).height(px(100.0));
        fixture
            .child
            .view
            .position(absolute())
            .inset_left(px(10.0))
            .width(px(40.0))
            .height(px(20.0));
        fixture
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .layout(Layout::Position)
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (200.0, 100.0)).unwrap();
        fixture.child.view.inset_left(px(110.0));
        settled_semantic_snapshot(fixture.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!((fixture.child.get_base().world_bounds().x0 - 10.0).abs() < 0.001);
        assert!(ctx.motion_manager.has_running_animations());
        fixture
            .child
            .configure_motion(ctx, MotionProps::new())
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
        settled_semantic_snapshot(fixture.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!((fixture.child.get_base().world_bounds().x0 - 110.0).abs() < 0.001);
    });
}
#[test]
fn rejected_configuration_leaves_all_tracks_and_the_descriptor_unchanged() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let before = MotionProps::new().animate(visual().opacity(1.0));
        widget.configure_motion(ctx, before.clone()).unwrap();
        let invalid = MotionProps::new()
            .animate(visual().x(100.0).opacity(0.0))
            .transition(tween(100.0))
            .property_transition(
                Property::Opacity,
                gfx_motion::spring().stiffness(1e308).mass(1e-308),
            );
        assert!(widget.configure_motion(ctx, invalid).is_err());
        assert!(!ctx.motion_manager.has_running_animations());
        assert_eq!(widget.controller.0.borrow().props, before);
    });
}
