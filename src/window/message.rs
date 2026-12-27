use std::{
    any::{Any, TypeId},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::window::app_event::AppEvent;
use crate::window::automation::{AutomationChangeHub, UiAutomation};
use crate::{
    errors::AppError,
    utils::async_executor::AsyncExecutor,
    window::{
        platform_event_loop::{EventLoopHandle, EventLoopProxy},
        platform_window::PlatformWindowId,
    },
};
use crossbeam::channel::{self, TryRecvError};
use fxhash::FxHashMap;

type AnyBox = Box<dyn Any + Send + Sync>;

/// The insertion derives the key from the stored channel type, so a mismatched entry cannot be
/// built. Keep the type-erasure invariant here instead of recovering from impossible downcasts.
#[derive(Default)]
struct Channels(FxHashMap<TypeId, AnyBox>);
impl Channels {
    fn insert<C: Any + Send + Sync>(&mut self, channel: C) {
        self.0.insert(TypeId::of::<C>(), Box::new(channel));
    }
    fn contains<C: Any>(&self) -> bool {
        self.0.contains_key(&TypeId::of::<C>())
    }
    fn get<C: Any>(&self) -> Option<&C> {
        self.0.get(&TypeId::of::<C>()).map(|channel| {
            channel
                .downcast_ref()
                .expect("channel key is derived from its concrete stored type")
        })
    }
}

#[derive(Default)]
pub struct MessageBusBuilder {
    senders: Channels,
    receivers: Channels,
}

impl MessageBusBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T: Any + Send + Sync + 'static>(&mut self) -> &mut Self {
        if self.senders.contains::<channel::Sender<T>>() {
            return self;
        }
        let (tx, rx) = channel::unbounded::<T>();
        self.senders.insert(tx);
        self.receivers.insert(rx);
        self
    }

    pub(crate) fn build(
        self,
        proxy: Arc<EventLoopProxy<AppEvent>>,
        automation_changes: AutomationChangeHub,
    ) -> (Sender, Receiver) {
        let wake_pending = Arc::new(AtomicBool::new(false));
        (
            Sender {
                inner: Arc::new(self.senders),
                proxy,
                automation_changes,
                wake_pending: wake_pending.clone(),
            },
            Receiver {
                inner: self.receivers,
                wake_pending,
            },
        )
    }
}

#[derive(Clone)]
pub struct Sender {
    inner: Arc<Channels>,
    proxy: Arc<EventLoopProxy<AppEvent>>,
    automation_changes: AutomationChangeHub,
    wake_pending: Arc<AtomicBool>,
}

impl Sender {
    /// Send through a registered unbounded channel. Missing registration is an error; it must
    /// never be reported as a successful delivery or schedule a spurious application wake.
    pub fn send<T: Send + Sync + 'static>(&self, message: T) -> anyhow::Result<()> {
        let sender = self
            .inner
            .get::<channel::Sender<T>>()
            .ok_or(AppError::MessageTypeNotRegistered(TypeId::of::<T>()))?;
        sender
            .send(message)
            .map_err(|error| AppError::MessageSend(error.to_string()))?;
        // Coalesced wake: only wake once while pending=true.
        if !self.wake_pending.swap(true, Ordering::AcqRel) {
            self.proxy.send_event(AppEvent::UserMessage)?;
        }
        Ok(())
    }

    pub fn request_redraw(&self, window_id: PlatformWindowId) -> bool {
        self.proxy
            .send_event(AppEvent::RedrawRequested(window_id))
            .is_ok()
    }

    pub fn has_type<T: Any + Send + Sync + 'static>(&self) -> bool {
        self.inner.contains::<channel::Sender<T>>()
    }

    pub(crate) fn ui_automation(&self, window_id: PlatformWindowId) -> UiAutomation {
        UiAutomation::new(
            window_id,
            self.proxy.clone(),
            self.automation_changes.signal(window_id),
        )
    }
}

#[derive(Default)]
pub struct Receiver {
    inner: Channels,
    wake_pending: Arc<AtomicBool>,
}

impl Receiver {
    fn channel<T: Send + Sync + 'static>(&self) -> anyhow::Result<&channel::Receiver<T>> {
        self.inner
            .get::<channel::Receiver<T>>()
            .ok_or_else(|| AppError::MessageTypeNotRegistered(TypeId::of::<T>()).into())
    }

    pub fn try_recv<T: Send + Sync + 'static>(&self) -> anyhow::Result<T> {
        self.channel::<T>()?
            .try_recv()
            .map_err(|error| AppError::MessageReceive(error.to_string()).into())
    }

    pub fn drain<T, F>(&self, handler: F) -> anyhow::Result<usize>
    where
        T: Send + Sync + 'static,
        F: FnMut(T) -> anyhow::Result<()>,
    {
        drain_channel(self.channel::<T>()?, handler)
    }

    pub fn has_type<T: Send + Sync + 'static>(&self) -> bool {
        self.inner.contains::<channel::Receiver<T>>()
    }

    pub(crate) fn begin_dispatch_cycle(&self) {
        // Re-open wake gate at dispatch start. New producers will re-arm wake.
        self.wake_pending.store(false, Ordering::Release);
    }
}

