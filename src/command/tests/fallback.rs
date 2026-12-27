//! Default document commands must never replace authored control/application commands.
use super::{command, tree};
use crate::{
    command::{Command, CommandId, CommandRegistry, KeymapProfile, Shortcut},
    input::{Key, KeyInput, ModifiersState, NamedKey},
};
use std::rc::Rc;

fn copy(id: &str) -> Command {
    command(id, Shortcut::new(Key::Character("c".into())).control())
}
fn input() -> KeyInput {
    KeyInput::pressed(Key::Character("c".into()))
}

#[test]
fn authored_and_fallback_definitions_coexist_at_one_owner_in_either_registration_order() {
    let (tree, [root, _, target, _]) = tree();
    for fallback_first in [false, true] {
        let mut registry = CommandRegistry::default();
        let default = copy("edit.copy");
        let authored = copy("edit.copy");
        if fallback_first {
            registry.register_fallback(root, &default).unwrap();
        }
        registry.register(root, &authored).unwrap();
        registry.register_fallback(root, &default).unwrap();
        assert!(
            registry
                .resolve_id(authored.id(), &tree, target, root, |_| true)
                .unwrap()
                .shares_definition_with(&authored)
        );
        assert!(
            registry
                .resolve_shortcut(
                    &input(),
                    ModifiersState::CONTROL,
                    &tree,
                    target,
                    root,
                    |_| true
                )
                .unwrap()
                .0
                .shares_definition_with(&authored)
        );
        let catalog = registry.catalog(&tree, target, root, |_| true);
        assert_eq!(catalog.len(), 1);
        assert!(
            catalog.entries()[0]
                .command()
                .shares_definition_with(&authored)
        );
    }
}

#[test]
fn a_nearby_default_never_preempts_a_farther_authored_command_even_when_disabled() {
    let (tree, [root, local, target, _]) = tree();
    let authored = copy("edit.copy");
    let default = copy("edit.copy");
    let mut registry = CommandRegistry::default();
    registry.register(root, &authored).unwrap();
    registry.register_fallback(local, &default).unwrap();
    assert!(
        registry
            .resolve_shortcut(
                &input(),
                ModifiersState::CONTROL,
                &tree,
                target,
                root,
                |_| true
            )
            .unwrap()
            .0
            .shares_definition_with(&authored)
    );
    authored.set_enabled(false);
    assert!(
        registry
            .resolve_shortcut(
                &input(),
                ModifiersState::CONTROL,
                &tree,
                target,
                root,
                |_| true
            )
            .is_none()
    );
    assert!(
        registry
            .resolve_id(authored.id(), &tree, target, root, |_| true)
            .is_none()
    );
    let catalog = registry.catalog(&tree, target, root, |_| true);
    assert_eq!(catalog.len(), 1);
    assert!(
        catalog.entries()[0]
            .command()
            .shares_definition_with(&authored)
    );
    assert!(!catalog.entries()[0].command().is_enabled());
}

#[test]
fn a_disabled_input_command_claims_its_gesture_but_unavailable_owners_do_not() {
    let (tree, [root, local, target, _]) = tree();
    let input_command = copy("input.copy");
    input_command.set_enabled(false);
    let default = copy("document.copy");
    let mut registry = CommandRegistry::default();
    registry.register(local, &input_command).unwrap();
    registry.register_fallback(root, &default).unwrap();
    assert!(
        registry
            .resolve_shortcut(
                &input(),
                ModifiersState::CONTROL,
                &tree,
                target,
                root,
                |_| true
            )
            .is_none()
    );
    assert!(
        registry
            .resolve_shortcut(
                &input(),
                ModifiersState::CONTROL,
                &tree,
                target,
                root,
                |id| id != local
            )
            .unwrap()
            .0
            .shares_definition_with(&default)
    );
    // Named invocation is independently matched by ID, not by an unrelated command's gesture.
    assert!(
        registry
            .resolve_id(default.id(), &tree, target, root, |_| true)
            .is_some()
    );
}

#[test]
fn fallback_commands_respect_real_ancestry_modal_boundaries_and_owner_retirement() {
    let (tree, [root, dialog, target, sibling]) = tree();
    let mut registry = CommandRegistry::default();
    let outer = copy("edit.copy");
    let inner = copy("edit.copy");
    registry.register_fallback(root, &outer).unwrap();
    assert!(
        registry
            .resolve_id(outer.id(), &tree, target, dialog, |_| true)
            .is_none()
    );
    registry.register_fallback(dialog, &inner).unwrap();
    assert!(
        registry
            .resolve_id(inner.id(), &tree, target, dialog, |_| true)
            .unwrap()
            .shares_definition_with(&inner)
    );
    assert!(
        registry
            .resolve_shortcut(
                &input(),
                ModifiersState::CONTROL,
                &tree,
                target,
                sibling,
                |_| true
            )
            .is_none()
    );
    assert!(
        registry
            .catalog(&tree, target, sibling, |_| true)
            .is_empty()
    );
    inner.set_enabled(false);
    assert!(
        registry
            .resolve_id(outer.id(), &tree, target, root, |_| true)
            .unwrap()
            .shares_definition_with(&outer)
    );
    registry.remove_owner(root);
    assert!(
        registry
            .resolve_id(outer.id(), &tree, target, root, |_| true)
            .is_none()
    );
}

