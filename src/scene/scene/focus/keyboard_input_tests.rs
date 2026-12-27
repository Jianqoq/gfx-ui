//! Real keyboard owner preparation must update visible modality without transferring focus.
use super::*;
use crate::{
    input::{Key, KeyInput, ModifiersState, NamedKey},
    layout::visibility::Visibility,
};
use std::{cell::Cell, rc::Rc};
fn pointer_focused() -> (Scene, LayoutTree, ElementId) {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Default::default()).unwrap();
    let mut scene = Scene::default();
    let mut flags = Interaction::FOCUSABLE | Interaction::ACTIVATABLE;
    flags.set_enabled(true);
    scene.update(
        owner,
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(flags)),
        Visibility {
            self_visible: Rc::new(Cell::new(true)).into(),
            parent_visible: Rc::new(Cell::new(true)),
        },
    );
    scene.set_focus_root(owner);
    scene.focus_events(&tree, owner, false, FocusOrigin::Pointer);
    (scene, tree, owner)
}
#[test]
fn a_pressed_key_reveals_existing_pointer_focus_without_a_focus_transfer() {
    for key in [
        Key::Named(NamedKey::Space),
        Key::Named(NamedKey::Enter),
        Key::Character("x".into()),
    ] {
        let (mut scene, tree, owner) = pointer_focused();
        let (target, event) =
            scene.prepare_keyboard_focus(&tree, &KeyInput::pressed(key), ModifiersState::empty());
        assert_eq!(target, Some(owner));
        let SceneEvent::Focused(event) = event else {
            panic!(
                "ordinary keyboard input left pointer-focused control without a visible focus notification"
            )
        };
        assert_eq!(event.id, owner);
        assert_eq!(event.related_target, Some(owner));
        assert!(event.focus_visible);
        assert_eq!(event.origin, FocusOrigin::KeyboardInput);
        assert_eq!(scene.focused_component, Some(owner));
        assert!(scene.focus_visible);
    }
}
#[test]
fn modifier_shortcuts_and_releases_do_not_change_pointer_focus_modality() {
    for modifiers in [
        ModifiersState::CONTROL,
        ModifiersState::ALT,
        ModifiersState::SUPER,
    ] {
        let (mut scene, tree, owner) = pointer_focused();
        let (target, event) = scene.prepare_keyboard_focus(
            &tree,
            &KeyInput::pressed(Key::Character("x".into())),
            modifiers,
        );
        assert_eq!(target, Some(owner));
        assert!(matches!(event, SceneEvent::None));
        assert!(!scene.focus_visible);
    }
    let (mut scene, tree, owner) = pointer_focused();
    let (target, event) = scene.prepare_keyboard_focus(
        &tree,
        &KeyInput::released(Key::Named(NamedKey::Space)),
        ModifiersState::empty(),
    );
    assert_eq!(target, Some(owner));
    assert!(matches!(event, SceneEvent::None));
    assert!(!scene.focus_visible);
}
#[test]
fn shift_and_repeats_preserve_single_visible_focus_notification() {
    let (mut scene, tree, owner) = pointer_focused();
    let input = KeyInput::pressed(Key::Named(NamedKey::ArrowDown));
    let (_, event) = scene.prepare_keyboard_focus(&tree, &input, ModifiersState::SHIFT);
    assert!(matches!(event,SceneEvent::Focused(Focused{id,focus_visible:true,..}) if id==owner));
    let (_, event) =
        scene.prepare_keyboard_focus(&tree, &input.repeat(true), ModifiersState::SHIFT);
    assert!(
        matches!(event, SceneEvent::None),
        "unchanged modality emitted duplicate focus notifications"
    );
}
#[test]
fn unavailable_focus_is_retired_without_retargeting_the_starting_key() {
    let (mut scene, tree, owner) = pointer_focused();
    // Availability follows live native ancestry, never the propagated parent cache.
    scene
        .flags
        .get(&owner)
        .unwrap()
        .interaction_flags
        .set(Interaction::FOCUSABLE | Interaction::DISABLED);
    let (target, event) = scene.prepare_keyboard_focus(
        &tree,
        &KeyInput::pressed(Key::Named(NamedKey::Space)),
        ModifiersState::empty(),
    );
    assert!(target.is_none());
    assert!(matches!(event,SceneEvent::Blurred(Blurred{id,..}) if id==owner));
    assert!(scene.focused_component.is_none());
    assert!(!scene.focus_visible);
}

#[test]
fn same_owner_pointer_press_preserves_the_existing_keyboard_focus_indicator() {
    let (mut scene, tree, owner) = pointer_focused();
    scene.focus_events(&tree, owner, true, FocusOrigin::KeyboardInput);
    assert!(scene.focus_visible);
    let event = scene.handle_pointer_down(
        crate::input::MouseButton::Left,
        ModifiersState::empty(),
        &tree,
        &[owner],
    );
    assert!(
        scene.focus_visible,
        "a click on the existing keyboard owner must retain focus-visible"
    );
    assert!(
        matches!(&event, SceneEvent::MultiEvent(events)
            if matches!(&events[..],[SceneEvent::MouseDown(value)] if value.id==owner)),
        "same-owner pointer press must deliver its ordinary input without another focus event"
    );
}
