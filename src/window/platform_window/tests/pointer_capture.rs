use super::*;
use windows::Win32::{
    System::SystemServices::{MK_LBUTTON, MK_RBUTTON},
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
        WindowsAndMessaging::{
            WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP,
        },
    },
};

#[test]
fn native_pointer_leave_is_tracked_again_and_preserves_real_coordinates() {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::ScreenToClient,
        UI::{
            Controls::WM_MOUSELEAVE,
            WindowsAndMessaging::{GetCursorPos, WM_MOUSEMOVE},
        },
    };
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = super::deferred_redraw::window(&events);
    // This hidden HWND is not under the system pointer; native leave tracking posts immediately.
    for _ in 0..2 {
        unsafe {
            SendMessageW(
                window.hwnd(),
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(LPARAM(pack_point(POINT { x: 10, y: 10 }))),
            );
        }
        let _queued: Vec<_> = std::iter::from_fn(|| events.try_window_event()).collect();
        let mut message = MSG::default();
        assert!(
            unsafe {
                PeekMessageW(
                    &mut message,
                    Some(window.hwnd()),
                    WM_MOUSELEAVE,
                    WM_MOUSELEAVE,
                    PM_REMOVE,
                )
            }
            .as_bool()
        );
        let mut position = POINT::default();
        unsafe {
            GetCursorPos(&mut position).unwrap();
            assert!(ScreenToClient(window.hwnd(), &mut position).as_bool());
            DispatchMessageW(&message);
        }
        let queued: Vec<_> = std::iter::from_fn(|| events.try_window_event()).collect();
        assert!(queued.iter().any(|e| matches!(e.event, PlatformEvent::CursorMoved{x,y} if x == f64::from(position.x) && y == f64::from(position.y))));
        assert!(
            !queued
                .iter()
                .any(|e| matches!(e.event, PlatformEvent::NativeFailure(_)))
        );
    }
}

#[test]
fn native_capture_is_released_only_by_its_owner_after_the_last_button() {
    let events = NativeEventLoop::<()>::new().unwrap();
    let first = super::deferred_redraw::window(&events);
    let second = super::deferred_redraw::window(&events);
    let mouse = |message, buttons| unsafe {
        SendMessageW(
            first.hwnd(),
            message,
            Some(WPARAM(buttons as usize)),
            Some(LPARAM(pack_point(POINT { x: 10, y: 10 }))),
        )
    };
    mouse(WM_LBUTTONDOWN, MK_LBUTTON.0);
    mouse(WM_RBUTTONDOWN, MK_LBUTTON.0 | MK_RBUTTON.0);
    assert_eq!(unsafe { GetCapture() }, first.hwnd());
    mouse(WM_LBUTTONUP, MK_RBUTTON.0);
    assert_eq!(unsafe { GetCapture() }, first.hwnd());
    mouse(WM_RBUTTONUP, 0);
    assert!(unsafe { GetCapture() }.is_invalid());
    let normal: Vec<_> = std::iter::from_fn(|| events.try_window_event()).collect();
    assert!(
        !normal.iter().any(|event| matches!(
            event.event,
            PlatformEvent::PointerCaptureLost | PlatformEvent::NativeFailure(_)
        )),
        "normal release cannot cancel the matching click: {normal:?}"
    );

    mouse(WM_LBUTTONDOWN, MK_LBUTTON.0);
    unsafe { SetCapture(second.hwnd()) };
    mouse(WM_LBUTTONUP, 0);
    assert_eq!(
        unsafe { GetCapture() },
        second.hwnd(),
        "an old owner cannot release another HWND's capture"
    );
    unsafe {
        SendMessageW(
            first.hwnd(),
            WM_CAPTURECHANGED,
            Some(WPARAM(0)),
            Some(LPARAM(second.hwnd().0 as isize)),
        )
    };
    let lost: Vec<_> = std::iter::from_fn(|| events.try_window_event()).collect();
    assert_eq!(
        lost.iter()
            .filter(|event| event.window_id == first.id()
                && matches!(event.event, PlatformEvent::PointerCaptureLost))
            .count(),
        1
    );
    assert!(
        !lost
            .iter()
            .any(|event| matches!(event.event, PlatformEvent::NativeFailure(_))),
        "capture transfer must not invent a release failure: {lost:?}"
    );
    unsafe { ReleaseCapture() }.unwrap();
}
