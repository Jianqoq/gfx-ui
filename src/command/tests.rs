use super::*;
use crate::{
    ids::ElementId,
    input::{Key, KeyCode, KeyInput, ModifiersState, NamedKey, PhysicalKey},
    layout::LayoutTree,
    var::StateCell,
};

fn id(value: u64) -> ElementId {
    ElementId::new(value)
}

fn tree() -> (LayoutTree, [ElementId; 4]) {
    let mut tree = LayoutTree::new();
    let ids = std::array::from_fn(|_| tree.new_leaf(crate::layout::Style::default()).unwrap());
    tree.add_child(ids[0], ids[1]).unwrap();
    tree.add_child(ids[1], ids[2]).unwrap();
    tree.add_child(ids[0], ids[3]).unwrap();
    (tree, ids)
}

fn command(name: &str, shortcut: Shortcut) -> Command {
    Command::new(name, name, |_| Ok(())).shortcut(shortcut)
}

#[test]
fn shortcut_matches_exact_modifiers_and_owns_its_complete_key_transaction() {
    let shortcut = Shortcut::new(Key::Character("s".into())).control();
    assert!(shortcut.matches(
        &KeyInput::pressed(Key::Character("S".into())),
        ModifiersState::CONTROL
    ));
    assert!(!shortcut.matches(
        &KeyInput::released(Key::Character("s".into())),
        ModifiersState::CONTROL
    ));
    assert!(!shortcut.matches(
        &KeyInput::pressed(Key::Character("s".into())).repeat(true),
        ModifiersState::CONTROL
    ));
    assert!(!shortcut.matches(
        &KeyInput::pressed(Key::Character("s".into())),
        ModifiersState::CONTROL | ModifiersState::SHIFT
    ));
    assert!(!Shortcut::new(Key::Character("@".into())).matches(
        &KeyInput::pressed(Key::Character("@".into())),
        ModifiersState::ALT_GRAPH
    ));
    // The UI uses this identity match to consume repeat/release after owning key-down.
    assert!(shortcut.matches_key(&KeyInput::released(Key::Character("S".into()))));
}

#[test]
fn alt_graph_shortcuts_have_an_unambiguous_label() {
    assert_eq!(
        Shortcut::new(Key::Character("@".into()))
            .alt_graph()
            .to_string(),
        "AltGr+@"
    );
}

#[test]
fn focused_descendant_prefers_the_nearest_enabled_scope() {
    let (tree, [root_id, local_id, target_id, _]) = tree();
    let shortcut = Shortcut::new(Key::Character("s".into())).control();
    let root = command("root", shortcut.clone());
    let local = command("local", shortcut.clone());
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &root).unwrap();
    registry.register(local_id, &local).unwrap();

    let resolve = || {
        registry.resolve_shortcut(
            &KeyInput::pressed(Key::Character("s".into())),
            ModifiersState::CONTROL,
            &tree,
            target_id,
            root_id,
            |_| true,
        )
    };
    assert_eq!(resolve().unwrap().0.id(), local.id());
    local.set_enabled(false);
    assert_eq!(resolve().unwrap().0.id(), root.id());
}

#[test]
fn active_scope_boundary_excludes_window_commands() {
    let (tree, [root_id, dialog_id, target_id, _]) = tree();
    let shortcut = Shortcut::new(Key::Named(NamedKey::F1));
    let mut registry = CommandRegistry::default();
    registry
        .register(root_id, &command("window", shortcut.clone()))
        .unwrap();
    registry
        .register(dialog_id, &command("dialog", shortcut))
        .unwrap();

    let resolved = registry
        .resolve_shortcut(
            &KeyInput::pressed(Key::Named(NamedKey::F1)),
            ModifiersState::empty(),
            &tree,
            target_id,
            dialog_id,
            |_| true,
        )
        .unwrap();
    assert_eq!(resolved.0.id().as_str(), "dialog");
}

#[test]
fn duplicate_shortcut_in_one_scope_is_rejected() {
    let shortcut = Shortcut::new(Key::Character("x".into())).control();
    let mut registry = CommandRegistry::default();
    registry
        .register(id(1), &command("cut", shortcut.clone()))
        .unwrap();
    let error = registry
        .register(id(1), &command("other", shortcut))
        .unwrap_err();
    assert!(error.to_string().contains("already registered"));
}

