use std::rc::Rc;

use crate::build::Clippable;
use crate::core::RenderCtx;
use crate::elements::pixel_snap::PixelSnapPlan;
use crate::interaction::{
    hit_test::shape::Empty,
    spatial_index::{ClipRegion, Region},
};
use crate::layout::layout::StyleExt;
use crate::rendering::backend::{
    FillRule, RENDER_TOLERANCE, RetainedLayerDescriptor, Sdf, SdfRect,
    kurbo::{Affine, Point, Rect as Bounds},
};

use super::{
    BorderRadiusMode, BorderWidths, Rect,
    corners::{Corners, HitShape},
    inner_border_radius, resolved_border_radius, tileink_radius,
};

/// One rounded padding box supplies both pointer geometry and the paint mask.
/// Native pixel fitting supplies different inputs for paint; it does not move pointer bounds.
struct ClipOutline {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    corners: Corners,
}

impl ClipOutline {
    fn bounds(&self) -> Bounds {
        Bounds::new(
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.x + self.width),
            f64::from(self.y + self.height),
        )
    }

    fn hit_region(&self, transform: Affine, has_area: bool) -> ClipRegion {
        ClipRegion {
            region: Region {
                x: self.x,
                y: self.y,
                width: self.width,
                height: self.height,
                transform,
                shape: if has_area {
                    Rc::new(HitShape {
                        rect: self.bounds(),
                        corners: self.corners,
                    })
                } else {
                    Rc::new(Empty)
                },
            },
        }
    }

    fn layer(&self, transform: Affine) -> RetainedLayerDescriptor {
        let bounds = self.bounds();
        if let Some(radius) = self.corners.circular() {
            RetainedLayerDescriptor::ClipSdf {
                sdf: Sdf::Rect(SdfRect {
                    start: Point::new(bounds.x0, bounds.y0),
                    end: Point::new(bounds.x1, bounds.y1),
                    radius: tileink_radius(radius),
                }),
                transform,
            }
        } else {
            RetainedLayerDescriptor::ClipPath {
                path: self.corners.path(bounds),
                transform,
                rule: FillRule::NonZero,
                tolerance: RENDER_TOLERANCE,
            }
        }
    }

    fn revision_bits(&self, transform: Affine) -> [u32; 18] {
        let mut bits = [0; 18];
        bits[..4].copy_from_slice(&[self.x, self.y, self.width, self.height].map(f32::to_bits));
        bits[4..12].copy_from_slice(&self.corners.bits());
        bits[12..].copy_from_slice(&transform.as_coeffs().map(|value| (value as f32).to_bits()));
        bits
    }
}

impl Rect {
    fn clip_outline(
        &self,
        size: (f32, f32),
        widths: BorderWidths,
        css_padding_edge: bool,
    ) -> crate::errors::Result<ClipOutline> {
        let (outer_width, outer_height) = size;
        let (x, y) = (widths.left, widths.top);
        let width = (outer_width - x - widths.right).max(0.0);
        let height = (outer_height - y - widths.bottom).max(0.0);
        let (radii, mode) = self
            .props
            .effective_border_radius(outer_width, outer_height);
        let outer = resolved_border_radius(radii, mode, outer_width, outer_height)?;
        let scale = self.props.base.projection_scale();
        let corners = if css_padding_edge {
            Corners::new(
                outer,
                scale,
                f64::from(outer_width),
                f64::from(outer_height),
            )?
            .inset(widths)
            .fit(f64::from(width), f64::from(height))
        } else if scale == [1.0, 1.0] {
            let inner = resolved_border_radius(
                inner_border_radius(outer, widths),
                BorderRadiusMode::Fixed,
                width,
                height,
            )?;
            Corners::new(inner, scale, f64::from(width), f64::from(height))?
        } else {
            Corners::new(
                outer,
                scale,
                f64::from(outer_width),
                f64::from(outer_height),
            )?
            .inset(widths)
        };
        Ok(ClipOutline {
            x,
            y,
            width,
            height,
            corners,
        })
    }

    pub(super) fn prepare_positioning_mask(&mut self) -> crate::errors::Result<()> {
        use crate::scene::positioning_clip::{OverflowMask, PositioningClips, same_chain};
        let base = &self.props.base;
        if !self.clip_positioned_overflow || !self.is_visible() {
            self.props.base.child_positioning_clips = None;
            return Ok(());
        }
        let has_area = base.hit_inverse(self.id)?.is_some();
        let outline = self.clip_outline(base.get_size(), self.props.border_widths, true)?;
        let transform = base.world_transform();
        let key = outline.revision_bits(transform);
        let paints = has_area && outline.width > 0.0 && outline.height > 0.0;
        let previous = base.child_positioning_clips.as_ref();
        let mask = if let Some(previous) = previous
            && previous.mask.key == key
            && previous.mask.region.region.transform == transform
            && previous.mask.has_hit_area == has_area
        {
            if same_chain(&previous.outer, &base.positioning_clips) {
                return Ok(());
            }
            previous.mask.clone()
        } else {
            Rc::new(OverflowMask::new(
                self.id,
                outline.hit_region(transform, has_area),
                has_area,
                paints.then(|| outline.layer(transform)),
                key,
            ))
        };
        self.props.base.child_positioning_clips = Some(Rc::new(PositioningClips {
            mask,
            outer: base.positioning_clips.clone(),
        }));
        Ok(())
    }

