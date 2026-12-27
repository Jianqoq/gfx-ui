use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crossbeam::channel::{self, Receiver, Sender};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::{CancelWaitableTimer, GetCurrentThreadId, SetWaitableTimer},
    UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_NOREMOVE,
        PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT, TranslateMessage, WM_APP,
        WM_QUIT,
    },
};

use super::{
    modal_event_dispatch::with_dispatcher, modal_wake::ModalWakeTarget,
    platform_event::PlatformEventEnvelope,
};

pub(crate) const WM_GFX_UI_WAKE: u32 = WM_APP + 0x31;
const TIMER_SPIN_HEADROOM: Duration = Duration::from_micros(500);

/// Window-creation context exposed to applications during [`App::init`](super::multi_window::App::init).
#[derive(Clone)]
pub struct EventLoopHandle {
    pub(crate) render_config: crate::rendering::config::RenderConfig,
    pub(crate) window_events: Sender<PlatformEventEnvelope>,
    thread_id: u32,
    closed: Arc<AtomicBool>,
    pub(crate) modal_wake_target: Arc<ModalWakeTarget>,
}

impl EventLoopHandle {
    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub(crate) const fn owner_thread_id(&self) -> u32 {
        self.thread_id
    }
    pub(crate) fn schedule_modal_wake(&self, deadline: Option<Instant>) -> anyhow::Result<bool> {
        self.modal_wake_target.schedule(deadline)
    }

    pub(crate) fn native_modal_active(&self) -> bool {
        self.modal_wake_target.is_active()
    }

    /// Queue a platform event from a thread that is not already dispatching a Win32 message.
    ///
    /// The channel itself is not a waitable Win32 object, so posting the private thread message is
    /// required to wake an otherwise idle event loop. Window procedures may keep using the raw
    /// sender because their native message has already woken the loop.
    pub(crate) fn send_window_event(&self, event: PlatformEventEnvelope) -> anyhow::Result<()> {
        send_and_wake(
            &self.window_events,
            self.thread_id,
            &self.closed,
            &self.modal_wake_target,
            false,
            event,
        )
    }
}

pub(crate) struct NativeEventLoop<T> {
    user_events: Receiver<T>,
    window_events: Receiver<PlatformEventEnvelope>,
    handle: EventLoopHandle,
    proxy: Arc<EventLoopProxy<T>>,
    timer: super::platform_timer::NativeHandle,
    drain_platform_before_user: bool,
}

pub(crate) enum ReadyEvent<T> {
    User(T),
    Window(PlatformEventEnvelope),
}