#[test]
fn focus_navigation_shortcuts_are_rejected_instead_of_becoming_unreachable() {
    let mut registry = CommandRegistry::default();
    for shortcut in [
        Shortcut::new(Key::Named(NamedKey::Tab)),
        Shortcut::new(Key::Named(NamedKey::Tab)).shift(),
        Shortcut::new(KeyCode::Tab),
    ] {
        let error = registry
            .register(id(1), &command("unreachable", shortcut))
            .unwrap_err();
        assert!(error.to_string().contains("focus navigation"));
    }

    registry
        .register(
            id(1),
            &command(
                "switch-tab",
                Shortcut::new(Key::Named(NamedKey::Tab)).control(),
            ),
        )
        .unwrap();
}

#[test]
fn logical_shortcut_wins_a_runtime_overlap_with_a_physical_shortcut() {
    let (tree, [root_id, _, _, _]) = tree();
    let mut registry = CommandRegistry::default();
    registry
        .register(
            root_id,
            &command("physical", Shortcut::new(KeyCode::KeyA).control()),
        )
        .unwrap();
    registry
        .register(
            root_id,
            &command(
                "logical",
                Shortcut::new(Key::Character("a".into())).control(),
            ),
        )
        .unwrap();

    let (resolved, _) = registry
        .resolve_shortcut(
            &KeyInput::pressed(Key::Character("a".into()))
                .with_physical_key(PhysicalKey::Code(KeyCode::KeyA)),
            ModifiersState::CONTROL,
            &tree,
            root_id,
            root_id,
            |_| true,
        )
        .unwrap();

    assert_eq!(resolved.id().as_str(), "logical");
}

#[test]
fn every_command_shortcut_resolves_and_reports_the_matched_gesture() {
    let (tree, [root_id, _, _, _]) = tree();
    let control_y = Shortcut::new(Key::Character("y".into())).control();
    let control_shift_z = Shortcut::new(Key::Character("z".into())).control().shift();
    let redo = Command::new("edit.redo", "Redo", |_| Ok(()))
        .shortcut(control_y.clone())
        .shortcut(control_shift_z.clone())
        .shortcut(control_y.clone());
    assert_eq!(
        redo.shortcut_bindings(),
        &[control_y.clone(), control_shift_z.clone()]
    );

    let mut registry = CommandRegistry::default();
    registry.register(root_id, &redo).unwrap();
    for (input, modifiers, expected) in [
        (
            KeyInput::pressed(Key::Character("y".into())),
            ModifiersState::CONTROL,
            control_y,
        ),
        (
            KeyInput::pressed(Key::Character("z".into())),
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            control_shift_z,
        ),
    ] {
        let (command, matched) = registry
            .resolve_shortcut(&input, modifiers, &tree, root_id, root_id, |_| true)
            .unwrap();
        assert_eq!(command.id(), redo.id());
        assert_eq!(matched, expected);
    }
}

#[test]
fn secondary_shortcut_conflicts_are_rejected_in_one_scope() {
    let control_y = Shortcut::new(Key::Character("y".into())).control();
    let control_shift_z = Shortcut::new(Key::Character("z".into())).control().shift();
    let mut registry = CommandRegistry::default();
    registry
        .register(
            id(1),
            &Command::new("edit.redo", "Redo", |_| Ok(()))
                .shortcut(control_y)
                .shortcut(control_shift_z.clone()),
        )
        .unwrap();

    let error = registry
        .register(id(1), &command("other", control_shift_z))
        .unwrap_err();
    assert!(error.to_string().contains("already registered"));
}

#[test]
fn checked_and_presentation_state_are_shared_by_command_clones() {
    let command = Command::new("view.grid", "Grid", |_| Ok(())).checkable(false);
    let clone = command.clone();
    command.set_label("Grid view");
    command.set_enabled(false);
    assert_eq!(clone.label().get_ref().as_str(), "Grid view");
    assert!(!clone.is_enabled());
    assert_eq!(clone.checked().map(StateCell::get_val), Some(false));
}

#[test]
fn disabled_command_does_not_toggle_or_begin_an_action() {
    let command = Command::new("view.grid", "Grid", |_| Ok(())).checkable(false);
    command.set_enabled(false);
    let mut called = false;
    assert!(
        !command
            .run_invocation(|| {
                called = true;
                Ok(())
            })
            .unwrap()
    );
    assert!(!called);
    assert_eq!(command.checked().map(StateCell::get_val), Some(false));
}

