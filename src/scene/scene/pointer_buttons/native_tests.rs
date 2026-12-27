//! Actual native hit resolution must not substitute routed-owner state for held buttons.
use super::*;
use crate::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    lib::peniko::kurbo::Affine,
    prelude::*,
    scene::scene::SceneEvent,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
    window::{
        native_window::PlatformWindowOptions, platform_event_loop::NativeEventLoop,
        platform_window::PlatformWindow,
    },
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

fn window() -> (NativeEventLoop<()>, Arc<PlatformWindow>) {
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        events.handle(),
        PlatformWindowOptions {
            title: "Pointer button regression",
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
#[test]
fn blank_space_buttons_participate_in_native_first_last_and_cancellation() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(50.)).height(px(50.));
        root.on_mouse_down(ctx, MouseButton::Left, |_| Ok(()));
        let received = Rc::new(RefCell::new(Vec::new()));
        let output = received.clone();
        let observer = ctx
            .pointer_button_observer(root.id(), move |event| {
                output.borrow_mut().push((
                    event.pointer.target,
                    event.change,
                    event.pointer.buttons.to_vec(),
                ));
                Ok(())
            })
            .unwrap();
        observer.set_enabled(true);
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_focus_root(root.id());
        for (point, event) in [
            (
                (20., 20.),
                MouseEvent::Down {
                    button: MouseButton::Left,
                },
            ),
            (
                (150., 150.),
                MouseEvent::Down {
                    button: MouseButton::Right,
                },
            ),
            (
                (150., 150.),
                MouseEvent::Up {
                    button: MouseButton::Left,
                },
            ),
            (
                (150., 150.),
                MouseEvent::Up {
                    button: MouseButton::Right,
                },
            ),
        ] {
            let released_primary = matches!(
                event,
                MouseEvent::Up {
                    button: MouseButton::Left
                }
            );
            ctx.scene.set_mouse_position(point);
            let raw = ctx
                .scene
                .handle_mouse_event_with_root(event, ctx.tree, &window, root.as_ref())
                .unwrap();
            if released_primary {
                assert!(
                    matches!(raw, SceneEvent::MouseUp(up) if up.press_target == root.id() && !up.released_over_target && !up.cancelled)
                );
            }
            ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        }
        assert_eq!(
            *received.borrow(),
            vec![
                (
                    Some(root.id()),
                    PointerButtonChange::Pressed {
                        button: MouseButton::Left,
                        first: true
                    },
                    vec![MouseButton::Left]
                ),
                (
                    None,
                    PointerButtonChange::Pressed {
                        button: MouseButton::Right,
                        first: false
                    },
                    vec![MouseButton::Left, MouseButton::Right]
                ),
                (
                    None,
                    PointerButtonChange::Released {
                        button: MouseButton::Left,
                        last: false
                    },
                    vec![MouseButton::Right]
                ),
                (
                    None,
                    PointerButtonChange::Released {
                        button: MouseButton::Right,
                        last: true
                    },
                    vec![]
                ),
            ]
        );
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Down {
                    button: MouseButton::Right,
                },
                ctx.tree,
                &window,
                root.as_ref(),
            )
            .unwrap();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        ctx.scene.cancel_input_transactions();
        assert!(ctx.scene.pending_interaction_requires_dispatch(ctx.tree));
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        let events = received.borrow();
        assert_eq!(events.len(), 6);
        assert_eq!(
            events[4].1,
            PointerButtonChange::Pressed {
                button: MouseButton::Right,
                first: true
            }
        );
        assert_eq!(
            events[5],
            (
                None,
                PointerButtonChange::Cancelled { button: None },
                vec![]
            )
        );
    });
}
#[test]
fn failed_native_hit_geometry_retires_the_previous_resolved_target() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(50.)).height(px(50.));
        root.on_mouse_move(ctx, |_| Ok(()));
        let transform = StateCell::new(Affine::IDENTITY);
        root.bind_interaction_transform(&transform);
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_focus_root(root.id());
        ctx.scene.set_mouse_position((20., 20.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.pointer_target(), Some(root.id()));
        transform.set(Affine::scale(f64::NAN));
        assert!(
            ctx.scene
                .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
                .is_err()
        );
        assert_eq!(
            ctx.scene.pointer_target(),
            None,
            "failed geometry cannot publish the previous hit target"
        );
    });
}

