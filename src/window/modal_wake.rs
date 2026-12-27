//! Precise scheduling while Win32 owns a move/size modal loop. Native failures are terminal.
use super::{
    native_error::NativeFailure,
    platform_event::{MODAL_DEADLINE_HEADROOM, ModalWakeReason},
    platform_timer::{NativeHandle, high_resolution_timer, relative_100ns, wait_index},
};
use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicIsize, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::Threading::{
        CancelWaitableTimer, CreateEventW, ResetEvent, SetEvent, SetWaitableTimer,
        WaitForMultipleObjects,
    },
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub(crate) const WM_GFX_UI_MODAL_WAKE: u32 = WM_APP + 0x32;

#[derive(Clone, Copy)]
struct DeadlineRequest {
    owner: u64,
    hwnd: isize,
    deadline: Instant,
}

#[derive(Default)]
struct DeadlineState {
    request: Option<DeadlineRequest>,
    generation: u64,
    shutdown: bool,
}

struct DeadlineHandles {
    command: NativeHandle,
    timer: NativeHandle,
}

struct ModalDeadlineScheduler {
    handles: Arc<DeadlineHandles>,
    state: Arc<Mutex<DeadlineState>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    failure: Arc<OnceLock<NativeFailure>>,
}

fn lock<T>(mutex: &Mutex<T>) -> anyhow::Result<MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| anyhow::anyhow!("native deadline scheduler mutex is poisoned"))
}

impl ModalDeadlineScheduler {
    fn new(
        active_hwnd: Arc<AtomicIsize>,
        active_owner: Arc<AtomicU64>,
        post_gate: Arc<Mutex<()>>,
        thread_id: u32,
    ) -> anyhow::Result<Self> {
        // Kernel event names are absent, not empty strings. RAII also covers partial creation.
        let command = unsafe {
            NativeHandle::from_created(CreateEventW(
                None,
                true,
                false,
                windows::core::PCWSTR::null(),
            )?)
        };
        let timer = high_resolution_timer()?;
        let handles = Arc::new(DeadlineHandles { command, timer });
        let state = Arc::new(Mutex::new(DeadlineState::default()));
        let failure = Arc::new(OnceLock::new());
        let worker_handles = handles.clone();
        let worker_state = state.clone();
        let worker_failure = failure.clone();
        let worker = thread::Builder::new()
            .name("gfx-ui-modal-deadline".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    deadline_worker(&worker_handles, &worker_state, &active_owner, &post_gate)
                }))
                .map_err(worker_panic)
                .and_then(|result| result);
                if let Err(error) = result {
                    // Retain the first terminal cause even when its notification cannot be posted.
                    worker_failure.get_or_init(|| NativeFailure::from(error));
                    if let Err(error) = super::platform_event_loop::post_thread_wake(thread_id) {
                        worker_failure
                            .get_or_init(|| NativeFailure::from(anyhow::Error::from(error)));
                    }
                    let notification = (|| {
                        let _gate = lock(&post_gate)?;
                        post_modal_wake(
                            active_hwnd.load(Ordering::Acquire),
                            ModalWakeReason::Application,
                        )
                    })();
                    if let Err(error) = notification {
                        worker_failure.get_or_init(|| NativeFailure::from(error));
                    }
                }
            })?;
        Ok(Self {
            handles,
            state,
            worker: Mutex::new(Some(worker)),
            failure,
        })
    }

    fn check_failure(&self) -> anyhow::Result<()> {
        match self.failure.get() {
            Some(error) => Err(anyhow::Error::new(error.clone())),
            None => Ok(()),
        }
    }

    fn schedule(&self, request: DeadlineRequest) -> anyhow::Result<()> {
        self.check_failure()?;
        {
            let mut state = lock(&self.state)?;
            anyhow::ensure!(!state.shutdown, "native deadline scheduler is closed");
            state.request = Some(request);
            state.generation = state.generation.wrapping_add(1);
        }
        unsafe { SetEvent(self.handles.command.raw()) }?;
        Ok(())
    }

    fn cancel(&self, owner: u64) -> anyhow::Result<()> {
        self.check_failure()?;
        {
            let mut state = lock(&self.state)?;
            if state.request.is_none_or(|request| request.owner != owner) {
                return Ok(());
            }
            state.request = None;
            state.generation = state.generation.wrapping_add(1);
        }
        unsafe { SetEvent(self.handles.command.raw()) }?;
        Ok(())
    }

    fn shutdown(&self) -> anyhow::Result<()> {
        {
            let mut state = lock(&self.state)?;
            if state.shutdown {
                return self.check_failure();
            }
            state.shutdown = true;
            state.request = None;
            state.generation = state.generation.wrapping_add(1);
        }
        // On a failed signal, returning the error avoids joining an un-woken worker indefinitely.
        // The worker's Arc retains its native handles until it actually exits.
        unsafe { SetEvent(self.handles.command.raw()) }?;
        if let Some(worker) = lock(&self.worker)?.take() {
            worker.join().map_err(worker_panic)?;
        }
        self.check_failure()
    }
}

