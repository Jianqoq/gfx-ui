use super::{DPI_INITIALIZATION_BARRIER, enable_dpi_awareness};
use std::sync::atomic::AtomicU64;

#[test]
fn concurrent_first_window_dpi_initialization_accepts_the_same_process_policy() {
    const WORKER: &str = "GFX_UI_DPI_INITIALIZATION_RACE_WORKER";
    if std::env::var_os(WORKER).is_some() {
        // A fresh process is required: process DPI policy can be initialized only once.
        // Synchronize after both reads to exercise the real Win32 competing-set failure.
        DPI_INITIALIZATION_BARRIER
            .set(std::sync::Barrier::new(2))
            .unwrap();
        let workers: Vec<_> = (0..2)
            .map(|_| std::thread::spawn(enable_dpi_awareness))
            .collect();
        for worker in workers {
            worker.join().unwrap().unwrap();
        }
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "window::platform_window::tests::concurrent_first_window_dpi_initialization_accepts_the_same_process_policy", "--test-threads=1"])
        .env(WORKER, "1").output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

use super::redraw::{
    complete_redraw_request, mark_redraw_requested, next_redraw_epoch, redraw_timer_delay_ms,
};
use super::{
    PlatformWindow, PlatformWindowOptions, constrain_inner_size, creation_outer_extent, pack_point,
    register_window_class, top_level_styles, wide_null,
};

#[test]
fn failed_native_client_and_dpi_queries_do_not_invent_geometry() {
    let missing = windows::Win32::Foundation::HWND(std::ptr::null_mut());
    assert!(super::client_size(missing).is_err());
    assert!(super::native_dpi(missing).is_err());
}

#[test]
fn destroyed_native_clients_report_publication_and_redraw_failures() {
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Native publication failure regression",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: None,
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    window.dispatch.set_native_size_move(window.hwnd, true);
    assert!(
        event_loop
            .handle()
            .schedule_modal_wake(Some(
                std::time::Instant::now() + std::time::Duration::from_secs(5)
            ))
            .unwrap()
    );
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window.hwnd()).unwrap();
    }
    assert!(
        !event_loop.handle().native_modal_active(),
        "native destruction must retire the deadline's HWND before it becomes invalid"
    );
    assert!(!event_loop.handle().schedule_modal_wake(None).unwrap());
    assert!(
        window
            .show()
            .unwrap_err()
            .to_string()
            .contains("updating native window client")
    );
    window.request_redraw_at(Instant::now() + Duration::from_secs(60));
    let failures: Vec<_> = std::iter::from_fn(|| event_loop.try_window_event()).collect();
    assert!(failures.iter().any(|event| matches!(&event.event, PlatformEvent::NativeFailure(error) if error.to_string().contains("arming native redraw timer"))));
    assert!(
        !failures
            .iter()
            .any(|event| matches!(event.event, PlatformEvent::RedrawRequested(_))),
        "failed timer creation cannot become immediate redraw"
    );
    assert!(
        window
            .publish_accessibility(&crate::semantics::AutomationSnapshot::default())
            .is_err()
    );
    window.request_redraw();
    assert!(std::iter::from_fn(|| event_loop.try_window_event()).any(|event| {
        matches!(event.event, PlatformEvent::NativeFailure(ref error) if error.to_string().contains("invalidating native client") && !anyhow::Error::new(error.clone()).chain().any(|cause| cause.is::<windows::core::Error>()))
    }));
}

mod deferred_redraw;
mod exposure;
mod lifetime;
mod pointer_capture;

