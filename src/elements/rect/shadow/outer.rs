//! CSS outer shadows require Gaussian convolution and source knockout, unlike SDF falloff.
#[cfg(test)]
use super::super::BorderRadius;
use super::super::{BorderWidths, corners::Corners};
use super::RectShadow;
use crate::rendering::backend::{
    Brush, Canvas, FillRule, Filter, RENDER_TOLERANCE,
    kurbo::{Affine, BezPath, Rect, Shape, Vec2},
};

fn output_clip(source: Rect, corners: Corners, caster: Rect, sigma: f32) -> BezPath {
    // Kurbo's positive Insets expand the rectangle. Cover the complete blur support, not just
    // the surface: clipping to the caster or a negatively inset rectangle loses the outer shadow.
    let bounds = caster.inset(f64::from(sigma) * 4.0 + 1.0).union(source);
    let mut outside = bounds.to_path(RENDER_TOLERANCE);
    outside.extend(corners.path(source));
    outside
}

pub(super) fn inset_knockout(
    source: Rect,
    corners: Corners,
    scale: [f64; 2],
) -> Option<(Rect, Corners)> {
    let [dx, dy] = scale.map(|axis| axis.abs().recip());
    let inner = Rect::new(
        source.x0 + dx,
        source.y0 + dy,
        source.x1 - dx,
        source.y1 - dy,
    );
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return None;
    }
    let widths = BorderWidths {
        left: dx as f32,
        right: dx as f32,
        top: dy as f32,
        bottom: dy as f32,
    };
    Some((
        inner,
        corners.inset(widths).fit(inner.width(), inner.height()),
    ))
}

pub(super) fn draw(
    knockout: Option<(Rect, Corners)>,
    caster: Rect,
    caster_corners: Corners,
    shadow: RectShadow,
    (strength, brush): (f32, Brush),
    scene: &mut Canvas,
) {
    let caster = caster + Vec2::new(f64::from(shadow.offset_x), f64::from(shadow.offset_y));
    // Composite after convolution. An opaque fill lets Chromium inset its knockout by
    // one logical pixel, which also leaves shadow visible behind a transparent border.
    if let Some((source, corners)) = knockout {
        scene.push_clip_layer(
            output_clip(source, corners, caster, shadow.std_dev),
            Affine::IDENTITY,
            FillRule::EvenOdd,
            RENDER_TOLERANCE,
        );
    }
    let mut filters = Vec::with_capacity(2);
    if shadow.std_dev > 0.0 {
        filters.push(Filter::Blur {
            std_dev_x: shadow.std_dev,
            std_dev_y: shadow.std_dev,
            sampling: Default::default(),
        });
    }
    filters.push(Filter::Opacity(strength));
    // Blur the opaque silhouette before applying a solid color's alpha so a faint shadow does
    // not lose coverage precision. Use the renderer's Gaussian implementation, not SDF decay.
    scene.push_filter_layer(
        Filter::Chain {
            filters,
            fixed_region: false,
        },
        caster_corners.region(caster),
    );
    if let Some(radius) = caster_corners.circular() {
        scene.push_rect(caster, super::super::tileink_radius(radius), brush);
    } else {
        scene.push_path(
            caster_corners.path(caster),
            brush,
            Affine::IDENTITY,
            FillRule::NonZero,
            RENDER_TOLERANCE,
        );
    }
    scene.pop_layer();
    if knockout.is_some() {
        scene.pop_layer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inset_knockout_shrinks_the_unshifted_corners_and_disappears_if_collapsed() {
        let source = Rect::new(10.0, 20.0, 90.0, 56.0);
        let corners = Corners::new(BorderRadius::all(6.0), [1.0, 1.0], 80.0, 36.0).unwrap();
        let (inner, radii) = inset_knockout(source, corners, [2.0, 0.5]).unwrap();
        assert_eq!(inner, Rect::new(10.5, 22.0, 89.5, 54.0));
        assert_eq!(radii.bits()[..2], [5.5_f32.to_bits(), 4_f32.to_bits()]);
        let narrow = Rect::new(10.0, 20.0, 11.0, 56.0);
        assert!(inset_knockout(narrow, corners, [2.0, 0.5]).is_none());
    }

    #[test]
    fn knockout_preserves_the_complete_halo_and_only_excludes_the_original_rounded_box() {
        let source = Rect::new(10.0, 20.0, 90.0, 56.0);
        let caster = Rect::new(7.0, 25.0, 93.0, 67.0);
        let clip = output_clip(
            source,
            Corners::new(BorderRadius::all(6.0), [1.0, 1.0], 80.0, 36.0).unwrap(),
            caster,
            2.0,
        );
        assert_eq!(clip.bounding_box(), Rect::new(-2.0, 16.0, 102.0, 76.0));
        let filled = |x, y| clip.winding((x, y).into()).rem_euclid(2) != 0;
        assert!(!filled(50.0, 40.0));
        assert!(filled(50.0, 70.0));
        assert!(filled(10.1, 20.1));
        assert!(!filled(-3.0, 40.0));
        let hard = output_clip(
            source,
            Corners::new(BorderRadius::default(), [1.0, 1.0], 80.0, 36.0).unwrap(),
            caster,
            0.0,
        );
        assert_eq!(hard.bounding_box(), Rect::new(6.0, 20.0, 94.0, 68.0));
    }
}
