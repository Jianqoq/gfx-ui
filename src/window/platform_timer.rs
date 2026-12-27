use std::time::Duration;
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_EVENT, WAIT_FAILED},
        System::Threading::{
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, TIMER_ALL_ACCESS,
        },
    },
    core::{Owned, PCWSTR, Result},
};

/// Kernel synchronization handles are independently owned and may be waited/signalled across
/// threads. Owned closes each creation exactly once, including failed scheduler construction.
pub(super) struct NativeHandle(Owned<HANDLE>);
// SAFETY: these are owned kernel event/timer handles; Win32 permits cross-thread operations.
unsafe impl Send for NativeHandle {}
// SAFETY: shared access exposes only the raw handle to thread-safe kernel synchronization APIs.
unsafe impl Sync for NativeHandle {}

impl NativeHandle {
    /// # Safety
    /// The caller transfers one newly created kernel synchronization handle, with no other owner.
    pub(super) unsafe fn from_created(handle: HANDLE) -> Self {
        Self(unsafe { Owned::new(handle) })
    }
    pub(super) fn raw(&self) -> HANDLE {
        *self.0
    }
}

pub(super) fn high_resolution_timer() -> Result<NativeHandle> {
    // Root-cause fix: an empty string is not a null timer name. With the high-resolution
    // flag Windows rejects that argument. Both event-loop paths require the same unnamed
    // high-resolution creation contract; capability failure remains a native error.
    unsafe {
        let handle = CreateWaitableTimerExW(
            None,
            PCWSTR::null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS.0,
        )?;
        Ok(NativeHandle::from_created(handle))
    }
}

/// Windows interprets zero as an absolute timestamp; an already-due relative wait uses -1.
/// Future deadlines round upward to 100 ns ticks and reject values outside the native protocol.
pub(super) fn relative_100ns(remaining: Duration) -> anyhow::Result<i64> {
    let ticks = i64::try_from(remaining.as_nanos().div_ceil(100).max(1))?;
    Ok(-ticks)
}

pub(super) fn wait_index(result: WAIT_EVENT, count: u32) -> anyhow::Result<u32> {
    if result == WAIT_FAILED {
        return Err(windows::core::Error::from_thread().into());
    }
    let index = result.0;
    anyhow::ensure!(index < count, "unexpected native wait result: {}", result.0);
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::high_resolution_timer;
    use std::time::Duration;
    use windows::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{SetWaitableTimer, WaitForSingleObject},
    };

    #[test]
    fn relative_deadlines_obey_the_native_nonzero_negative_tick_protocol() {
        for (duration, ticks) in [
            (Duration::ZERO, -1),
            (Duration::from_nanos(1), -1),
            (Duration::from_nanos(100), -1),
            (Duration::from_nanos(101), -2),
        ] {
            assert_eq!(super::relative_100ns(duration).unwrap(), ticks);
        }
        assert!(super::relative_100ns(Duration::MAX).is_err());
    }

    #[test]
    fn an_invalid_native_wait_handle_reports_the_original_windows_error() {
        use windows::Win32::{
            Foundation::HANDLE,
            UI::WindowsAndMessaging::{
                MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
            },
        };
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&[HANDLE::default()]),
                0,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        let error = super::wait_index(result, 1).unwrap_err();
        assert!(error.downcast_ref::<windows::core::Error>().is_some());
    }

    #[test]
    fn high_resolution_creation_succeeds_without_a_low_resolution_fallback() {
        let timer = high_resolution_timer().expect("high-resolution timer on supported Windows");
        drop(timer);
    }

    #[test]
    fn event_loop_and_modal_timers_are_independent_and_auto_reset() {
        let event_loop = high_resolution_timer().unwrap();
        let modal = high_resolution_timer().unwrap();
        let (fired, inactive, reset) = unsafe {
            SetWaitableTimer(modal.raw(), &-10_000, 0, None, None, false).unwrap();
            (
                WaitForSingleObject(modal.raw(), 1_000),
                WaitForSingleObject(event_loop.raw(), 0),
                WaitForSingleObject(modal.raw(), 0),
            )
        };
        assert_eq!(fired, WAIT_OBJECT_0);
        assert_eq!(inactive, WAIT_TIMEOUT);
        assert_eq!(reset, WAIT_TIMEOUT);
    }
}
