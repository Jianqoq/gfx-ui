//! Inline leading consumes declarations at each span, with one retained text/selection buffer.
use gfx_ui::{
    Brush, Color,
    build::{BuildContext, Widget},
    elements::Text,
    testing::{semantic_snapshot, with_build_context},
    text::{Family, RichText, TextLineHeight, TextSpan, TextSpanStyle, TextStyle, TextWeight},
    var::State,
};

fn fonts(ctx: &mut BuildContext) {
    ctx.font_system
        .db_mut()
        .load_font_data(include_bytes!("fonts/Inter.ttf").to_vec());
    ctx.font_system.db_mut().set_sans_serif_family("Inter");
    ctx.default_font = Family::Name("Inter");
}
fn render(text: &mut Text, ctx: &mut BuildContext) {
    semantic_snapshot(text, ctx, (600., 400.)).unwrap();
}
fn span_metrics(text: &Text, index: usize) -> cosmic_text::Metrics {
    let buffer = text.get_buffer();
    buffer.lines[0]
        .attrs_list()
        .get_span(index)
        .metrics_opt
        .map(Into::into)
        .unwrap_or_else(|| buffer.metrics())
}
fn large(value: &str) -> RichText {
    RichText::new([TextSpan {
        text: value.to_owned(),
        style: TextSpanStyle {
            font_size: Some(24.),
            ..Default::default()
        },
        metadata: 17,
    }])
    .unwrap()
}
fn content(text: &Text) -> String {
    let buffer = text.get_buffer();
    buffer
        .lines
        .iter()
        .map(|line| [line.text(), line.ending().as_str()].concat())
        .collect()
}

#[test]
fn a_larger_inline_font_uses_inherited_unitless_leading() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        ctx.provide_text_style(
            text.id(),
            TextStyle {
                font_size: Some(16.),
                line_height: Some(TextLineHeight::Multiple(1.375)),
                ..Default::default()
            },
        )
        .unwrap();
        text.rich_text(large("Large inline text"));
        render(&mut text, ctx);
        let metrics = span_metrics(&text, 0);
        assert_eq!(metrics.font_size, 24.);
        assert_eq!(
            metrics.line_height, 33.,
            "unitless leading froze at the owning Text's 16px size"
        );
    });
}

#[test]
fn equal_owner_pixel_heights_do_not_hide_changes_between_pixel_and_relative_rules() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        let source = State::new(TextStyle {
            font_size: Some(16.),
            line_height: Some(TextLineHeight::Pixels(22.)),
            ..Default::default()
        });
        ctx.provide_text_style(text.id(), &source).unwrap();
        text.rich_text(large("One retained inline span"));
        render(&mut text, ctx);
        assert_eq!(span_metrics(&text, 0).line_height, 22.);
        source.update(|style| style.line_height = Some(TextLineHeight::Multiple(1.375)));
        render(&mut text, ctx);
        assert_eq!(text.get_line_height(), 22.);
        assert_eq!(span_metrics(&text, 0).line_height, 33.);
        text.line_height(22.);
        render(&mut text, ctx);
        assert_eq!(span_metrics(&text, 0).line_height, 22.);
        source.update(|style| style.line_height = Some(TextLineHeight::Multiple(2.)));
        text.before_compute_layout(ctx, true).unwrap();
        assert!(
            !ctx.tree.node(text.id()).unwrap().is_dirty(),
            "a shielded ancestor rule invalidated explicit pixel geometry"
        );
        text.inherit_text_style();
        render(&mut text, ctx);
        assert_eq!(text.get_line_height(), 32.);
        assert_eq!(span_metrics(&text, 0).line_height, 48.);
    });
}

