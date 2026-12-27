//! Password presentation must change glyphs and geometry, never the authoritative source.
use cosmic_text::{Cursor, Motion};
use gfx_ui::{
    build::Widget,
    elements::{Text, TextSelection},
    semantics::{AutomationValue, SemanticRole},
    testing::{semantic_snapshot, with_build_context},
    text::TextWrap,
    var::StateCell,
};
use unicode_segmentation::UnicodeSegmentation;
fn range(start: usize, end: usize) -> TextSelection {
    TextSelection::new(Some(Cursor::new(0, start)), Some(Cursor::new(0, end)))
}
#[test]
fn obscuring_retains_source_and_selection_but_measures_only_the_mask() {
    with_build_context(|ctx| {
        let source = "A😀e\u{301}B";
        let hidden = StateCell::new(true);
        let mut password = Text::build(ctx).unwrap();
        password
            .text(source.to_owned())
            .obscured(&hidden)
            .font_size(14.)
            .line_height(20.);
        password.wrap(TextWrap::None);
        let edit = password.editing_handle();
        let selection = edit.selection();
        selection.set(range(1, source.len()));
        selection.set_visible(true);
        semantic_snapshot(password.as_mut(), ctx, (500., 100.)).unwrap();
        let masked = password.range_rects(range(0, source.len())).unwrap();
        let mut reference = Text::build(ctx).unwrap();
        reference
            .text("•".repeat(source.graphemes(true).count()))
            .font_size(14.)
            .line_height(20.);
        reference.wrap(TextWrap::None);
        semantic_snapshot(reference.as_mut(), ctx, (500., 100.)).unwrap();
        let expected = reference
            .range_rects(range(0, source.graphemes(true).count() * "•".len()))
            .unwrap();
        assert_eq!(masked, expected);
        assert_eq!(edit.text(), source);
        assert_eq!(password.get_buffer().lines[0].text(), source);
        assert_eq!(selection.get(), range(1, source.len()));
        assert!(selection.selected_text().is_none());
        assert!(!selection.copy_to_clipboard().unwrap());
        assert!(!password.selection_commands().unwrap().copy.is_enabled());
        hidden.set(false);
        semantic_snapshot(password.as_mut(), ctx, (500., 100.)).unwrap();
        assert_eq!(selection.selected_text().as_deref(), Some(&source[1..]));
        assert_eq!(selection.get(), range(1, source.len()));
        hidden.set(true);
        // Privacy takes effect immediately, even before the next frame.
        assert!(selection.selected_text().is_none());
        assert!(!selection.copy_to_clipboard().unwrap());
    });
}
#[test]
fn hidden_cursor_motion_uses_logical_graphemes_and_one_password_word() {
    with_build_context(|ctx| {
        let mut password = Text::build(ctx).unwrap();
        password.text("אב A😀e\u{301}B".to_owned()).obscured(true);
        let edit = password.editing_handle();
        semantic_snapshot(password.as_mut(), ctx, (500., 100.)).unwrap();
        edit.selection().collapse_to_start();
        let offsets = [2, 4, 5, 6, 10, 13, 14];
        for expected in offsets {
            edit.move_cursor(ctx.font_system, Motion::Right, false);
            assert_eq!(edit.selection().get().active().unwrap().index, expected);
        }
        edit.move_cursor(ctx.font_system, Motion::LeftWord, false);
        assert_eq!(edit.selection().get().active().unwrap().index, 0);
        edit.move_cursor(ctx.font_system, Motion::RightWord, true);
        assert_eq!(edit.selection().get(), range(0, 14));
        assert_eq!(edit.text(), "אב A😀e\u{301}B");
    });
}
#[test]
fn protected_semantics_redact_values_and_update_live_without_remounting() {
    with_build_context(|ctx| {
        let hidden = StateCell::new(true);
        let mut text = Text::build(ctx).unwrap();
        text.text("A😀B".to_owned())
            .obscured(&hidden)
            .semantic_role(SemanticRole::TextField)
            .accessible_name("Password")
            .semantic_value("A😀B")
            .semantic_protected(&hidden);
        let mut previous_id = None;
        for concealed in [true, false, true] {
            hidden.set(concealed);
            let snapshot = semantic_snapshot(text.as_mut(), ctx, (500., 100.)).unwrap();
            let node = snapshot
                .nodes
                .iter()
                .find(|node| node.role == SemanticRole::TextField)
                .unwrap();
            if let Some(id) = previous_id {
                assert_eq!(node.id, id);
            }
            previous_id = Some(node.id);
            assert_eq!(node.protected, Some(concealed));
            assert_eq!(
                node.value,
                Some(AutomationValue::Text(
                    if concealed { "••••" } else { "A😀B" }.into()
                ))
            );
        }
    });
}
