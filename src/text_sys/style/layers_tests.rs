//! Defaults and authored declarations have distinct ownership, but one native cascade.
use super::*;
use crate::{
    build::Widget,
    elements::{Rect, Text},
    testing::with_build_context,
    text::{Family, TextAlign, TextWeight},
    var::{Derived, State, StateCell},
};
use std::rc::Rc;

#[test]
fn owner_authored_fields_overlay_local_defaults_before_inheriting_parent_declarations() {
    with_build_context(|ctx| {
        let parent = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(parent.id(), owner.id()).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        text.text("One native cascade".to_owned());
        ctx.provide_text_style(
            parent.id(),
            TextStyle {
                font_size: Some(28.),
                line_height: Some(35.0.into()),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_default_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(16.),
                line_height: Some(22.0.into()),
                weight: Some(TextWeight::MEDIUM),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_style(
            owner.id(),
            TextStyle {
                family: Some(Family::Serif),
                align: Some(TextAlign::Center),
                ..Default::default()
            },
        )
        .unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        assert_eq!(
            *reading.source().get_ref(),
            TextStyle {
                font_size: Some(16.),
                line_height: Some(22.0.into()),
                weight: Some(TextWeight::MEDIUM),
                family: Some(Family::Serif),
                align: Some(TextAlign::Center),
                ..Default::default()
            }
        );
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 16.);
        assert_eq!(text.get_line_height(), 22.);
        assert_eq!(
            text.get_buffer().lines[0].attrs_list().defaults().family,
            cosmic_text::Family::Serif
        );
        // The cascade retains the request even if a static face's shaping weight differs.
        assert_eq!(reading.source().get_ref().weight, Some(TextWeight::MEDIUM));
    });
}
#[test]
fn either_registration_order_and_rebinding_keep_the_other_layer_live() {
    for defaults_first in [true, false] {
        with_build_context(|ctx| {
            let owner = Rect::build(ctx).unwrap();
            let defaults = State::new(TextStyle {
                font_size: Some(16.),
                line_height: Some(22.0.into()),
                ..Default::default()
            });
            let author = State::new(TextStyle {
                family: Some(Family::Serif),
                ..Default::default()
            });
            if defaults_first {
                ctx.provide_default_text_style(owner.id(), &defaults)
                    .unwrap();
                ctx.provide_text_style(owner.id(), &author).unwrap();
            } else {
                ctx.provide_text_style(owner.id(), &author).unwrap();
                ctx.provide_default_text_style(owner.id(), &defaults)
                    .unwrap();
            }
            let reading = ctx
                .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
                .unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(16.));
            assert_eq!(reading.source().get_ref().family, Some(Family::Serif));
            defaults.update(|style| style.font_size = Some(18.));
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(18.));
            author.update(|style| style.font_size = Some(20.));
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(20.));
            ctx.provide_default_text_style(
                owner.id(),
                TextStyle {
                    font_size: Some(24.),
                    line_height: Some(30.0.into()),
                    ..Default::default()
                },
            )
            .unwrap();
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(20.));
            assert_eq!(reading.source().get_ref().line_height, Some(30.0.into()));
            ctx.provide_text_style(owner.id(), TextStyle::default())
                .unwrap();
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(24.));
            assert_eq!(reading.source().get_ref().family, None);
        });
    }
}
#[test]
fn explicit_text_setters_still_win_and_clearing_restores_the_same_owner_defaults() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        text.text("Explicit".to_owned()).font_size(30.);
        ctx.provide_default_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(16.),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(18.),
                ..Default::default()
            },
        )
        .unwrap();
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 30.);
        text.inherit_text_style();
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 18.);
        ctx.provide_text_style(owner.id(), TextStyle::default())
            .unwrap();
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 16.);
    });
}
#[test]
fn replacing_or_removing_one_layer_releases_only_its_producer() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let default_size = StateCell::new(16.0);
        let author_family = StateCell::new(Family::Serif);
        let default_token = Rc::new(());
        let default_weak = Rc::downgrade(&default_token);
        let author_token = Rc::new(());
        let author_weak = Rc::downgrade(&author_token);
        ctx.provide_default_text_style(
            owner.id(),
            Derived::computed_eq([default_size.dependency()], move || {
                let _ = &default_token;
                TextStyle {
                    font_size: Some(default_size.get_val()),
                    ..Default::default()
                }
            }),
        )
        .unwrap();
        ctx.provide_text_style(
            owner.id(),
            Derived::computed_eq([author_family.dependency()], move || {
                let _ = &author_token;
                TextStyle {
                    family: Some(author_family.get_val()),
                    ..Default::default()
                }
            }),
        )
        .unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        ctx.provide_default_text_style(owner.id(), TextStyle::default())
            .unwrap();
        assert!(default_weak.upgrade().is_none());
        assert!(author_weak.upgrade().is_some());
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().family, Some(Family::Serif));
        ctx.remove(owner.id()).unwrap();
        assert!(author_weak.upgrade().is_none());
        assert!(!reading.is_alive());
    });
}
#[test]
fn invalid_defaults_do_not_replace_either_valid_declaration() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        ctx.provide_default_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(16.),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_style(
            owner.id(),
            TextStyle {
                family: Some(Family::Serif),
                ..Default::default()
            },
        )
        .unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        let before = reading.source().get_ref().clone();
        assert!(
            ctx.provide_default_text_style(
                owner.id(),
                TextStyle {
                    font_size: Some(f32::NAN),
                    ..Default::default()
                }
            )
            .is_err()
        );
        reading.prepare(ctx).unwrap();
        assert_eq!(*reading.source().get_ref(), before);
    });
}
#[test]
fn current_color_and_ancestor_scope_share_layer_priority_without_observing_masked_colors() {
    with_build_context(|ctx| {
        let parent = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(parent.id(), owner.id()).unwrap();
        let black = crate::Color::BLACK;
        let blue = crate::Color::rgb(20, 60, 180);
        let green = crate::Color::rgb(20, 150, 40);
        ctx.provide_text_style(
            parent.id(),
            TextStyle {
                color: Some(crate::Brush::Solid(black)),
                ..Default::default()
            },
        )
        .unwrap();
        let defaults = State::new(TextStyle {
            color: Some(crate::Brush::Solid(crate::Color::WHITE)),
            ..Default::default()
        });
        let authored = State::new(TextStyle {
            color: Some(crate::Brush::Solid(blue)),
            ..Default::default()
        });
        ctx.provide_default_text_style(owner.id(), &defaults)
            .unwrap();
        ctx.provide_text_style(owner.id(), &authored).unwrap();
        let own = ctx
            .text_color_reader(owner.id(), TextColorScope::SelfAndAncestors)
            .unwrap();
        let ancestors = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        assert_eq!(*own.source().get_ref(), Some(crate::Brush::Solid(blue)));
        assert_eq!(
            *ancestors.source().get_ref(),
            Some(crate::Brush::Solid(black))
        );
        let revision = own.source().revision();
        ctx.redraw_signal.set(false);
        defaults.update(|style| style.color = Some(crate::Brush::Solid(green)));
        assert!(
            !ctx.redraw_signal.get(),
            "masked default color needlessly scheduled a color frame"
        );
        own.prepare(ctx).unwrap();
        assert_eq!(own.source().revision(), revision);
        authored.update(|style| style.color = None);
        own.prepare(ctx).unwrap();
        ancestors.prepare(ctx).unwrap();
        assert_eq!(*own.source().get_ref(), Some(crate::Brush::Solid(green)));
        assert_eq!(
            *ancestors.source().get_ref(),
            Some(crate::Brush::Solid(black))
        );
    });
}