#[test]
fn local_pixel_and_relative_declarations_keep_independent_font_size_inheritance() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        let source = State::new(TextStyle {
            font_size: Some(16.),
            line_height: Some(TextLineHeight::Multiple(1.375)),
            ..Default::default()
        });
        ctx.provide_text_style(text.id(), &source).unwrap();
        let style = |size, leading| TextSpanStyle {
            font_size: size,
            line_height: Some(leading),
            ..Default::default()
        };
        text.rich_text(
            RichText::new([
                TextSpan {
                    text: "a".into(),
                    style: style(Some(24.), TextLineHeight::Pixels(19.25)),
                    metadata: 1,
                },
                TextSpan {
                    text: "b".into(),
                    style: style(None, TextLineHeight::Multiple(1.5)),
                    metadata: 2,
                },
                TextSpan {
                    text: "c".into(),
                    style: style(Some(24.), TextLineHeight::Multiple(2.)),
                    metadata: 3,
                },
            ])
            .unwrap(),
        );
        for size in [16., 20.] {
            source.update(|style| style.font_size = Some(size));
            render(&mut text, ctx);
            assert_eq!(span_metrics(&text, 0).font_size, 24.);
            assert_eq!(span_metrics(&text, 0).line_height, 19.25);
            assert_eq!(span_metrics(&text, 1).font_size, size);
            assert_eq!(span_metrics(&text, 1).line_height, size * 1.5);
            assert_eq!(span_metrics(&text, 2).line_height, 48.);
        }
    });
}

#[test]
fn inherited_and_local_normal_rules_use_the_same_native_font_metrics_as_text() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        let mut reference = Text::build(ctx).unwrap();
        reference
            .family(Family::Name("Inter"))
            .weight(TextWeight::BOLD)
            .line_height_normal()
            .text("reference".to_owned());
        for (owner, local) in [
            (TextLineHeight::Pixels(40.), Some(TextLineHeight::Normal)),
            (TextLineHeight::Normal, None),
        ] {
            ctx.provide_text_style(
                text.id(),
                TextStyle {
                    font_size: Some(16.),
                    line_height: Some(owner),
                    ..Default::default()
                },
            )
            .unwrap();
            for size in [24., 28.] {
                text.rich_text(
                    RichText::new([TextSpan {
                        text: "Normal span".into(),
                        style: TextSpanStyle {
                            font_size: Some(size),
                            line_height: local,
                            family: Some(Family::Name("Inter")),
                            weight: Some(TextWeight::BOLD),
                            ..Default::default()
                        },
                        ..Default::default()
                    }])
                    .unwrap(),
                );
                reference.font_size(size);
                render(&mut reference, ctx);
                render(&mut text, ctx);
                assert_eq!(span_metrics(&text, 0).font_size, size);
                assert_eq!(
                    span_metrics(&text, 0).line_height,
                    reference.get_line_height()
                );
            }
        }
    });
}

#[test]
fn invalid_runtime_metrics_reject_before_changing_existing_content_and_recover() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        let source = State::new(large("Original"));
        text.rich_text(&source);
        render(&mut text, ctx);
        let handle = text.editing_handle();
        text.set_buffer("Existing edit");
        text.mark_edited();
        let invalid = RichText::new([TextSpan {
            text: "Invalid replacement".into(),
            style: TextSpanStyle {
                line_height: Some(TextLineHeight::Multiple(f32::MAX)),
                ..Default::default()
            },
            ..Default::default()
        }])
        .unwrap();
        source.set(invalid);
        assert!(text.before_compute_layout(ctx, true).is_err());
        assert_eq!(handle.text(), "Existing edit");
        assert_eq!(content(&text), "Existing edit");
        // A real edit retires the pending failed property and retains buffer authority.
        text.set_buffer("New edit wins");
        text.mark_edited();
        render(&mut text, ctx);
        assert_eq!(handle.text(), "New edit wins");
        source.set(large("Recovered"));
        render(&mut text, ctx);
        assert_eq!(handle.text(), "Recovered");
    });
}

