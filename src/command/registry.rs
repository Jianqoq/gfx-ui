use fxhash::FxHashMap;

use super::{
    KeymapError, KeymapOverride, KeymapProfile, deduplicated_shortcuts, profile::validate_binding,
};

use crate::{
    command::{Command, CommandCatalog, CommandCatalogEntry, CommandId, Shortcut},
    ids::ElementId,
    input::{KeyInput, ModifiersState},
    layout::LayoutTree,
};

/// Window-owned registrations. Lookup remains outside frame/render hot paths.
#[derive(Default)]
pub(crate) struct CommandRegistry {
    bindings: FxHashMap<ElementId, Vec<Command>>,
    keybinding_overrides: FxHashMap<CommandId, Vec<Shortcut>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum KeybindingChange {
    Changed,
    Unchanged,
}

impl CommandRegistry {
    pub(crate) fn register(&mut self, owner: ElementId, command: &Command) -> anyhow::Result<()> {
        anyhow::ensure!(command.id().is_valid(), "command id must not be empty");
        validate_binding(command.id(), command.shortcut_bindings())?;
        if let Some(existing) = self
            .bindings
            .get(&owner)
            .into_iter()
            .flatten()
            .find(|existing| existing.id() == command.id())
        {
            anyhow::ensure!(
                existing.shares_definition_with(command),
                "command '{}' was registered twice with different definitions in one scope",
                command.id()
            );
            return Ok(());
        }
        self.validate_scope_bindings(owner, command.id(), self.effective_keybindings(command))?;
        self.bindings
            .entry(owner)
            .or_default()
            .push(command.clone());
        Ok(())
    }

    pub(crate) fn remove_owner(&mut self, owner: ElementId) {
        self.bindings.remove(&owner);
    }

    pub(super) fn set_keybindings(
        &mut self,
        id: &CommandId,
        shortcuts: impl IntoIterator<Item = Shortcut>,
    ) -> Result<KeybindingChange, KeymapError> {
        let normalized = deduplicated_shortcuts(shortcuts);
        if self.keybinding_override(id) == Some(normalized.as_slice()) {
            return Ok(KeybindingChange::Unchanged);
        }
        validate_binding(id, &normalized)?;
        self.validate_keybinding_change(id, Some(&normalized))?;
        self.keybinding_overrides.insert(id.clone(), normalized);
        Ok(KeybindingChange::Changed)
    }

    pub(super) fn unbind_keybindings(
        &mut self,
        id: &CommandId,
    ) -> Result<KeybindingChange, KeymapError> {
        self.set_keybindings(id, [])
    }

    pub(super) fn reset_keybindings(
        &mut self,
        id: &CommandId,
    ) -> Result<KeybindingChange, KeymapError> {
        validate_binding(id, &[])?;
        if self.keybinding_override(id).is_none() {
            return Ok(KeybindingChange::Unchanged);
        }
        self.validate_keybinding_change(id, None)?;
        self.keybinding_overrides.remove(id);
        Ok(KeybindingChange::Changed)
    }

    pub(crate) fn keybinding_override(&self, id: &CommandId) -> Option<&[Shortcut]> {
        self.keybinding_overrides.get(id).map(Vec::as_slice)
    }

    pub(crate) fn effective_keybindings<'a>(&'a self, command: &'a Command) -> &'a [Shortcut] {
        self.keybinding_override(command.id())
            .unwrap_or_else(|| command.shortcut_bindings())
    }

    pub(super) fn profile(&self) -> KeymapProfile {
        let mut overrides = self
            .keybinding_overrides
            .iter()
            .map(|(id, shortcuts)| KeymapOverride::new(id.clone(), shortcuts.clone()))
            .collect::<Vec<_>>();
        overrides.sort_by(|left, right| left.command_id().cmp(right.command_id()));
        KeymapProfile::from_sorted_overrides(overrides)
    }

    pub(super) fn apply_profile(
        &mut self,
        profile: &KeymapProfile,
    ) -> Result<KeybindingChange, KeymapError> {
        let candidate = self.validate_profile(profile)?;
        if candidate == self.keybinding_overrides {
            return Ok(KeybindingChange::Unchanged);
        }
        self.keybinding_overrides = candidate;
        Ok(KeybindingChange::Changed)
    }

    pub(crate) fn resolve_shortcut(
        &self,
        input: &KeyInput,
        modifiers: ModifiersState,
        tree: &LayoutTree,
        route_target: ElementId,
        boundary: ElementId,
        owner_available: impl Fn(ElementId) -> bool,
    ) -> Option<(Command, Shortcut)> {
        walk_route(tree, route_target, boundary, |owner| {
            if !owner_available(owner) {
                return None;
            }
            self.bindings
                .get(&owner)?
                .iter()
                .filter(|command| command.is_enabled())
                .filter_map(|command| {
                    self.effective_keybindings(command)
                        .iter()
                        .find(|shortcut| shortcut.matches(input, modifiers))
                        .map(|shortcut| (command, shortcut))
                })
                .min_by_key(|(_, shortcut)| shortcut.resolution_priority())
                .map(|(command, shortcut)| (command.clone(), shortcut.clone()))
        })
    }

