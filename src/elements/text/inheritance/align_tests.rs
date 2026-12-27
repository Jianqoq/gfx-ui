//! Resolve logical alignment at the actual Text leaf, independently of glyph bidi shaping.
use super::*;
use crate::{
    lib::cosmic_text::Align,
    text::{RichText, TextAlignDirection, TextSpan},
};

#[test]
fn logical_alignment_inherits_without_freezing_an_outer_physical_edge() {
    for caption in ["Latin caption", "مرحبا"] {
        with_build_context(|ctx| {
            let outer = Rect::build(ctx).unwrap();
            let inner = Rect::build(ctx).unwrap();
            let mut text = Text::build(ctx).unwrap();
            text.text(caption.to_owned());
            ctx.tree.add_child(outer.id(), inner.id()).unwrap();
            ctx.tree.add_child(inner.id(), text.id()).unwrap();
            let parent = State::new(TextStyle {
                align: Some(TextAlign::Start),
                align_direction: Some(TextAlignDirection::Rtl),
                ..Default::default()
            });
            let child = State::new(TextStyle {
                align_direction: Some(TextAlignDirection::Ltr),
                ..Default::default()
            });
            ctx.provide_text_style(outer.id(), &parent).unwrap();
            ctx.provide_text_style(inner.id(), &child).unwrap();
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Left));
            child.update(|style| style.align_direction = Some(TextAlignDirection::Rtl));
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Right));
            parent.update(|style| style.align = Some(TextAlign::Center));
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Center));
            child.set(TextStyle::default());
            parent.update(|style| style.align = Some(TextAlign::End));
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Left));
            parent.update(|style| style.align_direction = Some(TextAlignDirection::Ltr));
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Right));
        });
    }
}

#[test]
fn physical_alignment_and_authored_direction_keep_independent_precedence() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        text.text("Alignment".to_owned());
        ctx.tree.add_child(root.id(), text.id()).unwrap();
        let source = State::new(TextStyle {
            align: Some(TextAlign::Start),
            align_direction: Some(TextAlignDirection::Rtl),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &source).unwrap();
        text.align(TextAlign::Left);
        frame(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Left));
        text.align(TextAlign::Start)
            .align_direction(TextAlignDirection::Ltr);
        frame(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Left));
        text.align_direction(None);
        frame(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].align(), None);
        text.inherit_text_style();
        frame(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Right));
        ctx.provide_text_style(root.id(), TextStyle::default())
            .unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].align(), None);
    });
}

#[test]
fn direction_updates_plain_rich_and_buffer_authority_without_replacing_content_or_selection() {
    for rich in [false, true] {
        with_build_context(|ctx| {
            let root = Rect::build(ctx).unwrap();
            let mut text = Text::build(ctx).unwrap();
            if rich {
                text.rich_text(RichText::new([TextSpan::new("Original")]).unwrap());
            } else {
                text.text("Original".to_owned());
            }
            ctx.tree.add_child(root.id(), text.id()).unwrap();
            let source = State::new(TextStyle {
                align_direction: Some(TextAlignDirection::Rtl),
                ..Default::default()
            });
            ctx.provide_text_style(root.id(), &source).unwrap();
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Right));
            text.set_buffer("Edited value");
            text.mark_edited();
            let selection = text.selection_handle();
            let range = TextSelection::new(
                Some(cosmic_text::Cursor::new(0, 0)),
                Some(cosmic_text::Cursor::new(0, 6)),
            );
            selection.set(range);
            source.update(|style| style.align_direction = Some(TextAlignDirection::Ltr));
            frame(&mut text, ctx);
            assert_eq!(text.get_buffer().lines[0].text(), "Edited value");
            assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Left));
            assert_eq!(selection.get(), range);
        });
    }
}
#[test]
fn logical_right_alignment_keeps_width_dependent_render_cache_invalidation() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        text.text("One line".to_owned()).wrap(TextWrap::None);
        ctx.tree.add_child(root.id(), text.id()).unwrap();
        let source = State::new(TextStyle {
            align_direction: Some(TextAlignDirection::Rtl),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &source).unwrap();
        frame(&mut text, ctx);
        assert!(
            crate::elements::text::cached_text_scene_depends_on_size(
                &text.props.attr,
                &text.get_buffer()
            ),
            "logical RTL reused width-dependent right-aligned glyphs"
        );
        source.update(|style| style.align_direction = Some(TextAlignDirection::Ltr));
        frame(&mut text, ctx);
        assert!(
            !crate::elements::text::cached_text_scene_depends_on_size(
                &text.props.attr,
                &text.get_buffer()
            ),
            "logical LTR disabled the existing left-aligned fast path"
        );
    });
}

#[test]
fn paragraph_direction_updates_independently_of_alignment_without_replacing_source() {
    let frame = |text: &mut Text, ctx: &mut BuildContext| {
        crate::testing::semantic_snapshot(text, ctx, (400.0, 240.0)).unwrap();
    };
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        let source = State::new(TextStyle {
            align: Some(TextAlign::Start),
            align_direction: Some(TextAlignDirection::Ltr),
            direction: Some(TextDirection::Rtl),
            ..Default::default()
        });
        ctx.tree.add_child(root.id(), text.id()).unwrap();
        ctx.provide_text_style(root.id(), &source).unwrap();
        text.text("Buy بيع 12.5".to_owned()).wrap(TextWrap::None);
        frame(&mut text, ctx);
        assert_eq!(text.get_buffer().lines[0].align(), Some(Align::Left));
        let rtl = |text: &Text| {
            text.with_prepared_layout(|view| view.runs().next().unwrap().rtl)
                .unwrap()
        };
        assert!(rtl(&text));

        text.set_buffer("Buy 20");
        text.mark_edited();
        let range = TextSelection::new(
            Some(cosmic_text::Cursor::new(0, 0)),
            Some(cosmic_text::Cursor::new(0, 3)),
        );
        let selection = text.selection_handle();
        selection.set(range);
        text.direction(TextDirection::Ltr);
        frame(&mut text, ctx);
        assert!(!rtl(&text));
        assert_eq!(text.selected_text().as_deref(), Some("Buy"));
        text.inherit_text_style();
        frame(&mut text, ctx);
        assert!(rtl(&text));
        source.update(|style| style.direction = None);
        frame(&mut text, ctx);
        assert!(!rtl(&text));
        assert_eq!(text.get_buffer().direction(), cosmic_text::Direction::Auto);
        assert_eq!(selection.get(), range);
    });
}
