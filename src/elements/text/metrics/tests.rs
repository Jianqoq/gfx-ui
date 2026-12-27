use super::*;
use crate::{
    elements::Rect,
    testing::with_build_context,
    text::TextStyle,
    var::{State, StateCell},
};
fn load_fonts(ctx: &mut BuildContext) {
    ctx.font_system
        .db_mut()
        .load_font_data(include_bytes!("../../../../tests/fonts/Inter.ttf").to_vec());
    crate::text_sys::font_defaults::configure_default_families(ctx.font_system, &[]);
}
fn frame(text: &mut Text, ctx: &mut BuildContext) {
    text.before_compute_layout(ctx, true).unwrap();
    ctx.compute_layout(text.id(), (800., 600.)).unwrap();
}
#[test]
fn normal_height_tracks_inherited_fonts_and_retires_pixel_bindings_until_explicitly_restored() {
    with_build_context(|ctx| {
        load_fonts(ctx);
        let root = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(root.id(), text.id()).unwrap();
        let style = State::new(TextStyle {
            font_size: Some(14.),
            line_height: Some(70.0.into()),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &style).unwrap();
        let old = StateCell::new(90.);
        text.text("Text".to_owned())
            .line_height(&old)
            .line_height_normal();
        frame(text.as_mut(), ctx);
        let first = text.get_line_height();
        assert!(first > 0. && first < 70.);
        assert_eq!(ctx.tree.layout(text.id()).unwrap().size.height, first);
        assert_eq!(
            text.measure_text_size("Text\nText", ctx.font_system).1,
            first * 2.
        );
        old.set(999.);
        frame(text.as_mut(), ctx);
        assert_eq!(
            text.get_line_height(),
            first,
            "retired pixel source cannot change normal mode"
        );
        style.update(|s| s.font_size = Some(28.));
        frame(text.as_mut(), ctx);
        assert!(text.get_line_height() > first);
        text.line_height(19.25);
        frame(text.as_mut(), ctx);
        assert_eq!(
            ctx.tree.layout(text.id()).unwrap().size.height,
            19.25,
            "pixel line height remains fractional"
        );
        text.line_height_normal().inherit_text_style();
        frame(text.as_mut(), ctx);
        assert_eq!(
            text.get_line_height(),
            70.,
            "clearing authored style restores the ancestor pixel declaration"
        );
    });
}
#[test]
fn normal_mode_preserves_edited_content_and_font_changes_do_not_reset_the_property_source() {
    with_build_context(|ctx| {
        load_fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        text.text("Old property".to_owned());
        frame(text.as_mut(), ctx);
        text.set_buffer("Edited text");
        text.mark_edited();
        text.line_height_normal().font_size(22.);
        frame(text.as_mut(), ctx);
        assert_eq!(content::buffer_text(&text.buffer.borrow()), "Edited text");
        let normal = text.get_line_height();
        use crate::devtools::DevtoolsStyleProperty;
        text.set_devtools_style_override(DevtoolsStyleProperty::TextLineHeight, 23.75)
            .unwrap();
        frame(text.as_mut(), ctx);
        assert_eq!(text.get_line_height(), 23.75);
        text.clear_devtools_style_overrides();
        frame(text.as_mut(), ctx);
        assert_eq!(text.get_line_height(), normal);
        assert_eq!(content::buffer_text(&text.buffer.borrow()), "Edited text");
    });
}
#[test]
fn normal_height_resolves_empty_content_and_missing_named_family_but_rejects_invalid_font_size() {
    with_build_context(|ctx| {
        load_fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        text.family(Family::Name("A deliberately absent font family"))
            .font_size(14.)
            .line_height_normal();
        frame(text.as_mut(), ctx);
        assert!(text.get_line_height() > 0.);
        text.font_size(f32::NAN);
        assert!(
            text.before_compute_layout(ctx, true)
                .unwrap_err()
                .to_string()
                .contains("font metrics")
        );
    });
}

#[test]
fn inherited_style_resolution_allows_font_relative_layout_without_materializing_content() {
    with_build_context(|ctx| {
        load_fonts(ctx);
        let root = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.add_child(root.id(), text.id()).unwrap();
        let style = State::new(TextStyle {
            font_size: Some(22.),
            line_height: Some(80.0.into()),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &style).unwrap();
        text.text("Pending content".to_owned()).line_height_normal();
        let old = content::buffer_text(&text.buffer.borrow());
        text.resolve_inherited_style(ctx).unwrap();
        assert_eq!(text.get_font_size(), 22.);
        assert_eq!(
            content::buffer_text(&text.buffer.borrow()),
            old,
            "resolving declarations must not take content authority or shape a probe"
        );
        frame(text.as_mut(), ctx);
        assert_eq!(
            content::buffer_text(&text.buffer.borrow()),
            "Pending content"
        );
        assert!(text.get_line_height() > 0. && text.get_line_height() < 80.);
    });
}

#[test]
fn edit_handle_reads_prepared_line_height_through_normal_pixel_and_edited_content_changes() {
    with_build_context(|ctx| {
        load_fonts(ctx);
        let mut text = Text::build(ctx).unwrap();
        text.text("Cash".to_owned()).line_height_normal();
        let handle = text.editing_handle();
        let size = StateCell::new(14.0_f32);
        text.font_size(&size);
        for size_value in [14.0, 16.0, 22.0] {
            size.set(size_value);
            frame(text.as_mut(), ctx);
            assert_eq!(handle.line_height(), text.get_line_height());
            assert!(handle.line_height() > 0.0);
            assert_eq!(handle.text(), "Cash");
        }
        let pixels = StateCell::new(23.75_f32);
        text.line_height(&pixels);
        frame(text.as_mut(), ctx);
        assert_eq!(handle.line_height(), 23.75);
        assert!(handle.replace("USD"));
        pixels.set(27.25);
        frame(text.as_mut(), ctx);
        assert_eq!(handle.line_height(), 27.25);
        assert_eq!(handle.text(), "USD");
    });
}
