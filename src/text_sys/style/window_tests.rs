//! Physical text roots must inherit window declarations without changing widget ownership.
use super::*;
use crate::{
    Color,
    build::Widget,
    elements::{Rect, Text},
    testing::with_build_context,
    text::{Family, TextAlign, TextWeight},
    var::{Derived, State},
};
use std::rc::Rc;

fn size(value: f32) -> TextStyle {
    TextStyle {
        font_size: Some(value),
        ..Default::default()
    }
}

#[test]
fn window_root_excludes_logical_ancestors_but_retains_local_declarations_and_readers() {
    with_build_context(|ctx| {
        let parent = Rect::build(ctx).unwrap();
        let popup = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(parent.id(), popup.id()).unwrap();
        ctx.tree.add_child(popup.id(), text.id()).unwrap();
        ctx.provide_window_base_text_style(TextStyle {
            family: Some(Family::Serif),
            color: Some(Brush::Solid(Color::BLACK)),
            ..size(14.)
        })
        .unwrap();
        ctx.provide_text_style(
            parent.id(),
            TextStyle {
                weight: Some(TextWeight::BOLD),
                align: Some(TextAlign::Right),
                ..size(24.)
            },
        )
        .unwrap();
        ctx.provide_default_text_style(
            popup.id(),
            TextStyle {
                weight: Some(TextWeight::MEDIUM),
                ..Default::default()
            },
        )
        .unwrap();
        let own = ctx
            .text_style_reader(popup.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        let inherited = ctx
            .text_style_reader(popup.id(), TextStyleScope::Ancestors)
            .unwrap();
        assert_eq!(own.source().get_ref().font_size, Some(24.));
        ctx.set_text_style_inheritance(popup.as_ref(), TextStyleInheritance::Window)
            .unwrap();
        own.prepare(ctx).unwrap();
        inherited.prepare(ctx).unwrap();
        assert_eq!(
            *inherited.source().get_ref(),
            TextStyle {
                family: Some(Family::Serif),
                color: Some(Brush::Solid(Color::BLACK)),
                ..size(14.)
            }
        );
        assert_eq!(own.source().get_ref().weight, Some(TextWeight::MEDIUM));
        assert_eq!(own.source().get_ref().align, None);
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 14.);
        ctx.provide_text_style(popup.id(), size(22.)).unwrap();
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 22.);
        text.font_size(19.);
        text.before_compute_layout(ctx, true).unwrap();
        assert_eq!(text.get_font_size(), 19.);
        ctx.set_text_style_inheritance(popup.as_ref(), TextStyleInheritance::NativeAncestors)
            .unwrap();
        inherited.prepare(ctx).unwrap();
        assert_eq!(inherited.source().get_ref().font_size, Some(24.));
        assert_eq!(ctx.tree.parent(popup.id()).unwrap(), Some(parent.id()));
    });
}

#[test]
fn window_authored_fields_overlay_theme_and_nested_roots_use_one_live_cascade() {
    with_build_context(|ctx| {
        let parent = Rect::build(ctx).unwrap();
        let popup = Rect::build(ctx).unwrap();
        let inner = Rect::build(ctx).unwrap();
        ctx.tree.add_child(parent.id(), popup.id()).unwrap();
        ctx.tree.add_child(popup.id(), inner.id()).unwrap();
        let base = State::new(TextStyle {
            family: Some(Family::Serif),
            ..size(14.)
        });
        let body = State::new(TextStyle {
            color: Some(Brush::Solid(Color::BLACK)),
            ..size(18.)
        });
        ctx.provide_window_text_style(&body).unwrap();
        ctx.provide_window_base_text_style(&base).unwrap();
        ctx.provide_text_style(parent.id(), size(28.)).unwrap();
        ctx.set_text_style_inheritance(popup.as_ref(), TextStyleInheritance::Window)
            .unwrap();
        ctx.provide_text_style(popup.id(), size(20.)).unwrap();
        ctx.set_text_style_inheritance(inner.as_ref(), TextStyleInheritance::Window)
            .unwrap();
        let reading = ctx
            .text_style_reader(inner.id(), TextStyleScope::Ancestors)
            .unwrap();
        let color = ctx
            .text_color_reader(inner.id(), TextColorScope::SelfAndAncestors)
            .unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(18.));
        assert_eq!(*color.source().get_ref(), Some(Brush::Solid(Color::BLACK)));
        body.update(|s| {
            s.font_size = None;
            s.color = Some(Brush::Solid(Color::WHITE));
        });
        base.update(|s| s.font_size = Some(16.));
        reading.prepare(ctx).unwrap();
        color.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(16.));
        assert_eq!(*color.source().get_ref(), Some(Brush::Solid(Color::WHITE)));
        let version = reading.source().revision();
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().revision(), version);
    });
}

