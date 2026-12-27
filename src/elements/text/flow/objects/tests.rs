use super::*;
use crate::{
    build::Widget,
    elements::Text,
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
    text::{RichText, TextSpan},
};

fn configure(text: &mut Text, pieces: &[(usize, &str)], objects: &[TextInlineObject]) {
    text.rich_text(
        RichText::new(pieces.iter().map(|&(metadata, text)| TextSpan {
            metadata,
            ..TextSpan::new(text)
        }))
        .unwrap(),
    );
    text.set_inline_objects(objects.iter().copied()).unwrap();
}

fn placements(text: &Text) -> Vec<TextInlinePlacement> {
    text.with_prepared_layout(|view| view.inline_objects().collect())
        .unwrap()
}

#[test]
fn atomic_object_drives_intrinsic_size_baseline_paint_and_rewrap() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let object = TextInlineObject::new(7, 58.25, 35.0, 21.5).unwrap();
        configure(
            &mut text,
            &[(7, "Text "), (7, "\u{fffc}"), (0, " tail")],
            &[object],
        );
        text.width(px(200.));
        assert!(
            text.with_prepared_layout(|view| view.inline_objects().count())
                .is_none()
        );
        semantic_snapshot(text.as_mut(), ctx, (260., 160.)).unwrap();

        let wide = placements(&text);
        assert_eq!(wide.len(), 1);
        let [above] = wide.as_slice() else {
            unreachable!()
        };
        assert_eq!((above.bounds.2, above.bounds.3), (58.25, 35.));
        assert!(above.bounds.0 > 0.0 && above.bounds.1 >= 0.0);
        assert_eq!(above.baseline - above.bounds.1, 21.5);
        assert!(text.get_size().1 >= 35.0);
        text.with_prepared_layout(|view| {
            let run = view.runs().next().unwrap();
            assert_eq!(run.line_y, above.baseline);
            let marker = run
                .glyphs
                .iter()
                .find(|glyph| run.text.get(glyph.start..glyph.end) == Some("\u{fffc}"))
                .unwrap();
            assert_eq!(marker.w, above.bounds.2);
            assert!(!view.prepared.includes(0, marker));
            let ordinary = run.glyphs.iter().find(|glyph| glyph.start == 0).unwrap();
            assert_eq!(ordinary.metadata, 7);
            assert!(view.prepared.includes(0, ordinary));
        })
        .unwrap();

        text.width(px(58.5));
        semantic_snapshot(text.as_mut(), ctx, (260., 160.)).unwrap();
        let narrow = placements(&text);
        assert_eq!(narrow.len(), 1);
        assert_eq!(narrow[0].bounds.2, above.bounds.2);
        assert!(narrow[0].bounds.1 > above.bounds.1);
        assert!(text.get_size().1 >= wide[0].bounds.3 + 24.);
        let source = text.get_buffer();
        assert_eq!(source.lines[0].text(), "Text \u{fffc} tail");
    });
}

#[test]
fn metrics_replacement_preserves_source_and_validates_atomically() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let first = TextInlineObject::new(19, 34., 24., 18.).unwrap();
        configure(&mut text, &[(19, "\u{fffc}")], &[first]);
        text.width(px(200.));
        semantic_snapshot(text.as_mut(), ctx, (260., 150.)).unwrap();
        assert_eq!(placements(&text)[0].bounds.2, 34.);
        assert!(TextInlineObject::new(4, f32::NAN, 10., 5.).is_err());
        assert!(TextInlineObject::new(4, 3., 10., 12.).is_err());
        assert!(text.set_inline_objects([first, first]).is_err());
        assert_eq!(placements(&text)[0].bounds.2, 34.);

        let second = TextInlineObject::new(19, 71.625, 40., 28.).unwrap();
        text.set_inline_objects([second]).unwrap();
        assert!(
            text.with_prepared_layout(|view| view.inline_objects().count())
                .is_none()
        );
        semantic_snapshot(text.as_mut(), ctx, (260., 150.)).unwrap();
        assert_eq!(placements(&text)[0].bounds.2, 71.625);
        assert!(text.get_size().1 >= 40.);
        assert_eq!(text.get_buffer().lines[0].text(), "\u{fffc}");

        text.set_inline_objects([]).unwrap();
        semantic_snapshot(text.as_mut(), ctx, (260., 150.)).unwrap();
        assert!(placements(&text).is_empty());
        assert!(text.get_size().1 < 40.);
    });
}

