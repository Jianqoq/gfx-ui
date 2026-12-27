//! Platform-neutral input vocabulary.
//!
//! Native backends translate OS events into these owned, constructible values. They are also used
//! by [`crate::automation::UiAction`], so real and automated input have identical semantics.

pub use crate::interaction::{keyboard::input::KeyInput, mouse_handler::MouseButton};
pub use cursor_icon::CursorIcon;

/// Press/release state shared by pointer and keyboard input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ElementState {
    Pressed,
    Released,
}

impl ElementState {
    pub const fn is_pressed(self) -> bool {
        matches!(self, Self::Pressed)
    }
}

/// Input-method composition state.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Ime {
    Enabled,
    /// The cursor range uses byte offsets into the preedit string.
    Preedit(String, Option<(usize, usize)>),
    Commit(String),
    Disabled,
}

/// Logical key meaning after the active keyboard layout is applied.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum Key {
    Named(NamedKey),
    Character(String),
    Dead(Option<char>),
    Unidentified(NativeKey),
}

/// Common non-character keys with platform-independent meaning.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum NamedKey {
    Alt,
    AltGraph,
    CapsLock,
    Control,
    Fn,
    FnLock,
    NumLock,
    ScrollLock,
    Shift,
    Super,
    Enter,
    Tab,
    Space,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    End,
    Home,
    PageDown,
    PageUp,
    Backspace,
    Clear,
    Copy,
    Cut,
    Delete,
    Insert,
    Paste,
    Redo,
    Undo,
    Escape,
    ContextMenu,
    Pause,
    PrintScreen,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
}

/// Stable physical key position, independent of keyboard layout.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PhysicalKey {
    Code(KeyCode),
    Unidentified(NativeKeyCode),
}

/// Physical key codes used by desktop keyboards.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum KeyCode {
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,
    AltLeft,
    AltRight,
    Backspace,
    CapsLock,
    ContextMenu,
    ControlLeft,
    ControlRight,
    Enter,
    SuperLeft,
    SuperRight,
    ShiftLeft,
    ShiftRight,
    Space,
    Tab,
    Delete,
    End,
    Home,
    Insert,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Escape,
    Pause,
    PrintScreen,
    ScrollLock,
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadComma,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumpadMultiply,
    NumpadSubtract,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
}

/// Platform-native logical key identity when no portable meaning is available.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum NativeKey {
    Windows(u16),
    MacOS(u16),
    Xkb(u32),
    Unidentified,
}

/// Platform-native physical key identity when no [`KeyCode`] mapping is available.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NativeKeyCode {
    Windows(u16),
    MacOS(u16),
    Xkb(u32),
    Unidentified,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KeyLocation {
    Standard,
    Left,
    Right,
    Numpad,
}

bitflags::bitflags! {
    /// Currently active keyboard modifiers.
    #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
    pub struct ModifiersState: u8 {
        const SHIFT = 1 << 0;
        const CONTROL = 1 << 1;
        const ALT = 1 << 2;
        /// Windows key on Windows, Command on macOS, and Super on Linux.
        const SUPER = 1 << 3;
        /// The layout-level AltGraph modifier, distinct from an application Ctrl+Alt chord.
        const ALT_GRAPH = 1 << 4;
    }
}

impl ModifiersState {
    pub const fn shift_key(self) -> bool {
        self.intersects(Self::SHIFT)
    }

    pub const fn control_key(self) -> bool {
        self.intersects(Self::CONTROL)
    }

    pub const fn alt_key(self) -> bool {
        self.intersects(Self::ALT)
    }

    pub const fn super_key(self) -> bool {
        self.intersects(Self::SUPER)
    }

    pub const fn alt_graph_key(self) -> bool {
        self.intersects(Self::ALT_GRAPH)
    }
}

#[cfg(test)]
mod tests {
    use super::{ElementState, ModifiersState};

    #[test]
    fn modifier_queries_are_independent() {
        let modifiers = ModifiersState::SHIFT | ModifiersState::SUPER;
        assert!(modifiers.shift_key());
        assert!(modifiers.super_key());
        assert!(!modifiers.control_key());
        assert!(!modifiers.alt_key());
        assert!(!modifiers.alt_graph_key());
    }

    #[test]
    fn element_state_reports_only_pressed_as_active() {
        assert!(ElementState::Pressed.is_pressed());
        assert!(!ElementState::Released.is_pressed());
    }
}
