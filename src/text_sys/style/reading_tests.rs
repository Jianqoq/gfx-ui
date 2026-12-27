//! Sparse inherited declarations must resolve per property, independent of container recipes.
use super::*;
use crate::{
    Color,
    build::Widget,
    elements::Rect,
    testing::with_build_context,
    text::{TextAlign, TextWeight},
    var::{Derived, State},
};
use std::{cell::Cell, rc::Rc};

#[test]
fn style_readings_overlay_only_authored_fields_and_exclude_the_owner_when_requested() {
    with_build_context(|ctx| {
        let outer = Rect::build(ctx).unwrap();
        let inner = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(outer.id(), inner.id()).unwrap();
        ctx.tree.add_child(inner.id(), owner.id()).unwrap();
        ctx.provide_text_style(
            outer.id(),
            TextStyle {
                font_size: Some(18.),
                align: Some(TextAlign::Center),
                color: Some(Brush::Solid(Color::BLACK)),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_style(
            inner.id(),
            TextStyle {
                weight: Some(TextWeight::MEDIUM),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.provide_text_style(
            owner.id(),
            TextStyle {
                align: Some(TextAlign::Right),
                ..Default::default()
            },
        )
        .unwrap();
        let inherited = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        let own = ctx
            .text_style_reader(owner.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        assert_eq!(
            *inherited.source().get_ref(),
            TextStyle {
                font_size: Some(18.),
                weight: Some(TextWeight::MEDIUM),
                align: Some(TextAlign::Center),
                color: Some(Brush::Solid(Color::BLACK)),
                ..Default::default()
            }
        );
        assert_eq!(own.source().get_ref().align, Some(TextAlign::Right));
    });
}

#[test]
fn live_alignment_clear_replacement_and_reparenting_do_not_retain_old_producers() {
    with_build_context(|ctx| {
        let a = Rect::build(ctx).unwrap();
        let b = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(a.id(), owner.id()).unwrap();
        let input = State::new(TextStyle {
            align: Some(TextAlign::Center),
            ..Default::default()
        });
        let token = Rc::new(());
        let weak = Rc::downgrade(&token);
        let captured = token.clone();
        ctx.provide_text_style(
            a.id(),
            Derived::computed_eq([input.dependency()], {
                let input = input.clone();
                move || {
                    let _ = &captured;
                    input.get_ref().clone()
                }
            }),
        )
        .unwrap();
        drop(token);
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        input.update(|style| style.align = Some(TextAlign::Right));
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().align, Some(TextAlign::Right));
        input.update(|style| style.align = None);
        reading.prepare(ctx).unwrap();
        assert_eq!(*reading.source().get_ref(), TextStyle::default());
        ctx.provide_text_style(a.id(), TextStyle::default())
            .unwrap();
        assert!(weak.upgrade().is_none());
        ctx.provide_text_style(
            b.id(),
            TextStyle {
                align: Some(TextAlign::Left),
                ..Default::default()
            },
        )
        .unwrap();
        ctx.tree.remove_child(a.id(), owner.id()).unwrap();
        ctx.tree.add_child(b.id(), owner.id()).unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().align, Some(TextAlign::Left));
        ctx.redraw_signal.set(false);
        input.update(|style| style.font_size = Some(30.));
        assert!(!ctx.redraw_signal.get());
    });
}

#[test]
fn stable_readings_keep_subscriptions_and_skip_unchanged_publications() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(TextStyle {
            align: Some(TextAlign::Center),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        let revision = reading.source().revision();
        let epoch = reading.0.epoch();
        for _ in 0..64 {
            reading.prepare(ctx).unwrap();
        }
        let sibling = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), sibling.id()).unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.0.epoch(), epoch);
        assert_eq!(reading.source().revision(), revision);
        ctx.redraw_signal.set(false);
        let unchanged = parent.get_ref().clone();
        parent.set(unchanged);
        assert!(!ctx.redraw_signal.get());
    });
}

#[test]
fn invalid_reactive_style_is_not_published_and_can_recover() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(TextStyle {
            font_size: Some(18.),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        parent.update(|style| style.font_size = Some(f32::NAN));
        assert!(reading.prepare(ctx).is_err());
        assert_eq!(reading.source().get_ref().font_size, Some(18.));
        parent.update(|style| style.font_size = Some(20.));
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(20.));
    });
}

#[test]
fn owner_drop_window_teardown_and_foreign_context_cancel_observation() {
    let mut retained = None;
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(TextStyle {
            align: Some(TextAlign::Right),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        with_build_context(|other| assert!(reading.prepare(other).is_err()));
        ctx.remove(owner.id()).unwrap();
        assert!(!reading.is_alive());
        ctx.redraw_signal.set(false);
        parent.update(|style| style.align = Some(TextAlign::Left));
        assert!(!ctx.redraw_signal.get());
        let reading = ctx
            .text_style_reader(root.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        retained = Some(reading);
    });
    let reading = retained.unwrap();
    assert!(!reading.is_alive());
    with_build_context(|ctx| assert!(reading.prepare(ctx).is_err()));
}

#[test]
fn dependent_publication_settles_without_borrowing_sources_and_bounds_cycles() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(TextStyle {
            align: Some(TextAlign::Left),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        let output = reading.source();
        let state = parent.clone();
        let enabled = Rc::new(Cell::new(false));
        let cycle = enabled.clone();
        let current = output.clone();
        let callback = output.watch(move || {
            let align = current.get_ref().align;
            if cycle.get() {
                state.update(|style| {
                    style.align = Some(if align == Some(TextAlign::Right) {
                        TextAlign::Left
                    } else {
                        TextAlign::Right
                    })
                });
            } else if align == Some(TextAlign::Center) {
                state.update(|style| style.align = Some(TextAlign::Right));
            }
        });
        parent.update(|style| style.align = Some(TextAlign::Center));
        reading.prepare(ctx).unwrap();
        assert_eq!(output.get_ref().align, Some(TextAlign::Right));
        enabled.set(true);
        parent.update(|style| style.align = Some(TextAlign::Left));
        assert!(reading.prepare(ctx).is_err());
        drop(callback);
        reading.prepare(ctx).unwrap();
        assert_eq!(*output.get_ref(), *parent.get_ref());
    });
}
#[test]
fn correcting_a_failed_source_to_the_last_valid_value_still_requests_a_recovery_frame() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(TextStyle {
            font_size: Some(18.),
            ..Default::default()
        });
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        let revision = reading.source().revision();
        parent.update(|style| style.font_size = Some(f32::NAN));
        assert!(reading.prepare(ctx).is_err());
        ctx.redraw_signal.set(false);
        parent.update(|style| style.font_size = Some(18.));
        assert!(
            ctx.redraw_signal.get(),
            "last-valid-value recovery left the native frame error stuck"
        );
        reading.prepare(ctx).unwrap();
        assert!(!reading.0.is_pending());
        assert_eq!(
            reading.source().revision(),
            revision,
            "recovery needlessly republished unchanged geometry"
        );
    });
}