#[test]
fn resize_rejection_preserves_extent_and_callback_dispatch_owns_its_lifetime() {
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Native geometry/lifetime regression",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: None,
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    let before = window.raw_physical_size().unwrap();
    for size in [(0, 100), (100, 0), (u32::MAX, 100)] {
        assert!(window.request_inner_size(size).is_err());
        assert_eq!(window.raw_physical_size().unwrap(), before);
    }
    let weak = std::sync::Arc::downgrade(&window.dispatch);
    let dispatch =
        unsafe { super::super::platform_window_events::dispatch_for(window.hwnd()) }.unwrap();
    drop(window);
    assert!(
        weak.upgrade().is_some(),
        "an in-flight native callback owns its dispatch"
    );
    drop(dispatch);
    assert!(weak.upgrade().is_none());
}
use crate::window::{
    modal_event_dispatch,
    modal_wake::WM_GFX_UI_MODAL_WAKE,
    platform_event::PlatformEvent,
    platform_event_loop::{NativeEventLoop, WM_GFX_UI_WAKE},
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, DispatchMessageW, GW_CHILD, GetWindow, IsWindowVisible, MINMAXINFO, MSG,
    PM_REMOVE, PeekMessageW, PostMessageW, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_GETMINMAXINFO, WS_CAPTION, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_MAXIMIZEBOX,
    WS_SYSMENU, WS_THICKFRAME,
};

#[test]
fn surface_uses_the_native_client_handle_and_follows_growth_and_shrink() {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let event_loop = NativeEventLoop::<()>::new().unwrap();
    for custom_title_bar in [false, true] {
        let window = PlatformWindow::create(
            event_loop.handle(),
            PlatformWindowOptions {
                title: "Client-sized surface regression",
                inner_size: Some((320, 240)),
                minimum_inner_size: (0, 0),
                position: Some((-10_000, -10_000)),
                resizable: true,
                transparent: false,
                custom_title_bar,
                always_on_top: false,
            },
        )
        .unwrap();
        let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
            panic!("expected the native Win32 surface handle");
        };
        // The client itself owns presentation; no monitor-sized child can outlive a shrink.
        assert_eq!(handle.hwnd.get(), window.hwnd().0 as isize);
        assert!(unsafe { GetWindow(window.hwnd(), GW_CHILD) }.is_err());
        assert!(!unsafe { IsWindowVisible(window.hwnd()) }.as_bool());
        for size in [(640, 480), (320, 240), (960, 720), (320, 240)] {
            assert_eq!(
                window.request_inner_size(size).unwrap(),
                super::NativeResize::Applied(size)
            );
            assert_eq!(window.raw_physical_size().unwrap(), size);
        }
        if custom_title_bar {
            assert_eq!(
                unsafe {
                    SendMessageW(
                        window.hwnd(),
                        windows::Win32::UI::WindowsAndMessaging::WM_NCHITTEST,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    )
                }
                .0,
                windows::Win32::UI::WindowsAndMessaging::HTCLIENT as isize
            );
        }
    }
}

#[test]
fn display_change_invalidates_the_native_monitor_cache_without_resizing() {
    use super::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow, query_monitor_refresh_rate};
    use std::sync::atomic::Ordering;
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Display refresh regression",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: Some((-10_000, -10_000)),
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    let monitor = unsafe { MonitorFromWindow(window.hwnd, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    let actual = query_monitor_refresh_rate(monitor).unwrap();
    let generation = window.dispatch.display_generation.load(Ordering::Relaxed);
    window
        .refresh_rate
        .lock()
        .unwrap()
        .get_or_query(monitor, generation, |_| Ok(actual + 17.0))
        .unwrap();
    assert_eq!(window.refresh_rate_hz().unwrap(), actual + 17.0);
    unsafe {
        SendMessageW(
            window.hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_DISPLAYCHANGE,
            None,
            None,
        );
    }
    assert_eq!(
        window.dispatch.display_generation.load(Ordering::Relaxed),
        generation + 1
    );
    assert_eq!(window.refresh_rate_hz().unwrap(), actual);
}

#[test]
fn native_window_titles_preserve_utf16_and_reject_embedded_terminators() {
    assert_eq!(wide_null("A🦀").unwrap(), [65, 0xd83e, 0xdd80, 0]);
    assert_eq!(wide_null("").unwrap(), [0]);
    for title in ["\0", "A\0B", "tail\0"] {
        assert!(
            wide_null(title).is_err(),
            "native titles must not be silently truncated"
        );
    }
}

#[test]
fn native_window_class_registration_is_thread_safe() {
    let threads = (0..8)
        .map(|_| std::thread::spawn(register_window_class))
        .collect::<Vec<_>>();
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
}

#[test]
fn programmatic_resize_respects_each_configured_inner_minimum() {
    assert_eq!(constrain_inner_size((520, 760), (720, 0)), (720, 760));
    assert_eq!(constrain_inner_size((900, 360), (720, 480)), (900, 480));
    assert_eq!(constrain_inner_size((320, 240), (0, 0)), (320, 240));
}

#[test]
fn native_tracking_query_exposes_the_configured_inner_width_minimum() {
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "minimum tracking regression",
            inner_size: Some((900, 600)),
            minimum_inner_size: (720, 0),
            position: Some((-10_000, -10_000)),
            resizable: true,
            transparent: false,
            custom_title_bar: true,
            always_on_top: false,
        },
    )
    .unwrap();
    let expected_outer_width = super::adjusted_outer_size(window.hwnd(), (720, 1))
        .unwrap()
        .0;
    let mut info = MINMAXINFO::default();

    unsafe {
        SendMessageW(
            window.hwnd(),
            WM_GETMINMAXINFO,
            Some(WPARAM(0)),
            Some(LPARAM((&raw mut info).cast::<()>() as isize)),
        );
    }

    assert!(
        info.ptMinTrackSize.x >= expected_outer_width,
        "WM_GETMINMAXINFO did not preserve the configured client minimum: info={info:?}, expected_outer_width={expected_outer_width}"
    );
}

