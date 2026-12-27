use gfx_ui::{
    build::Widget,
    elements::{Text, TextSelection},
    input::{KeyInput, ModifiersState},
    lib::cosmic_text::{self, Attrs, Buffer, Cursor, Metrics, Shaping},
    testing::with_build_context,
    var::{State, StateCell},
};

use super::*;

fn controller(text: &str) -> (cosmic_text::FontSystem, EditController, InputCommands) {
    let mut font_system = cosmic_text::FontSystem::new();
    let mut buffer = Buffer::new(&mut font_system, Metrics::new(16.0, 20.0));
    buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
    let selection = with_build_context(|context| {
        let mut text_element = Text::build(context).unwrap();
        text_element.set_buffer(text);
        text_element
            .get_buffer_mut()
            .shape_until_scroll(context.font_system, false);
        text_element.selection_handle()
    });
    selection.set(TextSelection::new(None, Some(Cursor::new(0, text.len()))));
    let controller = EditController::new(
        &State::new(buffer),
        &StateCell::new(false),
        &State::new(text.to_string()),
        &selection,
        &State::new(None),
        &State::new(None),
    );
    let commands = InputCommands::new(&controller);
    controller.refresh_availability();
    (font_system, controller, commands)
}

#[test]
fn typing_enables_undo_and_undo_enables_redo() {
    let (mut font_system, controller, commands) = controller("a");
    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();

    assert_eq!(controller.value.get_ref().as_str(), "ab");
    assert!(commands.undo.is_enabled());
    controller.undo();
    assert_eq!(controller.value.get_ref().as_str(), "a");
    assert!(commands.redo.is_enabled());
    controller.redo();
    assert_eq!(controller.value.get_ref().as_str(), "ab");
}

#[test]
fn keyboard_and_ime_edits_interrupt_the_pointer_click_sequence() {
    let (mut font_system, keyboard_controller, _commands) = controller("alpha");
    keyboard_controller
        .selection
        .pointer_pressed(1.0, 10.0)
        .unwrap();
    assert!(keyboard_controller.selection.get().active().is_some());
    keyboard_controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("x"),
            ModifiersState::empty(),
        )
        .unwrap();
    keyboard_controller
        .selection
        .pointer_pressed(1.0, 10.0)
        .unwrap();
    assert!(!keyboard_controller.selection.has_selection());

    let (_font_system, ime_controller, _commands) = controller("alpha");
    ime_controller.selection.pointer_pressed(1.0, 10.0).unwrap();
    assert!(ime_controller.selection.get().active().is_some());
    ime_controller.commit_ime_text("x").unwrap();
    ime_controller.selection.pointer_pressed(1.0, 10.0).unwrap();
    assert!(!ime_controller.selection.has_selection());
}

#[test]
fn edit_commands_and_external_values_interrupt_the_pointer_click_sequence() {
    let (mut font_system, command_controller, _commands) = controller("alpha");
    command_controller
        .selection
        .pointer_pressed(1.0, 10.0)
        .unwrap();
    command_controller
        .invoke_text_command(&mut font_system, TextEditCommand::SelectAll)
        .unwrap();
    command_controller
        .selection
        .pointer_pressed(1.0, 10.0)
        .unwrap();
    assert!(!command_controller.selection.has_selection());

    let (_font_system, external_controller, _commands) = controller("alpha");
    let _bindings = external_controller.bindings();
    external_controller
        .selection
        .pointer_pressed(1.0, 10.0)
        .unwrap();
    external_controller.value.set("replacement".to_owned());
    external_controller
        .selection
        .pointer_pressed(1.0, 10.0)
        .unwrap();
    assert!(!external_controller.selection.has_selection());
}

