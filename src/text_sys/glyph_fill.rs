//! A single authored gradient projected into each native glyph recording.
use std::rc::Rc;

use peniko::kurbo::{Affine, Point, Vec2};

use crate::{
    Brush,
    rendering::backend,
    utils::{brush::to_tileink_brush, gradient::GradientStops},
};

/// An optional glyph-only brush in the local coordinates of its containing surface.
/// Descendant glyph colors are replaced, while icons and ordinary text color remain independent.
#[derive(Clone, Debug, PartialEq)]
pub struct TextGlyphFill {
    pub start: Point,
    pub end: Point,
    pub stops: Rc<GradientStops>,
}

pub(crate) struct PlacedGlyphFill {
    pub fill: TextGlyphFill,
    pub to_window: Affine,
}

impl PlacedGlyphFill {
    pub(crate) fn project(&self, glyph_to_window: Affine) -> Option<TextGlyphFill> {
        let [start, end] = project_gradient(
            self.fill.start,
            self.fill.end,
            self.to_window.inverse() * glyph_to_window,
        )?;
        Some(TextGlyphFill {
            start,
            end,
            stops: Rc::clone(&self.fill.stops),
        })
    }
}

impl TextGlyphFill {
    pub(crate) fn brush(&self) -> anyhow::Result<backend::Brush> {
        to_tileink_brush(
            &Brush::Linear {
                stops: (*self.stops).clone(),
                p0: [self.start.x as f32, self.start.y as f32],
                p1: [self.end.x as f32, self.end.y as f32],
            },
            0.,
            0.,
            1.,
            1.,
        )
    }
}

fn project_gradient(start: Point, end: Point, glyph_to_owner: Affine) -> Option<[Point; 2]> {
    let axis = end - start;
    let square = axis.hypot2();
    let [a, b, c, d, e, f] = glyph_to_owner.as_coeffs();
    // The gradient is a scalar field. Transform its slope by the transpose of the
    // linear part so nonuniform scales and shears do not alter its progression.
    let slope = Vec2::new(a * axis.x + b * axis.y, c * axis.x + d * axis.y) / square;
    let offset = (Point::new(e, f) - start).dot(axis) / square;
    let unit = slope / slope.hypot2();
    let start = Point::ORIGIN - unit * offset;
    let end = start + unit;
    (start.is_finite() && end.is_finite()).then_some([start, end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_glyph_runs_sample_the_same_owner_space_under_affine_transforms() {
        fn sample(point: Point, [start, end]: [Point; 2]) -> f64 {
            let axis = end - start;
            (point - start).dot(axis) / axis.hypot2()
        }
        let ends = [Point::new(-51.1, -17.5), Point::new(88.7, 27.1)];
        for transform in [
            Affine::translate((-16.3, 10.8)),
            Affine::new([0.8, 0.6, -0.15, 1.7, 110.3, -5.1]),
            Affine::translate((13.4, -7.5))
                * Affine::rotate(0.2)
                * Affine::scale_non_uniform(1.7, 0.5),
        ] {
            let projected = project_gradient(ends[0], ends[1], transform).unwrap();
            for p in [Point::ORIGIN, Point::new(-1.2, 5.3), Point::new(16.8, 11.9)] {
                assert!((sample(p, projected) - sample(transform * p, ends)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn collapsed_or_undefined_gradient_has_no_glyph_paint() {
        let a = Point::ORIGIN;
        let b = Point::new(20., 3.);
        assert!(project_gradient(a, b, Affine::scale(0.)).is_none());
        assert!(project_gradient(a, a, Affine::IDENTITY).is_none());
        assert!(project_gradient(a, b, Affine::translate((f64::NAN, 0.))).is_none());
    }
}