    pub(crate) fn resolve_id(
        &self,
        id: &CommandId,
        tree: &LayoutTree,
        route_target: ElementId,
        boundary: ElementId,
        owner_available: impl Fn(ElementId) -> bool,
    ) -> Option<Command> {
        self.resolve_command(tree, route_target, boundary, owner_available, |command| {
            command.id() == id
        })
    }

    pub(crate) fn catalog(
        &self,
        tree: &LayoutTree,
        route_target: ElementId,
        boundary: ElementId,
        owner_available: impl Fn(ElementId) -> bool,
    ) -> CommandCatalog {
        let mut entries = Vec::<CommandCatalogEntry>::new();
        walk_route_all(tree, route_target, boundary, |owner| {
            if !owner_available(owner) {
                return;
            }
            for command in self.bindings.get(&owner).into_iter().flatten() {
                entries.push(self.catalog_entry(command));
            }
        });
        CommandCatalog::from_entries(entries)
    }

    fn resolve_command(
        &self,
        tree: &LayoutTree,
        route_target: ElementId,
        boundary: ElementId,
        owner_available: impl Fn(ElementId) -> bool,
        matches: impl Fn(&Command) -> bool,
    ) -> Option<Command> {
        walk_route(tree, route_target, boundary, |owner| {
            if !owner_available(owner) {
                return None;
            }
            self.bindings
                .get(&owner)?
                .iter()
                .find(|command| command.is_enabled() && matches(command))
                .cloned()
        })
    }

    fn catalog_entry(&self, command: &Command) -> CommandCatalogEntry {
        CommandCatalogEntry::new(
            command.clone(),
            self.effective_keybindings(command).iter().cloned(),
        )
    }

    fn validate_keybinding_change(
        &self,
        id: &CommandId,
        replacement: Option<&[Shortcut]>,
    ) -> Result<(), KeymapError> {
        for (owner, commands) in &self.bindings {
            for command in commands.iter().filter(|command| command.id() == id) {
                let candidate = replacement.unwrap_or_else(|| command.shortcut_bindings());
                self.validate_scope_bindings(*owner, id, candidate)?;
            }
        }
        Ok(())
    }

    fn validate_scope_bindings(
        &self,
        owner: ElementId,
        id: &CommandId,
        candidate: &[Shortcut],
    ) -> Result<(), KeymapError> {
        let Some(commands) = self.bindings.get(&owner) else {
            return Ok(());
        };
        if let Some((shortcut, existing)) = candidate.iter().find_map(|shortcut| {
            commands
                .iter()
                .filter(|existing| existing.id() != id)
                .find(|existing| self.effective_keybindings(existing).contains(shortcut))
                .map(|existing| (shortcut, existing))
        }) {
            return Err(KeymapError::ShortcutConflict {
                shortcut: shortcut.clone(),
                first: existing.id().clone(),
                second: id.clone(),
            });
        }
        Ok(())
    }

    fn validate_profile(
        &self,
        profile: &KeymapProfile,
    ) -> Result<FxHashMap<CommandId, Vec<Shortcut>>, KeymapError> {
        profile.validate_version()?;
        let mut candidate = FxHashMap::default();
        for entry in profile.overrides() {
            let id = entry.command_id();
            let shortcuts = deduplicated_shortcuts(entry.shortcut_bindings().iter().cloned());
            validate_binding(id, &shortcuts)?;
            if candidate.insert(id.clone(), shortcuts).is_some() {
                return Err(KeymapError::DuplicateCommand {
                    command: id.clone(),
                });
            }
        }
        for commands in self.bindings.values() {
            let mut claimed = FxHashMap::<Shortcut, CommandId>::default();
            for command in commands {
                let shortcuts = candidate
                    .get(command.id())
                    .map(Vec::as_slice)
                    .unwrap_or_else(|| command.shortcut_bindings());
                for shortcut in shortcuts {
                    if let Some(first) = claimed.get(shortcut)
                        && first != command.id()
                    {
                        return Err(KeymapError::ShortcutConflict {
                            shortcut: shortcut.clone(),
                            first: first.clone(),
                            second: command.id().clone(),
                        });
                    }
                    claimed.insert(shortcut.clone(), command.id().clone());
                }
            }
        }
        Ok(candidate)
    }

    #[cfg(test)]
    pub(super) fn keybinding_overrides_is_empty(&self) -> bool {
        self.keybinding_overrides.is_empty()
    }
}

fn walk_route_all(
    tree: &LayoutTree,
    route_target: ElementId,
    boundary: ElementId,
    mut visit: impl FnMut(ElementId),
) {
    let Ok(node) = tree.node(route_target) else {
        return;
    };
    if !node.ancestors().any(|node| node.id() == boundary) {
        return;
    }
    for node in node.ancestors() {
        let id = node.id();
        visit(id);
        if id == boundary {
            break;
        }
    }
}

fn walk_route<T>(
    tree: &LayoutTree,
    route_target: ElementId,
    boundary: ElementId,
    mut find: impl FnMut(ElementId) -> Option<T>,
) -> Option<T> {
    let Ok(node) = tree.node(route_target) else {
        return None;
    };
    let mut found = None;
    for node in node.ancestors() {
        let id = node.id();
        if found.is_none() {
            found = find(id);
        }
        if id == boundary {
            return found;
        }
    }
    None
}
