use super::*;
use crate::{
    build::Widget, elements::Rect, layout::StyleExt, prelude::px,
    rendering::backend::kurbo::Shape as _, semantics::SemanticRole, var::StateCell,
};
fn geometry(w: f32, h: f32, r: f32, bw: super::super::BorderWidths) -> RectGeometry {
    let border_radius = BorderRadius::all(r);
    RectGeometry {
        rect: KurboRect::new(0.0, 0.0, w as f64, h as f64),
        corners: super::super::corners::Corners::new(
            border_radius,
            [1.0, 1.0],
            f64::from(w),
            f64::from(h),
        )
        .unwrap(),
        border_widths: bw,
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
    }
}
fn contains(shape: &BackgroundShape, p: impl Into<Point>) -> bool {
    let p = p.into();
    match shape {
        BackgroundShape::Rect { rect, radius } => rect
            .to_rounded_rect(crate::rendering::backend::kurbo::RoundedRectRadii::new(
                radius.top_left as f64,
                radius.top_right as f64,
                radius.bottom_right as f64,
                radius.bottom_left as f64,
            ))
            .contains(p),
        BackgroundShape::Path { path, clip } => clip.contains(p) && path.contains(p),
    }
}
#[test]
fn transparent_border_background_uses_the_measured_inner_box_and_keeps_the_default_outer_box() {
    let g = geometry(128.0, 32.0, 10.0, super::super::BorderWidths::all(1.0));
    let outer = shape(&g, BackgroundClip::BorderBox).unwrap();
    let inner = shape(&g, BackgroundClip::PaddingBox).unwrap();
    let BackgroundShape::Rect { rect, radius } = inner else {
        panic!("uniform borders must use the SDF fast path")
    };
    assert_eq!(rect, KurboRect::new(1.0, 1.0, 127.0, 31.0));
    assert_eq!(radius, BorderRadius::all(9.0));
    assert!(contains(&outer, (64.0, 0.5)));
    assert!(!contains(&inner, (64.0, 0.5)));
    assert!(contains(&inner, (64.0, 1.5)));
}
#[test]
fn unequal_borders_keep_elliptical_inner_corners_instead_of_a_max_border_circle() {
    let g = geometry(
        40.0,
        30.0,
        10.0,
        super::super::BorderWidths {
            left: 2.0,
            top: 6.0,
            right: 4.0,
            bottom: 0.0,
        },
    );
    let inner = shape(&g, BackgroundClip::PaddingBox).unwrap();
    assert!(matches!(inner, BackgroundShape::Path { .. }));
    assert!(!contains(&inner, (5.0, 6.5)));
    assert!(contains(&inner, (8.0, 7.0)));
    assert!(!contains(&inner, (10.0, 5.9)));
}
#[test]
fn opposite_thick_borders_truncate_the_original_ellipse_without_rescaling_it() {
    let g = geometry(100.0, 100.0, 50.0, super::super::BorderWidths::left(60.0));
    let inner = shape(&g, BackgroundClip::PaddingBox).unwrap();
    assert!(!contains(&inner, (61.0, 0.5)));
    assert!(contains(&inner, (61.0, 2.0)));
    assert!(!contains(&inner, (55.0, 2.0)));
    for (w, h) in [(0.0, 10.0), (10.0, 0.0), (10.0, 10.0)] {
        let g = geometry(w, h, 0.0, super::super::BorderWidths::all(5.0));
        assert!(shape(&g, BackgroundClip::PaddingBox).is_none());
    }
}
#[test]
fn huge_finite_ellipses_do_not_subdivide_beyond_renderer_coordinate_precision() {
    let g = geometry(
        3e38,
        3e38,
        1e38,
        super::super::BorderWidths {
            left: 4e37,
            top: 2e37,
            right: 0.0,
            bottom: 0.0,
        },
    );
    let BackgroundShape::Path { path, .. } = shape(&g, BackgroundClip::PaddingBox).unwrap() else {
        panic!("ellipse fallback")
    };
    assert!(path.elements().len() < 128);
    assert!(path.bounding_box().is_finite());
}
#[test]
fn reactive_clip_replacement_changes_paint_without_changing_layout_hit_target_or_identity() {
    crate::testing::with_build_context(|ctx| {
        let old = StateCell::new(BackgroundClip::BorderBox);
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(128.0))
            .height(px(32.0))
            .border_widths(super::super::BorderWidths::all(1.0))
            .border_radius(BorderRadius::all(10.0))
            .semantic_role(SemanticRole::Button)
            .background_clip(&old);
        let before = crate::testing::semantic_snapshot(rect.as_mut(), ctx, (180.0, 60.0))
            .unwrap()
            .nodes[0]
            .clone();
        rect.props.base.remove_dirty(Rect::COLOR_DIRTY);
        old.set(BackgroundClip::PaddingBox);
        assert_eq!(rect.props.background_clip.get(), BackgroundClip::PaddingBox);
        let after = crate::testing::semantic_snapshot(rect.as_mut(), ctx, (180.0, 60.0))
            .unwrap()
            .nodes[0]
            .clone();
        assert_eq!(after.id, before.id);
        assert_eq!(after.bounds, before.bounds);
        assert!(rect.props.base.is_dirty(Rect::COLOR_DIRTY));
        assert!(rect.contains_point((0.5, 16.0)).unwrap());
        rect.background_clip(BackgroundClip::BorderBox);
        old.set(BackgroundClip::PaddingBox);
        assert_eq!(rect.props.background_clip.get(), BackgroundClip::BorderBox);
    });
}
#[test]
fn equal_background_and_border_brushes_cannot_skip_border_paint_with_padding_clip() {
    let mut props = RectProps::default();
    props.base.set_size(128.0, 32.0);
    props.border_widths = super::super::BorderWidths::all(1.0);
    props
        .color
        .set_value(crate::Brush::Solid(crate::Color::BLACK));
    props
        .border_color
        .set_value(crate::Brush::Solid(crate::Color::BLACK));
    let mut outer = Canvas::new(128, 32, 1.0);
    super::super::render_rect_at(&mut props, true, &mut outer, 0.0, 0.0, false).unwrap();
    assert_eq!(outer.draw_count(), 1);
    props.background_clip.set_value(BackgroundClip::PaddingBox);
    let mut inner = Canvas::new(128, 32, 1.0);
    super::super::render_rect_at(&mut props, true, &mut inner, 0.0, 0.0, false).unwrap();
    assert_eq!(inner.draw_count(), 2);
}

#[test]
fn transparent_padding_border_does_not_add_an_invisible_draw() {
    let mut props = RectProps::default();
    props.base.set_size(128.0, 32.0);
    props.border_widths = super::super::BorderWidths::all(1.0);
    props.background_clip.set_value(BackgroundClip::PaddingBox);
    props
        .color
        .set_value(crate::Brush::Solid(crate::Color::BLACK));
    let mut scene = Canvas::new(128, 32, 1.0);
    super::super::render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).unwrap();
    assert_eq!(
        scene.draw_count(),
        1,
        "a transparent border must not create an invisible SDF draw"
    );
}
