use crate::input::{ElementState, Key, KeyLocation, NativeKey, NativeKeyCode, PhysicalKey};

/// Constructible keyboard input shared by native events and programmatic automation.
///
/// Every field is public so native backends and callers can reproduce identical input.
/// [`KeyInput::pressed`] describes key identity only; committed text must be supplied with
/// [`KeyInput::text`] or [`KeyInput::with_text`]. Keeping those channels separate matches native
/// keyboard/IME delivery and prevents printable key-down plus text events from inserting twice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyInput {
    pub physical_key: PhysicalKey,
    pub logical_key: Key,
    pub text: Option<String>,
    pub location: KeyLocation,
    pub state: ElementState,
    pub repeat: bool,
}

impl KeyInput {
    pub fn pressed(logical_key: Key) -> Self {
        Self::new(logical_key, ElementState::Pressed)
    }

    pub fn released(logical_key: Key) -> Self {
        Self::new(logical_key, ElementState::Released)
    }

    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            logical_key: Key::Character(text.clone()),
            text: Some(text),
            ..Self::new(
                Key::Unidentified(NativeKey::Unidentified),
                ElementState::Pressed,
            )
        }
    }

    pub fn with_physical_key(mut self, physical_key: PhysicalKey) -> Self {
        self.physical_key = physical_key;
        self
    }

    pub fn with_location(mut self, location: KeyLocation) -> Self {
        self.location = location;
        self
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn repeat(mut self, repeat: bool) -> Self {
        self.repeat = repeat;
        self
    }

    pub fn released_version(&self) -> Self {
        let mut released = self.clone();
        released.state = ElementState::Released;
        released.text = None;
        released.repeat = false;
        released
    }

    fn new(logical_key: Key, state: ElementState) -> Self {
        Self {
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            logical_key,
            text: None,
            location: KeyLocation::Standard,
            state,
            repeat: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::NamedKey;

    #[test]
    fn text_input_is_constructible_and_release_does_not_repeat_text() {
        let pressed = KeyInput::text("abc").repeat(true);
        let released = pressed.released_version();

        assert_eq!(pressed.logical_key, Key::Character("abc".into()));
        assert_eq!(pressed.text.as_deref(), Some("abc"));
        assert_eq!(released.state, ElementState::Released);
        assert_eq!(released.text, None);
        assert!(!released.repeat);
    }

    #[test]
    fn named_key_constructors_preserve_key_and_state() {
        let pressed = KeyInput::pressed(Key::Named(NamedKey::Enter));
        let released = KeyInput::released(Key::Named(NamedKey::Enter));

        assert_eq!(pressed.state, ElementState::Pressed);
        assert_eq!(released.state, ElementState::Released);
        assert_eq!(pressed.logical_key, released.logical_key);
    }
}
