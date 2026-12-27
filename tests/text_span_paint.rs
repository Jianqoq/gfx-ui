//! Inline interaction paint must reuse the source glyph layout and prepared geometry.
use cosmic_text::Cursor;
use gfx_ui::{
    Color,
    build::Widget,
    elements::{Text, TextSelection},
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::{RichText, TextSpan, TextSpanPaint, TextSpanPaints, TextUnderline},
    var::State,
};
fn palette(color: Color) -> TextSpanPaints {
    TextSpanPaints::new([TextSpanPaint {
        metadata: 7,
        color: Some(color),
        underline: Some(TextUnderline::new(3., 1.).unwrap()),
    }])
    .unwrap()
}
#[test]
fn paint_maps_are_immutable_sorted_and_reject_duplicate_metadata() {
    assert!(TextSpanPaints::default().entries().is_empty());
    let a = TextSpanPaint {
        metadata: 7,
        color: Some(Color::RED),
        underline: None,
    };
    let b = TextSpanPaint {
        metadata: 2,
        color: None,
        underline: Some(TextUnderline::new(3., 1.).unwrap()),
    };
    let value = TextSpanPaints::new([a, b]).unwrap();
    assert_eq!(
        value
            .entries()
            .iter()
            .map(|p| p.metadata)
            .collect::<Vec<_>>(),
        [2, 7]
    );
    assert!(TextSpanPaints::new([a, a]).is_err());
}
#[test]
fn interaction_paint_keeps_source_positions_ranges_and_typography() {
    with_build_context(|ctx| {
        let mut span =
            TextSpan::new("A link that wraps across multiple lines without new shaping.");
        span.metadata = 7;
        let source = RichText::new([span]).unwrap();
        let paints = State::new(TextSpanPaints::default());
        let mut text = Text::build(ctx).unwrap();
        text.rich_text(source)
            .span_paints(&paints)
            .font_size(14.)
            .line_height(21.)
            .width(px(160.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let range = TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, 6)));
        let before = text.range_rects(range).unwrap();
        let positions: Vec<_> = text
            .get_buffer()
            .layout_runs()
            .map(|r| r.glyphs.as_ptr())
            .collect();
        text.get_buffer_mut().set_redraw(false);
        text.get_base().get_redraw_signal().set(false);
        paints.set(palette(Color::RED));
        assert!(text.get_base().get_redraw_signal().get());
        assert!(!text.get_base().is_common_dirty(Text::LAYOUT_DIRTY));
        assert!(!text.get_buffer().redraw());
        assert_eq!(text.range_rects(range).unwrap(), before);
        assert_eq!(
            text.get_buffer()
                .layout_runs()
                .map(|r| r.glyphs.as_ptr())
                .collect::<Vec<_>>(),
            positions
        );
        let replacement = State::new(palette(Color::BLUE));
        text.span_paints(&replacement);
        text.get_base().get_redraw_signal().set(false);
        paints.set(palette(Color::GREEN));
        assert!(
            !text.get_base().get_redraw_signal().get(),
            "replacement retires the old paint producer"
        );
    });
}
