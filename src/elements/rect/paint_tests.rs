use super::*;
use crate::utils::gradient::GradientStops;

#[test]
fn invalid_background_reports_an_error_without_consuming_size_dirtiness() {
    let mut props = RectProps::default();
    props.base.width = 20.0;
    props.base.height = 10.0;
    props.base.add_common_dirty(Rect::SIZE_DIRTY);
    props.color.set_value(Brush::Linear {
        stops: GradientStops { stops: vec![] },
        p0: [0.0, 0.0],
        p1: [1.0, 0.0],
    });
    let mut scene = Canvas::new(20, 10, 1.0);
    assert!(render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).is_err());
    assert_eq!(scene.draw_count(), 0);
    assert!(props.base.is_common_dirty(Rect::SIZE_DIRTY));
    props.color.set_value(Brush::Solid(crate::Color::BLACK));
    render_rect_at(&mut props, true, &mut scene, 0.0, 0.0, false).unwrap();
    assert_eq!(scene.draw_count(), 1);
}
