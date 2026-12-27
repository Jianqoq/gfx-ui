use super::*;

#[test]
fn finite_circle_hit_geometry_preserves_small_and_large_squared_distances() {
    crate::testing::with_build_context(|ctx| {
        let mut circle = Circle::build(ctx).unwrap();
        for extent in [1e-30, 10.0, 1e20] {
            circle.props.base.set_size(extent, extent);
            assert!(circle.contains_point((extent * 0.5, extent * 0.5)).unwrap());
            assert!(
                !circle.contains_point((0.0, 0.0)).unwrap(),
                "extent={extent}"
            );
            assert!(
                !circle.contains_point((extent * 1.1, extent * 0.5)).unwrap(),
                "extent={extent}"
            );
        }
    });
}
