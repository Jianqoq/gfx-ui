//! Privacy is effective between the model write and the next prepared frame too.
use super::*;
use crate::{
    build::Widget,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn obscuring_never_falls_back_to_original_glyphs_before_preparation() {
    with_build_context(|ctx| {
        let hidden = StateCell::new(false);
        let mut text = Text::build(ctx).unwrap();
        text.text("Unprepared secret".to_owned()).obscured(&hidden);
        semantic_snapshot(text.as_mut(), ctx, (500., 100.)).unwrap();
        hidden.set(true);
        assert_ne!(
            super::super::buffer_text(&text.display_buffer().borrow()),
            "Unprepared secret"
        );
        let selection = text.selection_handle();
        selection.select_all();
        assert!(selection.selected_text().is_none());
    });
}
#[test]
fn cursor_only_frames_reuse_the_prepared_mask_and_source_stays_utf8_valid() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("A😀e\u{301}B".to_owned()).obscured(true);
        let edit = text.editing_handle();
        semantic_snapshot(text.as_mut(), ctx, (500., 100.)).unwrap();
        let buffer = text.display_buffer();
        let layout = buffer.borrow().lines[0]
            .layout_opt()
            .as_ref()
            .unwrap()
            .as_ptr();
        for index in [1, 5, 8, 9] {
            edit.selection()
                .set(TextSelection::collapsed(Cursor::new(0, index)));
            semantic_snapshot(text.as_mut(), ctx, (500., 100.)).unwrap();
            assert!(Rc::ptr_eq(&buffer, &text.display_buffer()));
            assert_eq!(
                layout,
                buffer.borrow().lines[0]
                    .layout_opt()
                    .as_ref()
                    .unwrap()
                    .as_ptr()
            );
            assert!(
                text.range_rects(TextSelection::collapsed(Cursor::new(0, index)))
                    .is_some()
            );
        }
        assert!(
            text.range_rects(TextSelection::collapsed(Cursor::new(0, 2)))
                .is_none()
        );
    });
}