#[test]
fn fallback_registration_validates_its_own_layer_without_conflicting_with_authored_bindings() {
    let (_, [root, _, _, _]) = tree();
    let mut registry = CommandRegistry::default();
    let default = copy("document.copy");
    registry.register(root, &copy("application.copy")).unwrap();
    registry.register_fallback(root, &default).unwrap();
    registry.register_fallback(root, &default).unwrap();
    assert!(
        registry
            .register_fallback(root, &copy("document.other"))
            .is_err()
    );
    assert!(
        registry
            .register_fallback(root, &copy("document.copy"))
            .is_err()
    );
    assert!(
        registry
            .register_fallback(
                root,
                &command("tab", Shortcut::new(Key::Named(NamedKey::Tab)))
            )
            .is_err()
    );
}

#[test]
fn keymap_overrides_and_profiles_validate_and_route_each_priority_layer_atomically() {
    let (tree, [root, _, target, _]) = tree();
    let first = copy("default.first");
    let second = command("default.second", Shortcut::new(Key::Named(NamedKey::F2)));
    let authored = command("authored", Shortcut::new(Key::Named(NamedKey::F3)));
    let mut registry = CommandRegistry::default();
    registry.register_fallback(root, &first).unwrap();
    registry.register_fallback(root, &second).unwrap();
    registry.register(root, &authored).unwrap();
    let f3 = Shortcut::new(Key::Named(NamedKey::F3));
    registry.set_keybindings(first.id(), [f3.clone()]).unwrap();
    let resolved = registry
        .resolve_shortcut(
            &KeyInput::pressed(Key::Named(NamedKey::F3)),
            ModifiersState::empty(),
            &tree,
            target,
            root,
            |_| true,
        )
        .unwrap();
    assert!(resolved.0.shares_definition_with(&authored));
    assert!(registry.set_keybindings(second.id(), [f3.clone()]).is_err());
    assert_eq!(
        registry.effective_keybindings(&second),
        &[Shortcut::new(Key::Named(NamedKey::F2))]
    );
    let mut invalid = KeymapProfile::new();
    invalid.set(first.id(), [f3.clone()]).unwrap();
    invalid.set(second.id(), [f3]).unwrap();
    assert!(registry.apply_profile(&invalid).is_err());
    assert_eq!(
        registry.effective_keybindings(&first),
        &[Shortcut::new(Key::Named(NamedKey::F3))]
    );
    let mut valid = KeymapProfile::new();
    valid
        .set(first.id(), [Shortcut::new(Key::Named(NamedKey::F2))])
        .unwrap();
    valid
        .set(second.id(), [Shortcut::new(Key::Named(NamedKey::F3))])
        .unwrap();
    registry.apply_profile(&valid).unwrap();
    assert!(
        registry
            .resolve_shortcut(
                &KeyInput::pressed(Key::Named(NamedKey::F2)),
                ModifiersState::empty(),
                &tree,
                target,
                root,
                |_| true
            )
            .unwrap()
            .0
            .shares_definition_with(&first)
    );
    let catalog = registry.catalog(&tree, target, root, |_| true);
    let entry = catalog
        .entries()
        .iter()
        .find(|entry| entry.command().id() == &CommandId::from("default.first"))
        .unwrap();
    assert_eq!(
        entry.shortcut_bindings(),
        &[Shortcut::new(Key::Named(NamedKey::F2))]
    );
}

#[test]
fn native_owner_removal_releases_both_layers_and_public_registration_does_not_add_focus() {
    crate::testing::with_build_context(|ctx| {
        use crate::{build::Widget, elements::Rect};
        let mut root = Rect::build(ctx).unwrap();
        root.semantic_role(crate::semantics::SemanticRole::Group)
            .automation_id("root");
        let capture = Rc::new(());
        let weak = Rc::downgrade(&capture);
        let authored_capture = capture.clone();
        let authored = Command::new("application", "Application", move |_| {
            let _keep = &authored_capture;
            Ok(())
        });
        let default = Command::new("default", "Default", move |_| {
            let _keep = &capture;
            Ok(())
        });
        ctx.register_command(root.id(), &authored).unwrap();
        ctx.register_fallback_command(root.id(), &default).unwrap();
        drop(authored);
        drop(default);
        let snapshot = crate::testing::settled_semantic_snapshot(root.as_mut(), ctx, (100., 50.));
        // Registering commands is not a text focus/hit surface.
        let snapshot = snapshot.unwrap();
        let node = snapshot.unique_node_by_automation_id("root").unwrap();
        assert!(!node.focusable && !node.focused && !node.invokable);
        ctx.remove(root.id()).unwrap();
        assert!(weak.upgrade().is_none());
    });
}
