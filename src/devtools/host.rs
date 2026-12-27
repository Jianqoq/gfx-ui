use crate::{
    app::{AppVisitor, EventLoopHandle, Window},
    build::{Widget, WidgetInit, WidgetTraceCollect},
    errors::Result,
    utils::async_executor::AsyncExecutor,
    window::{
        automation::UiActionVisitor,
        platform_window::PlatformWindowId,
        visitors::{AccessibilitySyncVisitor, IdleVisitor, WindowEventVisitor},
    },
};

use super::DevtoolsSession;

trait DevtoolsWindowAdapter {
    fn open(
        &mut self,
        event_loop: &EventLoopHandle,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()>;
    fn visit_window_event(&mut self, visitor: &mut WindowEventVisitor) -> Result<()>;
    fn sync_accessibility(&mut self, visitor: &mut AccessibilitySyncVisitor) -> Result<()>;
    fn dispatch_ui_action(&mut self, visitor: &mut UiActionVisitor) -> Result<()>;
    fn schedule_idle(&mut self, visitor: &mut IdleVisitor) -> Result<()>;
    fn is_window_id(&self, target: PlatformWindowId) -> bool;
    fn is_open(&self) -> bool;
    fn close(&mut self);
}

struct TypedDevtoolsWindow<W>
where
    W: Widget + WidgetTraceCollect + 'static,
    for<'a> W: WidgetInit<Args<'a> = DevtoolsSession>,
{
    window: Window<W>,
    session: DevtoolsSession,
}

impl<W> DevtoolsWindowAdapter for TypedDevtoolsWindow<W>
where
    W: Widget + WidgetTraceCollect + 'static,
    for<'a> W: WidgetInit<Args<'a> = DevtoolsSession>,
{
    fn open(
        &mut self,
        event_loop: &EventLoopHandle,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        self.window
            .open(event_loop, async_executor, self.session.clone())
    }

    fn visit_window_event(&mut self, visitor: &mut WindowEventVisitor) -> Result<()> {
        visitor.visit(&mut self.window)
    }

    fn sync_accessibility(&mut self, visitor: &mut AccessibilitySyncVisitor) -> Result<()> {
        visitor.visit(&mut self.window)
    }

    fn dispatch_ui_action(&mut self, visitor: &mut UiActionVisitor) -> Result<()> {
        visitor.visit(&mut self.window)
    }

    fn schedule_idle(&mut self, visitor: &mut IdleVisitor) -> Result<()> {
        visitor.visit(&mut self.window)
    }

    fn is_window_id(&self, target: PlatformWindowId) -> bool {
        self.window.is_window_id(target)
    }

    fn is_open(&self) -> bool {
        self.window.is_open()
    }

    fn close(&mut self) {
        self.window.close();
    }
}

/// Type-erased detached window supplied by the renderer or an application.
///
/// This is the inspector-window implementation seam, not an application integration
/// surface. Applications control lifecycle through [`DevtoolsCommand`].
#[doc(hidden)]
pub struct DevtoolsWindow {
    inner: Box<dyn DevtoolsWindowAdapter>,
}

impl DevtoolsWindow {
    #[doc(hidden)]
    pub fn new<W>(window: Window<W>, session: DevtoolsSession) -> Self
    where
        W: Widget + WidgetTraceCollect + 'static,
        for<'a> W: WidgetInit<Args<'a> = DevtoolsSession>,
    {
        Self {
            inner: Box::new(TypedDevtoolsWindow { window, session }),
        }
    }
}

/// Optional application override for the renderer-owned default inspector window.
#[doc(hidden)]
pub struct DevtoolsWindowRegistration {
    create: fn(DevtoolsSession, Option<(u32, u32)>) -> anyhow::Result<DevtoolsWindow>,
}

impl DevtoolsWindowRegistration {
    #[doc(hidden)]
    pub const fn new(
        create: fn(DevtoolsSession, Option<(u32, u32)>) -> anyhow::Result<DevtoolsWindow>,
    ) -> Self {
        Self { create }
    }
}

inventory::collect!(DevtoolsWindowRegistration);

pub(crate) struct DevtoolsHost {
    session: DevtoolsSession,
    window: DevtoolsWindow,
}

impl DevtoolsHost {
    pub(crate) fn new(
        session: DevtoolsSession,
        logical_size: Option<(u32, u32)>,
    ) -> anyhow::Result<Self> {
        let mut registrations = inventory::iter::<DevtoolsWindowRegistration>.into_iter();
        let registration = registrations.next();
        if registrations.next().is_some() {
            anyhow::bail!("multiple Devtools windows were registered");
        }
        let window = match registration {
            Some(registration) => (registration.create)(session.clone(), logical_size)?,
            None => super::widgets::devtools::create_window(session.clone(), logical_size),
        };
        Ok(Self::from_window(session, window))
    }

