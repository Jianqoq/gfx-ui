//! Border ring and side ownership share the exact inset elliptical contour.
use super::super::{BorderWidths, corners::Corners};
use crate::rendering::backend::kurbo::{BezPath, Line, ParamCurve, PathSeg, Point, Rect, Shape};

fn inset(rect: Rect, w: BorderWidths) -> Rect {
    Rect::new(
        rect.x0 + f64::from(w.left),
        rect.y0 + f64::from(w.top),
        rect.x1 - f64::from(w.right),
        rect.y1 - f64::from(w.bottom),
    )
}
fn polygon_path(points: Vec<Point>) -> BezPath {
    let mut path = BezPath::new();
    if let Some(first) = points.first() {
        path.move_to(*first);
        for point in points.into_iter().skip(1) {
            path.line_to(point);
        }
        path.close_path();
    }
    path
}
fn clip_polygon(points: Vec<Point>, [a, b, c]: [f64; 3]) -> Vec<Point> {
    let Some(mut previous) = points.last().copied() else {
        return points;
    };
    let distance = |p: Point| a * p.x + b * p.y + c;
    let mut before = distance(previous);
    let mut output = Vec::with_capacity(points.len() + 1);
    for current in points {
        let after = distance(current);
        if (before <= 0.) != (after <= 0.) {
            output.push(previous.lerp(current, before / (before - after)));
        }
        if after <= 0. {
            output.push(current);
        }
        previous = current;
        before = after;
    }
    output
}
fn bounded_inner(mut path: BezPath, rect: Rect) -> BezPath {
    // Keep each prescribed Bezier segment when clipping a truncated ellipse.
    // Flattening just the inner curve makes zero-width edges leave a visible seam.
    for (axis, value, sign) in [
        (0, rect.x0, -1.),
        (0, rect.x1, 1.),
        (1, rect.y0, -1.),
        (1, rect.y1, 1.),
    ] {
        let bounds = path.bounding_box();
        let coordinate = |p: Point| if axis == 0 { p.x } else { p.y };
        if sign * (coordinate(Point::new(bounds.x0, bounds.y0)) - value) <= 0.
            && sign * (coordinate(Point::new(bounds.x1, bounds.y1)) - value) <= 0.
        {
            continue;
        }
        let line = if axis == 0 {
            Line::new((value, bounds.y0), (value, bounds.y1))
        } else {
            Line::new((bounds.x0, value), (bounds.x1, value))
        };
        let mut clipped = BezPath::new();
        for segment in path.segments() {
            let mut cuts = [0., 1., 0., 0., 0.];
            let mut count = 2;
            for hit in segment.intersect_line(line) {
                if hit.segment_t > 0. && hit.segment_t < 1. {
                    cuts[count] = hit.segment_t;
                    count += 1;
                }
            }
            cuts[..count].sort_by(f64::total_cmp);
            for interval in cuts[..count].windows(2) {
                let [start, end] = [interval[0], interval[1]];
                if start == end
                    || sign * (coordinate(segment.eval((start + end) * 0.5)) - value) > 0.
                {
                    continue;
                }
                let part = if start == 0. && end == 1. {
                    segment
                } else {
                    segment.subsegment(start..end)
                };
                if clipped.elements().is_empty() {
                    clipped.move_to(part.start());
                } else {
                    clipped.line_to(part.start());
                }
                match part {
                    PathSeg::Line(l) => clipped.line_to(l.p1),
                    PathSeg::Quad(q) => clipped.quad_to(q.p1, q.p2),
                    PathSeg::Cubic(c) => clipped.curve_to(c.p1, c.p2, c.p3),
                }
            }
        }
        if !clipped.elements().is_empty() {
            clipped.close_path();
        }
        path = clipped;
    }
    path
}
pub(in super::super) fn ring(rect: Rect, corners: Corners, widths: BorderWidths) -> BezPath {
    let mut path = corners.path(rect);
    let inner = inset(rect, widths);
    if inner.width() > 0. && inner.height() > 0. {
        path.extend(bounded_inner(corners.inset(widths).path(inner), inner));
    }
    path
}
pub(super) fn centerline(rect: Rect, corners: Corners, widths: BorderWidths) -> Option<BezPath> {
    // CSS border painting uses integral half-width outsets for its dashed contour.
    // This is independent of the border ring, whose authored widths remain unchanged.
    let center = BorderWidths {
        top: (widths.top * 0.5).floor(),
        right: (widths.right * 0.5).floor(),
        bottom: (widths.bottom * 0.5).floor(),
        left: (widths.left * 0.5).floor(),
    };
    let rect = inset(rect, center);
    (rect.width() > 0. && rect.height() > 0.).then(|| corners.inset(center).path(rect))
}
pub(super) fn side_clip(
    rect: Rect,
    corners: Corners,
    widths: BorderWidths,
    side: usize,
) -> BezPath {
    // Partition by distances from the four outer edges, weighted by their widths.
    // The diagonal joins extend into rounded inner corners; stopping at the inner
    // rectangle's four vertices cuts those corner halves off entirely.
    let planes = [
        [0., 1., -rect.y0],
        [-1., 0., rect.x1],
        [0., -1., rect.y1],
        [1., 0., -rect.x0],
    ];
    let w = [widths.top, widths.right, widths.bottom, widths.left].map(f64::from);
    if w[side] <= 0. {
        return BezPath::new();
    }
    let mut polygon = vec![
        Point::new(rect.x0, rect.y0),
        Point::new(rect.x1, rect.y0),
        Point::new(rect.x1, rect.y1),
        Point::new(rect.x0, rect.y1),
    ];
    for other in 0..4 {
        if other != side {
            let plane =
                std::array::from_fn(|i| planes[side][i] * w[other] - planes[other][i] * w[side]);
            polygon = clip_polygon(polygon, plane);
        }
    }
    // The inner corner chord bounds the part of this side that can actually paint.
    // With zero-width neighbors, nearest-edge weighting alone claims the entire
    // rectangle and exposes outer/inner tessellation seams on the opposite edge.
    let corners = corners.inset(widths).0;
    let corner_widths = [[w[3], w[0]], [w[1], w[0]], [w[1], w[2]], [w[3], w[2]]];
    let cap = [side, (side + 1) % 4]
        .map(|index| {
            let corner = corners[index];
            if corner.x == 0. || corner.y == 0. {
                return w[side];
            }
            let [x, y] = corner_widths[index];
            let denominator = x / corner.x + y / corner.y;
            w[side]
                * if denominator > 0. {
                    1. + 1. / denominator
                } else {
                    1.
                }
        })
        .into_iter()
        .fold(w[side], f64::max);
    let mut stop = planes[side];
    stop[2] -= cap;
    polygon_path(clip_polygon(polygon, stop))
}
#[cfg(test)]
mod tests {
    use super::super::super::BorderRadius;
    use super::*;
    fn radius(value: f32) -> Corners {
        Corners::new(BorderRadius::all(value), [1.0; 2], f64::MAX, f64::MAX).unwrap()
    }
    #[test]
    fn side_clips_cover_the_border_and_leave_the_pure_inner_area_unpainted() {
        let rect = Rect::new(0., 0., 40., 30.);
        let widths = BorderWidths {
            top: 6.,
            right: 4.,
            bottom: 2.,
            left: 2.,
        };
        let sides: [_; 4] = std::array::from_fn(|i| side_clip(rect, radius(10.), widths, i));
        assert!(sides[0].contains((4., 7.5).into()));
        assert!(sides.iter().all(|s| !s.contains((20., 15.).into())));
        for p in [(3., 8.), (20., 2.), (35., 10.), (20., 29.), (1., 15.)] {
            assert_eq!(sides.iter().filter(|s| s.contains(p.into())).count(), 1);
        }
    }
    #[test]
    fn zero_width_neighbors_do_not_extend_a_side_beyond_its_inner_corner_chords() {
        let clip = side_clip(
            Rect::new(0., 0., 100., 100.),
            radius(50.),
            BorderWidths::left(60.),
            3,
        );
        assert!(clip.contains((59., 50.).into()));
        assert!(!clip.contains((61., 50.).into()));
    }
    #[test]
    fn collapsed_centerlines_are_absent_and_side_clips_stay_finite() {
        let rect = Rect::new(0., 0., 12., 6.);
        let widths = BorderWidths::all(20.);
        assert!(centerline(rect, radius(3.), widths).is_none());
        for side in 0..4 {
            assert!(side_clip(rect, radius(3.), widths, side).is_finite());
        }
    }
}