#[test]
fn invalid_window_replacement_preserves_the_old_source_and_runtime_errors_recover() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let body = State::new(size(14.));
        ctx.provide_window_text_style(&body).unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        assert!(ctx.provide_window_text_style(size(f32::NAN)).is_err());
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(14.));
        body.set(size(-1.));
        assert!(reading.prepare(ctx).is_err());
        body.set(size(18.));
        reading.prepare(ctx).unwrap();
        assert_eq!(reading.source().get_ref().font_size, Some(18.));
    });
}

#[test]
fn boundaries_validate_actual_widget_window_and_liveness_before_mutation() {
    with_build_context(|ctx| {
        let local = Rect::build(ctx).unwrap();
        with_build_context(|other| {
            let foreign = Rect::build(other).unwrap();
            assert!(
                ctx.set_text_style_inheritance(foreign.as_ref(), TextStyleInheritance::Window)
                    .is_err()
            );
        });
        assert!(!ctx.scene.text_styles.contains(local.id()));
        ctx.set_text_style_inheritance(local.as_ref(), TextStyleInheritance::Window)
            .unwrap();
        ctx.remove(local.id()).unwrap();
        assert!(!ctx.scene.text_styles.contains(local.id()));
        assert!(
            ctx.set_text_style_inheritance(local.as_ref(), TextStyleInheritance::Window)
                .is_err()
        );
    });
}

#[test]
fn candidate_cannot_publish_window_styles_and_rollback_retires_its_local_root() {
    with_build_context(|ctx| {
        let committed = Rect::build(ctx).unwrap();
        ctx.provide_window_text_style(size(14.)).unwrap();
        let transaction = ctx.begin_candidate_transaction().unwrap();
        let candidate = Rect::build(ctx).unwrap();
        assert!(ctx.provide_window_text_style(size(32.)).is_err());
        assert!(ctx.provide_window_base_text_style(size(32.)).is_err());
        assert!(
            ctx.set_text_style_inheritance(committed.as_ref(), TextStyleInheritance::Window)
                .is_err()
        );
        ctx.set_text_style_inheritance(candidate.as_ref(), TextStyleInheritance::Window)
            .unwrap();
        ctx.provide_text_style(candidate.id(), size(18.)).unwrap();
        let reading = ctx
            .text_style_reader(candidate.id(), TextStyleScope::SelfAndAncestors)
            .unwrap();
        ctx.rollback_candidate_transaction(transaction).unwrap();
        assert!(!reading.is_alive());
        assert!(!ctx.scene.text_styles.contains(candidate.id()));
        let body = ctx
            .text_style_reader(committed.id(), TextStyleScope::Ancestors)
            .unwrap();
        assert_eq!(body.source().get_ref().font_size, Some(14.));
    });
}

#[test]
fn replacing_window_producers_and_window_teardown_release_resources_with_readers_retained() {
    let token = Rc::new(());
    let weak = Rc::downgrade(&token);
    let reading = with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        ctx.provide_window_text_style(Derived::computed_eq([], move || {
            let _ = &token;
            size(14.)
        }))
        .unwrap();
        let reading = ctx
            .text_style_reader(owner.id(), TextStyleScope::Ancestors)
            .unwrap();
        ctx.provide_window_text_style(size(18.)).unwrap();
        assert!(weak.upgrade().is_none());
        let token = Rc::new(());
        let weak = Rc::downgrade(&token);
        ctx.provide_window_base_text_style(Derived::computed_eq([], move || {
            let _ = &token;
            TextStyle {
                family: Some(Family::Serif),
                ..Default::default()
            }
        }))
        .unwrap();
        reading.prepare(ctx).unwrap();
        (reading, weak)
    });
    assert!(reading.1.upgrade().is_none());
}
