use crate::build::{Recording, RecordingResultExt, RecordingStop};
use std::rc::Rc;

use crate::{
    Color,
    build::{BuildContext, RenderCtx, SceneInfo, Widget},
    elements::{base::ElementBase, scene_cache::CachedScene},
    hit_test::result::HitTestEntry,
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::{layout::StyleExt, layout_style::Style},
    rendering::backend::{Canvas, kurbo::Rect as KurboRect},
    scene::scene_ctx::SceneCtx,
    utils::{
        brush::{Brush, sync_image_brush, to_tileink_brush},
        flags::flag::Flag,
        scene::update_scene,
        state::{handle_arg, handle_cell_arg},
    },
    var::{VarArg, VarCellArg, Variable, VariableCell},
};

const DEFAULT_CELL_SIZE: f32 = 8.0;

struct CheckerboardProps {
    first: Variable<Brush>,
    second: Variable<Brush>,
    cell_size: VariableCell<f32>,
    base: ElementBase,
}

impl Default for CheckerboardProps {
    fn default() -> Self {
        Self {
            first: Brush::Solid(Color::rgb(194, 194, 194)).into(),
            second: Brush::Solid(Color::WHITE).into(),
            cell_size: DEFAULT_CELL_SIZE.into(),
            base: ElementBase::default(),
        }
    }
}

/// Two-color checkerboard rendered by Tileink's constant-draw analytic SDF path.
#[derive(macros::WidgetTrace)]
pub struct Checkerboard {
    id: ElementId,
    style: Style,
    props: CheckerboardProps,
    cached_scene: CachedScene,
}

impl Checkerboard {
    const COLOR_DIRTY: Flag = Flag::new(0);
    const CELL_SIZE_DIRTY: Flag = Flag::new(1);

    /// Sets the brush painted into the top-left and matching alternating cells.
    pub fn first<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.props.first,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::COLOR_DIRTY,
            brush,
        );
        self
    }

    /// Sets the brush painted into the opposite cell parity.
    pub fn second<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        handle_arg(
            self.id(),
            &mut self.props.second,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::COLOR_DIRTY,
            brush,
        );
        self
    }

    /// Sets both alternating brushes.
    pub fn colors<'a>(
        &mut self,
        first: impl Into<VarArg<'a, Brush>>,
        second: impl Into<VarArg<'a, Brush>>,
    ) -> &mut Self {
        self.first(first).second(second)
    }

    /// Sets the logical-pixel width and height of each square cell.
    ///
    /// Non-finite or non-positive reactive values are reported through the render error boundary;
    /// the default applies only when no cell size was authored.
    pub fn cell_size<'a>(&mut self, size: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.cell_size,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::CELL_SIZE_DIRTY,
            size,
        );
        self
    }
}

impl StyleExt for Checkerboard {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Checkerboard {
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
            let mut props = CheckerboardProps::default();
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
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            ctx.tree.set_widget_style(self.id(), &self.style)?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        update_scene(ctx, self)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY) {
            return Recording::Break(RecordingStop::Retry(
                crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                    widget: "Checkerboard",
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
            sync_image_brush(ctx.renderer, &self.props.first.get()).recording()?;
            sync_image_brush(ctx.renderer, &self.props.second.get()).recording()?;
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
                .is_dirty(Self::COLOR_DIRTY | Self::CELL_SIZE_DIRTY);
        if rebuild {
            let (width, height) = plan.size(self.props.base.get_size());
            let first = self.props.first.get();
            let second = self.props.second.get();
            let cell_size =
                plan.extent(validated_cell_size(self.props.cell_size.get()).recording()?);
            let brushes = if width > 0.0 && height > 0.0 {
                Some((
                    to_tileink_brush(&first, 0.0, 0.0, width, height).recording()?,
                    to_tileink_brush(&second, 0.0, 0.0, width, height).recording()?,
                ))
            } else {
                None
            };
            self.cached_scene
                .rebuild(
                    width,
                    height,
                    ctx.target_canvas.scale_factor(),
                    |scene: &mut Canvas| {
                        if let Some((first, second)) = brushes {
                            scene.push_checkerboard(
                                KurboRect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                                cell_size,
                                first,
                                second,
                            );
                        }
                    },
                )
                .recording()?;
            self.props
                .base
                .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            self.props
                .base
                .remove_dirty(Self::COLOR_DIRTY | Self::CELL_SIZE_DIRTY);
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
        crate::elements::geometry::validate_size(self.props.base.get_size())?;
        let Some(inverse) = self.props.base.hit_inverse(self.id())? else {
            return Ok(false);
        };
        let local =
            inverse * crate::rendering::backend::kurbo::Point::new(pos.0.into(), pos.1.into());
        let (width, height) = self.props.base.get_size();
        Ok(width > 0.0
            && height > 0.0
            && (0.0..=f64::from(width)).contains(&local.x)
            && (0.0..=f64::from(height)).contains(&local.y))
    }

    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if !self.can_target_pointer(result)
            || !self.contains_point(pos)?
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

fn validated_cell_size(size: f32) -> crate::errors::Result<f32> {
    if !size.is_finite() || size <= 0.0 {
        return Err(anyhow::anyhow!("checkerboard cell size must be finite and positive").into());
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_reactive_cell_sizes_are_rejected_without_repairing_the_authored_value() {
        for size in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(validated_cell_size(size).is_err());
        }
        for size in [f32::MIN_POSITIVE, 5.0, DEFAULT_CELL_SIZE, f32::MAX] {
            assert_eq!(validated_cell_size(size).unwrap(), size);
        }
    }
}
