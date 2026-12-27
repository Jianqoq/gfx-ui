//! Win32 edge paths use widened arithmetic before crossing the signed native coordinate boundary.
use anyhow::Context;

use crate::window::automation::ResizeEdge;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ScreenPoint {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ScreenRect {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ResizePlan {
    pub(crate) start: ScreenPoint,
    pub(crate) target: ScreenPoint,
    pub(crate) edge: ResizeEdge,
}

impl ResizePlan {
    /// `size` is the validated outer extent. Report coordinates that cannot be represented by
    /// Win32 rather than moving a wrapped cursor or inventing a clipped edge target.
    pub(crate) fn new(
        rect: ScreenRect,
        size: (i32, i32),
        edge: ResizeEdge,
    ) -> anyhow::Result<Self> {
        let (left, top, right, bottom) = (
            i64::from(rect.left),
            i64::from(rect.top),
            i64::from(rect.right),
            i64::from(rect.bottom),
        );
        let (width, height) = (i64::from(size.0), i64::from(size.1));
        let center_x = left + (right - left) / 2;
        let center_y = top + (bottom - top) / 2;
        let (start, target) = match edge {
            ResizeEdge::Top => ((center_x, top + 1), (center_x, bottom - height + 1)),
            ResizeEdge::Right => ((right - 1, center_y), (left + width - 1, center_y)),
            ResizeEdge::Bottom => ((center_x, bottom - 1), (center_x, top + height - 1)),
            ResizeEdge::Left => ((left + 1, center_y), (right - width + 1, center_y)),
        };
        let point = |(x, y)| -> anyhow::Result<ScreenPoint> {
            Ok(ScreenPoint {
                x: i32::try_from(x).context("native resize x exceeds Win32 coordinates")?,
                y: i32::try_from(y).context("native resize y exceeds Win32 coordinates")?,
            })
        };
        Ok(Self {
            start: point(start)?,
            target: point(target)?,
            edge,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_paths_keep_the_opposite_edge_fixed() {
        let rect = ScreenRect {
            left: -100,
            top: 50,
            right: 740,
            bottom: 630,
        };
        for (edge, size, start, target) in [
            (ResizeEdge::Top, (840, 420), (320, 51), (320, 211)),
            (ResizeEdge::Right, (600, 580), (739, 340), (499, 340)),
            (ResizeEdge::Bottom, (840, 420), (320, 629), (320, 469)),
            (ResizeEdge::Left, (600, 580), (-99, 340), (141, 340)),
        ] {
            let plan = ResizePlan::new(rect, size, edge).unwrap();
            assert_eq!((plan.start.x, plan.start.y), start);
            assert_eq!((plan.target.x, plan.target.y), target);
        }
    }

    #[test]
    fn wide_native_rectangles_keep_the_exact_center() {
        let rect = ScreenRect {
            left: i32::MIN + 16,
            top: i32::MIN + 16,
            right: i32::MAX - 16,
            bottom: i32::MAX - 16,
        };
        for edge in [
            ResizeEdge::Top,
            ResizeEdge::Right,
            ResizeEdge::Bottom,
            ResizeEdge::Left,
        ] {
            let plan = ResizePlan::new(rect, (1024, 768), edge).unwrap();
            match edge {
                ResizeEdge::Top | ResizeEdge::Bottom => assert_eq!(plan.start.x, -1),
                ResizeEdge::Right | ResizeEdge::Left => assert_eq!(plan.start.y, -1),
            }
        }
    }

    #[test]
    fn unrepresentable_edge_targets_are_rejected_without_wrapping() {
        for (edge, rect, size) in [
            (
                ResizeEdge::Right,
                ScreenRect {
                    left: i32::MAX - 100,
                    top: 0,
                    right: i32::MAX,
                    bottom: 100,
                },
                (1000, 100),
            ),
            (
                ResizeEdge::Left,
                ScreenRect {
                    left: i32::MIN,
                    top: 0,
                    right: i32::MIN + 100,
                    bottom: 100,
                },
                (1000, 100),
            ),
            (
                ResizeEdge::Top,
                ScreenRect {
                    left: 0,
                    top: i32::MIN,
                    right: 100,
                    bottom: i32::MIN + 100,
                },
                (100, 1000),
            ),
            (
                ResizeEdge::Bottom,
                ScreenRect {
                    left: 0,
                    top: i32::MAX - 100,
                    right: 100,
                    bottom: i32::MAX,
                },
                (100, 1000),
            ),
        ] {
            assert!(ResizePlan::new(rect, size, edge).is_err());
        }
    }
}