#[test]
fn failed_checkable_command_rolls_back_its_checked_state() {
    let command = Command::new("view.grid", "Grid", |_| Ok(())).checkable(false);
    let error = command
        .run_invocation(|| {
            assert_eq!(command.checked().map(StateCell::get_val), Some(true));
            anyhow::bail!("application rejected the change")
        })
        .unwrap_err();
    assert!(error.to_string().contains("rejected"));
    assert_eq!(command.checked().map(StateCell::get_val), Some(false));

    assert!(command.run_invocation(|| Ok(())).unwrap());
    assert_eq!(command.checked().map(StateCell::get_val), Some(true));
}

#[test]
fn duplicate_id_with_a_different_definition_is_rejected() {
    let mut registry = CommandRegistry::default();
    registry
        .register(id(1), &Command::new("file.save", "Save", |_| Ok(())))
        .unwrap();
    let error = registry
        .register(id(1), &Command::new("file.save", "Other save", |_| Ok(())))
        .unwrap_err();
    assert!(error.to_string().contains("different definitions"));
}

#[test]
fn duplicate_id_with_replaced_reactive_state_is_rejected() {
    let enabled = StateCell::new(false);
    let original = Command::new("file.save", "Save", |_| Ok(()));
    let different_state = original.clone().with_enabled_state(&enabled);
    let mut registry = CommandRegistry::default();
    registry.register(id(1), &original).unwrap();

    let error = registry.register(id(1), &different_state).unwrap_err();

    assert!(error.to_string().contains("different definitions"));
}

#[test]
fn registering_a_true_command_clone_twice_is_idempotent() {
    let command = Command::new("file.save", "Save", |_| Ok(()))
        .shortcut(Shortcut::new(Key::Character("s".into())).control())
        .checkable(false);
    let mut registry = CommandRegistry::default();

    registry.register(id(1), &command).unwrap();
    registry.register(id(1), &command.clone()).unwrap();
}

#[test]
fn removing_a_scope_removes_its_command_bindings() {
    let (tree, [root_id, _, _, _]) = tree();
    let shortcut = Shortcut::new(Key::Named(NamedKey::F2));
    let mut registry = CommandRegistry::default();
    registry
        .register(root_id, &command("rename", shortcut.clone()))
        .unwrap();
    registry.remove_owner(root_id);

    assert!(
        registry
            .resolve_shortcut(
                &KeyInput::pressed(Key::Named(NamedKey::F2)),
                ModifiersState::empty(),
                &tree,
                root_id,
                root_id,
                |_| true,
            )
            .is_none()
    );
}

#[test]
fn command_can_share_an_external_availability_state() {
    let enabled = StateCell::new(false);
    let command =
        Command::new("test.shared-enabled", "Shared", |_| Ok(())).with_enabled_state(&enabled);

    assert!(!command.is_enabled());
    enabled.set(true);
    assert!(command.is_enabled());
    command.set_enabled(false);
    assert!(!enabled.get_val());
}

#[test]
fn checkable_command_can_share_application_owned_state() {
    let checked = StateCell::new(false);
    let command = Command::new("view.grid", "Grid", |_| Ok(())).with_checked_state(&checked);

    command.run_invocation(|| Ok(())).unwrap();
    assert!(checked.get_val());
    checked.set(false);
    assert_eq!(command.checked().map(StateCell::get_val), Some(false));
}

#[test]
fn command_can_share_an_application_owned_label() {
    let label = State::new("Grid".to_string());
    let command = Command::new("view.grid", "unused", |_| Ok(())).with_label_state(&label);

    label.set("Grid view".to_string());
    assert_eq!(command.label().get_ref().as_str(), "Grid view");
}

#[test]
fn command_keywords_are_deduplicated_and_ignore_empty_values() {
    let command = Command::new("workspace.open", "Open workspace", |_| Ok(()))
        .keywords(["project", " folder ", "project", ""]);

    assert_eq!(
        command
            .search_keywords()
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>(),
        ["project", "folder"]
    );
}

#[test]
fn command_group_is_trimmed_and_empty_groups_remain_ungrouped() {
    let grouped = Command::new("file.open", "Open", |_| Ok(())).group(" File ");
    let ungrouped = Command::new("file.close", "Close", |_| Ok(())).group("   ");

    assert_eq!(grouped.group_name(), Some("File"));
    assert_eq!(ungrouped.group_name(), None);
}

