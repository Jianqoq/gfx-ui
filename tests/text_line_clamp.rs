use cosmic_text::Cursor;
use gfx_ui::{
    build::Widget,
    elements::{Text, TextSelection},
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::{RichText, TextEllipsize, TextSpan, TextSpanStyle},
};
use std::num::NonZeroUsize;
fn clamp(lines: usize) -> TextEllipsize {
    TextEllipsize::LineClamp(NonZeroUsize::new(lines).unwrap())
}
#[test]
fn line_budget_is_global_across_paragraphs_and_keeps_hidden_source_geometry() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("First line\nSecond line\nThird line".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(140.))
            .ellipsize(clamp(2));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(text.get_size().1, 42.);
        assert_eq!(text.get_buffer().layout_runs().count(), 3);
        let hidden = TextSelection::new(Some(Cursor::new(2, 0)), Some(Cursor::new(2, 10)));
        assert_eq!(text.range_rects(hidden).unwrap()[0].1, 42.);
        let marker = text.line_clamp_marker().unwrap();
        assert_eq!(marker.cursor.line, 1);
        assert_eq!(marker.cursor.index, 11);
        assert_eq!(marker.bounds.1, 21.);
        assert_eq!(
            text.editing_handle().text(),
            "First line\nSecond line\nThird line"
        );
        text.ellipsize(TextEllipsize::None);
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(text.get_size().1, 63.);
        assert!(text.line_clamp_marker().is_none());
    });
}
#[test]
fn mixed_line_heights_and_budget_changes_keep_the_declared_source() {
    with_build_context(|ctx| {
        let first = TextSpan::new("Normal\n");
        let mut large = TextSpan::new("Larger words\n");
        large.style = TextSpanStyle {
            font_size: Some(18.),
            line_height: Some(27.0.into()),
            ..Default::default()
        };
        let value = RichText::new([first, large, TextSpan::new("More content")]).unwrap();
        let mut text = Text::build(ctx).unwrap();
        text.rich_text(value)
            .font_size(14.)
            .line_height(21.)
            .width(px(200.));
        for (lines, height) in [(2, 48.), (1, 21.), (3, 69.), (2, 48.)] {
            text.ellipsize(clamp(lines));
            semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
            assert_eq!(text.get_size().1, height);
            assert_eq!(
                text.editing_handle().text(),
                "Normal\nLarger words\nMore content"
            );
            assert_eq!(text.line_clamp_marker().is_some(), lines < 3);
        }
    });
}
#[test]
fn a_short_paragraph_needs_no_marker_or_extra_line_height() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Short".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(180.))
            .ellipsize(clamp(2));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(text.get_size().1, 21.);
        assert!(text.line_clamp_marker().is_none());
    });
}

#[test]
fn a_marker_keeps_the_original_soft_wrap_boundary_instead_of_pulling_the_next_word() {
    with_build_context(|ctx| {
        let copy = "Several words flow across multiple lines without pulling following words into the final displayed line.";
        let mut text = Text::build(ctx).unwrap();
        text.text(copy.to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(140.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let original_end = text
            .get_buffer()
            .layout_runs()
            .nth(1)
            .unwrap()
            .glyphs
            .iter()
            .map(|g| g.end)
            .max()
            .unwrap();
        text.ellipsize(clamp(2));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let marker = text.line_clamp_marker().unwrap();
        assert!(marker.cursor.index <= original_end);
        assert!(marker.cursor.index > 0);
        assert!(text.get_buffer().layout_runs().count() > 2);
        assert_eq!(text.editing_handle().text(), copy);
    });
}
#[test]
fn an_explicit_taller_box_keeps_later_paragraphs_and_the_original_marker_line() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("First\nSecond\nThird\nFourth".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(140.))
            .height(px(100.))
            .ellipsize(clamp(2));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(text.get_size().1, 100.);
        assert_eq!(text.get_buffer().layout_runs().count(), 4);
        assert_eq!(text.line_clamp_marker().unwrap().bounds.1, 21.);
        let range = TextSelection::new(Some(Cursor::new(3, 0)), Some(Cursor::new(3, 6)));
        assert_eq!(text.range_rects(range).unwrap()[0].1, 63.);
    });
}
#[test]
fn an_empty_target_line_has_a_marker_and_a_real_source_cursor() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("First\n\nThird".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(140.))
            .ellipsize(clamp(2));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let marker = text.line_clamp_marker().unwrap();
        assert_eq!((marker.cursor.line, marker.cursor.index), (1, 0));
        assert_eq!(marker.bounds.0, 0.);
        assert_eq!(marker.bounds.1, 21.);
        assert_eq!(text.get_buffer().layout_runs().count(), 3);
    });
}
#[test]
fn horizontal_overflow_alone_does_not_create_a_block_marker() {
    use gfx_ui::text::TextWrap;
    with_build_context(|ctx| {
        for (copy, wrap) in [
            ("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", TextWrap::Word),
            ("Words that do not wrap", TextWrap::None),
        ] {
            let mut text = Text::build(ctx).unwrap();
            text.text(copy.to_owned())
                .font_size(14.)
                .line_height(21.)
                .width(px(20.))
                .ellipsize(clamp(1));
            text.wrap(wrap);
            semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
            assert_eq!(text.get_size().1, 21.);
            assert!(text.line_clamp_marker().is_none());
            assert_eq!(text.get_buffer().layout_runs().count(), 1);
        }
    });
}
#[test]
fn marker_hits_use_the_cutoff_and_paint_only_changes_keep_prepared_geometry() {
    use gfx_ui::{Brush, Color};
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text(
            "Several words flow across multiple lines and retain their source for copying."
                .to_owned(),
        )
        .font_size(14.)
        .line_height(21.)
        .width(px(140.))
        .pad_left(px(13.))
        .pad_top(px(9.))
        .ellipsize(clamp(2));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let marker = text.line_clamp_marker().unwrap();
        let selection = text.selection_handle();
        let (x, y, width, height) = marker.bounds;
        assert_eq!(
            selection.collapse_at(x + width * 0.5, y + height * 0.5),
            Some(marker.cursor)
        );
        text.color(Brush::Solid(Color::RED));
        assert_eq!(text.line_clamp_marker(), Some(marker));
        text.width(px(180.));
        assert!(text.line_clamp_marker().is_none());
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert!(text.line_clamp_marker().is_some());
    });
}