#[test]
fn theme_base_component_recipe_and_authored_fields_have_independent_lifetimes() {
    for base_first in [true, false] {
        with_build_context(|ctx| {
            let owner = Rect::build(ctx).unwrap();
            let base = State::new(TextStyle {
                family: Some(Family::Serif),
                font_size: Some(16.0),
                ..Default::default()
            });
            let recipe = State::new(TextStyle {
                font_size: Some(14.0),
                wrap_style: Some(crate::text::TextWrapStyle::Balance),
                ..Default::default()
            });
            if base_first {
                ctx.provide_base_text_style(owner.id(), &base).unwrap();
                ctx.provide_default_text_style(owner.id(), &recipe).unwrap();
            } else {
                ctx.provide_default_text_style(owner.id(), &recipe).unwrap();
                ctx.provide_base_text_style(owner.id(), &base).unwrap();
            }
            let reading = ctx
                .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
                .unwrap();
            assert_eq!(reading.source().get_ref().family, Some(Family::Serif));
            assert_eq!(reading.source().get_ref().font_size, Some(14.0));
            assert_eq!(
                reading.source().get_ref().wrap_style,
                Some(crate::text::TextWrapStyle::Balance)
            );
            base.update(|s| s.font_size = Some(20.0));
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(14.0));
            recipe.update(|s| s.font_size = None);
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().font_size, Some(20.0));
            ctx.provide_text_style(
                owner.id(),
                TextStyle {
                    wrap_style: Some(crate::text::TextWrapStyle::Auto),
                    ..Default::default()
                },
            )
            .unwrap();
            ctx.provide_base_text_style(
                owner.id(),
                TextStyle {
                    family: Some(Family::Monospace),
                    ..Default::default()
                },
            )
            .unwrap();
            reading.prepare(ctx).unwrap();
            assert_eq!(reading.source().get_ref().family, Some(Family::Monospace));
            assert_eq!(
                reading.source().get_ref().wrap_style,
                Some(crate::text::TextWrapStyle::Auto)
            );
        });
    }
}

#[test]
fn component_and_wrapper_recipes_share_the_actual_owner_by_field() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        text.text("Composed text".to_owned());
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        let overlay = ctx.text_style_overlay(owner.as_ref()).unwrap();
        let color = Brush::Solid(crate::Color::rgb(30, 70, 110));
        ctx.provide_default_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(16.0),
                weight: Some(TextWeight::MEDIUM),
                ..Default::default()
            },
        )
        .unwrap();
        overlay
            .set(
                ctx,
                TextStyle {
                    color: Some(color.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(16.0));
        assert_eq!(reading.source().get_ref().weight, Some(TextWeight::MEDIUM));
        assert_eq!(reading.source().get_ref().color.as_ref(), Some(&color));
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 16.0);

        ctx.provide_default_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(18.0),
                ..Default::default()
            },
        )
        .unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(18.0));
        assert_eq!(reading.source().get_ref().color.as_ref(), Some(&color));
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 18.0);
    });
}
