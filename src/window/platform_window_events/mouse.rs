//! Translate Win32 pointer and wheel messages.

use crate::{
    input::{ElementState, MouseButton},
    interaction::PointerDevice,
    window::platform_event::PlatformEvent,
};
use windows::Win32::{
    Foundation::{HWND, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MK_XBUTTON1, MK_XBUTTON2},
    UI::{
        Input::{
            GetCurrentInputMessageSource, IMDT_PEN, IMDT_TOUCH, IMDT_UNAVAILABLE,
            INPUT_MESSAGE_DEVICE_TYPE, INPUT_MESSAGE_SOURCE,
            KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
        },
        WindowsAndMessaging::{
            GetCursorPos, GetMessageExtraInfo, WHEEL_DELTA, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
            WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
            WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN,
            WM_XBUTTONUP, XBUTTON1, XBUTTON2,
        },
    },
};

pub(super) fn message_device() -> PointerDevice {
    promoted_pointer_device(unsafe { GetMessageExtraInfo() }.0)
}

pub(super) fn motion_device() -> Option<PointerDevice> {
    let extra = unsafe { GetMessageExtraInfo() }.0;
    let mut source = INPUT_MESSAGE_SOURCE::default();
    // Windows can publish a source-less WM_MOUSEMOVE at the final touch position after
    // the promoted mouse-up. Compare the actual device before falling back to the last
    // positional source. A second identification path also covers legacy promotion.
    unsafe { GetCurrentInputMessageSource(&mut source) }.ok();
    decode_motion_device(extra, source.deviceType)
}

fn decode_motion_device(extra: isize, native: INPUT_MESSAGE_DEVICE_TYPE) -> Option<PointerDevice> {
    match (promoted_pointer_device(extra), native) {
        (PointerDevice::Mouse, IMDT_UNAVAILABLE) => None,
        (PointerDevice::Mouse, IMDT_TOUCH) => Some(PointerDevice::Touch),
        (PointerDevice::Mouse, IMDT_PEN) => Some(PointerDevice::Pen),
        (device, _) => Some(device),
    }
}

fn promoted_pointer_device(extra: isize) -> PointerDevice {
    // Windows promotes the primary digitizer contact to mouse messages. Tag the
    // original contact here, while its native message metadata is still available.
    let extra = extra as u32;
    if extra & 0xffff_ff00 != 0xff51_5700 {
        return PointerDevice::Mouse;
    }
    if extra & 0x80 != 0 {
        PointerDevice::Touch
    } else {
        PointerDevice::Pen
    }
}

pub(super) fn wheel_input(message: u32, wparam: WPARAM) -> PlatformEvent {
    let delta = f32::from(super::signed_high_word(wparam.0 as isize)) / WHEEL_DELTA as f32;
    let (delta_x, delta_y) = if message == WM_MOUSEHWHEEL {
        // Win32 reports positive right tilt. Scene deltas describe content displacement,
        // which moves left when the horizontal scroll position increases.
        (-delta, 0.)
    } else {
        (0., delta)
    };
    PlatformEvent::MouseWheel { delta_x, delta_y }
}

pub(super) fn track_leave(hwnd: HWND) -> windows::core::Result<()> {
    let mut tracking = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        ..Default::default()
    };
    unsafe { TrackMouseEvent(&mut tracking) }
}

pub(super) fn current_client_position(hwnd: HWND) -> anyhow::Result<(f64, f64)> {
    let mut point = POINT::default();
    unsafe {
        GetCursorPos(&mut point)?;
    }
    // ScreenToClient promises BOOL failure, not an extended last-error code.
    anyhow::ensure!(
        unsafe { ScreenToClient(hwnd, &mut point) }.as_bool(),
        "converting native pointer to client coordinates failed"
    );
    Ok((f64::from(point.x), f64::from(point.y)))
}

pub(super) struct MouseButtonInput {
    pub(super) state: ElementState,
    pub(super) button: MouseButton,
    pub(super) result: LRESULT,
    pub(super) button_mask: u32,
    pub(super) double_click: bool,
}

