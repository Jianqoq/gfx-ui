use gfx_ui::{
    Color,
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    props::{BorderRadius, RectOutlineLayer, RectShadow},
    testing::{settled_semantic_snapshot, with_build_context},
    var::State,
};
#[test]
fn live_outlines_preserve_layout_shadow_and_ring_and_retire_replaced_sources() {
    with_build_context(|ctx| {
        let source = State::new(vec![
            RectOutlineLayer::new(2., Color::BLACK).radius(BorderRadius::all(3.)),
            RectOutlineLayer::new(2., Color::WHITE).offset(1.),
        ]);
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(100.))
            .height(px(40.))
            .outlines(&source)
            .ring(4., Color::BLACK)
            .shadow(RectShadow::new(0., 2., 3.).outer(), Color::BLACK);
        settled_semantic_snapshot(rect.as_mut(), ctx, (200., 100.)).unwrap();
        assert_eq!(rect.get_size(), (100., 40.));
        assert_eq!(ctx.tree.node(rect.id()).unwrap().layout().border.top, 0.);
        assert_eq!(rect.get_outlines(), *source.get_ref());
        assert_eq!(rect.get_ring_width(), Some(4.));
        assert!(rect.get_shadow().is_some());
        let next = vec![RectOutlineLayer::new(3., Color::BLACK).offset(-2.)];
        source.set(next.clone());
        assert_eq!(rect.get_outlines(), next);
        rect.outlines(Vec::new());
        source.set(vec![RectOutlineLayer::new(9., Color::WHITE)]);
        assert!(rect.get_outlines().is_empty());
        rect.outlines(&source);
        rect.clear_outlines();
        source.set(Vec::new());
        assert!(rect.get_outlines().is_empty());
        assert_eq!(rect.get_ring_width(), Some(4.));
        assert!(rect.get_shadow().is_some());
    });
}
#[test]
fn every_outline_geometry_is_validated_including_hidden_layers_and_can_recover() {
    for invalid in [-1., f32::NAN, f32::INFINITY] {
        with_build_context(|ctx| {
            let source = State::new(vec![
                RectOutlineLayer::new(2., Color::BLACK),
                RectOutlineLayer::new(invalid, Color::TRANSPARENT),
            ]);
            let mut rect = Rect::build(ctx).unwrap();
            rect.width(px(100.)).height(px(40.)).outlines(&source);
            assert!(settled_semantic_snapshot(rect.as_mut(), ctx, (200., 100.)).is_err());
            source.set(vec![RectOutlineLayer::new(2., Color::BLACK)]);
            settled_semantic_snapshot(rect.as_mut(), ctx, (200., 100.)).unwrap();
        });
    }
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            rect.outlines(vec![
                RectOutlineLayer::new(0., Color::TRANSPARENT).offset(invalid),
            ]);
            assert!(settled_semantic_snapshot(rect.as_mut(), ctx, (200., 100.)).is_err());
        });
    }
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.outlines(vec![
            RectOutlineLayer::new(0., Color::TRANSPARENT).radius(BorderRadius::all(-1.)),
        ]);
        assert!(settled_semantic_snapshot(rect.as_mut(), ctx, (200., 100.)).is_err());
    });
}

#[test]
fn invalid_minimum_radius_is_rejected_even_for_a_zero_width_transparent_outline() {
    for value in [-1., f32::NAN, f32::INFINITY] {
        with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            rect.visible(false).outlines(vec![
                RectOutlineLayer::new(0., Color::TRANSPARENT).minimum_radius(value),
            ]);
            assert!(settled_semantic_snapshot(rect.as_mut(), ctx, (200., 100.)).is_err());
        });
    }
}
