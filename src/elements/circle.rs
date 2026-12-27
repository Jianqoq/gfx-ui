use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::rc::Rc;

use crate::build::{BuildContext, SceneInfo, Widget};
use crate::core::id::ElementId;
use crate::elements::scene_cache::CachedScene;
use crate::hit_test::result::HitTestEntry;
use crate::interaction::spatial_index::ClipRegion;
use crate::layout::layout::StyleExt;
use crate::layout::layout_style::Style;
use crate::rendering::backend::{
    SdfArc, SdfLineCap,
    kurbo::{Affine, Circle as KurboCircle, Point, Stroke},
};
use crate::scene::scene_ctx::SceneCtx;
use crate::utils::brush::{Brush, sync_image_brush, to_tileink_brush};
use crate::utils::flags::flag::Flag;
use crate::utils::scene::update_scene;
use crate::utils::state::{handle_arg, handle_cell_arg};
use crate::var::{VarArg, VarCellArg, Variable, VariableCell};
use crate::{Color, core::RenderCtx, elements::base::ElementBase};

const FULL_SWEEP_EPSILON: f32 = 1.0e-4;

#[inline]
fn circle_sdf_radius(props: &CircleProps, width: f32, height: f32) -> anyhow::Result<f32> {
    props.validate_geometry()?;
    super::geometry::validate_size((width, height))?;
    Ok(props.radius.get().unwrap_or(width.min(height) * 0.5))
}

#[inline]
fn is_full_sweep(sweep_angle: f32) -> bool {
    sweep_angle.abs() >= std::f32::consts::TAU - FULL_SWEEP_EPSILON
}

impl Circle {
    const COLOR_DIRTY: Flag = Flag::new(0);
    const BORDER_DIRTY: Flag = Flag::new(1);
    const START_ANGLE_DIRTY: Flag = Flag::new(2);
    const END_ANGLE_DIRTY: Flag = Flag::new(3);
}

pub(crate) struct CircleProps {
    color: Variable<Brush>,
    stroke_width: VariableCell<f32>,
    base: ElementBase,
    radius: VariableCell<Option<f32>>,
    start_angle: VariableCell<f32>,
    sweep_angle: VariableCell<f32>,
}

impl Default for CircleProps {
    fn default() -> Self {
        Self {
            color: Brush::Solid(Color::default()).into(),
            stroke_width: 1.0.into(),
            base: ElementBase::default(),
            radius: None.into(),
            start_angle: 0.0.into(),
            sweep_angle: std::f32::consts::TAU.into(),
        }
    }
}

impl CircleProps {
    fn validate_geometry(&self) -> anyhow::Result<()> {
        use super::geometry::{finite, non_negative};
        if let Some(radius) = self.radius.get() {
            non_negative(radius, "Circle.radius")?;
        }
        non_negative(self.stroke_width.get(), "Circle.stroke_width")?;
        finite(self.start_angle.get(), "Circle.start_angle")?;
        finite(self.sweep_angle.get(), "Circle.sweep_angle")?;
        Ok(())
    }
}
impl Circle {
    pub fn arc_color<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.props.color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Circle::COLOR_DIRTY,
            brush,
        );
        self
    }
    /// Arc color or theme token.
    pub fn color<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        self.arc_color(brush)
    }

    pub fn border_width<'a>(&mut self, width: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        self.stroke_width(width);
        self
    }
    /// Arc stroke width.
    pub fn stroke_width<'a>(&mut self, width: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.stroke_width,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Circle::BORDER_DIRTY,
            width,
        );
        self
    }
    /// Arc start angle in radians.
    pub fn start_angle<'a>(&mut self, angle: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.start_angle,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Circle::START_ANGLE_DIRTY,
            angle,
        );
        self
    }
    /// Signed arc sweep angle in radians.
    pub fn sweep_angle<'a>(&mut self, angle: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.sweep_angle,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Circle::END_ANGLE_DIRTY,
            angle,
        );
        self
    }

    pub fn arc_span(&mut self, start: f32, sweep: f32) -> &mut Self {
        self.start_angle(start);
        self.sweep_angle(sweep);
        self
    }

    pub fn arc_angles(&mut self, start: f32, end: f32) -> &mut Self {
        self.arc_span(start, end - start);
        self
    }

    /// Circular radius. `None` fits the disc to half the shortest layout side.
    pub fn radius<'a>(&mut self, radius: impl Into<VarCellArg<'a, Option<f32>>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.radius,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Circle::BORDER_DIRTY,
            radius,
        );
        self
    }

    pub fn translate<'a>(&mut self, transform: impl Into<VarCellArg<'a, Affine>>) -> &mut Self {
        self.props
            .base
            .set_transform(self.id(), Circle::POSITION_DIRTY, transform);
        self
    }
}

/// GPU SDF-backed circular arc. Rotation is authored through the start angle or local transform.
#[derive(macros::WidgetTrace)]
pub struct Circle {
    id: ElementId,
    style: Style,
    props: CircleProps,
    cached_scene: CachedScene,
}

impl StyleExt for Circle {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Circle {
    fn root(&self) -> &impl Widget {
        self
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self
    }

    fn id(&self) -> ElementId {
        self.id
    }

    fn get_base(&self) -> &ElementBase {
        &self.props.base
    }

    fn get_base_mut(&mut self) -> &mut ElementBase {
        &mut self.props.base
    }