fn drain_channel<T>(
    receiver: &channel::Receiver<T>,
    mut handler: impl FnMut(T) -> anyhow::Result<()>,
) -> anyhow::Result<usize> {
    let mut count = 0usize;
    // Process one finite snapshot. Producers that run faster than the UI cannot extend this
    // dispatch indefinitely; begin_dispatch_cycle has already reopened the wake gate, so anything
    // arriving after the snapshot schedules the next application-message turn.
    for _ in 0..receiver.len() {
        match receiver.try_recv() {
            Ok(message) => {
                handler(message)?;
                count += 1;
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unregistered_messages_are_errors_and_do_not_arm_the_wake_gate() {
        crate::testing::with_message_bus::<u32, _>(|sender, receiver| {
            let error = sender.send("unregistered").unwrap_err();
            assert!(
                matches!(error.downcast_ref::<AppError>(), Some(AppError::MessageTypeNotRegistered(id)) if *id == TypeId::of::<&str>())
            );
            assert!(!sender.wake_pending.load(Ordering::Acquire));
            sender.send(7_u32).unwrap();
            assert_eq!(receiver.try_recv::<u32>().unwrap(), 7);
        });
    }

    #[test]
    fn registration_is_typed_and_duplicate_registration_preserves_queued_messages() {
        let event_loop =
            crate::window::platform_event_loop::NativeEventLoop::<AppEvent>::new().unwrap();
        let mut builder = MessageBusBuilder::new();
        builder
            .register::<u32>()
            .register::<String>()
            .register::<u32>();
        let (sender, receiver) =
            builder.build(event_loop.create_proxy(), AutomationChangeHub::default());
        assert!(sender.has_type::<u32>() && receiver.has_type::<u32>());
        assert!(!sender.has_type::<i32>() && !receiver.has_type::<i32>());
        sender.send(1_u32).unwrap();
        sender.send("separate".to_owned()).unwrap();
        sender.send(2_u32).unwrap();
        assert_eq!(receiver.try_recv::<String>().unwrap(), "separate");
        assert_eq!(receiver.try_recv::<u32>().unwrap(), 1);
        assert_eq!(receiver.try_recv::<u32>().unwrap(), 2);
        receiver.begin_dispatch_cycle();
        drop(receiver);
        let error = sender.send(3_u32).unwrap_err();
        assert!(matches!(
            error.downcast_ref::<AppError>(),
            Some(AppError::MessageSend(_))
        ));
        assert!(!sender.wake_pending.load(Ordering::Acquire));
    }

    #[test]
    fn one_dispatch_drains_only_its_initial_message_snapshot() {
        let (sender, receiver) = channel::unbounded();
        sender.send(1).unwrap();
        let mut values = Vec::new();

        let drained = drain_channel(&receiver, |value| {
            values.push(value);
            if value == 1 {
                sender.send(2).unwrap();
            }
            Ok(())
        })
        .unwrap();

        assert_eq!(drained, 1);
        assert_eq!(values, [1]);
        assert_eq!(receiver.try_recv(), Ok(2));
    }
}

type DispatchFn<A> = Box<
    dyn for<'a> FnMut(
        &'a Receiver,
        &'a mut A,
        &'a EventLoopHandle,
        &'a AsyncExecutor,
    ) -> anyhow::Result<usize>,
>;

pub struct MessageHandlers<A> {
    handlers: Vec<DispatchFn<A>>,
}

impl<A> Default for MessageHandlers<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A> MessageHandlers<A> {
    pub fn new() -> Self {
        Self {
            handlers: Vec::new(),
        }
    }

    pub(crate) fn on<T, F>(&mut self, mut callback: F) -> &mut Self
    where
        T: Send + Sync + 'static,
        F: for<'a> FnMut(T, &'a mut A, MessageContext<'a>) -> anyhow::Result<()> + 'static,
    {
        self.handlers.push(Box::new(
            move |receiver, app, event_loop, async_executor| {
                receiver.drain::<T, _>(|msg| {
                    callback(
                        msg,
                        app,
                        MessageContext {
                            event_loop,
                            async_executor,
                        },
                    )
                })
            },
        ));
        self
    }

    pub(crate) fn dispatch_all<'a>(
        &'a mut self,
        receiver: &'a Receiver,
        app: &'a mut A,
        event_loop: &'a EventLoopHandle,
        async_executor: &'a AsyncExecutor,
    ) -> anyhow::Result<usize> {
        receiver.begin_dispatch_cycle();
        let mut total = 0usize;
        for handler in &mut self.handlers {
            total += handler(receiver, app, event_loop, async_executor)?;
        }
        Ok(total)
    }
}

#[derive(Clone)]
pub struct WakeSender {
    sender: Sender,
    proxy: Arc<EventLoopProxy<()>>,
}

impl WakeSender {
    pub fn new(sender: Sender, proxy: Arc<EventLoopProxy<()>>) -> Self {
        Self { sender, proxy }
    }

    pub fn send<T: Send + Sync + 'static>(&self, message: T) -> anyhow::Result<()> {
        self.sender.send(message)
    }

    pub fn notify(&self) -> anyhow::Result<()> {
        self.proxy.send_event(())
    }

    pub fn sender(&self) -> &Sender {
        &self.sender
    }
}

pub struct MessageContext<'a> {
    event_loop: &'a EventLoopHandle,
    async_executor: &'a AsyncExecutor,
}

impl<'a> MessageContext<'a> {
    pub fn async_executor(&self) -> &AsyncExecutor {
        self.async_executor
    }

    pub fn sender(&self) -> &Sender {
        self.async_executor.sender()
    }

    pub fn event_loop(&self) -> &EventLoopHandle {
        self.event_loop
    }

    pub fn send<T: Send + Sync + 'static>(&self, message: T) -> anyhow::Result<()> {
        self.async_executor.sender().send(message)
    }
}
