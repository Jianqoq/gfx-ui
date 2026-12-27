use gfx_ui::{
    Color,
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    props::RectShadow,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
#[test]
fn reactive_rings_reserve_no_border_and_remain_independent_of_shadows() {
    with_build_context(|ctx| {
        let width = StateCell::new(1.0);
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(100.0))
            .height(px(40.0))
            .ring(&width, Color::BLACK)
            .shadow(RectShadow::new(0.0, 1.0, 1.0).outer(), Color::BLACK);
        settled_semantic_snapshot(&mut *rect, ctx, (200.0, 100.0)).unwrap();
        assert_eq!(rect.get_size(), (100.0, 40.0));
        assert_eq!(ctx.tree.node(rect.id()).unwrap().layout().border.top, 0.0);
        width.set(3.0);
        settled_semantic_snapshot(&mut *rect, ctx, (200.0, 100.0)).unwrap();
        assert_eq!(rect.get_ring_width(), Some(3.0));
        assert_eq!(rect.get_size(), (100.0, 40.0));
        assert!(rect.get_shadow().is_some());
        rect.clear_ring();
        width.set(8.0);
        assert_eq!(rect.get_ring_width(), None);
        assert!(rect.get_shadow().is_some());
    });
}
#[test]
fn invalid_ring_width_is_rejected_before_paint() {
    for width in [-1.0, f32::NAN, f32::INFINITY] {
        with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            rect.width(px(10.0))
                .height(px(10.0))
                .ring(width, Color::BLACK);
            assert!(settled_semantic_snapshot(&mut *rect, ctx, (100.0, 100.0)).is_err());
        });
    }
}