#[test]
fn a_handle_can_materialize_rich_characters_before_font_dependent_preparation() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let value = "A\r\nB";
        text.rich_text(
            RichText::new([TextSpan {
                text: value.into(),
                style: TextSpanStyle {
                    font_size: Some(24.),
                    line_height: Some(TextLineHeight::Normal),
                    family: Some(Family::Name("Inter")),
                    ..Default::default()
                },
                metadata: 17,
            }])
            .unwrap(),
        );
        let handle = text.editing_handle();
        assert_eq!(handle.text(), value);
        fonts(ctx);
        render(&mut text, ctx);
        assert_eq!(handle.text(), value);
        assert_eq!(
            text.get_buffer().lines[0].attrs_list().get_span(0).metadata,
            17
        );
        assert!(span_metrics(&text, 0).line_height > 24.);
    });
}

#[test]
fn edits_after_a_pre_layout_handle_are_not_replaced_by_delayed_rich_formatting() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        text.rich_text(large("Unedited source"));
        let handle = text.editing_handle();
        assert_eq!(handle.text(), "Unedited source");
        text.set_buffer("User edit\r\nSecond line");
        text.mark_edited();
        text.font_size(18.);
        render(&mut text, ctx);
        assert_eq!(handle.text(), "User edit\r\nSecond line");
        assert_eq!(
            text.get_buffer().lines[0].attrs_list().get_span(0).metadata,
            0
        );
    });
}

#[test]
fn typography_reuses_character_storage_and_stable_color_frames_keep_measurement() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        let source = State::new(TextStyle {
            font_size: Some(16.),
            line_height: Some(TextLineHeight::Multiple(1.375)),
            ..Default::default()
        });
        ctx.provide_text_style(text.id(), &source).unwrap();
        text.rich_text(large("Stable rich characters"));
        render(&mut text, ctx);
        let storage = text.get_buffer().lines[0].text().as_ptr();
        source.update(|style| style.font_size = Some(18.));
        render(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].text().as_ptr(), storage);
        source.update(|style| style.color = Some(Brush::Solid(Color::RED)));
        for _ in 0..2 {
            text.before_compute_layout(ctx, true).unwrap();
            assert!(!ctx.tree.node(text.id()).unwrap().is_dirty());
            assert_eq!(text.get_buffer().lines[0].text().as_ptr(), storage);
        }
        assert_eq!(span_metrics(&text, 0).line_height, 33.);
    });
}

#[test]
fn invalid_local_declarations_and_known_relative_products_fail_at_construction() {
    for value in [0., -1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for leading in [
            TextLineHeight::Pixels(value),
            TextLineHeight::Multiple(value),
        ] {
            assert!(
                RichText::new([TextSpan {
                    style: TextSpanStyle {
                        line_height: Some(leading),
                        ..Default::default()
                    },
                    ..Default::default()
                }])
                .is_err()
            );
        }
    }
    for (size, factor) in [(f32::MAX, 2.), (f32::from_bits(1), 0.5)] {
        assert!(
            RichText::new([TextSpan {
                style: TextSpanStyle {
                    font_size: Some(size),
                    line_height: Some(TextLineHeight::Multiple(factor)),
                    ..Default::default()
                },
                ..Default::default()
            }])
            .is_err()
        );
    }
}
#[test]
fn selection_clear_callbacks_do_not_lose_a_newer_property_value() {
    with_build_context(|ctx| {
        fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        let source = State::new(large("Original"));
        text.rich_text(&source);
        render(&mut text, ctx);
        let selection = text.selection_handle();
        selection.collapse_to_start();
        let next = source.clone();
        let _watch = selection.watch(move |range| {
            if range.anchor().is_none() {
                next.set(large("Newer callback value"));
            }
        });
        source.set(large("Intermediate"));
        render(&mut text, ctx);
        render(&mut text, ctx);
        assert_eq!(
            content(&text),
            "Newer callback value",
            "an older content preparation cleared the callback's newer dirty notification"
        );
    });
}
