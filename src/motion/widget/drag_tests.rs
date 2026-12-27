//! Native geometry, shared pointer lifetime, interruption and resource ownership.
use super::*;
use crate::{
    elements::Rect,
    input::MouseButton,
    interaction::{WindowPointer, flags::Interaction, mouse_handler::MouseEvent},
    motion::{AxisConstraints, Drag, DragConstraints, PanPhase, tween, visual},
    prelude::*,
    scene::scene::SceneEvent,
    testing::{settled_semantic_snapshot, with_build_context},
    window::{
        platform_event_loop::NativeEventLoop,
        platform_window::{PlatformWindow, PlatformWindowOptions},
    },
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

fn window() -> (NativeEventLoop<()>, Arc<PlatformWindow>) {
    let events = NativeEventLoop::new().unwrap();
    let window = PlatformWindow::create(
        events.handle(),
        PlatformWindowOptions {
            title: "Motion native drag regression",
            inner_size: Some((300, 300)),
            minimum_inner_size: (0, 0),
            position: None,
            resizable: false,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    (events, window)
}
fn prepare<W: Widget + StyleExt>(widget: &mut Motion<W>, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(widget, ctx, (300.0, 300.0)).unwrap();
    ctx.motion_manager.update_animations().unwrap();
    settled_semantic_snapshot(widget, ctx, (300.0, 300.0)).unwrap();
}
fn dispatch<W: Widget + StyleExt>(
    widget: &mut Motion<W>,
    ctx: &mut BuildContext<'_>,
    window: &PlatformWindow,
    position: (f32, f32),
    event: MouseEvent,
    settle: bool,
) -> SceneEvent {
    let moved = matches!(event, MouseEvent::Move);
    ctx.scene.set_mouse_position(position);
    let result = ctx
        .scene
        .handle_mouse_event_with_root(event, ctx.tree, window, widget)
        .unwrap();
    ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
    if moved {
        ctx.scene
            .pointer_observers
            .notify(
                WindowPointer::new(
                    position,
                    ctx.scene.pointer_target(),
                    ctx.tree,
                    ctx.scene.held_pointer_buttons(),
                )
                .with_click_suppression(&ctx.scene.primary_click_suppressed),
                |_| true,
            )
            .unwrap();
    }
    if settle {
        prepare(widget, ctx);
    }
    result
}
fn down<W: Widget + StyleExt>(
    widget: &mut Motion<W>,
    ctx: &mut BuildContext<'_>,
    window: &PlatformWindow,
    point: (f32, f32),
) {
    dispatch(
        widget,
        ctx,
        window,
        point,
        MouseEvent::Down {
            button: MouseButton::Left,
        },
        true,
    );
}
fn moved<W: Widget + StyleExt>(
    widget: &mut Motion<W>,
    ctx: &mut BuildContext<'_>,
    window: &PlatformWindow,
    point: (f32, f32),
) {
    dispatch(widget, ctx, window, point, MouseEvent::Move, true);
}
fn up<W: Widget + StyleExt>(
    widget: &mut Motion<W>,
    ctx: &mut BuildContext<'_>,
    window: &PlatformWindow,
    point: (f32, f32),
) -> SceneEvent {
    dispatch(
        widget,
        ctx,
        window,
        point,
        MouseEvent::Up {
            button: MouseButton::Left,
        },
        true,
    )
}
fn has_click(event: &SceneEvent) -> bool {
    match event {
        SceneEvent::Clicked(_) | SceneEvent::Activated(_) => true,
        SceneEvent::MultiEvent(events) => events.iter().any(has_click),
        _ => false,
    }
}
fn has_up(event: &SceneEvent) -> bool {
    match event {
        SceneEvent::MouseUp(_) => true,
        SceneEvent::MultiEvent(events) => events.iter().any(has_up),
        _ => false,
    }
}
fn setup(ctx: &mut BuildContext<'_>, props: MotionProps) -> Box<Motion<Rect>> {
    let mut widget = Motion::<Rect>::build(ctx).unwrap();
    widget.width(px(80.0)).height(px(80.0));
    widget.configure_motion(ctx, props).unwrap();
    prepare(&mut widget, ctx);
    ctx.scene.set_focus_root(widget.id());
    widget
}
#[test]
fn drag_replaces_axis_writer_updates_hit_geometry_and_suppresses_only_its_click() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let props = MotionProps::new()
            .initial(visual().x(20.0))
            .animate(visual().x(20.0))
            .drag(Drag::X)
            .drag_momentum(false)
            .while_drag(visual().opacity(0.5))
            .transition(tween(0.0));
        let mut widget = setup(ctx, props.clone());
        widget
            .get_base_mut()
            .add_interaction(Interaction::CLICKABLE);
        prepare(&mut widget, ctx);
        down(&mut widget, ctx, &window, (30.0, 20.0));
        moved(&mut widget, ctx, &window, (80.0, 20.0));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 70.0);
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 0.5);
        let release = up(&mut widget, ctx, &window, (80.0, 20.0));
        assert!(has_up(&release));
        assert!(!has_click(&release));
        widget.configure_motion(ctx, props).unwrap();
        prepare(&mut widget, ctx);
        assert_eq!(
            widget.controller().current(Property::X).unwrap(),
            70.0,
            "stable declaration must not restart the retired writer"
        );
        assert_eq!(widget.get_base().world_bounds().x0, 70.0);
        assert!(!ctx.motion_manager.has_running_animations());
        down(&mut widget, ctx, &window, (80.0, 20.0));
        assert!(
            has_click(&up(&mut widget, ctx, &window, (80.0, 20.0))),
            "a subsequent click has a fresh suppression flag"
        );
    });
}
#[test]
fn coalesced_final_move_is_flushed_before_release_even_without_an_intermediate_frame() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(
            ctx,
            MotionProps::new().drag(Drag::Both).drag_momentum(false),
        );
        down(&mut widget, ctx, &window, (20.0, 20.0));
        for point in [(25.0, 25.0), (30.0, 35.0), (70.0, 90.0)] {
            dispatch(&mut widget, ctx, &window, point, MouseEvent::Move, false);
        }
        up(&mut widget, ctx, &window, (70.0, 90.0));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 50.0);
        assert_eq!(widget.controller().current(Property::Y).unwrap(), 70.0);
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
    });
}
#[test]
fn direction_lock_rigid_constraints_and_snap_release_use_one_motion_scope() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let bounds = AxisConstraints::new(Some(-10.0), Some(20.0)).unwrap();
        let mut widget = setup(
            ctx,
            MotionProps::new()
                .drag(Drag::Both)
                .drag_direction_lock(true)
                .drag_constraints(DragConstraints {
                    x: bounds,
                    y: bounds,
                })
                .drag_elastic(0.0)
                .drag_snap_to_origin(Drag::Y)
                .drag_momentum(false),
        );
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (28.0, 28.0));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 0.0);
        moved(&mut widget, ctx, &window, (45.0, 50.0));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 0.0);
        assert_eq!(widget.controller().current(Property::Y).unwrap(), 20.0);
        up(&mut widget, ctx, &window, (45.0, 50.0));
        widget.controller().complete().unwrap();
        prepare(&mut widget, ctx);
        assert_eq!(widget.controller().current(Property::Y).unwrap(), 0.0);
    });
}
#[test]
fn drag_lifetime_follows_the_last_real_button_and_capture_cancellation() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(ctx, MotionProps::new().drag(Drag::X).drag_momentum(false));
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (40.0, 20.0));
        dispatch(
            &mut widget,
            ctx,
            &window,
            (250.0, 250.0),
            MouseEvent::Down {
                button: MouseButton::Other(7),
            },
            true,
        );
        up(&mut widget, ctx, &window, (250.0, 250.0));
        assert!(
            widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        dispatch(
            &mut widget,
            ctx,
            &window,
            (250.0, 250.0),
            MouseEvent::Up {
                button: MouseButton::Other(7),
            },
            true,
        );
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        down(&mut widget, ctx, &window, (40.0, 20.0));
        moved(&mut widget, ctx, &window, (60.0, 20.0));
        ctx.scene.cancel_input_transactions();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        prepare(&mut widget, ctx);
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn removing_drag_releases_manual_axes_and_new_targets_can_take_control() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(
            ctx,
            MotionProps::new().drag(Drag::Both).drag_momentum(false),
        );
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (50.0, 60.0));
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0).y(120.0))
                    .transition(tween(0.0)),
            )
            .unwrap();
        prepare(&mut widget, ctx);
        assert_eq!(widget.controller().current(Property::X).unwrap(), 100.0);
        assert_eq!(widget.controller().current(Property::Y).unwrap(), 120.0);
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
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
fn pan_callbacks_are_borrow_free_and_owner_removal_retires_captured_resources() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(ctx, MotionProps::new());
        let resource = Rc::new(());
        let observed = Rc::downgrade(&resource);
        let phases = Rc::new(RefCell::new(Vec::new()));
        let output = phases.clone();
        let control = widget.controller();
        widget
            .on_pan(ctx, move |_, event| {
                std::hint::black_box(&resource);
                assert!(control.current(Property::X).unwrap().is_finite());
                output.borrow_mut().push(event.phase);
                Ok(())
            })
            .unwrap();
        prepare(&mut widget, ctx);
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (40.0, 20.0));
        up(&mut widget, ctx, &window, (250.0, 250.0));
        assert_eq!(
            &*phases.borrow(),
            &[
                PanPhase::SessionStart,
                PanPhase::Start,
                PanPhase::Move,
                PanPhase::End,
                PanPhase::SessionEnd
            ]
        );
        widget.drop_widget(ctx).unwrap();
        assert!(observed.upgrade().is_none());
    });
}
#[test]
fn drag_controls_reject_foreign_windows_and_retire_with_the_owner() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(
            ctx,
            MotionProps::new()
                .drag(Drag::X)
                .drag_listener(false)
                .drag_momentum(false),
        );
        let controls = widget.drag_controls(ctx).unwrap();
        with_build_context(|foreign| {
            assert!(controls.start(foreign, super::super::Point::ZERO).is_err())
        });
        down(&mut widget, ctx, &window, (20.0, 20.0));
        controls
            .start(ctx, super::super::Point::new(20.0, 20.0))
            .unwrap();
        prepare(&mut widget, ctx);
        moved(&mut widget, ctx, &window, (60.0, 20.0));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 40.0);
        controls.cancel(ctx).unwrap();
        prepare(&mut widget, ctx);
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        widget.drop_widget(ctx).unwrap();
        assert!(!controls.is_alive());
        assert!(controls.stop(ctx).is_err());
    });
}
#[test]
fn drag_transition_completion_does_not_wait_for_unrelated_repeating_animation() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut transition = tween(100.0);
        transition.playback.repeat = None;
        let mut widget = setup(
            ctx,
            MotionProps::new()
                .initial(visual().opacity(0.5))
                .animate(visual().opacity(1.0))
                .transition(transition)
                .drag(Drag::X)
                .drag_momentum(false),
        );
        let phases = Rc::new(RefCell::new(Vec::new()));
        let output = phases.clone();
        widget
            .on_drag(ctx, move |_, event| {
                output.borrow_mut().push(event.phase);
                Ok(())
            })
            .unwrap();
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (40.0, 20.0));
        up(&mut widget, ctx, &window, (40.0, 20.0));
        assert!(phases.borrow().contains(&PanPhase::TransitionEnd));
    });
}
#[test]
fn a_failed_gesture_callback_releases_feedback_and_axis_leases() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(ctx, MotionProps::new().drag(Drag::X).drag_momentum(false));
        widget
            .on_drag(ctx, |_, event| {
                if event.phase == PanPhase::Move {
                    anyhow::bail!("authored drag failure");
                }
                Ok(())
            })
            .unwrap();
        down(&mut widget, ctx, &window, (20.0, 20.0));
        dispatch(
            &mut widget,
            ctx,
            &window,
            (50.0, 20.0),
            MouseEvent::Move,
            false,
        );
        assert!(widget.before_compute_layout(ctx, true).is_err());
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0))
                    .transition(tween(0.0)),
            )
            .unwrap();
        prepare(&mut widget, ctx);
        assert_eq!(widget.controller().current(Property::X).unwrap(), 100.0);
    });
}
#[test]
fn pan_without_the_drag_listener_preserves_component_click_semantics() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(ctx, MotionProps::new().drag(Drag::X).drag_listener(false));
        widget.on_pan(ctx, |_, _| Ok(())).unwrap();
        widget
            .get_base_mut()
            .add_interaction(Interaction::CLICKABLE);
        prepare(&mut widget, ctx);
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (40.0, 20.0));
        assert!(has_click(&up(&mut widget, ctx, &window, (40.0, 20.0))));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 0.0);
    });
}
#[crate::macros::component(hierarchy:root {child})]
struct DragGroup {
    #[child]
    root: Rect,
    #[child]
    child: Motion<Rect>,
}
#[test]
fn nested_drag_uses_innermost_native_hit_ancestry_independent_of_prepare_order() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut parent = Motion::<DragGroup>::build(ctx).unwrap();
        parent.width(px(200.0)).height(px(200.0));
        parent.view.child.width(px(80.0)).height(px(80.0));
        parent
            .configure_motion(ctx, MotionProps::new().drag(Drag::X).drag_momentum(false))
            .unwrap();
        parent
            .view
            .child
            .configure_motion(ctx, MotionProps::new().drag(Drag::X).drag_momentum(false))
            .unwrap();
        prepare(&mut parent, ctx);
        ctx.scene.set_focus_root(parent.id());
        down(&mut parent, ctx, &window, (20.0, 20.0));
        moved(&mut parent, ctx, &window, (50.0, 20.0));
        assert_eq!(parent.controller().current(Property::X).unwrap(), 0.0);
        assert_eq!(
            parent.view.child.controller().current(Property::X).unwrap(),
            30.0
        );
        assert!(
            !parent
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        assert!(
            parent
                .view
                .child
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        up(&mut parent, ctx, &window, (50.0, 20.0));
    });
}
#[test]
fn referenced_parent_constraints_follow_resize_and_parent_scale() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut parent = Motion::<DragGroup>::build(ctx).unwrap();
        parent.width(px(200.0)).height(px(200.0));
        parent.view.child.width(px(80.0)).height(px(80.0));
        parent.configure_motion(ctx, MotionProps::new()).unwrap();
        let props = MotionProps::new()
            .drag(Drag::X)
            .drag_momentum(false)
            .drag_elastic(0.0)
            .drag_constraints_ref(parent.controller().drag_constraint_ref());
        parent
            .view
            .child
            .configure_motion(ctx, props.clone())
            .unwrap();
        prepare(&mut parent, ctx);
        ctx.scene.set_focus_root(parent.id());
        down(&mut parent, ctx, &window, (20.0, 20.0));
        moved(&mut parent, ctx, &window, (220.0, 20.0));
        assert_eq!(
            parent.view.child.controller().current(Property::X).unwrap(),
            120.0
        );
        parent.view.child.configure_motion(ctx, props).unwrap();
        prepare(&mut parent, ctx);
        assert!(
            parent
                .view
                .child
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag),
            "unchanged authored constraints do not cancel a measured reference"
        );
        parent.width(px(100.0));
        prepare(&mut parent, ctx);
        assert_eq!(
            parent.view.child.controller().current(Property::X).unwrap(),
            20.0
        );
        up(&mut parent, ctx, &window, (220.0, 20.0));
    });
    with_build_context(|ctx| {
        let mut parent = Motion::<DragGroup>::build(ctx).unwrap();
        parent.width(px(200.0)).height(px(200.0));
        parent.view.child.width(px(80.0)).height(px(80.0));
        parent
            .configure_motion(ctx, MotionProps::new().initial(visual().scale(2.0)))
            .unwrap();
        parent
            .view
            .child
            .configure_motion(
                ctx,
                MotionProps::new()
                    .drag(Drag::X)
                    .drag_momentum(false)
                    .drag_elastic(0.0)
                    .drag_constraints_ref(parent.controller().drag_constraint_ref()),
            )
            .unwrap();
        prepare(&mut parent, ctx);
        ctx.scene.set_focus_root(parent.id());
        down(&mut parent, ctx, &window, (10.0, 10.0));
        moved(&mut parent, ctx, &window, (50.0, 10.0));
        assert_eq!(
            parent.view.child.controller().current(Property::X).unwrap(),
            20.0,
            "physical movement is converted through the parent basis exactly once"
        );
        up(&mut parent, ctx, &window, (50.0, 10.0));
    });
}
#[test]
fn constraint_references_reject_foreign_scopes_and_cancel_when_the_source_unmounts() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut container = setup(ctx, MotionProps::new());
        container.width(px(200.0));
        prepare(&mut container, ctx);
        let reference = container.controller().drag_constraint_ref();
        let mut widget = setup(
            ctx,
            MotionProps::new()
                .drag(Drag::X)
                .drag_momentum(false)
                .drag_constraints_ref(reference.clone()),
        );
        with_build_context(|foreign| {
            let mut other = Motion::<Rect>::build(foreign).unwrap();
            assert!(
                other
                    .configure_motion(
                        foreign,
                        MotionProps::new()
                            .drag(Drag::X)
                            .drag_constraints_ref(reference.clone())
                    )
                    .is_err()
            );
        });
        let self_ref = widget.controller().drag_constraint_ref();
        assert!(
            widget
                .configure_motion(
                    ctx,
                    MotionProps::new()
                        .drag(Drag::X)
                        .drag_constraints_ref(self_ref)
                )
                .is_err()
        );
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (50.0, 20.0));
        assert!(
            widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        container.drop_widget(ctx).unwrap();
        prepare(&mut widget, ctx);
        assert!(
            !widget
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::Drag)
        );
        assert!(
            widget
                .drag_controls(ctx)
                .unwrap()
                .start(ctx, super::super::Point::ZERO)
                .is_err()
        );
    });
}
#[test]
fn retained_unmounted_drag_widgets_do_not_keep_constraint_subscriptions_alive() {
    with_build_context(|ctx| {
        let container = Motion::<Rect>::build(ctx).unwrap();
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .drag(Drag::X)
                    .drag_constraints_ref(container.controller().drag_constraint_ref()),
            )
            .unwrap();
        widget.drop_widget(ctx).unwrap();
        ctx.redraw_signal.set(false);
        container
            .controller
            .0
            .borrow()
            .geometry
            .as_ref()
            .unwrap()
            .bounds
            .set(Some(peniko::kurbo::Rect::new(0.0, 0.0, 200.0, 200.0)));
        assert!(
            !ctx.redraw_signal.get(),
            "an actually removed gesture owner must not request another frame when its old constraint moves"
        );
    });
}
#[test]
fn release_velocity_uses_motion_drag_inertia_defaults_and_retarget_retires_that_driver() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = setup(ctx, MotionProps::new().drag(Drag::X));
        let velocity = Rc::new(RefCell::new(None));
        let output = velocity.clone();
        widget
            .on_drag(ctx, move |_, event| {
                if event.phase == PanPhase::End {
                    *output.borrow_mut() = Some(event.info.velocity.x);
                }
                Ok(())
            })
            .unwrap();
        down(&mut widget, ctx, &window, (20.0, 20.0));
        moved(&mut widget, ctx, &window, (40.0, 20.0));
        moved(&mut widget, ctx, &window, (60.0, 20.0));
        up(&mut widget, ctx, &window, (60.0, 20.0));
        let velocity = velocity.borrow().unwrap();
        let mut expected = gfx_motion::Inertia::new(
            40.0,
            gfx_motion::InertiaOptions {
                velocity,
                time_constant: 750.0,
                bounce_stiffness: 200.0,
                bounce_damping: 40.0,
                rest_delta: 1.0,
                rest_speed: Some(10.0),
                ..Default::default()
            },
        )
        .unwrap();
        let old = widget.controller.0.borrow().channels[&Property::X]
            .handle
            .clone();
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        let actual = widget.controller().current(Property::X).unwrap();
        let expected = expected.sample(50.0).value;
        assert!((actual - expected).abs() < expected.abs().max(1.0) * 1e-10);
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().x(100.0))
                    .transition(tween(0.0)),
            )
            .unwrap();
        prepare(&mut widget, ctx);
        assert!(!old.is_alive());
        assert_eq!(widget.controller().current(Property::X).unwrap(), 100.0);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn drag_controls_can_snap_the_center_to_an_external_cursor_before_the_first_move() {
    with_build_context(|ctx| {
        let (_events, window) = window();
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(100.0)).height(px(40.0));
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .drag(Drag::Both)
                    .drag_listener(false)
                    .drag_momentum(false),
            )
            .unwrap();
        prepare(widget.as_mut(), ctx);
        let controls = widget.drag_controls(ctx).unwrap();
        down(widget.as_mut(), ctx, window.as_ref(), (250.0, 150.0));
        controls
            .start_with_options(
                ctx,
                crate::motion::Point::new(250.0, 150.0),
                crate::motion::DragStartOptions {
                    snap_to_cursor: true,
                },
            )
            .unwrap();
        prepare(widget.as_mut(), ctx);
        assert_eq!(widget.controller().current(Property::X).unwrap(), 200.0);
        assert_eq!(widget.controller().current(Property::Y).unwrap(), 130.0);
        moved(widget.as_mut(), ctx, window.as_ref(), (270.0, 170.0));
        assert_eq!(widget.controller().current(Property::X).unwrap(), 220.0);
        assert_eq!(widget.controller().current(Property::Y).unwrap(), 150.0);
        controls.cancel(ctx).unwrap();
        prepare(widget.as_mut(), ctx);
    });
}

#[test]
fn an_unmounted_drag_widget_releases_its_captured_target_modifier() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .drag(Drag::X)
                    .drag_transition(crate::motion::DragTransition {
                        modify_target: Some(crate::motion::DragTargetModifier::new(
                            move |_, target| {
                                std::hint::black_box(&resource);
                                Ok(target)
                            },
                        )),
                        ..Default::default()
                    }),
            )
            .unwrap();
        prepare(widget.as_mut(), ctx);
        let controls = widget.drag_controls(ctx).unwrap();
        widget.drop_widget(ctx).unwrap();
        assert!(!controls.is_alive());
        assert!(
            weak.upgrade().is_none(),
            "native input snapshots cannot retain callbacks after actual unmount"
        );
    });
}
