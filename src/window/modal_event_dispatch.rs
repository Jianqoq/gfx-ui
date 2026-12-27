//! Scoped event delivery while a native window operation owns the UI thread's message loop.

#[cfg(any(target_os = "windows", test))]
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};

use super::platform_event::PlatformEventEnvelope;

#[cfg(any(target_os = "windows", test))]
type Callback = unsafe fn(*mut (), PlatformEventEnvelope);

#[cfg(any(target_os = "windows", test))]
struct Dispatcher {
    context: *mut (),
    callback: Callback,
    running: Cell<bool>,
    pending: RefCell<VecDeque<PlatformEventEnvelope>>,
    panic: RefCell<Option<Box<dyn Any + Send>>>,
}

#[cfg(any(target_os = "windows", test))]
impl Dispatcher {
    fn dispatch(&self, event: PlatformEventEnvelope) {
        if self.panic.borrow().is_some() {
            return;
        }
        if self.running.replace(true) {
            self.pending.borrow_mut().push_back(event);
            return;
        }

        let _running = RunningGuard(&self.running);
        let mut next = Some(event);
        while let Some(event) = next {
            // SAFETY: `with_dispatcher` keeps the callback alive and exclusively borrowed for the
            // full lifetime of this thread-local dispatcher.
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| unsafe {
                (self.callback)(self.context, event);
            })) {
                // Unwind only through Rust frames. Stop delivering into partially mutated
                // application state, then resume the original payload after the native loop ends.
                *self.panic.borrow_mut() = Some(panic);
                self.pending.borrow_mut().clear();
                return;
            }
            next = self.pending.borrow_mut().pop_front();
        }
    }
}

#[cfg(any(target_os = "windows", test))]
struct RunningGuard<'a>(&'a Cell<bool>);

#[cfg(any(target_os = "windows", test))]
impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

#[cfg(any(target_os = "windows", test))]
thread_local! {
    static DISPATCHER: Cell<*const Dispatcher> = const { Cell::new(std::ptr::null()) };
}

#[cfg(any(target_os = "windows", test))]
struct DispatcherScope;

#[cfg(any(target_os = "windows", test))]
impl Drop for DispatcherScope {
    fn drop(&mut self) {
        DISPATCHER.with(|slot| slot.set(std::ptr::null()));
    }
}

/// Makes render-state events available synchronously while `operation` runs a native modal loop.
///
/// The dispatcher is thread-local because Win32 delivers window messages on the owning UI thread.
/// Nested event delivery is queued instead of mutably re-entering the application callback.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn with_dispatcher<F, R>(callback: &mut F, operation: impl FnOnce() -> R) -> R
where
    F: FnMut(PlatformEventEnvelope),
{
    unsafe fn invoke<F>(context: *mut (), event: PlatformEventEnvelope)
    where
        F: FnMut(PlatformEventEnvelope),
    {
        // SAFETY: `context` is created from the callback borrowed by `with_dispatcher`; its scope
        // guard removes the only published pointer before that borrow ends.
        unsafe {
            (&mut *context.cast::<F>())(event);
        }
    }

    let state = Dispatcher {
        context: std::ptr::from_mut(callback).cast(),
        callback: invoke::<F>,
        running: Cell::new(false),
        pending: RefCell::new(VecDeque::new()),
        panic: RefCell::new(None),
    };
    DISPATCHER.with(|slot| {
        assert!(
            slot.get().is_null(),
            "inline window event dispatch scopes cannot nest"
        );
        slot.set(std::ptr::from_ref(&state));
    });
    let scope = DispatcherScope;
    let result = operation();
    drop(scope);
    if let Some(panic) = state.panic.into_inner() {
        resume_unwind(panic);
    }
    result
}

#[cfg(not(any(target_os = "windows", test)))]
pub(crate) fn with_dispatcher<F, R>(_callback: &mut F, operation: impl FnOnce() -> R) -> R
where
    F: FnMut(PlatformEventEnvelope),
{
    operation()
}

/// Delivers an event through the active native modal loop, returning it if none is active.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn dispatch(event: PlatformEventEnvelope) -> Result<(), PlatformEventEnvelope> {
    DISPATCHER.with(|slot| {
        // SAFETY: `with_dispatcher` owns this pointer for the operation's lifetime on this thread.
        match unsafe { slot.get().as_ref() } {
            Some(dispatcher) => {
                dispatcher.dispatch(event);
                Ok(())
            }
            None => Err(event),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{dispatch, with_dispatcher};
    use crate::window::{
        platform_event::{PlatformEvent, PlatformEventEnvelope, RedrawSource},
        platform_window::PlatformWindowId,
    };

    #[test]
    fn callback_panic_is_resumed_only_after_the_native_operation_and_dispatch_scope_end() {
        use std::{
            cell::Cell,
            panic::{AssertUnwindSafe, catch_unwind},
        };
        let id = PlatformWindowId::next().unwrap();
        let event = || PlatformEventEnvelope {
            window_id: id,
            event: PlatformEvent::RedrawRequested(RedrawSource::Native(7)),
        };
        let calls = Cell::new(0);
        let returned_to_native = Cell::new(false);
        let mut callback = |_| {
            calls.set(calls.get() + 1);
            dispatch(event()).unwrap();
            std::panic::panic_any(137u32);
        };
        let panic = catch_unwind(AssertUnwindSafe(|| {
            with_dispatcher(&mut callback, || {
                dispatch(event()).unwrap();
                returned_to_native.set(true);
                dispatch(event()).unwrap();
            })
        }))
        .unwrap_err();
        assert!(
            returned_to_native.get(),
            "panic must not unwind through WindowProc/DefWindowProc"
        );
        assert_eq!(
            calls.get(),
            1,
            "partial application state cannot receive further queued callbacks"
        );
        assert_eq!(panic.downcast::<u32>().unwrap(), Box::new(137));
        assert!(
            dispatch(event()).is_err(),
            "the stale callback pointer must be retired before resuming"
        );
        with_dispatcher(&mut |_| calls.set(calls.get() + 1), || {
            dispatch(event()).unwrap()
        });
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn nested_events_are_queued_instead_of_reentering_the_callback() {
        let first = PlatformWindowId::next().unwrap();
        let nested = PlatformWindowId::next().unwrap();
        let mut order = Vec::new();
        let mut depth = 0;
        let mut max_depth = 0;
        let mut callback = |event: PlatformEventEnvelope| {
            depth += 1;
            max_depth = max_depth.max(depth);
            order.push(event.window_id);
            if event.window_id == first {
                dispatch(PlatformEventEnvelope {
                    window_id: nested,
                    event: PlatformEvent::RedrawRequested(RedrawSource::Native(11)),
                })
                .unwrap();
            }
            depth -= 1;
        };

        with_dispatcher(&mut callback, || {
            dispatch(PlatformEventEnvelope {
                window_id: first,
                event: PlatformEvent::RedrawRequested(RedrawSource::Native(12)),
            })
            .unwrap();
        });

        assert_eq!(order, [first, nested]);
        assert_eq!(max_depth, 1);
    }
}
