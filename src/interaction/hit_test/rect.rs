use crate::{
    elements::rect::{BorderRadiusMode, Corners, resolved_border_radius},
    interaction::hit_test::shape::Shape,
    props::BorderRadius,
};

#[derive(Clone, Debug)]
pub struct Rect {
    bounds: crate::rendering::backend::kurbo::Rect,
    corners: Corners,
}

impl Rect {
    /// Construct immutable, validated hit geometry. Shape predicates never repair authored data.
    pub fn try_new(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: BorderRadius,
    ) -> anyhow::Result<Self> {
        crate::elements::geometry::finite(x, "hit rectangle.x")?;
        crate::elements::geometry::finite(y, "hit rectangle.y")?;
        let border_radius = resolved_border_radius(radius, BorderRadiusMode::Fixed, width, height)?;
        Ok(Self {
            bounds: crate::rendering::backend::kurbo::Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x) + f64::from(width),
                f64::from(y) + f64::from(height),
            ),
            corners: Corners::new(border_radius, [1., 1.], f64::from(width), f64::from(height))?,
        })
    }
}

impl Shape for Rect {
    fn contains_point(&self, x: f32, y: f32) -> bool {
        // Reuse the same per-corner silhouette as native Rect clips and projected hit shapes.
        // Midpoint-quadrant SDF selection misses arcs that legitimately cross the midpoint.
        self.corners.contains(
            self.bounds,
            crate::rendering::backend::kurbo::Point::new(f64::from(x), f64::from(y)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immutable_hit_shapes_reject_invalid_geometry_at_construction() {
        assert!(Rect::try_new(0.0, 0.0, 10.0, 10.0, BorderRadius::all(f32::NAN)).is_err());
        assert!(Rect::try_new(0.0, 0.0, -1.0, 10.0, BorderRadius::default()).is_err());
        assert!(Rect::try_new(f32::INFINITY, 0.0, 10.0, 10.0, BorderRadius::default()).is_err());
        let empty = Rect::try_new(0.0, 0.0, 0.0, 10.0, BorderRadius::all(4.0)).unwrap();
        assert!(!empty.contains_point(0.0, 0.0));
        let visible = Rect::try_new(0.0, 0.0, 10.0, 10.0, BorderRadius::all(2.0)).unwrap();
        assert!(!visible.contains_point(f32::NAN, 5.0));
        assert!(!visible.contains_point(5.0, f32::INFINITY));
    }

    #[test]
    fn finite_rounded_rect_distances_do_not_overflow_or_underflow() {
        for extent in [1e-30, 10.0, 1e20, f32::MAX] {
            let rect =
                Rect::try_new(0.0, 0.0, extent, extent, BorderRadius::all(extent * 0.5)).unwrap();
            assert!(rect.contains_point(extent * 0.5, extent * 0.5));
            assert!(!rect.contains_point(0.0, 0.0), "extent={extent}");
        }
    }
}