#[test]
fn native_drag_message_packs_signed_screen_coordinates() {
    assert_eq!(pack_point(POINT { x: -10, y: -20 }) as u32, 0xffecfff6);
}

#[test]
fn native_redraw_intervals_round_up_within_the_actual_user32_timer_range() {
    let now = Instant::now();
    use windows::Win32::UI::WindowsAndMessaging::{USER_TIMER_MAXIMUM, USER_TIMER_MINIMUM};
    for micros in [0, 1, 1_001, 10_000] {
        assert_eq!(
            redraw_timer_delay_ms(now + Duration::from_micros(micros), now),
            USER_TIMER_MINIMUM
        );
    }
    assert_eq!(
        redraw_timer_delay_ms(now + Duration::from_micros(11_001), now),
        12
    );
    assert_eq!(
        redraw_timer_delay_ms(
            now + Duration::from_millis(u64::from(USER_TIMER_MAXIMUM) + 1),
            now
        ),
        USER_TIMER_MAXIMUM
    );
    let long = now + Duration::from_millis(u64::from(USER_TIMER_MAXIMUM) + 1_234);
    let intermediate = now + Duration::from_millis(u64::from(USER_TIMER_MAXIMUM));
    assert_eq!(redraw_timer_delay_ms(long, intermediate), 1_234);
}

