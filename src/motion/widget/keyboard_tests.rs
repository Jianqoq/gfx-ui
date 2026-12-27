//! Real native keyboard dispatch and focus/activation remain independent of tap feedback.
use super::*;
use crate::{
    app::{AppVisitor, Window, WindowConfig},
    build::WidgetInit,
    command::{Command, Shortcut},
    elements::Rect,
    input::{Key, KeyInput, NamedKey},
    macros::component,
    motion::{MotionController, tween, visual},
    prelude::*,
    text_sys::family::Family,
    utils::async_executor::AsyncExecutor,
    var::StateCell,
    window::{
        app_event::AppEvent,
        automation::{
            AutomationChangeHub, AutomationSelector, UiAction, UiActionDispatch, UiActionVisitor,
        },
        message::MessageBusBuilder,
        platform_event::PlatformEvent,
        platform_event_loop::NativeEventLoop,
        visitors::WindowEventVisitor,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
struct Probe {
    controller: Rc<RefCell<Option<MotionController>>>,
    activations: Rc<Cell<usize>>,
    raw_inputs: Rc<Cell<usize>>,
    shortcut_enabled: StateCell<bool>,
    shortcuts: Rc<Cell<usize>>,
}
impl Default for Probe {
    fn default() -> Self {
        Self {
            controller: Rc::default(),
            activations: Rc::default(),
            raw_inputs: Rc::default(),
            shortcut_enabled: StateCell::new(false),
            shortcuts: Rc::default(),
        }
    }
}
#[component(hierarchy: root { tap other })]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    tap: Motion<Rect>,
    #[child]
    other: Rect,
}
impl WidgetInit for Fixture {
    type Args<'a> = Probe;
    fn init(self: &mut Box<Self>, ctx: &mut BuildContext, probe: Probe) -> anyhow::Result<()> {
        self.root.width(pct(100.0)).height(pct(100.0));
        self.tap.width(px(100.0)).height(px(60.0));
        self.tap
            .view
            .automation_id("tap")
            .on_focused(ctx, |_| Ok(()));
        self.other
            .width(px(100.0))
            .height(px(60.0))
            .automation_id("other")
            .on_focused(ctx, |_| Ok(()));
        let activations = probe.activations.clone();
        self.tap.view.on_activated(ctx, move |_| {
            activations.set(activations.get() + 1);
            Ok(())
        });
        let raw = probe.raw_inputs.clone();
        self.tap.view.on_keyboard_input(ctx, move |_, _| {
            raw.set(raw.get() + 1);
            Ok(())
        });
        let shortcuts = probe.shortcuts.clone();
        self.tap.view.register_command(
            ctx,
            &Command::new("claim-enter", "Claim Enter", move |_| {
                shortcuts.set(shortcuts.get() + 1);
                Ok(())
            })
            .shortcut(Shortcut::new(Key::Named(NamedKey::Enter)))
            .with_enabled_state(&probe.shortcut_enabled),
        )?;
        self.tap.configure_motion(
            ctx,
            MotionProps::new()
                .while_tap(visual().opacity(0.5))
                .transition(tween(0.0)),
        )?;
        *probe.controller.borrow_mut() = Some(self.tap.controller());
        Ok(())
    }
}
fn dispatch(window: &mut Window<Fixture>, event: PlatformEvent) {
    WindowEventVisitor {
        target_id: window.id().unwrap(),
        event: Some(event),
        presented_size: None,
        native_drag_request: None,
    }
    .visit(window)
    .unwrap();
}
fn prepare(window: &mut Window<Fixture>) {
    dispatch(window, PlatformEvent::AccessibilityRefreshRequested);
    window
        .state
        .as_mut()
        .unwrap()
        .ui
        .motion_manager
        .update_animations()
        .unwrap();
    dispatch(window, PlatformEvent::AccessibilityRefreshRequested);
}
fn focus(window: &mut Window<Fixture>, id: &str) {
    let mut pending = UiAction::FocusElement {
        selector: AutomationSelector::by_id(id),
        focus_visible: true,
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let mut action = UiActionVisitor::new(window.id().unwrap(), pending);
        action.visit(window).unwrap();
        match action.finish() {
            UiActionDispatch::Complete(Ok(_)) => break,
            UiActionDispatch::Complete(Err(error)) => panic!("focus {id}: {error}"),
            UiActionDispatch::Deferred(next) => {
                // Native frame admission can defer a valid automation action while GPU work is
                // in flight. Retry the returned action as the real automation scheduler does.
                assert!(
                    std::time::Instant::now() < deadline,
                    "focus {id} did not settle"
                );
                pending = next;
                prepare(window);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            _ => panic!("focus {id} returned an unexpected dispatch type"),
        }
    }
    prepare(window);
}
fn key(window: &mut Window<Fixture>, input: KeyInput) {
    dispatch(window, PlatformEvent::KeyboardInput(input));
    prepare(window);
}

#[test]
fn native_enter_tap_repeats_blur_window_loss_and_close_preserve_business_activation() {
    let events = NativeEventLoop::<AppEvent>::new().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (sender, _receiver) =
        MessageBusBuilder::new().build(events.create_proxy(), AutomationChangeHub::default());
    let application = AsyncExecutor::new(runtime.handle().clone(), sender);
    let probe = Probe::default();
    let mut window = Window::<Fixture>::new(WindowConfig {
        title: "Motion native keyboard acceptance".into(),
        logical_size: Some((320, 240)),
        default_font: Some(Family::SansSerif),
        ..Default::default()
    });
    window
        .open(events.handle(), &application, probe.clone())
        .unwrap();
    focus(&mut window, "tap");
    let control = probe.controller.borrow().clone().unwrap();
    let enter = KeyInput::pressed(Key::Named(NamedKey::Enter));
    let up = enter.released_version();
    key(&mut window, up.clone());
    assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    for cycle in 0..12 {
        key(&mut window, enter.clone());
        assert_eq!(control.current(Property::Opacity).unwrap(), 0.5);
        key(&mut window, enter.clone().repeat(true));
        assert_eq!(control.current(Property::Opacity).unwrap(), 0.5);
        assert_eq!(probe.activations.get(), cycle + 1);
        key(&mut window, up.clone());
        assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    }
    assert_eq!(probe.raw_inputs.get(), 37);
    let space = KeyInput::pressed(Key::Named(NamedKey::Space));
    key(&mut window, space.clone());
    assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    key(&mut window, space.released_version());
    assert_eq!(probe.activations.get(), 13);
    // The native shortcut path consumes repeat/up before raw handlers. Gesture cleanup still
    // sees those boundaries and never manufactures an extra business activation.
    probe.shortcut_enabled.set(true);
    let raw = probe.raw_inputs.get();
    key(&mut window, enter.clone());
    assert_eq!(control.current(Property::Opacity).unwrap(), 0.5);
    key(&mut window, enter.clone().repeat(true));
    assert_eq!(probe.shortcuts.get(), 1);
    key(&mut window, up.clone());
    assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    assert_eq!(probe.raw_inputs.get(), raw);
    assert_eq!(probe.activations.get(), 13);
    probe.shortcut_enabled.set(false);
    key(&mut window, enter.clone());
    focus(&mut window, "other");
    assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    key(&mut window, up.clone());
    focus(&mut window, "tap");
    key(&mut window, enter.clone());
    assert_eq!(control.current(Property::Opacity).unwrap(), 0.5);
    dispatch(&mut window, PlatformEvent::WindowFocused(false));
    prepare(&mut window);
    assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    dispatch(&mut window, PlatformEvent::WindowFocused(true));
    key(&mut window, up);
    focus(&mut window, "tap");
    key(&mut window, enter);
    assert_eq!(control.current(Property::Opacity).unwrap(), 0.5);
    window.close();
    assert!(!control.is_alive());
    assert!(control.pause().is_err());
    window
        .open(events.handle(), &application, probe.clone())
        .unwrap();
    let reopened = probe.controller.borrow().clone().unwrap();
    assert!(reopened.is_alive());
    assert!(!control.is_alive());
    assert!(control.play().is_err());
    focus(&mut window, "tap");
    key(&mut window, KeyInput::pressed(Key::Named(NamedKey::Enter)));
    assert_eq!(reopened.current(Property::Opacity).unwrap(), 0.5);
    window.close();
    assert!(!reopened.is_alive());
}
