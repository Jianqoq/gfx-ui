//! Text must share one resolved content box across paint, shaping and selection.
use super::{Text, sync_buffer_size_to_bounds};
use crate::{
    build::Widget,
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
    text::TextWrap,
};

#[test]
fn resolved_padding_and_border_inset_the_text_selection_origin() {
    // The GroupLabel mismatch was caused by Text painting/interacting at the border origin.
    // Exercise the real leaf finalization, rather than compensating a component's position.
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Label".to_owned())
            .font_size(12.)
            .line_height(16.)
            .width(px(180.))
            .height(px(56.))
            .pad_left(px(6.))
            .pad_right(px(8.))
            .pad_top(px(4.))
            .pad_bottom(px(7.))
            .border_left(px(1.))
            .border_right(px(2.))
            .border_top(px(3.))
            .border_bottom(px(4.));
        text.wrap(TextWrap::None);
        let selection = text.selection_handle();
        semantic_snapshot(text.as_mut(), ctx, (220., 100.)).unwrap();
        text.get_buffer_mut()
            .shape_until_scroll(ctx.font_system, false);
        selection.select_all();
        selection.set_visible(true);
        let rects = selection.selection_rects();
        assert_eq!(rects.len(), 1);
        assert_eq!((rects[0].0, rects[0].1), (7., 7.));
        assert_eq!(text.get_size(), (180., 56.));

        // Updating insets without resizing the border box must move the same retained selection.
        text.pad_left(px(12.5)).pad_top(px(8.25));
        semantic_snapshot(text.as_mut(), ctx, (220., 100.)).unwrap();
        let rects = selection.selection_rects();
        assert_eq!((rects[0].0, rects[0].1), (13.5, 11.25));
        assert_eq!(text.get_size(), (180., 56.));
    });
}

#[test]
fn text_buffer_uses_resolved_content_extent_including_zero_sized_content() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("A line that wraps".to_owned())
            .width(px(100.))
            .height(px(50.))
            .pad_left(px(9.5))
            .pad_right(px(14.25))
            .pad_top(px(3.25))
            .pad_bottom(px(7.5))
            .border(px(1.25));
        semantic_snapshot(text.as_mut(), ctx, (200., 100.)).unwrap();
        sync_buffer_size_to_bounds(&mut text);
        assert_eq!(text.get_buffer().size(), (Some(73.75), Some(36.75)));

        text.width(px(20.)).height(px(5.));
        semantic_snapshot(text.as_mut(), ctx, (200., 100.)).unwrap();
        sync_buffer_size_to_bounds(&mut text);
        assert_eq!(text.get_buffer().size(), (Some(0.), Some(0.)));
    });
}

#[test]
fn source_ranges_marker_and_pointer_hits_follow_the_same_ancestor_transform_as_paint() {
    use crate::{elements::TextSelection, rendering::backend::kurbo::Affine, text::TextEllipsize};
    use cosmic_text::Cursor;
    use std::num::NonZeroUsize;
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("First line\nSecond line\nThird line".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(160.))
            .pad_left(px(7.))
            .pad_top(px(5.))
            .ellipsize(TextEllipsize::LineClamp(NonZeroUsize::new(2).unwrap()));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let range = TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, 1)));
        let before = text.range_rects(range).unwrap()[0];
        let marker_before = text.line_clamp_marker().unwrap();
        let _existing_handle = text.selection_handle();
        let transform = Affine::translate((17., 31.)) * Affine::scale(1.25);
        text.get_base_mut()
            .set_ancestor_presentation(transform, false);
        let actual = text.range_rects(range).unwrap()[0];
        assert_eq!(
            actual,
            (
                before.0 * 1.25 + 17.,
                before.1 * 1.25 + 31.,
                before.2 * 1.25,
                before.3 * 1.25
            )
        );
        let marker = text.line_clamp_marker().unwrap();
        assert_eq!(
            marker.bounds,
            (
                marker_before.bounds.0 * 1.25 + 17.,
                marker_before.bounds.1 * 1.25 + 31.,
                marker_before.bounds.2 * 1.25,
                marker_before.bounds.3 * 1.25
            )
        );
        let selection = text.selection_handle();
        let (x, y, width, height) = marker.bounds;
        assert_eq!(
            selection.collapse_at(x + width * 0.5, y + height * 0.5),
            Some(marker.cursor)
        );
    });
}

#[test]
fn noninvertible_transforms_publish_no_prepared_text_ranges_markers_or_pointer_hits() {
    use crate::{elements::TextSelection, rendering::backend::kurbo::Affine, text::TextEllipsize};
    use cosmic_text::Cursor;
    use std::num::NonZeroUsize;
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("First\nSecond\nThird".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(140.))
            .ellipsize(TextEllipsize::LineClamp(NonZeroUsize::new(2).unwrap()));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        text.get_base_mut()
            .set_ancestor_presentation(Affine::scale(0.), false);
        let range = TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, 1)));
        assert!(text.range_rects(range).is_none());
        assert!(text.line_clamp_marker().is_none());
        let selection = text.selection_handle();
        assert!(selection.collapse_at(0., 0.).is_none());
        assert!(selection.caret_rect(21., 1.).is_none());
    });
}

#[test]
fn direction_final_right_aligned_geometry_is_ready_before_paint() {
    use crate::{
        elements::TextSelection,
        text::{Family, TextAlign},
    };
    use cosmic_text::Cursor;
    with_build_context(|ctx| {
        ctx.font_system.db_mut().load_font_data(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fonts/Inter.ttf"
            ))
            .to_vec(),
        );
        let mut text = Text::build(ctx).unwrap();
        text.text("AAPL".to_owned())
            .family(Family::Name("Inter"))
            .font_size(14.)
            .line_height(24.)
            .width(px(200.))
            .height(px(24.))
            .align(TextAlign::Right);
        text.wrap(TextWrap::None);
        crate::testing::settled_semantic_snapshot(text.as_mut(), ctx, (240., 80.)).unwrap();
        let r = text
            .range_rects(TextSelection::new(
                Some(Cursor::new(0, 0)),
                Some(Cursor::new(0, 4)),
            ))
            .unwrap()[0];
        assert!(
            (r.0 + r.2 - 200.).abs() < 0.02,
            "prepared right-aligned fragments must use final content width before rendering: {r:?}"
        );
    });
}
