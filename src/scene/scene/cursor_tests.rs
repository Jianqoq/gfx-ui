//! Native pointer sequence regression: a dynamic chart cursor must survive press hit testing.
use super::*;
use crate::{
    elements::Rect,
    layout::layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    window::{native_window::PlatformWindowOptions, platform_event_loop::NativeEventLoop},
};

#[test]
fn dynamic_cursor_survives_press_and_the_first_drag_move() {
    let (_event_loop, window) = native_window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(200.0)).height(px(200.0));
        root.on_mouse_move(ctx, |_| Ok(()));
        root.on_drag_started(ctx, |_| Ok(()));
        semantic_snapshot(root.as_mut(), ctx, (200.0, 200.0)).unwrap();
        ctx.scene.set_mouse_position((30.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        // FinancialChart resolves its dynamic plot/shape cursor in MouseMove, after hit testing.
        ctx.scene.set_current_cursor(CursorIcon::Crosshair);
        window.set_cursor(CursorIcon::Crosshair);
        let native_crosshair = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursor() };
        let mut trace = vec![ctx.scene.get_current_cursor()];
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Down {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                root.as_ref(),
            )
            .unwrap();
        trace.push(ctx.scene.get_current_cursor());
        assert_eq!(
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursor() },
            native_crosshair
        );
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        trace.push(ctx.scene.get_current_cursor());
        assert_eq!(
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursor() },
            native_crosshair
        );
        ctx.scene.set_mouse_position((40.0, 30.0));
        let event = ctx
            .scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert!(matches!(event, SceneEvent::DragStarted(_)));
        trace.push(ctx.scene.get_current_cursor());
        assert_eq!(
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursor() },
            native_crosshair
        );
        assert_eq!(
            trace,
            vec![CursorIcon::Crosshair; 4],
            "press and initial hit test must not publish Default before DragStarted selects Grabbing"
        );
        ctx.scene.set_current_cursor(CursorIcon::Grabbing);
        window.set_cursor(CursorIcon::Grabbing);
        ctx.scene.set_mouse_position((50.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Grabbing);
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Up {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                root.as_ref(),
            )
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Crosshair);
        assert_eq!(
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursor() },
            native_crosshair
        );

        // A subsequent captured drag still owns the cursor beyond the chart's hit bounds.
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Down {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                root.as_ref(),
            )
            .unwrap();
        ctx.scene.set_mouse_position((60.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        ctx.scene.set_current_cursor(CursorIcon::Grabbing);
        window.set_cursor(CursorIcon::Grabbing);
        ctx.scene.set_mouse_position((210.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Grabbing);
        ctx.scene
            .handle_mouse_event_with_root(
                MouseEvent::Up {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                root.as_ref(),
            )
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Default);
    });
}

fn native_window() -> (NativeEventLoop<()>, std::sync::Arc<PlatformWindow>) {
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Cursor transition regression",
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
    (event_loop, window)
}

#[test]
fn dynamic_cursor_retires_on_exit_disable_or_static_cursor_change() {
    let (_event_loop, window) = native_window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(200.0)).height(px(200.0));
        root.cursor_icon(CursorIcon::Default);
        root.on_mouse_move(ctx, |_| Ok(()));
        semantic_snapshot(root.as_mut(), ctx, (200.0, 200.0)).unwrap();
        ctx.scene.set_mouse_position((30.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        ctx.scene.set_current_cursor(CursorIcon::Crosshair);
        window.set_cursor(CursorIcon::Crosshair);
        for x in [31.0, 32.0, 33.0] {
            ctx.scene.set_mouse_position((x, 30.0));
            ctx.scene
                .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
                .unwrap();
            assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Crosshair);
        }
        ctx.scene.set_mouse_position((210.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Default);
        ctx.scene.set_mouse_position((30.0, 30.0));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        ctx.scene.set_current_cursor(CursorIcon::Crosshair);
        window.set_cursor(CursorIcon::Crosshair);
        root.cursor_icon(CursorIcon::Pointer);
        ctx.scene.request_pointer_hover_refresh();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Pointer);
        ctx.scene.set_current_cursor(CursorIcon::Crosshair);
        window.set_cursor(CursorIcon::Crosshair);
        root.interaction_handle().set_enabled(false);
        ctx.scene.request_pointer_hover_refresh();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Default);
        assert_eq!(ctx.scene.hover_cursor_override, None);
        root.interaction_handle().set_enabled(true);
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Pointer);
        ctx.scene.set_current_cursor(CursorIcon::Crosshair);
        ctx.scene.remove_component(root.id());
        assert_eq!(ctx.scene.hover_cursor_override, None);
    });
}

#[test]
fn authored_cursor_changes_refresh_a_stationary_pointer_without_geometry_or_move() {
    let (_event_loop, window) = native_window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(200.)).height(px(200.));
        root.cursor_icon(CursorIcon::Default);
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_mouse_position((30., 30.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        let redraw = root.get_base().get_redraw_signal();
        redraw.set(false);
        root.cursor_icon(CursorIcon::NotAllowed);
        assert!(
            redraw.get(),
            "cursor declarations are observable even when geometry is unchanged"
        );
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::NotAllowed);
        redraw.set(false);
        root.cursor_icon(CursorIcon::NotAllowed);
        assert!(
            !redraw.get(),
            "an unchanged declaration must not request another frame"
        );
        root.clear_cursor_icon();
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Default);
    });
}

