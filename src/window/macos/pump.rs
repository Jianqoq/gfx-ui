//! The scoped dispatch borrow never escapes the native pump. Panics are resumed
//! after crossing back into Rust, never unwound through Objective-C frames.
use super::*;
use std::{
    any::Any,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
};
#[derive(Clone, Copy)]
struct Dispatch {
    data: *mut (),
    call: unsafe fn(*mut (), PlatformEventEnvelope),
}
thread_local! {
 static DISPATCH:Cell<Option<Dispatch>>=const{Cell::new(None)};
 static ACTIVE:Cell<bool>=const{Cell::new(false)};
 static PANIC:RefCell<Option<Box<dyn Any+Send>>>=const{RefCell::new(None)};
}
pub(super) struct Sink {
    pub id: PlatformWindowId,
    pub pending: Arc<std::sync::atomic::AtomicU64>,
    pub sender: Sender<PlatformEventEnvelope>,
    pub receiver: Receiver<PlatformEventEnvelope>,
}
fn deliver(dispatch: Dispatch, event: PlatformEventEnvelope) {
    unsafe { (dispatch.call)(dispatch.data, event) }
}
pub(in crate::window) extern "C" fn callback(ctx: *mut c_void, event: *const ffi::Event) {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the native owner retains this boxed sink until release_context, and
        // the event/UTF-8 bytes are borrowed only for the duration of this callback.
        let sink = unsafe { &*ctx.cast::<Sink>() };
        let event = unsafe { &*event };
        let mut event = match input::translate(event) {
            Ok(Some(event)) => event,
            Ok(None) => return,
            Err(error) => super::super::platform_event::PlatformEvent::NativeFailure(error.into()),
        };
        if matches!(
            event,
            super::super::platform_event::PlatformEvent::RedrawRequested(_)
        ) {
            event = super::super::platform_event::PlatformEvent::RedrawRequested(
                super::super::platform_event::RedrawSource::Native(
                    sink.pending.load(Ordering::Acquire),
                ),
            );
        }
        let event = PlatformEventEnvelope {
            window_id: sink.id,
            event,
        };
        let dispatch = DISPATCH
            .get()
            .filter(|_| !ACTIVE.get() && PANIC.with(|p| p.borrow().is_none()));
        if let Some(dispatch) = dispatch.filter(|_| {
            matches!(
                event.event,
                super::super::platform_event::PlatformEvent::RedrawRequested(_)
            )
        }) {
            // Dispatch may close the window and release its native sink. Keep the
            // queue alive independently before invoking application code.
            let receiver = sink.receiver.clone();
            ACTIVE.set(true);
            // Resize/input messages queued earlier belong before the paint transaction.
            while let Ok(queued) = receiver.try_recv() {
                deliver(dispatch, queued);
            }
            deliver(dispatch, event);
            ACTIVE.set(false);
        } else {
            let _ = sink.sender.send(event);
        }
    }));
    if let Err(panic) = result {
        ACTIVE.set(false);
        PANIC.with(|p| {
            if p.borrow().is_none() {
                *p.borrow_mut() = Some(panic);
            }
        });
    }
}
pub(in crate::window) extern "C" fn release_context(ctx: *mut c_void) {
    unsafe { drop(Box::from_raw(ctx.cast::<Sink>())) }
}
struct Scope(Option<Dispatch>);
impl Drop for Scope {
    fn drop(&mut self) {
        DISPATCH.set(self.0);
    }
}
pub(super) fn run(
    deadline: Option<Instant>,
    mut dispatch: impl FnMut(PlatformEventEnvelope),
) -> bool {
    unsafe fn call<F: FnMut(PlatformEventEnvelope)>(data: *mut (), event: PlatformEventEnvelope) {
        unsafe { (&mut *data.cast::<F>())(event) }
    }
    fn install<F: FnMut(PlatformEventEnvelope)>(f: &mut F) -> Scope {
        Scope(DISPATCH.replace(Some(Dispatch {
            data: std::ptr::from_mut(f).cast(),
            call: call::<F>,
        })))
    }
    let scope = install(&mut dispatch);
    unsafe {
        ffi::gfx_app_pump(deadline.map_or(-1., |d| {
            d.saturating_duration_since(Instant::now()).as_secs_f64()
        }))
    };
    drop(scope);
    if let Some(panic) = PANIC.with(|p| p.borrow_mut().take()) {
        std::panic::resume_unwind(panic)
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispatch_can_release_its_native_sink_while_draining_events() {
        let (sender, receiver) = channel::unbounded();
        let id = PlatformWindowId::next().unwrap();
        sender
            .send(PlatformEventEnvelope {
                window_id: id,
                event: crate::window::platform_event::PlatformEvent::CloseRequested,
            })
            .unwrap();
        let sink = Box::into_raw(Box::new(Sink {
            id,
            sender,
            receiver,
            pending: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }));
        struct State {
            sink: *mut Sink,
            calls: usize,
        }
        unsafe fn dispatch(data: *mut (), _: PlatformEventEnvelope) {
            let state = unsafe { &mut *data.cast::<State>() };
            if state.calls == 0 {
                release_context(state.sink.cast());
            }
            state.calls += 1;
        }
        let mut state = State { sink, calls: 0 };
        let scope = Scope(DISPATCH.replace(Some(Dispatch {
            data: std::ptr::from_mut(&mut state).cast(),
            call: dispatch,
        })));
        let event = ffi::Event {
            kind: 2,
            code: 0,
            flags: 0,
            x: 0.,
            y: 0.,
            a: 0,
            b: 0,
            text: std::ptr::null(),
            text_len: 0,
        };
        callback(sink.cast(), &event);
        drop(scope);
        assert_eq!(state.calls, 2);
        assert!(PANIC.with(|p| p.borrow().is_none()));
    }
}
