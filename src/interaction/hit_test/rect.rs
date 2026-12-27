use crate::{
    elements::rect::{BorderRadiusMode, resolved_border_radius},
    interaction::hit_test::shape::Shape,
    props::BorderRadius,
};

#[derive(Clone, Debug)]
pub struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    border_radius: BorderRadius,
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
            x,
            y,
            width,
            height,
            border_radius,
        })
    }
}

impl Shape for Rect {
    fn contains_point(&self, x: f32, y: f32) -> bool {
        if self.width == 0.0 || self.height == 0.0 {
            return false;
        }
        if !(f64::from(self.x)..=f64::from(self.x) + f64::from(self.width)).contains(&f64::from(x))
            || !(f64::from(self.y)..=f64::from(self.y) + f64::from(self.height))
                .contains(&f64::from(y))
        {
            return false;
        }
        // Authored f32 geometry can overflow/underflow intermediate f32 distances. Project and
        // evaluate the SDF in f64, as the circle and spatial-region predicates already do.
        let cx = f64::from(self.x) + f64::from(self.width) * 0.5;
        let cy = f64::from(self.y) + f64::from(self.height) * 0.5;
        let lx = f64::from(x) - cx;
        let ly = f64::from(y) - cy;
        let hx = f64::from(self.width) * 0.5;
        let hy = f64::from(self.height) * 0.5;
        let border_radius = self.border_radius;

        let r = if lx >= 0.0 && ly <= 0.0 {
            border_radius.top_right
        } else if lx < 0.0 && ly <= 0.0 {
            border_radius.top_left
        } else if lx < 0.0 && ly > 0.0 {
            border_radius.bottom_left
        } else {
            border_radius.bottom_right
        };

        let r = f64::from(r);
        let qx = lx.abs() - hx + r;
        let qy = ly.abs() - hy + r;
        let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.min(0.0).max(qy.min(0.0)) - r;

        dist <= 0.0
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
