//! Native patterned borders. The solid SDF path remains the default.
//! Dash fitting follows Chromium StyledStrokeData; see third_party_licenses/chromium-styled-stroke.txt.
pub(super) mod geometry;
use super::{BorderWidths, corners::Corners};
use crate::rendering::backend::{
    Brush, Canvas, FillRule, RENDER_TOLERANCE,
    kurbo::{Affine, BezPath, Cap, Line, Rect, Shape, Stroke, StrokeOpts, stroke},
};
/// Decoration only; layout width remains owned by BorderWidths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderStyle {
    #[default]
    Solid,
    Dashed,
}
/// Bound expanded-vector work before entering Kurbo's dash iterator.
const MAX_DASHES: f64 = 250_000.;
pub(super) struct Pattern {
    clip: BezPath,
    draws: Vec<(BezPath, Option<BezPath>)>,
}
fn intervals(length: f32, width: f32, closed: bool) -> Option<[f64; 2]> {
    // Resolve the browser's integer path-length hint with its f32 stroke arithmetic.
    let dash = width * if width >= 3. { 2. } else { 3. };
    let gap = width * if width >= 3. { 1. } else { 2. };
    if length <= dash * 2. {
        return None;
    }
    let two = 2. * dash + if closed { 2. * gap } else { gap };
    if length <= two {
        let scale = length / two;
        return Some([f64::from(dash * scale), f64::from(gap * scale)]);
    }
    let count = ((if closed { length } else { length + gap }) / (dash + gap)).floor();
    let gaps = count - if closed { 0. } else { 1. };
    let low = (length - count * dash) / gaps;
    let high = (length - (count + 1.) * dash) / (gaps + 1.);
    Some([
        f64::from(dash),
        f64::from(if high <= 0. || (low - gap).abs() < (high - gap).abs() {
            low
        } else {
            high
        }),
    ])
}
fn outline(
    path: &BezPath,
    width: f32,
    thickness: f64,
    closed: bool,
) -> anyhow::Result<Option<BezPath>> {
    let length = path.perimeter(0.01);
    anyhow::ensure!(length.is_finite(), "Border path length must be finite");
    // CSS dashes have flat ends. Kurbo defaults to round caps, which close thin-border gaps
    // when the curved center stroke is deliberately wider than its clipped border ring.
    let Some(dashes) = intervals((length as f32).floor(), width, closed) else {
        // CSS falls back to a solid border for a path too short for two dashes.
        // Fill its clipped ring directly; a wide closed stroke can turn inside out.
        return Ok(None);
    };
    anyhow::ensure!(
        dashes[0] > 0. && dashes[1] > 0. && length / (dashes[0] + dashes[1]) <= MAX_DASHES,
        "Dashed border exceeds the native vector complexity limit"
    );
    let style = Stroke::new(thickness)
        .with_caps(Cap::Butt)
        .with_dashes(0., dashes);
    Ok(Some(stroke(path, &style, &StrokeOpts::default(), 0.1)))
}
pub(super) fn prepare(rect: Rect, corners: Corners, bw: BorderWidths) -> anyhow::Result<Pattern> {
    let clip = geometry::ring(rect, corners, bw);
    let curved = corners
        .0
        .iter()
        .any(|corner| corner.x > 0. && corner.y > 0.);
    let center = Rect::new(
        rect.x0 + f64::from(bw.left) * 0.5,
        rect.y0 + f64::from(bw.top) * 0.5,
        rect.x1 - f64::from(bw.right) * 0.5,
        rect.y1 - f64::from(bw.bottom) * 0.5,
    );
    let widths = [bw.top, bw.right, bw.bottom, bw.left];
    let uniform = widths.iter().all(|w| *w == widths[0]);
    let centerline = curved
        .then(|| geometry::centerline(rect, corners, bw))
        .flatten();
    let mut draws = Vec::new();
    if let Some(path) = centerline.as_ref().filter(|_| uniform && bw.top > 0.) {
        draws.push((
            outline(path, bw.top, f64::from(bw.top) * 2.2, true)?
                .unwrap_or_else(|| rect.to_path(0.1)),
            None,
        ));
    } else {
        let lines = [
            Line::new((rect.x0, center.y0), (rect.x1, center.y0)),
            Line::new((center.x1, rect.y0), (center.x1, rect.y1)),
            Line::new((rect.x0, center.y1), (rect.x1, center.y1)),
            Line::new((center.x0, rect.y0), (center.x0, rect.y1)),
        ];
        for i in 0..4 {
            if widths[i] <= 0. {
                continue;
            }
            let path = centerline.clone().unwrap_or_else(|| lines[i].to_path(0.1));
            let outline = outline(
                &path,
                widths[i],
                f64::from(widths[i]) * if centerline.is_some() { 2.2 } else { 1. },
                centerline.is_some(),
            )?;
            draws.push((
                outline.unwrap_or_else(|| rect.to_path(0.1)),
                Some(geometry::side_clip(rect, corners, bw, i)),
            ));
        }
    }
    Ok(Pattern { clip, draws })
}
impl Pattern {
    pub(super) fn paint(&self, scene: &mut Canvas, brush: Brush) {
        scene.push_clip_layer(
            self.clip.clone(),
            Affine::IDENTITY,
            FillRule::EvenOdd,
            RENDER_TOLERANCE,
        );
        for (path, clip) in &self.draws {
            if let Some(clip) = clip {
                scene.push_clip_layer(
                    clip.clone(),
                    Affine::IDENTITY,
                    FillRule::NonZero,
                    RENDER_TOLERANCE,
                );
            }
            scene.push_path(
                path.clone(),
                brush.clone(),
                Affine::IDENTITY,
                FillRule::NonZero,
                RENDER_TOLERANCE,
            );
            if clip.is_some() {
                scene.pop_layer();
            }
        }
        scene.pop_layer();
    }
}
#[cfg(test)]
mod tests {
    use super::super::BorderRadius;
    use super::*;
    fn radius(value: f32) -> Corners {
        Corners::new(BorderRadius::all(value), [1.0; 2], f64::MAX, f64::MAX).unwrap()
    }
    #[test]
    fn path_fitting_keeps_thin_dashes_distinct_and_closes_short_patterns() {
        assert_eq!(intervals(6., 1., true), None);
        assert_eq!(intervals(10., 1., true), Some([3., 2.]));
        assert_eq!(intervals(16., 4., true), None);
        assert_eq!(intervals(24., 4., true), Some([8., 4.]));
        for width in [0.5, 1., 2., 3., 4., 16.] {
            for length in [7., 13., 24., 53., 264., 616.] {
                for closed in [false, true] {
                    if let Some([dash, gap]) = intervals(length, width, closed) {
                        assert!(dash.is_finite() && gap.is_finite() && dash > 0. && gap > 0.);
                    }
                }
            }
        }
    }
    #[test]
    fn expanded_curve_stroke_preserves_the_authored_dash_gaps() {
        let path = Line::new((0., 0.), (100., 0.)).to_path(0.1);
        let expanded = outline(&path, 1., 2.2, false).unwrap().unwrap();
        assert!(expanded.contains((1., 0.).into()));
        assert!(
            !expanded.contains((4., 0.).into()),
            "stroke caps must not consume the two-width gap"
        );
    }
    #[test]
    fn unequal_border_ring_keeps_the_prescribed_inner_ellipse() {
        let pattern = prepare(
            Rect::new(0., 0., 40., 30.),
            radius(10.),
            BorderWidths {
                top: 6.,
                right: 4.,
                bottom: 0.,
                left: 2.,
            },
        )
        .unwrap();
        assert_eq!(
            pattern.clip.winding((4., 7.5).into()) & 1,
            0,
            "insetting x and y must not average the two border widths"
        );
    }
    #[test]
    fn thick_opposite_border_truncates_instead_of_rescaling_an_inner_corner() {
        let pattern = prepare(
            Rect::new(0., 0., 100., 100.),
            radius(50.),
            BorderWidths::left(60.),
        )
        .unwrap();
        assert_eq!(pattern.clip.winding((61., 2.).into()) & 1, 0);
        assert_eq!(pattern.clip.winding((55., 2.).into()) & 1, 1);
    }
    #[test]
    fn zero_width_sides_do_not_gain_hairlines_from_differently_approximated_curves() {
        let pattern = prepare(
            Rect::new(0., 0., 100., 100.),
            radius(50.),
            BorderWidths::left(60.),
        )
        .unwrap();
        for x in 600..1000 {
            for y in 0..1000 {
                assert_eq!(
                    pattern
                        .clip
                        .winding((f64::from(x) / 10. + 0.05, f64::from(y) / 10. + 0.05).into())
                        & 1,
                    0
                );
            }
        }
    }
    #[test]
    fn a_solid_short_dash_pattern_covers_the_whole_border_ring_without_a_stroke_hole() {
        let pattern = prepare(
            Rect::new(0., 0., 40., 40.),
            radius(3.),
            BorderWidths::all(20.),
        )
        .unwrap();
        assert!(
            pattern
                .draws
                .iter()
                .any(|(p, c)| p.contains((20., 20.).into())
                    && c.as_ref().is_none_or(|c| c.contains((20., 20.).into())))
        );
    }
    #[test]
    fn projected_dashes_share_the_elliptical_silhouette_and_inset_axes() {
        let rect = Rect::new(0., 0., 80., 60.);
        let corners = Corners::new(BorderRadius::all(12.), [2., 0.5], 80., 60.).unwrap();
        let pattern = prepare(rect, corners, BorderWidths::all(2.)).unwrap();
        assert_eq!(pattern.clip.winding((0.5, 1.).into()) & 1, 0);
        assert_eq!(pattern.clip.winding((40., 1.).into()) & 1, 1);
        assert_eq!(pattern.clip.winding((40., 30.).into()) & 1, 0);
        assert_eq!(corners.inset(BorderWidths::all(2.)).0[0].x, 4.);
        assert_eq!(corners.inset(BorderWidths::all(2.)).0[0].y, 22.);
        assert!(
            pattern
                .draws
                .iter()
                .all(|(p, c)| p.is_finite() && c.as_ref().is_none_or(BezPath::is_finite))
        );
    }
    #[test]
    fn pathological_dash_work_is_rejected_before_paint() {
        let path = Line::new((0., 0.), (100., 0.)).to_path(0.1);
        assert!(outline(&path, 1e-20, 1e-20, false).is_err());
    }
}