impl<T: Send + 'static> NativeEventLoop<T> {
    pub(crate) fn new() -> anyhow::Result<Self> {
        // A thread message can be posted only after the target thread owns a message queue.
        let mut message = MSG::default();
        unsafe {
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        }
        let thread_id = unsafe { GetCurrentThreadId() };
        let (user_sender, user_events) = channel::unbounded();
        let (window_sender, window_events) = channel::unbounded();
        let closed = Arc::new(AtomicBool::new(false));
        let timer = super::platform_timer::high_resolution_timer()?;
        let modal_wake_target = Arc::new(ModalWakeTarget::new(thread_id)?);
        Ok(Self {
            user_events,
            window_events,
            handle: EventLoopHandle {
                render_config: Default::default(),
                window_events: window_sender,
                thread_id,
                closed: closed.clone(),
                modal_wake_target: modal_wake_target.clone(),
            },
            proxy: Arc::new(EventLoopProxy {
                sender: user_sender,
                thread_id,
                closed,
                modal_wake_target,
            }),
            timer,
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
        self.handle.modal_wake_target.shutdown()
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

    /// Return ready work without allowing a user-event backlog to starve native consequences.
    ///
    /// One user event may synchronously generate several WM_SIZE/input/redraw events. Drain that
    /// platform batch before accepting the next user event so rendering can observe each completed
    /// native transaction instead of repeatedly mutating the HWND against stale UI state.
    pub(crate) fn try_ready_event(&mut self) -> Option<ReadyEvent<T>> {
        if self.drain_platform_before_user {
            if let Some(event) = self.try_window_event() {
                return Some(ReadyEvent::Window(event));
            }
            self.drain_platform_before_user = false;
        }
        if let Some(event) = self.try_user_event() {
            self.drain_platform_before_user = true;
            return Some(ReadyEvent::User(event));
        }
        self.try_window_event().map(ReadyEvent::Window)
    }

    /// Wait until a native message arrives or the next UI deadline expires, then dispatch one
    /// Win32 message. Yielding after each message prevents a dense pointer/resize stream from
    /// starving the platform events and rendering work produced by the window procedure.
    pub(crate) fn wait_and_dispatch<F>(
        &self,
        deadline: Option<Instant>,
        mut on_inline_window_event: F,
    ) -> anyhow::Result<bool>
    where
        F: FnMut(PlatformEventEnvelope),
    {
        self.handle.modal_wake_target.check_failure()?;
        let timer_fired = if let Some(deadline) = deadline {
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .saturating_sub(TIMER_SPIN_HEADROOM);
            let due_time = super::platform_timer::relative_100ns(remaining)?;
            let timer = self.timer.raw();
            unsafe { SetWaitableTimer(timer, &due_time, 0, None, None, false) }?;
            let result = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(std::slice::from_ref(&timer)),
                    u32::MAX,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            // Capture GetLastError before cancellation can overwrite it. Cancellation still
            // runs after a failed wait, and both original error chains remain available.
            let waited = super::platform_timer::wait_index(result, 2);
            let cancelled = unsafe { CancelWaitableTimer(timer) }.map_err(anyhow::Error::from);
            let index = match waited {
                Ok(index) => {
                    cancelled?;
                    index
                }
                Err(error) => {
                    return Err(crate::errors::TeardownErrors::with_cleanup(
                        error, cancelled,
                    ));
                }
            };
            index == 0
        } else {
            let result = unsafe {
                MsgWaitForMultipleObjectsEx(None, u32::MAX, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };
            super::platform_timer::wait_index(result, 1)?;
            false
        };
        self.handle.modal_wake_target.check_failure()?;
        if timer_fired && let Some(deadline) = deadline {
            while Instant::now() < deadline {
                std::hint::spin_loop();
            }
        }

        let mut message = MSG::default();
        loop {
            let available = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool();
            if !available {
                return Ok(true);
            }
            if message.message == WM_QUIT {
                return Ok(false);
            }
            if message.message == WM_GFX_UI_WAKE {
                continue;
            }
            with_dispatcher(&mut on_inline_window_event, || unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            });
            return Ok(true);
        }
    }
}

impl<T> Drop for NativeEventLoop<T> {
    fn drop(&mut self) {
        self.proxy.closed.store(true, Ordering::Release);
        if let Err(error) = self.handle.modal_wake_target.shutdown() {
            self.handle.modal_wake_target.report_failure(error);
        }
    }
}

pub(super) fn post_thread_wake(thread_id: u32) -> windows::core::Result<()> {
    unsafe { PostThreadMessageW(thread_id, WM_GFX_UI_WAKE, WPARAM(0), LPARAM(0)) }
}

pub struct EventLoopProxy<T> {
    sender: Sender<T>,
    thread_id: u32,
    closed: Arc<AtomicBool>,
    modal_wake_target: Arc<ModalWakeTarget>,
}

impl<T: Send + 'static> EventLoopProxy<T> {
    pub fn send_event(&self, event: T) -> anyhow::Result<()> {
        send_and_wake(
            &self.sender,
            self.thread_id,
            &self.closed,
            &self.modal_wake_target,
            true,
            event,
        )
    }
}

fn send_and_wake<T>(
    sender: &Sender<T>,
    thread_id: u32,
    closed: &AtomicBool,
    target: &ModalWakeTarget,
    wake_modal: bool,
    event: T,
) -> anyhow::Result<()> {
    if closed.load(Ordering::Acquire) {
        return Err(super::native_error::EventLoopClosed.into());
    }
    target.check_failure()?;
    sender
        .send(event)
        .map_err(|_| super::native_error::EventLoopClosed)?;
    // Once accepted by the channel the event must not be retried, even if the native wake fails.
    // Report that stage explicitly and latch the same source for the UI thread.
    if let Err(error) = post_thread_wake(thread_id) {
        closed.store(true, Ordering::Release);
        return Err(anyhow::Error::new(target.report_failure(
            anyhow::Error::from(error).context("event queued but native thread wake failed"),
        )));
    }
    if wake_modal && let Err(error) = target.wake() {
        return Err(anyhow::Error::new(target.report_failure(
            error.context("event queued but native modal wake failed"),
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{NativeEventLoop, ReadyEvent, WM_GFX_UI_WAKE};
    use crate::window::{
        platform_event::{PlatformEvent, PlatformEventEnvelope},
        platform_window::PlatformWindowId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW};

    #[test]
    fn failed_native_wake_reports_error_after_queueing_without_claiming_delivery() {
        let event_loop = NativeEventLoop::<()>::new().unwrap();
        let (sender, receiver) = crossbeam::channel::unbounded();
        let closed = std::sync::atomic::AtomicBool::new(false);
        let error = super::send_and_wake(
            &sender,
            0,
            &closed,
            &event_loop.handle.modal_wake_target,
            false,
            7_u8,
        )
        .unwrap_err();
        assert!(
            error
                .chain()
                .any(|cause| cause.downcast_ref::<windows::core::Error>().is_some())
        );
        assert_eq!(receiver.try_recv().unwrap(), 7);
        assert!(event_loop.handle.modal_wake_target.check_failure().is_err());
    }

    #[test]
    fn cross_thread_window_events_wake_the_native_loop() {
        let event_loop = NativeEventLoop::<()>::new().unwrap();
        let mut message = MSG::default();
        while unsafe {
            PeekMessageW(
                &mut message,
                None,
                WM_GFX_UI_WAKE,
                WM_GFX_UI_WAKE,
                PM_REMOVE,
            )
        }
        .as_bool()
        {}

        event_loop
            .handle()
            .send_window_event(PlatformEventEnvelope {
                window_id: PlatformWindowId::next().unwrap(),
                event: PlatformEvent::Moved,
            })
            .unwrap();

        assert!(
            unsafe {
                PeekMessageW(
                    &mut message,
                    None,
                    WM_GFX_UI_WAKE,
                    WM_GFX_UI_WAKE,
                    PM_REMOVE,
                )
            }
            .as_bool()
        );
        assert!(event_loop.try_window_event().is_some());
    }

    #[test]
    fn platform_events_run_before_the_next_backlogged_user_event() {
        let mut event_loop = NativeEventLoop::<u8>::new().unwrap();
        let proxy = event_loop.create_proxy();
        proxy.send_event(1).unwrap();
        proxy.send_event(2).unwrap();
        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::User(1))
        ));

        let window_id = PlatformWindowId::next().unwrap();
        for event in [PlatformEvent::Moved, PlatformEvent::ScaleFactorChanged] {
            event_loop
                .handle()
                .send_window_event(PlatformEventEnvelope { window_id, event })
                .unwrap();
        }

        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::Window(PlatformEventEnvelope {
                event: PlatformEvent::Moved,
                ..
            }))
        ));
        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::Window(PlatformEventEnvelope {
                event: PlatformEvent::ScaleFactorChanged,
                ..
            }))
        ));
        assert!(matches!(
            event_loop.try_ready_event(),
            Some(ReadyEvent::User(2))
        ));
    }
}