#[test]
fn catalog_uses_the_effective_scoped_definition_for_each_id() {
    let (tree, [root_id, local_id, target_id, _]) = tree();
    let root_save = Command::new("file.save", "Save globally", |_| Ok(()));
    let local_save = Command::new("file.save", "Save locally", |_| Ok(()));
    let local_close = Command::new("file.close", "Close", |_| Ok(()));
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &root_save).unwrap();
    registry.register(local_id, &local_save).unwrap();
    registry.register(local_id, &local_close).unwrap();

    let catalog = registry.catalog(&tree, target_id, root_id, |_| true);

    assert_eq!(catalog.len(), 2);
    assert_eq!(
        catalog.entries()[0].command().label().get_ref().as_str(),
        "Save locally"
    );
    assert_eq!(catalog.entries()[1].command().id().as_str(), "file.close");
}

#[test]
fn catalog_keeps_disabled_commands_but_matches_enabled_id_fallback() {
    let (tree, [root_id, local_id, target_id, _]) = tree();
    let root_save = Command::new("file.save", "Save globally", |_| Ok(()));
    let local_save = Command::new("file.save", "Save locally", |_| Ok(()));
    let disabled_only = Command::new("file.export", "Export", |_| Ok(()));
    local_save.set_enabled(false);
    disabled_only.set_enabled(false);
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &root_save).unwrap();
    registry.register(local_id, &local_save).unwrap();
    registry.register(local_id, &disabled_only).unwrap();

    let catalog = registry.catalog(&tree, target_id, root_id, |_| true);

    assert_eq!(
        catalog.entries()[0].command().label().get_ref().as_str(),
        "Save globally"
    );
    assert_eq!(catalog.entries()[1].command().id().as_str(), "file.export");
    assert!(!catalog.entries()[1].command().is_enabled());
}

#[test]
fn explicit_catalogs_normalize_duplicate_ids_with_enabled_fallback() {
    let disabled = Command::new("file.save", "Unavailable local save", |_| Ok(()));
    disabled.set_enabled(false);
    let enabled = Command::new("file.save", "Available root save", |_| Ok(()));
    let other = Command::new("file.open", "Open", |_| Ok(()));

    let catalog = CommandCatalog::from_commands([disabled, enabled.clone(), other]);

    assert_eq!(catalog.len(), 2);
    assert!(
        catalog.entries()[0]
            .command()
            .shares_definition_with(&enabled)
    );
    assert_eq!(catalog.entries()[1].command().id().as_str(), "file.open");
}

#[test]
fn explicit_catalogs_keep_the_first_enabled_definition_for_one_id() {
    let first = Command::new("file.save", "Nearest", |_| Ok(()));
    let second = Command::new("file.save", "Farther", |_| Ok(()));

    let catalog = CommandCatalog::from_commands([first.clone(), second]);

    assert_eq!(catalog.len(), 1);
    assert!(
        catalog.entries()[0]
            .command()
            .shares_definition_with(&first)
    );
}

#[test]
fn catalog_excludes_unavailable_owners_and_commands_outside_the_boundary() {
    let (tree, [root_id, local_id, target_id, _]) = tree();
    let mut registry = CommandRegistry::default();
    registry
        .register(root_id, &Command::new("window.root", "Root", |_| Ok(())))
        .unwrap();
    registry
        .register(local_id, &Command::new("dialog.local", "Local", |_| Ok(())))
        .unwrap();
    registry
        .register(
            target_id,
            &Command::new("target.hidden", "Hidden", |_| Ok(())),
        )
        .unwrap();

    let catalog = registry.catalog(&tree, target_id, local_id, |owner| owner != target_id);

    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog.entries()[0].command().id().as_str(), "dialog.local");
}

#[test]
fn catalog_is_empty_when_the_requested_boundary_is_not_an_ancestor() {
    let (tree, [root_id, _, target_id, sibling_id]) = tree();
    let mut registry = CommandRegistry::default();
    registry
        .register(root_id, &Command::new("window.root", "Root", |_| Ok(())))
        .unwrap();

    let catalog = registry.catalog(&tree, target_id, sibling_id, |_| true);

    assert!(catalog.is_empty());
}