impl Drop for ModalDeadlineScheduler {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            self.failure.get_or_init(|| error.into());
        }
    }
}

pub(crate) struct ModalWakeTarget {
    active_hwnd: Arc<AtomicIsize>,
    // The stable owner and native destination are read/written together under post_gate.
    // Atomics also permit the runner's hot is_active query without acquiring the posting gate.
    active_owner: Arc<AtomicU64>,
    post_gate: Arc<Mutex<()>>,
    deadlines: ModalDeadlineScheduler,
}

impl ModalWakeTarget {
    pub(crate) fn new(thread_id: u32) -> anyhow::Result<Self> {
        let active_hwnd = Arc::new(AtomicIsize::new(0));
        let active_owner = Arc::new(AtomicU64::new(0));
        let post_gate = Arc::new(Mutex::new(()));
        Ok(Self {
            deadlines: ModalDeadlineScheduler::new(
                active_hwnd.clone(),
                active_owner.clone(),
                post_gate.clone(),
                thread_id,
            )?,
            active_hwnd,
            active_owner,
            post_gate,
        })
    }
    pub(crate) fn check_failure(&self) -> anyhow::Result<()> {
        self.deadlines.check_failure()
    }
    pub(crate) fn report_failure(&self, error: anyhow::Error) -> NativeFailure {
        self.deadlines.failure.get_or_init(|| error.into()).clone()
    }

    pub(crate) fn set_active(&self, hwnd: HWND, owner: u64, active: bool) -> anyhow::Result<()> {
        if active {
            self.check_failure()?;
        }
        // Retirement clears the HWND before destruction and excludes concurrent posts. Checking
        // an atomic HWND alone still allowed a worker to post after the owner had been destroyed.
        let _gate = lock(&self.post_gate)?;
        let hwnd = hwnd.0 as isize;
        if active {
            self.active_hwnd.store(hwnd, Ordering::Release);
            self.active_owner.store(owner, Ordering::Release);
        } else if self.active_owner.load(Ordering::Acquire) == owner {
            self.active_hwnd.store(0, Ordering::Release);
            self.active_owner.store(0, Ordering::Release);
            self.deadlines.cancel(owner)?;
        }
        Ok(())
    }
    pub(crate) fn is_active(&self) -> bool {
        self.active_owner.load(Ordering::Acquire) != 0
    }

    pub(crate) fn schedule(&self, deadline: Option<Instant>) -> anyhow::Result<bool> {
        self.check_failure()?;
        let _gate = lock(&self.post_gate)?;
        let hwnd = self.active_hwnd.load(Ordering::Acquire);
        if hwnd == 0 {
            return Ok(false);
        }
        let owner = self.active_owner.load(Ordering::Acquire);
        match deadline {
            Some(deadline) => self.deadlines.schedule(DeadlineRequest {
                owner,
                hwnd,
                deadline,
            })?,
            None => self.deadlines.cancel(owner)?,
        }
        Ok(true)
    }

    pub(crate) fn wake(&self) -> anyhow::Result<()> {
        self.check_failure()?;
        let _gate = lock(&self.post_gate)?;
        post_modal_wake(
            self.active_hwnd.load(Ordering::Acquire),
            ModalWakeReason::Application,
        )
    }

    pub(crate) fn shutdown(&self) -> anyhow::Result<()> {
        {
            let _gate = lock(&self.post_gate)?;
            self.active_hwnd.store(0, Ordering::Release);
            self.active_owner.store(0, Ordering::Release);
        }
        self.deadlines.shutdown()
    }
}

