use super::*;
use crate::window::platform_event::RedrawSource;
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    UI::WindowsAndMessaging::{HTCLIENT, SendMessageW, WM_CHAR, WM_SETCURSOR, WM_TIMER},
};

pub(super) fn window(event_loop: &NativeEventLoop<()>) -> std::sync::Arc<PlatformWindow> {
    PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Native scheduling and state ownership regression",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: None,
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap()
}

#[test]
fn queued_timer_messages_cannot_revive_cancelled_or_replaced_native_work() {
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    let future = Instant::now() + Duration::from_secs(60);
    let fire = || unsafe {
        SendMessageW(
            window.hwnd(),
            WM_TIMER,
            Some(WPARAM(super::super::REDRAW_TIMER_ID)),
            Some(LPARAM(0)),
        )
    };
    let redraws = || {
        let queued: Vec<_> = std::iter::from_fn(|| events.try_window_event()).collect();
        assert!(
            !queued
                .iter()
                .any(|event| matches!(event.event, PlatformEvent::NativeFailure(_))),
            "a timer failure must not be hidden while counting redraws: {queued:?}"
        );
        queued
            .iter()
            .filter(|event| {
                matches!(
                    event.event,
                    PlatformEvent::RedrawRequested(RedrawSource::Native(0))
                )
            })
            .count()
    };
    window.request_redraw_at(future);
    window.cancel_scheduled_redraw();
    fire();
    assert_eq!(redraws(), 0);
    window.request_redraw_at(Instant::now());
    window.request_redraw_at(future);
    fire();
    assert_eq!(
        redraws(),
        0,
        "an old queued message cannot consume a later accepted deadline"
    );
    window.request_redraw_at(Instant::now());
    fire();
    assert_eq!(redraws(), 1);
    fire();
    assert_eq!(redraws(), 0, "the one-shot wake is consumed once");
    window.cancel_scheduled_redraw();
    assert!(
        !std::iter::from_fn(|| events.try_window_event())
            .any(|event| matches!(event.event, PlatformEvent::NativeFailure(_))),
        "cancelling no timer must not call a failing native cancellation"
    );
}

#[test]
fn poisoned_cursor_and_text_state_are_reported_without_unwinding_through_window_proc() {
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _cursor = window.dispatch.cursor.lock().unwrap();
        panic!("interrupted cursor publication");
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _text = window.dispatch.pending_high_surrogate.lock().unwrap();
        panic!("interrupted native text decoding");
    }));
    window.set_cursor(crate::input::CursorIcon::Pointer);
    unsafe {
        SendMessageW(
            window.hwnd(),
            WM_SETCURSOR,
            Some(WPARAM(0)),
            Some(LPARAM(HTCLIENT as isize)),
        );
        SendMessageW(
            window.hwnd(),
            WM_CHAR,
            Some(WPARAM(b'a' as usize)),
            Some(LPARAM(0)),
        );
    }
    let errors: Vec<_> = std::iter::from_fn(|| events.try_window_event())
        .filter_map(|event| {
            if let PlatformEvent::NativeFailure(error) = event.event {
                Some(error.to_string())
            } else {
                None
            }
        })
        .collect();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("cursor") && error.contains("poisoned"))
    );
    assert!(
        errors
            .iter()
            .any(|error| error.contains("UTF-16") && error.contains("poisoned"))
    );
}
