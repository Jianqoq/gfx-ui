use std::{cell::Cell, rc::Rc};

use super::{
    Command, CommandId, CommandRegistry, KeymapError, KeymapProfile, Shortcut,
    registry::KeybindingChange,
};

/// Mutable view of the current window's user shortcut overrides.
///
/// Overrides are keyed by stable [`CommandId`]. An absent override uses each scoped command's
/// defaults, while an explicitly empty override leaves the command available without a shortcut.
/// Every mutation is validated transactionally against registered commands in that window.
pub struct Keymap<'a> {
    registry: &'a mut CommandRegistry,
    redraw_signal: &'a Rc<Cell<bool>>,
}

impl<'a> Keymap<'a> {
    pub(crate) fn new(
        registry: &'a mut CommandRegistry,
        redraw_signal: &'a Rc<Cell<bool>>,
    ) -> Self {
        Self {
            registry,
            redraw_signal,
        }
    }

    /// Replace the user bindings for `id` in presentation order.
    pub fn set(
        &mut self,
        id: impl Into<CommandId>,
        shortcuts: impl IntoIterator<Item = Shortcut>,
    ) -> Result<(), KeymapError> {
        if self.registry.set_keybindings(&id.into(), shortcuts)? == KeybindingChange::Changed {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Remove every shortcut while leaving the command available by ID and controls.
    pub fn unbind(&mut self, id: impl Into<CommandId>) -> Result<(), KeymapError> {
        if self.registry.unbind_keybindings(&id.into())? == KeybindingChange::Changed {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Remove the user override and restore each scoped command definition's defaults.
    pub fn reset(&mut self, id: impl Into<CommandId>) -> Result<(), KeymapError> {
        if self.registry.reset_keybindings(&id.into())? == KeybindingChange::Changed {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Return the explicit user override. `Some(&[])` means intentionally unbound.
    pub fn override_bindings(&self, id: &CommandId) -> Option<&[Shortcut]> {
        self.registry.keybinding_override(id)
    }

    /// Resolve a concrete command definition through this window's current override.
    pub fn effective_bindings<'b>(&'b self, command: &'b Command) -> &'b [Shortcut] {
        self.registry.effective_keybindings(command)
    }

    /// Capture every explicit override in deterministic command-ID order.
    pub fn profile(&self) -> KeymapProfile {
        self.registry.profile()
    }

    /// Replace all explicit overrides as one validated transaction.
    pub fn apply_profile(&mut self, profile: &KeymapProfile) -> Result<(), KeymapError> {
        if self.registry.apply_profile(profile)? == KeybindingChange::Changed {
            self.redraw_signal.set(true);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::input::{Key, NamedKey};

    use super::*;

    #[test]
    fn keymap_requests_redraw_only_when_an_override_changes() {
        let mut registry = CommandRegistry::default();
        let redraw = Rc::new(Cell::new(false));
        let binding = Shortcut::new(Key::Named(NamedKey::F6));
        let mut keymap = Keymap::new(&mut registry, &redraw);

        keymap.set("theme.toggle", [binding.clone()]).unwrap();
        assert!(redraw.replace(false));

        keymap.set("theme.toggle", [binding]).unwrap();
        assert!(!redraw.replace(false));

        keymap.reset("theme.toggle").unwrap();
        assert!(redraw.replace(false));
        keymap.reset("theme.toggle").unwrap();
        assert!(!redraw.get());
    }

    #[test]
    fn profile_application_requests_one_redraw_only_for_an_atomic_change() {
        let mut registry = CommandRegistry::default();
        let redraw = Rc::new(Cell::new(false));
        let mut profile = KeymapProfile::new();
        profile
            .set("theme.toggle", [Shortcut::new(Key::Named(NamedKey::F7))])
            .unwrap();
        let mut keymap = Keymap::new(&mut registry, &redraw);

        keymap.apply_profile(&profile).unwrap();
        assert!(redraw.replace(false));
        keymap.apply_profile(&profile).unwrap();
        assert!(!redraw.replace(false));

        keymap.apply_profile(&KeymapProfile::new()).unwrap();
        assert!(redraw.get());
    }
}
