use gfx_ui::{
    Color,
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::px,
    props::RectShadow,
    semantics::SemanticRole,
    testing::{semantic_snapshot, with_build_context},
    var::{DerivedCell, StateCell},
};
#[test]
fn reactive_shadow_geometry_preserves_layout_and_semantic_identity() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(80.0))
            .height(px(32.0))
            .semantic_role(SemanticRole::Group)
            .accessible_name("Shadow");
        let shadow = StateCell::new(RectShadow::new(0.0, 1.0, 1.0).strength(0.05));
        rect.shadow(&shadow, Color::BLACK);
        let before = semantic_snapshot(&mut *rect, ctx, (200.0, 100.0)).unwrap();
        for value in [
            RectShadow::new(-3.0, 4.0, 2.0),
            RectShadow::new(0.0, 0.0, 0.0).strength(0.0),
        ] {
            shadow.set(value);
            let after = semantic_snapshot(&mut *rect, ctx, (200.0, 100.0)).unwrap();
            assert_eq!(rect.get_shadow(), Some(value));
            assert_eq!(after.nodes[0].id, before.nodes[0].id);
            assert_eq!(after.nodes[0].bounds, before.nodes[0].bounds);
        }
    });
}
#[test]
fn shadow_replacements_clear_and_unmount_retire_previous_sources() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        let old = StateCell::new(RectShadow::new(0.0, 1.0, 1.0));
        let next = StateCell::new(RectShadow::new(2.0, 2.0, 2.0));
        rect.shadow(&old, Color::BLACK);
        rect.shadow(&next, Color::BLACK);
        old.set(RectShadow::new(9.0, 9.0, 9.0));
        assert_eq!(rect.get_shadow(), Some(next.get_val()));
        let fixed = RectShadow::new(1.0, 1.0, 1.0);
        rect.shadow(fixed, Color::BLACK);
        next.set(RectShadow::new(8.0, 8.0, 8.0));
        assert_eq!(rect.get_shadow(), Some(fixed));
        rect.shadow(&old, Color::BLACK);
        rect.clear_shadow();
        old.set(fixed);
        assert_eq!(rect.get_shadow(), None);
        let source = old.clone();
        let derived = DerivedCell::computed_eq([old.dependency()], move || source.get_val());
        rect.shadow(&derived, Color::BLACK);
        rect.drop_widget(ctx).unwrap();
        old.set(RectShadow::new(7.0, 7.0, 7.0));
        assert_eq!(rect.get_shadow(), None);
    });
}
#[test]
fn invalid_shadow_publications_fail_before_rendering_and_valid_values_recover() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.0)).height(px(30.0));
        let good = RectShadow::new(0.0, 1.0, 1.0);
        let shadow = StateCell::new(good);
        rect.shadow(&shadow, Color::BLACK);
        semantic_snapshot(&mut *rect, ctx, (100.0, 100.0)).unwrap();
        for invalid in [
            RectShadow::new(0.0, 0.0, -1.0),
            RectShadow::new(f32::NAN, 0.0, 1.0),
            RectShadow::new(0.0, 0.0, 1.0).strength(f32::INFINITY),
        ] {
            shadow.set(invalid);
            assert!(semantic_snapshot(&mut *rect, ctx, (100.0, 100.0)).is_err());
            shadow.set(good);
            semantic_snapshot(&mut *rect, ctx, (100.0, 100.0)).unwrap();
            assert_eq!(rect.get_shadow(), Some(good));
        }
    });
}
