use gfx_ui::{
    Color,
    build::Widget,
    elements::Text,
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
    text::{Family, RichText, TextEllipsize, TextSpan, TextSpanStyle, TextWeight},
    var::State,
};
use std::num::NonZeroUsize;
fn rich(value: &str) -> RichText {
    RichText::new([TextSpan::new(value)]).unwrap()
}
fn source(text: &mut Text) -> String {
    text.editing_handle().text()
}

#[test]
fn mixed_spans_survive_metric_changes_resizing_and_ellipsis_without_flattening() {
    with_build_context(|ctx| {
        // Exact 500/600 assertions need a face that supplies both weights; platform generic
        // static faces may correctly choose a different nearest physical weight.
        ctx.font_system
            .db_mut()
            .load_font_data(include_bytes!("fonts/Inter.ttf").to_vec());
        let mut prefix = TextSpan::new("Ordinary words ");
        prefix.metadata = 7;
        let mut emphasis = TextSpan::new("emphasized larger words and a long trailing description");
        emphasis.metadata = 9;
        emphasis.style = TextSpanStyle {
            font_size: Some(18.),
            line_height: Some(27.0.into()),
            weight: Some(TextWeight::SEMIBOLD),
            color: Some(Color::RED),
            ..Default::default()
        };
        let value = RichText::new([prefix, emphasis]).unwrap();
        let expected = "Ordinary words emphasized larger words and a long trailing description";
        let mut text = Text::build(ctx).unwrap();
        text.family(Family::Name("Inter Variable"));
        text.rich_text(value)
            .font_size(14.)
            .line_height(21.)
            .width(px(180.));
        for (size, width, ellipsize) in [
            (14., 180., TextEllipsize::None),
            (16., 140., TextEllipsize::End(NonZeroUsize::new(2).unwrap())),
            (13., 210., TextEllipsize::None),
        ] {
            text.font_size(size)
                .weight(TextWeight::MEDIUM)
                .width(px(width))
                .ellipsize(ellipsize);
            semantic_snapshot(text.as_mut(), ctx, (300., 400.)).unwrap();
            assert_eq!(source(&mut text), expected);
            let buffer = text.get_buffer();
            let ordinary = buffer.lines[0].attrs_list().get_span(0);
            let emphasized = buffer.lines[0].attrs_list().get_span(16);
            assert_eq!(ordinary.metadata, 7);
            assert_eq!(ordinary.weight.0, 500);
            assert_eq!(emphasized.metadata, 9);
            assert_eq!(emphasized.weight.0, 600);
            assert_eq!(
                emphasized.color_opt,
                Some(cosmic_text::Color::rgb(255, 0, 0))
            );
            let runs = buffer.layout_runs().collect::<Vec<_>>();
            assert!(
                runs.iter()
                    .flat_map(|r| r.glyphs)
                    .any(|g| g.metadata == 7 && g.font_size == size)
            );
            assert!(
                runs.iter()
                    .flat_map(|r| r.glyphs)
                    .any(|g| g.metadata == 9 && g.font_size == 18.)
            );
        }
    });
}
#[test]
fn switching_plain_and_rich_sources_retires_previous_bindings() {
    with_build_context(|ctx| {
        let plain = State::new("Plain source".to_owned());
        let styled = State::new(rich("Rich source"));
        let mut text = Text::build(ctx).unwrap();
        text.text(&plain).width(px(200.));
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        text.rich_text(&styled);
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        plain.set("Retired plain source".to_owned());
        assert!(text.range_rects(Default::default()).is_some());
        assert_eq!(source(&mut text), "Rich source");
        styled.set(rich("Updated rich source"));
        assert!(text.range_rects(Default::default()).is_none());
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert_eq!(source(&mut text), "Updated rich source");
        text.text("Static plain source".to_owned());
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        styled.set(rich("Retired rich source"));
        assert!(text.range_rects(Default::default()).is_some());
        assert_eq!(source(&mut text), "Static plain source");
        let parent = State::new("Owned mapping".to_owned());
        text.rich_text(parent.selector(|value| rich(value)));
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert_eq!(source(&mut text), "Owned mapping");
        parent.set("Mapping still alive".to_owned());
        semantic_snapshot(text.as_mut(), ctx, (240., 100.)).unwrap();
        assert_eq!(source(&mut text), "Mapping still alive");
    });
}
#[test]
fn rich_content_preserves_empty_paragraphs_unicode_and_line_endings() {
    for value in ["", "é אב\n\nline\r\n", "\n", "\r\n\r\n"] {
        with_build_context(|ctx| {
            let mut text = Text::build(ctx).unwrap();
            text.rich_text(rich(value)).width(px(180.));
            semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
            assert_eq!(source(&mut text), value);
            text.font_size(18.);
            semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
            assert_eq!(source(&mut text), value);
        });
    }
}
#[test]
fn invalid_span_metrics_are_rejected_before_they_can_be_bound() {
    for value in [0., -1., f32::NAN, f32::INFINITY] {
        for style in [
            TextSpanStyle {
                font_size: Some(value),
                ..Default::default()
            },
            TextSpanStyle {
                line_height: Some(value.into()),
                ..Default::default()
            },
        ] {
            let mut span = TextSpan::new("Invalid");
            span.style = style;
            assert!(RichText::new([span]).is_err());
        }
    }
    for value in [f32::NAN, f32::NEG_INFINITY] {
        let mut span = TextSpan::new("Invalid");
        span.style.letter_spacing = Some(value);
        assert!(RichText::new([span]).is_err());
    }
    assert!(RichText::new(Vec::<TextSpan>::new()).is_ok());
    let mut span = TextSpan::new("Tracking");
    span.style.letter_spacing = Some(-0.01);
    assert!(RichText::new([span]).is_ok());
}

#[test]
fn span_ranges_cross_paragraph_endings_without_shifting_following_metadata() {
    with_build_context(|ctx| {
        let chunks = [("é", 1), ("\r", 2), ("\nאב", 3), ("\n", 4), ("tail", 5)];
        let value = RichText::new(chunks.map(|(value, metadata)| {
            let mut span = TextSpan::new(value);
            span.metadata = metadata;
            span
        }))
        .unwrap();
        let mut text = Text::build(ctx).unwrap();
        text.rich_text(value).width(px(180.));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(source(&mut text), "é\r\nאב\ntail");
        let buffer = text.get_buffer();
        assert_eq!(buffer.lines.len(), 3);
        for (index, expected) in [1, 3, 5].into_iter().enumerate() {
            assert_eq!(
                buffer.lines[index].attrs_list().get_span(0).metadata,
                expected
            );
        }
    });
}
#[test]
fn edited_content_keeps_authority_until_the_rich_property_changes() {
    with_build_context(|ctx| {
        let value = State::new(rich("Original property"));
        let mut text = Text::build(ctx).unwrap();
        text.rich_text(&value).width(px(180.));
        let editor = text.editing_handle();
        assert_eq!(editor.text(), "Original property");
        assert!(editor.replace("Edited\r\ncontent"));
        text.font_size(18.);
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(editor.text(), "Edited\r\ncontent");
        value.set(rich("Replacement property"));
        semantic_snapshot(text.as_mut(), ctx, (240., 200.)).unwrap();
        assert_eq!(editor.text(), "Replacement property");
    });
}
