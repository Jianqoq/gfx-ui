//! Local text motion must change the complete source affine without reshaping.
use gfx_ui::{
    build::Widget,
    elements::{Text, TextSelection},
    layout::StyleExt,
    lib::peniko::kurbo::Affine,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn reactive_local_text_affines_move_existing_glyph_and_selection_geometry_once() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Prepared text source".to_owned())
            .width(px(180.))
            .font_size(14.)
            .line_height(21.)
            .pad_left(px(3.25))
            .pad_top(px(4.5));
        let motion = StateCell::new(Affine::IDENTITY);
        text.translate(&motion);
        semantic_snapshot(text.as_mut(), ctx, (300., 200.)).unwrap();
        let old = text
            .range_geometry(TextSelection::default())
            .unwrap()
            .transform;
        let pointers: Vec<_> = text
            .get_buffer()
            .layout_runs()
            .map(|r| r.glyphs.as_ptr())
            .collect();
        text.get_buffer_mut().set_redraw(false);
        motion.set(Affine::translate((15.25, -21.)) * Affine::rotate(0.1));
        semantic_snapshot(text.as_mut(), ctx, (300., 200.)).unwrap();
        let actual = text
            .range_geometry(TextSelection::default())
            .unwrap()
            .transform;
        assert_eq!(actual, motion.get_val() * old);
        assert_eq!(
            pointers,
            text.get_buffer()
                .layout_runs()
                .map(|r| r.glyphs.as_ptr())
                .collect::<Vec<_>>()
        );
        assert!(!text.get_buffer().redraw());
        motion.set(Affine::scale_non_uniform(0., 1.));
        semantic_snapshot(text.as_mut(), ctx, (300., 200.)).unwrap();
        assert!(text.range_geometry(TextSelection::default()).is_none());
    });
}