#[test]
fn collapsed_presentation_reconciles_pointer_hits_without_retiring_keyboard_focus() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(50.0)).height(px(50.0));
        root.on_mouse_move(ctx, |_| Ok(()));
        root.interaction_handle().set_focus_target(true);
        let transform = StateCell::new(Affine::IDENTITY);
        root.bind_interaction_transform(&transform);
        semantic_snapshot(root.as_mut(), ctx, (200.0, 200.0)).unwrap();
        ctx.scene.set_focus_root(root.id());
        ctx.scene.set_focused_state(root.id(), true);
        ctx.scene.set_mouse_position((20.0, 20.0));
        for collapsed in [false, true, false] {
            transform.set(if collapsed {
                Affine::scale(0.0)
            } else {
                Affine::IDENTITY
            });
            ctx.scene
                .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
                .unwrap();
            assert_eq!(
                ctx.scene.pointer_target(),
                (!collapsed).then_some(root.id())
            );
            assert!(ctx.scene.is_focused(root.id()));
            assert!(ctx.scene.focus_target_is_available(ctx.tree, root.id()));
        }
    });
}

#[crate::macros::component(hierarchy: root { thumb })]
struct MovingThumb {
    #[child]
    root: Rect,
    #[child]
    thumb: Rect,
}

#[test]
fn hit_observer_sees_stationary_entry_and_exit() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut view = MovingThumb::build(ctx).unwrap();
        view.root.width(px(200.)).height(px(200.));
        view.root.on_mouse_move(ctx, |_| Ok(()));
        view.thumb
            .position(absolute())
            .inset_left(px(100.))
            .inset_top(px(10.))
            .width(px(12.))
            .height(px(12.));
        view.thumb.on_hovered(ctx, |_| Ok(()));
        let thumb = view.thumb.id();
        let observed = Rc::new(RefCell::new(Vec::new()));
        let hits = observed.clone();
        let observer = ctx
            .pointer_hit_observer(view.id(), move |pointer| {
                hits.borrow_mut().push((
                    pointer.is_hover_refresh(),
                    pointer.is_boundary_refresh(),
                    pointer.position,
                    pointer.is_within(thumb),
                ));
                Ok(())
            })
            .unwrap();
        observer.set_enabled(true);

        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_focus_root(view.id());
        ctx.scene
            .notify_pointer_hits(
                ctx.tree,
                Some(crate::interaction::observer::PointerHoverRefresh::HitTest),
            )
            .unwrap();
        assert!(
            observed.borrow().is_empty(),
            "no pointer position has been sampled"
        );
        ctx.scene.set_mouse_position((20., 16.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, view.as_ref())
            .unwrap();
        ctx.scene.notify_pointer_hits(ctx.tree, None).unwrap();
        for left in [14., 100.] {
            view.thumb.inset_left(px(left));
            semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
            let refresh = ctx.scene.pending_pointer_hover_refresh().unwrap();
            ctx.scene
                .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
                .unwrap();
            ctx.scene
                .notify_pointer_hits(ctx.tree, Some(refresh))
                .unwrap();
        }
        assert_eq!(
            *observed.borrow(),
            [
                (false, false, (20., 16.), false),
                (true, true, (20., 16.), true),
                (true, true, (20., 16.), false),
            ],
        );
    });
}

#[test]
fn uncaptured_move_and_wheel_reconcile_hover_after_their_handlers_change_hit_geometry() {
    let (_events, window) = window();
    for input in [
        MouseEvent::Move,
        MouseEvent::Wheel {
            delta_x: 0.,
            delta_y: 1.,
            modifiers: crate::input::ModifiersState::empty(),
        },
    ] {
        with_build_context(|ctx| {
            let mut view = MovingThumb::build(ctx).unwrap();
            view.root.width(px(200.)).height(px(200.));
            view.root.on_mouse_move(ctx, |_| Ok(()));
            view.thumb
                .position(absolute())
                .inset_left(px(100.))
                .inset_top(px(10.))
                .width(px(12.))
                .height(px(12.));
            view.thumb.on_hovered(ctx, |_| Ok(()));
            semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
            ctx.scene.set_focus_root(view.id());
            ctx.scene.set_mouse_position((20., 16.));
            ctx.scene
                .handle_mouse_event_with_root(input, ctx.tree, &window, view.as_ref())
                .unwrap();
            // A pointer handler can move a control underneath the pointer in this same transaction.
            view.thumb.inset_left(px(14.));
            semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
            let refresh = ctx
                .scene
                .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
                .unwrap();
            fn only_hover(event: &SceneEvent, target: ElementId) -> bool {
                match event {
                    SceneEvent::Hovered(hover) => hover.id == target,
                    SceneEvent::HoveredOut(_) | SceneEvent::None => true,
                    SceneEvent::MultiEvent(events) => {
                        events.iter().all(|event| only_hover(event, target))
                    }
                    _ => false,
                }
            }
            assert!(
                ctx.scene.hovered_components.contains(&view.thumb.id()),
                "post-input layout must not leave hover at the old control position"
            );
            assert!(
                only_hover(&refresh, view.thumb.id()),
                "hover reconciliation must not synthesize another move or drag"
            );
            assert_eq!(
                ctx.scene
                    .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
                    .unwrap(),
                SceneEvent::None
            );
        });
    }
}

