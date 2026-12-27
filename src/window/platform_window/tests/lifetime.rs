use super::*;
use raw_window_handle::HasWindowHandle;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GWLP_USERDATA, IsWindow, PM_REMOVE, SetWindowLongPtrW,
};

#[test]
fn worker_drop_keeps_native_context_alive_until_destruction_on_the_owner_thread() {
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = super::deferred_redraw::window(&events);
    let hwnd = window.hwnd();
    let weak = std::sync::Arc::downgrade(&window.dispatch);
    std::thread::spawn(move || drop(window)).join().unwrap();
    let retained = weak.upgrade().is_some();
    if !retained {
        // A broken borrowed-context implementation must fail this regression without letting
        // subsequent native cleanup call the already freed Rust pointer.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DestroyWindow(hwnd).unwrap();
        }
    }
    assert!(
        retained,
        "the live HWND must own its callback context after a worker drops the Rust window"
    );
    assert!(unsafe { IsWindow(Some(hwnd)) }.as_bool());
    let mut message = MSG::default();
    let destroy_message = super::super::lifetime::WM_GFX_UI_DESTROY_WINDOW;
    assert!(
        unsafe {
            PeekMessageW(
                &mut message,
                Some(hwnd),
                destroy_message,
                destroy_message,
                PM_REMOVE,
            )
        }
        .as_bool()
    );
    unsafe { DispatchMessageW(&message) };
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    assert!(
        weak.upgrade().is_none(),
        "native teardown must release its last callback owner"
    );
}

#[test]
fn a_retired_window_cannot_operate_on_a_reused_native_handle_value() {
    let events = NativeEventLoop::<()>::new().unwrap();
    let mut retired = super::deferred_redraw::window(&events);
    unsafe { DestroyWindow(retired.hwnd()) }.unwrap();
    assert!(retired.window_handle().is_err());
    let replacement = super::deferred_redraw::window(&events);
    let expected = replacement.raw_physical_size().unwrap();
    // HWND values can be reused. Model that value reuse deterministically after native retirement.
    std::sync::Arc::get_mut(&mut retired).unwrap().hwnd = replacement.hwnd();
    assert!(retired.request_inner_size((640, 480)).is_err());
    assert!(retired.is_maximized().is_err());
    drop(retired);
    assert!(unsafe { IsWindow(Some(replacement.hwnd())) }.as_bool());
    assert_eq!(replacement.raw_physical_size().unwrap(), expected);
}
