mod geometry;
use crate::build::{Recording, RecordingResultExt, RecordingStop};
use geometry::{callout_contains, callout_sdf, callout_stroke};
use std::rc::Rc;

use crate::{
    Color,
    build::{BuildContext, Clippable, Opacitable, RenderCtx, SceneInfo, Widget},
    elements::{
        base::ElementBase, rect::shadow::shadow_paint,
        retained_layer_revision::RetainedLayerRevision, scene_cache::CachedScene,
    },
    hit_test::result::HitTestEntry,
    ids::ElementId,
    interaction::{
        hit_test::shape::Shape as HitTestShape,
        spatial_index::{ClipRegion, Region as SpatialRegion},
    },
    layout::{layout::StyleExt, layout_style::Style},
    rendering::backend::{
        Canvas, RetainedLayerDescriptor, Sdf, SdfCallout, SdfCalloutSide, ShadowOptions,
        kurbo::{Affine, Point},
    },
    scene::scene_ctx::SceneCtx,
    utils::{
        brush::{Brush, sync_image_brush, to_tileink_brush},
        flags::flag::Flag,
        scene::update_scene,
        state::{handle_arg, handle_cell_arg},
    },
    var::{VarArg, VarCellArg, Variable, VariableCell},
};

/// Edge from which a callout tail points outward.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CalloutSide {
    Top,
    Right,
    #[default]
    Bottom,
    Left,
}

impl CalloutSide {
    fn sdf(self) -> SdfCalloutSide {
        match self {
            Self::Top => SdfCalloutSide::Top,
            Self::Right => SdfCalloutSide::Right,
            Self::Bottom => SdfCalloutSide::Bottom,
            Self::Left => SdfCalloutSide::Left,
        }
    }

    fn is_vertical(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// Tail geometry authored in logical pixels.
///
/// `offset` is the tail center measured from the leading edge of the body. The renderer clamps it
/// away from rounded corners by two logical pixels. Use [`Self::hidden`] to keep the rounded body
/// while removing the tail from paint and hit testing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalloutTail {
    pub visible: bool,
    pub side: CalloutSide,
    pub offset: f32,
    pub width: f32,
    pub length: f32,
    pub radius: f32,
}

impl CalloutTail {
    fn validate(self) -> anyhow::Result<()> {
        use super::geometry::{finite, non_negative};
        finite(self.offset, "Callout.tail.offset")?;
        non_negative(self.width, "Callout.tail.width")?;
        non_negative(self.length, "Callout.tail.length")?;
        non_negative(self.radius, "Callout.tail.radius")?;
        Ok(())
    }

    pub const fn new(side: CalloutSide, offset: f32, width: f32, length: f32, radius: f32) -> Self {
        Self {
            visible: true,
            side,
            offset,
            width,
            length,
            radius,
        }
    }

    pub const fn hidden() -> Self {
        Self {
            visible: false,
            side: CalloutSide::Bottom,
            offset: 0.0,
            width: 0.0,
            length: 0.0,
            radius: 0.0,
        }
    }

    pub const fn with_visibility(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

impl Default for CalloutTail {
    fn default() -> Self {
        Self::hidden()
    }
}

/// Soft shadow applied to the complete callout silhouette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalloutShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    /// Exponential falloff distance. Four falloff lengths contain over 98% of the visible shadow.
    pub expand: f32,
    pub strength: f32,
}

impl CalloutShadow {
    pub fn new(offset_x: f32, offset_y: f32, expand: f32) -> Self {
        Self {
            offset_x,
            offset_y,
            expand,
            strength: 1.0,
        }
    }

    pub fn strength(mut self, strength: f32) -> Self {
        self.strength = strength;
        self
    }
}

struct CalloutProps {
    color: Variable<Brush>,
    border_color: Variable<Brush>,
    shadow_color: Variable<Brush>,
    body_radius: VariableCell<f32>,
    border_width: VariableCell<f32>,
    tail: VariableCell<CalloutTail>,
    opacity: VariableCell<f32>,
    shadow: Option<CalloutShadow>,
    base: ElementBase,
}

impl CalloutProps {
    fn validate_geometry(&self) -> anyhow::Result<()> {
        use super::geometry::{finite, non_negative};
        non_negative(self.body_radius.get(), "Callout.body_radius")?;
        non_negative(self.border_width.get(), "Callout.border_width")?;
        finite(self.opacity.get(), "Callout.opacity")?;
        self.tail.get().validate()?;
        if let Some(shadow) = self.shadow {
            finite(shadow.offset_x, "Callout.shadow.offset_x")?;
            finite(shadow.offset_y, "Callout.shadow.offset_y")?;
            finite(shadow.strength, "Callout.shadow.strength")?;
            non_negative(shadow.expand, "Callout.shadow.expand")?;
        }
        Ok(())
    }
}

impl Default for CalloutProps {
    fn default() -> Self {
        Self {
            color: Brush::Solid(Color::default()).into(),
            border_color: Brush::Solid(Color::TRANSPARENT).into(),
            shadow_color: Brush::Solid(Color::TRANSPARENT).into(),
            body_radius: 0.0.into(),
            border_width: 0.0.into(),
            tail: CalloutTail::default().into(),
            opacity: 1.0.into(),
            shadow: None,
            base: ElementBase::default(),
        }
    }
}

/// GPU SDF-backed callout surface with one unified rounded body and optional directional tail.
#[derive(macros::WidgetTrace)]
pub struct Callout {
    id: ElementId,
    style: Style,
    props: CalloutProps,
    cached_scene: CachedScene,
    clip_revision: RetainedLayerRevision<17>,
    opacity_revision: RetainedLayerRevision<1>,
}

impl Callout {
    const COLOR_DIRTY: Flag = Flag::new(0);
    const SHAPE_DIRTY: Flag = Flag::new(1);
    const BORDER_DIRTY: Flag = Flag::new(2);
    const SHADOW_DIRTY: Flag = Flag::new(3);
    const OPACITY_DIRTY: Flag = Flag::new(4);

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

