//! Win32 capture follows the HWND owner and the complete native button transaction.
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::{
    Foundation::HWND,
    System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MK_XBUTTON1, MK_XBUTTON2},
    UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
};

const BUTTONS: usize =
    (MK_LBUTTON.0 | MK_MBUTTON.0 | MK_RBUTTON.0 | MK_XBUTTON1.0 | MK_XBUTTON2.0) as usize;

#[derive(Default)]
pub(super) struct NativePointerCapture(AtomicU32);

impl NativePointerCapture {
    pub(super) fn press(&self, hwnd: HWND, button: u32) -> anyhow::Result<()> {
        unsafe {
            // Reacquiring the same HWND can send WM_CAPTURECHANGED back to its owner and
            // cancel an active multi-button transaction. Change capture only when needed.
            if GetCapture() != hwnd {
                // SetCapture returns the previous owner, where NULL is a valid absence.
                SetCapture(hwnd);
            }
            anyhow::ensure!(
                GetCapture() == hwnd,
                "acquiring native pointer capture failed"
            );
        }
        self.0.fetch_or(button, Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn release(&self, hwnd: HWND, button: u32, remaining: usize) -> anyhow::Result<()> {
        // Clear the released press before ReleaseCapture synchronously calls WM_CAPTURECHANGED.
        // Normal final release must still reach MouseUp/Clicked, rather than become cancellation.
        self.0.fetch_and(!button, Ordering::Relaxed);
        if remaining & BUTTONS == 0 {
            Self::release_owned(hwnd)?;
        }
        Ok(())
    }

    pub(super) fn release_owned(hwnd: HWND) -> anyhow::Result<()> {
        // ReleaseCapture is thread-wide: an old HWND's button-up must not release a new owner.
        if unsafe { GetCapture() } == hwnd {
            unsafe { ReleaseCapture() }?;
        }
        Ok(())
    }

    pub(super) fn lost(&self) -> bool {
        self.0.swap(0, Ordering::Relaxed) != 0
    }
}
