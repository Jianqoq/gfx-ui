use gfx_ui::{
    build::Widget,
    elements::Text,
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::{TextEllipsize, TextWrap},
};
use std::num::NonZeroUsize;
const COPY: &str = "This long description tests actual shaped ellipsis at the end of its second line. The original text must remain available for selection and copying.";
#[test]
fn shaped_ellipsis_limits_height_without_replacing_the_original_text() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text(COPY.to_owned())
            .accessible_name(COPY)
            .font_size(14.)
            .line_height(21.)
            .width(px(160.))
            .ellipsize(TextEllipsize::End(NonZeroUsize::new(2).unwrap()));
        let snapshot = semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
        assert_eq!(text.get_size().1, 42.);
        let buffer = text.get_buffer();
        assert_eq!(buffer.lines[0].text(), COPY);
        assert!(buffer.layout_runs().count() <= 2);
        assert!(
            buffer
                .layout_runs()
                .any(|run| run.glyphs.iter().any(|g| g.start == g.end)),
            "the ellipsis glyph must map to a source boundary"
        );
        drop(buffer);
        let selection = text.selection_handle();
        selection.select_all();
        assert_eq!(selection.selected_text().as_deref(), Some(COPY));
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|n| n.name.as_deref() == Some(COPY))
        );
    });
}
#[test]
fn short_text_and_unwrapped_ellipsis_keep_their_source_content() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Short".to_owned())
            .width(px(240.))
            .ellipsize(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert!(
            !text
                .get_buffer()
                .layout_runs()
                .any(|r| r.glyphs.iter().any(|g| g.start == g.end))
        );
        text.text(COPY.to_owned()).width(px(60.));
        text.wrap(TextWrap::None);
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert!(
            text.get_buffer()
                .layout_runs()
                .any(|r| r.glyphs.iter().any(|g| g.start == g.end))
        );
        assert_eq!(text.get_buffer().lines[0].text(), COPY);
    });
}

#[test]
fn live_ellipsis_can_be_overridden_and_ancestry_defaults_can_resume() {
    use gfx_ui::{
        elements::Rect,
        macros::component,
        text::TextStyle,
        var::{State, StateCell},
    };
    #[component(hierarchy:root {text})]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        text: Text,
    }
    with_build_context(|ctx| {
        let mut row = Fixture::build(ctx).unwrap();
        row.root.width(px(160.));
        let inherited = State::new(TextStyle {
            font_size: Some(14.),
            line_height: Some(21.0.into()),
            ellipsize: Some(TextEllipsize::End(NonZeroUsize::new(2).unwrap())),
            ..Default::default()
        });
        ctx.provide_text_style(row.root.id(), &inherited).unwrap();
        row.text.text(COPY.to_owned());
        semantic_snapshot(row.as_mut(), ctx, (240., 300.)).unwrap();
        assert_eq!(row.text.get_size().1, 42.);
        let own = StateCell::new(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
        row.text.ellipsize(&own);
        inherited.update(|s| s.ellipsize = Some(TextEllipsize::None));
        semantic_snapshot(row.as_mut(), ctx, (240., 300.)).unwrap();
        assert_eq!(row.text.get_size().1, 21.);
        own.set(TextEllipsize::None);
        semantic_snapshot(row.as_mut(), ctx, (240., 300.)).unwrap();
        assert!(row.text.get_size().1 > 42.);
        row.text.inherit_text_style();
        inherited.update(|s| s.ellipsize = Some(TextEllipsize::End(NonZeroUsize::new(2).unwrap())));
        own.set(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
        semantic_snapshot(row.as_mut(), ctx, (240., 300.)).unwrap();
        assert_eq!(
            row.text.get_size().1,
            42.,
            "the detached explicit source cannot regain authority"
        );
    });
}
#[test]
fn unicode_ellipsis_hit_uses_the_shared_source_boundary_and_copy_is_complete() {
    use unicode_segmentation::UnicodeSegmentation;
    for value in [
        "a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301} a\u{301}",
        "אבגדה וזחטי כלמנס עפצקר שתאבג דהוזח טיכלמ נסעפצ קרשתא",
        "Hello שלום mixed text with several words that need more lines than fit",
        "👨‍👩‍👧‍👦 family 👨‍👩‍👧‍👦 family 👨‍👩‍👧‍👦 family 👨‍👩‍👧‍👦 family",
    ] {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text(value.to_owned())
                .font_size(14.)
                .line_height(21.)
                .width(px(90.))
                .ellipsize(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
            let selection = text.selection_handle();
            semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
            let hit = {
                let buffer = text.get_buffer();
                let run = buffer.layout_runs().next().unwrap();
                let glyph = run
                    .glyphs
                    .iter()
                    .find(|g| g.start == g.end)
                    .expect("expected an ellipsis");
                assert!(
                    value.grapheme_indices(true).any(|(i, _)| i == glyph.start)
                        || glyph.start == value.len()
                );
                (
                    glyph.x + glyph.w * 0.5,
                    run.line_top + run.line_height * 0.5,
                    glyph.start,
                    run.line_i,
                )
            };
            selection.pointer_pressed(hit.0, hit.1).unwrap();
            let cursor = selection.get().active().unwrap();
            assert_eq!((cursor.line, cursor.index), (hit.3, hit.2));
            selection.select_all();
            assert_eq!(selection.selected_text().as_deref(), Some(value));
        });
    }
}
#[test]
fn ellipsis_relayout_preserves_rich_span_metadata_and_logical_paragraphs() {
    use cosmic_text::{Attrs, Shaping};
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.font_size(14.).line_height(21.).width(px(160.));
        semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
        text.get_buffer_mut().set_rich_text(
            [
                ("Rich prefix ", Attrs::new().metadata(7)),
                (COPY, Attrs::new().metadata(9)),
            ],
            &Attrs::new(),
            Shaping::Advanced,
            None,
        );
        text.mark_edited();
        for mode in [
            TextEllipsize::End(NonZeroUsize::new(2).unwrap()),
            TextEllipsize::None,
        ] {
            text.ellipsize(mode);
            semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
            let buffer = text.get_buffer();
            assert_eq!(buffer.lines[0].text(), format!("Rich prefix {COPY}"));
            assert!(
                buffer
                    .layout_runs()
                    .flat_map(|r| r.glyphs)
                    .any(|g| g.metadata == 7)
            );
            assert!(
                buffer
                    .layout_runs()
                    .flat_map(|r| r.glyphs)
                    .any(|g| g.metadata == 9)
            );
        }
        text.text(format!("{COPY}\n{COPY}"))
            .ellipsize(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
        semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
        assert_eq!(text.get_buffer().lines.len(), 2);
        assert_eq!(
            text.get_size().1,
            42.,
            "this display policy applies independently per logical paragraph"
        );
    });
}