#[test]
fn keymap_override_drives_routing_and_catalog_presentation() {
    let (tree, [root_id, _, _, _]) = tree();
    let default = Shortcut::new(Key::Character("s".into())).control();
    let replacement = Shortcut::new(Key::Character("s".into())).control().shift();
    let save = command("file.save", default.clone());
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &save).unwrap();

    registry
        .set_keybindings(save.id(), [replacement.clone()])
        .unwrap();

    assert!(
        registry
            .resolve_shortcut(
                &KeyInput::pressed(Key::Character("s".into())),
                ModifiersState::CONTROL,
                &tree,
                root_id,
                root_id,
                |_| true,
            )
            .is_none()
    );
    assert_eq!(
        registry
            .resolve_shortcut(
                &KeyInput::pressed(Key::Character("s".into())),
                ModifiersState::CONTROL | ModifiersState::SHIFT,
                &tree,
                root_id,
                root_id,
                |_| true,
            )
            .unwrap()
            .1,
        replacement
    );
    assert_eq!(
        registry
            .catalog(&tree, root_id, root_id, |_| true)
            .entries()[0]
            .shortcut_bindings(),
        &[replacement]
    );
}

#[test]
fn keymap_can_unbind_and_restore_command_defaults() {
    let (tree, [root_id, _, _, _]) = tree();
    let default = Shortcut::new(Key::Named(NamedKey::F2));
    let rename = command("file.rename", default.clone());
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &rename).unwrap();

    registry.unbind_keybindings(rename.id()).unwrap();
    assert_eq!(registry.effective_keybindings(&rename), &[] as &[Shortcut]);
    assert!(
        registry
            .resolve_shortcut(
                &KeyInput::pressed(Key::Named(NamedKey::F2)),
                ModifiersState::empty(),
                &tree,
                root_id,
                root_id,
                |_| true,
            )
            .is_none()
    );

    registry.reset_keybindings(rename.id()).unwrap();
    assert_eq!(registry.effective_keybindings(&rename), &[default]);
}

#[test]
fn conflicting_keymap_update_is_rejected_without_changing_previous_bindings() {
    let root_id = id(1);
    let save_shortcut = Shortcut::new(Key::Character("s".into())).control();
    let open_shortcut = Shortcut::new(Key::Character("o".into())).control();
    let replacement = Shortcut::new(Key::Character("p".into())).control();
    let save = command("file.save", save_shortcut);
    let open = command("file.open", open_shortcut.clone());
    let print = command("file.print", replacement.clone());
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &save).unwrap();
    registry.register(root_id, &open).unwrap();
    registry.register(root_id, &print).unwrap();
    registry
        .set_keybindings(open.id(), [replacement])
        .unwrap_err();

    assert_eq!(registry.effective_keybindings(&open), &[open_shortcut]);
    assert!(registry.keybinding_override(open.id()).is_none());
}

#[test]
fn keymap_override_is_global_by_command_id_but_preserves_scoped_shadowing() {
    let (tree, [root_id, local_id, target_id, _]) = tree();
    let default = Shortcut::new(Key::Named(NamedKey::F2));
    let replacement = Shortcut::new(Key::Named(NamedKey::F3));
    let root = command("file.rename", default.clone());
    let local = command("file.rename", default);
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &root).unwrap();
    registry.register(local_id, &local).unwrap();

    registry
        .set_keybindings(root.id(), [replacement.clone()])
        .unwrap();
    let (resolved, matched) = registry
        .resolve_shortcut(
            &KeyInput::pressed(Key::Named(NamedKey::F3)),
            ModifiersState::empty(),
            &tree,
            target_id,
            root_id,
            |_| true,
        )
        .unwrap();

    assert_eq!(resolved.label().get_ref().as_str(), "file.rename");
    assert!(resolved.shares_definition_with(&local));
    assert_eq!(matched, replacement);
}

