//! Main-thread regressions for actual window/task ownership and callback routing.
mod input_errors;
mod resize_frame;

use crate::{
    Color,
    app::{AppVisitor, Window, WindowConfig},
    build::{BuildContext, Widget, WidgetInit},
    command::Command,
    elements::Rect,
    input::{ElementState, MouseButton},
    layout::StyleExt,
    macros::component,
    prelude::{pct, px},
    resource::{AsyncResource, ResourceCompletion, ResourceStatus},
    scene::event_ctx::EventCtx,
    utils::async_executor::AsyncExecutor,
    window::{
        app_event::AppEvent,
        automation::{AutomationChangeHub, UiAction, UiActionDispatch, UiActionVisitor},
        message::MessageBusBuilder,
        platform_event::PlatformEvent,
        platform_event_loop::NativeEventLoop,
        visitors::WindowEventVisitor,
    },
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

type Scopes = Rc<RefCell<Vec<CancellationToken>>>;
#[derive(Clone, Default)]
struct Model {
    scopes: Scopes,
    fail_on_mount: bool,
}

#[component(hierarchy: root)]
struct ScopeRoot {
    #[child]
    root: Rect,
}
impl WidgetInit for ScopeRoot {
    type Args<'a> = Model;
    fn init(self: &mut Box<Self>, ctx: &mut BuildContext, model: Model) -> anyhow::Result<()> {
        self.root
            .width(pct(100.0))
            .height(pct(100.0))
            .color(Color::WHITE);
        let (mounted, layout, pointer, command) = (
            model.scopes.clone(),
            model.scopes.clone(),
            model.scopes.clone(),
            model.scopes,
        );
        self.root.on_mounted(ctx, move |ctx| {
            record_scope(&mounted, ctx);
            anyhow::ensure!(!model.fail_on_mount, "test mount failure");
            Ok(())
        });
        self.root.on_layout_update(ctx, move |ctx| {
            record_scope(&layout, ctx);
            Ok(())
        });
        self.root.on_clicked(ctx, MouseButton::Left, move |ctx| {
            record_scope(&pointer, ctx);
            Ok(())
        });
        self.root.register_command(
            ctx,
            &Command::new("scope.record", "Record scope", move |ctx| {
                record_scope(&command, ctx);
                Ok(())
            }),
        )?;
        Ok(())
    }
}
fn record_scope<Event>(scopes: &Scopes, ctx: &EventCtx<'_, Event>) {
    scopes
        .borrow_mut()
        .push(ctx.async_executor().global_cancel_token().clone());
}
fn config() -> WindowConfig {
    WindowConfig {
        title: "Window cancellation scope regression".to_owned(),
        logical_size: Some((320, 240)),
        default_font: Some(crate::text_sys::family::Family::SansSerif),
        ..Default::default()
    }
}
fn dispatch(window: &mut Window<ScopeRoot>, event: PlatformEvent) {
    WindowEventVisitor {
        target_id: window.id().unwrap(),
        event: Some(event),
        presented_size: None,
        native_drag_request: None,
    }
    .visit(window)
    .unwrap();
}
fn action(window: &mut Window<ScopeRoot>, action: UiAction) {
    let mut visitor = UiActionVisitor::new(window.id().unwrap(), action);
    visitor.visit(window).unwrap();
    assert!(matches!(
        visitor.finish(),
        UiActionDispatch::Complete(Ok(_))
    ));
}
struct DropCounter(Arc<AtomicUsize>);
impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

pub(crate) fn run(event_loop: &NativeEventLoop<AppEvent>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut bus = MessageBusBuilder::new();
    bus.register::<ResourceCompletion<u32>>();
    let (sender, receiver) = bus.build(event_loop.create_proxy(), AutomationChangeHub::default());
    let application = AsyncExecutor::new(runtime.handle().clone(), sender);
    input_errors::run(event_loop, &application);
    resize_frame::run(event_loop, &application);
    let dropped = Arc::new(AtomicUsize::new(0));
    let observed = dropped.clone();
    let mut first = Window::<ScopeRoot>::new(config()).spawn_task(0, move |_| {
        let guard = DropCounter(observed.clone());
        async move {
            let _guard = guard;
            std::future::pending::<anyhow::Result<()>>().await
        }
    });
    let mut second = Window::<ScopeRoot>::new(config());
    assert!(first.async_executor().is_none());
    assert!(!first.start_task(0));
    assert!(!first.spawn_async_task(|_| async { Ok(()) }));
    let (first_model, second_model) = (Model::default(), Model::default());
    first
        .open(event_loop.handle(), &application, first_model.clone())
        .unwrap();
    second
        .open(event_loop.handle(), &application, second_model.clone())
        .unwrap();
    assert!(!first.start_task(99));
    assert!(first.start_task(0));
    let one_shot_dropped = Arc::new(AtomicUsize::new(0));
    let observed = one_shot_dropped.clone();
    assert!(first.spawn_async_task(move |_| {
        let guard = DropCounter(observed);
        async move {
            let _guard = guard;
            std::future::pending::<anyhow::Result<()>>().await
        }
    }));
    assert!(
        !first_model.scopes.borrow().is_empty(),
        "mount/layout callbacks must be exercised"
    );

    // Exercise native commands/pointer routing, automation commands and a new layout frame.
    let before = first_model.scopes.borrow().len();
    dispatch(
        &mut first,
        PlatformEvent::NativeCommand("scope.record".into()),
    );
    assert_eq!(first_model.scopes.borrow().len(), before + 1);
    action(
        &mut first,
        UiAction::InvokeCommand {
            id: "scope.record".into(),
        },
    );
    assert_eq!(first_model.scopes.borrow().len(), before + 2);
    for state in [ElementState::Pressed, ElementState::Released] {
        dispatch(
            &mut first,
            PlatformEvent::MouseInput {
                state,
                button: MouseButton::Left,
                device: crate::interaction::PointerDevice::Mouse,
                x: 20.0,
                y: 20.0,
            },
        );
    }
    assert_eq!(first_model.scopes.borrow().len(), before + 3);
    first.get_widget_mut().unwrap().root.height(px(180.0));
    let mut refresh = WindowEventVisitor {
        target_id: first.id().unwrap(),
        event: Some(PlatformEvent::AccessibilityRefreshRequested),
        presented_size: None,
        native_drag_request: None,
    };
    refresh.visit(&mut first).unwrap();
    assert_eq!(
        refresh.presented_size,
        Some(first.state.as_ref().unwrap().ui.physical_size())
    );
    assert!(
        first_model.scopes.borrow().len() > before + 3,
        "layout callbacks must run again"
    );

    // Keep resource owners alive after close: cancellation comes from the window scope itself.
    let closed_resource = AsyncResource::<u32>::new();
    closed_resource
        .load(first.async_executor().unwrap(), |_| std::future::pending())
        .unwrap();
    let sibling_resource = AsyncResource::<u32>::new();
    sibling_resource
        .load(second.async_executor().unwrap(), |_| async { Ok(7) })
        .unwrap();
    let application_work = Arc::new(AtomicUsize::new(0));
    let observed = application_work.clone();
    application.spawn(move |_| async move {
        observed.store(1, Ordering::SeqCst);
        Ok(())
    });
    let retired = first.async_executor().unwrap().clone();
    first.close();
    assert!(retired.global_cancel_token().is_cancelled());
    assert!(
        !application.global_cancel_token().is_cancelled(),
        "closing one window must not cancel the application's executor or sibling windows"
    );
    assert!(
        !second
            .async_executor()
            .unwrap()
            .global_cancel_token()
            .is_cancelled()
    );
    assert!(
        first_model
            .scopes
            .borrow()
            .iter()
            .all(CancellationToken::is_cancelled),
        "every callback must use its window scope"
    );
    assert!(
        second_model
            .scopes
            .borrow()
            .iter()
            .all(|token| !token.is_cancelled())
    );
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            while closed_resource.snapshot().status() == ResourceStatus::Loading
                || sibling_resource.snapshot().status() == ResourceStatus::Loading
                || application_work.load(Ordering::SeqCst) != 1
                || dropped.load(Ordering::SeqCst) != 2
                || one_shot_dropped.load(Ordering::SeqCst) != 1
            {
                if let Ok(completion) = receiver.try_recv::<ResourceCompletion<u32>>() {
                    if completion.belongs_to(&closed_resource) {
                        closed_resource.apply(completion);
                    } else {
                        sibling_resource.apply(completion);
                    }
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    });
    assert_eq!(closed_resource.snapshot().status(), ResourceStatus::Idle);
    assert_eq!(sibling_resource.snapshot().value(), Some(&7));

    // A failed first frame must cancel the scope even though it was never installed in Window.
    let failed_model = Model {
        fail_on_mount: true,
        ..Default::default()
    };
    let mut failed = Window::<ScopeRoot>::new(config());
    assert!(
        failed
            .open(event_loop.handle(), &application, failed_model.clone())
            .is_err()
    );
    assert!(!failed.is_open());
    assert!(!failed_model.scopes.borrow().is_empty());
    assert!(
        failed_model
            .scopes
            .borrow()
            .iter()
            .all(CancellationToken::is_cancelled)
    );
    assert!(!application.global_cancel_token().is_cancelled());

    first
        .open(event_loop.handle(), &application, Model::default())
        .unwrap();
    let reopened = first.async_executor().unwrap().clone();
    assert!(!reopened.global_cancel_token().is_cancelled());
    assert!(retired.global_cancel_token().is_cancelled());
    drop(first);
    assert!(
        reopened.global_cancel_token().is_cancelled(),
        "dropping a window without close must cancel its scope"
    );
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            while dropped.load(Ordering::SeqCst) != 3 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    });
    application.global_cancel_token().cancel();
    assert!(
        second
            .async_executor()
            .unwrap()
            .global_cancel_token()
            .is_cancelled()
    );
    assert!(!second.spawn_async_task(|_| async { Ok(()) }));
    second.close();
}
