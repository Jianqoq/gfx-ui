//! Real native hit paths drive Motion independently of ordinary hover event routing.
use super::{tap_tests::window, *};
use crate::{
    elements::Rect,
    input::MouseButton,
    interaction::mouse_handler::MouseEvent,
    motion::{tween, visual},
    prelude::*,
    scene::scene::SceneEvent,
    testing::{settled_semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};

#[crate::macros::component(hierarchy: parent { child })]
struct Nested {
    #[child]
    parent: Motion<Rect>,
    #[child]
    child: Motion<Rect>,
}

fn hover_props() -> MotionProps {
    MotionProps::new()
        .while_hover(visual().opacity(0.5))
        .transition(tween(0.0))
}

fn prepare(widget: &mut impl Widget, ctx: &mut BuildContext<'_>) {
    settled_semantic_snapshot(widget, ctx, (200.0, 200.0)).unwrap();
    ctx.motion_manager.update_animations().unwrap();
}

fn input(
    widget: &mut impl Widget,
    ctx: &mut BuildContext<'_>,
    window: &PlatformWindow,
    position: (f32, f32),
    event: MouseEvent,
) -> SceneEvent {
    ctx.scene.set_mouse_position(position);
    let routed = ctx
        .scene
        .handle_mouse_event_with_root(event, ctx.tree, window, widget)
        .unwrap();
    ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
    prepare(widget, ctx);
    routed
}

fn opacity(widget: &Motion<Rect>) -> f64 {
    widget.controller().current(Property::Opacity).unwrap()
}

fn ordinary_enter(event: &SceneEvent, owner: ElementId) -> bool {
    match event {
        SceneEvent::Hovered(hovered) => hovered.id == owner,
        SceneEvent::MultiEvent(events) => events.iter().any(|event| ordinary_enter(event, owner)),
        _ => false,
    }
}

#[test]
fn direct_entry_activates_both_motion_nodes_with_ordinary_routing_unchanged() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut pair = Nested::build(ctx).unwrap();
        pair.parent.width(px(160.0)).height(px(120.0));
        pair.child.width(px(40.0)).height(px(40.0));
        pair.parent.configure_motion(ctx, hover_props()).unwrap();
        pair.child.configure_motion(ctx, hover_props()).unwrap();
        prepare(pair.as_mut(), ctx);
        assert_eq!((opacity(&pair.parent), opacity(&pair.child)), (1.0, 1.0));

        let routed = input(pair.as_mut(), ctx, &window, (20.0, 20.0), MouseEvent::Move);
        assert!(ordinary_enter(&routed, pair.child.id()));
        assert!(!ordinary_enter(&routed, pair.parent.id()));
        assert_eq!((opacity(&pair.parent), opacity(&pair.child)), (0.5, 0.5));

        input(pair.as_mut(), ctx, &window, (100.0, 20.0), MouseEvent::Move);
        assert_eq!((opacity(&pair.parent), opacity(&pair.child)), (0.5, 1.0));
        input(
            pair.as_mut(),
            ctx,
            &window,
            (180.0, 180.0),
            MouseEvent::Move,
        );
        assert_eq!((opacity(&pair.parent), opacity(&pair.child)), (1.0, 1.0));
    });
}

#[test]
fn a_pressed_nondraggable_hover_waits_for_final_release_or_cancel() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut view = Motion::<Rect>::build(ctx).unwrap();
        view.width(px(100.0)).height(px(100.0));
        view.configure_motion(ctx, hover_props().while_tap(visual().scale(0.98)))
            .unwrap();
        prepare(view.as_mut(), ctx);
        ctx.scene.set_focus_root(view.id());
        let inside = (20.0, 20.0);
        let outside = (170.0, 170.0);
        let left = MouseButton::Left;
        let right = MouseButton::Right;
        for (position, event, alpha) in [
            (inside, MouseEvent::Move, 0.5),
            (inside, MouseEvent::Down { button: left }, 0.5),
            (outside, MouseEvent::Move, 0.5),
            (outside, MouseEvent::Down { button: right }, 0.5),
            (outside, MouseEvent::Up { button: left }, 0.5),
            (outside, MouseEvent::Up { button: right }, 1.0),
            (inside, MouseEvent::Move, 0.5),
            (inside, MouseEvent::Down { button: left }, 0.5),
            (outside, MouseEvent::Move, 0.5),
            (inside, MouseEvent::Move, 0.5),
            (inside, MouseEvent::Up { button: left }, 0.5),
            (outside, MouseEvent::Move, 1.0),
            (inside, MouseEvent::Move, 0.5),
            (inside, MouseEvent::Down { button: left }, 0.5),
            (outside, MouseEvent::Move, 0.5),
        ] {
            input(view.as_mut(), ctx, &window, position, event.clone());
            assert_eq!(opacity(&view), alpha, "{event:?} at {position:?}");
        }
        ctx.scene.cancel_pointer_transactions();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        prepare(view.as_mut(), ctx);
        assert_eq!(opacity(&view), 1.0);
    });
}