#[test]
fn rejected_edit_candidate_preserves_text_caret_and_history_for_keyboard_and_ime() {
    let (mut font_system, controller, commands) = controller("123");
    let selection = TextSelection::new(Some(Cursor::new(0, 1)), Some(Cursor::new(0, 2)));
    controller.selection.set(selection);
    controller.set_candidate_filter(Some(std::rc::Rc::new(|text| {
        text.chars().all(|character| character.is_ascii_digit())
    })));
    let change_count = std::rc::Rc::new(std::cell::Cell::new(0));
    let count_for_change = change_count.clone();
    controller.set_on_change(Some(std::rc::Rc::new(move |_| {
        count_for_change.set(count_for_change.get() + 1);
        Ok(())
    })));

    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("x"),
            ModifiersState::empty(),
        )
        .unwrap();
    assert_eq!(controller.value.get_ref().as_str(), "123");
    assert_eq!(controller.selection.get(), selection);
    assert!(!commands.undo.is_enabled());
    assert_eq!(change_count.get(), 0);

    controller.commit_ime_text("x").unwrap();
    assert_eq!(controller.value.get_ref().as_str(), "123");
    assert_eq!(controller.selection.get(), selection);
    assert!(!commands.undo.is_enabled());
    assert_eq!(change_count.get(), 0);

    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("4"),
            ModifiersState::empty(),
        )
        .unwrap();
    assert_eq!(controller.value.get_ref().as_str(), "143");
    assert!(commands.undo.is_enabled());
    assert_eq!(change_count.get(), 1);
}

#[test]
fn explicit_history_command_cancels_unfinished_ime_composition() {
    let (_font_system, controller, _commands) = controller("a");
    controller.preedit.set(Some("composition".to_string()));

    // Even when there is no snapshot to restore, the explicit action supersedes composition.
    controller.undo();

    assert_eq!(controller.value.get_ref().as_str(), "a");
    assert_eq!(*controller.preedit.get_ref(), None);
}

#[test]
fn redo_exposes_all_platform_standard_shortcuts() {
    let (_font_system, _controller, commands) = controller("a");
    #[cfg(target_os = "macos")]
    assert_eq!(
        commands.redo.shortcut_bindings(),
        &[primary_shortcut("z").shift()]
    );
    #[cfg(not(target_os = "macos"))]
    assert_eq!(
        commands.redo.shortcut_bindings(),
        &[primary_shortcut("y"), primary_shortcut("z").shift()]
    );
}

#[test]
fn copy_and_cut_require_a_nonempty_selection() {
    let (_font_system, controller, commands) = controller("hello");
    assert!(!commands.copy.is_enabled());
    assert!(!commands.cut.is_enabled());

    controller.selection.set(TextSelection::new(
        Some(Cursor::new(0, 1)),
        Some(Cursor::new(0, 4)),
    ));
    controller.refresh_availability();

    assert!(commands.copy.is_enabled());
    assert!(commands.cut.is_enabled());
}

#[test]
fn external_value_replacement_clears_old_undo_history() {
    let (mut font_system, controller, commands) = controller("a");
    let _bindings = controller.bindings();
    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();
    assert!(commands.undo.is_enabled());

    controller.value.set("server value".to_string());

    assert!(!commands.undo.is_enabled());
    assert_eq!(controller.selection.get(), TextSelection::default());
}

#[test]
fn undo_restores_the_selection_replaced_by_typing() {
    let (mut font_system, controller, _commands) = controller("hello");
    controller.selection.set(TextSelection::new(
        Some(Cursor::new(0, 1)),
        Some(Cursor::new(0, 4)),
    ));

    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("X"),
            ModifiersState::empty(),
        )
        .unwrap();
    assert_eq!(controller.value.get_ref().as_str(), "hXo");

    controller.undo();
    assert_eq!(controller.value.get_ref().as_str(), "hello");
    assert_eq!(
        controller.selection.get(),
        TextSelection::new(Some(Cursor::new(0, 1)), Some(Cursor::new(0, 4)))
    );
}

