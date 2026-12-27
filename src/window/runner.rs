use std::{any::Any, cell::RefCell, marker::PhantomData, rc::Rc, sync::Arc, time::Instant};

use rustc_hash::FxHashMap;

use crate::utils::async_executor::AsyncExecutor;
use crate::window::app_event::AppEvent;
use crate::window::automation::{
    AutomationChangeHub, AutomationScenarioError, AutomationScenarioReport, UiAction,
    UiActionDispatch, UiActionDispatchQueue, UiActionRequestParts, UiActionVisitor,
    UiAutomationError,
};
use crate::window::message::MessageContext;
use crate::window::modal_event_dispatch;
use crate::window::multi_window::App;
use crate::window::platform_event::{
    MODAL_DEADLINE_HEADROOM, ModalWakeReason, PlatformEvent, PlatformEventEnvelope, RedrawSource,
};
use crate::window::platform_event_loop::{
    EventLoopHandle, EventLoopProxy, NativeEventLoop, ReadyEvent,
};
use crate::window::platform_window::PlatformWindowId;
use crate::window::resize_tracker::ResizeTracker;
use crate::window::ui::commands::{ActiveShortcut, consume_active_shortcut};
use crate::window::visitors::{
    AccessibilitySyncVisitor, AnyOpenVisitor, IdleVisitor, WindowEventVisitor,
};
use crate::{message::MessageBusBuilder, window::message::MessageHandlers};

type EventCallback<A> = Box<
    dyn for<'a> FnMut(&'a mut A, &'a EventLoopHandle, &'a AsyncExecutor) -> anyhow::Result<()>
        + 'static,
>;
type CloseRequestedCallback<A> =
    Box<dyn FnMut(&mut A, PlatformWindowId) -> anyhow::Result<bool> + 'static>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DevtoolsShortcutAction {
    None,
    Consume,
    Toggle,
}

struct DevtoolsShortcutBinding {
    shortcut: crate::Shortcut,
    modifiers: FxHashMap<PlatformWindowId, crate::input::ModifiersState>,
    active: Vec<ActiveShortcut>,
}

impl DevtoolsShortcutBinding {
    fn new(shortcut: crate::Shortcut) -> Self {
        Self {
            shortcut,
            modifiers: FxHashMap::default(),
            active: Vec::new(),
        }
    }

    fn handle(
        &mut self,
        window_id: PlatformWindowId,
        event: &PlatformEvent,
    ) -> DevtoolsShortcutAction {
        match event {
            PlatformEvent::ModifiersChanged(modifiers) => {
                self.modifiers.insert(window_id, *modifiers);
                DevtoolsShortcutAction::None
            }
            PlatformEvent::WindowFocused(false) | PlatformEvent::Destroyed => {
                self.modifiers.remove(&window_id);
                DevtoolsShortcutAction::None
            }
            PlatformEvent::KeyboardInput(input) => {
                if consume_active_shortcut(&mut self.active, input) {
                    return DevtoolsShortcutAction::Consume;
                }
                let modifiers = self.modifiers.get(&window_id).copied().unwrap_or_default();
                if self.shortcut.matches(input, modifiers) {
                    self.active
                        .push(ActiveShortcut::new(self.shortcut.clone(), input));
                    DevtoolsShortcutAction::Toggle
                } else {
                    DevtoolsShortcutAction::None
                }
            }
            _ => DevtoolsShortcutAction::None,
        }
    }
}

pub struct AppRunner<A: App> {
    render_config: crate::rendering::config::RenderConfig,
    app: A,
    msg_bus_builder: MessageBusBuilder,
    msg_handlers: MessageHandlers<A>,
    close_requested: Option<CloseRequestedCallback<A>>,
    devtools_commands: Rc<RefCell<Vec<crate::devtools::DevtoolsCommand>>>,
    devtools_open_on_start: bool,
    devtools_logical_size: Option<(u32, u32)>,
    devtools_shortcut: Option<crate::Shortcut>,
}

