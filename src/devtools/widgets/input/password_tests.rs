use super::*;
use gfx_ui::{
    build::{ElementSetup, Widget},
    elements::TextSelection,
    input::{KeyInput, ModifiersState},
    lib::cosmic_text::{Cursor, FontSystem},
    testing::with_build_context,
};

#[test]
fn password_paint_and_semantics_never_contain_the_value() {
    with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.password(true);
        input
            .setup(
                ctx,
                (),
                (),
                (),
                InputEventArgs {
                    on_change: None,
                    on_submit: None,
                },
            )
            .unwrap();
        input.automation_id("password");
        for value in ["", "a", "密钥é🔑"] {
            input.value(value);
            let scene =
                gfx_ui::testing::settled_semantic_snapshot(input.as_mut(), ctx, (240.0, 32.0))
                    .unwrap();
            let expected = "•".repeat(value.chars().count());
            assert_eq!(input.display_value.get().as_str(), expected);
            assert_eq!(
                scene
                    .unique_node_by_automation_id("password")
                    .unwrap()
                    .value
                    .as_ref(),
                Some(&gfx_ui::semantics::AutomationValue::Text(expected.clone()))
            );
            assert_eq!(
                super::editor::buffer_to_string(&input.buffer.get_ref()),
                expected
            );
            if !value.is_empty() {
                assert!(
                    scene
                        .nodes
                        .iter()
                        .all(|node| !format!("{:?}{:?}", node.name, node.value).contains(value))
                );
            }
        }
    });
}

#[test]
fn password_unicode_edits_use_real_boundaries_without_exposing_undo_or_copy() {
    with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.password(true);
        input.setup_styles(()).unwrap();
        input.value("aé🔑z");
        let _ =
            gfx_ui::testing::settled_semantic_snapshot(input.as_mut(), ctx, (240.0, 32.0)).unwrap();
        input.selection.set(TextSelection::new(
            Some(Cursor::new(0, 3)),
            Some(Cursor::new(0, 9)),
        ));
        let mut fonts = FontSystem::new();
        input
            .edit_controller
            .keyboard_input(&mut fonts, &KeyInput::text("中"), ModifiersState::empty())
            .unwrap();
        assert_eq!(&*input.value.get_ref(), "a中z");
        assert_eq!(input.selection.get().active().unwrap().index, 6);
        assert!(!input.commands.undo.is_enabled());
        assert!(!input.commands.copy.is_enabled());
        assert!(!input.commands.cut.is_enabled());
        input.edit_controller.undo();
        assert_eq!(&*input.value.get_ref(), "a中z");
        assert_eq!(
            super::editor::buffer_to_string(&input.buffer.get_ref()),
            "•••"
        );
    });
}

#[test]
fn switching_to_password_retires_plaintext_edit_history() {
    with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.setup_styles(()).unwrap();
        let mut fonts = FontSystem::new();
        input
            .edit_controller
            .keyboard_input(
                &mut fonts,
                &KeyInput::text("private"),
                ModifiersState::empty(),
            )
            .unwrap();
        assert!(input.commands.undo.is_enabled());
        input.password(true);
        assert!(!input.commands.undo.is_enabled());
        input.password(false);
        assert!(!input.commands.undo.is_enabled());
    });
}

#[test]
fn password_append_and_ime_replacement_keep_the_masked_caret_at_real_character_boundaries() {
    with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.password(true);
        input.setup_styles(()).unwrap();
        input.value("a");
        let _ =
            gfx_ui::testing::settled_semantic_snapshot(input.as_mut(), ctx, (240.0, 32.0)).unwrap();
        input
            .selection
            .set(TextSelection::new(None, Some(Cursor::new(0, 3))));
        let mut fonts = FontSystem::new();
        input
            .edit_controller
            .keyboard_input(&mut fonts, &KeyInput::text("é🔑"), ModifiersState::empty())
            .unwrap();
        assert_eq!(&*input.value.get_ref(), "aé🔑");
        assert_eq!(input.selection.get().active().unwrap().index, 9);
        input.selection.set(TextSelection::new(
            Some(Cursor::new(0, 3)),
            Some(Cursor::new(0, 9)),
        ));
        input.edit_controller.commit_ime_text("中").unwrap();
        assert_eq!(&*input.value.get_ref(), "a中");
        assert_eq!(input.selection.get().active().unwrap().index, 6);
        assert_eq!(
            super::editor::buffer_to_string(&input.buffer.get_ref()),
            "••"
        );
        assert!(input.edit_controller.commit_ime_text("\n").is_err());
        assert_eq!(&*input.value.get_ref(), "a中");
    });
}

#[test]
fn invalid_programmatic_password_models_reject_layout_without_disclosing_text() {
    with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.password(true);
        input.setup_styles(()).unwrap();
        input.value("private\ninvalid");
        let error = input
            .before_compute_layout(ctx, true)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("private"));
        assert!(error.contains("single-line"));
    });
}

#[test]
fn invalid_masked_selection_rejects_the_edit_instead_of_rounding_or_clamping() {
    with_build_context(|ctx| {
        let mut input = Input::build(ctx).unwrap();
        input.password(true);
        input.setup_styles(()).unwrap();
        input.value("é🔑");
        let _ =
            gfx_ui::testing::settled_semantic_snapshot(input.as_mut(), ctx, (240.0, 32.0)).unwrap();
        let mut fonts = FontSystem::new();
        for cursor in [Cursor::new(0, 2), Cursor::new(0, 9), Cursor::new(1, 0)] {
            input.selection.set(TextSelection::new(None, Some(cursor)));
            assert!(
                input
                    .edit_controller
                    .keyboard_input(&mut fonts, &KeyInput::text("x"), ModifiersState::empty())
                    .is_err()
            );
            assert_eq!(&*input.value.get_ref(), "é🔑");
        }
    });
}
