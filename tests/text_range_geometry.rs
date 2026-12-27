use cosmic_text::Cursor;
use gfx_ui::{
    build::Widget,
    elements::{Text, TextSelection},
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::TextEllipsize,
};
use std::num::NonZeroUsize;
fn range(start: usize, end: usize) -> TextSelection {
    TextSelection::new(Some(Cursor::new(0, start)), Some(Cursor::new(0, end)))
}
#[test]
fn reading_multiline_ranges_preserves_the_buffer_and_user_selection() {
    with_build_context(|ctx| {
        let copy = "Several words flow across multiple lines without changing the retained user selection.";
        let mut text = Text::build(ctx).unwrap();
        text.text(copy.to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(160.))
            .pad_left(px(6.))
            .pad_top(px(4.))
            .border(px(1.));
        assert!(text.range_rects(range(0, copy.len())).is_none());
        let selection = text.selection_handle();
        semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
        selection.set(range(8, 13));
        let source = text.get_buffer();
        let rectangles = text.range_rects(range(0, copy.len())).unwrap();
        assert!(rectangles.len() > 1);
        assert_eq!(rectangles[0].0, 7.);
        assert_eq!(rectangles[0].1, 5.);
        assert!(rectangles.iter().all(|r| r.2 > 0. && r.3 == 21.));
        assert_eq!(rectangles, text.range_rects(range(copy.len(), 0)).unwrap());
        assert_eq!(source.lines[0].text(), copy);
        assert_eq!(selection.get(), range(8, 13));
        assert_eq!(selection.selected_text().as_deref(), Some("words"));
    });
}
#[test]
fn invalid_unicode_ranges_and_pending_content_never_return_unrelated_geometry() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("éx".to_owned()).width(px(160.));
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert!(text.range_rects(range(1, 3)).is_none());
        assert!(text.range_rects(range(0, 4)).is_none());
        assert_eq!(text.range_rects(range(2, 2)), Some(Vec::new()));
        assert_eq!(text.range_rects(TextSelection::default()), Some(Vec::new()));
        assert!(text.range_rects(range(0, 3)).unwrap()[0].2 > 0.);
        text.text("Changed source".to_owned());
        assert!(text.range_rects(range(0, 3)).is_none());
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert!(text.range_rects(range(0, 3)).is_some());
    });
}
#[test]
fn elided_and_bidirectional_ranges_use_the_current_shaped_view() {
    for copy in [
        "A long label which is truncated after one visual line",
        "אבגדה mixed direction text which wraps across several lines",
    ] {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text(copy.to_owned())
                .font_size(14.)
                .line_height(21.)
                .width(px(100.))
                .ellipsize(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
            semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
            let rects = text.range_rects(range(0, copy.len())).unwrap();
            assert!(!rects.is_empty());
            assert!(
                rects
                    .iter()
                    .all(|r| r.0.is_finite() && r.1 == 0. && r.2 > 0. && r.3 == 21.)
            );
            assert_eq!(rects, text.range_rects(range(copy.len(), 0)).unwrap());
            assert_eq!(text.get_buffer().lines[0].text(), copy);
        });
    }
}

#[test]
fn geometry_requires_visible_prepared_content_and_current_local_layout() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        assert!(text.range_rects(TextSelection::default()).is_none());
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(text.range_rects(TextSelection::default()), Some(Vec::new()));
        text.text("Several words which wrap across a narrow column".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(160.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let original = text.range_rects(range(0, 45)).unwrap();
        text.width(px(80.));
        assert!(
            text.range_rects(range(0, 45)).is_none(),
            "pending width must not expose the former line boxes"
        );
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert!(text.range_rects(range(0, 45)).unwrap().len() > original.len());
        text.font_size(18.);
        assert!(text.range_rects(range(0, 45)).is_none());
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        text.visible(false);
        assert!(text.range_rects(range(0, 45)).is_none());
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert!(text.range_rects(range(0, 45)).is_none());
        assert!(text.range_rects(range(0, 999)).is_none());
        text.visible(true);
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert!(text.range_rects(range(0, 45)).is_some());
    });
}

#[test]
fn selection_handle_created_after_layout_uses_the_prepared_content_origin() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("abcdefghij".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(180.))
            .pad_left(px(13.))
            .pad_top(px(9.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let first = text.range_rects(range(0, 1)).unwrap()[0];
        let selection = text.selection_handle();
        let hit = selection
            .collapse_at(first.0 + 0.01, first.1 + first.3 * 0.5)
            .unwrap();
        assert_eq!((hit.line, hit.index), (0, 0));
    });
}

#[test]
fn selecting_the_last_paragraph_does_not_include_earlier_paragraphs() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("First line\nSecond line\nThird line".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(180.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        let range = TextSelection::new(Some(Cursor::new(2, 0)), Some(Cursor::new(2, 10)));
        let rectangles = text.range_rects(range).unwrap();
        assert_eq!(rectangles.len(), 1);
        assert_eq!(rectangles[0].1, 42.);
    });
}

#[test]
fn source_fragments_keep_their_affine_instead_of_hit_testing_rotated_bounding_boxes() {
    use gfx_ui::{
        elements::Rect,
        lib::peniko::kurbo::{Affine, Point},
        macros::component,
    };
    #[component(hierarchy: root { text })]
    struct Surface {
        #[child]
        #[view_transform]
        root: Rect,
        #[child]
        text: Text,
    }
    with_build_context(|ctx| {
        let mut surface = Surface::build(ctx).unwrap();
        surface
            .root
            .width(px(200.))
            .height(px(200.))
            .translate(Affine::translate((80., 40.)) * Affine::rotate(0.4));
        surface
            .text
            .text("A wrapped link with several words".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(100.))
            .pad_left(px(7.))
            .pad_top(px(5.));
        assert!(surface.text.range_geometry(range(0, 1)).is_none());
        semantic_snapshot(surface.as_mut(), ctx, (400., 400.)).unwrap();
        let geometry = surface.text.range_geometry(range(0, 31)).unwrap();
        assert!(geometry.rects.len() > 1);
        let (x, y, w, h) = geometry.rects[0];
        let inside =
            geometry.transform * Point::new(f64::from(x + w * 0.5), f64::from(y + h * 0.5));
        assert!(geometry.contains_point((inside.x as f32, inside.y as f32)));
        let boxes = geometry.clone().into_window_rects();
        assert_eq!(boxes, surface.text.range_rects(range(0, 31)).unwrap());
        let (bx, by, _, _) = boxes[0];
        assert!(
            !geometry.contains_point((bx + 0.001, by + 0.001)),
            "a rotated bounding-box corner is not source text"
        );
        assert_eq!(
            surface.text.get_buffer().lines[0].text(),
            "A wrapped link with several words"
        );
        surface.text.text("changed".to_owned());
        assert!(surface.text.range_geometry(range(0, 1)).is_none());
    });
}
