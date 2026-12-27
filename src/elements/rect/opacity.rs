use crate::build::Opacitable;
use crate::core::RenderCtx;
use crate::layout::layout::StyleExt;
use crate::rendering::backend::{RetainedLayerDescriptor, kurbo::Rect as KurboRect};

use super::{Rect, resolved_border_radius};

impl Opacitable for Rect {
    fn begin_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool> {
        if !self.is_visible() {
            return Ok(false);
        }
        self.props.validate_geometry()?;
        if !self.props.base.has_presentation_area(self.id)? {
            return Ok(false);
        }
        let opacity = self.props.effective_opacity().clamp(0.0, 1.0);
        let sigma = self.get_backdrop_blur().unwrap_or(0.0);
        let saturation = self.get_backdrop_saturation().unwrap_or(1.0);
        let filter = super::backdrop::filter(sigma, saturation);
        self.backdrop_delegated = filter.is_some();
        self.opacity_layer_active = opacity < 1.0 || self.backdrop_delegated;
        if !self.opacity_layer_active {
            return Ok(true);
        }
        let id = self.id.retained(3);
        let mut signature = [0; 19];
        signature[0] = opacity.to_bits();
        if let Some(filter) = filter {
            // Backdrop sampling has its own authored boundary. Foreground overflow
            // remains part of the composited group rather than an implicit clip.
            let plan = self.props.base.paint_plan_for_context(self.id, ctx)?;
            let (w, h) = plan.size(self.props.base.get_size());
            let (authored_radius, radius_mode) = self.props.effective_border_radius(w, h);
            let radius = resolved_border_radius(authored_radius, radius_mode, w, h)?;
            let corners = super::corners::Corners::new(
                radius,
                self.props.base.projection_scale(),
                f64::from(w),
                f64::from(h),
            )?;
            let bits = corners.bits();
            let [a, b, c, d, e, f] = plan.transform.as_coeffs();
            signature[1..].copy_from_slice(&[
                w.to_bits(),
                h.to_bits(),
                bits[0],
                bits[1],
                bits[2],
                bits[3],
                bits[4],
                bits[5],
                bits[6],
                bits[7],
                (a as f32).to_bits(),
                (b as f32).to_bits(),
                (c as f32).to_bits(),
                (d as f32).to_bits(),
                (e as f32).to_bits(),
                (f as f32).to_bits(),
                sigma.to_bits(),
                saturation.to_bits(),
            ]);
            let revision = self.opacity_revision.update(signature);
            let region = super::backdrop::layer_region(
                KurboRect::new(0.0, 0.0, w as f64, h as f64),
                corners,
                plan.transform,
            );
            if !ctx.begin_retained_layer(
                id,
                revision,
                RetainedLayerDescriptor::BackdropWithOpacity {
                    filter: filter.clone(),
                    sample_region: region.clone(),
                    opacity,
                },
            )? {
                ctx.target_canvas
                    .push_backdrop_layer_with_opacity(filter, region, opacity);
            }
        } else {
            // A layout box is not a clip. Expanding its mask for just this surface's
            // shadow/ring still erased overflowing child controls, labels and icons.
            // Native group bounds follow all descendant paint and apply alpha once.
            let revision = self.opacity_revision.update(signature);
            if !ctx.begin_retained_layer(
                id,
                revision,
                RetainedLayerDescriptor::OpacityGroup { opacity },
            )? {
                ctx.target_canvas.push_opacity_group(opacity);
            }
        }
        Ok(true)
    }

    fn end_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        if !self.opacity_layer_active {
            return Ok(());
        }
        self.opacity_layer_active = false;
        self.backdrop_delegated = false;
        if !ctx.end_retained_layer(self.id.retained(3))? {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }
}
