//! Scoped native opacity, including macro-declared and nested root children.
use super::Motion;
use crate::{
    build::Widget, core::RenderCtx, layout::StyleExt, motion::Property,
    rendering::backend::RetainedLayerDescriptor,
};

impl<W: Widget + StyleExt> Motion<W> {
    pub(super) fn end_motion_effects(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        layers: u8,
    ) -> crate::errors::Result<()> {
        for (enabled, slot) in [
            (layers & 2 != 0, self.controller.0.borrow().blur_slot),
            (
                layers & 1 != 0,
                self.controller.0.borrow().presentation_slot,
            ),
        ] {
            if enabled && !ctx.end_retained_layer(self.id().retained(slot))? {
                ctx.target_canvas.pop_layer();
            }
        }
        Ok(())
    }
    pub(super) fn begin_motion_effects(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<u8> {
        let (opacity, sigma, slot, blur_slot) = {
            let node = self.controller.0.borrow();
            let own = node.values.get_val().get(Property::Opacity);
            (
                node.shared
                    .as_ref()
                    .map_or(Ok(own), |shared| shared.state.alpha(own))
                    .map_err(anyhow::Error::from)?
                    .clamp(0.0, 1.0) as f32,
                node.values.get_val().get(Property::Blur).max(0.0) as f32,
                node.presentation_slot,
                node.blur_slot,
            )
        };
        if !(sigma * ctx.target_canvas.scale_factor()).is_finite() {
            return Err(
                anyhow::anyhow!("physical blur sigma exceeds the native finite range").into(),
            );
        }
        let mut layers = 0;
        // CSS opacity fades the filtered result. Both groups preserve descendant overflow.
        if opacity != 1.0 {
            let revision = self.layer_revision.update([opacity.to_bits()]);
            if !ctx.begin_retained_layer(
                self.id().retained(slot),
                revision,
                RetainedLayerDescriptor::OpacityGroup { opacity },
            )? {
                ctx.target_canvas.push_opacity_group(opacity);
            }
            layers |= 1;
        }
        if sigma != 0.0 {
            let revision = self.blur_revision.update([sigma.to_bits()]);
            match ctx.begin_retained_layer(
                self.id().retained(blur_slot),
                revision,
                RetainedLayerDescriptor::BlurGroup { sigma },
            ) {
                Ok(retained) => {
                    if !retained {
                        ctx.target_canvas.push_blur_group(sigma);
                    }
                    layers |= 2;
                }
                Err(error) => {
                    self.end_motion_effects(ctx, layers)?;
                    return Err(error);
                }
            }
        }
        Ok(layers)
    }
    pub(super) fn begin_presentation(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<bool> {
        if self.scope_depth != 0 {
            self.scope_depth = self
                .scope_depth
                .checked_add(1)
                .expect("native presentation scope depth exhausted");
            return Ok(true);
        }
        let layer = self.begin_motion_effects(ctx)?;
        match self.view.begin_subtree_presentation(ctx) {
            Ok(true) => {
                self.scope_depth = 1;
                self.scoped_layer = layer;
                Ok(true)
            }
            Ok(false) => {
                self.end_motion_effects(ctx, layer)?;
                Ok(false)
            }
            Err(error) => {
                let mut errors = crate::errors::TeardownErrors::default();
                errors.record_error(error);
                errors.record(self.end_motion_effects(ctx, layer));
                errors.finish().map(|()| false)
            }
        }
    }
    pub(super) fn end_presentation(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<()> {
        if self.scope_depth == 0 {
            return Ok(());
        }
        self.scope_depth -= 1;
        if self.scope_depth != 0 {
            return Ok(());
        }
        let layer = std::mem::take(&mut self.scoped_layer);
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.view.end_subtree_presentation(ctx));
        errors.record(self.end_motion_effects(ctx, layer));
        errors.finish()
    }
}