#[test]
fn right_to_left_objects_keep_a_single_extent_with_multiple_paragraphs() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let a = TextInlineObject::new(1, 42.25, 28., 18.).unwrap();
        let b = TextInlineObject::new(2, 54., 32., 24.).unwrap();
        configure(
            &mut text,
            &[
                (0, "שלום "),
                (1, "\u{fffc}"),
                (0, " סוף\nנוסף "),
                (2, "\u{fffc}"),
            ],
            &[a, b],
        );
        text.width(px(80.));
        semantic_snapshot(text.as_mut(), ctx, (260., 250.)).unwrap();
        let objects = placements(&text);
        assert_eq!(objects.len(), 2);
        assert_eq!((objects[0].metadata, objects[0].bounds.2), (1, 42.25));
        assert_eq!((objects[1].metadata, objects[1].bounds.2), (2, 54.));
        assert!(objects[1].bounds.1 >= objects[0].bounds.1 + objects[0].bounds.3);
        text.with_prepared_layout(|view| assert!(view.runs().all(|run| run.rtl)))
            .unwrap();
    });
}

#[test]
fn exclusion_still_places_objects_in_later_paragraphs() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let object = TextInlineObject::new(9, 49.5, 32., 20.).unwrap();
        configure(
            &mut text,
            &[(0, "First line\nLast "), (9, "\u{fffc}")],
            &[object],
        );
        text.width(px(160.))
            .wrap_around_start(Some(crate::text::TextWrapExclusion {
                width: 46.0,
                height: 16.0,
                direction: crate::text::TextAlignDirection::Ltr,
            }));
        semantic_snapshot(text.as_mut(), ctx, (260., 160.)).unwrap();
        let atoms = placements(&text);
        assert_eq!(atoms.len(), 1);
        assert_eq!(atoms[0].bounds.2, 49.5);
        assert!(atoms[0].bounds.1 >= 16.0);
        text.with_prepared_layout(|view| {
            let run = view.runs().last().unwrap();
            assert!(
                run.glyphs
                    .iter()
                    .any(|glyph| glyph.metadata == 9 && glyph.w == 49.5)
            );
        })
        .unwrap();
    });
}

#[test]
fn a_clamped_object_excluded_by_the_marker_has_no_prepared_placement() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let object = TextInlineObject::new(11, 68.0, 24., 19.).unwrap();
        configure(
            &mut text,
            &[(11, "\u{fffc}"), (0, "\nSecond paragraph")],
            &[object],
        );
        text.width(px(72.))
            .ellipsize(crate::text::TextEllipsize::LineClamp(
                std::num::NonZeroUsize::MIN,
            ));
        semantic_snapshot(text.as_mut(), ctx, (260., 160.)).unwrap();
        assert!(text.line_clamp_marker().is_some());
        assert!(placements(&text).is_empty());
        text.with_prepared_layout(|view| {
            assert_eq!(view.runs().next().unwrap().glyphs[0].w, 68.0);
        })
        .unwrap();
    });
}

#[test]
fn an_ordinary_paragraph_keeps_auto_wrap_next_to_an_object() {
    with_build_context(|ctx| {
        ctx.font_system
            .db_mut()
            .load_font_data(include_bytes!("../../../../../tests/fonts/Inter.ttf").to_vec());
        let mut ordinary = Text::build(ctx).unwrap();
        let mut with_object = Text::build(ctx).unwrap();
        let pieces = [
            (
                0,
                "No tasks to show right now. Add a task to get started.\n",
            ),
            (8, "\u{fffc}"),
        ];
        configure(&mut ordinary, &pieces, &[]);
        configure(
            &mut with_object,
            &pieces,
            &[TextInlineObject::new(8, 35., 24., 18.).unwrap()],
        );
        for text in [&mut ordinary, &mut with_object] {
            text.family(crate::text::Family::Name("Inter"))
                .font_size(14.0)
                .width(px(260.0));
            semantic_snapshot(text.as_mut(), ctx, (400., 160.)).unwrap();
        }
        let first_paragraph = |text: &Text| {
            text.with_prepared_layout(|view| {
                view.runs()
                    .take_while(|run| run.line_i == 0)
                    .map(|run| run.line_w)
                    .collect::<Vec<_>>()
            })
            .unwrap()
        };
        assert_eq!(first_paragraph(&ordinary), first_paragraph(&with_object));
    });
}

