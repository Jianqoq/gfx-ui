//! Keep raw Win32 contact coordinates and phases before compatibility mouse promotion.
use super::{PlatformEvent, client_pointer_position};
use crate::interaction::{
    TouchPhase,
    touch::{TouchFrame, TouchFrameContact},
};
use std::{sync::OnceLock, time::Duration};
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    System::Performance::QueryPerformanceFrequency,
    UI::{
        Input::Pointer::{
            GetPointerFrameInfo, GetPointerInfo, GetPointerType, POINTER_FLAG_CANCELED,
            POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT, POINTER_FLAG_UP, POINTER_INFO,
        },
        WindowsAndMessaging::{
            POINTER_INPUT_TYPE, POINTER_MESSAGE_FLAG_CANCELED, POINTER_MESSAGE_FLAG_INCONTACT,
            POINTER_MESSAGE_FLAG_PRIMARY, PT_TOUCH, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN,
            WM_POINTERUP,
        },
    },
};

pub(super) fn decode(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    send: &impl Fn(PlatformEvent),
) -> anyhow::Result<()> {
    let packet = wparam.0 as u32;
    let id = packet & 0xffff;
    if message == WM_POINTERCAPTURECHANGED {
        // Capture loss carries a window handle in lParam. The scene filters the identity
        // against its active contact and keeps the last valid position for cancellation.
        send(PlatformEvent::PrimaryTouch {
            id,
            phase: TouchPhase::Cancelled,
            x: 0.,
            y: 0.,
            sample_time: None,
        });
        return Ok(());
    }
    let flags = packet >> 16;
    let primary = flags & POINTER_MESSAGE_FLAG_PRIMARY != 0;
    let mut kind = POINTER_INPUT_TYPE::default();
    if unsafe { GetPointerType(id, &mut kind) }.is_err() || kind != PT_TOUCH {
        return Ok(());
    }
    let frame = pointer_frame(hwnd, id)?;
    if !primary {
        if message == WM_POINTERDOWN {
            send(PlatformEvent::SecondaryTouchStarted);
        }
        if let Some(frame) = frame {
            send(PlatformEvent::TouchFrame(frame));
        }
        return Ok(());
    }
    let phase = if flags & POINTER_MESSAGE_FLAG_CANCELED != 0 {
        TouchPhase::Cancelled
    } else if message == WM_POINTERDOWN {
        TouchPhase::Started
    } else if message == WM_POINTERUP {
        TouchPhase::Ended
    } else if flags & POINTER_MESSAGE_FLAG_INCONTACT != 0 {
        TouchPhase::Moved
    } else {
        return Ok(());
    };
    let (x, y) = client_pointer_position(lparam);
    let position = client_position(
        hwnd,
        POINT {
            x: x as i32,
            y: y as i32,
        },
    )?;
    send(PlatformEvent::PrimaryTouch {
        id,
        phase,
        x: f64::from(position.x),
        y: f64::from(position.y),
        sample_time: (phase != TouchPhase::Cancelled)
            .then(|| {
                frame
                    .as_ref()
                    .and_then(|frame| frame.sample_time)
                    .or_else(|| pointer_time(id))
            })
            .flatten(),
    });
    if let Some(frame) = frame {
        send(PlatformEvent::TouchFrame(frame));
    }
    Ok(())
}

fn client_position(hwnd: HWND, mut position: POINT) -> anyhow::Result<POINT> {
    anyhow::ensure!(
        unsafe { ScreenToClient(hwnd, &mut position) }.as_bool(),
        "converting touch position to client coordinates failed"
    );
    Ok(position)
}

fn pointer_frame(hwnd: HWND, id: u32) -> anyhow::Result<Option<TouchFrame>> {
    // The frame must be read while this pointer message is current. Reading only the message's
    // pointer would combine this frame's position with another finger's preceding frame.
    let mut stack = [POINTER_INFO::default(); 4];
    let mut count = stack.len() as u32;
    let mut overflow;
    let pointers = if unsafe { GetPointerFrameInfo(id, &mut count, Some(stack.as_mut_ptr())) }
        .is_ok()
    {
        &stack[..count as usize]
    } else if count as usize > stack.len() {
        overflow = vec![POINTER_INFO::default(); count as usize];
        if unsafe { GetPointerFrameInfo(id, &mut count, Some(overflow.as_mut_ptr())) }.is_err() {
            return Ok(None);
        }
        &overflow[..count as usize]
    } else {
        return Ok(None);
    };
    let Some(current) = pointers.iter().find(|pointer| pointer.pointerId == id) else {
        return Ok(None);
    };
    let contacts = pointers
        .iter()
        .filter(|pointer| pointer.hwndTarget == hwnd && pointer.pointerType == PT_TOUCH)
        .filter_map(|pointer| {
            let flags = pointer.pointerFlags;
            let phase = if flags.contains(POINTER_FLAG_CANCELED) {
                TouchPhase::Cancelled
            } else if flags.contains(POINTER_FLAG_UP) {
                TouchPhase::Ended
            } else if flags.contains(POINTER_FLAG_DOWN) {
                TouchPhase::Started
            } else if flags.contains(POINTER_FLAG_INCONTACT) {
                TouchPhase::Moved
            } else {
                return None;
            };
            Some((pointer, phase))
        })
        .map(|(pointer, phase)| {
            let position = client_position(hwnd, pointer.ptPixelLocation)?;
            Ok(TouchFrameContact {
                id: pointer.pointerId,
                phase,
                position: (position.x as f32, position.y as f32),
            })
        })
        .collect::<anyhow::Result<_>>()?;
    Ok(Some(TouchFrame {
        id: current.frameId,
        reported_id: id,
        contacts,
        sample_time: performance_time(current.PerformanceCount),
    }))
}

fn pointer_time(id: u32) -> Option<Duration> {
    let mut pointer = POINTER_INFO::default();
    unsafe { GetPointerInfo(id, &mut pointer) }.ok()?;
    performance_time(pointer.PerformanceCount)
}

fn performance_time(counter: u64) -> Option<Duration> {
    static FREQUENCY: OnceLock<Option<u64>> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut frequency = 0;
        unsafe { QueryPerformanceFrequency(&mut frequency) }.ok()?;
        (frequency > 0).then_some(frequency as u64)
    });
    counter_time(counter, frequency?)
}

fn counter_time(counter: u64, frequency: u64) -> Option<Duration> {
    if counter == 0 || frequency == 0 {
        return None;
    }
    let nanos = u128::from(counter % frequency) * 1_000_000_000 / u128::from(frequency);
    Some(Duration::new(counter / frequency, nanos as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_performance_counter_ticks_without_losing_sub_millisecond_samples() {
        assert_eq!(
            counter_time(12_345_678, 10_000_000),
            Some(Duration::new(1, 234_567_800))
        );
        assert_eq!(counter_time(0, 10_000_000), None);
        assert_eq!(counter_time(12_345, 0), None);
    }
}