#[test]
fn resizing_through_zero_extent_keeps_the_source_and_line_budget() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text(COPY.to_owned())
            .font_size(14.)
            .line_height(21.)
            .ellipsize(TextEllipsize::End(NonZeroUsize::new(1).unwrap()));
        for width in [0., 1., 8., 160., 1000., 0., 160.] {
            text.width(px(width));
            semantic_snapshot(text.as_mut(), ctx, (1200., 300.)).unwrap();
            let buffer = text.get_buffer();
            assert_eq!(buffer.lines[0].text(), COPY);
            assert!(buffer.layout_runs().count() <= 1);
            assert!(buffer.layout_runs().all(|run| {
                run.glyphs
                    .iter()
                    .all(|g| g.x.is_finite() && g.y.is_finite() && g.w.is_finite())
            }));
            assert!(text.get_size().1 <= 21.);
        }
    });
}

#[test]
fn wrapped_ellipsis_keeps_the_unclamped_soft_break_boundary() {
    for wrap in [TextWrap::Word, TextWrap::WordOrGlyph] {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.text(COPY.to_owned())
                .font_size(14.)
                .line_height(21.)
                .width(px(160.));
            text.wrap(wrap);
            semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
            let starts: Vec<_> = text
                .get_buffer()
                .layout_runs()
                .take(2)
                .map(|r| r.glyphs.iter().map(|g| g.start).min().unwrap())
                .collect();
            text.ellipsize(TextEllipsize::End(NonZeroUsize::new(2).unwrap()));
            semantic_snapshot(text.as_mut(), ctx, (240., 300.)).unwrap();
            let clamped: Vec<_> = text
                .get_buffer()
                .layout_runs()
                .map(|r| {
                    r.glyphs
                        .iter()
                        .filter(|g| g.start != g.end)
                        .map(|g| g.start)
                        .min()
                        .unwrap()
                })
                .collect();
            assert_eq!(
                clamped, starts,
                "display truncation must not move a discarded wrap-space onto the next line"
            );
        });
    }
}
