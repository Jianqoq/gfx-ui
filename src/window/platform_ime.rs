//! IMM operations distinguish unavailable composition data from native failures.
use crate::{
    input::Ime,
    platform::{PhysicalPosition, PhysicalSize},
};
use std::ffi::c_void;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    UI::Input::Ime::{
        CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, CPS_CANCEL, GCS_COMPSTR,
        GCS_CURSORPOS, GCS_RESULTSTR, HIMC, IACE_DEFAULT, IME_COMPOSITION_STRING, IMM_ERROR_NODATA,
        ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext, ImmNotifyIME,
        ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow, NI_COMPOSITIONSTR,
    },
};

fn native_bool(value: windows::core::BOOL, operation: &'static str) -> anyhow::Result<()> {
    anyhow::ensure!(value.as_bool(), "{operation} failed");
    Ok(())
}

fn with_context<T>(
    hwnd: HWND,
    operation: impl FnOnce(HIMC) -> anyhow::Result<T>,
) -> anyhow::Result<Option<T>> {
    let context = unsafe { ImmGetContext(hwnd) };
    if context.is_invalid() {
        return Ok(None);
    }
    let result = operation(context);
    let release = native_bool(
        unsafe { ImmReleaseContext(hwnd, context) },
        "ImmReleaseContext",
    );
    match result {
        Ok(value) => {
            release?;
            Ok(Some(value))
        }
        Err(error) => Err(crate::errors::TeardownErrors::with_cleanup(error, release)),
    }
}

pub(crate) fn set_allowed(hwnd: HWND, allowed: bool) -> anyhow::Result<()> {
    // Default association restores the OS-owned context; disabling never destroys it.
    native_bool(
        unsafe {
            ImmAssociateContextEx(
                hwnd,
                HIMC(std::ptr::null_mut()),
                if allowed { IACE_DEFAULT } else { 0 },
            )
        },
        "ImmAssociateContextEx",
    )
}

pub(crate) fn cancel_composition(hwnd: HWND) -> anyhow::Result<()> {
    with_context(hwnd, |context| {
        native_bool(
            unsafe { ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0) },
            "ImmNotifyIME(CPS_CANCEL)",
        )
    })
    .map(|_| ())
}

fn caret_rect(position: PhysicalPosition<f64>, size: PhysicalSize<f64>) -> anyhow::Result<RECT> {
    super::native_window::validate_caret_area(position, size)?;
    let coordinate = |value: f64| -> anyhow::Result<i32> {
        let value = value.round();
        anyhow::ensure!(
            value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX),
            "IME caret exceeds native coordinates"
        );
        Ok(value as i32)
    };
    Ok(RECT {
        left: coordinate(position.x)?,
        top: coordinate(position.y)?,
        right: coordinate(position.x + size.width)?,
        bottom: coordinate(position.y + size.height)?,
    })
}

pub(crate) fn set_cursor_area(
    hwnd: HWND,
    position: PhysicalPosition<f64>,
    size: PhysicalSize<f64>,
) -> anyhow::Result<()> {
    let area = caret_rect(position, size)?;
    let point = POINT {
        x: area.left,
        y: area.bottom,
    };
    let composition = COMPOSITIONFORM {
        dwStyle: CFS_POINT,
        ptCurrentPos: point,
        ..Default::default()
    };
    let candidate = CANDIDATEFORM {
        dwStyle: CFS_EXCLUDE,
        ptCurrentPos: point,
        rcArea: area,
        ..Default::default()
    };
    with_context(hwnd, |context| {
        native_bool(
            unsafe { ImmSetCompositionWindow(context, &composition) },
            "ImmSetCompositionWindow",
        )?;
        native_bool(
            unsafe { ImmSetCandidateWindow(context, &candidate) },
            "ImmSetCandidateWindow",
        )
    })
    .map(|_| ())
}

