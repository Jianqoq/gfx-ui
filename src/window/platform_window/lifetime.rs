//! The HWND owns its callback context independently of the thread dropping its Rust wrapper.
use super::{PlatformWindow, WindowDispatch};
use std::sync::{Arc, atomic::Ordering};
use windows::Win32::{
    Foundation::{
        ERROR_INVALID_PARAMETER, GetLastError, HWND, LPARAM, SetLastError, WIN32_ERROR, WPARAM,
    },
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        DestroyWindow, GWLP_USERDATA, PostMessageW, SetWindowLongPtrW, WM_APP,
    },
};

pub(in crate::window) const WM_GFX_UI_DESTROY_WINDOW: u32 = WM_APP + 0x33;

fn set_user_data(hwnd: HWND, pointer: isize) -> windows::core::Result<()> {
    unsafe {
        // Zero is also a valid previous value. Only the documented last-error protocol
        // distinguishes failure when attaching or clearing the native context.
        SetLastError(WIN32_ERROR(0));
        let previous = SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer);
        let code = GetLastError();
        if previous == 0 && code.0 != 0 {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

/// The caller borrows the constructor's live Arc through CREATESTRUCT until CreateWindowEx returns.
///
/// # Safety
/// A non-null `pointer` must address the constructor's live `Arc<WindowDispatch>` allocation.
pub(in crate::window) unsafe fn attach_dispatch(
    hwnd: HWND,
    pointer: *const WindowDispatch,
) -> anyhow::Result<()> {
    if pointer.is_null() {
        unsafe { SetLastError(ERROR_INVALID_PARAMETER) };
        anyhow::bail!("native window creation omitted its callback context");
    }
    unsafe { Arc::increment_strong_count(pointer) };
    let owner = unsafe { Arc::from_raw(pointer) };
    set_user_data(hwnd, Arc::as_ptr(&owner) as isize)?;
    owner.native_alive.store(true, Ordering::Release);
    let _ = Arc::into_raw(owner);
    Ok(())
}

/// The callback retains its own Arc until after the native owner's reference has been released.
pub(in crate::window) fn detach_dispatch(
    hwnd: HWND,
    dispatch: &Arc<WindowDispatch>,
) -> anyhow::Result<()> {
    let cleared = set_user_data(hwnd, 0);
    if dispatch.native_alive.swap(false, Ordering::AcqRel) {
        // SAFETY: successful attachment transferred exactly one raw Arc to the HWND. The
        // liveness transition consumes that owner once, even during rejected native creation.
        unsafe { drop(Arc::from_raw(Arc::as_ptr(dispatch))) };
    }
    cleared.map_err(Into::into)
}

fn destroy_window(hwnd: HWND, dispatch: &WindowDispatch) -> anyhow::Result<()> {
    if dispatch.native_alive.load(Ordering::Acquire) {
        unsafe { DestroyWindow(hwnd) }
            .map_err(|error| anyhow::Error::new(error).context("destroying native window"))?;
    }
    Ok(())
}

pub(in crate::window) fn destroy_if_current(
    hwnd: HWND,
    dispatch: &WindowDispatch,
    wparam: WPARAM,
    lparam: LPARAM,
) -> anyhow::Result<()> {
    // Preserve the complete logical ID on both 32-bit and 64-bit Windows. A queued request
    // cannot destroy another HWND owner if the numeric handle value has been reused.
    let owner = super::super::native_identity::identity_from_message(wparam.0, lparam.0);
    if owner == dispatch.window_id.as_u64() {
        destroy_window(hwnd, dispatch)?;
    }
    Ok(())
}

impl PlatformWindow {
    pub(super) fn live_hwnd(&self, operation: &'static str) -> anyhow::Result<HWND> {
        anyhow::ensure!(
            self.dispatch.native_alive.load(Ordering::Acquire),
            "{operation} failed: native window has been destroyed"
        );
        Ok(self.hwnd)
    }
}

impl Drop for PlatformWindow {
    fn drop(&mut self) {
        if !self.dispatch.native_alive.load(Ordering::Acquire) {
            return;
        }
        let result = if unsafe { GetCurrentThreadId() } == self.owner_thread_id {
            destroy_window(self.hwnd, &self.dispatch)
        } else {
            let (low, high) = super::super::native_identity::message_parts(self.id.as_u64());
            unsafe {
                PostMessageW(
                    Some(self.hwnd),
                    WM_GFX_UI_DESTROY_WINDOW,
                    WPARAM(low),
                    LPARAM(high),
                )
            }
            .map_err(|error| anyhow::Error::new(error).context("posting native window destruction"))
        };
        if let Err(error) = result {
            // Drop cannot return an error. Keep the HWND's strong context until actual native
            // teardown, and report failure instead of freeing memory still used by WindowProc.
            log::error!("{error:#}");
            self.dispatch.report_failure(error);
        }
    }
}
