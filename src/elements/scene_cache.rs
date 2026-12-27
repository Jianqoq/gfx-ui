use std::rc::Rc;

use crate::{
    core::RenderCtx,
    ids::ElementId,
    rendering::backend::{Canvas, kurbo::Affine},
};

pub(crate) struct CachedScene {
    scene: Option<Rc<Canvas>>,
    scratch: Option<Canvas>,
    scale_factor: f32,
    ready: bool,
    pixel_geometry: Option<(tileink::PixelGrid, u32, u32)>,
}

/// Only a prepared cache can participate in recording; empty content is still a valid result.
pub(crate) struct PreparedScene<'a> {
    scene: Option<&'a Rc<Canvas>>,
}

impl CachedScene {
    pub(crate) fn new(scale_factor: f32) -> Self {
        Self {
            scene: None,
            scratch: None,
            scale_factor,
            ready: false,
            pixel_geometry: None,
        }
    }

    pub(crate) fn set_pixel_geometry(
        &mut self,
        grid: Option<tileink::PixelGrid>,
        size: (f32, f32),
    ) {
        let key = grid.map(|grid| (grid, size.0.to_bits(), size.1.to_bits()));
        if self.pixel_geometry != key {
            self.pixel_geometry = key;
            self.ready = false;
        }
    }

    pub(crate) fn is_ready_for(&self, scale_factor: f32) -> bool {
        self.ready && self.scale_factor.to_bits() == scale_factor.to_bits()
    }

    pub(crate) fn prepared(&self, scale_factor: f32) -> anyhow::Result<PreparedScene<'_>> {
        anyhow::ensure!(
            self.is_ready_for(scale_factor),
            "cached scene was not prepared for scale {scale_factor}"
        );
        Ok(PreparedScene {
            scene: self.scene.as_ref(),
        })
    }

    pub(crate) fn rebuild_with_size(
        &mut self,
        width: f32,
        height: f32,
        scale_factor: f32,
        build: impl FnOnce(&mut Canvas) -> crate::errors::Result<()>,
    ) -> crate::errors::Result<()> {
        let (width, height) = canvas_size(width, height)?;
        let mut scene = self.take_recording_canvas(width, height, scale_factor);
        if let Err(error) = build(&mut scene) {
            // Build is transactional: a partially recorded retry must not replace the last valid
            // retained leaf, but its allocation remains safe to reset and reuse on the retry.
            self.scratch = Some(scene);
            return Err(error);
        }
        self.install(scene, scale_factor);
        Ok(())
    }

    pub(crate) fn rebuild(
        &mut self,
        width: f32,
        height: f32,
        scale_factor: f32,
        build: impl FnOnce(&mut Canvas),
    ) -> crate::errors::Result<()> {
        let (width, height) = canvas_size(width, height)?;
        if let Some(scene) = self.scene.as_mut().and_then(Rc::get_mut) {
            // A uniquely owned leaf is not part of the live retained graph, so its allocation can
            // be reset in place without bypassing Tileink's replace-scene transaction.
            scene.reset_for_surface(width, height, scale_factor);
            build(scene);
            if scene.draw_count() == 0 {
                self.scratch = self
                    .scene
                    .take()
                    .and_then(|scene| Rc::try_unwrap(scene).ok());
            }
            self.scale_factor = scale_factor;
            self.ready = true;
            return Ok(());
        }

        let mut scene = self.take_recording_canvas(width, height, scale_factor);
        build(&mut scene);
        self.install(scene, scale_factor);
        Ok(())
    }

    fn take_recording_canvas(&mut self, width: u32, height: u32, scale_factor: f32) -> Canvas {
        self.scratch.take().map_or_else(
            || Canvas::new(width, height, scale_factor),
            |mut scene| {
                scene.reset_for_surface(width, height, scale_factor);
                scene
            },
        )
    }

    fn install(&mut self, scene: Canvas, scale_factor: f32) {
        // A layout-only widget has no visual contribution. Keeping an empty retained leaf still
        // multiplies topology and append work across dense tables during resize.
        let (next, empty) = if scene.draw_count() > 0 {
            (Some(Rc::new(scene)), None)
        } else {
            (None, Some(scene))
        };
        let previous = std::mem::replace(&mut self.scene, next);
        if let Some(empty) = empty {
            self.scratch = Some(empty);
        } else {
            // Retained nodes keep shared canvases alive until their replacement commits. Once a
            // canvas is uniquely owned again, recover it as the next build buffer instead of
            // allocating on every dirty frame.
            self.scratch = previous.and_then(|scene| Rc::try_unwrap(scene).ok());
        }
        self.scale_factor = scale_factor;
        self.ready = true;
    }
}

impl PreparedScene<'_> {
    pub(crate) fn is_empty(&self) -> bool {
        self.scene.is_none()
    }

    pub(crate) fn canvas(&self) -> Option<&Rc<Canvas>> {
        self.scene
    }

    /// Reuses the cached local scene under an arbitrary affine. Retained mode records the matrix
    /// as node state; immediate mode uses Tileink's GPU-transformed append path as the semantic
    /// reference, so widgets do not need separate rotation/scale implementations.
    pub(crate) fn append_to_transform(
        &self,
        ctx: &mut RenderCtx<'_>,
        id: ElementId,
        transform: Affine,
    ) -> crate::errors::Result<()> {
        self.append_to_transform_slot(ctx, id, 1, transform)
    }

    pub(crate) fn append_to_transform_slot(
        &self,
        ctx: &mut RenderCtx<'_>,
        id: ElementId,
        slot: u32,
        transform: Affine,
    ) -> crate::errors::Result<()> {
        if let Some(scene) = self.scene {
            ctx.append_cached_scene(id.retained(slot), scene, transform)?;
        }
        Ok(())
    }

    pub(crate) fn append_to_transform_slot_bounded(
        &self,
        ctx: &mut RenderCtx<'_>,
        id: ElementId,
        slot: u32,
        transform: Affine,
        damage_bounds: crate::rendering::backend::kurbo::Rect,
    ) -> crate::errors::Result<()> {
        if let Some(scene) = self.scene {
            ctx.append_cached_scene_bounded(id.retained(slot), scene, transform, damage_bounds)?;
        }
        Ok(())
    }
}

fn canvas_size(width: f32, height: f32) -> anyhow::Result<(u32, u32)> {
    let (w, h) = (f64::from(width).ceil(), f64::from(height).ceil());
    // Validate before resetting any allocation. Logical zero is an intentional empty extent;
    // malformed/overflowing geometry is an error, never a substituted one-pixel surface.
    anyhow::ensure!(
        width.is_finite()
            && height.is_finite()
            && width >= 0.0
            && height >= 0.0
            && w <= f64::from(u32::MAX)
            && h <= f64::from(u32::MAX),
        "invalid cached canvas extent {width} x {height}"
    );
    Ok((w as u32, h as u32))
}

#[cfg(test)]
mod tests;