#[test]
fn an_inline_object_uses_the_paragraph_baseline_when_it_wraps_onto_its_own_row() {
    with_build_context(|ctx| {
        ctx.font_system
            .db_mut()
            .load_font_data(include_bytes!("../../../../../tests/fonts/Inter.ttf").to_vec());
        let mut text = Text::build(ctx).unwrap();
        text.family(crate::text::Family::Name("Inter"))
            .font_size(16.)
            .weight(crate::text::TextWeight::MEDIUM)
            .line_height(24.)
            .width(px(74.));
        configure(
            &mut text,
            &[(0, "Market is "), (7, "\u{fffc}"), (0, " and updating")],
            &[TextInlineObject::new(7, 54.164_063, 20., 14.).unwrap()],
        );
        semantic_snapshot(text.as_mut(), ctx, (308., 280.)).unwrap();

        text.with_prepared_layout(|view| {
            let mut runs = view.runs();
            let reference = runs.next().unwrap();
            let object_row = runs.next().unwrap();
            assert_eq!(object_row.glyphs.len(), 1);
            assert_eq!(object_row.glyphs[0].metadata, 7);
            assert_eq!(object_row.line_height, reference.line_height);
            assert_eq!(
                object_row.line_y - object_row.line_top,
                reference.line_y - reference.line_top
            );
            let [placement] = view.inline_objects().collect::<Vec<_>>()[..] else {
                panic!("expected one placed object");
            };
            assert_eq!(placement.bounds.1, object_row.line_y - 14.0);
        })
        .unwrap();
    });
}

#[test]
fn the_object_uses_its_real_size_with_the_paragraph_strut() {
    use crate::text::{Family, TextAlignDirection, TextSpanStyle, TextWrapExclusion};

    with_build_context(|ctx| {
        ctx.font_system
            .db_mut()
            .load_font_data(include_bytes!("../../../../../tests/fonts/Inter.ttf").to_vec());
        let mut text = Text::build(ctx).unwrap();
        text.family(Family::Name("Inter"))
            .font_size(16.)
            .line_height(24.)
            .width(px(150.));
        text.text("Reference".to_owned());
        semantic_snapshot(text.as_mut(), ctx, (300., 150.)).unwrap();
        let baseline = text
            .with_prepared_layout(|view| view.runs().next().unwrap().line_y)
            .unwrap();

        // A rich span's font metrics are otherwise carried into the native shaped glyph.
        // Neither the small adjacent text nor the deliberately large marker can define
        // the default paragraph strut around the measured object.
        text.rich_text(
            RichText::new([
                TextSpan {
                    text: "Alongside ".into(),
                    style: TextSpanStyle {
                        font_size: Some(8.),
                        line_height: Some(10.0.into()),
                        ..Default::default()
                    },
                    metadata: 0,
                },
                TextSpan {
                    text: "\u{fffc}".into(),
                    style: TextSpanStyle {
                        font_size: Some(48.),
                        line_height: Some(72.0.into()),
                        ..Default::default()
                    },
                    metadata: 7,
                },
            ])
            .unwrap(),
        );
        text.set_inline_objects([TextInlineObject::new(7, 39., 20., 14.).unwrap()])
            .unwrap();
        for exclusion in [
            None,
            Some(TextWrapExclusion {
                width: 16.,
                height: 12.,
                direction: TextAlignDirection::Ltr,
            }),
        ] {
            text.wrap_around_start(exclusion);
            semantic_snapshot(text.as_mut(), ctx, (300., 150.)).unwrap();
            let atom = placements(&text)[0];
            assert_eq!(text.get_size().1, 24.);
            assert_eq!(atom.baseline, baseline);
            assert_eq!((atom.bounds.2, atom.bounds.3), (39., 20.));
        }
    });
}