impl<A: App + 'static> AppRunner<A> {
    pub fn new(app: A) -> Self {
        let (msg_bus_builder, msg_handlers, devtools_commands) = {
            let mut msg_bus_builder = MessageBusBuilder::new();
            let mut msg_handlers = MessageHandlers::new();
            let commands = Rc::new(RefCell::new(Vec::new()));
            let pending = commands.clone();
            msg_bus_builder.register::<crate::devtools::DevtoolsCommand>();
            msg_handlers.on(move |command, _, _| {
                pending.borrow_mut().push(command);
                Ok(())
            });
            (msg_bus_builder, msg_handlers, commands)
        };
        Self {
            render_config: Default::default(),
            app,
            msg_bus_builder,
            msg_handlers,
            close_requested: None,
            devtools_commands,
            devtools_open_on_start: false,
            devtools_logical_size: None,
            devtools_shortcut: None,
        }
    }

    /// Open the built-in Devtools window when the application starts.
    ///
    /// Without this opt-in, Devtools remains uninitialized until the application sends
    /// [`DevtoolsCommand::Open`](crate::devtools::DevtoolsCommand) through its normal message
    /// sender.
    pub fn open_devtools_on_start(mut self) -> Self {
        self.devtools_open_on_start = true;
        self
    }

    /// Bind one application-chosen shortcut to the Devtools window lifecycle.
    ///
    /// The binding is active in both application and detached Devtools windows, allowing the same
    /// key to open and close the tool after focus moves. No shortcut is installed by default.
    pub fn devtools_shortcut(mut self, shortcut: crate::Shortcut) -> Self {
        self.devtools_shortcut = Some(shortcut);
        self
    }

    /// Set the initial Devtools client area in logical pixels, independent of display scale.
    /// Zero dimensions are rejected when running the application. Each reopen uses this size.
    pub fn devtools_logical_size(mut self, width: u32, height: u32) -> Self {
        self.devtools_logical_size = Some((width, height));
        self
    }

    /// Decide whether an operating-system close request may close its target window.
    ///
    /// Return `false` to keep the window open, for example after the user cancels an unsaved-file
    /// prompt. Programmatic [`Window::close`](crate::app::Window::close) remains unconditional.
    pub fn on_close_requested(
        mut self,
        callback: impl FnMut(&mut A, PlatformWindowId) -> anyhow::Result<bool> + 'static,
    ) -> Self {
        self.close_requested = Some(Box::new(callback));
        self
    }

    pub fn on_message<T>(
        mut self,
        f: impl for<'a> FnMut(T, &'a mut A, MessageContext<'a>) -> anyhow::Result<()> + 'static,
    ) -> Self
    where
        T: Any + Send + Sync + 'static,
    {
        self.msg_bus_builder.register::<T>();
        self.msg_handlers.on(f);
        self
    }

    /// Select the rendering implementation and default presentation policy for every window,
    /// including dynamically opened windows and Devtools. No process-global configuration is used.
    pub fn render_config(mut self, config: crate::rendering::config::RenderConfig) -> Self {
        self.render_config = config;
        self
    }

    pub fn run(self, args: A::Args<'_>) -> anyhow::Result<()> {
        if let Some((width, height)) = self.devtools_logical_size {
            anyhow::ensure!(
                width > 0 && height > 0,
                "Devtools dimensions must be positive"
            );
        }
        let runtime = tokio::runtime::Runtime::new()?;
        let event_loop = NativeEventLoop::<AppEvent>::new()?.with_render_config(self.render_config);
        let proxy = event_loop.create_proxy();
        let event_proxy = proxy.clone();
        let automation_changes = AutomationChangeHub::default();
        let (sender, receiver) = self
            .msg_bus_builder
            .build(proxy, automation_changes.clone());
        let async_executor = AsyncExecutor::new(runtime.handle().clone(), sender);
        let devtools_open_on_start = self.devtools_open_on_start;
        let mut handlers = self.msg_handlers;
        let on_user_event: EventCallback<A> = Box::new(move |app, event_loop, executor| {
            handlers.dispatch_all(&receiver, app, event_loop, executor)?;
            Ok(())
        });
        let mut handler: Handler<A> = Handler {
            app: self.app,
            on_user_event,
            async_executor,
            automation_changes,
            event_proxy,
            ui_actions: UiActionDispatchQueue::default(),
            resize_tracker: ResizeTracker::new(),
            terminal_error: None,
            close_requested: self.close_requested,
            devtools: None,
            devtools_logical_size: self.devtools_logical_size,
            devtools_commands: self.devtools_commands,
            devtools_shortcut: self.devtools_shortcut.map(DevtoolsShortcutBinding::new),
            devtools_host_factory: PhantomData,
        };
        handler
            .app
            .init(event_loop.handle(), &handler.async_executor, args)?;
        if devtools_open_on_start {
            handler.open_devtools(event_loop.handle())?;
        }
        handler.run(event_loop)
    }
}

trait DevtoolsHostFactory {
    fn create(
        session: crate::devtools::DevtoolsSession,
        logical_size: Option<(u32, u32)>,
    ) -> anyhow::Result<crate::devtools::DevtoolsHost>;
}

struct RegisteredDevtoolsHostFactory;

impl DevtoolsHostFactory for RegisteredDevtoolsHostFactory {
    fn create(
        session: crate::devtools::DevtoolsSession,
        logical_size: Option<(u32, u32)>,
    ) -> anyhow::Result<crate::devtools::DevtoolsHost> {
        crate::devtools::DevtoolsHost::new(session, logical_size)
    }
}

struct Handler<A: App, F = RegisteredDevtoolsHostFactory> {
    app: A,
    on_user_event: EventCallback<A>,
    async_executor: AsyncExecutor,
    automation_changes: AutomationChangeHub,
    event_proxy: Arc<EventLoopProxy<AppEvent>>,
    ui_actions: UiActionDispatchQueue,
    resize_tracker: ResizeTracker<crate::window::platform_window::PlatformWindowId>,
    terminal_error: Option<anyhow::Error>,
    close_requested: Option<CloseRequestedCallback<A>>,
    devtools: Option<crate::devtools::DevtoolsHost>,
    devtools_logical_size: Option<(u32, u32)>,
    devtools_commands: Rc<RefCell<Vec<crate::devtools::DevtoolsCommand>>>,
    devtools_shortcut: Option<DevtoolsShortcutBinding>,
    devtools_host_factory: PhantomData<F>,
}