#[test]
fn an_explicit_auto_disabled_surface_supplies_only_its_cursor_and_blocks_click_through() {
    use crate::{interaction::PointerEvents, macros::component};
    #[component(hierarchy:root {child})]
    struct Surface {
        #[child]
        root: Rect,
        #[child]
        child: Rect,
    }
    let (_event_loop, window) = native_window();
    with_build_context(|ctx| {
        let mut view = Surface::build(ctx).unwrap();
        view.root.width(px(200.)).height(px(200.));
        view.root.cursor_icon(CursorIcon::Crosshair);
        view.root.on_activated(ctx, |_| Ok(()));
        view.child.width(px(100.)).height(px(100.));
        view.child.cursor_icon(CursorIcon::Default);
        view.child.on_activated(ctx, |_| Ok(()));
        view.child.set_pointer_events(PointerEvents::Auto);
        view.child.set_enabled(false);
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_focus_root(view.id());
        assert!(ctx.scene.activate_focus_scope_with_options(
            ctx.tree,
            view.id(),
            Default::default()
        ));
        ctx.scene.take_pending_focus_event(ctx.tree);
        assert!(
            ctx.scene
                .activate_dismiss_scope(ctx.tree, view.id(), Default::default())
        );
        assert!(
            ctx.scene
                .request_focus_with_visibility(ctx.tree, view.id(), true)
        );
        ctx.scene.take_pending_focus_event(ctx.tree);
        ctx.scene.set_mouse_position((30., 30.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, view.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Default);
        assert!(ctx.scene.pointer_input_blocked);
        let event = ctx
            .scene
            .handle_mouse_event_with_root(
                MouseEvent::Down {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                view.as_ref(),
            )
            .unwrap();
        assert!(
            matches!(event, SceneEvent::None),
            "disabled cursor geometry is inside the modal and must not dismiss it"
        );
        assert!(ctx.scene.is_focused(view.id()));
        assert!(
            ctx.scene
                .mouse_down_state(MouseButton::Left)
                .unwrap()
                .component_id
                .is_none()
        );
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
        view.child
            .interaction_handle()
            .set_blur_on_disabled_pointer_press(true);
        let event = ctx
            .scene
            .handle_mouse_event_with_root(
                MouseEvent::Down {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                view.as_ref(),
            )
            .unwrap();
        assert!(
            matches!(event, SceneEvent::MultiEvent(events) if events.iter().any(|event| matches!(event, SceneEvent::Blurred(e) if e.id == view.id())))
        );
        assert!(!ctx.scene.is_focused(view.id()));
        assert!(ctx.scene.pointer_input_blocked);
        assert!(
            ctx.scene
                .mouse_down_state(MouseButton::Left)
                .unwrap()
                .component_id
                .is_none()
        );
        let event = ctx
            .scene
            .handle_mouse_event_with_root(
                MouseEvent::Up {
                    button: MouseButton::Left,
                },
                ctx.tree,
                &window,
                view.as_ref(),
            )
            .unwrap();
        assert!(matches!(
            event,
            SceneEvent::None | SceneEvent::MultiEvent(_)
        ));

        for policy in [PointerEvents::Inherit, PointerEvents::None] {
            view.child.set_pointer_events(policy);
            ctx.scene
                .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, view.as_ref())
                .unwrap();
            assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Crosshair);
        }
        view.child.set_pointer_events(PointerEvents::Auto);
        view.child.visible(false);
        semantic_snapshot(view.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, view.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::Crosshair);
    });
}

#[test]
fn disabled_auto_dynamic_roots_keep_cursor_geometry_but_not_child_input() {
    use crate::{elements::DynChildren, interaction::PointerEvents};
    let (_event_loop, window) = native_window();
    with_build_context(|ctx| {
        let mut root = DynChildren::build(ctx).unwrap();
        root.width(px(200.)).height(px(200.));
        root.cursor_icon(CursorIcon::NotAllowed);
        root.set_pointer_events(PointerEvents::Auto);
        root.set_enabled(false);
        root.handle()
            .push_with::<Rect, _>(|child, ctx| {
                child.width(px(100.)).height(px(100.));
                child.on_activated(ctx, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_mouse_position((30., 30.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert_eq!(ctx.scene.get_current_cursor(), CursorIcon::NotAllowed);
        assert!(ctx.scene.pointer_input_blocked);
        root.set_enabled(true);
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        assert!(!ctx.scene.pointer_input_blocked);
    });
}

#[test]
fn retained_availability_and_pointer_policy_refresh_a_stationary_cursor() {
    use crate::interaction::PointerEvents;
    let (_event_loop, window) = native_window();
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(200.)).height(px(200.));
        root.cursor_icon(CursorIcon::Pointer);
        semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
        ctx.scene.set_mouse_position((30., 30.));
        ctx.scene
            .handle_mouse_event_with_root(MouseEvent::Move, ctx.tree, &window, root.as_ref())
            .unwrap();
        ctx.scene
            .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
            .unwrap();
        let handle = root.interaction_handle();
        for (enabled, policy, expected) in [
            (false, PointerEvents::Inherit, CursorIcon::Default),
            (true, PointerEvents::Inherit, CursorIcon::Pointer),
            (true, PointerEvents::None, CursorIcon::Default),
            (true, PointerEvents::Auto, CursorIcon::Pointer),
            (false, PointerEvents::Auto, CursorIcon::Pointer),
        ] {
            handle.set_enabled(enabled);
            handle.set_pointer_events(policy);
            semantic_snapshot(root.as_mut(), ctx, (200., 200.)).unwrap();
            ctx.scene
                .refresh_pointer_hover(ctx.tree, &window, root.as_ref())
                .unwrap();
            assert_eq!(
                ctx.scene.get_current_cursor(),
                expected,
                "enabled={enabled} policy={policy:?}"
            );
        }
    });
}
