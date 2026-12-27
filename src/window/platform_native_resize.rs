//! Win32 sizing adapter. Native entry, input and completion all run on the window's UI thread.
use windows::Win32::{
    Foundation::{GetLastError, HWND, LPARAM, POINT, RECT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput,
        },
        WindowsAndMessaging::{
            DefWindowProcW, GetCursorPos, PostMessageW, SC_SIZE, SendMessageW, SetCursorPos,
            WM_APP, WM_CANCELMODE, WM_SYSCOMMAND, WMSZ_BOTTOM, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP,
        },
    },
};

use super::{
    automation::{ResizeEdge, UiAutomationError},
    native_identity::identity_from_message,
    native_pointer_capture::NativePointerCapture,
    native_resize::{
        InputFailure, NativeResizeId, ResizeController, ResizePlan, ResizePlatform, ScreenPoint,
        ScreenRect,
    },
    platform_event::PlatformEvent,
    platform_window::{WindowDispatch, client_size},
};

pub(super) const WM_GFX_UI_BEGIN_RESIZE: u32 = WM_APP + 0x34;
pub(super) const WM_GFX_UI_DRIVE_RESIZE: u32 = WM_APP + 0x35;

thread_local! { static CONTROLLER: ResizeController = ResizeController::default(); }

pub(super) fn start(
    hwnd: HWND,
    dispatch: &WindowDispatch,
    current: RECT,
    size: (i32, i32),
    edge: ResizeEdge,
) -> anyhow::Result<NativeResizeId> {
    let plan = ResizePlan::new(
        ScreenRect {
            left: current.left,
            top: current.top,
            right: current.right,
            bottom: current.bottom,
        },
        size,
        edge,
    )?;
    CONTROLLER
        .with(|controller| controller.start(dispatch.window_id, plan, &Platform { hwnd, dispatch }))
}

pub(super) fn begin(hwnd: HWND, dispatch: &WindowDispatch, low: WPARAM, high: LPARAM) {
    CONTROLLER.with(|controller| {
        controller.begin(
            dispatch.window_id,
            identity_from_message(low.0, high.0),
            &Platform { hwnd, dispatch },
        )
    });
}

pub(super) fn entered(hwnd: HWND, dispatch: &WindowDispatch) {
    CONTROLLER
        .with(|controller| controller.entered(dispatch.window_id, &Platform { hwnd, dispatch }));
}

pub(super) fn drive(hwnd: HWND, dispatch: &WindowDispatch, low: WPARAM, high: LPARAM) {
    CONTROLLER.with(|controller| {
        controller.drive(
            dispatch.window_id,
            identity_from_message(low.0, high.0),
            &Platform { hwnd, dispatch },
        )
    });
}

pub(super) fn destroyed(hwnd: HWND, dispatch: &WindowDispatch) {
    CONTROLLER
        .with(|controller| controller.destroyed(dispatch.window_id, &Platform { hwnd, dispatch }));
}

struct Platform<'a> {
    hwnd: HWND,
    dispatch: &'a WindowDispatch,
}

impl Platform<'_> {
    fn post(&self, message: u32, request: NativeResizeId) -> anyhow::Result<()> {
        let (low, high) = request.message_parts();
        unsafe { PostMessageW(Some(self.hwnd), message, WPARAM(low), LPARAM(high)) }?;
        Ok(())
    }
}

impl ResizePlatform for Platform<'_> {
    fn native_mode_active(&self) -> anyhow::Result<bool> {
        self.dispatch.native_modal_active()
    }
    fn cursor_position(&self) -> anyhow::Result<ScreenPoint> {
        let mut point = POINT::default();
        unsafe {
            GetCursorPos(&mut point)?;
        }
        Ok(ScreenPoint {
            x: point.x,
            y: point.y,
        })
    }
    fn move_cursor(&self, point: ScreenPoint) -> anyhow::Result<()> {
        unsafe {
            SetCursorPos(point.x, point.y)?;
        }
        Ok(())
    }
    fn post_begin(&self, request: NativeResizeId) -> anyhow::Result<()> {
        self.post(WM_GFX_UI_BEGIN_RESIZE, request)
    }
    fn post_drive(&self, request: NativeResizeId) -> anyhow::Result<()> {
        self.post(WM_GFX_UI_DRIVE_RESIZE, request)
    }
    fn run_native_loop(&self, edge: ResizeEdge) -> anyhow::Result<()> {
        let side = match edge {
            ResizeEdge::Top => WMSZ_TOP,
            ResizeEdge::Right => WMSZ_RIGHT,
            ResizeEdge::Bottom => WMSZ_BOTTOM,
            ResizeEdge::Left => WMSZ_LEFT,
        };
        NativePointerCapture::release_owned(self.hwnd)?;
        // Preserve subclass processing and the real sizing/modal-render path. Return is the
        // authoritative end of the native operation, rather than a polling timeout or WM_SIZE.
        unsafe {
            let _ = SendMessageW(
                self.hwnd,
                WM_SYSCOMMAND,
                Some(WPARAM((SC_SIZE | side) as usize)),
                Some(LPARAM(0)),
            );
        }
        Ok(())
    }
    fn inject_completion(&self) -> Result<(), InputFailure> {
        inject(&[
            mouse_input(MOUSEEVENTF_LEFTDOWN),
            mouse_input(MOUSEEVENTF_LEFTUP),
        ])
    }
    fn release_button(&self) -> Result<(), InputFailure> {
        inject(&[mouse_input(MOUSEEVENTF_LEFTUP)])
    }
    fn cancel_native_loop(&self) {
        // Default cancellation releases native capture. Observe actual native return before
        // restoring the pointer or declaring the transaction finished.
        unsafe {
            let _ = DefWindowProcW(self.hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
        }
    }
    fn client_size(&self) -> anyhow::Result<(u32, u32)> {
        client_size(self.hwnd)
    }
    fn failed(&self, request: NativeResizeId, error: UiAutomationError) {
        self.dispatch
            .send(PlatformEvent::NativeResizeFailed { request, error });
    }
    fn finished(&self, request: NativeResizeId, result: anyhow::Result<(u32, u32)>) {
        self.dispatch.send(PlatformEvent::NativeResizeFinished {
            request,
            result: result.map_err(Into::into),
        });
    }
}

fn inject(inputs: &[INPUT]) -> Result<(), InputFailure> {
    let inserted = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    let expected = inputs.len() as u32;
    if inserted == expected {
        return Ok(());
    }
    // Extended error information is specified for zero. A zero last-error code is no diagnosis;
    // retain the actual count instead of manufacturing an HRESULT or claiming UIPI as the cause.
    let source = if inserted == 0 {
        let code = unsafe { GetLastError() }.0;
        (code != 0).then(|| std::io::Error::from_raw_os_error(code as i32).into())
    } else {
        None
    };
    Err(InputFailure {
        inserted,
        expected,
        source,
    })
}

fn mouse_input(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