pub(super) fn mouse_button_input(message: u32, wparam: WPARAM) -> Option<MouseButtonInput> {
    // A class registered with CS_DBLCLKS receives WM_*BUTTONDBLCLK instead of the second
    // WM_*BUTTONDOWN. Treating it as another press preserves two complete button transactions;
    // double-click-aware controls can still recognize the pair at a higher semantic layer.
    // Decode state and button together; a second message match needed an impossible catch-all.
    let (state, button, result, button_mask) = match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            (ElementState::Pressed, MouseButton::Left, 0, MK_LBUTTON.0)
        }
        WM_LBUTTONUP => (ElementState::Released, MouseButton::Left, 0, MK_LBUTTON.0),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => {
            (ElementState::Pressed, MouseButton::Right, 0, MK_RBUTTON.0)
        }
        WM_RBUTTONUP => (ElementState::Released, MouseButton::Right, 0, MK_RBUTTON.0),
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => {
            (ElementState::Pressed, MouseButton::Middle, 0, MK_MBUTTON.0)
        }
        WM_MBUTTONUP => (ElementState::Released, MouseButton::Middle, 0, MK_MBUTTON.0),
        WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK => {
            let (button, button_mask) = match (wparam.0 >> 16) as u16 {
                XBUTTON1 => (MouseButton::Back, MK_XBUTTON1.0),
                XBUTTON2 => (MouseButton::Forward, MK_XBUTTON2.0),
                _ => return None,
            };
            let state = if message == WM_XBUTTONUP {
                ElementState::Released
            } else {
                ElementState::Pressed
            };
            // Win32 requires TRUE for a processed XBUTTON message. Returning the reply with
            // the decoded event fixes the native acknowledgement, rather than calling the
            // default procedure after gfx_ui has already dispatched the same input.
            (state, button, 1, button_mask)
        }
        _ => return None,
    };
    Some(MouseButtonInput {
        state,
        button,
        result: LRESULT(result),
        button_mask,
        double_click: matches!(
            message,
            WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_XBUTTONDBLCLK
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::WM_SIZE;

    #[test]
    fn promoted_pointer_messages_distinguish_touch_pen_and_mouse() {
        for (extra, expected) in [
            (0, PointerDevice::Mouse),
            (0x80, PointerDevice::Mouse),
            (0xff51_5703_u32 as i32 as isize, PointerDevice::Pen),
            (0xff51_5784_u32 as i32 as isize, PointerDevice::Touch),
        ] {
            assert_eq!(promoted_pointer_device(extra), expected);
        }
    }

    #[test]
    fn a_source_less_motion_does_not_override_a_promoted_touch() {
        use windows::Win32::UI::Input::{IMDT_MOUSE, IMDT_TOUCHPAD};
        assert_eq!(decode_motion_device(0, IMDT_UNAVAILABLE), None);
        assert_eq!(
            decode_motion_device(0xff51_5784_u32 as i32 as isize, IMDT_UNAVAILABLE),
            Some(PointerDevice::Touch)
        );
        for (native, expected) in [
            (IMDT_TOUCH, PointerDevice::Touch),
            (IMDT_PEN, PointerDevice::Pen),
            (IMDT_MOUSE, PointerDevice::Mouse),
            (IMDT_TOUCHPAD, PointerDevice::Mouse),
        ] {
            assert_eq!(decode_motion_device(0, native), Some(expected));
        }
    }

    #[test]
    fn win32_wheel_messages_report_content_displacement_on_each_axis() {
        use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL;
        for (message, rotation, expected) in [
            (WM_MOUSEHWHEEL, 120_i16, (-1., 0.)),
            (WM_MOUSEHWHEEL, -60, (0.5, 0.)),
            (WM_MOUSEWHEEL, 120, (0., 1.)),
            (WM_MOUSEWHEEL, -60, (0., -0.5)),
        ] {
            let encoded = WPARAM((usize::from(rotation as u16) << 16) | 4);
            let PlatformEvent::MouseWheel { delta_x, delta_y } = wheel_input(message, encoded)
            else {
                panic!("a native wheel message must produce a wheel event");
            };
            assert_eq!((delta_x, delta_y), expected);
        }
    }

    fn state_and_button(message: u32, wparam: WPARAM) -> Option<(ElementState, MouseButton)> {
        mouse_button_input(message, wparam).map(|input| (input.state, input.button))
    }

    #[test]
    fn double_click_message_starts_a_second_pointer_press() {
        assert_eq!(
            [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP,]
                .map(|message| state_and_button(message, WPARAM(0))),
            [
                Some((ElementState::Pressed, MouseButton::Left)),
                Some((ElementState::Released, MouseButton::Left)),
                Some((ElementState::Pressed, MouseButton::Left)),
                Some((ElementState::Released, MouseButton::Left)),
            ]
        );
    }

    // Regression: decoding the second press as Pressed is necessary for controls, but chrome
    // also needs its native double-click identity after the queued UI hit test selects a drag region.
    #[test]
    fn native_double_click_identity_survives_button_decoding() {
        let sequence = [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP];
        assert_eq!(
            sequence.map(|message| mouse_button_input(message, WPARAM(0)).unwrap().double_click),
            [false, false, true, false]
        );
        for message in [WM_RBUTTONDBLCLK, WM_MBUTTONDBLCLK] {
            assert!(mouse_button_input(message, WPARAM(0)).unwrap().double_click);
        }
        assert!(
            mouse_button_input(WM_XBUTTONDBLCLK, WPARAM(usize::from(XBUTTON1) << 16))
                .unwrap()
                .double_click
        );
    }

    #[test]
    fn native_button_messages_preserve_each_button_and_state() {
        for (button, down, up, double) in [
            (
                MouseButton::Left,
                WM_LBUTTONDOWN,
                WM_LBUTTONUP,
                WM_LBUTTONDBLCLK,
            ),
            (
                MouseButton::Right,
                WM_RBUTTONDOWN,
                WM_RBUTTONUP,
                WM_RBUTTONDBLCLK,
            ),
            (
                MouseButton::Middle,
                WM_MBUTTONDOWN,
                WM_MBUTTONUP,
                WM_MBUTTONDBLCLK,
            ),
        ] {
            assert_eq!(
                state_and_button(down, WPARAM(0)),
                Some((ElementState::Pressed, button))
            );
            assert_eq!(
                state_and_button(up, WPARAM(0)),
                Some((ElementState::Released, button))
            );
            assert_eq!(
                state_and_button(double, WPARAM(0)),
                Some((ElementState::Pressed, button))
            );
        }
        for (native, button) in [
            (XBUTTON1, MouseButton::Back),
            (XBUTTON2, MouseButton::Forward),
        ] {
            let wparam = WPARAM(usize::from(native) << 16);
            assert_eq!(
                state_and_button(WM_XBUTTONDOWN, wparam),
                Some((ElementState::Pressed, button))
            );
            assert_eq!(
                state_and_button(WM_XBUTTONUP, wparam),
                Some((ElementState::Released, button))
            );
            assert_eq!(
                state_and_button(WM_XBUTTONDBLCLK, wparam),
                Some((ElementState::Pressed, button))
            );
        }
        assert_eq!(state_and_button(WM_SIZE, WPARAM(0)), None);
        for invalid in [0, 3, u16::MAX] {
            for message in [WM_XBUTTONDOWN, WM_XBUTTONUP, WM_XBUTTONDBLCLK] {
                assert_eq!(
                    state_and_button(message, WPARAM(usize::from(invalid) << 16)),
                    None
                );
            }
        }
    }

    // Regression: consuming an XBUTTON event must acknowledge it, rather than delegating
    // the already dispatched event to DefWindowProc and losing the handled result.
    #[test]
    fn processed_side_button_messages_return_true() {
        for native in [XBUTTON1, XBUTTON2] {
            for message in [WM_XBUTTONDOWN, WM_XBUTTONUP, WM_XBUTTONDBLCLK] {
                let input = mouse_button_input(message, WPARAM(usize::from(native) << 16)).unwrap();
                assert_eq!(input.result, LRESULT(1));
            }
        }
        for message in [
            WM_LBUTTONDOWN,
            WM_LBUTTONUP,
            WM_LBUTTONDBLCLK,
            WM_RBUTTONDOWN,
            WM_RBUTTONUP,
            WM_RBUTTONDBLCLK,
            WM_MBUTTONDOWN,
            WM_MBUTTONUP,
            WM_MBUTTONDBLCLK,
        ] {
            assert_eq!(
                mouse_button_input(message, WPARAM(0)).unwrap().result,
                LRESULT(0)
            );
        }
    }
}
