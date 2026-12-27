//! Win32 message translation for the native window.

mod mouse;
mod touch;
use std::sync::Arc;

use crate::{
    input::{
        ElementState, Ime, Key, KeyCode, KeyLocation, ModifiersState, NamedKey, NativeKey,
        NativeKeyCode, PhysicalKey,
    },
    interaction::keyboard::input::KeyInput,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{BeginPaint, EndPaint, GetUpdateRect, PAINTSTRUCT, UpdateWindow},
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{
            GetKeyState, GetKeyboardLayout, GetKeyboardState, SetFocus, ToUnicodeEx, VIRTUAL_KEY,
            VK_APPS, VK_BACK, VK_CAPITAL, VK_CLEAR, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
            VK_ESCAPE, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
            VK_MENU, VK_NEXT, VK_NUMLOCK, VK_PAUSE, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT,
            VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_TAB,
            VK_UP,
        },
        WindowsAndMessaging::*,
    },
};

use super::{
    modal_wake::WM_GFX_UI_MODAL_WAKE,
    native_error::native_state,
    platform_event::{ModalWakeReason, PlatformEvent, RedrawSource},
    platform_ime::composition_events,
    platform_window::{REDRAW_TIMER_ID, WindowDispatch, client_size, lifetime, minimum_outer_size},
};