    fn from_window(session: DevtoolsSession, window: DevtoolsWindow) -> Self {
        session.deactivate();
        Self { session, window }
    }

    pub(crate) fn session(&self) -> DevtoolsSession {
        self.session.clone()
    }

    pub(crate) fn open(
        &mut self,
        event_loop: &EventLoopHandle,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        if !self.window.inner.is_open() {
            self.window.inner.open(event_loop, async_executor)?;
        }
        self.session.set_inspecting(true);
        Ok(())
    }

    pub(crate) fn visit_window_event(&mut self, visitor: &mut WindowEventVisitor) -> Result<()> {
        self.window.inner.visit_window_event(visitor)
    }

    pub(crate) fn sync_accessibility(
        &mut self,
        visitor: &mut AccessibilitySyncVisitor,
    ) -> Result<()> {
        self.window.inner.sync_accessibility(visitor)
    }

    pub(crate) fn dispatch_ui_action(&mut self, visitor: &mut UiActionVisitor) -> Result<()> {
        self.window.inner.dispatch_ui_action(visitor)
    }

    pub(crate) fn schedule_idle(&mut self, visitor: &mut IdleVisitor) -> Result<()> {
        self.window.inner.schedule_idle(visitor)
    }

    pub(crate) fn is_window_id(&self, target: PlatformWindowId) -> bool {
        self.window.inner.is_window_id(target)
    }

    pub(crate) fn close(&mut self) {
        self.session.deactivate();
        self.window.inner.close();
    }

    pub(crate) fn take_close_requested(&self) -> bool {
        self.session.take_close_requested()
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use crate::{
        message::MessageBusBuilder,
        window::{
            app_event::AppEvent, automation::AutomationChangeHub,
            platform_event_loop::NativeEventLoop,
        },
    };
    use std::{cell::Cell, rc::Rc};

    #[derive(Default)]
    struct WindowState {
        open: Cell<bool>,
        open_count: Cell<usize>,
        close_count: Cell<usize>,
    }

    struct RecordingWindow(Rc<WindowState>);

    impl DevtoolsWindowAdapter for RecordingWindow {
        fn open(&mut self, _: &EventLoopHandle, _: &AsyncExecutor) -> anyhow::Result<()> {
            self.0.open.set(true);
            self.0.open_count.set(self.0.open_count.get() + 1);
            Ok(())
        }

        fn visit_window_event(&mut self, _: &mut WindowEventVisitor) -> Result<()> {
            Ok(())
        }

        fn sync_accessibility(&mut self, _: &mut AccessibilitySyncVisitor) -> Result<()> {
            Ok(())
        }

        fn dispatch_ui_action(&mut self, _: &mut UiActionVisitor) -> Result<()> {
            Ok(())
        }

        fn schedule_idle(&mut self, _: &mut IdleVisitor) -> Result<()> {
            Ok(())
        }

        fn is_window_id(&self, _: PlatformWindowId) -> bool {
            false
        }

        fn is_open(&self) -> bool {
            self.0.open.get()
        }

        fn close(&mut self) {
            if self.0.open.replace(false) {
                self.0.close_count.set(self.0.close_count.get() + 1);
            }
        }
    }

    impl DevtoolsHost {
        pub(crate) fn for_runner_test(session: DevtoolsSession) -> Self {
            Self::recording(session).0
        }

        fn recording(session: DevtoolsSession) -> (Self, Rc<WindowState>) {
            let state = Rc::new(WindowState::default());
            let window = DevtoolsWindow {
                inner: Box::new(RecordingWindow(state.clone())),
            };
            (Self::from_window(session, window), state)
        }
    }

    fn executor() -> (
        tokio::runtime::Runtime,
        NativeEventLoop<AppEvent>,
        AsyncExecutor,
    ) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let event_loop = NativeEventLoop::new().unwrap();
        let proxy = event_loop.create_proxy();
        let (sender, _) = MessageBusBuilder::new().build(proxy, AutomationChangeHub::default());
        let executor = AsyncExecutor::new(runtime.handle().clone(), sender);
        (runtime, event_loop, executor)
    }

    #[test]
    fn application_commands_can_close_and_reopen_the_same_devtools_host() {
        let (_runtime, event_loop, executor) = executor();
        let session = DevtoolsSession::new();
        let (mut host, state) = DevtoolsHost::recording(session.clone());

        assert!(!session.is_inspecting());
        host.open(event_loop.handle(), &executor).unwrap();
        assert!(session.is_inspecting());
        assert!(state.open.get());
        host.open(event_loop.handle(), &executor).unwrap();
        assert_eq!(state.open_count.get(), 1);
        host.close();
        assert!(!state.open.get());
        assert!(!session.is_inspecting());
        host.open(event_loop.handle(), &executor).unwrap();

        assert!(session.is_inspecting());
        assert_eq!(state.open_count.get(), 2);
        assert_eq!(state.close_count.get(), 1);
    }
}