#[test]
fn user_events_wake_the_active_native_size_move_window() {
    let event_loop = NativeEventLoop::<u8>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "modal wake regression",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: Some((-10_000, -10_000)),
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    window.dispatch.set_native_size_move(window.hwnd, true);

    event_loop.create_proxy().send_event(7).unwrap();
    let mut message = MSG::default();
    let window_woken = unsafe {
        PeekMessageW(
            &mut message,
            Some(window.hwnd),
            WM_GFX_UI_MODAL_WAKE,
            WM_GFX_UI_MODAL_WAKE,
            PM_REMOVE,
        )
    }
    .as_bool();
    let mut modal_wake_seen = false;
    modal_event_dispatch::with_dispatcher(
        &mut |event| {
            modal_wake_seen = matches!(event.event, PlatformEvent::ModalLoopWake(_));
        },
        || unsafe {
            DispatchMessageW(&message);
        },
    );
    while unsafe {
        PeekMessageW(
            &mut message,
            None,
            WM_GFX_UI_MODAL_WAKE,
            WM_GFX_UI_MODAL_WAKE,
            PM_REMOVE,
        )
    }
    .as_bool()
    {}

    assert!(
        window_woken,
        "thread-only wake messages are not dispatched by DefWindowProc's modal resize loop"
    );
    assert!(modal_wake_seen);
    assert_eq!(event_loop.try_user_event(), Some(7));
    window.dispatch.set_native_size_move(window.hwnd, false);

    unsafe {
        PostMessageW(
            Some(window.hwnd),
            WM_GFX_UI_MODAL_WAKE,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(0),
        )
        .unwrap();
    }
    assert!(
        unsafe {
            PeekMessageW(
                &mut message,
                Some(window.hwnd),
                WM_GFX_UI_MODAL_WAKE,
                WM_GFX_UI_MODAL_WAKE,
                PM_REMOVE,
            )
        }
        .as_bool()
    );
    modal_wake_seen = false;
    modal_event_dispatch::with_dispatcher(
        &mut |event| {
            modal_wake_seen = matches!(event.event, PlatformEvent::ModalLoopWake(_));
        },
        || unsafe {
            DispatchMessageW(&message);
        },
    );
    assert!(
        !modal_wake_seen,
        "a stale modal HWND wake must not bypass normal event-loop fairness after exit"
    );

    event_loop.create_proxy().send_event(8).unwrap();
    assert!(
        !unsafe {
            PeekMessageW(
                &mut message,
                Some(window.hwnd),
                WM_GFX_UI_MODAL_WAKE,
                WM_GFX_UI_MODAL_WAKE,
                PM_REMOVE,
            )
        }
        .as_bool(),
        "normal event delivery must retain the thread-only fast path"
    );
    assert_eq!(event_loop.try_user_event(), Some(8));
    while unsafe {
        PeekMessageW(
            &mut message,
            None,
            WM_GFX_UI_WAKE,
            WM_GFX_UI_WAKE,
            PM_REMOVE,
        )
    }
    .as_bool()
    {}
}

#[test]
fn modal_deadline_is_one_shot_and_cancelled_when_native_size_move_exits() {
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "modal deadline regression",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: Some((-10_000, -10_000)),
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    let mut message = MSG::default();
    window.dispatch.set_native_size_move(window.hwnd, true);

    assert!(
        event_loop
            .handle()
            .schedule_modal_wake(Some(Instant::now() + Duration::from_millis(2)))
            .unwrap()
    );
    std::thread::sleep(Duration::from_millis(20));
    assert!(
        unsafe {
            PeekMessageW(
                &mut message,
                Some(window.hwnd),
                WM_GFX_UI_MODAL_WAKE,
                WM_GFX_UI_MODAL_WAKE,
                PM_REMOVE,
            )
        }
        .as_bool(),
        "the high-resolution worker must post its one-shot HWND wake"
    );
    assert!(
        !unsafe {
            PeekMessageW(
                &mut message,
                Some(window.hwnd),
                WM_GFX_UI_MODAL_WAKE,
                WM_GFX_UI_MODAL_WAKE,
                PM_REMOVE,
            )
        }
        .as_bool(),
        "a deadline must produce exactly one wake"
    );

    assert!(
        event_loop
            .handle()
            .schedule_modal_wake(Some(Instant::now() + Duration::from_millis(8)))
            .unwrap()
    );
    window.dispatch.set_native_size_move(window.hwnd, false);
    std::thread::sleep(Duration::from_millis(20));
    assert!(
        !unsafe {
            PeekMessageW(
                &mut message,
                Some(window.hwnd),
                WM_GFX_UI_MODAL_WAKE,
                WM_GFX_UI_MODAL_WAKE,
                PM_REMOVE,
            )
        }
        .as_bool(),
        "leaving native size/move must cancel the pending deadline"
    );
    assert!(
        !event_loop
            .handle()
            .schedule_modal_wake(Some(Instant::now()))
            .unwrap()
    );
}