#[test]
fn keymap_rejects_reserved_focus_navigation_before_or_after_registration() {
    let mut registry = CommandRegistry::default();
    let tab = Shortcut::new(Key::Named(NamedKey::Tab));
    let error = registry
        .set_keybindings(&CommandId::from("focus.break"), [tab])
        .unwrap_err();
    assert!(error.to_string().contains("focus navigation"));

    registry
        .set_keybindings(
            &CommandId::from("file.save"),
            [Shortcut::new(Key::Character("x".into())).control()],
        )
        .unwrap();
    let save = command(
        "file.save",
        Shortcut::new(Key::Character("s".into())).control(),
    );
    registry.register(id(1), &save).unwrap();
    let error = registry
        .set_keybindings(
            save.id(),
            [Shortcut::new(Key::Named(NamedKey::Tab)).shift()],
        )
        .unwrap_err();
    assert!(error.to_string().contains("focus navigation"));
    assert_eq!(
        registry.effective_keybindings(&save),
        &[Shortcut::new(Key::Character("x".into())).control()]
    );
}

#[test]
fn conflicting_reset_is_rejected_without_discarding_the_override() {
    let owner = id(1);
    let first_default = Shortcut::new(Key::Named(NamedKey::F1));
    let first_override = Shortcut::new(Key::Named(NamedKey::F3));
    let first = command("first", first_default.clone());
    let second = command("second", Shortcut::new(Key::Named(NamedKey::F2)));
    let mut registry = CommandRegistry::default();
    registry.register(owner, &first).unwrap();
    registry.register(owner, &second).unwrap();
    registry
        .set_keybindings(first.id(), [first_override.clone()])
        .unwrap();
    registry
        .set_keybindings(second.id(), [first_default])
        .unwrap();

    let error = registry.reset_keybindings(first.id()).unwrap_err();

    assert!(error.to_string().contains("second"));
    assert_eq!(registry.effective_keybindings(&first), &[first_override]);
}

#[test]
fn profile_atomically_swaps_two_registered_shortcuts() {
    let owner = id(1);
    let first = command("first", Shortcut::new(Key::Named(NamedKey::F1)));
    let second = command("second", Shortcut::new(Key::Named(NamedKey::F2)));
    let mut registry = CommandRegistry::default();
    registry.register(owner, &first).unwrap();
    registry.register(owner, &second).unwrap();
    let mut profile = KeymapProfile::new();
    profile
        .set("first", [Shortcut::new(Key::Named(NamedKey::F2))])
        .unwrap();
    profile
        .set("second", [Shortcut::new(Key::Named(NamedKey::F1))])
        .unwrap();

    registry.apply_profile(&profile).unwrap();

    assert_eq!(
        registry.effective_keybindings(&first),
        &[Shortcut::new(Key::Named(NamedKey::F2))]
    );
    assert_eq!(
        registry.effective_keybindings(&second),
        &[Shortcut::new(Key::Named(NamedKey::F1))]
    );
}

#[test]
fn invalid_profile_rolls_back_every_override() {
    let owner = id(1);
    let first = command("first", Shortcut::new(Key::Named(NamedKey::F1)));
    let second = command("second", Shortcut::new(Key::Named(NamedKey::F2)));
    let retained = Shortcut::new(Key::Named(NamedKey::F3));
    let conflicting = Shortcut::new(Key::Named(NamedKey::F4));
    let mut registry = CommandRegistry::default();
    registry.register(owner, &first).unwrap();
    registry.register(owner, &second).unwrap();
    registry
        .set_keybindings(first.id(), [retained.clone()])
        .unwrap();
    let mut profile = KeymapProfile::new();
    profile.set("first", [conflicting.clone()]).unwrap();
    profile.set("second", [conflicting]).unwrap();

    let error = registry.apply_profile(&profile).unwrap_err();

    assert!(matches!(error, KeymapError::ShortcutConflict { .. }));
    assert_eq!(registry.effective_keybindings(&first), &[retained]);
    assert!(registry.keybinding_override(second.id()).is_none());
}

#[test]
fn profile_json_round_trip_is_stable_and_preserves_explicit_unbinds() {
    let mut profile = KeymapProfile::new();
    profile
        .set(
            "view.sidebar",
            [Shortcut::new(Key::Character("b".into())).control()],
        )
        .unwrap();
    profile.unbind("file.export").unwrap();

    let json = serde_json::to_string_pretty(&profile).unwrap();
    let restored: KeymapProfile = serde_json::from_str(&json).unwrap();

    assert_eq!(restored, profile);
    assert_eq!(
        restored.override_bindings(&CommandId::from("file.export")),
        Some(&[] as &[Shortcut])
    );
}

