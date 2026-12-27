//! Independent centerline outlines. No layout, input or shadow ownership lives here.
use super::{BorderRadius, RectGeometry, corners::Corners, tileink_radius};
use crate::{
    Brush,
    rendering::backend::{
        Canvas, FillRule, RENDER_TOLERANCE, StrokeWidths,
        kurbo::{Affine, Rect},
    },
    utils::brush::to_tileink_brush,
};
/// One independently colored outline stroke, authored in front-to-back order.
#[derive(Clone, Debug, PartialEq)]
pub struct RectOutlineLayer {
    /// Stroke thickness; finite and nonnegative. Zero skips paint.
    pub width: f32,
    /// Centerline displacement from the border box; positive expands, negative contracts.
    pub offset: f32,
    /// Explicit centerline radii, or the resolved surface radii when absent.
    /// Offsets move the centerline without changing these radii.
    pub radius: Option<BorderRadius>,
    /// Lower bound on inherited/explicit centerline radii, fitted to available size.
    pub minimum_radius: f32,
    pub color: Brush,
}
impl RectOutlineLayer {
    pub fn new(width: f32, color: impl Into<Brush>) -> Self {
        Self {
            width,
            offset: 0.,
            radius: None,
            minimum_radius: 0.,
            color: color.into(),
        }
    }
    pub fn offset(mut self, offset: f32) -> Self {
        self.offset = offset;
        self
    }
    pub fn minimum_radius(mut self, radius: f32) -> Self {
        self.minimum_radius = radius;
        self
    }
    pub fn radius(mut self, radius: BorderRadius) -> Self {
        self.radius = Some(radius);
        self
    }
    pub(super) fn validate(&self) -> anyhow::Result<()> {
        use crate::elements::geometry::{finite, non_negative};
        non_negative(self.width, "Rect.outline.width")?;
        finite(self.offset, "Rect.outline.offset")?;
        non_negative(self.minimum_radius, "Rect.outline.minimum_radius")?;
        if let Some(r) = self.radius {
            for value in [r.top_left, r.top_right, r.bottom_left, r.bottom_right] {
                non_negative(value, "Rect.outline.radius")?;
            }
        }
        Ok(())
    }
}
fn centerline(rect: Rect, offset: f32) -> Option<Rect> {
    let rect = rect.inset(f64::from(offset));
    (rect.width() > 0. && rect.height() > 0.).then_some(rect)
}
fn layer_corners(
    layer: &RectOutlineLayer,
    surface: &RectGeometry,
    scale: [f64; 2],
    rect: Rect,
) -> anyhow::Result<Corners> {
    let mut corners = match layer.radius {
        Some(radius) => Corners::new(radius, scale, rect.width(), rect.height())?,
        None => surface.corners,
    };
    let minimum = Corners::new(
        BorderRadius::all(layer.minimum_radius),
        scale,
        rect.width(),
        rect.height(),
    )?;
    for (corner, minimum) in corners.0.iter_mut().zip(minimum.0) {
        corner.x = corner.x.max(minimum.x);
        corner.y = corner.y.max(minimum.y);
    }
    Ok(corners.fit(rect.width(), rect.height()))
}
pub(super) fn draw(
    layers: &[RectOutlineLayer],
    surface: &RectGeometry,
    scale: [f64; 2],
    scene: &mut Canvas,
) -> anyhow::Result<()> {
    // Borrow the retained list; stable recording never clones layers or creates layout nodes.
    for layer in layers.iter().rev().filter(|l| l.width > 0.) {
        let Some(rect) = centerline(surface.rect, layer.offset) else {
            continue;
        };
        let corners = layer_corners(layer, surface, scale, rect)?;
        let brush = to_tileink_brush(
            &layer.color,
            surface.x,
            surface.y,
            surface.width,
            surface.height,
        )?;
        if let Some(radius) = corners.circular() {
            scene.push_rect_stroke_widths(
                rect,
                tileink_radius(radius),
                StrokeWidths {
                    top: layer.width,
                    right: layer.width,
                    bottom: layer.width,
                    left: layer.width,
                },
                brush,
            );
        } else {
            let half = f64::from(layer.width) * 0.5;
            let mut path = corners.outset(half).path(rect.inset(half));
            let inner = rect.inset(-half);
            if inner.width() > 0. && inner.height() > 0. {
                let widths = super::BorderWidths::all(layer.width * 0.5);
                path.extend(corners.inset(widths).path(inner));
            }
            scene.push_path(
                path,
                brush,
                Affine::IDENTITY,
                FillRule::EvenOdd,
                RENDER_TOLERANCE,
            );
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimum_and_explicit_radii_are_resolved_on_the_actual_paint_geometry() {
        let rect = Rect::new(0., 0., 100., 40.);
        let surface = RectGeometry {
            rect,
            corners: Corners::new(BorderRadius::all(0.), [1., 1.], 100., 40.).unwrap(),
            border_widths: super::super::BorderWidths::default(),
            x: 0.,
            y: 0.,
            width: 100.,
            height: 40.,
        };
        let layer = RectOutlineLayer::new(2., crate::Color::BLACK).minimum_radius(3.);
        assert_eq!(
            layer_corners(&layer, &surface, [1., 1.], rect)
                .unwrap()
                .circular(),
            Some(BorderRadius::all(3.))
        );
        let explicit = layer.clone().radius(BorderRadius::all(20.));
        assert_eq!(
            layer_corners(&explicit, &surface, [1., 1.], rect)
                .unwrap()
                .circular(),
            Some(BorderRadius::all(20.))
        );
        assert_eq!(
            layer_corners(&layer, &surface, [1., 1.], Rect::new(0., 0., 2., 2.))
                .unwrap()
                .circular(),
            Some(BorderRadius::all(1.))
        );
    }
    #[test]
    fn outline_publications_are_paint_only_and_clear_and_teardown_retire_sources() {
        use crate::{build::Widget, elements::Rect as Element, var::State};
        crate::testing::with_build_context(|ctx| {
            let layers = State::new(vec![RectOutlineLayer::new(2., crate::Color::BLACK)]);
            let mut rect = Element::build(ctx).unwrap();
            rect.outlines(&layers);
            rect.props.base.remove_common_dirty(Element::LAYOUT_DIRTY);
            rect.props
                .base
                .remove_dirty(Element::RING_DIRTY | Element::GEOMETRY_VALIDATION_DIRTY);
            ctx.redraw_signal.set(false);
            layers.set(vec![RectOutlineLayer::new(3., crate::Color::WHITE)]);
            assert!(rect.props.base.is_dirty(Element::RING_DIRTY));
            assert!(rect.props.base.is_dirty(Element::GEOMETRY_VALIDATION_DIRTY));
            assert!(!rect.props.base.is_common_dirty(Element::LAYOUT_DIRTY));
            assert!(ctx.redraw_signal.get());
            ctx.redraw_signal.set(false);
            rect.clear_outlines();
            assert!(ctx.redraw_signal.get());
            ctx.redraw_signal.set(false);
            layers.set(Vec::new());
            assert!(!ctx.redraw_signal.get());
            rect.outlines(&layers);
            rect.drop_widget(ctx).unwrap();
            ctx.redraw_signal.set(false);
            layers.set(vec![RectOutlineLayer::new(4., crate::Color::BLACK)]);
            assert!(!ctx.redraw_signal.get());
        });
    }
    #[test]
    fn offsets_are_centerline_displacements_and_collapsed_paths_have_no_paint() {
        let r = Rect::new(10., 20., 90., 56.);
        assert_eq!(centerline(r, 1.), Some(Rect::new(9., 19., 91., 57.)));
        assert_eq!(centerline(r, -1.), Some(Rect::new(11., 21., 89., 55.)));
        assert_eq!(centerline(r, -18.), None);
        assert_eq!(centerline(r, -100.), None);
    }
}