impl<A: App + 'static, F: DevtoolsHostFactory> Handler<A, F> {
    fn close_window_by_id(&mut self, target_id: PlatformWindowId) -> anyhow::Result<()> {
        if self
            .devtools
            .as_ref()
            .is_some_and(|devtools| devtools.is_window_id(target_id))
        {
            return self.close_devtools();
        }
        self.app.close_window_by_id(target_id)
    }

    fn open_devtools(&mut self, event_loop: &EventLoopHandle) -> anyhow::Result<()> {
        if let Some(devtools) = &self.devtools {
            self.app
                .visit(&mut crate::devtools::AttachDevtoolsVisitor::new(
                    devtools.session(),
                ))?;
            return Ok(());
        }

        let session = crate::devtools::DevtoolsSession::new();
        let mut devtools = F::create(session.clone(), self.devtools_logical_size)?;
        if let Err(error) = self
            .app
            .visit(&mut crate::devtools::AttachDevtoolsVisitor::new(session))
        {
            return Err(self.rollback_devtools_activation(error));
        }
        if let Err(error) = devtools.open(event_loop, &self.async_executor) {
            devtools.close();
            return Err(self.rollback_devtools_activation(error));
        }
        self.devtools = Some(devtools);
        Ok(())
    }

    fn close_devtools(&mut self) -> anyhow::Result<()> {
        let Some(mut devtools) = self.devtools.take() else {
            return Ok(());
        };
        devtools.close();
        self.detach_devtools_targets()?;
        Ok(())
    }

    fn detach_devtools_targets(&mut self) -> crate::errors::Result<()> {
        let mut visitor = crate::devtools::DetachDevtoolsVisitor::default();
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.app.visit(&mut visitor));
        errors.record(visitor.finish());
        errors.finish()
    }

    fn rollback_devtools_activation(&mut self, error: anyhow::Error) -> anyhow::Error {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(Err::<(), _>(error));
        errors.record(self.detach_devtools_targets());
        errors
            .finish_anyhow()
            .expect_err("the activation error is always retained")
    }

    fn apply_devtools_command(
        &mut self,
        command: crate::devtools::DevtoolsCommand,
        event_loop: &EventLoopHandle,
    ) -> anyhow::Result<()> {
        match command {
            crate::devtools::DevtoolsCommand::Open => self.open_devtools(event_loop),
            crate::devtools::DevtoolsCommand::Close => self.close_devtools(),
            crate::devtools::DevtoolsCommand::Toggle if self.devtools.is_some() => {
                self.close_devtools()
            }
            crate::devtools::DevtoolsCommand::Toggle => self.open_devtools(event_loop),
        }
    }

    fn apply_devtools_commands(&mut self, event_loop: &EventLoopHandle) -> anyhow::Result<()> {
        let commands = std::mem::take(&mut *self.devtools_commands.borrow_mut());
        for command in commands {
            self.apply_devtools_command(command, event_loop)?;
        }
        Ok(())
    }

    fn attach_devtools_targets(&mut self) -> anyhow::Result<()> {
        let Some(session) = self
            .devtools
            .as_ref()
            .map(crate::devtools::DevtoolsHost::session)
        else {
            return Ok(());
        };
        self.app
            .visit(&mut crate::devtools::AttachDevtoolsVisitor::new(session))
    }

    fn run(&mut self, mut event_loop: NativeEventLoop<AppEvent>) -> anyhow::Result<()> {
        let result = self.run_events(&mut event_loop);
        let shutdown = event_loop.shutdown();
        match result {
            Ok(()) => shutdown,
            Err(error) => Err(crate::errors::TeardownErrors::with_cleanup(error, shutdown)),
        }
    }

    fn run_events(&mut self, event_loop: &mut NativeEventLoop<AppEvent>) -> anyhow::Result<()> {
        loop {
            while let Some(event) = event_loop.try_ready_event() {
                match event {
                    ReadyEvent::User(event) => self.user_event(event_loop.handle(), event),
                    ReadyEvent::Window(event) => self.platform_event(event_loop, event),
                }
                if let Some(error) = self.terminal_error.take() {
                    return Err(error);
                }
            }
            if !self.any_open()? {
                return Ok(());
            }
            let deadline = self.next_wake(event_loop.handle(), false)?;
            if !event_loop
                .wait_and_dispatch(deadline, |event| self.platform_event(event_loop, event))?
            {
                return Ok(());
            }
            if let Some(error) = self.terminal_error.take() {
                return Err(error);
            }
        }
    }

    fn platform_event(
        &mut self,
        event_loop: &NativeEventLoop<AppEvent>,
        envelope: PlatformEventEnvelope,
    ) {
        let deadline_wake = matches!(
            envelope.event,
            PlatformEvent::ModalLoopWake(ModalWakeReason::Deadline)
        );
        if matches!(envelope.event, PlatformEvent::ModalLoopWake(_)) {
            // Process at most one queued application event per HWND wake. This preserves the
            // platform-before-user fairness contract and prevents a continuous producer from
            // monopolizing DefWindowProc's nested resize loop.
            if let Some(event) = take_one_modal_user_event(event_loop) {
                self.user_event(event_loop.handle(), event);
            }
        } else {
            self.window_event(event_loop, envelope);
        }
        if self.terminal_error.is_none()
            && event_loop.handle().native_modal_active()
            && let Err(error) = self.next_wake(event_loop.handle(), deadline_wake)
        {
            self.terminal_error = Some(error);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &NativeEventLoop<AppEvent>,
        envelope: PlatformEventEnvelope,
    ) {
        let PlatformEventEnvelope { window_id, event } = envelope;
        #[cfg(target_os = "windows")]
        match event {
            PlatformEvent::NativeResizeFailed { request, error } => {
                self.resize_tracker.native_failed(window_id, request, error);
                self.automation_changes.notify(window_id);
                return;
            }
            PlatformEvent::NativeResizeFinished { request, result } => {
                match result {
                    Ok(size) => self
                        .resize_tracker
                        .native_finished(window_id, request, size),
                    Err(error) => {
                        let error = anyhow::Error::new(error);
                        self.resize_tracker.native_failed(
                            window_id,
                            request,
                            UiAutomationError::ActionFailed(format!("{error:#}")),
                        );
                        // The early failure may already have completed its waiter; retain final
                        // cleanup errors even after that waiter or window has been retired.
                        log::error!("native resize error: {error:?}");
                    }
                }
                self.automation_changes.notify(window_id);
                return;
            }
            _ => {}
        }
        let shortcut_action = self
            .devtools_shortcut
            .as_mut()
            .map_or(DevtoolsShortcutAction::None, |binding| {
                binding.handle(window_id, &event)
            });
        match shortcut_action {
            DevtoolsShortcutAction::None => {}
            DevtoolsShortcutAction::Consume => return,
            DevtoolsShortcutAction::Toggle => {
                if let Err(error) = self.apply_devtools_command(
                    crate::devtools::DevtoolsCommand::Toggle,
                    event_loop.handle(),
                ) {
                    log::error!("devtools shortcut error: {error:?}");
                }
                return;
            }
        }
        let resized = match event {
            PlatformEvent::Resized { width, height } if width > 0 && height > 0 => {
                Some((width, height))
            }
            _ => None,
        };
        let close_requested = matches!(event, PlatformEvent::CloseRequested);
        let destroyed = matches!(event, PlatformEvent::Destroyed);
        let mut closed = false;
        let mut presented_size = None;
        let mut native_drag_request = None;
        let dispatch_result = if close_requested {
            if self
                .devtools
                .as_ref()
                .is_some_and(|devtools| devtools.is_window_id(window_id))
            {
                closed = true;
                self.close_devtools()
            } else {
                dispatch_close_requested(&mut self.app, &mut self.close_requested, window_id).map(
                    |did_close| {
                        closed = did_close;
                    },
                )
            }
        } else if destroyed {
            self.close_window_by_id(window_id)
                .map(|()| closed = true)
                .map_err(|error| error.context("close window error"))
        } else {
            let mut visitor = WindowEventVisitor {
                target_id: window_id,
                event: Some(event),
                presented_size: None,
                native_drag_request: None,
            };
            let result = self
                .app
                .visit(&mut visitor)
                .and_then(|()| {
                    if let Some(devtools) = self.devtools.as_mut() {
                        devtools.visit_window_event(&mut visitor)?;
                    }
                    Ok(())
                })
                .map_err(|error| error.context("window event error"));
            presented_size = visitor.presented_size;
            native_drag_request = visitor.native_drag_request;
            result
        };
        if self
            .devtools
            .as_ref()
            .is_some_and(crate::devtools::DevtoolsHost::take_close_requested)
        {
            if let Err(error) = self.close_devtools() {
                log::error!("devtools close error: {error:?}");
            }
            closed = true;
        }

        if resized.is_some() {
            if let Err(error) = &dispatch_result {
                self.resize_tracker.complete_target(
                    window_id,
                    Err(UiAutomationError::ActionFailed(error.to_string())),
                );
            }
        } else if closed {
            self.resize_tracker
                .complete_target(window_id, Err(UiAutomationError::WindowClosed));
        }
        if let Some(size) = presented_size {
            self.resize_tracker.complete_presented(window_id, size);
            self.resume_ui_action_after_present(window_id);
        }
        if closed {
            self.automation_changes.close(window_id);
            self.complete_queued_ui_actions(window_id, UiAutomationError::WindowClosed);
        } else {
            self.automation_changes.notify(window_id);
        }
        if dispatch_result.is_ok()
            && let Some(request) = native_drag_request
        {
            let mut dispatch = |event| self.platform_event(event_loop, event);
            if let Err(error) =
                modal_event_dispatch::with_dispatcher(&mut dispatch, || request.start())
            {
                log::error!("native window drag error: {error}");
            }
        }
        if let Err(error) = dispatch_result {
            log::error!("{error:#}");
        }
    }

    fn user_event(&mut self, event_loop: &EventLoopHandle, event: AppEvent) {
        match event {
            AppEvent::UserMessage => {
                if let Err(error) =
                    (self.on_user_event)(&mut self.app, event_loop, &self.async_executor)
                {
                    log::error!("user event error: {error:?}");
                }
                if let Err(error) = self.apply_devtools_commands(event_loop) {
                    log::error!("devtools command error: {error:?}");
                }
                if let Err(error) = self.attach_devtools_targets() {
                    log::error!("devtools target attach error: {error:?}");
                }
                let mut visitor = AccessibilitySyncVisitor;
                let result = self.app.visit(&mut visitor).and_then(|()| {
                    if let Some(devtools) = self.devtools.as_mut() {
                        devtools.sync_accessibility(&mut visitor)?;
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    log::error!("accessibility sync error: {error:?}");
                }
                self.automation_changes.notify_all();
            }
            AppEvent::RedrawRequested(window_id) => {
                let mut visitor = WindowEventVisitor {
                    target_id: window_id,
                    event: Some(PlatformEvent::RedrawRequested(RedrawSource::Explicit)),
                    presented_size: None,
                    native_drag_request: None,
                };
                let result = self.app.visit(&mut visitor).and_then(|()| {
                    if let Some(devtools) = self.devtools.as_mut() {
                        devtools.visit_window_event(&mut visitor)?;
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    log::error!("redraw error: {error}");
                }
                if let Some(size) = visitor.presented_size {
                    self.resize_tracker.complete_presented(window_id, size);
                    self.resume_ui_action_after_present(window_id);
                }
                self.automation_changes.notify(window_id);
            }
            AppEvent::ResumeUiAction(target) => {
                if let Some(request) = self.ui_actions.take_scheduled(target) {
                    self.dispatch_ui_action(request);
                }
            }
            AppEvent::UiAction(request) => {
                if !request.is_cancelled()
                    && let Some(request) = self.ui_actions.submit(request.into_parts())
                {
                    self.dispatch_ui_action(request);
                }
            }
            AppEvent::AutomationScenarioFinished { target, result } => {
                self.resize_tracker
                    .complete_target(target, Err(UiAutomationError::WindowClosed));
                self.automation_changes.close(target);
                self.complete_queued_ui_actions(target, UiAutomationError::WindowClosed);
                self.terminal_error = finish_automation_scenario(&mut self.app, target, result);
            }
        }
    }

    fn dispatch_ui_action(&mut self, request: UiActionRequestParts) {
        if request.is_cancelled() {
            self.schedule_next_ui_action(request.target);
            return;
        }
        let UiActionRequestParts {
            target,
            action,
            change_source,
            completion,
        } = request;
        let changes_semantics = !matches!(&action, UiAction::SnapshotSemantics);
        let mut visitor = UiActionVisitor::new(target, action);
        let visit_result = self.app.visit(&mut visitor).and_then(|()| {
            if let Some(devtools) = self.devtools.as_mut() {
                devtools.dispatch_ui_action(&mut visitor)?;
            }
            Ok(())
        });
        let dispatch = match visit_result {
            Ok(()) => visitor.finish(),
            Err(error) => {
                UiActionDispatch::Complete(Err(UiAutomationError::ActionFailed(error.to_string())))
            }
        };
        if let UiActionDispatch::Deferred(action) = dispatch {
            // Root-cause fix: a surface timeout/occlusion did not present the transaction. Retain
            // both the action and its completion in FIFO order until the scheduled native retry
            // successfully presents; completing here exposes stale semantics and geometry.
            self.ui_actions.defer(UiActionRequestParts {
                target,
                action,
                change_source,
                completion,
            });
            return;
        }

        let rendered_snapshot = matches!(
            &dispatch,
            UiActionDispatch::SemanticSnapshot { rendered: true, .. }
        );
        if changes_semantics {
            // Publish before completing the action so a task that immediately starts a semantic
            // wait observes this revision and does not perform an extra retry.
            self.automation_changes.notify(target);
        } else if rendered_snapshot {
            match change_source {
                Some(source) => self.automation_changes.notify_from(target, source),
                None => self.automation_changes.notify(target),
            }
        }
        match (dispatch, completion) {
            (UiActionDispatch::Complete(result), Some(completion)) => {
                let _ = completion.send(result);
            }
            (UiActionDispatch::SemanticSnapshot { result, .. }, Some(completion)) => {
                let _ = completion.send(result);
            }
            (UiActionDispatch::ResizePending(wait), completion) => {
                self.resize_tracker.register(target, wait, completion)
            }
            _ => {}
        }
        self.schedule_next_ui_action(target);
    }

    fn resume_ui_action_after_present(&mut self, target: PlatformWindowId) {
        let Some(request) = self.ui_actions.take_after_present(target) else {
            return;
        };
        if request.is_cancelled() {
            self.schedule_next_ui_action(target);
        } else if matches!(request.action, UiAction::RenderFrame) {
            if let Some(completion) = request.completion {
                let _ = completion.send(Ok(crate::window::automation::UiActionOutput::Applied));
            }
            self.schedule_next_ui_action(target);
        } else {
            self.dispatch_ui_action(request);
        }
    }

    fn schedule_next_ui_action(&mut self, target: PlatformWindowId) {
        if self.ui_actions.schedule_next(target) {
            let _ = self
                .event_proxy
                .send_event(AppEvent::ResumeUiAction(target));
        }
    }

    fn complete_queued_ui_actions(&mut self, target: PlatformWindowId, error: UiAutomationError) {
        for request in self.ui_actions.drain_target(target) {
            if let Some(completion) = request.completion {
                let _ = completion.send(Err(error.clone()));
            }
        }
    }

    fn next_wake(
        &mut self,
        event_loop: &EventLoopHandle,
        modal_deadline_wake: bool,
    ) -> anyhow::Result<Option<std::time::Instant>> {
        let now = Instant::now();
        let mut idle = IdleVisitor {
            earliest_wake: None,
            redraw_now: if modal_deadline_wake {
                now.checked_add(MODAL_DEADLINE_HEADROOM).unwrap_or(now)
            } else {
                now
            },
        };
        self.app.visit(&mut idle)?;
        if let Some(devtools) = self.devtools.as_mut() {
            devtools.schedule_idle(&mut idle)?;
        }
        Ok(if event_loop.schedule_modal_wake(idle.earliest_wake)? {
            None
        } else {
            idle.earliest_wake
        })
    }

    fn any_open(&mut self) -> anyhow::Result<bool> {
        let mut checker = AnyOpenVisitor { any_open: false };
        self.app.visit(&mut checker)?;
        Ok(checker.any_open)
    }
}

fn dispatch_close_requested<A: App>(
    app: &mut A,
    callback: &mut Option<CloseRequestedCallback<A>>,
    window_id: PlatformWindowId,
) -> anyhow::Result<bool> {
    if let Some(callback) = callback
        && !callback(app, window_id)?
    {
        return Ok(false);
    }
    app.close_window_by_id(window_id)
        .map_err(|error| error.context("close window error"))?;
    Ok(true)
}

fn take_one_modal_user_event<T: Send + 'static>(event_loop: &NativeEventLoop<T>) -> Option<T> {
    event_loop.try_user_event()
}

fn finish_automation_scenario<A: App>(
    app: &mut A,
    target: crate::window::platform_window::PlatformWindowId,
    result: Result<AutomationScenarioReport, AutomationScenarioError>,
) -> Option<anyhow::Error> {
    let close_result = app
        .close_window_by_id(target)
        .map_err(|error| error.context("could not close automation test window"));
    match (result, close_result) {
        (Ok(report), Ok(())) => {
            log::info!(
                "automation scenario '{}' passed ({} steps, {} actions)",
                report.name,
                report.steps.len(),
                report.actions.len()
            );
            None
        }
        (Ok(_), Err(close_error)) => Some(close_error),
        (Err(scenario_error), Ok(())) => Some(anyhow::Error::new(scenario_error)),
        (Err(scenario_error), Err(close_error)) => {
            Some(anyhow::Error::new(scenario_error).context(format!(
                "additionally failed to close the test window: {close_error}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{multi_window::AppVisitor, platform_window::PlatformWindowId};
    use crate::{
        app::Window,
        build::{BuildContext, WidgetInit},
        elements::Rect,
        macros::{app, component},
    };

    #[test]
    fn one_modal_wake_consumes_at_most_one_application_event() {
        let event_loop = NativeEventLoop::<u8>::new().unwrap();
        let proxy = event_loop.create_proxy();
        proxy.send_event(1).unwrap();
        proxy.send_event(2).unwrap();

        assert_eq!(take_one_modal_user_event(&event_loop), Some(1));
        assert_eq!(event_loop.try_user_event(), Some(2));
    }

    #[component(hierarchy: root)]
    struct BorrowedInitRoot {
        #[child]
        root: Rect,
    }

    impl WidgetInit for BorrowedInitRoot {
        type Args<'a> = &'a u32;

        fn init(
            self: &mut Box<Self>,
            _: &mut BuildContext,
            _: Self::Args<'_>,
        ) -> anyhow::Result<()> {
            Ok(())
        }
    }

    #[app(hierarchy: window, args: &'a u32)]
    struct MacroApp {
        window: Window<BorrowedInitRoot>,
    }

    #[test]
    fn app_macro_accepts_a_user_declared_borrowed_argument_type() {
        fn accepts_macro_args<'a>(_: <MacroApp as App>::Args<'a>) {}

        let value = 42;
        accepts_macro_args(&value);
    }

    #[test]
    fn runner_visitor_attaches_one_session_without_application_wiring() {
        let mut app = MacroApp {
            window: Window::new(Default::default()),
        };
        let session = crate::devtools::DevtoolsSession::new();

        app.visit(&mut crate::devtools::AttachDevtoolsVisitor::new(session))
            .unwrap();

        assert!(app.window.has_devtools_session());
    }

    #[test]
    fn runtime_devtools_detaches_application_windows_when_closed() {
        let mut app = MacroApp {
            window: Window::new(Default::default()),
        };
        let session = crate::devtools::DevtoolsSession::new();

        app.visit(&mut crate::devtools::AttachDevtoolsVisitor::new(session))
            .unwrap();
        let mut visitor = crate::devtools::DetachDevtoolsVisitor::default();
        app.visit(&mut visitor).unwrap();
        visitor.finish().unwrap();

        assert!(!app.window.has_devtools_session());
    }

    #[test]
    fn application_explicitly_chooses_whether_devtools_opens_on_start() {
        let closed = AppRunner::new(MacroApp {
            window: Window::new(Default::default()),
        });
        assert!(!closed.devtools_open_on_start);

        let open = AppRunner::new(MacroApp {
            window: Window::new(Default::default()),
        })
        .open_devtools_on_start();
        assert!(open.devtools_open_on_start);
    }

    #[test]
    fn devtools_custom_size_rejects_empty_dimensions_before_startup() {
        for (width, height) in [(0, 700), (1000, 0), (0, 0)] {
            let runner = AppRunner::new(MacroApp {
                window: Window::new(Default::default()),
            })
            .devtools_logical_size(width, height);
            assert!(
                runner
                    .run(&0)
                    .unwrap_err()
                    .to_string()
                    .contains("dimensions must be positive")
            );
        }
        let runner = AppRunner::new(MacroApp {
            window: Window::new(Default::default()),
        })
        .devtools_logical_size(1200, 800);
        assert_eq!(runner.devtools_logical_size, Some((1200, 800)));
    }

    #[test]
    fn application_explicitly_chooses_the_devtools_shortcut() {
        let shortcut = crate::Shortcut::new(crate::input::Key::Named(crate::input::NamedKey::F12));
        let runner = AppRunner::new(MacroApp {
            window: Window::new(Default::default()),
        })
        .devtools_shortcut(shortcut.clone());

        assert_eq!(runner.devtools_shortcut, Some(shortcut));
    }

    #[test]
    fn devtools_shortcut_toggles_once_and_consumes_repeat_and_release() {
        let mut binding = DevtoolsShortcutBinding::new(crate::Shortcut::new(
            crate::input::Key::Named(crate::input::NamedKey::F12),
        ));
        let window_id = PlatformWindowId::next().unwrap();
        let pressed =
            crate::input::KeyInput::pressed(crate::input::Key::Named(crate::input::NamedKey::F12));

        assert_eq!(
            binding.handle(window_id, &PlatformEvent::KeyboardInput(pressed.clone())),
            DevtoolsShortcutAction::Toggle
        );
        assert_eq!(
            binding.handle(
                window_id,
                &PlatformEvent::KeyboardInput(pressed.clone().repeat(true))
            ),
            DevtoolsShortcutAction::Consume
        );
        assert_eq!(
            binding.handle(
                window_id,
                &PlatformEvent::KeyboardInput(crate::input::KeyInput::released(
                    crate::input::Key::Named(crate::input::NamedKey::F12),
                ))
            ),
            DevtoolsShortcutAction::Consume
        );
        assert_eq!(
            binding.handle(window_id, &PlatformEvent::KeyboardInput(pressed)),
            DevtoolsShortcutAction::Toggle
        );
    }

    #[test]
    fn application_message_sender_routes_devtools_commands_to_the_runner() {
        let runner = AppRunner::new(MacroApp {
            window: Window::new(Default::default()),
        });
        let AppRunner {
            mut app,
            msg_bus_builder,
            mut msg_handlers,
            devtools_commands,
            ..
        } = runner;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let proxy = event_loop.create_proxy();
        let (sender, receiver) = msg_bus_builder.build(proxy, AutomationChangeHub::default());
        let executor = AsyncExecutor::new(runtime.handle().clone(), sender.clone());

        sender
            .send(crate::devtools::DevtoolsCommand::Toggle)
            .unwrap();
        msg_handlers
            .dispatch_all(&receiver, &mut app, event_loop.handle(), &executor)
            .unwrap();

        assert_eq!(
            *devtools_commands.borrow(),
            [crate::devtools::DevtoolsCommand::Toggle]
        );
    }

    #[derive(Default)]
    struct ActivationRollbackFailureApp {
        visits: usize,
    }

    struct TestDevtoolsHostFactory;

    impl DevtoolsHostFactory for TestDevtoolsHostFactory {
        fn create(
            session: crate::devtools::DevtoolsSession,
            logical_size: Option<(u32, u32)>,
        ) -> anyhow::Result<crate::devtools::DevtoolsHost> {
            assert!(logical_size.is_none_or(|(w, h)| w > 0 && h > 0));
            Ok(crate::devtools::DevtoolsHost::for_runner_test(session))
        }
    }

    impl App for ActivationRollbackFailureApp {
        type Args<'a> = ();

        fn init(
            &mut self,
            _: &EventLoopHandle,
            _: &AsyncExecutor,
            _: Self::Args<'_>,
        ) -> anyhow::Result<()> {
            Ok(())
        }

        fn visit<V: AppVisitor>(&mut self, _: &mut V) -> anyhow::Result<()> {
            self.visits += 1;
            anyhow::bail!(match self.visits {
                1 => "activation visit failed",
                _ => "rollback visit failed",
            })
        }
    }

    #[test]
    fn devtools_activation_reports_both_primary_and_rollback_failures() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let event_proxy = event_loop.create_proxy();
        let automation_changes = AutomationChangeHub::default();
        let (sender, _) =
            MessageBusBuilder::new().build(event_proxy.clone(), automation_changes.clone());
        let mut handler: Handler<ActivationRollbackFailureApp> = Handler {
            app: ActivationRollbackFailureApp::default(),
            on_user_event: Box::new(|_, _, _| Ok(())),
            async_executor: AsyncExecutor::new(runtime.handle().clone(), sender),
            automation_changes,
            event_proxy,
            ui_actions: UiActionDispatchQueue::default(),
            resize_tracker: ResizeTracker::new(),
            terminal_error: None,
            close_requested: None,
            devtools: None,
            devtools_logical_size: None,
            devtools_commands: Rc::new(RefCell::new(Vec::new())),
            devtools_shortcut: None,
            devtools_host_factory: PhantomData,
        };

        let error = handler.open_devtools(event_loop.handle()).unwrap_err();
        let message = error.to_string();

        assert!(handler.devtools.is_none());
        assert!(message.contains("activation visit failed"), "{message}");
        assert!(message.contains("rollback visit failed"), "{message}");
    }

    #[test]
    fn runtime_commands_drop_targets_and_reopen_with_a_fresh_session() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let event_proxy = event_loop.create_proxy();
        let automation_changes = AutomationChangeHub::default();
        let (sender, _) =
            MessageBusBuilder::new().build(event_proxy.clone(), automation_changes.clone());
        let mut handler: Handler<MacroApp, TestDevtoolsHostFactory> = Handler {
            app: MacroApp {
                window: Window::new(Default::default()),
            },
            on_user_event: Box::new(|_, _, _| Ok(())),
            async_executor: AsyncExecutor::new(runtime.handle().clone(), sender),
            automation_changes,
            event_proxy,
            ui_actions: UiActionDispatchQueue::default(),
            resize_tracker: ResizeTracker::new(),
            terminal_error: None,
            close_requested: None,
            devtools: None,
            devtools_logical_size: None,
            devtools_commands: Rc::new(RefCell::new(Vec::new())),
            devtools_shortcut: None,
            devtools_host_factory: PhantomData,
        };

        handler
            .apply_devtools_command(crate::devtools::DevtoolsCommand::Open, event_loop.handle())
            .unwrap();
        let first_session = handler.devtools.as_ref().unwrap().session();
        assert!(first_session.is_inspecting());
        assert!(handler.app.window.has_devtools_session());

        handler.app.window = Window::new(Default::default());
        handler.attach_devtools_targets().unwrap();
        assert!(handler.app.window.has_devtools_session());

        handler
            .apply_devtools_command(crate::devtools::DevtoolsCommand::Close, event_loop.handle())
            .unwrap();
        assert!(handler.devtools.is_none());
        assert!(!handler.app.window.has_devtools_session());
        assert!(!first_session.is_inspecting());

        handler
            .apply_devtools_command(
                crate::devtools::DevtoolsCommand::Toggle,
                event_loop.handle(),
            )
            .unwrap();
        assert!(handler.devtools.as_ref().unwrap().session().is_inspecting());
        assert!(handler.app.window.has_devtools_session());
        assert!(!first_session.is_inspecting());

        handler
            .apply_devtools_command(
                crate::devtools::DevtoolsCommand::Toggle,
                event_loop.handle(),
            )
            .unwrap();
        assert!(handler.devtools.is_none());
        assert!(!handler.app.window.has_devtools_session());
    }

    #[derive(Default)]
    struct CompletionApp {
        closed: bool,
        close_fails: bool,
    }

    impl App for CompletionApp {
        type Args<'a> = ();

        fn init(
            &mut self,
            _: &EventLoopHandle,
            _: &AsyncExecutor,
            _: Self::Args<'_>,
        ) -> anyhow::Result<()> {
            Ok(())
        }

        fn visit<V: AppVisitor>(&mut self, _: &mut V) -> anyhow::Result<()> {
            Ok(())
        }

        fn close_window_by_id(&mut self, _: PlatformWindowId) -> anyhow::Result<()> {
            self.closed = true;
            if self.close_fails {
                anyhow::bail!("close failed");
            }
            Ok(())
        }
    }

    #[test]
    fn modal_wake_runs_one_event_through_the_full_application_callback() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
        let event_proxy = event_loop.create_proxy();
        let automation_changes = AutomationChangeHub::default();
        let (sender, _receiver) =
            MessageBusBuilder::new().build(event_proxy.clone(), automation_changes.clone());
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let observed_calls = calls.clone();
        let on_user_event: EventCallback<CompletionApp> = Box::new(move |_, _, _| {
            observed_calls.set(observed_calls.get() + 1);
            Ok(())
        });
        let mut handler: Handler<CompletionApp> = Handler {
            app: CompletionApp::default(),
            on_user_event,
            async_executor: AsyncExecutor::new(runtime.handle().clone(), sender),
            automation_changes,
            event_proxy: event_proxy.clone(),
            ui_actions: UiActionDispatchQueue::default(),
            resize_tracker: ResizeTracker::new(),
            terminal_error: None,
            close_requested: None,
            devtools: None,
            devtools_logical_size: None,
            devtools_commands: Rc::new(RefCell::new(Vec::new())),
            devtools_shortcut: None,
            devtools_host_factory: PhantomData,
        };
        assert!(handler.devtools.is_none());
        event_proxy.send_event(AppEvent::UserMessage).unwrap();
        event_proxy.send_event(AppEvent::UserMessage).unwrap();

        handler.platform_event(
            &event_loop,
            PlatformEventEnvelope {
                window_id: PlatformWindowId::next().unwrap(),
                event: PlatformEvent::ModalLoopWake(ModalWakeReason::Application),
            },
        );

        assert_eq!(calls.get(), 1);
        assert!(matches!(
            event_loop.try_user_event(),
            Some(AppEvent::UserMessage)
        ));
    }

    struct InitArgsApp(std::rc::Rc<std::cell::RefCell<Vec<u32>>>);

    impl App for InitArgsApp {
        type Args<'a> = &'a u32;

        fn init(
            &mut self,
            _: &EventLoopHandle,
            _: &AsyncExecutor,
            args: Self::Args<'_>,
        ) -> anyhow::Result<()> {
            self.0.borrow_mut().push(*args);
            Ok(())
        }

        fn visit<V: AppVisitor>(&mut self, _: &mut V) -> anyhow::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn runner_forwards_borrowed_arguments_to_app_initialization_once() {
        let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let init_value = 42;

        AppRunner::new(InitArgsApp(observed.clone()))
            .run(&init_value)
            .unwrap();

        assert_eq!(*observed.borrow(), [42]);
    }

    fn passed_report() -> AutomationScenarioReport {
        AutomationScenarioReport {
            name: String::from("smoke"),
            steps: Vec::new(),
            actions: Vec::new(),
        }
    }

    #[test]
    fn successful_automation_test_closes_its_window_without_terminal_error() {
        let mut app = CompletionApp::default();

        let error = finish_automation_scenario(
            &mut app,
            PlatformWindowId::next().unwrap(),
            Ok(passed_report()),
        );

        assert!(app.closed);
        assert!(error.is_none());
    }

    #[test]
    fn native_close_callback_can_veto_without_closing_the_window() {
        let mut app = CompletionApp::default();
        let mut callback: Option<CloseRequestedCallback<CompletionApp>> =
            Some(Box::new(|_, _| Ok(false)));

        assert!(
            !dispatch_close_requested(&mut app, &mut callback, PlatformWindowId::next().unwrap())
                .unwrap()
        );
        assert!(!app.closed);
    }

    #[test]
    fn accepted_native_close_uses_the_normal_app_window_close_path() {
        let mut app = CompletionApp::default();
        let mut callback: Option<CloseRequestedCallback<CompletionApp>> =
            Some(Box::new(|_, _| Ok(true)));

        assert!(
            dispatch_close_requested(&mut app, &mut callback, PlatformWindowId::next().unwrap())
                .unwrap()
        );
        assert!(app.closed);
    }

    #[test]
    fn native_close_without_a_callback_preserves_the_default_close_behavior() {
        let mut app = CompletionApp::default();
        let mut callback = None;

        assert!(
            dispatch_close_requested(&mut app, &mut callback, PlatformWindowId::next().unwrap())
                .unwrap()
        );
        assert!(app.closed);
    }

    #[test]
    fn failed_native_close_callback_preserves_the_window() {
        let mut app = CompletionApp::default();
        let mut callback: Option<CloseRequestedCallback<CompletionApp>> =
            Some(Box::new(|_, _| anyhow::bail!("prompt failed")));

        assert!(
            dispatch_close_requested(&mut app, &mut callback, PlatformWindowId::next().unwrap())
                .is_err()
        );
        assert!(!app.closed);
    }

    #[test]
    fn failed_automation_test_closes_its_window_and_preserves_the_typed_error() {
        let mut app = CompletionApp::default();
        let scenario_error = AutomationScenarioError::Invalid {
            scenario: String::from("broken"),
            reason: String::from("test failure"),
        };

        let error = finish_automation_scenario(
            &mut app,
            PlatformWindowId::next().unwrap(),
            Err(scenario_error),
        )
        .unwrap();

        assert!(app.closed);
        assert!(matches!(
            error.downcast_ref::<AutomationScenarioError>(),
            Some(AutomationScenarioError::Invalid { scenario, .. }) if scenario == "broken"
        ));
    }

    #[test]
    fn window_close_failure_turns_a_passing_scenario_into_a_terminal_error() {
        let mut app = CompletionApp {
            close_fails: true,
            ..Default::default()
        };

        let error = finish_automation_scenario(
            &mut app,
            PlatformWindowId::next().unwrap(),
            Ok(passed_report()),
        )
        .unwrap();

        assert!(app.closed);
        assert!(
            error
                .to_string()
                .contains("could not close automation test window")
        );
    }
}

#[cfg(test)]
mod error_source_tests;
