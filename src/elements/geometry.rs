//! Shared authored-value boundaries and common primitive predicates.
use crate::{
    hit_test::result::{BoxHitTestResult, HitTestEntry},
    interaction::spatial_index::ClipRegion,
    layout::StyleExt,
    rendering::backend::{SdfTriangle, kurbo::Point},
};

/// Shared pointer routing for leaves. Positioned overflow clips depend on the point,
/// even when the primitive's own shape and the incoming clip both contain it.
pub(super) fn hit_test_leaf(
    widget: &impl StyleExt,
    result: &mut BoxHitTestResult,
    pos: (f32, f32),
    clip_region: Option<&ClipRegion>,
) -> crate::errors::Result<bool> {
    if !widget.can_target_pointer_at(result, pos)
        || !widget.contains_point(pos)?
        || clip_region.is_some_and(|clip| !clip.region.contains_point(pos.0, pos.1))
    {
        return Ok(false);
    }
    let base = widget.get_base();
    result.add_for_input(
        HitTestEntry {
            target: widget.id(),
            position: pos,
            cursor: base.get_cursor(),
        },
        base.is_enabled(),
    );
    Ok(true)
}

#[derive(Debug, thiserror::Error)]
#[error("{property} must be {requirement}, got {value}")]
pub(crate) struct InvalidGeometry {
    property: &'static str,
    requirement: &'static str,
    value: f32,
}

pub(crate) fn finite(value: f32, property: &'static str) -> anyhow::Result<f32> {
    if !value.is_finite() {
        return Err(InvalidGeometry {
            property,
            requirement: "finite",
            value,
        }
        .into());
    }
    Ok(value)
}

pub(crate) fn non_negative(value: f32, property: &'static str) -> anyhow::Result<f32> {
    if !value.is_finite() || value < 0.0 {
        return Err(InvalidGeometry {
            property,
            requirement: "finite and nonnegative",
            value,
        }
        .into());
    }
    Ok(value)
}

pub(crate) fn validate_size((width, height): (f32, f32)) -> anyhow::Result<()> {
    non_negative(width, "layout.width")?;
    non_negative(height, "layout.height")?;
    Ok(())
}

pub(super) enum BoxEdges {
    Closed,
    HalfOpen,
}

/// Project through the full world transform before applying the primitive's edge convention.
pub(super) fn contains_box(
    widget: &impl StyleExt,
    pos: (f32, f32),
    edges: BoxEdges,
) -> crate::errors::Result<bool> {
    let base = widget.get_base();
    let (width, height) = base.get_size();
    validate_size((width, height))?;
    let Some(inverse) = base.hit_inverse(widget.id())? else {
        return Ok(false);
    };
    let local = inverse * Point::new(pos.0.into(), pos.1.into());
    let inside = |value, extent: f32| match edges {
        BoxEdges::Closed => (0.0..=f64::from(extent)).contains(&value),
        BoxEdges::HalfOpen => (0.0..f64::from(extent)).contains(&value),
    };
    Ok(width > 0.0 && height > 0.0 && inside(local.x, width) && inside(local.y, height))
}

/// Triangle surfaces and Callout tails share the same rounded-boundary predicate.
pub(crate) fn rounded_triangle_contains(triangle: SdfTriangle, point: Point) -> bool {
    let [a, b, c] = [triangle.a, triangle.b, triangle.c];
    let cross =
        |p0: Point, p1: Point| (p1.x - p0.x) * (point.y - p0.y) - (p1.y - p0.y) * (point.x - p0.x);
    let signs = [cross(a, b), cross(b, c), cross(c, a)];
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area != 0.0
        && (signs.iter().all(|value| *value >= 0.0) || signs.iter().all(|value| *value <= 0.0))
    {
        return true;
    }
    let radius_squared = f64::from(triangle.corner_radius).powi(2);
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .any(|(start, end)| point_segment_distance_squared(point, start, end) <= radius_squared)
}

fn point_segment_distance_squared(point: Point, start: Point, end: Point) -> f64 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    // Only an actual point has no projection. An absolute epsilon erased valid short edges
    // and made rounded Triangle/Callout hit regions depend on the element's scale.
    if length_squared == 0.0 {
        return (point.x - start.x).powi(2) + (point.y - start.y).powi(2);
    }
    let t =
        (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared).clamp(0.0, 1.0);
    let nearest_x = start.x + t * dx;
    let nearest_y = start.y + t * dy;
    (point.x - nearest_x).powi(2) + (point.y - nearest_y).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_triangle_edges_preserve_fractional_radii_at_every_scale() {
        for size in [1.0e-20, 1.0e-10, 1.0e-6, 1.0, 1.0e20] {
            let triangle = SdfTriangle {
                a: Point::new(0.0, 0.0),
                b: Point::new(size, 0.0),
                c: Point::new(0.0, size),
                corner_radius: (size * 0.1) as f32,
            };
            assert!(rounded_triangle_contains(
                triangle,
                Point::new(size * 0.5, -size * 0.05)
            ));
            assert!(!rounded_triangle_contains(
                triangle,
                Point::new(size * 0.5, -size * 0.2)
            ));
            assert_eq!(
                point_segment_distance_squared(Point::new(size * 0.5, 0.0), triangle.a, triangle.b),
                0.0
            );
        }
    }
}
