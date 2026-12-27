//! Backdrop filters sample prior surfaces, independently of the foreground and liquid glass.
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
        self.props.effective_backdrop_blur()
    }
    pub fn clear_backdrop_blur(&mut self) -> &mut Self {
        self.props.backdrop_blur = None;
        self.props
            .base
            .add_dirty(Self::BACKDROP_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
        self
    }

    /// Adjust saturation of the already-painted backdrop through this Rect's border box.
    ///
    /// An amount of 1.0 has no effect. Zero converts the backdrop to grayscale. The amount
    /// must be finite and nonnegative. When a blur is present, saturation follows the blur.
    pub fn backdrop_saturation<'a>(&mut self, amount: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        let target = self
            .props
            .backdrop_saturation
            .get_or_insert_with(|| 1.0.into());
        handle_cell_arg(
            self.id,
            target,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::BACKDROP_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            amount,
        );
        self
    }

    pub fn get_backdrop_saturation(&self) -> Option<f32> {
        self.props
            .transition_paint
            .as_ref()
            .and_then(|p| p.saturation)
            .or_else(|| self.props.backdrop_saturation.as_ref().map(|s| s.get()))
    }

    pub fn clear_backdrop_saturation(&mut self) -> &mut Self {
        self.props.backdrop_saturation = None;
        self.props
            .base
            .add_dirty(Self::BACKDROP_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
        self
    }
}

impl RectProps {
    fn effective_backdrop_blur(&self) -> Option<f32> {
        self.motion
            .as_deref()
            .and_then(|visual| visual.0.get(&crate::motion::Property::BackdropBlur))
            .map(|sigma| (*sigma as f32).max(0.0))
            .or_else(|| self.transition_paint.as_ref().and_then(|p| p.blur))
            .or_else(|| self.backdrop_blur.as_ref().map(|sigma| sigma.get()))
    }
}

pub(super) fn filter(sigma: f32, saturation: f32) -> Option<Filter> {
    let blur = (sigma > 0.0).then_some(Filter::Blur {
        std_dev_x: sigma,
        std_dev_y: sigma,
        sampling: Default::default(),
    });
    let color = (saturation != 1.0).then_some(Filter::Saturate(saturation));
    match (blur, color) {
        (Some(blur), Some(color)) => Some(Filter::Chain {
            filters: vec![blur, color],
            // Keep the Gaussian halo through both convolution passes. Tileink
            // applies the rounded region separately when compositing the result.
            fixed_region: false,
        }),
        (blur, color) => blur.or(color),
    }
}

pub(super) fn begin(props: &RectProps, canvas: &mut Canvas, geometry: &RectGeometry) -> bool {
    let Some(filter) = filter(
        props.effective_backdrop_blur().unwrap_or(0.0),
        props.backdrop_saturation.as_ref().map_or(1.0, |s| s.get()),
    ) else {
        return false;
    };
    canvas.push_backdrop_layer(filter, geometry.corners.region(geometry.rect));
    true
}

pub(super) fn layer_region(
    rect: crate::rendering::backend::kurbo::Rect,
    corners: super::corners::Corners,
    transform: crate::rendering::backend::kurbo::Affine,
) -> Region {
    // Keep the common unrotated unit-scale surface as an exact rounded-rectangle region.
    // Other affines retain their authored path instead of replacing it with an axis-aligned box.
    let [a, b, c, d, _, _] = transform.as_coeffs();
    if let Some(radius) = corners
        .circular()
        .filter(|_| a == 1.0 && d == 1.0 && b == 0.0 && c == 0.0)
    {
        Region::rect(
            transform.transform_rect_bbox(rect),
            super::tileink_radius(radius),
        )
    } else {
        Region::path(corners.path(rect), transform, 0.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saturation_is_independent_and_chained_after_gaussian_blur() {
        assert!(filter(0.0, 1.0).is_none());
        assert!(matches!(filter(0.0, 0.0), Some(Filter::Saturate(0.0))));
        assert!(matches!(filter(4.0, 1.0), Some(Filter::Blur { .. })));
        let Some(Filter::Chain {
            filters,
            fixed_region: false,
        }) = filter(40.0, 1.5)
        else {
            panic!("both effects must share one backdrop sample");
        };
        assert!(matches!(
            filters.as_slice(),
            [
                Filter::Blur {
                    std_dev_x: 40.0,
                    std_dev_y: 40.0,
                    ..
                },
                Filter::Saturate(1.5)
            ]
        ));
    }
}
