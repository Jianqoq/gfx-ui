//! A Gaussian backdrop is independent of foreground paint and the liquid-glass material.
use super::{Rect, RectGeometry, RectProps};
use crate::{
    rendering::backend::{Canvas, Filter, Region},
    utils::state::handle_cell_arg,
    var::VarCellArg,
};

impl Rect {
    /// Blur the already-painted backdrop through this Rect's rounded border box.
    ///
    /// Sigma is in logical window units, must be finite and nonnegative, and may be reactive.
    /// Zero records no filter. Foreground fill, border and descendants remain sharp.
    pub fn backdrop_blur<'a>(&mut self, sigma: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        let target = self.props.backdrop_blur.get_or_insert_with(|| 0.0.into());
        handle_cell_arg(
            self.id,
            target,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::BACKDROP_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            sigma,
        );
        self
    }
    pub fn get_backdrop_blur(&self) -> Option<f32> {
        self.props
            .motion
            .as_deref()
            .and_then(|visual| visual.0.get(&crate::motion::Property::BackdropBlur))
            .map(|sigma| (*sigma as f32).max(0.0))
            .or_else(|| self.props.backdrop_blur.as_ref().map(|sigma| sigma.get()))
    }
    pub fn clear_backdrop_blur(&mut self) -> &mut Self {
        self.props.backdrop_blur = None;
        self.props
            .base
            .add_dirty(Self::BACKDROP_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
        self
    }
}

pub(super) fn begin(props: &RectProps, canvas: &mut Canvas, geometry: &RectGeometry) -> bool {
    let Some(sigma) = props
        .motion
        .as_deref()
        .and_then(|visual| visual.0.get(&crate::motion::Property::BackdropBlur))
        .map(|sigma| (*sigma as f32).max(0.0))
        .or_else(|| props.backdrop_blur.as_ref().map(|sigma| sigma.get()))
        .filter(|s| *s > 0.0)
    else {
        return false;
    };
    // Filtering the backdrop, rather than the Rect's own layer, keeps borders/content sharp.
    canvas.push_backdrop_layer(
        Filter::Blur {
            std_dev_x: sigma,
            std_dev_y: sigma,
            sampling: Default::default(),
        },
        geometry.corners.region(geometry.rect),
    );
    true
}

pub(super) fn layer(
    sigma: f32,
    rect: crate::rendering::backend::kurbo::Rect,
    corners: super::corners::Corners,
    transform: crate::rendering::backend::kurbo::Affine,
) -> (Filter, Region) {
    // Keep the common unrotated unit-scale surface as an exact rounded-rectangle region.
    // Other affines retain their authored path instead of replacing it with an axis-aligned box.
    let [a, b, c, d, _, _] = transform.as_coeffs();
    let region = if let Some(radius) = corners
        .circular()
        .filter(|_| a == 1.0 && d == 1.0 && b == 0.0 && c == 0.0)
    {
        Region::rect(
            transform.transform_rect_bbox(rect),
            super::tileink_radius(radius),
        )
    } else {
        Region::path(corners.path(rect), transform, 0.1)
    };
    (
        Filter::Blur {
            std_dev_x: sigma,
            std_dev_y: sigma,
            sampling: Default::default(),
        },
        region,
    )
}
