use std::fmt;

use crate::input::{ElementState, Key, KeyCode, KeyInput, ModifiersState, NamedKey, PhysicalKey};

/// Logical or layout-independent physical identity used by a shortcut.
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum ShortcutKey {
    Logical(Key),
    Physical(KeyCode),
}

impl From<Key> for ShortcutKey {
    fn from(value: Key) -> Self {
        Self::Logical(value)
    }
}

impl From<KeyCode> for ShortcutKey {
    fn from(value: KeyCode) -> Self {
        Self::Physical(value)
    }
}

/// One exact keyboard chord. Extra modifiers do not match.
#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct Shortcut {
    key: ShortcutKey,
    modifiers: ModifiersState,
}

impl<'de> serde::Deserialize<'de> for Shortcut {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        struct ShortcutRepr {
            key: ShortcutKey,
            modifiers: ModifiersState,
        }

        let value = <ShortcutRepr as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self {
            key: value.key,
            modifiers: value.modifiers,
        }
        .normalized())
    }
}

impl Shortcut {
    pub fn new(key: impl Into<ShortcutKey>) -> Self {
        Self {
            key: normalize(key.into()),
            modifiers: ModifiersState::empty(),
        }
    }

    pub const fn modifiers(mut self, modifiers: ModifiersState) -> Self {
        self.modifiers = modifiers;
        self
    }

    pub fn control(mut self) -> Self {
        self.modifiers.insert(ModifiersState::CONTROL);
        self
    }
    pub fn shift(mut self) -> Self {
        self.modifiers.insert(ModifiersState::SHIFT);
        self
    }
    pub fn alt(mut self) -> Self {
        self.modifiers.insert(ModifiersState::ALT);
        self
    }
    pub fn super_key(mut self) -> Self {
        self.modifiers.insert(ModifiersState::SUPER);
        self
    }
    pub fn alt_graph(mut self) -> Self {
        self.modifiers.insert(ModifiersState::ALT_GRAPH);
        self
    }
    pub const fn active_modifiers(&self) -> ModifiersState {
        self.modifiers
    }
    pub fn key(&self) -> &ShortcutKey {
        &self.key
    }

    /// Restore constructor invariants after inputs such as Serde bypass [`Self::new`].
    pub(crate) fn normalized(mut self) -> Self {
        self.key = normalize(self.key);
        self
    }

    pub(crate) fn is_reserved_focus_navigation(&self) -> bool {
        matches!(
            self.key,
            ShortcutKey::Logical(Key::Named(NamedKey::Tab)) | ShortcutKey::Physical(KeyCode::Tab)
        ) && (self.modifiers.is_empty() || self.modifiers == ModifiersState::SHIFT)
    }

    pub(crate) fn resolution_priority(&self) -> u8 {
        match self.key {
            ShortcutKey::Logical(_) => 0,
            ShortcutKey::Physical(_) => 1,
        }
    }

    pub fn matches(&self, input: &KeyInput, modifiers: ModifiersState) -> bool {
        input.state == ElementState::Pressed
            && !input.repeat
            && modifiers == self.modifiers
            && self.matches_key(input)
    }

    pub(crate) fn matches_key(&self, input: &KeyInput) -> bool {
        match &self.key {
            ShortcutKey::Logical(key) => logical_keys_match(key, &input.logical_key),
            ShortcutKey::Physical(code) => input.physical_key == PhysicalKey::Code(*code),
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (modifier, label) in [
            (ModifiersState::CONTROL, "Ctrl"),
            (ModifiersState::ALT, "Alt"),
            (ModifiersState::SHIFT, "Shift"),
            (ModifiersState::SUPER, "Super"),
            (ModifiersState::ALT_GRAPH, "AltGr"),
        ] {
            if self.modifiers.contains(modifier) {
                write!(formatter, "{label}+")?;
            }
        }
        match &self.key {
            ShortcutKey::Logical(Key::Character(value)) => {
                formatter.write_str(&value.to_uppercase())
            }
            ShortcutKey::Logical(Key::Named(NamedKey::Escape)) => formatter.write_str("Esc"),
            ShortcutKey::Logical(Key::Named(value)) => write!(formatter, "{value:?}"),
            ShortcutKey::Logical(value) => write!(formatter, "{value:?}"),
            ShortcutKey::Physical(value) => {
                let label = format!("{value:?}");
                formatter.write_str(label.strip_prefix("Key").unwrap_or(&label))
            }
        }
    }
}

fn normalize(key: ShortcutKey) -> ShortcutKey {
    match key {
        ShortcutKey::Logical(Key::Character(value)) => {
            ShortcutKey::Logical(Key::Character(value.to_lowercase()))
        }
        key => key,
    }
}

fn logical_keys_match(expected: &Key, actual: &Key) -> bool {
    match (expected, actual) {
        (Key::Character(expected), Key::Character(actual)) => expected == &actual.to_lowercase(),
        _ => expected == actual,
    }
}
