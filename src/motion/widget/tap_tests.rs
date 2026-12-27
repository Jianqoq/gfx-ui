//! Exercise Motion through the shared window pointer stream and real native hit resolution.
use super::*;
use crate::{
    elements::Rect,
    input::MouseButton,
    interaction::mouse_handler::MouseEvent,
    motion::{tween, visual},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
    window::{
        platform_event_loop::NativeEventLoop,
        platform_window::{PlatformWindow, PlatformWindowOptions},
    },
};
use std::sync::Arc;

pub(super) fn window() -> (NativeEventLoop<()>, Arc<PlatformWindow>) {
    let events = NativeEventLoop::new().unwrap();
    let window = PlatformWindow::create(
        events.handle(),
        PlatformWindowOptions {
            title: "Motion pointer feedback regression",
            inner_size: Some((200, 200)),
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
fn props() -> MotionProps {
    MotionProps::new()
        .while_tap(visual().opacity(0.5))
        .transition(tween(0.0))
}
fn prepare(widget: &mut Motion<Rect>, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(widget, ctx, (200.0, 200.0)).unwrap();
    ctx.motion_manager.update_animations().unwrap();
    settled_semantic_snapshot(widget, ctx, (200.0, 200.0)).unwrap();
}
fn input(
    widget: &mut Motion<Rect>,
    ctx: &mut BuildContext<'_>,
    window: &PlatformWindow,
    position: (f32, f32),
    event: MouseEvent,
) {
    ctx.scene.set_mouse_position(position);
    ctx.scene
        .handle_mouse_event_with_root(event, ctx.tree, window, widget)
        .unwrap();
    ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
    prepare(widget, ctx);
}
fn pressed(widget: &Motion<Rect>) -> bool {
    widget
        .controller
        .0
        .borrow()
        .active
        .contains(&AnimationType::Tap)
}

#[test]
fn shared_pointer_lifetime_keeps_feedback_until_the_last_button_releases() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(50.0)).height(px(50.0));
        widget.configure_motion(ctx, props()).unwrap();
        prepare(widget.as_mut(), ctx);
        ctx.scene.set_focus_root(widget.id());
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        assert!(pressed(&widget));
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 0.5);
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Down {
                button: MouseButton::Right,
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Left,
            },
        );
        assert!(
            pressed(&widget),
            "a raw Left release is not the final pointer release"
        );
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Right,
            },
        );
        assert!(!pressed(&widget));
        assert_eq!(widget.controller().current(Property::Opacity).unwrap(), 1.0);
        assert!(!ctx.motion_manager.has_running_animations());
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Down {
                button: MouseButton::Other(7),
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Left,
            },
        );
        assert!(pressed(&widget));
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Other(7),
            },
        );
        assert!(!pressed(&widget));
    });
}

#[test]
fn removing_and_readding_tap_does_not_resume_a_stale_pointer_transaction() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(50.0)).height(px(50.0));
        widget.configure_motion(ctx, props()).unwrap();
        prepare(widget.as_mut(), ctx);
        ctx.scene.set_focus_root(widget.id());
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        assert!(pressed(&widget));
        widget
            .configure_motion(ctx, MotionProps::new().transition(tween(0.0)))
            .unwrap();
        prepare(&mut widget, ctx);
        assert!(!pressed(&widget));
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Down {
                button: MouseButton::Right,
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Left,
            },
        );
        widget.configure_motion(ctx, props()).unwrap();
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        assert!(!pressed(&widget));
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Right,
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Up {
                button: MouseButton::Left,
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        assert!(pressed(&widget));
        widget.drop_widget(ctx).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn a_secondary_left_press_does_not_start_tap_and_cancellation_clears_feedback() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        widget.width(px(50.0)).height(px(50.0));
        widget.configure_motion(ctx, props()).unwrap();
        prepare(widget.as_mut(), ctx);
        ctx.scene.set_focus_root(widget.id());
        input(
            &mut widget,
            ctx,
            &window,
            (150.0, 150.0),
            MouseEvent::Down {
                button: MouseButton::Right,
            },
        );
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        assert!(!pressed(&widget));
        ctx.scene.cancel_input_transactions();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        prepare(&mut widget, ctx);
        input(
            &mut widget,
            ctx,
            &window,
            (20.0, 20.0),
            MouseEvent::Down {
                button: MouseButton::Left,
            },
        );
        assert!(pressed(&widget));
        widget.interaction_handle().set_enabled(false);
        ctx.scene.cancel_input_transactions();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        prepare(&mut widget, ctx);
        assert!(!pressed(&widget));
        assert!(!ctx.motion_manager.has_running_animations());
        widget.drop_widget(ctx).unwrap();
        assert!(!widget.controller().is_alive());
    });
}
