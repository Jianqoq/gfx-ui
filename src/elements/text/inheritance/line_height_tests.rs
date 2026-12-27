//! Regression: unitless leading is inherited as a rule, never as an ancestor's pixel size.
use super::*;
use crate::text::{TextLineHeight, TextStyleScope};

#[test]
fn unitless_leading_uses_the_effective_leaf_font_without_rebuilding_ancestry() {
    with_build_context(|ctx| {
        let outer = Rect::build(ctx).unwrap();
        let inner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(outer.id(), inner.id()).unwrap();
        ctx.add_child(inner.id(), text.id()).unwrap();
        ctx.provide_text_style(
            outer.id(),
            TextStyle {
                font_size: Some(10.),
                line_height: Some(TextLineHeight::Multiple(1.25)),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_style(
            inner.id(),
            TextStyle {
                font_size: Some(18.),
                ..Default::default()
            },
        )
        .unwrap();
        text.text("Relative leading".to_owned());
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 22.5);

        let reading = ctx
            .text_style_reader(inner.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(
            reading.source().get_ref().line_height,
            Some(TextLineHeight::Multiple(1.25))
        );
        let sources = text.inheritance.values.clone();
        let size = StateCell::new(24.);
        text.font_size(&size);
        for value in [24., 28., 13.5] {
            size.set(value);
            assert!(!text.props.base.is_dirty(Text::INHERITED_DIRTY));
            frame(&mut text, ctx);
            assert_eq!(text.get_line_height(), value * 1.25);
            assert!(
                sources
                    .iter()
                    .zip(&text.inheritance.values)
                    .all(|(a, b)| Rc::ptr_eq(a, b))
            );
        }
    });
}

#[test]
fn explicit_pixel_bindings_shield_relative_rules_and_clearing_retires_the_binding() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(owner.id(), text.id()).unwrap();
        let inherited = State::new(TextStyle {
            font_size: Some(14.),
            line_height: Some(TextLineHeight::Multiple(1.375)),
            ..Default::default()
        });
        ctx.provide_text_style(owner.id(), &inherited).unwrap();
        let pixels = StateCell::new(26.);
        text.text("Explicit height".to_owned())
            .font_size(20.)
            .line_height(&pixels);
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 26.);
        inherited.update(|s| s.line_height = Some(TextLineHeight::Multiple(2.)));
        pixels.set(32.);
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 32.);
        text.inherit_text_style();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 14.);
        assert_eq!(text.get_line_height(), 28.);
        pixels.set(90.);
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 28.);
    });
}

#[test]
fn inherited_normal_uses_native_font_metrics_and_switches_to_pixels_or_relative_leading() {
    with_build_context(|ctx| {
        ctx.font_system
            .db_mut()
            .load_font_data(include_bytes!("../../../../tests/fonts/Inter.ttf").to_vec());
        crate::text_sys::font_defaults::configure_default_families(ctx.font_system, &[]);
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(owner.id(), text.id()).unwrap();
        let inherited = State::new(TextStyle {
            font_size: Some(14.),
            family: Some(Family::Name("Inter")),
            line_height: Some(TextLineHeight::Normal),
            ..Default::default()
        });
        ctx.provide_text_style(owner.id(), &inherited).unwrap();
        text.text("Font metrics".to_owned());
        for size in [14., 28.] {
            inherited.update(|s| s.font_size = Some(size));
            frame(&mut text, ctx);
            let metrics = metrics::resolved_font_metrics(&text, ctx.font_system).unwrap();
            assert_eq!(
                text.get_line_height(),
                metrics.ascent + metrics.descent + metrics.leading
            );
            assert!(text.props.attr.normal_line_height);
        }
        inherited.update(|s| s.line_height = Some(TextLineHeight::Pixels(19.25)));
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 19.25);
        assert!(!text.props.attr.normal_line_height);
        inherited.update(|s| {
            s.font_size = Some(56.);
            s.line_height = Some(TextLineHeight::Multiple(1.5));
        });
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 84.);
        inherited.update(|s| s.line_height = Some(TextLineHeight::Normal));
        frame(&mut text, ctx);
        let metrics = metrics::resolved_font_metrics(&text, ctx.font_system).unwrap();
        assert_eq!(
            text.get_line_height(),
            metrics.ascent + metrics.descent + metrics.leading
        );
    });
}

#[test]
fn invalid_line_height_declarations_reject_atomically_and_live_errors_recover() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(owner.id(), text.id()).unwrap();
        let inherited = State::new(TextStyle {
            font_size: Some(16.),
            line_height: Some(TextLineHeight::Multiple(1.5)),
            ..Default::default()
        });
        ctx.provide_text_style(owner.id(), &inherited).unwrap();
        text.text("Validated leading".to_owned());
        frame(&mut text, ctx);
        for invalid in [0., -1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for policy in [
                TextLineHeight::Pixels(invalid),
                TextLineHeight::Multiple(invalid),
            ] {
                assert!(
                    ctx.provide_text_style(
                        owner.id(),
                        TextStyle {
                            line_height: Some(policy),
                            ..Default::default()
                        }
                    )
                    .is_err()
                );
                frame(&mut text, ctx);
                assert_eq!(text.get_line_height(), 24.);
            }
        }
        inherited.update(|s| s.line_height = Some(TextLineHeight::Multiple(f32::NAN)));
        assert!(text.before_compute_layout(ctx, true).is_err());
        inherited.update(|s| s.line_height = Some(TextLineHeight::Multiple(1.25)));
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 20.);
    });
}

#[test]
fn relative_product_overflow_or_underflow_fails_instead_of_retaining_old_geometry() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(owner.id(), text.id()).unwrap();
        let inherited = State::new(TextStyle::default());
        ctx.provide_text_style(owner.id(), &inherited).unwrap();
        for (size, factor) in [(f32::MAX, 2.), (f32::from_bits(1), 0.5)] {
            inherited.set(TextStyle {
                font_size: Some(size),
                line_height: Some(TextLineHeight::Multiple(factor)),
                ..Default::default()
            });
            assert!(text.resolve_inherited_style(ctx).is_err());
            assert!(text.resolve_inherited_style(ctx).is_err());
        }
        inherited.set(TextStyle {
            font_size: Some(18.),
            line_height: Some(TextLineHeight::Multiple(1.375)),
            ..Default::default()
        });
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 24.75);
    });
}

#[test]
fn stable_relative_leading_and_color_updates_preserve_prepared_measurement() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(owner.id(), text.id()).unwrap();
        let inherited = State::new(TextStyle {
            font_size: Some(18.),
            line_height: Some(TextLineHeight::Multiple(1.375)),
            ..Default::default()
        });
        ctx.provide_text_style(owner.id(), &inherited).unwrap();
        text.text("Stable relative geometry".to_owned());
        frame(&mut text, ctx);
        let measured = ctx.tree.node(text.id()).unwrap().size();
        for color in [Color::BLACK, Color::WHITE] {
            inherited.update(|s| s.color = Some(Brush::Solid(color)));
            for _ in 0..2 {
                text.before_compute_layout(ctx, true).unwrap();
                assert!(!ctx.tree.node(text.id()).unwrap().is_dirty());
                assert_eq!(ctx.tree.node(text.id()).unwrap().size(), measured);
            }
        }
        ctx.tree.remove_child(owner.id(), text.id()).unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 16.);
        assert_eq!(text.get_line_height(), 24.);
        assert!(!text.props.attr.normal_line_height);
    });
}
