use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use rustc_hash::FxHashMap;
use tokio::sync::watch;

use crate::window::platform_window::PlatformWindowId;

use super::UiAutomationError;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct ChangeState {
    revision: u64,
    closed: bool,
    source: Option<u64>,
}

/// Per-window change broadcast shared by UI-thread dispatch and asynchronous automation waits.
#[derive(Clone)]
pub(crate) struct AutomationChangeSignal {
    sender: watch::Sender<ChangeState>,
}

impl AutomationChangeSignal {
    fn new() -> Self {
        let (sender, _) = watch::channel(ChangeState::default());
        Self { sender }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.sender.borrow().revision
    }

    pub(crate) async fn wait_after(
        &self,
        revision: u64,
        ignored_source: u64,
    ) -> Result<(), UiAutomationError> {
        let mut receiver = self.sender.subscribe();
        let mut observed = revision;
        loop {
            let state = *receiver.borrow_and_update();
            if state.closed {
                return Err(UiAutomationError::WindowClosed);
            }
            if state.revision != observed {
                observed = state.revision;
                if state.source != Some(ignored_source) {
                    return Ok(());
                }
            }
            // `watch` retains the latest revision, so a notification between the check and await
            // cannot be lost and no cancellation registration is needed.
            receiver
                .changed()
                .await
                .map_err(|_| UiAutomationError::EventLoopClosed)?;
        }
    }

    fn notify(&self, source: Option<u64>) {
        self.sender.send_modify(|state| {
            state.revision = state.revision.wrapping_add(1);
            state.source = source;
        });
    }

    fn has_consumers(&self) -> bool {
        // The hub owns one sender; every UiAutomation handle owns another.
        self.sender.sender_count() > 1
    }

    fn close(&self) {
        self.sender.send_modify(|state| {
            state.revision = state.revision.wrapping_add(1);
            state.closed = true;
            state.source = None;
        });
    }
}

/// Routes change notifications without making automation poll every window on a timer.
#[derive(Default)]
struct AutomationChangeHubInner {
    active: AtomicBool,
    signals: Mutex<FxHashMap<PlatformWindowId, AutomationChangeSignal>>,
}

#[derive(Clone, Default)]
pub(crate) struct AutomationChangeHub {
    inner: Arc<AutomationChangeHubInner>,
}

impl AutomationChangeHub {
    pub(crate) fn signal(&self, target: PlatformWindowId) -> AutomationChangeSignal {
        let signal = self
            .inner
            .signals
            .lock()
            .expect("automation change hub lock poisoned")
            .entry(target)
            .or_insert_with(AutomationChangeSignal::new)
            .clone();
        self.inner.active.store(true, Ordering::Release);
        signal
    }

    pub(crate) fn notify(&self, target: PlatformWindowId) {
        self.notify_with_source(target, None);
    }

    pub(crate) fn notify_from(&self, target: PlatformWindowId, source: u64) {
        self.notify_with_source(target, Some(source));
    }

    fn notify_with_source(&self, target: PlatformWindowId, source: Option<u64>) {
        // Normal applications never create a UiAutomation handle. Keep their input/render path
        // free of both allocation and locking.
        if !self.inner.active.load(Ordering::Acquire) {
            return;
        }
        let signal = {
            let mut signals = self
                .inner
                .signals
                .lock()
                .expect("automation change hub lock poisoned");
            if signals
                .get(&target)
                .is_some_and(|signal| !signal.has_consumers())
            {
                signals.remove(&target);
            }
            if signals.is_empty() {
                self.inner.active.store(false, Ordering::Release);
            }
            signals.get(&target).cloned()
        };
        if let Some(signal) = signal {
            signal.notify(source);
        }
    }

    pub(crate) fn notify_all(&self) {
        if !self.inner.active.load(Ordering::Acquire) {
            return;
        }
        let signals: Vec<_> = {
            let mut registered = self
                .inner
                .signals
                .lock()
                .expect("automation change hub lock poisoned");
            registered.retain(|_, signal| signal.has_consumers());
            if registered.is_empty() {
                self.inner.active.store(false, Ordering::Release);
            }
            registered.values().cloned().collect()
        };
        signals.iter().for_each(|signal| signal.notify(None));
    }

    pub(crate) fn close(&self, target: PlatformWindowId) {
        if !self.inner.active.load(Ordering::Acquire) {
            return;
        }
        let signal = {
            let mut signals = self
                .inner
                .signals
                .lock()
                .expect("automation change hub lock poisoned");
            let signal = signals.remove(&target);
            if signals.is_empty() {
                self.inner.active.store(false, Ordering::Release);
            }
            signal
        };
        if let Some(signal) = signal {
            signal.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn changes_wake_only_the_target_window_and_close_is_typed() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let hub = AutomationChangeHub::default();
            let first_id = PlatformWindowId::next().unwrap();
            let second_id = PlatformWindowId::next().unwrap();
            let first = hub.signal(first_id);
            let second = hub.signal(second_id);
            let first_revision = first.revision();
            let second_revision = second.revision();

            hub.notify(first_id);
            first.wait_after(first_revision, 1).await.unwrap();
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(1),
                    second.wait_after(second_revision, 1)
                )
                .await
                .is_err()
            );

            hub.close(second_id);
            assert_eq!(
                second.wait_after(second_revision, 1).await,
                Err(UiAutomationError::WindowClosed)
            );
        });
    }

    #[test]
    fn a_change_between_observation_and_subscription_is_retained() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let hub = AutomationChangeHub::default();
            let target = PlatformWindowId::next().unwrap();
            let signal = hub.signal(target);
            let revision = signal.revision();

            hub.notify(target);

            tokio::time::timeout(Duration::from_millis(1), signal.wait_after(revision, 1))
                .await
                .expect("retained change should not wait")
                .unwrap();
        });
    }

    #[test]
    fn dropping_the_last_automation_signal_restores_the_inactive_fast_path() {
        let hub = AutomationChangeHub::default();
        let target = PlatformWindowId::next().unwrap();
        drop(hub.signal(target));

        hub.notify(target);

        assert!(!hub.inner.active.load(Ordering::Acquire));
        assert!(
            hub.inner
                .signals
                .lock()
                .expect("automation change hub lock poisoned")
                .is_empty()
        );
    }

    #[test]
    fn a_wait_ignores_its_own_render_but_observes_another_source() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let hub = AutomationChangeHub::default();
            let target = PlatformWindowId::next().unwrap();
            let signal = hub.signal(target);
            let revision = signal.revision();

            hub.notify_from(target, 7);
            assert!(
                tokio::time::timeout(Duration::from_millis(1), signal.wait_after(revision, 7))
                    .await
                    .is_err()
            );

            hub.notify_from(target, 8);
            signal.wait_after(revision, 7).await.unwrap();
        });
    }
}