#[test]
fn native_paint_consumes_the_latest_framework_epoch_once() {
    use super::super::native_paint::acknowledged_request;
    let pending = AtomicU64::new(0);

    assert_eq!(acknowledged_request(&pending, Ok(())).unwrap(), None);
    assert!(mark_redraw_requested(&pending, 1));
    assert!(!mark_redraw_requested(&pending, 2));
    assert_eq!(
        acknowledged_request(&pending, Ok(()))
            .unwrap()
            .map(std::num::NonZeroU64::get),
        Some(2)
    );
    assert_eq!(acknowledged_request(&pending, Ok(())).unwrap(), None);
}

#[test]
fn newer_redraw_request_survives_an_older_frame_completion() {
    use super::super::native_paint::acknowledged_request;
    let pending = AtomicU64::new(0);

    assert!(mark_redraw_requested(&pending, 1));
    assert!(!mark_redraw_requested(&pending, 2));
    assert!(!complete_redraw_request(&pending, 1));
    assert_eq!(
        acknowledged_request(&pending, Ok(()))
            .unwrap()
            .map(std::num::NonZeroU64::get),
        Some(2)
    );
    assert_eq!(next_redraw_epoch(u64::MAX), 1);
}

#[test]
fn unspecified_inner_size_delegates_initial_extent_to_windows() {
    assert_eq!(
        creation_outer_extent(None, WINDOW_STYLE(0), WINDOW_EX_STYLE(0)).unwrap(),
        (CW_USEDEFAULT, CW_USEDEFAULT)
    );
}

#[test]
fn custom_title_bar_starts_from_the_native_frame_expected_by_its_subclass() {
    let (style, _) = top_level_styles(true, false, false);
    assert_ne!(style.0 & WS_CAPTION.0, 0);
    assert_ne!(style.0 & WS_SYSMENU.0, 0);
    assert_ne!(style.0 & WS_MAXIMIZEBOX.0, 0);
    assert_ne!(style.0 & WS_THICKFRAME.0, 0);
}

// Native caption delegation, rather than ShowWindow-based toggling, preserves Windows'
// maximize/restore behavior and its WS_MAXIMIZEBOX restriction for fixed windows.
#[test]
fn custom_caption_double_click_maximizes_and_restores_only_resizable_windows() {
    let event_loop = NativeEventLoop::<()>::new().unwrap();
    for resizable in [false, true] {
        let window = PlatformWindow::create(
            event_loop.handle(),
            PlatformWindowOptions {
                title: "Caption double-click regression",
                inner_size: Some((480, 320)),
                minimum_inner_size: (0, 0),
                position: None,
                resizable,
                transparent: false,
                custom_title_bar: true,
                always_on_top: false,
            },
        )
        .unwrap();
        crate::window::title_bar::hide_title_bar(&window).unwrap();
        assert!(!window.is_maximized().unwrap());
        window.drag_window(true).unwrap();
        assert_eq!(window.is_maximized().unwrap(), resizable);
        window.drag_window(true).unwrap();
        assert!(!window.is_maximized().unwrap());
    }
}

#[test]
fn fixed_custom_title_bar_does_not_advertise_resize_or_maximize() {
    let (style, _) = top_level_styles(false, false, false);
    assert_eq!(style.0 & WS_MAXIMIZEBOX.0, 0);
    assert_eq!(style.0 & WS_THICKFRAME.0, 0);
}

#[test]
fn ordinary_transparent_window_keeps_the_no_redirection_fast_path() {
    let (_, ex_style) = top_level_styles(true, true, false);
    assert_ne!(ex_style.0 & WS_EX_NOREDIRECTIONBITMAP.0, 0);
}

#[cfg(feature = "dx12")]
#[test]
fn opaque_dx12_window_uses_direct_composition_without_a_redirection_bitmap() {
    let (_, ex_style) = top_level_styles(true, false, false);
    assert_ne!(ex_style.0 & WS_EX_NOREDIRECTIONBITMAP.0, 0);
}

#[test]
fn always_on_top_window_requests_the_native_topmost_style() {
    let (_, ordinary) = top_level_styles(true, false, false);
    let (_, topmost) = top_level_styles(true, false, true);

    assert_eq!(ordinary.0 & WS_EX_TOPMOST.0, 0);
    assert_ne!(topmost.0 & WS_EX_TOPMOST.0, 0);
}