    pub fn body_radius<'a>(&mut self, radius: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.body_radius,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHAPE_DIRTY,
            radius,
        );
        self
    }

    pub fn tail<'a>(&mut self, tail: impl Into<VarCellArg<'a, CalloutTail>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.tail,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHAPE_DIRTY,
            tail,
        );
        self
    }

    /// Applies an element-local affine after the Taffy layout translation.
    pub fn translate<'a>(&mut self, transform: impl Into<VarCellArg<'a, Affine>>) -> &mut Self {
        self.props
            .base
            .set_transform(self.id(), Self::POSITION_DIRTY, transform);
        self
    }

    /// Opacity of this callout and its component children.
    pub fn opacity<'a>(&mut self, opacity: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.opacity,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::OPACITY_DIRTY,
            opacity,
        );
        self
    }

    pub fn border<'a>(
        &mut self,
        width: impl Into<VarCellArg<'a, f32>>,
        color: impl Into<VarArg<'a, Brush>>,
    ) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.border_width,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::BORDER_DIRTY,
            width,
        );
        handle_arg(
            self.id(),
            &mut self.props.border_color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::BORDER_DIRTY,
            color,
        );
        self
    }

    pub fn shadow<'a>(
        &mut self,
        shadow: CalloutShadow,
        color: impl Into<VarArg<'a, Brush>>,
    ) -> &mut Self {
        self.props.shadow = Some(shadow);
        handle_arg(
            self.id(),
            &mut self.props.shadow_color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHADOW_DIRTY,
            color,
        );
        self.props.base.add_dirty(Self::SHADOW_DIRTY);
        self
    }

    pub fn clear_shadow(&mut self) -> &mut Self {
        self.props.shadow = None;
        self.props.base.add_dirty(Self::SHADOW_DIRTY);
        self
    }
}

