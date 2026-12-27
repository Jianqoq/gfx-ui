//! Coalesced owner-scoped UI callbacks, immediate or deadline-driven, without timer animations.
use crate::{errors::TeardownErrors, ids::ElementId};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
type Callback = Rc<dyn Fn() -> anyhow::Result<()>>;
struct Request {
    state: Weak<State>,
    serial: u64,
}
#[derive(Default)]
struct Pending {
    requests: Vec<Request>,
    count: usize,
    ready_count: usize,
    sequence: u64,
    deferred: BTreeMap<(Instant, u64), Request>,
}
struct State {
    owner: ElementId,
    alive: Cell<bool>,
    pending: Cell<bool>,
    serial: Cell<u64>,
    deadline: Cell<Option<(Instant, u64)>>,
    callback: Weak<RefCell<Option<Callback>>>,
    queue: Weak<RefCell<Pending>>,
    redraw: Rc<Cell<bool>>,
}
/// A reusable UI-thread callback. Requests before delivery coalesce; a request made by its own
/// callback waits for the following frame. Removing the owner cancels and releases the callback.
#[derive(Clone)]
pub struct FrameCallbackTrigger(Rc<State>);
impl FrameCallbackTrigger {
    pub fn is_alive(&self) -> bool {
        self.0.alive.get()
            && self.0.queue.strong_count() != 0
            && self.0.callback.strong_count() != 0
    }
    /// Queue one delivery and wake the native window. Returns false after owner/window retirement.
    pub fn request(&self) -> bool {
        if self.0.pending.get() && self.0.deadline.get().is_none() {
            return self.is_alive();
        }
        self.enqueue(None)
    }
    /// Restart this reservation for a later real frame. Repeated calls replace its deadline;
    /// request() brings it forward. A zero delay means next frame, never synchronous invocation.
    /// An unrepresentable deadline returns false without cancelling the current reservation.
    pub fn request_after(&self, delay: Duration) -> bool {
        if delay.is_zero() {
            return self.request();
        }
        let Some(deadline) = Instant::now().checked_add(delay) else {
            return false;
        };
        self.enqueue(Some(deadline))
    }
    fn enqueue(&self, deadline: Option<Instant>) -> bool {
        if !self.is_alive() {
            return false;
        }
        let Some(queue) = self.0.queue.upgrade() else {
            return false;
        };
        self.cancel();
        let serial = self.0.serial.get().wrapping_add(1);
        self.0.serial.set(serial);
        let mut queue = queue.borrow_mut();
        if queue.count == 0 {
            queue.requests.clear();
        }
        let request = Request {
            state: Rc::downgrade(&self.0),
            serial,
        };
        if let Some(deadline) = deadline {
            queue.sequence = queue.sequence.wrapping_add(1);
            let key = (deadline, queue.sequence);
            self.0.deadline.set(Some(key));
            queue.deferred.insert(key, request);
        } else {
            queue.ready_count += 1;
            queue.requests.push(request);
        }
        queue.count += 1;
        self.0.pending.set(true);
        self.0.redraw.set(true);
        true
    }
    /// Cancel this reservation, including one already copied into the current frame snapshot.
    pub fn cancel(&self) -> bool {
        if !self.0.pending.replace(false) {
            return false;
        }
        self.0.serial.set(self.0.serial.get().wrapping_add(1));
        let deadline = self.0.deadline.take();
        if let Some(queue) = self.0.queue.upgrade() {
            let mut queue = queue.borrow_mut();
            queue.count -= 1;
            if let Some(key) = deadline {
                queue.deferred.remove(&key);
            } else {
                queue.ready_count -= 1;
            }
            if queue.count == 0 {
                queue.requests.clear();
            }
        }
        true
    }
    pub(crate) fn retire(&self) {
        self.0.alive.set(false);
        self.cancel();
        // Drop application resources outside the slot borrow: destructors may inspect a handle.
        if let Some(slot) = self.0.callback.upgrade() {
            let callback = slot.borrow_mut().take();
            drop(callback);
        }
    }
}
// Only the element-owned lease retains application callback resources. External triggers hold
// weak access to that slot, so retaining a handle cannot retain a dead window or form callback.
pub(crate) struct FrameCallbackOwner {
    trigger: FrameCallbackTrigger,
    _callback: Rc<RefCell<Option<Callback>>>,
}
impl FrameCallbackOwner {
    pub(crate) fn trigger(&self) -> FrameCallbackTrigger {
        self.trigger.clone()
    }
}
impl Drop for FrameCallbackOwner {
    fn drop(&mut self) {
        self.trigger.retire();
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CallbackSchedule {
    pub ready: bool,
    pub next_wake: Option<Instant>,
}
#[derive(Default)]
pub(crate) struct FrameCallbacks(Rc<RefCell<Pending>>);
impl FrameCallbacks {
    pub(crate) fn register(
        &self,
        owner: ElementId,
        redraw: Rc<Cell<bool>>,
        callback: impl Fn() -> anyhow::Result<()> + 'static,
    ) -> FrameCallbackOwner {
        let callback: Rc<RefCell<Option<Callback>>> =
            Rc::new(RefCell::new(Some(Rc::new(callback))));
        let trigger = FrameCallbackTrigger(Rc::new(State {
            owner,
            alive: Cell::new(true),
            pending: Cell::new(false),
            serial: Cell::new(0),
            deadline: Cell::new(None),
            callback: Rc::downgrade(&callback),
            queue: Rc::downgrade(&self.0),
            redraw,
        }));
        FrameCallbackOwner {
            trigger,
            _callback: callback,
        }
    }
    pub(crate) fn has_pending(&self) -> bool {
        self.0.borrow().count != 0
    }
    pub(crate) fn has_ready(&self) -> bool {
        self.0.borrow().ready_count != 0
    }
    /// Promote a due reservation once. Subsequent pacing reads cannot repeatedly resurrect a
    /// failed frame; the one new ready publication owns its ordinary redraw invalidation.
    pub(crate) fn schedule(&self, now: Instant) -> CallbackSchedule {
        let mut queue = self.0.borrow_mut();
        while queue
            .deferred
            .first_key_value()
            .is_some_and(|(key, _)| key.0 <= now)
        {
            let (key, request) = queue.deferred.pop_first().expect("due entry exists");
            if let Some(state) = request.state.upgrade().filter(|s| {
                s.alive.get()
                    && s.pending.get()
                    && s.serial.get() == request.serial
                    && s.deadline.get() == Some(key)
            }) {
                state.deadline.set(None);
                state.redraw.set(true);
                queue.ready_count += 1;
                queue.requests.push(request);
            }
        }
        CallbackSchedule {
            ready: queue.ready_count != 0,
            next_wake: queue.deferred.first_key_value().map(|(key, _)| key.0),
        }
    }
    pub(crate) fn run(&self) -> crate::errors::Result<()> {
        self.run_at(Instant::now())
    }
    fn run_at(&self, now: Instant) -> crate::errors::Result<()> {
        self.schedule(now);
        let requests = std::mem::take(&mut self.0.borrow_mut().requests);
        let mut errors = TeardownErrors::default();
        for request in requests {
            let Some(state) = request
                .state
                .upgrade()
                .filter(|s| s.alive.get() && s.pending.get() && s.serial.get() == request.serial)
            else {
                continue;
            };
            state.pending.set(false);
            {
                let mut queue = self.0.borrow_mut();
                queue.count -= 1;
                queue.ready_count -= 1;
            }
            // Release the queue before callbacks. A fresh request is outside this snapshot, and
            // cancel/re-request uses a new serial so an obsolete copied reservation cannot run it.
            let result = match catch_unwind(AssertUnwindSafe(|| {
                let callback = state
                    .callback
                    .upgrade()
                    .and_then(|slot| slot.borrow().clone());
                if let Some(callback) = callback {
                    let result = callback();
                    drop(callback);
                    result
                } else {
                    Ok(())
                }
            })) {
                Ok(result) => result.map_err(|error| {
                    crate::errors::AppError::from(
                        error.context(format!("frame callback for {:?}", state.owner)),
                    )
                }),
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("non-string panic");
                    Err(
                        anyhow::anyhow!("frame callback for {:?} panicked: {message}", state.owner)
                            .into(),
                    )
                }
            };
            errors.record(result);
        }
        errors.finish()
    }
}

#[cfg(test)]
mod tests;