#[test]
fn post_input_hover_refresh_preserves_primary_drag_capture_until_release() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut view = MovingThumb::build(ctx).unwrap();
        view.root.width(px(200.)).height(px(200.));
        view.root.on_mouse_down(ctx, MouseButton::Left, |_| Ok(()));
        view.root.on_drag(ctx, |_| Ok(()));
        view.thumb
            .position(absolute())
            .inset_left(px(100.))
            .inset_top(px(10.))
            .width(px(12.))
            .height(px(12.));
        view.thumb.on_hovered(ctx, |_| Ok(()));
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_focus_root(view.id());
        ctx.scene.set_mouse_position((20., 16.));
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Down {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                view.as_ref(),
            )
            .unwrap();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
            .unwrap();
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, view.as_ref())
            .unwrap();
        view.thumb.inset_left(px(14.));
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        assert_eq!(
            ctx.scene
                .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
                .unwrap(),
            SceneEvent::None
        );
        assert!(!ctx.scene.hovered_components.contains(&view.thumb.id()));
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Up {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                view.as_ref(),
            )
            .unwrap();
        ctx.scene.notify_pointer_buttons(ctx.tree).unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
            .unwrap();
        assert!(ctx.scene.hovered_components.contains(&view.thumb.id()));
    });
}

/// Programmatic layout updates use the same committed hit path as real pointer input.
#[test]
fn stationary_hover_follows_programmatic_geometry_without_touching_unrelated_layout() {
    let (_events, window) = window();
    with_build_context(|ctx| {
        let mut view = MovingThumb::build(ctx).unwrap();
        view.root.width(px(200.)).height(px(200.));
        view.thumb
            .position(absolute())
            .inset_left(px(14.))
            .inset_top(px(10.))
            .width(px(12.))
            .height(px(12.));
        view.thumb.on_hovered(ctx, |_| Ok(()));
        view.thumb.on_hovered_out(ctx, |_| Ok(()));
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        assert!(ctx.scene.pointer_hover_refresh_pending.is_none());
        ctx.scene.set_focus_root(view.id());

        ctx.scene.set_mouse_position((20., 16.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, view.as_ref())
            .unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
            .unwrap();
        assert!(ctx.scene.hovered_components.contains(&view.thumb.id()));

        view.thumb.inset_left(px(100.));
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        let event = ctx
            .scene
            .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
            .unwrap();
        assert!(
            matches!(event, SceneEvent::HoveredOut(out) if out.id == view.thumb.id()),
            "moving the previously hovered thumb away must emit its exit, got {event:?}"
        );

        view.thumb.inset_left(px(150.));
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        assert!(
            ctx.scene.pointer_hover_refresh_pending.is_none(),
            "unrelated geometry must not queue another hit test"
        );

        view.thumb.inset_left(px(14.));
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        let event = ctx
            .scene
            .refresh_pointer_hover(ctx.tree, &window, view.as_ref())
            .unwrap();
        assert!(matches!(event, SceneEvent::Hovered(hover) if hover.id == view.thumb.id()));
        assert_eq!(ctx.scene.mouse_position(), (20., 16.));

        view.thumb.color(crate::Color::WHITE);
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        assert!(
            ctx.scene.pointer_hover_refresh_pending.is_none(),
            "paint-only updates leave the hit path current"
        );
    });
}