impl StyleExt for Callout {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Callout {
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
            let mut props = CalloutProps::default();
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
                clip_revision: RetainedLayerRevision::new(),
                opacity_revision: RetainedLayerRevision::new(),
            }))
        })
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        self.props.validate_geometry()?;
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
                    widget: "Callout",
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
            || self
                .props
                .base
                .is_dirty(Self::COLOR_DIRTY | Self::BORDER_DIRTY | Self::SHADOW_DIRTY)
        {
            sync_image_brush(ctx.renderer, &self.props.color.get()).recording()?;
            sync_image_brush(ctx.renderer, &self.props.border_color.get()).recording()?;
            sync_image_brush(ctx.renderer, &self.props.shadow_color.get()).recording()?;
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
            || self.props.base.is_dirty(
                Self::COLOR_DIRTY | Self::SHAPE_DIRTY | Self::BORDER_DIRTY | Self::SHADOW_DIRTY,
            );
        if rebuild {
            let (width, height) = plan.size(self.props.base.get_size());
            self.props.validate_geometry().recording()?;
            let border_width = plan.extent(self.props.border_width.get());
            let callout = callout_sdf(
                width,
                height,
                self.props.body_radius.get(),
                border_width * 0.5,
                self.props.tail.get(),
            )
            .recording()?;
            let color = self.props.color.get();
            let border_color = self.props.border_color.get();
            let shadow_color = self.props.shadow_color.get();
            let shadow = self.props.shadow;
            self.cached_scene
                .rebuild_with_size(
                    width,
                    height,
                    ctx.target_canvas.scale_factor(),
                    |scene: &mut Canvas| {
                        let Some(callout) = callout else {
                            return Ok(());
                        };
                        if let Some(shadow) = shadow
                            && let Some((strength, brush)) = shadow_paint(
                                &shadow_color,
                                shadow.strength,
                                0.0,
                                0.0,
                                width,
                                height,
                            )?
                        {
                            scene.push_callout_shadow(
                                callout,
                                ShadowOptions::new(
                                    shadow.offset_x,
                                    shadow.offset_y,
                                    shadow.expand,
                                    strength,
                                ),
                                brush,
                            );
                        }
                        scene.push_callout(
                            callout,
                            to_tileink_brush(&color, 0.0, 0.0, width, height)?,
                        );
                        if border_width > 0.0 {
                            scene.push_callout_stroke(
                                callout_stroke(callout, border_width),
                                to_tileink_brush(&border_color, 0.0, 0.0, width, height)?,
                            );
                        }
                        Ok(())
                    },
                )
                .recording()?;
            self.props
                .base
                .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
            self.props.base.remove_dirty(
                Self::COLOR_DIRTY | Self::SHAPE_DIRTY | Self::BORDER_DIRTY | Self::SHADOW_DIRTY,
            );
        }

        self.cached_scene
            .prepared(ctx.target_canvas.scale_factor())
            .recording()?
            .append_to_transform(ctx, self.id(), plan.transform)
            .recording()?;
        self.props.base.remove_dirty(Self::OPACITY_DIRTY);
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
        self.props.validate_geometry()?;
        let (width, height) = self.props.base.get_size();
        let callout = callout_sdf(
            width,
            height,
            self.props.body_radius.get(),
            0.0,
            self.props.tail.get(),
        )?;
        let Some(inverse) = self.props.base.hit_inverse(self.id())? else {
            return Ok(false);
        };
        let local = inverse * Point::new(pos.0 as f64, pos.1 as f64);
        Ok(callout.is_some_and(|callout| callout_contains(callout, local)))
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

impl Opacitable for Callout {
    fn begin_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool> {
        if !self.is_visible() {
            return Ok(false);
        }
        self.props.validate_geometry()?;
        let opacity = self.props.opacity.get().clamp(0.0, 1.0);
        let revision = self.opacity_revision.update([opacity.to_bits()]);
        // Preserve one group identity while alpha changes. Its paint bounds include
        // overflowing cached descendants; the Callout layout never implies a clip.
        if !ctx.begin_retained_layer(
            self.id.retained(3),
            revision,
            RetainedLayerDescriptor::OpacityGroup { opacity },
        )? {
            ctx.target_canvas.push_opacity_group(opacity);
        }
        Ok(true)
    }

    fn end_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        if !ctx.end_retained_layer(self.id.retained(3))? {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct CalloutClipShape {
    callout: Option<SdfCallout>,
}

impl HitTestShape for CalloutClipShape {
    fn contains_point(&self, x: f32, y: f32) -> bool {
        self.callout
            .is_some_and(|callout| callout_contains(callout, Point::new(x.into(), y.into())))
    }
}

impl Callout {
    fn clip_callout(&self) -> anyhow::Result<Option<SdfCallout>> {
        self.props.validate_geometry()?;
        let (width, height) = self.props.base.get_size();
        callout_sdf(
            width,
            height,
            self.props.body_radius.get(),
            self.props.border_width.get(),
            self.props.tail.get(),
        )
    }
}

impl Clippable for Callout {
    fn begin_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool> {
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
        let Some(callout) = callout_sdf(
            width,
            height,
            self.props.body_radius.get(),
            plan.extent(self.props.border_width.get()),
            self.props.tail.get(),
        )?
        else {
            return Ok(false);
        };
        let transform = ctx.transform_drag_preview_affine(plan.transform);
        let [a, b, c, d, e, f] = transform.as_coeffs();
        let tail = callout.tail;
        let revision = self.clip_revision.update([
            (callout.start.x as f32).to_bits(),
            (callout.start.y as f32).to_bits(),
            (callout.end.x as f32).to_bits(),
            (callout.end.y as f32).to_bits(),
            callout.body_radius.to_bits(),
            u32::from(tail.visible),
            tail.side as u32,
            tail.offset.to_bits(),
            tail.width.to_bits(),
            tail.length.to_bits(),
            tail.radius.to_bits(),
            (a as f32).to_bits(),
            (b as f32).to_bits(),
            (c as f32).to_bits(),
            (d as f32).to_bits(),
            (e as f32).to_bits(),
            (f as f32).to_bits(),
        ]);
        let id = self.id.retained(2);
        let sdf = Sdf::Callout(callout);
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

    fn end_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        if !ctx.end_retained_layer(self.id.retained(2))? {
            ctx.target_canvas.pop_layer();
        }
        Ok(())
    }

    fn get_clip_region(&self) -> crate::errors::Result<ClipRegion> {
        let has_area = self.props.base.hit_inverse(self.id)?.is_some();
        let callout = self.clip_callout()?;
        let (width, height) = self.props.base.get_size();
        Ok(ClipRegion {
            region: SpatialRegion {
                x: 0.0,
                y: 0.0,
                width,
                height,
                transform: self.props.base.world_transform(),
                shape: if has_area {
                    Rc::new(CalloutClipShape { callout })
                } else {
                    Rc::new(crate::interaction::hit_test::shape::Empty)
                },
            },
        })
    }
}

#[cfg(test)]
mod tests;