    pub(super) fn update_positioning_paint(
        &self,
        plan: PixelSnapPlan,
        transform: Affine,
    ) -> crate::errors::Result<()> {
        let Some(clip) = &self.props.base.child_positioning_clips else {
            return Ok(());
        };
        // Hit geometry is committed by layout. The owner supplies the paint mask
        // when drawn, using its effective pixel fit before descendants record.
        let outline = self.fitted_clip_outline(plan, true)?;
        let has_area = outline.width > 0.0 && outline.height > 0.0;
        clip.mask.update_paint(
            outline.revision_bits(transform),
            transform,
            has_area,
            || outline.layer(transform),
        );
        Ok(())
    }

    fn fitted_clip_outline(
        &self,
        plan: PixelSnapPlan,
        css_padding_edge: bool,
    ) -> crate::errors::Result<ClipOutline> {
        let size = plan.size(self.props.base.get_size());
        crate::elements::geometry::validate_size(size)?;
        let mut widths = super::fitted_border_widths(self.props.border_widths, plan);
        widths.left = widths.left.max(0.0);
        widths.top = widths.top.max(0.0);
        widths.right = widths.right.max(0.0);
        widths.bottom = widths.bottom.max(0.0);
        self.clip_outline(size, widths, css_padding_edge)
    }

    pub(crate) fn begin_clip_at_slot(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        slot: u32,
    ) -> crate::errors::Result<bool> {
        self.begin_clip_layer(ctx, self.id.retained(slot))
    }

    pub(crate) fn begin_clip_layer(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        id: tileink::RetainedNodeId,
    ) -> crate::errors::Result<bool> {
        if !self.is_visible() {
            return Ok(false);
        }
        self.props.validate_geometry()?;
        if !self.props.base.has_presentation_area(self.id)? {
            return Ok(false);
        }
        let plan = self.rect_paint_plan(ctx)?;
        let outline = self.fitted_clip_outline(plan, false)?;
        if outline.width <= 0.0 || outline.height <= 0.0 {
            return Ok(false);
        }
        let transform = ctx.transform_drag_preview_affine(plan.transform);
        let revision = self.clip_revision.update(outline.revision_bits(transform));
        let layer = outline.layer(transform);
        if ctx.retained_frame.is_some() {
            ctx.begin_retained_layer(id, revision, layer)?;
        } else {
            ctx.flush_deferred_layout()?;
            record_direct_clip(ctx.target_canvas, layer, self.id)?;
        }
        Ok(true)
    }

    pub(crate) fn end_clip_at_slot(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        slot: u32,
    ) -> crate::errors::Result<()> {
        self.end_clip_layer(ctx, self.id.retained(slot))
    }

    pub(crate) fn end_clip_layer(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        id: tileink::RetainedNodeId,
    ) -> crate::errors::Result<()> {
        if !ctx.end_retained_layer(id)? {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }
}

impl Clippable for Rect {
    fn begin_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool> {
        self.begin_clip_at_slot(ctx, 2)
    }

    fn end_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        self.end_clip_at_slot(ctx, 2)
    }

    fn get_clip_region(&self) -> crate::errors::Result<ClipRegion> {
        self.props.validate_geometry()?;
        let base = &self.props.base;
        let has_area = base.hit_inverse(self.id)?.is_some();
        let outline = self.clip_outline(base.get_size(), self.props.border_widths, false)?;
        Ok(outline.hit_region(base.world_transform(), has_area))
    }
}

pub(crate) fn record_direct_clip(
    canvas: &mut crate::rendering::backend::Canvas,
    layer: RetainedLayerDescriptor,
    id: crate::ids::ElementId,
) -> crate::errors::Result<()> {
    match layer {
        RetainedLayerDescriptor::ClipSdf { sdf, transform } => {
            if !canvas.push_clip_sdf_layer_transformed(sdf, transform) {
                return Err(crate::errors::AppError::InvalidTransform { id });
            }
        }
        RetainedLayerDescriptor::ClipPath {
            path,
            transform,
            rule,
            tolerance,
        } => {
            canvas.push_clip_layer(path, transform, rule, tolerance);
        }
        _ => unreachable!("rounded clip descriptors contain only clip layers"),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
