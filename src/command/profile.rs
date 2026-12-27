use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{CommandId, Shortcut, deduplicated_shortcuts};

/// One explicit user override in a persisted keymap profile.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct KeymapOverride {
    command: CommandId,
    shortcuts: Vec<Shortcut>,
}

impl KeymapOverride {
    pub(super) fn new(command: CommandId, shortcuts: Vec<Shortcut>) -> Self {
        Self { command, shortcuts }
    }

    pub fn command_id(&self) -> &CommandId {
        &self.command
    }

    /// Empty means the command is intentionally unbound.
    pub fn shortcut_bindings(&self) -> &[Shortcut] {
        &self.shortcuts
    }
}

/// Versioned, serializable snapshot of every explicit user shortcut override.
///
/// Entries absent from the profile use their command defaults. Applying a profile replaces the
/// complete window override set atomically.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct KeymapProfile {
    version: u32,
    overrides: Vec<KeymapOverride>,
}

impl Default for KeymapProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl KeymapProfile {
    pub const VERSION: u32 = 1;

    pub const fn new() -> Self {
        Self {
            version: Self::VERSION,
            overrides: Vec::new(),
        }
    }

    pub const fn version(&self) -> u32 {
        self.version
    }

    pub fn overrides(&self) -> &[KeymapOverride] {
        &self.overrides
    }

    /// Insert or replace one explicit override.
    pub fn set(
        &mut self,
        id: impl Into<CommandId>,
        shortcuts: impl IntoIterator<Item = Shortcut>,
    ) -> Result<&mut Self, KeymapError> {
        let id = id.into();
        let shortcuts = deduplicated_shortcuts(shortcuts);
        validate_binding(&id, &shortcuts)?;
        if let Some(entry) = self.overrides.iter_mut().find(|entry| entry.command == id) {
            entry.shortcuts = shortcuts;
        } else {
            self.overrides.push(KeymapOverride {
                command: id,
                shortcuts,
            });
        }
        Ok(self)
    }

    pub fn unbind(&mut self, id: impl Into<CommandId>) -> Result<&mut Self, KeymapError> {
        self.set(id, [])
    }

    /// Remove one override so the command returns to its application defaults.
    pub fn reset(&mut self, id: impl Into<CommandId>) -> bool {
        let id = id.into();
        let old_len = self.overrides.len();
        self.overrides.retain(|entry| entry.command != id);
        self.overrides.len() != old_len
    }

    pub fn override_bindings(&self, id: &CommandId) -> Option<&[Shortcut]> {
        self.overrides
            .iter()
            .find(|entry| &entry.command == id)
            .map(|entry| entry.shortcuts.as_slice())
    }

    pub(super) fn validate_version(&self) -> Result<(), KeymapError> {
        if self.version != Self::VERSION {
            return Err(KeymapError::UnsupportedProfileVersion {
                found: self.version,
                supported: Self::VERSION,
            });
        }
        Ok(())
    }

    pub(super) fn from_sorted_overrides(overrides: Vec<KeymapOverride>) -> Self {
        Self {
            version: Self::VERSION,
            overrides,
        }
    }

    #[cfg(test)]
    pub(super) const fn with_version_for_test(version: u32) -> Self {
        Self {
            version,
            overrides: Vec::new(),
        }
    }
}

/// Transactional keymap validation failure.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum KeymapError {
    #[error("command id must not be empty")]
    EmptyCommandId,
    #[error(
        "command '{command}' cannot use {shortcut} because it is reserved for focus navigation"
    )]
    ReservedFocusNavigation {
        command: CommandId,
        shortcut: Shortcut,
    },
    #[error("profile contains command '{command}' more than once")]
    DuplicateCommand { command: CommandId },
    #[error(
        "shortcut {shortcut} is already registered by '{first}' and conflicts with '{second}' in one scope"
    )]
    ShortcutConflict {
        shortcut: Shortcut,
        first: CommandId,
        second: CommandId,
    },
    #[error("unsupported keymap profile version {found}; this build supports {supported}")]
    UnsupportedProfileVersion { found: u32, supported: u32 },
}

pub(super) fn validate_binding(id: &CommandId, shortcuts: &[Shortcut]) -> Result<(), KeymapError> {
    if !id.is_valid() {
        return Err(KeymapError::EmptyCommandId);
    }
    if let Some(shortcut) = shortcuts
        .iter()
        .find(|shortcut| shortcut.is_reserved_focus_navigation())
    {
        return Err(KeymapError::ReservedFocusNavigation {
            command: id.clone(),
            shortcut: shortcut.clone(),
        });
    }
    Ok(())
}