#[test]
fn profile_rejects_unknown_versions_before_mutating_the_registry() {
    let mut registry = CommandRegistry::default();
    let profile = KeymapProfile::with_version_for_test(KeymapProfile::VERSION + 1);

    let error = registry.apply_profile(&profile).unwrap_err();

    assert_eq!(
        error,
        KeymapError::UnsupportedProfileVersion {
            found: KeymapProfile::VERSION + 1,
            supported: KeymapProfile::VERSION,
        }
    );
    assert!(registry.keybinding_overrides_is_empty());
}

#[test]
fn deserialized_duplicate_profile_entries_are_rejected_before_mutation() {
    let mut registry = CommandRegistry::default();
    let profile = KeymapProfile::new();
    let mut json = serde_json::to_value(&profile).unwrap();
    let entry = serde_json::to_value({
        let mut profile = KeymapProfile::new();
        profile
            .set("theme.toggle", [Shortcut::new(Key::Named(NamedKey::F7))])
            .unwrap();
        profile.overrides()[0].clone()
    })
    .unwrap();
    json["overrides"] = serde_json::Value::Array(vec![entry.clone(), entry]);
    let duplicate: KeymapProfile = serde_json::from_value(json).unwrap();

    let error = registry.apply_profile(&duplicate).unwrap_err();

    assert_eq!(
        error,
        KeymapError::DuplicateCommand {
            command: CommandId::from("theme.toggle")
        }
    );
    assert!(registry.keybinding_overrides_is_empty());
}

#[test]
fn registry_profiles_use_deterministic_command_id_order() {
    let mut registry = CommandRegistry::default();
    registry
        .set_keybindings(
            &CommandId::from("view.zoom"),
            [Shortcut::new(Key::Named(NamedKey::F8))],
        )
        .unwrap();
    registry
        .set_keybindings(
            &CommandId::from("file.open"),
            [Shortcut::new(Key::Named(NamedKey::F7))],
        )
        .unwrap();

    let profile = registry.profile();
    let ids = profile
        .overrides()
        .iter()
        .map(|entry| entry.command_id().as_str())
        .collect::<Vec<_>>();

    assert_eq!(ids, ["file.open", "view.zoom"]);
}

#[test]
fn profiles_preserve_overrides_for_commands_not_currently_registered() {
    let shortcut = Shortcut::new(Key::Named(NamedKey::F9));
    let mut profile = KeymapProfile::new();
    profile
        .set("plugin.temporarily_unavailable", [shortcut.clone()])
        .unwrap();
    let mut registry = CommandRegistry::default();

    registry.apply_profile(&profile).unwrap();

    assert_eq!(
        registry
            .profile()
            .override_bindings(&CommandId::from("plugin.temporarily_unavailable")),
        Some(&[shortcut][..])
    );
}

#[test]
fn deserialized_character_shortcuts_are_normalized_before_routing() {
    let (tree, [root_id, _, _, _]) = tree();
    let command = command(
        "editor.format",
        Shortcut::new(Key::Character("f".into())).control(),
    );
    let mut registry = CommandRegistry::default();
    registry.register(root_id, &command).unwrap();
    let profile: KeymapProfile = serde_json::from_value(serde_json::json!({
        "version": KeymapProfile::VERSION,
        "overrides": [{
            "command": "editor.format",
            "shortcuts": [{
                "key": { "Logical": { "Character": "K" } },
                "modifiers": "CONTROL"
            }]
        }]
    }))
    .unwrap();

    registry.apply_profile(&profile).unwrap();

    let resolved = registry.resolve_shortcut(
        &KeyInput::pressed(Key::Character("k".into())),
        ModifiersState::CONTROL,
        &tree,
        root_id,
        root_id,
        |_| true,
    );
    assert!(resolved.is_some());
    assert_eq!(
        registry.profile().overrides()[0].shortcut_bindings(),
        &[Shortcut::new(Key::Character("k".into())).control()]
    );
}

#[test]
fn page_shortcuts_can_leave_text_editing_keys_to_the_focused_editor() {
    let command = Command::new("page.draw", "Draw", |_| Ok(()));
    assert!(command.shortcut_available_for_text_input(true));
    let command = command.allow_shortcuts_in_text_inputs(false);
    assert!(!command.shortcut_available_for_text_input(true));
    assert!(command.shortcut_available_for_text_input(false));
    assert!(
        command.is_enabled(),
        "explicit invocation retains its availability"
    );
}
