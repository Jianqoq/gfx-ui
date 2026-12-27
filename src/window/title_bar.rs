//! Custom title-bar native geometry; failures return through the owning window's event channel.
use super::{platform_window::PlatformWindow, platform_window_events::dispatch_for};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::{
            GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTERROR, HTLEFT, HTRIGHT, HTTOP,
            HTTOPLEFT, HTTOPRIGHT, IsZoomed, NCCALCSIZE_PARAMS, SWP_FRAMECHANGED, SWP_NOMOVE,
            SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WM_NCCALCSIZE, WM_NCHITTEST,
        },
    },
};

const RESIZE_BORDER: i64 = 8;

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match unsafe { subclass_message(hwnd, message, wparam, lparam) } {
        Ok(result) => result,
        Err(error) => {
            if let Some(dispatch) = unsafe { dispatch_for(hwnd) } {
                dispatch.report_failure(error);
            }
            // Native callbacks cannot return Result or unwind. Report the failure, and return
            // the protocol's error result without applying zero-initialized query output.
            LRESULT(if message == WM_NCHITTEST {
                HTERROR as isize
            } else {
                0
            })
        }
    }
}

unsafe fn subclass_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> anyhow::Result<LRESULT> {
    match message {
        WM_NCCALCSIZE if wparam.0 != 0 => unsafe {
            let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            let new_top = params.rgrc[0].top;
            let result = DefSubclassProc(hwnd, message, wparam, lparam);
            let top = if IsZoomed(hwnd).as_bool() {
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                    return Err(anyhow::Error::new(windows::core::Error::from_thread())
                        .context("reading maximized title-bar monitor bounds"));
                }
                info.rcWork.top
            } else {
                new_top
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("title-bar top exceeds native coordinates"))?
            };
            let client = &mut params.rgrc[0];
            // Minimize can collapse the native client. Keep the inset from inverting it
            // before WM_SIZE reads the resulting extent.
            client.top = top.min(client.bottom);
            Ok(result)
        },
        WM_NCHITTEST => {
            let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
            let x = i64::from((lparam.0 & 0xffff) as i16);
            let y = i64::from(((lparam.0 >> 16) & 0xffff) as i16);
            let mut rect = RECT::default();
            unsafe { GetWindowRect(hwnd, &mut rect)? };
            let top = y < i64::from(rect.top) + RESIZE_BORDER;
            let bottom = y >= i64::from(rect.bottom) - RESIZE_BORDER;
            let left = x < i64::from(rect.left) + RESIZE_BORDER;
            let right = x >= i64::from(rect.right) - RESIZE_BORDER;
            Ok(match (top, bottom, left, right) {
                (true, _, true, _) => LRESULT(HTTOPLEFT as _),
                (true, _, _, true) => LRESULT(HTTOPRIGHT as _),
                (true, _, _, _) => LRESULT(HTTOP as _),
                (_, true, true, _) => LRESULT(HTBOTTOMLEFT as _),
                (_, true, _, true) => LRESULT(HTBOTTOMRIGHT as _),
                (_, true, _, _) => LRESULT(HTBOTTOM as _),
                (_, _, true, _) => LRESULT(HTLEFT as _),
                (_, _, _, true) => LRESULT(HTRIGHT as _),
                _ => result,
            })
        }
        _ => Ok(unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }),
    }
}

pub(crate) fn hide_title_bar(window: &PlatformWindow) -> anyhow::Result<()> {
    let hwnd = window.hwnd();
    unsafe {
        if !SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0).as_bool() {
            return Err(anyhow::Error::new(windows::core::Error::from_thread())
                .context("installing native title-bar subclass"));
        }
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_stays_empty_when_minimized_and_publishes_a_frame_on_restore() {
        use crate::window::{
            platform_event::PlatformEvent, platform_event_loop::NativeEventLoop,
            platform_window::PlatformWindowOptions,
        };

        let events = NativeEventLoop::<()>::new().unwrap();
        let window = PlatformWindow::create(
            events.handle(),
            PlatformWindowOptions {
                title: "Custom title-bar minimize regression",
                inner_size: Some((320, 240)),
                minimum_inner_size: (0, 0),
                position: None,
                resizable: true,
                transparent: false,
                custom_title_bar: true,
                always_on_top: false,
            },
        )
        .unwrap();
        hide_title_bar(&window).unwrap();
        let drain = || {
            std::iter::from_fn(|| events.try_window_event())
                .map(|event| match event.event {
                    PlatformEvent::NativeFailure(error) => panic!("native window failed: {error}"),
                    event => event,
                })
                .collect::<Vec<_>>()
        };
        window.show().unwrap();
        window.set_maximized(true).unwrap();
        let maximized = window.raw_physical_size().unwrap();
        drain();

        for _ in 0..2 {
            window.set_minimized(true).unwrap();
            let resize_events = drain();
            assert!(
                !resize_events
                    .iter()
                    .any(|event| matches!(event, PlatformEvent::Resized { .. }))
            );
            let (width, height) = window.raw_physical_size().unwrap();
            assert!(width == 0 || height == 0);

            window.set_minimized(false).unwrap();
            let restored = drain();
            assert_eq!(window.raw_physical_size().unwrap(), maximized);
            assert!(restored.iter().any(|event| matches!(event, PlatformEvent::Resized { width, height } if (*width, *height) == maximized)));
            assert!(
                restored
                    .iter()
                    .any(|event| matches!(event, PlatformEvent::RedrawRequested(_)))
            );
        }
    }

    #[test]
    fn failed_hit_test_query_does_not_treat_a_zero_rect_as_window_geometry() {
        assert!(
            unsafe {
                subclass_message(
                    HWND(std::ptr::null_mut()),
                    WM_NCHITTEST,
                    WPARAM(0),
                    LPARAM(0),
                )
            }
            .is_err()
        );
    }
}
