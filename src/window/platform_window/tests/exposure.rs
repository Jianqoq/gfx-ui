use super::deferred_redraw::window;
use super::*;
use windows::Win32::{
    Foundation::{LPARAM, RECT, WPARAM},
    Graphics::Gdi::{GetUpdateRect, InvalidateRect, UpdateWindow, ValidateRect},
    UI::WindowsAndMessaging::{SendMessageW, WM_PAINT},
};

fn redraws(events: &NativeEventLoop<()>) -> Vec<crate::window::platform_event::RedrawSource> {
    std::iter::from_fn(|| events.try_window_event())
        .filter_map(|envelope| match envelope.event {
            PlatformEvent::NativeFailure(error) => panic!("native paint failed: {error}"),
            PlatformEvent::RedrawRequested(source) => Some(source),
            _ => None,
        })
        .collect()
}

#[test]
fn system_exposure_without_a_framework_request_repaints_once() {
    use crate::window::platform_event::RedrawSource;
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    window.show().unwrap();
    redraws(&events);
    assert_eq!(window.pending_redraw_epoch(), 0);
    // Windows exposes this strip when a restored custom caption moves down from
    // above the monitor. It has real damage, but no framework invalidation epoch.
    let exposed = RECT {
        left: 0,
        top: 0,
        right: 200,
        bottom: 7,
    };
    unsafe {
        assert!(InvalidateRect(Some(window.hwnd()), Some(&exposed), false).as_bool());
        assert!(UpdateWindow(window.hwnd()).as_bool());
    }
    assert_eq!(redraws(&events), [RedrawSource::NativeExposure]);
    assert!(!unsafe { GetUpdateRect(window.hwnd(), None, false) }.as_bool());
    unsafe {
        SendMessageW(window.hwnd(), WM_PAINT, Some(WPARAM(0)), Some(LPARAM(0)));
    }
    assert!(
        redraws(&events).is_empty(),
        "an empty paint is not new damage"
    );
}

#[test]
fn system_exposure_and_a_framework_request_share_one_paint() {
    use crate::window::platform_event::RedrawSource;
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    window.show().unwrap();
    redraws(&events);
    window.request_redraw();
    let epoch = window.pending_redraw_epoch();
    assert_ne!(epoch, 0);
    unsafe { assert!(UpdateWindow(window.hwnd()).as_bool()) };
    assert_eq!(redraws(&events), [RedrawSource::NativeExposure]);
    assert_eq!(window.pending_redraw_epoch(), 0);
}

#[test]
fn an_empty_paint_still_delivers_an_unconsumed_framework_epoch_once() {
    use crate::window::platform_event::RedrawSource;
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    window.show().unwrap();
    redraws(&events);
    window.request_redraw();
    let epoch = window.pending_redraw_epoch();
    assert_ne!(epoch, 0);
    unsafe {
        assert!(ValidateRect(Some(window.hwnd()), None).as_bool());
        SendMessageW(window.hwnd(), WM_PAINT, Some(WPARAM(0)), Some(LPARAM(0)));
    }
    assert_eq!(redraws(&events), [RedrawSource::Native(epoch)]);
    assert_eq!(window.pending_redraw_epoch(), 0);
}

#[test]
fn resize_damage_is_consumed_by_its_paired_redraw() {
    use crate::window::modal_event_dispatch::with_dispatcher;
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOMOVE, SWP_NOZORDER, SetWindowPos};
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    window.show().unwrap();
    redraws(&events);
    let mut observed = Vec::new();
    // Inline delivery matches the native sizing loop: every redraw can immediately present.
    // The resize's invalid region must not demand a second identical frame via WM_PAINT.
    with_dispatcher(
        &mut |event| match event.event {
            PlatformEvent::NativeFailure(error) => panic!("native resize failed: {error}"),
            PlatformEvent::RedrawRequested(source) => observed.push((
                source,
                unsafe { GetUpdateRect(window.hwnd(), None, false) }.as_bool(),
            )),
            _ => {}
        },
        || unsafe {
            SetWindowPos(
                window.hwnd(),
                None,
                0,
                0,
                440,
                340,
                SWP_NOMOVE | SWP_NOZORDER,
            )
            .unwrap();
            assert!(UpdateWindow(window.hwnd()).as_bool());
        },
    );
    assert_eq!(observed.len(), 1, "duplicate resize redraws: {observed:?}");
    assert!(
        !observed[0].1,
        "the resize paint still owns unacknowledged damage"
    );
}

#[test]
fn resize_without_native_damage_still_requests_its_frame() {
    use crate::window::platform_event::RedrawSource;
    use windows::Win32::UI::WindowsAndMessaging::WM_SIZE;
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    redraws(&events);
    unsafe {
        assert!(ValidateRect(Some(window.hwnd()), None).as_bool());
        SendMessageW(window.hwnd(), WM_SIZE, Some(WPARAM(0)), Some(LPARAM(0)));
    }
    assert_eq!(redraws(&events), [RedrawSource::Native(0)]);
}

#[test]
fn damage_raised_during_the_resize_frame_is_preserved() {
    use crate::window::{modal_event_dispatch::with_dispatcher, platform_event::RedrawSource};
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOMOVE, SWP_NOZORDER, SetWindowPos};
    let events = NativeEventLoop::<()>::new().unwrap();
    let window = window(&events);
    window.show().unwrap();
    redraws(&events);
    window.request_redraw();
    let mut observed = Vec::new();
    with_dispatcher(
        &mut |event| match event.event {
            PlatformEvent::NativeFailure(error) => panic!("native resize failed: {error}"),
            PlatformEvent::RedrawRequested(source) => {
                observed.push(source);
                if observed.len() == 1 {
                    // A reentrant framework invalidation/exposure while drawing is distinct work,
                    // even when it overlaps the region that the resize frame is already repainting.
                    assert_eq!(window.pending_redraw_epoch(), 0);
                    window.request_redraw();
                }
            }
            _ => {}
        },
        || unsafe {
            SetWindowPos(
                window.hwnd(),
                None,
                0,
                0,
                440,
                340,
                SWP_NOMOVE | SWP_NOZORDER,
            )
            .unwrap();
        },
    );
    assert_eq!(observed, [RedrawSource::NativeExposure]);
    assert!(unsafe { GetUpdateRect(window.hwnd(), None, false) }.as_bool());
    assert_ne!(window.pending_redraw_epoch(), 0);
    unsafe {
        assert!(UpdateWindow(window.hwnd()).as_bool());
    }
    assert_eq!(redraws(&events), [RedrawSource::NativeExposure]);
    assert_eq!(window.pending_redraw_epoch(), 0);
}
