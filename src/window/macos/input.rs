//! AppKit keyboard codes and logical text stay separate; IME commits are delivered
//! once through NSTextInputClient, not duplicated as KeyInput.text.
use super::ffi;
use crate::{
    input::*,
    interaction::PointerDevice,
    window::platform_event::{PlatformEvent, RedrawSource},
};
use anyhow::Context;
#[path = "keyboard.rs"]
mod keyboard;
fn modifiers(flags: u64) -> ModifiersState {
    let mut value = ModifiersState::empty();
    for (bit, modifier) in [
        (17, ModifiersState::SHIFT),
        (18, ModifiersState::CONTROL),
        (19, ModifiersState::ALT),
        (20, ModifiersState::SUPER),
    ] {
        value.set(modifier, flags & (1 << bit) != 0);
    }
    value
}
pub(super) fn translate(e: &ffi::Event) -> anyhow::Result<Option<PlatformEvent>> {
    let text = || -> anyhow::Result<String> {
        anyhow::ensure!(
            !e.text.is_null(),
            "AppKit event {} is missing its text payload",
            e.kind
        );
        anyhow::ensure!(
            e.text_len <= isize::MAX as usize,
            "AppKit text payload exceeds the slice size limit"
        );
        // The native callback borrows these UTF-8 bytes until it returns. C-string scanning
        // truncated NUL and lossy decoding fabricated replacement characters on bad payloads.
        let bytes = unsafe { std::slice::from_raw_parts(e.text.cast::<u8>(), e.text_len) };
        Ok(std::str::from_utf8(bytes)
            .context("decoding AppKit event text")?
            .to_owned())
    };
    Ok(Some(match e.kind {
        1 => PlatformEvent::CloseRequested,
        2 => PlatformEvent::RedrawRequested(RedrawSource::Native(0)),
        3 => PlatformEvent::Resized {
            width: e.x.round() as u32,
            height: e.y.round() as u32,
        },
        4 => PlatformEvent::ScaleFactorChanged,
        5 => PlatformEvent::Moved,
        6 => PlatformEvent::WindowFocused(e.a != 0),
        7 => PlatformEvent::CursorMoved {
            x: e.x,
            y: e.y,
            device: Some(PointerDevice::Mouse),
        },
        8 => PlatformEvent::MouseInput {
            device: PointerDevice::Mouse,
            state: if e.a != 0 {
                ElementState::Pressed
            } else {
                ElementState::Released
            },
            button: match e.code {
                0 => MouseButton::Left,
                1 => MouseButton::Right,
                2 => MouseButton::Middle,
                3 => MouseButton::Back,
                4 => MouseButton::Forward,
                n => MouseButton::Other(n as u16),
            },
            x: e.x,
            y: e.y,
        },
        9 => PlatformEvent::MouseWheel {
            delta_x: e.x as f32,
            delta_y: e.y as f32,
        },
        10 => PlatformEvent::ModifiersChanged(modifiers(e.flags)),
        11 => {
            let code = e.code as u16;
            let physical = keyboard::physical(code);
            let chars = text()?;
            PlatformEvent::KeyboardInput(KeyInput {
                physical_key: physical.map_or(
                    PhysicalKey::Unidentified(NativeKeyCode::MacOS(code)),
                    PhysicalKey::Code,
                ),
                logical_key: keyboard::named(code).map_or_else(
                    || {
                        if chars.is_empty() {
                            Key::Unidentified(NativeKey::MacOS(code))
                        } else {
                            Key::Character(chars)
                        }
                    },
                    Key::Named,
                ),
                text: None,
                state: if e.a != 0 {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                repeat: e.b != 0,
                location: keyboard::location(code),
            })
        }
        12 => {
            let text = text()?;
            let selection = (!text.is_empty()).then_some((e.a as usize, e.b as usize));
            PlatformEvent::Ime(Ime::Preedit(text, selection))
        }
        13 => PlatformEvent::Ime(Ime::Commit(text()?)),
        14 => PlatformEvent::NativeCommand(text()?.into()),
        15 => PlatformEvent::NativeFailure(anyhow::anyhow!("{}", text()?).into()),
        _ => return Ok(None),
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_text_preserves_nul_and_rejects_invalid_utf8_or_missing_payloads() {
        let text = "Tools\0工具 🦀";
        let mut event = ffi::Event {
            kind: 13,
            code: 0,
            flags: 0,
            x: 0.,
            y: 0.,
            a: 0,
            b: 0,
            text: text.as_ptr().cast(),
            text_len: text.len(),
        };
        assert!(
            matches!(translate(&event).unwrap(), Some(PlatformEvent::Ime(Ime::Commit(value))) if value == text)
        );
        event.kind = 14;
        assert!(
            matches!(translate(&event).unwrap(), Some(PlatformEvent::NativeCommand(id)) if id.as_str() == text)
        );
        event.kind = 15;
        assert!(
            matches!(translate(&event).unwrap(), Some(PlatformEvent::NativeFailure(error)) if error.to_string() == text)
        );
        let invalid = [0xffu8];
        event.text = invalid.as_ptr().cast();
        event.text_len = invalid.len();
        assert!(
            translate(&event)
                .unwrap_err()
                .downcast_ref::<std::str::Utf8Error>()
                .is_some()
        );
        event.text = std::ptr::null();
        event.text_len = 0;
        assert!(translate(&event).is_err());
        event.text = text.as_ptr().cast();
        event.kind = 13;
        assert!(
            matches!(translate(&event).unwrap(), Some(PlatformEvent::Ime(Ime::Commit(value))) if value.is_empty())
        );
        event.kind = u32::MAX;
        event.text = std::ptr::null();
        assert!(translate(&event).unwrap().is_none());
    }

    #[test]
    fn keyboard_and_ime_channels_preserve_unicode_and_native_identity() {
        let text = std::ffi::CString::new("é").unwrap();
        let mut e = ffi::Event {
            kind: 11,
            code: 0,
            flags: 0,
            x: 0.,
            y: 0.,
            a: 1,
            b: 1,
            text: text.as_ptr(),
            text_len: text.as_bytes().len(),
        };
        let Some(PlatformEvent::KeyboardInput(k)) = translate(&e).unwrap() else {
            panic!()
        };
        assert_eq!(k.logical_key, Key::Character("é".into()));
        assert_eq!(k.physical_key, PhysicalKey::Code(KeyCode::KeyA));
        assert!(k.text.is_none());
        assert!(k.repeat);
        e.kind = 14;
        assert!(
            matches!(translate(&e).unwrap(), Some(PlatformEvent::NativeCommand(id)) if id.as_str() == "é")
        );
        e.kind = 12;
        e.a = 0;
        e.b = 2;
        assert!(
            matches!(translate(&e).unwrap(),Some(PlatformEvent::Ime(Ime::Preedit(t,Some((0,2)))))if t=="é")
        );
        assert_eq!(
            modifiers((1 << 17) | (1 << 20)),
            ModifiersState::SHIFT | ModifiersState::SUPER
        );
    }
}
