use std::rc::Rc;

use crate::build::Clippable;
use crate::core::RenderCtx;
use crate::elements::base::ElementBase;
use crate::interaction::spatial_index::{ClipRegion, Region as SpatialRegion};
use crate::layout::layout::StyleExt;
use crate::rendering::backend::{RetainedLayerDescriptor, Sdf, SdfRect, kurbo::Point};

use super::{Rect, inner_border_radius, resolved_border_radius, tileink_radius};

impl Rect {
    pub(crate) fn basic_info(base: &ElementBase) -> (f32, f32, f32, f32) {
        let (width, height) = base.get_size();
        (0.0, 0.0, width, height)
    }

    fn inner_clip_info(&self) -> (f32, f32, f32, f32) {
        let (x, y, w, h) = Rect::basic_info(&self.props.base);
        let bw = self.props.border_widths;
        (
            x + bw.left,
            y + bw.top,
            (w - bw.left - bw.right).max(0.0),
            (h - bw.top - bw.bottom).max(0.0),
        )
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
        let has_area = self.props.base.hit_inverse(self.id)?.is_some();
        let (x, y, width, height) = self.inner_clip_info();
        let (outer_width, outer_height) = self.props.base.get_size();
        let (authored_radius, radius_mode) = self
            .props
            .effective_border_radius(outer_width, outer_height);
        let outer_radius = resolved_border_radius(
            authored_radius,
            radius_mode,
            self.props.base.width,
            self.props.base.height,
        )?;
        let border_radius = resolved_border_radius(
            inner_border_radius(outer_radius, self.props.border_widths),
            super::BorderRadiusMode::Fixed,
            width,
            height,
        )?;
        let scale = self.props.base.projection_scale();
        let corners = if scale == [1.0, 1.0] {
            super::corners::Corners::new(border_radius, scale, f64::from(width), f64::from(height))?
        } else {
            super::corners::Corners::new(
                outer_radius,
                scale,
                f64::from(outer_width),
                f64::from(outer_height),
            )?
            .inset(self.props.border_widths)
        };
        Ok(ClipRegion {
            region: SpatialRegion {
                x,
                y,
                width,
                height,
                transform: self.props.base.world_transform(),
                shape: if has_area {
                    Rc::new(super::corners::HitShape {
                        rect: crate::rendering::backend::kurbo::Rect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + width),
                            f64::from(y + height),
                        ),
                        corners,
                    })
                } else {
                    Rc::new(crate::interaction::hit_test::shape::Empty)
                },
            },
        })
    }
}

impl Rect {
    pub(crate) fn begin_clip_at_slot(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        slot: u32,
    ) -> crate::errors::Result<bool> {
        if !self.is_visible() {
            return Ok(false);
        }
        self.props.validate_geometry()?;
        if !self.props.base.has_presentation_area(self.id)? {
            return Ok(false);
        }
        let plan = self.props.base.paint_plan_in_scope(
            self.id,
            ctx.target_canvas.scale_factor(),
            ctx.pixel_snap_allowed(),
        )?;
        let (width, height) = plan.size(self.props.base.get_size());
        crate::elements::geometry::validate_size((width, height))?;
        let bw = super::fitted_border_widths(self.props.border_widths, plan);
        let (x, y) = (bw.left.max(0.0), bw.top.max(0.0));
        let (w, h) = (
            width - x - bw.right.max(0.0),
            height - y - bw.bottom.max(0.0),
        );
        let Some((x, y, w, h)) = (w > 0.0 && h > 0.0).then_some((x, y, w, h)) else {
            return Ok(false);
        };
        let (authored_radius, radius_mode) = self.props.effective_border_radius(width, height);
        let outer_radius = resolved_border_radius(authored_radius, radius_mode, width, height)?;
        let radius = resolved_border_radius(
            inner_border_radius(outer_radius, bw),
            super::BorderRadiusMode::Fixed,
            w,
            h,
        )?;
        let scale = self.props.base.projection_scale();
        let corners = if scale == [1.0, 1.0] {
            super::corners::Corners::new(radius, scale, f64::from(w), f64::from(h))?
        } else {
            super::corners::Corners::new(outer_radius, scale, f64::from(width), f64::from(height))?
                .inset(bw)
        };
        let corner_bits = corners.bits();
        let transform = ctx.transform_drag_preview_affine(plan.transform);
        let [a, b, c, d, e, f] = transform.as_coeffs();
        let revision = self.clip_revision.update([
            x.to_bits(),
            y.to_bits(),
            w.to_bits(),
            h.to_bits(),
            corner_bits[0],
            corner_bits[1],
            corner_bits[2],
            corner_bits[3],
            corner_bits[4],
            corner_bits[5],
            corner_bits[6],
            corner_bits[7],
            (a as f32).to_bits(),
            (b as f32).to_bits(),
            (c as f32).to_bits(),
            (d as f32).to_bits(),
            (e as f32).to_bits(),
            (f as f32).to_bits(),
        ]);
        let id = self.id.retained(slot);
        if corners.circular().is_none() {
            use crate::rendering::backend::{FillRule, RENDER_TOLERANCE, kurbo::Rect};
            let path = corners.path(Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + w),
                f64::from(y + h),
            ));
            if !ctx.begin_retained_layer(
                id,
                revision,
                RetainedLayerDescriptor::ClipPath {
                    path: path.clone(),
                    transform,
                    rule: FillRule::NonZero,
                    tolerance: RENDER_TOLERANCE,
                },
            )? {
                ctx.target_canvas.push_clip_layer(
                    path,
                    transform,
                    FillRule::NonZero,
                    RENDER_TOLERANCE,
                );
            }
            return Ok(true);
        }
        let radius = corners.circular().expect("circular corner branch");
        let sdf = Sdf::Rect(SdfRect {
            start: Point::new(x as f64, y as f64),
            end: Point::new((x + w) as f64, (y + h) as f64),
            radius: tileink_radius(radius),
        });
        if !ctx.begin_retained_layer(
            id,
            revision,
            RetainedLayerDescriptor::ClipSdf { sdf, transform },
        )? && !ctx
            .target_canvas
            .push_clip_sdf_layer_transformed(sdf, transform)
        {
            return Err(crate::errors::AppError::InvalidTransform { id: self.id });
        }
        Ok(true)
    }

    pub(crate) fn end_clip_at_slot(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        slot: u32,
    ) -> crate::errors::Result<()> {
        if !ctx.end_retained_layer(self.id.retained(slot))? {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }
}