fn deadline_worker(
    handles: &DeadlineHandles,
    state: &Mutex<DeadlineState>,
    active_owner: &AtomicU64,
    post_gate: &Mutex<()>,
) -> anyhow::Result<()> {
    let mut armed_generation = u64::MAX;
    let mut timer_armed = false;
    loop {
        let (generation, request, shutdown) = {
            let state = lock(state)?;
            (state.generation, state.request, state.shutdown)
        };
        if shutdown {
            return Ok(());
        }
        if generation != armed_generation {
            if timer_armed {
                unsafe { CancelWaitableTimer(handles.timer.raw()) }?;
            }
            timer_armed = false;
            if let Some(request) = request {
                let remaining = request
                    .deadline
                    .saturating_duration_since(Instant::now())
                    .saturating_sub(MODAL_DEADLINE_HEADROOM);
                let due_time = relative_100ns(remaining)?;
                unsafe { SetWaitableTimer(handles.timer.raw(), &due_time, 0, None, None, false) }?;
                timer_armed = true;
            }
            armed_generation = generation;
            unsafe { ResetEvent(handles.command.raw()) }?;
            // A request racing ResetEvent is processed immediately, without another signal or
            // a polling timeout. The next wait only observes the generation actually armed.
            if lock(state)?.generation != armed_generation {
                continue;
            }
        }
        let waits = [handles.command.raw(), handles.timer.raw()];
        let count = if timer_armed { 2 } else { 1 };
        let result = unsafe { WaitForMultipleObjects(&waits[..count], false, u32::MAX) };
        let index = wait_index(result, count as u32)?;
        if index == 0 {
            continue;
        }
        timer_armed = false;
        let request = {
            let mut state = lock(state)?;
            if state.generation != armed_generation {
                None
            } else {
                let request = state.request.take();
                state.generation = state.generation.wrapping_add(1);
                armed_generation = state.generation;
                request
            }
        };
        if let Some(request) = request {
            let _gate = lock(post_gate)?;
            if active_owner.load(Ordering::Acquire) == request.owner {
                post_modal_wake(request.hwnd, ModalWakeReason::Deadline)?;
            }
        }
    }
}

fn worker_panic(payload: Box<dyn std::any::Any + Send>) -> anyhow::Error {
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied());
    match message {
        Some(message) => anyhow::anyhow!("native deadline worker panicked: {message}"),
        None => anyhow::anyhow!("native deadline worker panicked with a non-string payload"),
    }
}

fn post_modal_wake(hwnd: isize, reason: ModalWakeReason) -> anyhow::Result<()> {
    if hwnd != 0 {
        unsafe {
            PostMessageW(
                Some(HWND(hwnd as *mut c_void)),
                WM_GFX_UI_MODAL_WAKE,
                WPARAM(match reason {
                    ModalWakeReason::Application => 0,
                    ModalWakeReason::Deadline => 1,
                }),
                LPARAM(0),
            )
        }?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::Win32::System::Threading::GetCurrentThreadId;

    #[test]
    fn a_retired_owner_cannot_cancel_a_reused_native_handle() {
        let target = ModalWakeTarget::new(unsafe { GetCurrentThreadId() }).unwrap();
        let old = crate::window::platform_window::PlatformWindowId::next().unwrap();
        let replacement = crate::window::platform_window::PlatformWindowId::next().unwrap();
        // Identity-only transitions perform no HWND calls; model the OS reusing the same value.
        let reused = HWND(std::ptr::dangling_mut::<c_void>());
        target.set_active(reused, old.as_u64(), true).unwrap();
        target
            .set_active(reused, replacement.as_u64(), true)
            .unwrap();
        target.set_active(reused, old.as_u64(), false).unwrap();
        assert_eq!(
            target.active_owner.load(Ordering::Acquire),
            replacement.as_u64()
        );
        assert!(target.is_active());
        target
            .set_active(reused, replacement.as_u64(), false)
            .unwrap();
        assert!(!target.is_active());
        target.shutdown().unwrap();
    }

    #[test]
    fn high_resolution_deadline_preserves_a_sub_ten_millisecond_frame_budget() {
        let frame = Duration::from_nanos(1_000_000_000 / 144);
        let due = relative_100ns(frame.saturating_sub(MODAL_DEADLINE_HEADROOM)).unwrap();
        assert!(due < 0 && due.unsigned_abs() < 100_000);
    }

    #[test]
    fn terminal_worker_failure_is_sticky_even_without_an_active_window() {
        let target = ModalWakeTarget::new(unsafe { GetCurrentThreadId() }).unwrap();
        target.report_failure(anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "native timer rejected",
        )));
        for _ in 0..2 {
            let error = target.schedule(None).unwrap_err();
            assert!(error.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|cause| cause.kind() == std::io::ErrorKind::PermissionDenied)
            }));
        }
        assert!(target.shutdown().is_err());
    }
}
