use crate::build::{Recording, RecordingResultExt, RecordingStop};
use crate::elements::geometry::rounded_triangle_contains;
use std::rc::Rc;

use crate::{
    Color,
    build::{BuildContext, RenderCtx, SceneInfo, Widget},
    elements::{base::ElementBase, scene_cache::CachedScene},
    hit_test::result::HitTestEntry,
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{layout::StyleExt, layout_style::Style},
    rendering::backend::{Canvas, SdfTriangle, kurbo::Point},
    scene::scene_ctx::SceneCtx,
    utils::{
        brush::{Brush, sync_image_brush, to_tileink_brush},
        flags::flag::Flag,
        scene::update_scene,
        state::{handle_arg, handle_cell_arg},
    },
    var::{VarArg, VarCellArg, Variable, VariableCell},
};

/// Direction of the triangle tip inside its layout box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TriangleDirection {
    /// Tip points toward negative Y.
    Up,
    /// Tip points toward positive X.
    #[default]
    Right,
    /// Tip points toward positive Y.
    Down,
    /// Tip points toward negative X.
    Left,
}

struct TriangleProps {
    color: Variable<Brush>,
    direction: VariableCell<TriangleDirection>,
    corner_radius: VariableCell<f32>,
    base: ElementBase,
}

impl Default for TriangleProps {
    fn default() -> Self {
        Self {
            color: Brush::Solid(Color::default()).into(),
            direction: TriangleDirection::default().into(),
            corner_radius: 0.0.into(),
            base: ElementBase::default(),
        }
    }
}

/// GPU SDF-backed filled triangle with an optional uniform rounded corner radius.
#[derive(macros::WidgetTrace)]
pub struct Triangle {
    id: ElementId,
    style: Style,
    props: TriangleProps,
    cached_scene: CachedScene,
}
impl Triangle {
    const COLOR_DIRTY: Flag = Flag::new(0);
    const SHAPE_DIRTY: Flag = Flag::new(1);
    /// Fill color or theme token.
    pub fn color<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.props.color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::COLOR_DIRTY,
            brush,
        );
        self
    }
    /// Direction of the triangle tip.
    pub fn direction<'a>(
        &mut self,
        direction: impl Into<VarCellArg<'a, TriangleDirection>>,
    ) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.direction,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHAPE_DIRTY,
            direction,
        );
        self
    }
    /// Uniform corner radius.
    pub fn corner_radius<'a>(&mut self, radius: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.corner_radius,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHAPE_DIRTY,
            radius,
        );
        self
    }
}

impl StyleExt for Triangle {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Triangle {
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

    fn build(ctx: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        ctx.construct(|ctx| {
            let mut props = TriangleProps::default();
            props.base.set_redraw_signal(Rc::clone(ctx.redraw_signal));
            props.base.add_common_dirty(Self::UNINITIALIZED);
            props.base.pixel_snap =
                super::pixel_snap::PixelSnapPolicy::Static(ctx.scene.pixel_align);
            let style = Style::default();
            let id = ctx.tree.new_leaf(style.clone())?;
            Ok(Box::new(Self {
                id,
                style,
                props,
                cached_scene: CachedScene::new(ctx.scale_factor),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        super::geometry::non_negative(self.props.corner_radius.get(), "Triangle.corner_radius")?;
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            ctx.tree.set_widget_style(self.id(), &self.style)?;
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
                    widget: "Triangle",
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
        let rebuild = !self
            .cached_scene
            .is_ready_for(ctx.target_canvas.scale_factor())
            || self
                .props
                .base
                .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY)
            || self
                .props
                .base
                .is_dirty(Self::COLOR_DIRTY | Self::SHAPE_DIRTY);
        if rebuild {
            let (width, height) = plan.size(self.props.base.get_size());
            let triangle = triangle_sdf(
                width,
                height,
                self.props.direction.get(),
                self.props.corner_radius.get(),
            )
            .recording()?;
            let brush = self.props.color.get();
            let painted_triangle = triangle
                .map(|triangle| {
                    to_tileink_brush(&brush, 0.0, 0.0, width, height).map(|brush| (triangle, brush))
                })
                .transpose()
                .recording()?;
            self.cached_scene
                .rebuild(
                    width,
                    height,
                    ctx.target_canvas.scale_factor(),
                    |scene: &mut Canvas| {
                        if let Some((triangle, brush)) = painted_triangle {
                            scene.push_triangle(triangle, brush);
                        }
                    },
                )
                .recording()?;
            self.props
                .base
                .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            self.props
                .base
                .remove_dirty(Self::COLOR_DIRTY | Self::SHAPE_DIRTY);
        }

        self.cached_scene
            .prepared(ctx.target_canvas.scale_factor())
            .recording()?
            .append_to_transform(ctx, self.id(), plan.transform)
            .recording()?;
        Recording::Continue(())
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        ctx.remove(self.id())?;
        Ok(())
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        ctx.remove_events(self.id())?;
        Ok(())
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        ctx.remove_animations(self.id())?;
        Ok(())
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        let (width, height) = self.props.base.get_size();
        let triangle = triangle_sdf(
            width,
            height,
            self.props.direction.get(),
            self.props.corner_radius.get(),
        )?;
        let Some(inverse) = self.props.base.hit_inverse(self.id())? else {
            return Ok(false);
        };
        let local = inverse * Point::new(pos.0 as f64, pos.1 as f64);
        Ok(triangle.is_some_and(|triangle| rounded_triangle_contains(triangle, local)))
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
        if !self.contains_point(pos)?
            || clip_region.is_some_and(|clip| !clip.region.contains_point(pos.0, pos.1))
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
        Ok(true)
    }
}

fn triangle_sdf(
    width: f32,
    height: f32,
    direction: TriangleDirection,
    corner_radius: f32,
) -> anyhow::Result<Option<SdfTriangle>> {
    let corner_radius = super::geometry::non_negative(corner_radius, "Triangle.corner_radius")?;
    super::geometry::validate_size((width, height))?;
    if width == 0.0 || height == 0.0 {
        return Ok(None);
    }
    // The tileink primitive expands the source triangle by the rounding radius. Inset the source
    // vertices so the painted shape remains inside the element's declared layout box.
    let radius = corner_radius.min(width.min(height) * 0.25);
    let left = f64::from(radius);
    let top = f64::from(radius);
    let right = f64::from(width - radius);
    let bottom = f64::from(height - radius);
    let center_x = f64::from(width * 0.5);
    let center_y = f64::from(height * 0.5);
    let (a, b, c) = match direction {
        TriangleDirection::Up => (
            Point::new(center_x, top),
            Point::new(right, bottom),
            Point::new(left, bottom),
        ),
        TriangleDirection::Right => (
            Point::new(left, top),
            Point::new(right, center_y),
            Point::new(left, bottom),
        ),
        TriangleDirection::Down => (
            Point::new(left, top),
            Point::new(right, top),
            Point::new(center_x, bottom),
        ),
        TriangleDirection::Left => (
            Point::new(right, top),
            Point::new(right, bottom),
            Point::new(left, center_y),
        ),
    };
    Ok(Some(SdfTriangle::new(a, b, c, radius)))
}

#[cfg(test)]
mod tests;