pub(crate) fn composition_events(hwnd: HWND, lparam: LPARAM) -> anyhow::Result<Option<Vec<Ime>>> {
    let flags = lparam.0 as u32;
    with_context(hwnd, |context| {
        let mut events = Vec::with_capacity(2);
        if flags & GCS_RESULTSTR.0 != 0
            && let Some(result) = composition_string(context, GCS_RESULTSTR)?
        {
            events.push(Ime::Preedit(String::new(), None));
            if !result.is_empty() {
                events.push(Ime::Commit(result));
            }
        }
        if flags & GCS_COMPSTR.0 != 0
            && let Some(preedit) = composition_string(context, GCS_COMPSTR)?
        {
            let cursor = composition_index(unsafe {
                ImmGetCompositionStringW(context, GCS_CURSORPOS, None, 0)
            })?
            .map(|cursor| utf16_cursor_to_utf8_byte(&preedit, cursor))
            .transpose()?
            .map(|byte| (byte, byte));
            events.push(Ime::Preedit(preedit, cursor));
        }
        Ok(events)
    })
}

fn composition_index(value: i32) -> anyhow::Result<Option<usize>> {
    if value == IMM_ERROR_NODATA {
        return Ok(None);
    }
    anyhow::ensure!(
        value >= 0,
        "ImmGetCompositionStringW failed with IMM status {value}"
    );
    Ok(Some(value as usize))
}

fn composition_string(
    context: HIMC,
    kind: IME_COMPOSITION_STRING,
) -> anyhow::Result<Option<String>> {
    let Some(bytes) =
        composition_index(unsafe { ImmGetCompositionStringW(context, kind, None, 0) })?
    else {
        return Ok(None);
    };
    anyhow::ensure!(bytes.is_multiple_of(2), "IME UTF-16 byte count is odd");
    let mut units = vec![0_u16; bytes / 2];
    if bytes > 0 {
        let Some(copied) = composition_index(unsafe {
            ImmGetCompositionStringW(
                context,
                kind,
                Some(units.as_mut_ptr().cast::<c_void>()),
                bytes as u32,
            )
        })?
        else {
            return Ok(None);
        };
        anyhow::ensure!(
            copied <= bytes && copied.is_multiple_of(2),
            "IME returned an invalid UTF-16 byte count"
        );
        units.truncate(copied / 2);
    }
    Ok(Some(String::from_utf16(&units)?))
}

fn utf16_cursor_to_utf8_byte(text: &str, cursor: usize) -> anyhow::Result<usize> {
    let mut units = 0;
    for (byte, character) in text.char_indices() {
        if units == cursor {
            return Ok(byte);
        }
        units += character.len_utf16();
    }
    anyhow::ensure!(
        units == cursor,
        "IME cursor is outside a UTF-16 scalar boundary"
    );
    Ok(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_cursor_converts_utf16_units_without_clamping_invalid_offsets() {
        let text = "a😀中";
        for (units, bytes) in [(0, 0), (1, 1), (3, 5), (4, text.len())] {
            assert_eq!(utf16_cursor_to_utf8_byte(text, units).unwrap(), bytes);
        }
        assert!(utf16_cursor_to_utf8_byte(text, 2).is_err());
        assert!(utf16_cursor_to_utf8_byte(text, usize::MAX).is_err());
    }

    #[test]
    fn no_data_is_absent_but_ime_errors_and_invalid_caret_geometry_are_rejected() {
        assert_eq!(composition_index(IMM_ERROR_NODATA).unwrap(), None);
        assert!(composition_index(-2).is_err());
        assert_eq!(composition_index(0).unwrap(), Some(0));
        for (position, size) in [
            ((f64::NAN, 0.0), (1.0, 1.0)),
            ((0.0, 0.0), (-1.0, 1.0)),
            ((i32::MAX as f64, 0.0), (1.0, 1.0)),
        ] {
            assert!(
                caret_rect(
                    PhysicalPosition::new(position.0, position.1),
                    PhysicalSize::new(size.0, size.1)
                )
                .is_err()
            );
        }
    }
}
