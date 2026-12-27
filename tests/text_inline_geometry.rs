//! Font-content fragments and selection line boxes have different vertical semantics.
use cosmic_text::Cursor;
use gfx_ui::{
    build::Widget,
    elements::{Text, TextSelection},
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::{RichText, TextSpan, TextSpanStyle},
};
fn range(end: usize) -> TextSelection {
    TextSelection::new(Some(Cursor::new(0, 0)), Some(Cursor::new(0, end)))
}
#[test]
fn inline_fragments_use_font_extents_while_selection_keeps_full_line_height() {
    with_build_context(|ctx| {
        let copy = "A wrapped anchor with several words";
        let mut text = Text::build(ctx).unwrap();
        text.text(copy.to_owned())
            .font_size(14.)
            .line_height(35.)
            .width(px(120.));
        assert!(
            text.inline_range_geometry(range(copy.len()), ctx.font_system)
                .is_none()
        );
        semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
        let selection = text.selection_handle();
        selection.set(range(1));
        let pointers: Vec<_> = text
            .get_buffer()
            .layout_runs()
            .map(|r| r.glyphs.as_ptr())
            .collect();
        text.get_buffer_mut().set_redraw(false);
        let lines = text.range_geometry(range(copy.len())).unwrap();
        let inline = text
            .inline_range_geometry(range(copy.len()), ctx.font_system)
            .unwrap();
        assert_eq!(inline.rects.len(), lines.rects.len());
        assert!(inline.rects.len() > 1);
        for (font, line) in inline.rects.iter().zip(&lines.rects) {
            assert_eq!((font.0, font.2), (line.0, line.2));
            assert!(font.3 > 0. && font.3 < line.3);
            assert!(font.1 > line.1);
        }
        let font_height = inline.rects[0].3;
        assert!(!text.get_buffer().redraw());
        assert_eq!(selection.get(), range(1));
        assert_eq!(
            pointers,
            text.get_buffer()
                .layout_runs()
                .map(|r| r.glyphs.as_ptr())
                .collect::<Vec<_>>()
        );
        text.line_height(49.);
        assert!(
            text.inline_range_geometry(range(1), ctx.font_system)
                .is_none()
        );
        semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
        assert_eq!(
            text.inline_range_geometry(range(1), ctx.font_system)
                .unwrap()
                .rects[0]
                .3,
            font_height
        );
    });
}
#[test]
fn an_inline_owners_font_box_does_not_expand_to_its_larger_child_glyphs() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("parent".to_owned())
            .font_size(14.)
            .line_height(21.)
            .width(px(200.));
        semantic_snapshot(text.as_mut(), ctx, (300., 200.)).unwrap();
        let height = text
            .inline_range_geometry(range(6), ctx.font_system)
            .unwrap()
            .rects[0]
            .3;
        let mut child = TextSpan::new("Large child");
        child.style = TextSpanStyle {
            font_size: Some(24.),
            line_height: Some(36.0.into()),
            ..Default::default()
        };
        text.rich_text(RichText::new([child]).unwrap());
        semantic_snapshot(text.as_mut(), ctx, (300., 200.)).unwrap();
        assert_eq!(
            text.inline_range_geometry(range(11), ctx.font_system)
                .unwrap()
                .rects[0]
                .3,
            height
        );
        text.text("é".to_owned());
        semantic_snapshot(text.as_mut(), ctx, (300., 200.)).unwrap();
        assert!(
            text.inline_range_geometry(range(1), ctx.font_system)
                .is_none()
        );
        assert!(
            text.inline_range_geometry(TextSelection::default(), ctx.font_system)
                .unwrap()
                .rects
                .is_empty()
        );
        text.visible(false);
        assert!(
            text.inline_range_geometry(range(2), ctx.font_system)
                .is_none()
        );
    });
}