pub(crate) unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        if let Err(error) = unsafe { lifetime::attach_dispatch(hwnd, create.lpCreateParams.cast()) }
        {
            let code = unsafe { windows::Win32::Foundation::GetLastError() };
            log::error!("attaching native window context failed: {error:#}");
            unsafe { windows::Win32::Foundation::SetLastError(code) };
            return LRESULT(0);
        }
        let result = unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        if result.0 == 0
            && let Some(dispatch) = unsafe { dispatch_for(hwnd) }
            && let Err(error) = lifetime::detach_dispatch(hwnd, &dispatch)
        {
            log::error!("retiring rejected native window context failed: {error:#}");
        }
        return result;
    }
    let dispatch_owner = unsafe { dispatch_for(hwnd) };
    let dispatch = dispatch_owner.as_deref();
    let send = |event| {
        if let Some(dispatch) = dispatch {
            dispatch.send(event);
        }
    };
    if let Some(mouse::MouseButtonInput {
        state,
        button,
        result,
        button_mask,
        double_click,
    }) = mouse::mouse_button_input(message, wparam)
        && let Some(dispatch) = dispatch
    {
        let device = mouse::message_device();
        match state {
            ElementState::Pressed => {
                unsafe {
                    let _ = SetForegroundWindow(hwnd);
                    let _ = SetFocus(Some(hwnd));
                }
                if let Err(error) = dispatch.pointer_capture.press(hwnd, button_mask) {
                    dispatch.report_failure(error);
                    return result;
                }
            }
            ElementState::Released => {
                if let Err(error) = dispatch
                    .pointer_capture
                    .release(hwnd, button_mask, wparam.0)
                {
                    dispatch.report_failure(error);
                }
            }
        }
        let (x, y) = client_pointer_position(lparam);
        send(PlatformEvent::MouseInput {
            state,
            button,
            device,
            x,
            y,
            double_click,
        });
        return result;
    }

    match message {
        super::platform_native_resize::WM_GFX_UI_BEGIN_RESIZE => {
            if let Some(dispatch) = dispatch {
                super::platform_native_resize::begin(hwnd, dispatch, wparam, lparam);
            }
            return LRESULT(0);
        }
        super::platform_native_resize::WM_GFX_UI_DRIVE_RESIZE => {
            if let Some(dispatch) = dispatch {
                super::platform_native_resize::drive(hwnd, dispatch, wparam, lparam);
            }
            return LRESULT(0);
        }
        lifetime::WM_GFX_UI_DESTROY_WINDOW => {
            if let Some(dispatch) = dispatch
                && let Err(error) = lifetime::destroy_if_current(hwnd, dispatch, wparam, lparam)
            {
                log::error!("{error:#}");
                dispatch.report_failure(error);
            }
            return LRESULT(0);
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERCAPTURECHANGED => {
            if dispatch.is_some()
                && let Err(error) = touch::decode(hwnd, message, wparam, lparam, &send)
            {
                send(PlatformEvent::NativeFailure(error.into()));
            }
            // Raw observation is separate from Win32's compatibility click. DefWindowProc
            // still produces the ordinary mouse transaction for unclaimed touches.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        WM_CAPTURECHANGED => {
            if dispatch.is_some_and(|dispatch| dispatch.pointer_capture.lost()) {
                send(PlatformEvent::PointerCaptureLost);
            }
            return LRESULT(0);
        }
        WM_GETOBJECT => {
            if let Some(accessibility) = dispatch.and_then(|dispatch| dispatch.accessibility.get())
            {
                match accessibility.handle_wm_getobject(wparam, lparam) {
                    Ok(Some(result)) => return result,
                    Ok(None) => {}
                    Err(error) => {
                        send(PlatformEvent::NativeFailure(error.into()));
                        return LRESULT(0);
                    }
                }
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if let Some(accessibility) = dispatch.and_then(|dispatch| dispatch.accessibility.get())
                && let Err(error) = accessibility.update_window_focus(message == WM_SETFOCUS)
            {
                send(PlatformEvent::NativeFailure(error.into()));
            }
            send(PlatformEvent::WindowFocused(message == WM_SETFOCUS));
        }
        WM_GETMINMAXINFO => {
            // DefWindowProc owns the platform baseline. Raise only configured dimensions so a
            // width-only application minimum cannot accidentally weaken Windows' height limit.
            let result = unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            if let Some(dispatch) = dispatch {
                match minimum_outer_size(hwnd, dispatch.minimum_inner_size) {
                    Ok(Some(minimum)) => {
                        let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                        apply_minimum_track_size(info, minimum);
                    }
                    Ok(None) => {}
                    Err(error) => dispatch.report_failure(error),
                }
            }
            return result;
        }
        WM_ENTERMENULOOP | WM_EXITMENULOOP => {
            if let Some(accessibility) = dispatch.and_then(|dispatch| dispatch.accessibility.get())
                && let Err(error) = accessibility.update_window_focus(message == WM_EXITMENULOOP)
            {
                send(PlatformEvent::NativeFailure(error.into()));
            }
        }
        WM_NCHITTEST if dispatch.is_some_and(|dispatch| dispatch.custom_title_bar) => {
            // title_bar's outer subclass calls into this procedure first, then replaces only its
            // 8px resize edges. Returning HTCLIENT here prevents DefWindowProc from resurrecting
            // the invisible native min/max/close button hit regions over client-drawn controls.
            return LRESULT(HTCLIENT as isize);
        }
        WM_NCLBUTTONDOWN if wparam.0 as u32 == HTCAPTION => {
            // DefWindowProc enters a native modal move loop. A dummy client move prevents its
            // initial half-second idle pause while retaining native Aero Snap behavior.
            if let Err(error) =
                unsafe { PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), LPARAM(0)) }
            {
                send(PlatformEvent::NativeFailure(
                    anyhow::Error::new(error)
                        .context("posting native move-loop pointer wake")
                        .into(),
                ));
            }
        }
        WM_ENTERSIZEMOVE | WM_EXITSIZEMOVE => {
            if let Some(dispatch) = dispatch {
                // Keep Windows' native sizing transaction. The surrounding modal dispatcher
                // renders nested WM_SIZE events synchronously, preserving DWM's resize semantics
                // without the old SetWindowPos-per-mouse-move emulation.
                dispatch.set_native_size_move(hwnd, message == WM_ENTERSIZEMOVE);
                if message == WM_ENTERSIZEMOVE {
                    super::platform_native_resize::entered(hwnd, dispatch);
                }
                if let Some(accessibility) = dispatch.accessibility.get()
                    && let Err(error) =
                        accessibility.update_window_focus(message == WM_EXITSIZEMOVE)
                {
                    send(PlatformEvent::NativeFailure(error.into()));
                }
            }
        }
        WM_CLOSE => {
            send(PlatformEvent::CloseRequested);
            return LRESULT(0);
        }
        WM_DESTROY => {
            // Native destruction can precede the last Rust owner's Drop. Retire queued sizing
            // now; active sizing retains pointer cleanup ownership until its native call returns.
            if let Some(dispatch) = dispatch {
                super::platform_native_resize::destroyed(hwnd, dispatch);
                dispatch.retire_redraw_deadline();
                dispatch.set_native_size_move(hwnd, false);
            }
            send(PlatformEvent::Destroyed);
        }
        WM_SIZE => {
            let (width, height) = match client_size(hwnd) {
                Ok(size) => size,
                Err(error) => {
                    send(PlatformEvent::NativeFailure(error.into()));
                    return LRESULT(0);
                }
            };
            if width > 0 && height > 0 {
                send(PlatformEvent::Resized { width, height });
                // Consume existing resize damage through WM_PAINT before presenting. An
                // independent redraw left that region pending and painted every size twice.
                // UpdateWindow is synchronous, so the new viewport still renders before
                // WM_SIZE returns; damage raised during that frame belongs to the next paint.
                if unsafe { GetUpdateRect(hwnd, None, false) }.as_bool() {
                    if !unsafe { UpdateWindow(hwnd) }.as_bool() {
                        send(PlatformEvent::NativeFailure(
                            anyhow::anyhow!("updating native resize damage failed").into(),
                        ));
                    }
                } else {
                    send(PlatformEvent::RedrawRequested(RedrawSource::Native(0)));
                }
            }
        }
        WM_DPICHANGED => {
            // Queue the new scale before SetWindowPos synchronously emits WM_SIZE/WM_MOVE, so the
            // next redraw cannot observe the new pixel extent with the previous monitor scale.
            send(PlatformEvent::ScaleFactorChanged);
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            let applied = (|| -> anyhow::Result<()> {
                let (x, y, width, height) = window_rect_position_and_extent(suggested)?;
                unsafe {
                    SetWindowPos(
                        hwnd,
                        None,
                        x,
                        y,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    )?;
                }
                Ok(())
            })();
            if let Err(error) = applied {
                send(PlatformEvent::NativeFailure(error.into()));
            }
        }
        WM_DISPLAYCHANGE => {
            if let Some(dispatch) = dispatch {
                dispatch.display_changed();
            }
            send(PlatformEvent::DisplayChanged);
        }
        WM_MOVE => {
            send(PlatformEvent::Moved);
        }
        WM_PAINT => {
            let acknowledged = acknowledge_window_paint(hwnd);
            let exposed = acknowledged.as_ref().is_ok_and(|has_damage| *has_damage);
            let acknowledged = acknowledged.map(|_| ());
            let redraw_epoch = match dispatch {
                Some(dispatch) => dispatch.acknowledge_paint(acknowledged),
                None => acknowledged.map(|()| None),
            };
            // A GPU present does not preserve DWM pixels that were outside the desktop. Dragging
            // a maximized custom caption down exposes that strip without a framework epoch. Keep
            // real native damage distinct from stale scheduler wakes; ignoring it left black
            // pixels until an unrelated model update. This fixes paint ownership at its source.
            match redraw_epoch {
                Ok(_) if exposed => {
                    send(PlatformEvent::RedrawRequested(RedrawSource::NativeExposure))
                }
                Ok(Some(epoch)) => send(PlatformEvent::RedrawRequested(RedrawSource::Native(
                    epoch.get(),
                ))),
                Ok(None) => {}
                Err(error) => send(PlatformEvent::NativeFailure(error.into())),
            }
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == REDRAW_TIMER_ID => {
            if let Some(dispatch) = dispatch {
                match dispatch.consume_redraw_deadline(hwnd, std::time::Instant::now()) {
                    Ok(true) => send(PlatformEvent::RedrawRequested(RedrawSource::Native(0))),
                    Ok(false) => {}
                    Err(error) => dispatch.report_failure(error),
                }
            }
            return LRESULT(0);
        }
        WM_GFX_UI_MODAL_WAKE => {
            // A posted wake can outlive WM_EXITSIZEMOVE. The ordinary thread wake already owns
            // delivery after exit, so never let a stale HWND message bypass normal queue fairness.
            if dispatch.is_some_and(WindowDispatch::is_native_size_move) {
                send(PlatformEvent::ModalLoopWake(if wparam.0 == 1 {
                    ModalWakeReason::Deadline
                } else {
                    ModalWakeReason::Application
                }));
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let device = mouse::motion_device();
            if let Some(dispatch) = dispatch
                && !dispatch.tracking_mouse_leave.get()
            {
                match mouse::track_leave(hwnd) {
                    Ok(()) => dispatch.tracking_mouse_leave.set(true),
                    Err(error) => dispatch.report_failure(error.into()),
                }
            }
            let (x, y) = client_pointer_position(lparam);
            send(PlatformEvent::CursorMoved { x, y, device });
        }
        WM_MOUSELEAVE => {
            // Tracking is one-shot. Re-arm after re-entry, and retire hover with the real
            // pointer position; fabricated far-away coordinates also move captured drags.
            if let Some(dispatch) = dispatch {
                dispatch.tracking_mouse_leave.set(false);
            }
            match mouse::current_client_position(hwnd) {
                Ok((x, y)) => send(PlatformEvent::CursorMoved { x, y, device: None }),
                Err(error) => send(PlatformEvent::NativeFailure(error.into())),
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => send(mouse::wheel_input(message, wparam)),
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            send(PlatformEvent::ModifiersChanged(modifiers()));
            match key_input(
                wparam,
                lparam,
                matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN),
            ) {
                Ok(input) => send(PlatformEvent::KeyboardInput(input)),
                Err(error) => send(PlatformEvent::NativeFailure(error.into())),
            }
        }
        WM_CHAR => {
            if let Some(dispatch) = dispatch {
                let character =
                    match native_state(&dispatch.pending_high_surrogate, "UTF-16 decoder") {
                        Ok(mut pending) => decode_utf16_unit(&mut pending, wparam.0 as u16),
                        Err(error) => {
                            dispatch.report_failure(error);
                            return LRESULT(0);
                        }
                    };
                if let Some(ch) = character.filter(|ch| !ch.is_control()) {
                    send(PlatformEvent::KeyboardInput(KeyInput::text(ch.to_string())));
                }
            }
        }
        WM_UNICHAR if wparam.0 == UNICODE_NOCHAR as usize => return LRESULT(1),
        WM_UNICHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32)
                && !ch.is_control()
            {
                send(PlatformEvent::KeyboardInput(KeyInput::text(ch.to_string())));
            }
        }
        WM_IME_STARTCOMPOSITION => {
            send(PlatformEvent::Ime(Ime::Enabled));
            send(PlatformEvent::Ime(Ime::Preedit(String::new(), None)));
            return LRESULT(0);
        }
        WM_IME_COMPOSITION => match composition_events(hwnd, lparam) {
            Ok(Some(events)) if !events.is_empty() => {
                for event in events {
                    send(PlatformEvent::Ime(event));
                }
                return LRESULT(0);
            }
            Ok(_) => {}
            Err(error) => {
                send(PlatformEvent::NativeFailure(error.into()));
                return LRESULT(0);
            }
        },
        WM_IME_ENDCOMPOSITION => {
            send(PlatformEvent::Ime(Ime::Preedit(String::new(), None)));
            send(PlatformEvent::Ime(Ime::Disabled));
            return LRESULT(0);
        }
        WM_SETCURSOR if (lparam.0 as u32 & 0xffff) == HTCLIENT => {
            if let Some(dispatch) = dispatch {
                match native_state(&dispatch.cursor, "cursor") {
                    Ok(cursor) => cursor.apply(),
                    Err(error) => dispatch.report_failure(error),
                }
                return LRESULT(1);
            }
        }
        WM_NCDESTROY => {
            if let Some(dispatch) = dispatch_owner.as_ref()
                && let Err(error) = lifetime::detach_dispatch(hwnd, dispatch)
            {
                log::error!("retiring native window context failed: {error:#}");
                dispatch.report_failure(error);
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn apply_minimum_track_size(info: &mut MINMAXINFO, minimum: (i32, i32)) {
    if minimum.0 > 0 {
        info.ptMinTrackSize.x = info.ptMinTrackSize.x.max(minimum.0);
    }
    if minimum.1 > 0 {
        info.ptMinTrackSize.y = info.ptMinTrackSize.y.max(minimum.1);
    }
}

pub(crate) unsafe fn dispatch_for(hwnd: HWND) -> Option<Arc<WindowDispatch>> {
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowDispatch;
    if pointer.is_null() {
        return None;
    }
    // The HWND owns this raw Arc until WM_NCDESTROY. Retain a separate callback owner before
    // inline dispatch, which can retire the native window while this callback is still active.
    unsafe {
        Arc::increment_strong_count(pointer);
        Some(Arc::from_raw(pointer))
    }
}

fn client_pointer_position(lparam: LPARAM) -> (f64, f64) {
    (
        signed_low_word(lparam.0) as f64,
        signed_high_word(lparam.0) as f64,
    )
}

fn window_rect_position_and_extent(rect: RECT) -> anyhow::Result<(i32, i32, i32, i32)> {
    let width = i32::try_from(i64::from(rect.right) - i64::from(rect.left))?;
    let height = i32::try_from(i64::from(rect.bottom) - i64::from(rect.top))?;
    anyhow::ensure!(
        width > 0 && height > 0,
        "native DPI resize extent must be positive"
    );
    Ok((rect.left, rect.top, width, height))
}

fn key_input(wparam: WPARAM, lparam: LPARAM, pressed: bool) -> anyhow::Result<KeyInput> {
    let vk = VIRTUAL_KEY(wparam.0 as u16);
    let physical_key = physical_key(lparam);
    let logical_key = match named_key(vk) {
        Some(key) => Key::Named(key),
        None => translated_character_key(vk, lparam)?
            .unwrap_or(Key::Unidentified(NativeKey::Windows(vk.0))),
    };
    Ok(KeyInput {
        physical_key,
        logical_key,
        text: None,
        location: key_location(physical_key),
        state: if pressed {
            ElementState::Pressed
        } else {
            ElementState::Released
        },
        repeat: pressed && (lparam.0 & (1 << 30)) != 0,
    })
}

fn named_key(vk: VIRTUAL_KEY) -> Option<NamedKey> {
    let key = match vk {
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => NamedKey::Shift,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => NamedKey::Control,
        VK_MENU | VK_LMENU | VK_RMENU => NamedKey::Alt,
        VK_LWIN | VK_RWIN => NamedKey::Super,
        VK_CAPITAL => NamedKey::CapsLock,
        VK_NUMLOCK => NamedKey::NumLock,
        VK_SCROLL => NamedKey::ScrollLock,
        VK_RETURN => NamedKey::Enter,
        VK_SPACE => NamedKey::Space,
        VK_TAB => NamedKey::Tab,
        VK_BACK => NamedKey::Backspace,
        VK_CLEAR => NamedKey::Clear,
        VK_DELETE => NamedKey::Delete,
        VK_INSERT => NamedKey::Insert,
        VK_ESCAPE => NamedKey::Escape,
        VK_APPS => NamedKey::ContextMenu,
        VK_PAUSE => NamedKey::Pause,
        VK_SNAPSHOT => NamedKey::PrintScreen,
        VK_LEFT => NamedKey::ArrowLeft,
        VK_RIGHT => NamedKey::ArrowRight,
        VK_UP => NamedKey::ArrowUp,
        VK_DOWN => NamedKey::ArrowDown,
        VK_HOME => NamedKey::Home,
        VK_END => NamedKey::End,
        VK_PRIOR => NamedKey::PageUp,
        VK_NEXT => NamedKey::PageDown,
        _ if (0x70..=0x87).contains(&vk.0) => FUNCTION_KEYS[(vk.0 - 0x70) as usize],
        _ => return None,
    };
    Some(key)
}

fn translated_character_key(vk: VIRTUAL_KEY, lparam: LPARAM) -> anyhow::Result<Option<Key>> {
    let mut state = [0; 256];
    unsafe { GetKeyboardState(&mut state)? };
    normalize_shortcut_key_state(&mut state);

    let scan_code = ((lparam.0 >> 16) & 0xff) as u32;
    let layout = unsafe { GetKeyboardLayout(0) };
    anyhow::ensure!(
        !layout.0.is_null(),
        "native keyboard layout query returned no layout"
    );
    let mut utf16 = [0; 8];
    let length = unsafe {
        // Flag 4 prevents dead-key translation from mutating the thread keyboard state. WM_CHAR
        // remains the only source of committed text; this translation supplies logical identity
        // for layout-aware shortcuts such as Ctrl+A/C/V/X.
        ToUnicodeEx(
            u32::from(vk.0),
            scan_code,
            &state,
            &mut utf16,
            4,
            Some(layout),
        )
    };
    key_from_utf16_translation(&utf16, length)
}

fn normalize_shortcut_key_state(state: &mut [u8; 256]) {
    let is_down = |key: VIRTUAL_KEY| state[key.0 as usize] & 0x80 != 0;
    let control = is_down(VK_CONTROL) || is_down(VK_LCONTROL) || is_down(VK_RCONTROL);
    let alt = is_down(VK_MENU) || is_down(VK_LMENU) || is_down(VK_RMENU);
    if control && !alt {
        for key in [VK_CONTROL, VK_LCONTROL, VK_RCONTROL] {
            state[key.0 as usize] = 0;
        }
    }
}

fn key_from_utf16_translation(utf16: &[u16], length: i32) -> anyhow::Result<Option<Key>> {
    if length == 0 {
        return Ok(None);
    }
    let dead = length < 0;
    let unit_count = length.unsigned_abs() as usize;
    anyhow::ensure!(
        unit_count <= utf16.len(),
        "native keyboard translation exceeded its output buffer"
    );
    let value = String::from_utf16(&utf16[..unit_count])?;
    Ok(Some(if dead {
        Key::Dead(value.chars().next())
    } else {
        Key::Character(value)
    }))
}

const FUNCTION_KEYS: [NamedKey; 24] = [
    NamedKey::F1,
    NamedKey::F2,
    NamedKey::F3,
    NamedKey::F4,
    NamedKey::F5,
    NamedKey::F6,
    NamedKey::F7,
    NamedKey::F8,
    NamedKey::F9,
    NamedKey::F10,
    NamedKey::F11,
    NamedKey::F12,
    NamedKey::F13,
    NamedKey::F14,
    NamedKey::F15,
    NamedKey::F16,
    NamedKey::F17,
    NamedKey::F18,
    NamedKey::F19,
    NamedKey::F20,
    NamedKey::F21,
    NamedKey::F22,
    NamedKey::F23,
    NamedKey::F24,
];

fn physical_key(lparam: LPARAM) -> PhysicalKey {
    let scan_code = ((lparam.0 >> 16) & 0xff) as u16;
    let extended = (lparam.0 & (1 << 24)) != 0;
    physical_key_code(scan_code, extended).map_or_else(
        || PhysicalKey::Unidentified(NativeKeyCode::Windows(scan_code | u16::from(extended) << 8)),
        PhysicalKey::Code,
    )
}

fn physical_key_code(scan: u16, extended: bool) -> Option<KeyCode> {
    use KeyCode::*;
    Some(match (extended, scan) {
        (false, 0x01) => Escape,
        (false, 0x02..=0x0b) => [
            Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
        ][(scan - 0x02) as usize],
        (false, 0x0c) => Minus,
        (false, 0x0d) => Equal,
        (false, 0x0e) => Backspace,
        (false, 0x0f) => Tab,
        (false, 0x10..=0x19) => {
            [KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP][(scan - 0x10) as usize]
        }
        (false, 0x1a) => BracketLeft,
        (false, 0x1b) => BracketRight,
        (false, 0x1c) => Enter,
        (false, 0x1d) => ControlLeft,
        (false, 0x1e..=0x26) => {
            [KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL][(scan - 0x1e) as usize]
        }
        (false, 0x27) => Semicolon,
        (false, 0x28) => Quote,
        (false, 0x29) => Backquote,
        (false, 0x2a) => ShiftLeft,
        (false, 0x2b) => Backslash,
        (false, 0x2c..=0x35) => [
            KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM, Comma, Period, Slash,
        ][(scan - 0x2c) as usize],
        (false, 0x36) => ShiftRight,
        (false, 0x37) => NumpadMultiply,
        (false, 0x38) => AltLeft,
        (false, 0x39) => Space,
        (false, 0x3a) => CapsLock,
        (false, 0x3b..=0x44) => [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10][(scan - 0x3b) as usize],
        (false, 0x45) => NumLock,
        (false, 0x46) => ScrollLock,
        (false, 0x47) => Numpad7,
        (false, 0x48) => Numpad8,
        (false, 0x49) => Numpad9,
        (false, 0x4a) => NumpadSubtract,
        (false, 0x4b) => Numpad4,
        (false, 0x4c) => Numpad5,
        (false, 0x4d) => Numpad6,
        (false, 0x4e) => NumpadAdd,
        (false, 0x4f) => Numpad1,
        (false, 0x50) => Numpad2,
        (false, 0x51) => Numpad3,
        (false, 0x52) => Numpad0,
        (false, 0x53) => NumpadDecimal,
        (false, 0x56) => IntlBackslash,
        (false, 0x57) => F11,
        (false, 0x58) => F12,
        (true, 0x1c) => NumpadEnter,
        (true, 0x1d) => ControlRight,
        (true, 0x35) => NumpadDivide,
        (true, 0x38) => AltRight,
        (true, 0x47) => Home,
        (true, 0x48) => ArrowUp,
        (true, 0x49) => PageUp,
        (true, 0x4b) => ArrowLeft,
        (true, 0x4d) => ArrowRight,
        (true, 0x4f) => End,
        (true, 0x50) => ArrowDown,
        (true, 0x51) => PageDown,
        (true, 0x52) => Insert,
        (true, 0x53) => Delete,
        (true, 0x5b) => SuperLeft,
        (true, 0x5c) => SuperRight,
        (true, 0x5d) => ContextMenu,
        _ => return None,
    })
}

fn key_location(physical: PhysicalKey) -> KeyLocation {
    use KeyCode::*;
    match physical {
        PhysicalKey::Code(ShiftLeft | ControlLeft | AltLeft | SuperLeft) => KeyLocation::Left,
        PhysicalKey::Code(ShiftRight | ControlRight | AltRight | SuperRight) => KeyLocation::Right,
        PhysicalKey::Code(
            NumLock | Numpad0 | Numpad1 | Numpad2 | Numpad3 | Numpad4 | Numpad5 | Numpad6 | Numpad7
            | Numpad8 | Numpad9 | NumpadAdd | NumpadComma | NumpadDecimal | NumpadDivide
            | NumpadEnter | NumpadEqual | NumpadMultiply | NumpadSubtract,
        ) => KeyLocation::Numpad,
        _ => KeyLocation::Standard,
    }
}

fn modifiers() -> ModifiersState {
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
    modifier_state(
        down(VK_SHIFT),
        down(VK_CONTROL),
        down(VK_MENU),
        down(VK_LWIN) || down(VK_RWIN),
        down(VK_RMENU) && down(VK_CONTROL),
    )
}

fn modifier_state(
    shift: bool,
    control: bool,
    alt: bool,
    super_key: bool,
    alt_graph: bool,
) -> ModifiersState {
    let mut state = ModifiersState::empty();
    state.set(ModifiersState::SHIFT, shift);
    // Windows implements AltGr as synthetic Ctrl + right Alt. Exposing those implementation
    // keys as an application Ctrl+Alt chord makes text entry trigger shortcuts and terminal
    // control bytes before the matching WM_CHAR arrives.
    state.set(ModifiersState::CONTROL, control && !alt_graph);
    state.set(ModifiersState::ALT, alt && !alt_graph);
    state.set(ModifiersState::SUPER, super_key);
    state.set(ModifiersState::ALT_GRAPH, alt_graph);
    state
}

fn signed_low_word(value: isize) -> i16 {
    (value as u32 & 0xffff) as u16 as i16
}

fn signed_high_word(value: isize) -> i16 {
    ((value as u32 >> 16) & 0xffff) as u16 as i16
}

fn acknowledge_window_paint(hwnd: HWND) -> anyhow::Result<bool> {
    // Composition HWNDs can have an empty BeginPaint rectangle despite real update-region
    // damage. Snapshot it before BeginPaint validates the region, or DX12 loses native redraws.
    let damaged = unsafe { GetUpdateRect(hwnd, None, false) }.as_bool();
    let mut paint = PAINTSTRUCT::default();
    let context = unsafe { BeginPaint(hwnd, &mut paint) };
    // Every BeginPaint call is paired. EndPaint's documented return is always nonzero;
    // BeginPaint is the actual failure boundary, so do not invent an EndPaint error path.
    unsafe {
        let _ = EndPaint(hwnd, &paint);
    }
    anyhow::ensure!(
        !context.is_invalid(),
        "BeginPaint could not acquire a paint context"
    );
    Ok(damaged
        || (paint.rcPaint.right > paint.rcPaint.left && paint.rcPaint.bottom > paint.rcPaint.top))
}

fn decode_utf16_unit(pending_high: &mut Option<u16>, unit: u16) -> Option<char> {
    if (0xd800..=0xdbff).contains(&unit) {
        *pending_high = Some(unit);
        return None;
    }
    if (0xdc00..=0xdfff).contains(&unit) {
        let high = pending_high.take()?;
        return char::decode_utf16([high, unit]).next()?.ok();
    }
    *pending_high = None;
    char::from_u32(u32::from(unit))
}

#[cfg(test)]
mod tests;
