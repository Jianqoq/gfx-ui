//! AppKit event pumping with synchronous drawRect dispatch and cross-thread wakeups.
use super::native_error::EventLoopClosed;
#[path = "accessibility.rs"]
pub(crate) mod accessibility;
#[path = "ffi.rs"]
pub(super) mod ffi;
#[path = "input.rs"]
mod input;
#[path = "pump.rs"]
pub(super) mod pump;
use super::{
    platform_event::PlatformEventEnvelope, platform_window::PlatformWindow,
    platform_window_id::PlatformWindowId,
};
use crossbeam::channel::{self, Receiver, Sender};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, Thread},
    time::Instant,
};
pub(super) struct Shared {
    pub windows: RefCell<std::collections::HashMap<PlatformWindowId, Weak<PlatformWindow>>>,
    initialized: Cell<bool>,
}
#[derive(Clone)]
pub struct EventLoopHandle {
    pub(crate) render_config: crate::rendering::config::RenderConfig,
    pub(crate) window_events: Sender<PlatformEventEnvelope>,
    receiver: Receiver<PlatformEventEnvelope>,
    pub(super) shared: Rc<Shared>,
}
impl EventLoopHandle {
    pub(crate) const fn schedule_modal_wake(&self, _: Option<Instant>) -> anyhow::Result<bool> {
        Ok(false)
    }
    pub(crate) const fn native_modal_active(&self) -> bool {
        false
    }
    pub(super) fn initialize(&self) {
        if !self.shared.initialized.replace(true) {
            unsafe { ffi::gfx_app_init() };
        }
    }
    pub(super) fn sink(
        &self,
        id: PlatformWindowId,
        pending: Arc<std::sync::atomic::AtomicU64>,
    ) -> *mut std::ffi::c_void {
        Box::into_raw(Box::new(pump::Sink {
            id,
            pending,
            sender: self.window_events.clone(),
            receiver: self.receiver.clone(),
        }))
        .cast()
    }
}
pub(crate) struct NativeEventLoop<T> {
    user_events: Receiver<T>,
    window_events: Receiver<PlatformEventEnvelope>,
    handle: EventLoopHandle,
    proxy: Arc<EventLoopProxy<T>>,
    drain_platform_before_user: bool,
}
pub(crate) enum ReadyEvent<T> {
    User(T),
    Window(PlatformEventEnvelope),
}
impl<T: Send + 'static> NativeEventLoop<T> {
    pub(crate) fn new() -> anyhow::Result<Self> {
        let (sender, user_events) = channel::unbounded();
        let (window_sender, window_events) = channel::unbounded();
        Ok(Self {
            user_events,
            window_events: window_events.clone(),
            handle: EventLoopHandle {
                render_config: Default::default(),
                window_events: window_sender,
                receiver: window_events,
                shared: Rc::new(Shared {
                    windows: RefCell::new(Default::default()),
                    initialized: Cell::new(false),
                }),
            },
            proxy: Arc::new(EventLoopProxy {
                sender,
                thread: thread::current(),
                closed: AtomicBool::new(false),
            }),
            drain_platform_before_user: false,
        })
    }
    pub(crate) fn with_render_config(
        mut self,
        config: crate::rendering::config::RenderConfig,
    ) -> Self {
        self.handle.render_config = config;
        self
    }
    pub(crate) fn shutdown(&self) -> anyhow::Result<()> {
        self.proxy.closed.store(true, Ordering::Release);
        Ok(())
    }
    pub(crate) fn handle(&self) -> &EventLoopHandle {
        &self.handle
    }
    pub(crate) fn create_proxy(&self) -> Arc<EventLoopProxy<T>> {
        self.proxy.clone()
    }
    pub(crate) fn try_user_event(&self) -> Option<T> {
        self.user_events.try_recv().ok()
    }
    pub(crate) fn try_window_event(&self) -> Option<PlatformEventEnvelope> {
        self.window_events.try_recv().ok()
    }
    pub(crate) fn try_ready_event(&mut self) -> Option<ReadyEvent<T>> {
        if self.drain_platform_before_user {
            if let Some(e) = self.try_window_event() {
                return Some(ReadyEvent::Window(e));
            }
            self.drain_platform_before_user = false;
        }
        if let Some(e) = self.try_user_event() {
            self.drain_platform_before_user = true;
            return Some(ReadyEvent::User(e));
        }
        self.try_window_event().map(ReadyEvent::Window)
    }
    pub(crate) fn wait_and_dispatch(
        &self,
        deadline: Option<Instant>,
        dispatch: impl FnMut(PlatformEventEnvelope),
    ) -> anyhow::Result<bool> {
        self.handle
            .shared
            .windows
            .borrow_mut()
            .retain(|_, w| w.strong_count() > 0);
        let windows: Vec<_> = self
            .handle
            .shared
            .windows
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        for w in &windows {
            w.redraw_if_due();
        }
        let deadline = deadline
            .into_iter()
            .chain(windows.iter().filter_map(|w| w.redraw_deadline()))
            .min();
        if self.handle.shared.initialized.get() {
            Ok(pump::run(deadline, dispatch))
        } else {
            match deadline {
                Some(d) => thread::park_timeout(d.saturating_duration_since(Instant::now())),
                None => thread::park(),
            };
            Ok(true)
        }
    }
}
impl<T> Drop for NativeEventLoop<T> {
    fn drop(&mut self) {
        self.proxy.closed.store(true, Ordering::Release);
    }
}
pub struct EventLoopProxy<T> {
    sender: Sender<T>,
    thread: Thread,
    closed: AtomicBool,
}
impl<T: Send + 'static> EventLoopProxy<T> {
    pub fn send_event(&self, event: T) -> anyhow::Result<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(EventLoopClosed.into());
        }
        self.sender.send(event).map_err(|_| EventLoopClosed)?;
        unsafe { ffi::gfx_app_wake() };
        self.thread.unpark();
        Ok(())
    }
}
#[cfg(feature = "native-window-tests")]
pub(crate) fn verify_nested_window_creation<T: Send + 'static>(event_loop: &NativeEventLoop<T>) {
    use crate::window::platform_window::PlatformWindowOptions;
    let handle = event_loop.handle().clone();
    let options = |inner_size, minimum_inner_size| PlatformWindowOptions {
        title: "Explicit native size regression",
        inner_size,
        minimum_inner_size,
        position: None,
        resizable: true,
        transparent: false,
        custom_title_bar: false,
        always_on_top: false,
    };
    for invalid in [(0, 0), (0, 100), (100, 0)] {
        assert!(PlatformWindow::create(&handle, options(Some(invalid), (0, 0))).is_err());
    }
    let minimum = (4096, 3072);
    let constrained = PlatformWindow::create(&handle, options(None, minimum)).unwrap();
    let actual = constrained.raw_physical_size().unwrap();
    assert!(actual.0 >= minimum.0 && actual.1 >= minimum.1);
    #[cfg(feature = "metal")]
    {
        use objc2::{msg_send, runtime::AnyObject};
        use objc2_foundation::NSSize;
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::AppKit(raw) = constrained.window_handle().unwrap().as_raw() else {
            panic!("expected an AppKit content view");
        };
        unsafe {
            let view = &*raw.ns_view.as_ptr().cast::<AnyObject>();
            let owner: *mut AnyObject = msg_send![view, owner];
            let window: *mut AnyObject = msg_send![owner, window];
            let before: NSSize = msg_send![window, contentMinSize];
            // The Cocoa point cache is derived; a backing change must rebuild it from the
            // authored physical minimum rather than reuse point values from a previous DPR.
            let _: () = msg_send![window, setContentMinSize: NSSize::new(0.0, 0.0)];
            let _: () =
                msg_send![owner, windowDidChangeBackingProperties: std::ptr::null::<AnyObject>()];
            let restored: NSSize = msg_send![window, contentMinSize];
            assert_eq!(restored, before);
        }
    }
    drop(constrained);
    let mut child = None;
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    for window in handle
        .shared
        .windows
        .borrow()
        .values()
        .filter_map(|w| w.upgrade())
    {
        window.request_redraw();
    }
    while child.is_none() && Instant::now() < deadline {
        event_loop
            .wait_and_dispatch(Some(Instant::now()), |_| {
                if child.is_none() {
                    child = Some(
                        PlatformWindow::create(
                            &handle,
                            PlatformWindowOptions {
                                title: "Nested AppKit window",
                                inner_size: Some((160, 120)),
                                minimum_inner_size: (100, 80),
                                position: None,
                                resizable: true,
                                transparent: true,
                                custom_title_bar: true,
                                always_on_top: false,
                            },
                        )
                        .unwrap(),
                    );
                }
            })
            .unwrap();
    }
    let child = child.expect("native callbacks never reached nested window creation");
    assert_eq!(
        child.request_inner_size((1, 1)).unwrap(),
        crate::window::native_window::NativeResize::Applied((100, 80))
    );
    child.show().unwrap();
    #[cfg(feature = "metal")]
    {
        super::platform_window::verify_native_ime(&child);
        let mut found = false;
        while let Some(event) = event_loop.try_window_event() {
            if let super::platform_event::PlatformEvent::Ime(crate::input::Ime::Preedit(
                text,
                range,
            )) = event.event
                && text == "😀é"
            {
                assert_eq!(range, Some((4, 6)));
                found = true;
            }
        }
        assert!(found, "NSTextInputClient did not publish composition");
        child.cancel_ime_composition().unwrap();
        child.set_ime_allowed(false).unwrap();
    }
    let mut gpu = pollster::block_on(crate::rendering::gpu::Gpu::new(
        child.clone(),
        (100, 80),
        Default::default(),
    ))
    .unwrap();
    drop(crate::rendering::gpu::native_acceptance::acquire_ready(
        &mut gpu, event_loop,
    ));
    gpu.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_wakes_and_closed_loop_rejects_events() {
        let event_loop = NativeEventLoop::<u32>::new().unwrap();
        let proxy = event_loop.create_proxy();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                proxy.send_event(7).unwrap();
            });
            event_loop
                .wait_and_dispatch(
                    Some(Instant::now() + std::time::Duration::from_secs(1)),
                    |_| {},
                )
                .unwrap();
        });
        assert_eq!(event_loop.try_user_event(), Some(7));
        drop(event_loop);
        assert!(proxy.send_event(9).unwrap_err().is::<EventLoopClosed>());
    }
    #[test]
    fn queued_platform_events_follow_each_user_event() {
        let mut event_loop = NativeEventLoop::<u32>::new().unwrap();
        let proxy = event_loop.create_proxy();
        proxy.send_event(1).unwrap();
        proxy.send_event(2).unwrap();
        event_loop
            .handle
            .window_events
            .send(PlatformEventEnvelope {
                window_id: crate::window::platform_window_id::PlatformWindowId::next().unwrap(),
                event: crate::window::platform_event::PlatformEvent::CloseRequested,
            })
            .unwrap();
        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::User(1))
        ));
        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::Window(_))
        ));
        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::User(2))
        ));
    }
}
