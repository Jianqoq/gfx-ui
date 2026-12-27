//! Same-root text composition is owned by its wrapper, independently of the wrapped control.
use super::*;
use crate::{
    Color,
    build::Widget,
    elements::Rect,
    testing::with_build_context,
    var::{Derived, State},
};
use std::rc::Rc;

fn style(color: Color) -> TextStyle {
    TextStyle {
        color: Some(Brush::Solid(color)),
        ..Default::default()
    }
}

#[test]
fn overlay_precedence_and_underlying_color_survive_rebind_clear_and_authored_style() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let lower = ctx.text_style_overlay(owner.as_ref()).unwrap();
        let upper = ctx.text_style_overlay(owner.as_ref()).unwrap();
        let underneath = upper.underlying_color(ctx).unwrap();
        let full = ctx
            .text_color_reader(owner.id(), TextColorScope::SelfAndAncestors)
            .unwrap();
        let source = State::new(style(Color::rgb(30, 70, 110)));
        ctx.provide_default_text_style(owner.id(), &source).unwrap();
        let lower_color = Color::rgb(40, 80, 100);
        let next_lower = Color::rgb(45, 83, 103);
        let upper_color = Color::rgb(200, 90, 70);

        lower.set(ctx, style(lower_color)).unwrap();
        upper.set(ctx, style(upper_color)).unwrap();
        let current = |ctx: &crate::build::BuildContext| {
            full.prepare(ctx).unwrap();
            full.source().get_ref().clone()
        };
        let below = |ctx: &crate::build::BuildContext| {
            underneath.prepare(ctx).unwrap();
            underneath.source().get_ref().clone()
        };
        assert_eq!(current(ctx), Some(Brush::Solid(upper_color)));
        assert_eq!(below(ctx), Some(Brush::Solid(lower_color)));
        lower.set(ctx, style(next_lower)).unwrap();
        assert_eq!(current(ctx), Some(Brush::Solid(upper_color)));
        assert_eq!(below(ctx), Some(Brush::Solid(next_lower)));

        ctx.provide_text_style(owner.id(), style(Color::BLACK))
            .unwrap();
        assert_eq!(current(ctx), Some(Brush::Solid(Color::BLACK)));
        assert_eq!(below(ctx), Some(Brush::Solid(next_lower)));
        ctx.provide_text_style(owner.id(), TextStyle::default())
            .unwrap();
        let invalid = TextStyle {
            font_size: Some(f32::NAN),
            ..style(Color::WHITE)
        };
        assert!(upper.set(ctx, invalid).is_err());
        assert_eq!(current(ctx), Some(Brush::Solid(upper_color)));
        upper.clear(ctx).unwrap();
        assert_eq!(current(ctx), Some(Brush::Solid(next_lower)));
        upper.set(ctx, style(upper_color)).unwrap();
        assert_eq!(current(ctx), Some(Brush::Solid(upper_color)));
        drop(lower);
        assert_eq!(below(ctx), style(Color::rgb(30, 70, 110)).color);
        source.set(style(Color::WHITE));
        assert_eq!(below(ctx), Some(Brush::Solid(Color::WHITE)));
    });
}

#[test]
fn overlay_producers_retire_when_the_root_or_its_handle_retires() {
    with_build_context(|ctx| {
        let parent = Rect::build(ctx).unwrap();
        let root = Rect::build(ctx).unwrap();
        ctx.tree.add_child(parent.id(), root.id()).unwrap();
        let token = Rc::new(Color::WHITE);
        let invert = crate::var::StateCell::new(false);
        let source = || {
            let owned = token.clone();
            let invert = invert.clone();
            Derived::computed_eq([invert.dependency()], move || {
                style(if invert.get_val() {
                    Color::BLACK
                } else {
                    *owned
                })
            })
        };
        let discovered = ctx
            .tree
            .node(parent.id())
            .unwrap()
            .child_ids()
            .next()
            .unwrap();
        let kept = ctx.text_style_overlay_at(discovered).unwrap();
        let removed = ctx.text_style_overlay(root.as_ref()).unwrap();
        kept.set(ctx, source()).unwrap();
        removed.set(ctx, source()).unwrap();
        assert_eq!(Rc::strong_count(&token), 3);
        drop(removed);
        assert_eq!(Rc::strong_count(&token), 2);
        with_build_context(|foreign| {
            let _other = Rect::build(foreign).unwrap();
            assert!(kept.set(foreign, TextStyle::default()).is_err());
        });
        ctx.remove(root.id()).unwrap();
        assert_eq!(Rc::strong_count(&token), 1);
        assert!(kept.clear(ctx).is_err());
        assert!(ctx.text_style_overlay_at(discovered).is_err());
    });
}
