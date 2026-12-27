//! An outside-only ring shares the surface silhouette without reserving a layout border.
use super::{BorderRadius, RectGeometry, tileink_radius};
use crate::{
    Brush,
    rendering::backend::{Canvas, StrokeWidths, kurbo::Rect},
    utils::brush::to_tileink_brush,
    var::{Variable, VariableCell},
};

#[derive(Clone)]
pub(crate) struct Ring {
    pub width: VariableCell<f32>,
    pub color: Variable<Brush>,
}
impl Default for Ring {
    fn default() -> Self {
        Self {
            width: 0.0.into(),
            color: Brush::Solid(crate::Color::TRANSPARENT).into(),
        }
    }
}
fn geometry(rect: Rect, radius: BorderRadius, width: f32) -> (Rect, BorderRadius) {
    let half = width * 0.5;
    let corner = |r: f32| if r > 0.0 { r + half } else { 0.0 };
    (
        rect.inset(f64::from(half)),
        BorderRadius {
            top_left: corner(radius.top_left),
            top_right: corner(radius.top_right),
            bottom_left: corner(radius.bottom_left),
            bottom_right: corner(radius.bottom_right),
        },
    )
}
pub(super) fn draw(
    ring: Option<&Ring>,
    surface: &RectGeometry,
    scene: &mut Canvas,
) -> anyhow::Result<()> {
    let Some(ring) = ring else { return Ok(()) };
    let width = ring.width.get();
    if width == 0.0 {
        return Ok(());
    }
    let brush = to_tileink_brush(
        &ring.color.get(),
        surface.x,
        surface.y,
        surface.width,
        surface.height,
    )?;
    let Some(radius) = surface.corners.circular() else {
        let mut path = surface
            .corners
            .outset(f64::from(width))
            .path(surface.rect.inset(f64::from(width)));
        path.extend(surface.corners.path(surface.rect));
        scene.push_path(
            path,
            brush,
            crate::rendering::backend::kurbo::Affine::IDENTITY,
            crate::rendering::backend::FillRule::EvenOdd,
            crate::rendering::backend::RENDER_TOLERANCE,
        );
        return Ok(());
    };
    let (rect, radius) = geometry(surface.rect, radius, width);
    scene.push_rect_stroke_widths(
        rect,
        tileink_radius(radius),
        StrokeWidths {
            top: width,
            right: width,
            bottom: width,
            left: width,
        },
        brush,
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_is_outside_the_original_box_and_preserves_square_and_rounded_corners() {
        let source = Rect::new(10.0, 20.0, 90.0, 56.0);
        let (stroke, radius) = geometry(
            source,
            BorderRadius {
                top_left: 6.0,
                top_right: 0.0,
                bottom_left: 2.0,
                bottom_right: 8.0,
            },
            2.0,
        );
        assert_eq!(stroke, Rect::new(9.0, 19.0, 91.0, 57.0));
        assert_eq!(
            radius,
            BorderRadius {
                top_left: 7.0,
                top_right: 0.0,
                bottom_left: 3.0,
                bottom_right: 9.0
            }
        );
        assert_eq!(
            stroke.inset(-1.0),
            source,
            "the inside stroke edge is the surface edge"
        );
    }
}
