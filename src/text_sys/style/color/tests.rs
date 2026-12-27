use super::super::TextStyle;
use super::*;
use crate::{Color, build::Widget, elements::Rect, testing::with_build_context, var::Derived};
use std::{cell::RefCell, rc::Rc};
fn style(color: Color) -> TextStyle {
    TextStyle {
        color: Some(Brush::Solid(color)),
        ..Default::default()
    }
}
#[test]
fn owner_and_ancestor_scopes_follow_one_live_color_without_observing_unused_metrics() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(style(Color::rgb(20, 30, 40)));
        ctx.provide_text_style(root.id(), &parent).unwrap();
        ctx.provide_text_style(owner.id(), style(Color::rgb(90, 80, 70)))
            .unwrap();
        let ancestors = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        let own = ctx
            .text_color_reader(owner.id(), TextColorScope::SelfAndAncestors)
            .unwrap();
        assert_eq!(
            *ancestors.source().get_ref(),
            Some(Brush::Solid(Color::rgb(20, 30, 40)))
        );
        assert_eq!(
            *own.source().get_ref(),
            Some(Brush::Solid(Color::rgb(90, 80, 70)))
        );
        let mut next = style(Color::rgb(10, 60, 90));
        next.font_size = Some(f32::NAN);
        parent.set(next);
        assert!(ancestors.is_pending());
        ancestors.prepare(ctx).unwrap();
        own.prepare(ctx).unwrap();
        assert_eq!(
            *ancestors.source().get_ref(),
            Some(Brush::Solid(Color::rgb(10, 60, 90)))
        );
        assert_eq!(
            *own.source().get_ref(),
            Some(Brush::Solid(Color::rgb(90, 80, 70)))
        );
    });
}
#[test]
fn reparenting_and_declaration_replacement_retire_old_sources_without_retaining_producers() {
    with_build_context(|ctx| {
        let a = Rect::build(ctx).unwrap();
        let b = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(a.id(), owner.id()).unwrap();
        let old = State::new(style(Color::BLACK));
        let token = Rc::new(());
        let weak = Rc::downgrade(&token);
        let captured = token.clone();
        let producer = Derived::computed_eq([old.dependency()], {
            let old = old.clone();
            move || {
                let _ = &captured;
                old.get_ref().clone()
            }
        });
        ctx.provide_text_style(a.id(), producer).unwrap();
        drop(token);
        let next = State::new(style(Color::WHITE));
        ctx.provide_text_style(b.id(), &next).unwrap();
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::SelfAndAncestors)
            .unwrap();
        ctx.provide_text_style(a.id(), TextStyle::default())
            .unwrap();
        assert!(weak.upgrade().is_none());
        reading.prepare(ctx).unwrap();
        assert_eq!(*reading.source().get_ref(), None);
        ctx.tree.set_children(a.id(), &[]).unwrap();
        ctx.tree.add_child(b.id(), owner.id()).unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(
            *reading.source().get_ref(),
            Some(Brush::Solid(Color::WHITE))
        );
        ctx.redraw_signal.set(false);
        old.set(style(Color::rgb(1, 2, 3)));
        assert!(!ctx.redraw_signal.get());
        next.set(style(Color::BLACK));
        reading.prepare(ctx).unwrap();
        assert_eq!(
            *reading.source().get_ref(),
            Some(Brush::Solid(Color::BLACK))
        );
    });
}
#[test]
fn unchanged_frames_and_unrelated_structure_keep_subscriptions_and_output_revision() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let source = State::new(style(Color::BLACK));
        ctx.provide_text_style(root.id(), &source).unwrap();
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        let epoch = reading.0.epoch();
        let revision = reading.source().revision();
        for _ in 0..64 {
            reading.prepare(ctx).unwrap();
        }
        let sibling = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), sibling.id()).unwrap();
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.0.epoch(), epoch);
        assert_eq!(reading.source().revision(), revision);
        ctx.redraw_signal.set(false);
        source.update(|value| value.font_size = Some(18.0));
        assert!(!ctx.redraw_signal.get());
        assert!(!reading.is_pending());
    });
}
#[test]
fn both_handle_drop_and_native_owner_removal_cancel_observation() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let source = State::new(style(Color::WHITE));
        ctx.provide_text_style(root.id(), &source).unwrap();
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        let output = reading.source();
        drop(reading);
        ctx.redraw_signal.set(false);
        source.set(style(Color::BLACK));
        assert!(!ctx.redraw_signal.get());
        assert_eq!(*output.get_ref(), Some(Brush::Solid(Color::WHITE)));
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        ctx.remove(owner.id()).unwrap();
        assert!(!reading.is_alive());
        assert!(reading.prepare(ctx).is_err());
        ctx.redraw_signal.set(false);
        source.set(style(Color::WHITE));
        assert!(!ctx.redraw_signal.get());
    });
}
#[test]
fn whole_window_teardown_retires_a_retained_reading() {
    let mut retained = None;
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        retained = Some(
            ctx.text_color_reader(owner.id(), TextColorScope::Ancestors)
                .unwrap(),
        );
        assert!(retained.as_ref().unwrap().is_alive());
    });
    let reading = retained.unwrap();
    assert!(!reading.is_alive());
    with_build_context(|other| assert!(reading.prepare(other).is_err()));
}
#[test]
fn a_callback_copied_before_reading_drop_cannot_resurrect_a_redraw() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let source = State::new(style(Color::BLACK));
        ctx.provide_text_style(root.id(), &source).unwrap();
        let current = Rc::new(RefCell::new(None));
        let retire = current.clone();
        let _first = source.watch(move || {
            retire.borrow_mut().take();
        });
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        *current.borrow_mut() = Some(reading);
        ctx.redraw_signal.set(false);
        source.set(style(Color::WHITE));
        assert!(!ctx.redraw_signal.get());
        assert!(current.borrow().is_none());
    });
}

#[test]
fn a_color_publication_settles_a_dependant_source_change_before_preparation_returns() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(style(Color::BLACK));
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        let output = reading.source();
        let current = output.clone();
        let next = parent.clone();
        let _update = output.watch(move || {
            if *current.get_ref() == Some(Brush::Solid(Color::WHITE)) {
                next.set(style(Color::rgb(20, 60, 100)));
            }
        });
        parent.set(style(Color::WHITE));
        reading.prepare(ctx).unwrap();
        assert_eq!(
            *output.get_ref(),
            Some(Brush::Solid(Color::rgb(20, 60, 100))),
            "preparation exposed an intermediate inherited color"
        );
        assert!(!reading.is_pending());
    });
}

#[test]
fn unbounded_color_feedback_reports_a_bounded_error_and_can_recover() {
    with_build_context(|ctx| {
        let root = Rect::build(ctx).unwrap();
        let owner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(root.id(), owner.id()).unwrap();
        let parent = State::new(style(Color::BLACK));
        ctx.provide_text_style(root.id(), &parent).unwrap();
        let reading = ctx
            .text_color_reader(owner.id(), TextColorScope::Ancestors)
            .unwrap();
        let output = reading.source();
        let current = output.clone();
        let next = parent.clone();
        let feedback = output.watch(move || {
            let black = *current.get_ref() == Some(Brush::Solid(Color::BLACK));
            next.set(style(if black { Color::WHITE } else { Color::BLACK }));
        });
        parent.set(style(Color::WHITE));
        assert!(reading.prepare(ctx).is_err());
        assert!(reading.is_pending());
        drop(feedback);
        reading.prepare(ctx).unwrap();
        assert!(!reading.is_pending());
        assert_eq!(*output.get_ref(), parent.get_ref().color);
    });
}
