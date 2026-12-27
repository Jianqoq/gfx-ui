//! One ellipse silhouette for projected paint, rounded hit geometry, and child clips.
use super::{BorderRadius, BorderWidths, tileink_radius};
use crate::rendering::backend::{
    RENDER_TOLERANCE, Region,
    kurbo::{Affine, Arc, BezPath, Point, Rect},
};
use std::f64::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Corner {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Corners(pub(super) [Corner; 4]);
impl Corners {
    pub(crate) fn new(
        radius: BorderRadius,
        scale: [f64; 2],
        width: f64,
        height: f64,
    ) -> anyhow::Result<Self> {
        let target = gfx_motion::layout::Box2 {
            x: gfx_motion::layout::Axis {
                min: 0.0,
                max: scale[0].abs(),
            },
            y: gfx_motion::layout::Axis {
                min: 0.0,
                max: scale[1].abs(),
            },
        };
        let mut corners = [Corner::default(); 4];
        for (corner, radius) in corners.iter_mut().zip([
            radius.top_left,
            radius.top_right,
            radius.bottom_right,
            radius.bottom_left,
        ]) {
            let corrected =
                gfx_motion::layout::Radius::Pixels(f64::from(radius)).correct(target)?;
            *corner = Corner {
                x: corrected.x_percent / 100.0,
                y: corrected.y_percent / 100.0,
            };
        }
        Ok(Self(corners).fit(width, height))
    }
    pub(super) fn fit(mut self, width: f64, height: f64) -> Self {
        let [tl, tr, br, bl] = self.0;
        let mut factor = 1.0_f64;
        for (sum, extent) in [
            (tl.x + tr.x, width),
            (bl.x + br.x, width),
            (tl.y + bl.y, height),
            (tr.y + br.y, height),
        ] {
            if sum > extent {
                factor = factor.min(extent / sum);
            }
        }
        for corner in &mut self.0 {
            corner.x *= factor;
            corner.y *= factor;
        }
        self
    }
    pub(super) fn inset(self, widths: BorderWidths) -> Self {
        let sides = [
            (widths.left, widths.top),
            (widths.right, widths.top),
            (widths.right, widths.bottom),
            (widths.left, widths.bottom),
        ];
        Self(std::array::from_fn(|i| {
            let x = (self.0[i].x - f64::from(sides[i].0)).max(0.0);
            let y = (self.0[i].y - f64::from(sides[i].1)).max(0.0);
            if x == 0.0 || y == 0.0 {
                Corner::default()
            } else {
                Corner { x, y }
            }
        }))
    }
    pub(super) fn outset(self, width: f64) -> Self {
        Self(self.0.map(|corner| {
            if corner.x == 0.0 || corner.y == 0.0 {
                Corner::default()
            } else {
                Corner {
                    x: (corner.x + width).max(0.0),
                    y: (corner.y + width).max(0.0),
                }
            }
        }))
    }
    pub(super) fn spread(self, spread: f64) -> Self {
        let expand = |radius: f64| {
            let spread = if spread > radius {
                spread * (1.0 + (radius / spread - 1.0).powi(3))
            } else {
                spread
            };
            (radius + spread).max(0.0)
        };
        Self(self.0.map(|corner| Corner {
            x: expand(corner.x),
            y: expand(corner.y),
        }))
    }
    pub(super) fn circular(self) -> Option<BorderRadius> {
        if !self.0.iter().all(|corner| corner.x == corner.y) {
            return None;
        }
        Some(BorderRadius {
            top_left: self.0[0].x as f32,
            top_right: self.0[1].x as f32,
            bottom_right: self.0[2].x as f32,
            bottom_left: self.0[3].x as f32,
        })
    }
    pub(super) fn bits(self) -> [u32; 8] {
        std::array::from_fn(|i| {
            if i % 2 == 0 {
                self.0[i / 2].x as f32
            } else {
                self.0[i / 2].y as f32
            }
            .to_bits()
        })
    }
    pub(super) fn path(self, rect: Rect) -> BezPath {
        let [tl, tr, br, bl] = self.0;
        let mut path = BezPath::new();
        path.move_to((rect.x0 + tl.x, rect.y0));
        path.line_to((rect.x1 - tr.x, rect.y0));
        corner(
            &mut path,
            Point::new(rect.x1 - tr.x, rect.y0 + tr.y),
            tr,
            -FRAC_PI_2,
        );
        path.line_to((rect.x1, rect.y1 - br.y));
        corner(
            &mut path,
            Point::new(rect.x1 - br.x, rect.y1 - br.y),
            br,
            0.0,
        );
        path.line_to((rect.x0 + bl.x, rect.y1));
        corner(
            &mut path,
            Point::new(rect.x0 + bl.x, rect.y1 - bl.y),
            bl,
            FRAC_PI_2,
        );
        path.line_to((rect.x0, rect.y0 + tl.y));
        corner(
            &mut path,
            Point::new(rect.x0 + tl.x, rect.y0 + tl.y),
            tl,
            PI,
        );
        path.close_path();
        path
    }
    pub(super) fn region(self, rect: Rect) -> Region {
        if let Some(radius) = self.circular() {
            Region::rect(rect, tileink_radius(radius))
        } else {
            Region::path(self.path(rect), Affine::IDENTITY, RENDER_TOLERANCE)
        }
    }
    pub(crate) fn contains(self, rect: Rect, point: Point) -> bool {
        if !point.x.is_finite()
            || !point.y.is_finite()
            || rect.width() <= 0.0
            || rect.height() <= 0.0
            || point.x < rect.x0
            || point.x > rect.x1
            || point.y < rect.y0
            || point.y > rect.y1
        {
            return false;
        }
        for (corner, cx, cy, sx, sy) in [
            (
                self.0[0],
                rect.x0 + self.0[0].x,
                rect.y0 + self.0[0].y,
                -1.0,
                -1.0,
            ),
            (
                self.0[1],
                rect.x1 - self.0[1].x,
                rect.y0 + self.0[1].y,
                1.0,
                -1.0,
            ),
            (
                self.0[2],
                rect.x1 - self.0[2].x,
                rect.y1 - self.0[2].y,
                1.0,
                1.0,
            ),
            (
                self.0[3],
                rect.x0 + self.0[3].x,
                rect.y1 - self.0[3].y,
                -1.0,
                1.0,
            ),
        ] {
            let dx = (point.x - cx) * sx;
            let dy = (point.y - cy) * sy;
            if corner.x > 0.0
                && corner.y > 0.0
                && dx > 0.0
                && dy > 0.0
                && (dx / corner.x).hypot(dy / corner.y) > 1.0
            {
                return false;
            }
        }
        true
    }
}
fn corner(path: &mut BezPath, center: Point, radius: Corner, start: f64) {
    if radius.x == 0.0 || radius.y == 0.0 {
        return;
    }
    let tolerance = RENDER_TOLERANCE.max(radius.x.max(radius.y) * f64::from(f32::EPSILON));
    Arc::new(center, (radius.x, radius.y), start, FRAC_PI_2, 0.0)
        .to_cubic_beziers(tolerance, |a, b, c| path.curve_to(a, b, c));
}
#[derive(Debug)]
pub(super) struct HitShape {
    pub rect: Rect,
    pub corners: Corners,
}
impl crate::interaction::hit_test::shape::Shape for HitShape {
    fn contains_point(&self, x: f32, y: f32) -> bool {
        self.corners
            .contains(self.rect, Point::new(f64::from(x), f64::from(y)))
    }
}
