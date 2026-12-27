//! Selected foreground is paint-only and preserves source/layout ownership.
use super::*;
use crate::{
    build::Widget,
    elements::Text,
    layout::StyleExt,
    prelude::px,
    testing::{semantic_snapshot, with_build_context},
    text::{Family, TextWrap},
};

#[test]
fn selection_background_does_not_replace_original_ink_by_default() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        let handle = text.selection_handle();
        assert!(handle.foreground_state().get_ref().is_none());
        text.selection_color(Color::rgb(0, 105, 202));
        assert!(handle.foreground_state().get_ref().is_none());
        assert!(!handle.get().has_range());
    });
}

#[test]
fn explicit_selection_foreground_is_reactive_without_layout_invalidation() {
    with_build_context(|ctx| {
        ctx.font_system
            .db_mut()
            .load_font_data(include_bytes!("../../../../tests/fonts/Inter.ttf").to_vec());
        let mut text = Text::build(ctx).unwrap();
        text.text("office".to_owned())
            .family(Family::Name("Inter"))
            .font_size(14.)
            .line_height(20.)
            .width(px(120.))
            .wrap(TextWrap::None);
        let handle = text.selection_handle();
        semantic_snapshot(text.as_mut(), ctx, (200., 80.)).unwrap();
        let glyphs = text
            .with_prepared_layout(|view| view.runs().next().unwrap().glyphs.as_ptr())
            .unwrap();
        let selection = TextSelection::new(Some(Cursor::new(0, 2)), Some(Cursor::new(0, 3)));
        handle.set(selection);
        handle.set_visible(true);
        let before = handle.selection_rects();
        let signal = text.props.base.get_redraw_signal();
        signal.set(false);
        handle
            .foreground_state()
            .set(Some(Brush::Solid(Color::WHITE)));
        assert!(signal.get(), "a foreground update must request a frame");
        assert!(!text.props.base.is_common_dirty(Text::LAYOUT_DIRTY));
        assert!(!text.props.base.is_dirty(Text::TEXT_DIRTY));
        assert_eq!(handle.get(), selection);
        assert_eq!(handle.selection_rects(), before);
        assert_eq!(handle.selected_text().as_deref(), Some("f"));
        semantic_snapshot(text.as_mut(), ctx, (200., 80.)).unwrap();
        assert_eq!(
            text.with_prepared_layout(|view| view.runs().next().unwrap().glyphs.as_ptr())
                .unwrap(),
            glyphs
        );
    });
}

#[test]
fn transparent_selection_foreground_and_reset_preserve_the_retained_range() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("kept source".to_owned());
        semantic_snapshot(text.as_mut(), ctx, (200., 80.)).unwrap();
        let handle = text.selection_handle();
        handle.select_all();
        let range = handle.get();
        text.selection_foreground(Color::TRANSPARENT);
        assert_eq!(
            *handle.foreground_state().get_ref(),
            Some(Brush::Solid(Color::TRANSPARENT))
        );
        handle.set_visible(false);
        assert_eq!(handle.get(), range);
        text.clear_selection_foreground();
        assert!(handle.foreground_state().get_ref().is_none());
        assert_eq!(handle.get(), range);
        assert_eq!(handle.selected_text().as_deref(), Some("kept source"));
    });
}

#[test]
fn inherited_selection_colors_preserve_cursors_and_authored_precedence() {
    use crate::{
        elements::Rect,
        rendering::backend::kurbo::Rect as PaintRect,
        text::{TextOverflow, TextSelectionColors, TextStyle},
    };

    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let palette = TextSelectionColors {
            background: Color::rgba(0, 65, 198, 0.8),
            foreground: Some(Color::WHITE),
        };
        let inactive = TextSelectionColors {
            background: Color::rgba(163, 163, 163, 0.6),
            foreground: Some(Color::rgb(50, 50, 50)),
        };
        let style = State::new(TextStyle {
            selection_colors: Some(palette),
            inactive_selection_colors: Some(inactive),
            ..Default::default()
        });
        ctx.provide_default_text_style(owner.id(), &style).unwrap();
        text.text("Badge".to_owned()).width(px(120.));
        let handle = text.selection_handle();
        semantic_snapshot(text.as_mut(), ctx, (200., 80.)).unwrap();
        let read = |text: &Text, focused| {
            PaintReading::new(
                &handle,
                PaintRect::new(0., 0., 120., 80.),
                TextOverflow::Visible,
                1.,
                crate::elements::text::paint::Placement::default(),
                text.inheritance.selection_colors_for(focused),
                None,
            )
        };
        assert_eq!(
            read(&text, true).foreground,
            None,
            "a collapsed label has no glyph cache"
        );
        handle.select_all();
        handle.set_visible(true);
        text.prepare_selection_paint(ctx.font_system);
        let initial = read(&text, true);
        assert_eq!(initial.foreground, Some(Brush::Solid(Color::WHITE)));
        assert_eq!(&initial.brush, &Brush::Solid(palette.background));
        let blurred = read(&text, false);
        assert_eq!(blurred.foreground, inactive.foreground.map(Brush::Solid));
        assert_eq!(blurred.brush, Brush::Solid(inactive.background));
        assert_eq!(blurred.rects, initial.rects);
        let range = handle.get();
        let geometry = handle.selection_rects();
        let authored = Color::rgb(0, 153, 255);
        // Writing the original handle default explicitly is still an author declaration.
        handle.color_state().set(Brush::Solid(authored));
        assert_eq!(read(&text, true).foreground, None);
        assert_eq!(&read(&text, true).brush, &Brush::Solid(authored));
        assert_eq!(&read(&text, false).brush, &Brush::Solid(authored));
        assert_eq!(read(&text, false).foreground, None);
        text.selection_foreground(Color::TRANSPARENT);
        assert_eq!(
            read(&text, true).foreground,
            Some(Brush::Solid(Color::TRANSPARENT))
        );
        text.clear_selection_foreground();
        style.update(|style| {
            style.selection_colors = None;
            style.inactive_selection_colors = None;
        });
        text.resolve_inherited_style(ctx).unwrap();
        assert_eq!(text.inheritance.selection_colors, None);
        assert_eq!(read(&text, true).foreground, None);
        assert_eq!(handle.get(), range);
        assert_eq!(handle.selection_rects(), geometry);
        assert_eq!(handle.selected_text().as_deref(), Some("Badge"));
        assert!(!text.props.base.is_common_dirty(Text::LAYOUT_DIRTY));
    });
}