#[test]
fn reentrant_application_value_change_starts_a_new_history_session() {
    let (mut font_system, controller, commands) = controller("a");
    let _bindings = controller.bindings();
    let value = controller.value.clone();
    controller.set_on_change(Some(std::rc::Rc::new(move |_| {
        value.set("normalized".to_string());
        Ok(())
    })));

    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();

    assert_eq!(controller.value.get_ref().as_str(), "normalized");
    assert!(!commands.undo.is_enabled());
    assert_eq!(controller.selection.get(), TextSelection::default());
}

#[test]
fn reentrant_value_observer_normalization_starts_a_new_history_session() {
    let (mut font_system, controller, commands) = controller("a");
    let _bindings = controller.bindings();
    let value = controller.value.clone();
    let observed = value.clone();
    let _normalizer = value.watch(move || {
        if observed.get_ref().as_str() == "ab" {
            observed.set("normalized".to_string());
        }
    });

    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();

    assert_eq!(controller.value.get_ref().as_str(), "normalized");
    assert!(!commands.undo.is_enabled());
    assert_eq!(controller.selection.get(), TextSelection::default());
}

#[test]
fn reentrant_normalization_during_undo_does_not_restore_a_stale_cursor() {
    let (mut font_system, controller, commands) = controller("a");
    let _bindings = controller.bindings();
    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();

    let value = controller.value.clone();
    let observed = value.clone();
    let _normalizer = value.watch(move || {
        if observed.get_ref().as_str() == "a" {
            observed.set("normalized".to_string());
        }
    });
    controller.undo();

    assert_eq!(controller.value.get_ref().as_str(), "normalized");
    assert_eq!(controller.selection.get(), TextSelection::default());
    assert!(!commands.undo.is_enabled());
    assert!(!commands.redo.is_enabled());
}

#[test]
fn explicit_input_commands_remain_available_after_focus_moves_to_their_control() {
    let (mut font_system, controller, commands) = controller("a");
    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();
    assert!(commands.undo.is_enabled());
    assert!(commands.paste.is_enabled());
    assert!(commands.select_all.is_enabled());
}

#[test]
fn disabling_the_input_disables_every_direct_edit_command() {
    let (_font_system, controller, commands) = controller("text");
    controller.selection.set(TextSelection::new(
        Some(Cursor::new(0, 0)),
        Some(Cursor::new(0, 4)),
    ));
    controller.refresh_availability();
    assert!(commands.cut.is_enabled());
    assert!(commands.paste.is_enabled());

    controller.set_enabled(false);

    for command in [
        &commands.undo,
        &commands.redo,
        &commands.cut,
        &commands.copy,
        &commands.paste,
        &commands.select_all,
    ] {
        assert!(!command.is_enabled(), "{} remained enabled", command.id());
    }
}

#[test]
fn composite_availability_binding_updates_direct_edit_commands() {
    let (_font_system, controller, commands) = controller("text");
    let enabled = StateCell::new(true);
    let _binding = controller.bind_enabled(&enabled);
    assert!(commands.paste.is_enabled());
    assert!(commands.select_all.is_enabled());

    enabled.set(false);
    assert!(!commands.paste.is_enabled());
    assert!(!commands.select_all.is_enabled());
    enabled.set(true);
    assert!(commands.paste.is_enabled());
    assert!(commands.select_all.is_enabled());
}

#[test]
fn availability_observer_can_reenter_editing_without_borrowing_history_twice() {
    let (mut font_system, controller, commands) = controller("a");
    let reentrant = controller.clone();
    let _binding = commands.undo.enabled().watch(move |_| reentrant.undo());

    controller
        .keyboard_input(
            &mut font_system,
            &KeyInput::text("b"),
            ModifiersState::empty(),
        )
        .unwrap();

    assert_eq!(controller.value.get_ref().as_str(), "a");
    assert!(!commands.undo.is_enabled());
    assert!(commands.redo.is_enabled());
}