    fn build(build_context: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let mut props = CircleProps::default();
            props
                .base
                .set_redraw_signal(Rc::clone(build_context.redraw_signal));
            props.base.add_common_dirty(Self::UNINITIALIZED);
            props.base.pixel_snap =
                super::pixel_snap::PixelSnapPolicy::Static(build_context.scene.pixel_align);
            let style = Style::default();
            let id = build_context.tree.new_leaf(style.clone())?;
            Ok(Box::new(Circle {
                props,
                id,
                style,
                cached_scene: CachedScene::new(build_context.scale_factor),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        build_context: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        self.props.validate_geometry()?;
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            build_context
                .tree
                .set_widget_style(self.id(), &self.style)?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        let info = update_scene(ctx, self)?;
        super::geometry::validate_size(self.props.base.get_size())?;
        Ok(info)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY) {
            return Recording::Break(RecordingStop::Retry(
                crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                    widget: "Circle",
                    id: self.id(),
                },
            ));
        }
        if !self.is_visible()
            || !self
                .get_base()
                .has_presentation_area(self.id())
                .recording()?
        {
            return Recording::Continue(());
        }
        if ctx.renderer_resources_are_fresh()
            || self.props.base.is_common_dirty(Self::UNINITIALIZED)
            || self.props.base.is_dirty(Self::COLOR_DIRTY)
        {
            sync_image_brush(ctx.renderer, &self.props.color.get()).recording()?;
        }

        let plan = self
            .props
            .base
            .paint_plan_in_scope(
                self.id(),
                ctx.target_canvas.scale_factor(),
                ctx.pixel_snap_allowed(),
            )
            .recording()?;
        self.cached_scene
            .set_pixel_geometry(plan.grid, plan.size(self.props.base.get_size()));
        let needs_rebuild = !self
            .cached_scene
            .is_ready_for(ctx.target_canvas.scale_factor())
            || self
                .props
                .base
                .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY)
            || self.props.base.is_dirty(
                Self::COLOR_DIRTY
                    | Self::BORDER_DIRTY
                    | Self::START_ANGLE_DIRTY
                    | Self::END_ANGLE_DIRTY,
            );

        if needs_rebuild {
            let (w, h) = plan.size(self.props.base.get_size());
            let radius = circle_sdf_radius(&self.props, w, h).recording()?;
            let stroke_width = plan.extent(self.props.stroke_width.get());
            let brush = self.props.color.get();
            let start_angle = self.props.start_angle.get();
            let sweep_angle = self.props.sweep_angle.get();
            let paint = if stroke_width <= 0.0 || radius <= 0.0 || sweep_angle.abs() <= f32::EPSILON
            {
                None
            } else {
                Some(to_tileink_brush(&brush, 0.0, 0.0, w, h).recording()?)
            };

            self.cached_scene
                .rebuild(w, h, ctx.target_canvas.scale_factor(), |scene| {
                    let Some(brush) = paint else {
                        return;
                    };
                    let center = Point::new(w as f64 * 0.5, h as f64 * 0.5);
                    if is_full_sweep(sweep_angle) {
                        scene.push_circle_stroke(
                            KurboCircle::new(center, radius as f64),
                            Stroke::new(stroke_width as f64),
                            brush,
                        );
                    } else {
                        scene.push_sdf_arc(
                            SdfArc::new(
                                center,
                                radius,
                                start_angle,
                                sweep_angle,
                                stroke_width,
                                SdfLineCap::Butt,
                            ),
                            brush,
                        );
                    }
                })
                .recording()?;
            self.props
                .base
                .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            self.props.base.remove_dirty(
                Self::COLOR_DIRTY
                    | Self::BORDER_DIRTY
                    | Self::START_ANGLE_DIRTY
                    | Self::END_ANGLE_DIRTY,
            );
        }

        self.cached_scene
            .prepared(ctx.target_canvas.scale_factor())
            .recording()?
            .append_to_transform(ctx, self.id(), plan.transform)
            .recording()?;
        Recording::Continue(())
    }

    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove(self.id)?;
        Ok(())
    }

    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_events(self.id())?;
        Ok(())
    }

    fn drop_animations(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        build_context.remove_animations(self.id())?;
        Ok(())
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        let (width, height) = self.props.base.get_size();
        let radius = circle_sdf_radius(&self.props, width, height)?;
        let Some(inverse) = self.props.base.hit_inverse(self.id())? else {
            return Ok(false);
        };
        let local = inverse * Point::new(pos.0 as f64, pos.1 as f64);
        if radius <= 0.0 {
            return Ok(false);
        }
        // Finite f32 radii can overflow or underflow when squared, making corners count as
        // hits. Keep this predicate in f64, matching the inverse projection's coordinate domain.
        let dx = local.x - f64::from(width) * 0.5;
        let dy = local.y - f64::from(height) * 0.5;
        Ok(dx * dx + dy * dy <= f64::from(radius).powi(2))
    }

    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if !self.can_target_pointer(result) {
            return Ok(false);
        }
        if self.contains_point(pos)? {
            if let Some(clip_region) = clip_region
                && !clip_region.region.contains_point(pos.0, pos.1)
            {
                return Ok(false);
            }
            result.add_for_input(
                HitTestEntry {
                    target: self.id(),
                    position: pos,
                    cursor: self.props.base.get_cursor(),
                },
                self.get_base().is_enabled(),
            );
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
