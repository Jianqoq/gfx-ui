use super::*;
use crate::input::{Ime, KeyInput};
use crate::window::automation::{AutomationSelector, UiActionOutput, UiAutomationError};
use crate::window::platform_window::PlatformWindowId;
use std::cell::Cell;

#[component(hierarchy: root)]
struct ErrorRoot {
    #[child]
    root: Rect,
}

impl WidgetInit for ErrorRoot {
    type Args<'a> = (Rc<Cell<bool>>, Rc<Cell<bool>>, Rc<Cell<bool>>);

    fn init(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        (fail, cancelled, fail_drag): Self::Args<'_>,
    ) -> anyhow::Result<()> {
        self.root
            .width(pct(100.0))
            .height(pct(100.0))
            .color(Color::WHITE);
        self.root.automation_id("error-root");
        let root = self.root.id();
        self.root.on_focused(ctx, |_| Ok(()));
        let pointer_fail = fail.clone();
        self.root.on_mouse_down(ctx, MouseButton::Left, move |ctx| {
            ctx.request_focus(root);
            if pointer_fail.get() {
                ctx.native_drag_window();
                anyhow::bail!("rejected pointer press");
            }
            Ok(())
        });
        let release_fail = fail.clone();
        self.root.on_mouse_up(ctx, MouseButton::Left, move |_| {
            anyhow::ensure!(!release_fail.get(), "rejected pointer release");
            Ok(())
        });
        let drag_error = fail.clone();
        self.root.on_drag(ctx, move |_| {
            if fail_drag.get() {
                drag_error.set(true);
                anyhow::bail!("rejected element drag");
            }
            Ok(())
        });
        let drag_fail = fail.clone();
        self.root.on_drag_ended(ctx, move |ctx| {
            cancelled.set(ctx.event.cancelled);
            anyhow::ensure!(!drag_fail.get(), "rejected drag cleanup");
            Ok(())
        });
        let motion_fail = fail.clone();
        self.root.on_mouse_move(ctx, move |_| {
            anyhow::ensure!(!motion_fail.get(), "rejected pointer move");
            Ok(())
        });
        let keyboard_fail = fail.clone();
        self.root.on_keyboard_input(ctx, move |_, _| {
            anyhow::ensure!(!keyboard_fail.get(), "rejected keyboard");
            Ok(())
        });
        let ime_fail = fail.clone();
        self.root.on_ime_input(ctx, move |_| {
            anyhow::ensure!(!ime_fail.get(), "rejected ime");
            Ok(())
        });
        self.root.on_wheel(ctx, move |_| {
            anyhow::ensure!(!fail.get(), "rejected wheel");
            Ok(())
        });
        Ok(())
    }
}

