//! Background-only clipping. Layout, hit testing, shadows and child clipping keep the outer box.
use super::{BorderRadius, RectGeometry, RectProps, build_background_brush, tileink_radius};
use crate::rendering::backend::{
    Canvas, FillRule, RENDER_TOLERANCE, Sdf, SdfRect,
    kurbo::{Affine, BezPath, Point, Rect as KurboRect},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackgroundClip {
    /// Fill under the border as well as inside it (the existing Rect default).
    #[default]
    BorderBox,
    /// Clip color/image paint to the inner border edge; transparent borders stay unfilled.
    PaddingBox,
}
enum BackgroundShape {
    Rect {
        rect: KurboRect,
        radius: BorderRadius,
    },
    Path {
        path: BezPath,
        clip: KurboRect,
    },
}
fn shape(geometry: &RectGeometry, clip: BackgroundClip) -> Option<BackgroundShape> {
    if clip == BackgroundClip::BorderBox {
        return Some(match geometry.corners.circular() {
            Some(radius) => BackgroundShape::Rect {
                rect: geometry.rect,
                radius,
            },
            None => BackgroundShape::Path {
                path: geometry.corners.path(geometry.rect),
                clip: geometry.rect,
            },
        });
    }
    let outer = geometry.rect;
    let bw = geometry.border_widths;
    let rect = KurboRect::new(
        outer.x0 + bw.left as f64,
        outer.y0 + bw.top as f64,
        outer.x1 - bw.right as f64,
        outer.y1 - bw.bottom as f64,
    );
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    let corners = geometry.corners.inset(bw);
    let limit = 0.5 * rect.width().min(rect.height());
    if let Some(radius) = corners
        .circular()
        .filter(|_| corners.0.iter().all(|corner| corner.x <= limit))
    {
        return Some(BackgroundShape::Rect { rect, radius });
    }
    // Keep partial ellipses at unequal borders; clipping must not renormalize their curves.
    Some(BackgroundShape::Path {
        path: corners.path(rect),
        clip: rect,
    })
}
pub(super) fn draw(
    props: &RectProps,
    scene: &mut Canvas,
    geometry: &RectGeometry,
) -> crate::errors::Result<()> {
    let Some(brush) = build_background_brush(
        props,
        geometry.x,
        geometry.y,
        geometry.width,
        geometry.height,
    )?
    else {
        return Ok(());
    };
    let Some(shape) = shape(geometry, props.background_clip.get()) else {
        return Ok(());
    };
    match shape {
        BackgroundShape::Rect { rect, radius } => {
            scene.push_rect(rect, tileink_radius(radius), brush);
        }
        BackgroundShape::Path { path, clip } => {
            let clipped = scene.push_clip_sdf_layer_transformed(
                Sdf::Rect(SdfRect {
                    start: clip.origin(),
                    end: Point::new(clip.x1, clip.y1),
                    radius: tileink_radius(BorderRadius::default()),
                }),
                Affine::IDENTITY,
            );
            if !clipped {
                return Err(anyhow::anyhow!("invalid padding background clip transform").into());
            }
            scene.push_path(
                path,
                brush,
                Affine::IDENTITY,
                FillRule::NonZero,
                RENDER_TOLERANCE,
            );
            scene.pop_layer();
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests;