pub(super) fn run(event_loop: &NativeEventLoop<AppEvent>, application: &AsyncExecutor) {
    let fail = Rc::new(Cell::new(false));
    let cancelled = Rc::new(Cell::new(false));
    let fail_drag = Rc::new(Cell::new(false));
    let mut window = Window::<ErrorRoot>::new(config());
    window
        .open(
            event_loop.handle(),
            application,
            (fail.clone(), cancelled.clone(), fail_drag.clone()),
        )
        .unwrap();
    let target = window.id().unwrap();
    let dispatch = |window: &mut Window<ErrorRoot>, event| {
        WindowEventVisitor {
            target_id: target,
            event: Some(event),
            presented_size: None,
            native_drag_request: None,
        }
        .visit(window)
    };
    let native = anyhow::Error::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "native geometry query failed",
    ));
    let error = dispatch(&mut window, PlatformEvent::NativeFailure(native.into())).unwrap_err();
    assert!(anyhow::Error::from(error).chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|cause| cause.kind() == std::io::ErrorKind::InvalidData)
    }));
    for state in [ElementState::Pressed, ElementState::Released] {
        dispatch(
            &mut window,
            PlatformEvent::MouseInput {
                state,
                button: MouseButton::Left,
                device: crate::interaction::PointerDevice::Mouse,
                x: 20.0,
                y: 20.0,
            },
        )
        .unwrap();
    }
    for (message, event) in [
        (
            "rejected keyboard",
            PlatformEvent::KeyboardInput(KeyInput::text("x")),
        ),
        ("rejected ime", PlatformEvent::Ime(Ime::Commit("x".into()))),
        (
            "rejected wheel",
            PlatformEvent::MouseWheel {
                delta_x: 0.0,
                delta_y: 1.0,
            },
        ),
        (
            "rejected pointer move",
            PlatformEvent::CursorMoved {
                x: 21.0,
                y: 21.0,
                device: Some(Default::default()),
            },
        ),
        (
            "rejected pointer press",
            PlatformEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                device: crate::interaction::PointerDevice::Mouse,
                x: 24.0,
                y: 24.0,
            },
        ),
    ] {
        fail.set(true);
        let error = dispatch(&mut window, event.clone()).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        assert!(
            !window
                .state
                .as_mut()
                .unwrap()
                .ui
                .scene
                .take_native_window_drag_request()
        );
        fail.set(false);
        dispatch(&mut window, event).unwrap();
    }
    dispatch(
        &mut window,
        PlatformEvent::CursorMoved {
            x: 48.0,
            y: 48.0,
            device: Some(Default::default()),
        },
    )
    .unwrap();
    dispatch(
        &mut window,
        PlatformEvent::ModifiersChanged(crate::input::ModifiersState::SHIFT),
    )
    .unwrap();
    fail.set(true);
    let error = dispatch(&mut window, PlatformEvent::PointerCaptureLost).unwrap_err();
    let crate::errors::AppError::Other(error) = error else {
        panic!("expected native cancellation errors")
    };
    let errors = error
        .downcast_ref::<crate::errors::TeardownErrors>()
        .unwrap();
    assert_eq!(errors.errors().len(), 2);
    assert!(
        errors.errors()[0]
            .to_string()
            .contains("rejected pointer release")
    );
    assert!(
        errors.errors()[1]
            .to_string()
            .contains("rejected drag cleanup")
    );
    assert!(
        cancelled.get(),
        "MouseUp failure cannot skip DragEnded cleanup"
    );
    // Capture loss retires the press even if its cleanup callback fails, without clearing keys.
    dispatch(&mut window, PlatformEvent::PointerCaptureLost).unwrap();
    assert_eq!(
        window.state.as_ref().unwrap().modifiers_state,
        crate::input::ModifiersState::SHIFT
    );
    fail.set(false);
    cancelled.set(false);
    fail_drag.set(true);
    let mut drag = UiActionVisitor::new(
        target,
        UiAction::DragElement {
            selector: AutomationSelector::by_id("error-root"),
            to: (40.0, 40.0),
            steps: 2,
        },
    );
    drag.visit(&mut window).unwrap();
    let UiActionDispatch::Complete(Err(UiAutomationError::ActionFailed(error))) = drag.finish()
    else {
        panic!("element drag must expose its handler and cleanup failures")
    };
    for message in [
        "rejected element drag",
        "rejected pointer release",
        "rejected drag cleanup",
    ] {
        assert!(error.contains(message), "missing {message}: {error}");
    }
    assert!(cancelled.get());
    fail.set(false);
    fail_drag.set(false);
    dispatch(&mut window, PlatformEvent::PointerCaptureLost).unwrap();

    let mut action = UiActionVisitor::new(
        target,
        UiAction::ModifiersChanged(crate::input::ModifiersState::empty()),
    );
    action.visit(&mut window).unwrap();
    window.close();
    // An App implementation may revisit a window. Completion belongs to its consumed action,
    // even if that window closes before traversal finishes.
    action.visit(&mut window).unwrap();
    assert!(matches!(
        action.finish(),
        UiActionDispatch::Complete(Ok(UiActionOutput::Applied))
    ));
    let mut closed = UiActionVisitor::new(target, UiAction::SnapshotSemantics);
    closed.visit(&mut window).unwrap();
    assert!(matches!(
        closed.finish(),
        UiActionDispatch::Complete(Err(UiAutomationError::WindowClosed))
    ));
    let missing = UiActionVisitor::new(
        PlatformWindowId::next().unwrap(),
        UiAction::SnapshotSemantics,
    );
    assert!(matches!(
        missing.finish(),
        UiActionDispatch::Complete(Err(UiAutomationError::WindowNotFound))
    ));
}
