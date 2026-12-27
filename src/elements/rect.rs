mod backdrop;
mod border;
pub use border::BorderStyle;
mod background;
pub(crate) mod clip;
mod corners;
pub(crate) use corners::Corners;
mod outline;
mod ring;
use crate::build::{Recording, RecordingResultExt, RecordingStop};
pub use background::BackgroundClip;
pub use outline::RectOutlineLayer;
mod layout_layer;
mod liquid_glass;
mod opacity;
mod props;
pub(crate) mod shadow;
mod transition;

use std::rc::Rc;

use crate::build::SceneInfo;
use crate::core::event::BubbleFlags;
use crate::core::id::ElementId;
use crate::elements::base::ElementBase;
use crate::elements::retained_layer_revision::RetainedLayerRevision;
use crate::elements::scene_cache::CachedScene;
use crate::layout::layout::StyleExt;
use crate::layout::layout_style::Style;
use crate::layout::measure::{MeasureContext, project_natural_aspect};
use crate::rendering::backend::{
    Brush as TileinkBrush, Canvas, Radius, StrokeWidths,
    kurbo::{Affine, Point, Rect as KurboRect},
};
use crate::scene::scene_ctx::SceneCtx;
use crate::utils::brush::{Brush, sync_image_brush, to_tileink_brush};
use crate::utils::flags::flag::Flag;
use crate::utils::scene::update_scene;
use crate::utils::state::{handle_arg, handle_cell_arg};
use crate::var::{VarArg, VarCellArg};
use crate::{
    core::RenderCtx,
    elements::build::{BuildContext, Widget},
};

use super::pixel_snap::PixelSnapPlan;
pub use liquid_glass::LiquidGlass;
pub use props::{BorderRadius, BorderWidths, RectProps};
pub use shadow::{RectShadow, RectShadowKind, RectShadowLayer};

/// Coordinate grid used when pixel snapping is enabled on a rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RectPixelSnapGrid {
    /// Fit the presented rectangle to the target's physical pixels.
    #[default]
    Device,
    /// Fit the layout edges before presentation transforms and device scaling.
    Layout,
    /// Fit the layout edges first, then align the projected paint to backing pixels.
    LayoutThenDevice,
}

use liquid_glass::draw_liquid_glass;
use shadow::draw_rect_shadow;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BorderRadiusMode {
    #[default]
    Fixed,
    Pill,
}

#[derive(Clone, Default)]
pub(crate) struct DevtoolsRectStyleOverrides {
    opacity: Option<f32>,
    radius_top_left: Option<f32>,
    radius_top_right: Option<f32>,
    radius_bottom_right: Option<f32>,
    radius_bottom_left: Option<f32>,
}

impl DevtoolsRectStyleOverrides {
    fn has_radius(&self) -> bool {
        self.radius_top_left.is_some()
            || self.radius_top_right.is_some()
            || self.radius_bottom_right.is_some()
            || self.radius_bottom_left.is_some()
    }
}

/// Resolve one CSS-style corner silhouette for paint, effects, clipping and hit testing.
/// Adjacent corner sums constrain a shared scale; a lone corner may exceed half a side.
/// Pill geometry remains explicit and resolves to half the shortest side.
pub(crate) fn resolved_border_radius(
    authored: BorderRadius,
    mode: BorderRadiusMode,
    width: f32,
    height: f32,
) -> anyhow::Result<BorderRadius> {
    use super::geometry::non_negative;
    let width = f64::from(non_negative(width, "Rect.width")?);
    let height = f64::from(non_negative(height, "Rect.height")?);
    if mode == BorderRadiusMode::Pill {
        return Ok(BorderRadius::all((0.5 * width.min(height)) as f32));
    }
    let tl = f64::from(non_negative(authored.top_left, "Rect.radius.top_left")?);
    let tr = f64::from(non_negative(authored.top_right, "Rect.radius.top_right")?);
    let bl = f64::from(non_negative(
        authored.bottom_left,
        "Rect.radius.bottom_left",
    )?);
    let br = f64::from(non_negative(
        authored.bottom_right,
        "Rect.radius.bottom_right",
    )?);
    // Use f64 for sums and the shared ratio: valid f32 extremes must not overflow or
    // underflow before multiplication returns the fitted logical-pixel radii.
    let factor = [
        (tl + tr, width),
        (bl + br, width),
        (tl + bl, height),
        (tr + br, height),
    ]
    .into_iter()
    .fold(1.0_f64, |factor, (sum, extent)| {
        if sum > extent {
            factor.min(extent / sum)
        } else {
            factor
        }
    });
    Ok(BorderRadius {
        top_left: (tl * factor) as f32,
        top_right: (tr * factor) as f32,
        bottom_left: (bl * factor) as f32,
        bottom_right: (br * factor) as f32,
    })
}

struct RectGeometry {
    rect: KurboRect,
    corners: corners::Corners,
    border_widths: BorderWidths,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl RectGeometry {
    fn has_border(&self) -> bool {
        has_border_widths(self.border_widths)
    }
}

fn validate_border_widths(widths: BorderWidths) -> anyhow::Result<()> {
    for (value, property) in [
        (widths.top, "Rect.border.top"),
        (widths.bottom, "Rect.border.bottom"),
        (widths.left, "Rect.border.left"),
        (widths.right, "Rect.border.right"),
    ] {
        super::geometry::non_negative(value, property)?;
    }
    Ok(())
}

fn has_border_widths(widths: BorderWidths) -> bool {
    widths.left > 0.0 || widths.right > 0.0 || widths.top > 0.0 || widths.bottom > 0.0
}

fn border_has_paint(props: &RectProps) -> bool {
    let border = props.paint_border();
    // Fully transparent borders reserve layout space but must not create invisible SDF draws.
    if matches!(&*border, Brush::Solid(color) if color.a == 0) {
        return false;
    }
    // A padding-box color/image never covers its border, even when the brushes compare equal.
    // Liquid glass owns a separate material surface rather than the regular background paint.
    if !props.liquid_glass_enabled && props.background_clip.get() == BackgroundClip::PaddingBox {
        return true;
    }
    *props.paint_color() != *border
}

#[inline]
fn tileink_radius(border_radius: BorderRadius) -> Radius {
    Radius {
        top_left: border_radius.top_left,
        top_right: border_radius.top_right,
        bottom_left: border_radius.bottom_left,
        bottom_right: border_radius.bottom_right,
    }
}

#[inline]
fn tileink_border_center_radius(border_radius: BorderRadius, bw: BorderWidths) -> Radius {
    Radius {
        top_left: (border_radius.top_left - 0.5 * bw.left.max(bw.top)).max(0.0),
        top_right: (border_radius.top_right - 0.5 * bw.right.max(bw.top)).max(0.0),
        bottom_left: (border_radius.bottom_left - 0.5 * bw.left.max(bw.bottom)).max(0.0),
        bottom_right: (border_radius.bottom_right - 0.5 * bw.right.max(bw.bottom)).max(0.0),
    }
}

#[inline]
fn inner_border_radius(border_radius: BorderRadius, bw: BorderWidths) -> BorderRadius {
    BorderRadius {
        top_left: (border_radius.top_left - bw.left.max(bw.top)).max(0.0),
        top_right: (border_radius.top_right - bw.right.max(bw.top)).max(0.0),
        bottom_left: (border_radius.bottom_left - bw.left.max(bw.bottom)).max(0.0),
        bottom_right: (border_radius.bottom_right - bw.right.max(bw.bottom)).max(0.0),
    }
}

fn build_background_brush(
    props: &RectProps,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> anyhow::Result<Option<TileinkBrush>> {
    let brush = props.paint_color();
    if matches!(&*brush, Brush::Solid(color) if color.a == 0) {
        Ok(None)
    } else {
        to_tileink_brush(&brush, x, y, w, h).map(Some)
    }
}

/// Taffy layout container and visual surface.
#[derive(macros::WidgetTrace)]
pub struct Rect {
    pub(crate) id: ElementId,
    pub(crate) props: RectProps,
    pub(crate) style: Style,
    cached_scene: CachedScene,
    layout_layer: Option<Box<layout_layer::LayoutLayer>>,
    layout_group: Option<ElementId>,
    clip_revision: RetainedLayerRevision<18>,
    clip_positioned_overflow: bool,
    clip_children_follows_positioning: bool,
    opacity_revision: RetainedLayerRevision<19>,
    opacity_layer_active: bool,
    backdrop_delegated: bool,
    cached_backdrop_delegated: bool,
    transitions: Option<Box<transition::Runtime>>,
    image_content: bool,
    image_size: Option<taffy::Size<f32>>,
}

impl Rect {
    fn sync_motion_style(&mut self) {
        let visual = self.style.motion_paint();
        if self.props.motion.as_deref() == Some(&visual)
            || self.props.motion.is_none() && visual.0.is_empty()
        {
            return;
        }
        self.props.motion = (!visual.0.is_empty()).then(|| Box::new(visual));
        self.props.base.add_dirty(
            Self::BORDER_DIRTY
                | Self::BACKDROP_DIRTY
                | Self::RING_DIRTY
                | Self::SHADOW_DIRTY
                | Self::GEOMETRY_VALIDATION_DIRTY,
        );
    }
    const STYLE_TRANSITION_DIRTY: Flag = Flag::new(12);
    const COLOR_DIRTY: Flag = Flag::new(0);
    const BORDER_DIRTY: Flag = Flag::new(1);
    const BUBBLE_DIRTY: Flag = Flag::new(2);
    const OPACITY_DIRTY: Flag = Flag::new(5);
    const SHADOW_DIRTY: Flag = Flag::new(6);
    const LIQUID_GLASS_DIRTY: Flag = Flag::new(7);

    // Validation and paint have different lifetimes: hidden/unpainted surfaces still need
    // new inputs checked, but must not recheck unchanged inputs while waiting for paint.
    const GEOMETRY_VALIDATION_DIRTY: Flag = Flag::new(8);
    const BORDER_WIDTHS_DIRTY: Flag = Flag::new(9);
    const BACKDROP_DIRTY: Flag = Flag::new(10);
    const RING_DIRTY: Flag = Flag::new(11);
    const IMAGE_CONTENT_DIRTY: Flag = Flag::new(13);

    fn validate_authored_geometry_if_dirty(&mut self) -> anyhow::Result<()> {
        if self.props.base.is_dirty(Self::GEOMETRY_VALIDATION_DIRTY) {
            self.props.validate_authored_geometry()?;
            self.props
                .base
                .remove_dirty(Self::GEOMETRY_VALIDATION_DIRTY);
        }
        Ok(())
    }

    /// Declare a rounded padding-box boundary for ordinary dynamic or statically composed children.
    /// The surface's own background, ring and shadow remain outside that child boundary.
    /// By default this follows ownership. A component can opt into positioning ancestry with
    /// [Self::clip_children_follow_positioning].
    pub fn clip_children(&mut self, enabled: bool) -> &mut Self {
        if self.clip_children_follows_positioning {
            return self.clip_positioned_overflow(enabled);
        }
        if self.props.base.set_clips_children(enabled) {
            self.semantic_clips_children(enabled);
        }
        self
    }
    /// Select the ancestry used by [Self::clip_children] without changing its enabled state.
    ///
    /// Positioning ancestry lets a child anchored outside the surface escape its overflow mask.
    /// Ownership ancestry clips all ordinary descendants, regardless of their containing block.
    /// Select one policy when composing a surface. Use [Self::clip_positioned_overflow] directly
    /// when an independent overflow mask and an explicit ownership clip must coexist.
    pub fn clip_children_follow_positioning(&mut self, follow: bool) -> &mut Self {
        if follow != self.clip_children_follows_positioning {
            let enabled = if follow {
                self.props.base.clips_children()
            } else {
                self.clip_positioned_overflow
            };
            self.clip_children(false);
            self.clip_children_follows_positioning = follow;
            self.clip_children(enabled);
        }
        self
    }

    /// Clip descendant overflow whose positioning chain passes through this padding box.
    /// Absolute or fixed descendants anchored beyond this box can extend outside it.
    pub fn clip_positioned_overflow(&mut self, enabled: bool) -> &mut Self {
        if enabled != self.clip_positioned_overflow {
            self.clip_positioned_overflow = enabled;
            self.props.base.request_redraw();
        }
        self
    }

    pub fn get_width(&self) -> f32 {
        self.props.base.width
    }
    pub fn get_height(&self) -> f32 {
        self.props.base.height
    }
    pub fn get_size(&self) -> (f32, f32) {
        (self.props.base.width, self.props.base.height)
    }
    pub fn get_taffy_pos(&self) -> (f32, f32) {
        (self.props.base.global_x, self.props.base.global_y)
    }
    /// Applies an element-local affine after the taffy layout translation.
    pub fn translate<'a>(&mut self, transform: impl Into<VarCellArg<'a, Affine>>) -> &mut Self {
        self.props
            .base
            .set_transform(self.id(), Rect::POSITION_DIRTY, transform);
        self
    }
    /// Surface background color or theme token.
    pub fn color<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        if self.props.color_space != crate::motion::StyleColorSpace::Srgb {
            self.props.base.add_dirty(Self::STYLE_TRANSITION_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        self.props.color_space = crate::motion::StyleColorSpace::Srgb;
        handle_arg(
            self.id(),
            &mut self.props.color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::COLOR_DIRTY | Self::IMAGE_CONTENT_DIRTY,
            brush,
        );
        self
    }

    /// Use the image brush as intrinsic content for a leaf surface. Its decoded dimensions
    /// contribute to automatic layout. Explicit box sizes and aspect ratios take precedence.
    /// Path-backed content may decode on the first layout; pass decoded pixels to avoid I/O.
    pub fn image_content(&mut self, enabled: bool) -> &mut Self {
        if self.image_content != enabled {
            self.image_content = enabled;
            self.props.base.add_dirty(Self::IMAGE_CONTENT_DIRTY);
            self.props.base.request_redraw();
        }
        self
    }

    fn prepare_image_content(&mut self, ctx: &mut BuildContext) -> anyhow::Result<()> {
        if !self.props.base.is_dirty(Self::IMAGE_CONTENT_DIRTY) {
            return Ok(());
        }
        let size = if self.image_content
            && let Brush::Image(image) = &*self.props.color.get()
        {
            let (width, height) = image.dimensions()?;
            Some(taffy::Size {
                width: width as f32,
                height: height as f32,
            })
        } else {
            None
        };
        if size != self.image_size {
            ctx.tree
                .set_node_context(self.id(), size.map(MeasureContext::Replaced))?;
            self.image_size = size;
            self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        }
        self.props.base.remove_dirty(Self::IMAGE_CONTENT_DIRTY);
        Ok(())
    }

    /// Clip only the color/image background; border, layout, hit target and effects keep their box.
    pub fn background_clip<'a>(
        &mut self,
        clip: impl Into<VarCellArg<'a, BackgroundClip>>,
    ) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.background_clip,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::COLOR_DIRTY,
            clip,
        );
        self
    }

    pub fn opacity<'a>(&mut self, opacity: impl Into<VarCellArg<'a, f32>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.opacity,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Rect::OPACITY_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            opacity,
        );
        self
    }
    /// Corner radius.
    pub fn border_radius<'a>(
        &mut self,
        border_radius: impl Into<VarCellArg<'a, BorderRadius>>,
    ) -> &mut Self {
        self.props.border_radius_mode = BorderRadiusMode::Fixed;
        handle_cell_arg(
            self.id(),
            &mut self.props.border_radius,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Rect::BORDER_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            border_radius,
        );
        self
    }
    /// Make this surface a capsule whose radius follows its current rendered size.
    ///
    /// This is an explicit geometry mode rather than a large numeric sentinel. Calling
    /// [`Self::border_radius`] later restores fixed-radius behavior.
    pub fn pill_border_radius(&mut self) -> &mut Self {
        self.props.border_radius.set_value(BorderRadius::default());
        self.props.border_radius_mode = BorderRadiusMode::Pill;
        self.props
            .base
            .add_dirty(Rect::BORDER_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
        self.props.base.get_redraw_signal().set(true);
        self
    }
    /// Read the fitted corner radii in the surface's logical coordinates after layout.
    ///
    /// Includes the effective native style and capsule sizing, before any target pixel-grid
    /// snapping or presentation transform. Decorations can share the surface's geometry
    /// without binding or duplicating its authored border style.
    pub fn resolved_border_radius(&self) -> anyhow::Result<BorderRadius> {
        let (width, height) = self.get_size();
        let (radius, mode) = self.props.effective_border_radius(width, height);
        resolved_border_radius(radius, mode, width, height)
    }

    /// Select the coordinate grid for this rectangle's paint and clip.
    ///
    /// Layout, accessibility and hit testing retain their original coordinates. This choice
    /// doesn't enable snapping when the widget or an enclosing scope has opted out.
    pub fn pixel_snap_grid(&mut self, grid: RectPixelSnapGrid) -> &mut Self {
        if self.props.pixel_snap_grid != grid {
            self.props.pixel_snap_grid = grid;
            self.props.base.get_redraw_signal().set(true);
        }
        self
    }

    /// Sample the fitted background and border at their fractional backing-layer origin.
    ///
    /// Applies to paint using the Layout grid under translation. Integer layer origins and
    /// surfaces with overflowing decorations or backdrop effects keep direct rasterization.
    /// Layout, child paint, clipping and pointer targeting retain their original coordinates.
    pub fn sample_fractional_layout_layer(&mut self, enabled: bool) -> &mut Self {
        if let Some(layer) = &mut self.layout_layer {
            if layer.enabled == enabled {
                return self;
            }
            layer.enabled = enabled;
        } else if enabled {
            self.layout_layer = Some(Box::default());
        } else {
            return self;
        }
        self.props.base.get_redraw_signal().set(true);
        self
    }

    /// Mark this track-like surface as sharing a fractional sample with other
    /// surfaces that have the same owner. The owner is a live element in this window.
    /// Only paint is collected; this leaves the Rect's hit and layout state intact.
    pub fn share_fractional_layout_layer(&mut self, owner: Option<ElementId>) -> &mut Self {
        if self.layout_group != owner {
            self.layout_group = owner;
            self.props.base.get_redraw_signal().set(true);
        }
        self
    }

    fn rect_paint_plan(&self, ctx: &RenderCtx<'_>) -> crate::errors::Result<PixelSnapPlan> {
        let base = &self.props.base;
        match self.props.pixel_snap_grid {
            RectPixelSnapGrid::Device => base.paint_plan_for_context(self.id(), ctx),
            RectPixelSnapGrid::Layout => {
                base.layout_pixel_plan(self.id(), ctx.pixel_snap_allowed())
            }
            RectPixelSnapGrid::LayoutThenDevice => base.layout_then_device_pixel_plan(
                self.id(),
                ctx.target_canvas.scale_factor(),
                ctx.pixel_snap_allowed(),
                ctx.pixel_snap_reference.as_ref(),
            ),
        }
    }

    /// Border color or theme token.
    pub fn border_color<'a>(&mut self, brush: impl Into<VarArg<'a, Brush>>) -> &mut Self {
        if self.props.border_color_space != crate::motion::StyleColorSpace::Srgb {
            self.props.base.add_dirty(Self::STYLE_TRANSITION_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        self.props.border_color_space = crate::motion::StyleColorSpace::Srgb;
        handle_arg(
            self.id(),
            &mut self.props.border_color,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Rect::BORDER_DIRTY,
            brush,
        );
        self
    }
    /// Change stroke decoration without changing border widths or layout.
    pub fn border_style<'a>(&mut self, style: impl Into<VarCellArg<'a, BorderStyle>>) -> &mut Self {
        handle_cell_arg(
            self.id(),
            &mut self.props.border_style,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::BORDER_DIRTY,
            style,
        );
        self
    }
    pub fn get_border_style(&self) -> BorderStyle {
        self.props.border_style.get()
    }
    /// Bind all four painted and layout border widths to one source. Static borders retain
    /// no additional source allocation; reactive widths are resolved together before layout.
    pub fn border_widths<'a>(
        &mut self,
        widths: impl Into<VarCellArg<'a, BorderWidths>>,
    ) -> &mut Self {
        let widths = match widths.into() {
            VarCellArg::Value(widths) => {
                self.props.border_widths_source = None;
                widths
            }
            VarCellArg::State(source) => {
                let dirty = self.props.base.get_dirty();
                let redraw = self.props.base.get_redraw_signal();
                let target = self
                    .props
                    .border_widths_source
                    .get_or_insert_with(|| source.get_val().into());
                handle_cell_arg(
                    self.id,
                    target,
                    dirty,
                    redraw,
                    Self::BORDER_WIDTHS_DIRTY
                        | Self::BORDER_DIRTY
                        | Self::GEOMETRY_VALIDATION_DIRTY,
                    source,
                );
                source.get_val()
            }
        };
        self.apply_border_widths(widths);
        self.props.base.remove_dirty(Self::BORDER_WIDTHS_DIRTY);
        self
    }
    fn apply_border_widths(&mut self, widths: BorderWidths) {
        self.props.border_widths = widths;
        self.props
            .base
            .add_dirty(Self::BORDER_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
        self.border_left(taffy::LengthPercentage::length(widths.left));
        self.border_right(taffy::LengthPercentage::length(widths.right));
        self.border_top(taffy::LengthPercentage::length(widths.top));
        self.border_bottom(taffy::LengthPercentage::length(widths.bottom));
    }
    fn sync_border_widths(&mut self) -> anyhow::Result<()> {
        if self.props.base.is_dirty(Self::BORDER_WIDTHS_DIRTY) {
            if let Some(source) = &self.props.border_widths_source {
                let widths = source.get();
                validate_border_widths(widths)?;
                self.apply_border_widths(widths);
            }
            self.props.base.remove_dirty(Self::BORDER_WIDTHS_DIRTY);
        }
        Ok(())
    }
    /// Set shadow geometry and a reactive or static brush color.
    ///
    /// Solid brushes use their alpha times [`RectShadow::strength`]. Gradient brushes
    /// use [`RectShadow::strength`] directly because stops have no shared alpha.
    pub fn shadow<'a>(
        &mut self,
        shadow: impl Into<VarCellArg<'a, RectShadow>>,
        color: impl Into<VarArg<'a, Brush>>,
    ) -> &mut Self {
        let shadows = self.props.shadows.get_or_insert_with(|| {
            Box::new(shadow::stack::Shadows::single(
                RectShadow::new(0.0, 0.0, 0.0),
                crate::Color::TRANSPARENT.into(),
            ))
        });
        let (geometry, brush) = shadows.single_mut();
        handle_cell_arg(
            self.id,
            geometry,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHADOW_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            shadow,
        );
        handle_arg(
            self.id,
            brush,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHADOW_DIRTY,
            color,
        );
        self
    }
    /// Replace the whole shadow stack. The first authored layer paints in front, like CSS.
    /// Publications invalidate paint/geometry and opacity bounds, never Taffy layout.
    /// Calling `shadow` or `clear_shadow` retires this list source; an empty list paints nothing.
    pub fn shadows<'a>(
        &mut self,
        layers: impl Into<VarArg<'a, Vec<RectShadowLayer>>>,
    ) -> &mut Self {
        let shadows = self
            .props
            .shadows
            .get_or_insert_with(|| Box::new(shadow::stack::Shadows::Layers(Vec::new().into())));
        handle_arg(
            self.id,
            shadows.layers_mut(),
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Self::SHADOW_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            layers,
        );
        self
    }
    /// Snapshot the authored front-to-back layers. Reading does not alter property ownership.
    pub fn get_shadows(&self) -> Vec<RectShadowLayer> {
        self.props
            .shadows
            .as_ref()
            .map_or_else(Vec::new, |s| s.to_vec())
    }
    /// Paint an outside-only surface ring without consuming layout space or replacing its shadow.
    /// Zero width hides the ring. Width must be finite and nonnegative; corner geometry follows
    /// this surface, including custom radii and pixel fitting.
    pub fn ring<'a>(
        &mut self,
        width: impl Into<VarCellArg<'a, f32>>,
        color: impl Into<VarArg<'a, Brush>>,
    ) -> &mut Self {
        let id = self.id();
        let dirty = self.props.base.get_dirty();
        let redraw = self.props.base.get_redraw_signal();
        let ring = self.props.ring.get_or_insert_with(Default::default);
        handle_cell_arg(
            id,
            &mut ring.width,
            dirty.clone(),
            redraw.clone(),
            Self::RING_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            width,
        );
        handle_arg(id, &mut ring.color, dirty, redraw, Self::RING_DIRTY, color);
        self
    }
    pub fn clear_ring(&mut self) -> &mut Self {
        if self.props.ring.take().is_some() {
            self.props.base.add_dirty(Self::RING_DIRTY);
            self.props.base.request_redraw();
        }
        self
    }
    pub fn get_ring_width(&self) -> Option<f32> {
        self.props.ring.as_ref().map(|ring| ring.width.get())
    }
    /// Paint independent outline strokes in front-to-back order after the surface background
    /// and border. They reserve no layout space and do not replace rings or shadows.
    pub fn outlines<'a>(
        &mut self,
        layers: impl Into<VarArg<'a, Vec<RectOutlineLayer>>>,
    ) -> &mut Self {
        let id = self.id();
        let dirty = self.props.base.get_dirty();
        let redraw = self.props.base.get_redraw_signal();
        let target = self.props.outlines.get_or_insert_with(|| Vec::new().into());
        handle_arg(
            id,
            target,
            dirty,
            redraw,
            Self::RING_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY,
            layers,
        );
        self
    }
    /// Snapshot all authored outline layers without changing their source ownership.
    pub fn get_outlines(&self) -> Vec<RectOutlineLayer> {
        self.props
            .outlines
            .as_ref()
            .map_or_else(Vec::new, |v| v.get().clone())
    }
    pub fn clear_outlines(&mut self) -> &mut Self {
        if self.props.outlines.take().is_some() {
            self.props
                .base
                .add_dirty(Self::RING_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
            self.props.base.request_redraw();
        }
        self
    }
    /// Read the first (frontmost) authored geometry, including a bound animation sample.
    /// Use `get_shadows` to inspect every independently colored layer.
    pub fn get_shadow(&self) -> Option<RectShadow> {
        self.props.shadows.as_ref().and_then(|s| s.first())
    }
    pub fn clear_shadow(&mut self) -> &mut Self {
        // A property removal must schedule a frame even when no source will publish again.
        // Dropping the complete owner also retires geometry, color and list subscriptions.
        if self.props.shadows.take().is_some() {
            self.props
                .base
                .add_dirty(Self::SHADOW_DIRTY | Self::GEOMETRY_VALIDATION_DIRTY);
            self.props.base.request_redraw();
        }
        self
    }
    pub fn liquid_glass<'a>(
        &mut self,
        liquid_glass: impl Into<VarCellArg<'a, LiquidGlass>>,
    ) -> &mut Self {
        self.props.liquid_glass_enabled = true;
        handle_cell_arg(
            self.id(),
            &mut self.props.liquid_glass,
            self.props.base.get_dirty(),
            self.props.base.get_redraw_signal(),
            Rect::LIQUID_GLASS_DIRTY,
            liquid_glass,
        );
        self
    }
    pub fn clear_liquid_glass(&mut self) -> &mut Self {
        self.props.liquid_glass_enabled = false;
        self.props.base.add_dirty(Rect::LIQUID_GLASS_DIRTY);
        self
    }
    pub fn bubble(&mut self, bubble_flags: BubbleFlags) -> &mut Self {
        self.props.base.set_bubble_flags(bubble_flags);
        self.props.base.add_dirty(Rect::BUBBLE_DIRTY);
        self
    }
}

impl RectProps {
    fn validate_authored_geometry(&self) -> anyhow::Result<()> {
        validate_border_widths(self.border_widths)?;
        use super::geometry::{finite, non_negative};
        // Validate authored inputs independently of the last committed size, so a failed layout
        // can recover on the next frame instead of latching its old invalid measurement.
        let radius = self.border_radius.get();
        let overrides = self.devtools_style.as_deref();
        for (value, replacement, property) in [
            (
                radius.top_left,
                overrides.and_then(|s| s.radius_top_left),
                "Rect.radius.top_left",
            ),
            (
                radius.top_right,
                overrides.and_then(|s| s.radius_top_right),
                "Rect.radius.top_right",
            ),
            (
                radius.bottom_left,
                overrides.and_then(|s| s.radius_bottom_left),
                "Rect.radius.bottom_left",
            ),
            (
                radius.bottom_right,
                overrides.and_then(|s| s.radius_bottom_right),
                "Rect.radius.bottom_right",
            ),
        ] {
            if let Some(replacement) = replacement {
                non_negative(replacement, property)?;
            } else if self.border_radius_mode == BorderRadiusMode::Fixed {
                non_negative(value, property)?;
            }
        }
        if let Some(ring) = &self.ring {
            non_negative(ring.width.get(), "Rect.ring.width")?;
        }
        if let Some(outlines) = &self.outlines {
            for layer in outlines.get().iter() {
                layer.validate()?;
            }
        }
        finite(self.effective_opacity(), "Rect.opacity")?;
        if let Some(sigma) = &self.backdrop_blur {
            non_negative(sigma.get(), "Rect.backdrop_blur")?;
        }
        if let Some(saturation) = &self.backdrop_saturation {
            non_negative(saturation.get(), "Rect.backdrop_saturation")?;
        }
        if let Some(shadows) = &self.shadows {
            shadows.try_for_each(|shadow, _| {
                finite(shadow.offset_x, "Rect.shadow.offset_x")?;
                finite(shadow.offset_y, "Rect.shadow.offset_y")?;
                finite(shadow.spread, "Rect.shadow.spread")?;
                finite(shadow.strength, "Rect.shadow.strength")?;
                non_negative(shadow.std_dev, "Rect.shadow.std_dev")?;
                if let Some(radius) = shadow.radius {
                    non_negative(radius, "Rect.shadow.radius")?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn validate_geometry(&self) -> anyhow::Result<()> {
        self.validate_authored_geometry()?;
        self.validate_layout_geometry()
    }

    fn validate_layout_geometry(&self) -> anyhow::Result<()> {
        super::geometry::validate_size(self.base.get_size())?;
        Ok(())
    }

    pub(crate) fn effective_opacity(&self) -> f32 {
        if let Some(opacity) = self
            .devtools_style
            .as_deref()
            .and_then(|style| style.opacity)
        {
            return opacity;
        }
        self.paint_opacity()
    }

    pub(crate) fn effective_border_radius(
        &self,
        width: f32,
        height: f32,
    ) -> (BorderRadius, BorderRadiusMode) {
        let motion = self.motion.as_deref();
        let authored = if self.border_radius_mode == BorderRadiusMode::Pill {
            BorderRadius::all(0.5 * width.min(height))
        } else {
            self.paint_radius()
        };
        use crate::motion::Property;
        let value = |property, fallback| {
            motion
                .and_then(|visual| visual.0.get(&property))
                .map_or(fallback, |value| (*value as f32).max(0.0))
        };
        let uniform = motion
            .and_then(|visual| visual.0.get(&Property::BorderRadius))
            .map(|value| (*value as f32).max(0.0));
        let authored = BorderRadius {
            top_left: value(
                Property::BorderTopLeftRadius,
                uniform.unwrap_or(authored.top_left),
            ),
            top_right: value(
                Property::BorderTopRightRadius,
                uniform.unwrap_or(authored.top_right),
            ),
            bottom_left: value(
                Property::BorderBottomLeftRadius,
                uniform.unwrap_or(authored.bottom_left),
            ),
            bottom_right: value(
                Property::BorderBottomRightRadius,
                uniform.unwrap_or(authored.bottom_right),
            ),
        };
        let motion_radius = motion.is_some_and(|visual| {
            visual.0.keys().any(|property| {
                matches!(
                    property,
                    Property::BorderRadius
                        | Property::BorderTopLeftRadius
                        | Property::BorderTopRightRadius
                        | Property::BorderBottomLeftRadius
                        | Property::BorderBottomRightRadius
                )
            })
        });
        if let Some(style) = self
            .devtools_style
            .as_deref()
            .filter(|style| style.has_radius())
        {
            // Compose authored overrides here; actual paint/clip/hit bounds resolve them later.
            // Clamping the unoverridden corners now loses geometry before fractional pixel fitting.
            return (
                BorderRadius {
                    top_left: style.radius_top_left.unwrap_or(authored.top_left),
                    top_right: style.radius_top_right.unwrap_or(authored.top_right),
                    bottom_right: style.radius_bottom_right.unwrap_or(authored.bottom_right),
                    bottom_left: style.radius_bottom_left.unwrap_or(authored.bottom_left),
                },
                BorderRadiusMode::Fixed,
            );
        }
        (
            authored,
            if motion_radius {
                BorderRadiusMode::Fixed
            } else {
                self.border_radius_mode
            },
        )
    }
}

impl StyleExt for Rect {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
    fn style(&self) -> &Style {
        &self.style
    }
}

impl Widget for Rect {
    fn motion_base_values(&self) -> crate::build::MotionValues {
        use crate::motion::{Property, visual};
        let radius = if self.props.border_radius_mode == BorderRadiusMode::Pill {
            BorderRadius::all(0.5 * self.props.base.width.min(self.props.base.height))
        } else {
            self.props.border_radius.get()
        };
        visual()
            .border_radius(f64::from(radius.top_left))
            .backdrop_blur(f64::from(
                self.props
                    .backdrop_blur
                    .as_ref()
                    .map_or(0.0, |value| value.get()),
            ))
            .set(Property::BorderTopLeftRadius, f64::from(radius.top_left))
            .set(Property::BorderTopRightRadius, f64::from(radius.top_right))
            .set(
                Property::BorderBottomLeftRadius,
                f64::from(radius.bottom_left),
            )
            .set(
                Property::BorderBottomRightRadius,
                f64::from(radius.bottom_right),
            )
    }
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
    fn declared_children_clip(
        &self,
    ) -> crate::errors::Result<Option<crate::interaction::spatial_index::ClipRegion>> {
        if self.props.base.clips_children() {
            crate::build::Clippable::get_clip_region(self).map(Some)
        } else {
            Ok(None)
        }
    }
    fn begin_declared_children_clip(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<Option<bool>> {
        if self.props.base.clips_children() {
            let id = ctx.declared_clip_layer_id(self.id);
            self.begin_clip_layer(ctx, id).map(Some)
        } else {
            Ok(None)
        }
    }
    fn end_declared_children_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        let id = ctx.declared_clip_layer_id(self.id);
        self.end_clip_layer(ctx, id)
    }
    fn devtools_style_snapshot(&self) -> crate::devtools::DevtoolsStyleSnapshot {
        use crate::devtools::DevtoolsStyleProperty;

        let mut snapshot = crate::devtools::DevtoolsStyleSnapshot::default();
        snapshot.set(
            DevtoolsStyleProperty::RectOpacity,
            self.props.effective_opacity(),
        );
        let (width, height) = self.props.base.get_size();
        let (radius, mode) = self.props.effective_border_radius(width, height);
        let radius = if mode == BorderRadiusMode::Pill {
            BorderRadius::all(0.5 * width.min(height))
        } else {
            radius
        };
        snapshot.set(DevtoolsStyleProperty::RectRadiusTopLeft, radius.top_left);
        snapshot.set(DevtoolsStyleProperty::RectRadiusTopRight, radius.top_right);
        snapshot.set(
            DevtoolsStyleProperty::RectRadiusBottomRight,
            radius.bottom_right,
        );
        snapshot.set(
            DevtoolsStyleProperty::RectRadiusBottomLeft,
            radius.bottom_left,
        );
        snapshot
    }
    fn set_devtools_style_override(
        &mut self,
        property: crate::devtools::DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), crate::devtools::DevtoolsOverrideError> {
        use crate::devtools::{DevtoolsOverrideError, DevtoolsStyleProperty};

        if !property.accepts_value(value) {
            return Err(DevtoolsOverrideError::InvalidValue);
        }
        let style = &mut self.props.devtools_style;
        let (slot, dirty) = match property {
            DevtoolsStyleProperty::RectOpacity => (
                &mut style.get_or_insert_with(Default::default).opacity,
                Self::OPACITY_DIRTY,
            ),
            DevtoolsStyleProperty::RectRadiusTopLeft => (
                &mut style.get_or_insert_with(Default::default).radius_top_left,
                Self::BORDER_DIRTY,
            ),
            DevtoolsStyleProperty::RectRadiusTopRight => (
                &mut style.get_or_insert_with(Default::default).radius_top_right,
                Self::BORDER_DIRTY,
            ),
            DevtoolsStyleProperty::RectRadiusBottomRight => (
                &mut style
                    .get_or_insert_with(Default::default)
                    .radius_bottom_right,
                Self::BORDER_DIRTY,
            ),
            DevtoolsStyleProperty::RectRadiusBottomLeft => (
                &mut style
                    .get_or_insert_with(Default::default)
                    .radius_bottom_left,
                Self::BORDER_DIRTY,
            ),
            _ => return Err(DevtoolsOverrideError::UnsupportedProperty),
        };
        if *slot != Some(value) {
            *slot = Some(value);
            self.props
                .base
                .add_dirty(dirty | Self::GEOMETRY_VALIDATION_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
        Ok(())
    }
    fn clear_devtools_style_overrides(&mut self) {
        let Some(mut style) = self.props.devtools_style.take() else {
            return;
        };
        let opacity_changed = style.opacity.take().is_some();
        let radius_changed = style.radius_top_left.take().is_some()
            | style.radius_top_right.take().is_some()
            | style.radius_bottom_right.take().is_some()
            | style.radius_bottom_left.take().is_some();
        if opacity_changed {
            self.props.base.add_dirty(Self::OPACITY_DIRTY);
        }
        if radius_changed {
            self.props.base.add_dirty(Self::BORDER_DIRTY);
        }
        if opacity_changed || radius_changed {
            self.props.base.add_dirty(Self::GEOMETRY_VALIDATION_DIRTY);
            self.props.base.get_redraw_signal().set(true);
        }
    }
    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()> {
        self.props.border_widths_source = None;
        self.props.shadows = None;
        self.props.ring = None;
        self.props.outlines = None;
        self.props.backdrop_blur = None;
        self.props.backdrop_saturation = None;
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
    fn build(build_context: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        build_context.construct(|build_context| {
            let style = Style::default();
            let id = build_context.tree.new_leaf(style.clone())?;
            let mut props = RectProps::default();
            props
                .base
                .set_redraw_signal(Rc::clone(build_context.redraw_signal));
            props.base.add_common_dirty(Self::UNINITIALIZED);
            props.base.add_dirty(Self::GEOMETRY_VALIDATION_DIRTY);
            props.base.pixel_snap =
                super::pixel_snap::PixelSnapPolicy::Static(build_context.scene.pixel_align);
            Ok(Box::new(Rect {
                props,
                id,
                style,
                cached_scene: CachedScene::new(build_context.scale_factor),
                layout_layer: None,
                layout_group: None,
                clip_revision: RetainedLayerRevision::new(),
                clip_positioned_overflow: false,
                clip_children_follows_positioning: false,
                opacity_revision: RetainedLayerRevision::new(),
                opacity_layer_active: false,
                backdrop_delegated: false,
                cached_backdrop_delegated: false,
                transitions: None,
                image_content: false,
                image_size: None,
            }))
        })
    }
    fn before_compute_layout(
        &mut self,
        build_context: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.parent_visible(parent_visible);
        self.sync_motion_style();
        self.sync_border_widths()?;
        self.validate_authored_geometry_if_dirty()?;
        self.prepare_style_transition(build_context)?;
        self.prepare_image_content(build_context)?;
        if self.props.base.is_common_dirty(Self::LAYOUT_DIRTY) {
            let style = self.transitioned_layout();
            build_context.tree.set_projected_widget_style(
                self.id(),
                style.as_ref().unwrap_or(&self.style),
                |layout| {
                    if let Some(size) = self.image_size {
                        project_natural_aspect(layout, size);
                    }
                },
            )?;
            self.props.base.remove_common_dirty(Self::LAYOUT_DIRTY);
        }
        Ok(self.is_visible())
    }
    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.sync_motion_style();
        let previous_projection = self.props.base.projection_scale();
        let info = update_scene(ctx, self)?;
        if previous_projection != self.props.base.projection_scale() {
            self.props.base.add_dirty(
                Self::BORDER_DIRTY
                    | Self::SHADOW_DIRTY
                    | Self::BACKDROP_DIRTY
                    | Self::LIQUID_GLASS_DIRTY
                    | Self::RING_DIRTY,
            );
        }
        self.validate_authored_geometry_if_dirty()?;
        self.props.validate_layout_geometry()?;
        self.prepare_positioning_mask()?;
        Ok(info)
    }
    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        let clips = self.get_base().positioning_clips.clone();
        ctx.with_positioning_clips(clips.as_deref(), |ctx| {
            if self.get_base().is_common_dirty(Self::LAYOUT_DIRTY)
                || self.props.base.is_dirty(Self::BORDER_WIDTHS_DIRTY)
            {
                return Recording::Break(RecordingStop::Retry(
                    crate::errors::FrameRetryReason::WidgetSceneNotUpdated {
                        widget: "Rect",
                        id: self.id(),
                    },
                ));
            }
            if !self.is_visible()
                || !self.get_base().is_paint_visible()
                || !self
                    .get_base()
                    .has_presentation_area(self.id())
                    .recording()?
            {
                return Recording::Continue(());
            }

            sync_rect_image_resource(ctx, &mut self.props).recording()?;

            let plan = self.rect_paint_plan(ctx).recording()?;
            self.update_positioning_paint(plan, ctx.transform_drag_preview_affine(plan.transform))
                .recording()?;
            self.cached_scene
                .set_pixel_geometry(plan.grid, plan.size(self.props.base.get_size()));
            let needs_rebuild = self.backdrop_delegated != self.cached_backdrop_delegated
                || !self
                    .cached_scene
                    .is_ready_for(ctx.target_canvas.scale_factor())
                || self
                    .props
                    .base
                    .is_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY)
                || self.props.base.is_dirty(
                    Self::COLOR_DIRTY
                        | Self::BORDER_DIRTY
                        | Self::OPACITY_DIRTY
                        | Self::SHADOW_DIRTY
                        | Self::LIQUID_GLASS_DIRTY
                        | Self::BACKDROP_DIRTY
                        | Self::RING_DIRTY,
                );

            if needs_rebuild {
                let (w, h) = self.props.base.get_size();
                self.cached_scene
                    .rebuild_with_size(w, h, ctx.target_canvas.scale_factor(), |scene| {
                        render_fitted_rect(
                            &mut self.props,
                            scene,
                            (0.0, 0.0),
                            plan,
                            self.backdrop_delegated,
                        )
                    })
                    .recording()?;
                self.cached_backdrop_delegated = self.backdrop_delegated;
                self.props
                    .base
                    .remove_common_dirty(Self::UNINITIALIZED | Self::SIZE_DIRTY);
                self.props.base.remove_dirty(
                    Self::COLOR_DIRTY
                        | Self::BORDER_DIRTY
                        | Self::OPACITY_DIRTY
                        | Self::SHADOW_DIRTY
                        | Self::LIQUID_GLASS_DIRTY
                        | Self::BACKDROP_DIRTY
                        | Self::RING_DIRTY,
                );
            }

            self.paint_surface(ctx, plan)
        })
    }
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.props.validate_geometry()?;
        let base = self.get_base();
        let Some(inverse) = base.hit_inverse(self.id())? else {
            return Ok(false);
        };
        let local = inverse * Point::new(pos.0 as f64, pos.1 as f64);
        let (w, h) = base.get_size();
        let (radius, mode) = self.props.effective_border_radius(w, h);
        let radius = resolved_border_radius(radius, mode, w, h)?;
        Ok(
            corners::Corners::new(radius, base.projection_scale(), f64::from(w), f64::from(h))?
                .contains(KurboRect::new(0.0, 0.0, f64::from(w), f64::from(h)), local),
        )
    }
    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&crate::interaction::spatial_index::ClipRegion>,
    ) -> crate::errors::Result<bool> {
        super::geometry::hit_test_leaf(self, result, pos, clip_region)
    }
}

/// Draw a detached [`RectProps`] at its current global position.
pub fn draw_rect_props(
    props: &mut RectProps,
    visible: bool,
    ctx: &mut RenderCtx<'_>,
) -> crate::errors::Result<()> {
    let (x, y) = props.base.get_global_pos();
    if visible {
        sync_rect_image_resource(ctx, props)?;
    }
    render_rect_at(props, visible, ctx.target_canvas, x, y, false)
}

fn sync_rect_image_resource(ctx: &mut RenderCtx<'_>, props: &mut RectProps) -> anyhow::Result<()> {
    let [background, border, shadow] =
        rect_image_sync_flags(props, ctx.renderer_resources_are_fresh());
    if background {
        sync_image_brush(ctx.renderer, &props.paint_color())?;
    }
    if border {
        sync_image_brush(ctx.renderer, &props.paint_border())?;
    }
    if shadow && let Some(shadows) = &props.shadows {
        shadows.try_for_each_paint(|_, brush| sync_image_brush(ctx.renderer, brush))?;
    }
    if let Some(ring) = &props.ring
        && ring.width.get() > 0.0
        && (ctx.renderer_resources_are_fresh()
            || props.base.is_common_dirty(Rect::UNINITIALIZED)
            || props.base.is_dirty(Rect::RING_DIRTY))
    {
        sync_image_brush(ctx.renderer, &ring.color.get())?;
    }
    if let Some(outlines) = &props.outlines
        && (ctx.renderer_resources_are_fresh()
            || props.base.is_common_dirty(Rect::UNINITIALIZED)
            || props.base.is_dirty(Rect::RING_DIRTY))
    {
        for layer in outlines.get().iter().filter(|l| l.width > 0.) {
            sync_image_brush(ctx.renderer, &layer.color)?;
        }
    }
    Ok(())
}

fn rect_image_sync_flags(props: &RectProps, fresh_renderer_resources: bool) -> [bool; 3] {
    let uninitialized = props.base.is_common_dirty(Rect::UNINITIALIZED);
    // Layout and paint share the sampled widths; the authored target stays bound separately.
    let border_visible = has_border_widths(props.paint_border_widths()) && border_has_paint(props);
    let shadow_visible = props
        .shadows
        .as_ref()
        .is_some_and(|shadows| shadows.any_geometry(RectShadow::has_paint));
    [
        fresh_renderer_resources || uninitialized || props.base.is_dirty(Rect::COLOR_DIRTY),
        border_visible
            && (fresh_renderer_resources
                || uninitialized
                || props.base.is_dirty(Rect::BORDER_DIRTY)),
        shadow_visible
            && (fresh_renderer_resources
                || uninitialized
                || props.base.is_dirty(Rect::SHADOW_DIRTY)),
    ]
}

pub(crate) fn render_rect_at(
    props: &mut RectProps,
    visible: bool,
    scene: &mut Canvas,
    x: f32,
    y: f32,
    backdrop_in_scope: bool,
) -> crate::errors::Result<()> {
    if !visible {
        return Ok(());
    }
    let plan = super::pixel_snap::plan(
        props.base.world_transform(),
        scene.scale_factor(),
        props.base.pixel_snap_enabled(),
    );
    render_fitted_rect(props, scene, (x, y), plan, backdrop_in_scope)
}

fn render_fitted_rect(
    props: &mut RectProps,
    scene: &mut Canvas,
    (x, y): (f32, f32),
    plan: PixelSnapPlan,
    backdrop_in_scope: bool,
) -> crate::errors::Result<()> {
    // The recording transform, cached geometry, border and clip must use the same fitted box.
    props.validate_geometry()?;
    let (w, h) = plan.size(props.base.get_size());
    if w <= 0.0 || h <= 0.0 {
        return Ok(());
    }
    let (authored_radius, radius_mode) = props.effective_border_radius(w, h);
    let border_radius = resolved_border_radius(authored_radius, radius_mode, w, h)?;
    let geometry = RectGeometry {
        rect: KurboRect::new(x as f64, y as f64, (x + w) as f64, (y + h) as f64),
        corners: corners::Corners::new(
            border_radius,
            props.base.projection_scale(),
            f64::from(w),
            f64::from(h),
        )?,
        border_widths: fitted_border_widths(props.paint_border_widths(), plan),
        x,
        y,
        width: w,
        height: h,
    };

    // Resolve potentially complex vector work before opening any drawing/effect scope.
    let patterned_border = if props.border_style.get() == BorderStyle::Dashed
        && geometry.has_border()
        && border_has_paint(props)
    {
        Some(border::prepare(
            geometry.rect,
            geometry.corners,
            geometry.border_widths,
        )?)
    } else {
        None
    };
    // The backdrop contains prior surfaces, never this surface's own shadow/foreground.
    let backdrop = !backdrop_in_scope && backdrop::begin(props, scene, &geometry);
    draw_rect_shadow(props, x, y, w, h, scene)?;

    if props.liquid_glass_enabled {
        draw_liquid_glass(props, scene, &geometry, patterned_border.as_ref())?;
    } else {
        background::draw(props, scene, &geometry)?;
        if geometry.has_border() && border_has_paint(props) {
            draw_projected_border(
                scene,
                geometry.rect,
                geometry.corners,
                geometry.border_widths,
                patterned_border.as_ref(),
                to_tileink_brush(&props.paint_border(), x, y, w, h)?,
            );
        }
    }
    // The ring geometry already excludes the surface. Drawing its coverage after
    // the fill prevents fractional edge pixels from being attenuated a second time.
    ring::draw(props.ring.as_ref(), &geometry, scene)?;
    // Outline is foreground paint, including the part straddling the border box.
    // Painting with the outer ring before the background would erase its interior half.
    if let Some(outlines) = &props.outlines {
        outline::draw(
            &outlines.get(),
            &geometry,
            props.base.projection_scale(),
            scene,
        )?;
    }
    if backdrop {
        scene.pop_layer();
    }
    Ok(())
}

pub(super) fn fitted_border_widths(
    widths: BorderWidths,
    plan: super::pixel_snap::PixelSnapPlan,
) -> BorderWidths {
    BorderWidths {
        left: plan.extent(widths.left),
        right: plan.extent(widths.right),
        top: plan.extent(widths.top),
        bottom: plan.extent(widths.bottom),
    }
}

fn draw_projected_border(
    scene: &mut Canvas,
    outer_rect: KurboRect,
    corners: corners::Corners,
    bw: BorderWidths,
    pattern: Option<&border::Pattern>,
    brush: TileinkBrush,
) {
    if let Some(pattern) = pattern {
        pattern.paint(scene, brush);
        return;
    }
    if let Some(radius) = corners.circular() {
        draw_rect_border(scene, outer_rect, radius, bw, brush);
        return;
    }
    let path = border::geometry::ring(outer_rect, corners, bw);
    scene.push_path(
        path,
        brush,
        Affine::IDENTITY,
        crate::rendering::backend::FillRule::EvenOdd,
        crate::rendering::backend::RENDER_TOLERANCE,
    );
}

fn draw_rect_border(
    scene: &mut Canvas,
    outer_rect: KurboRect,
    border_radius: BorderRadius,
    bw: BorderWidths,
    tileink_brush: TileinkBrush,
) {
    let inner_rect = KurboRect::new(
        outer_rect.x0 + bw.left as f64,
        outer_rect.y0 + bw.top as f64,
        outer_rect.x1 - bw.right as f64,
        outer_rect.y1 - bw.bottom as f64,
    );
    if inner_rect.width() <= 0.0 || inner_rect.height() <= 0.0 {
        scene.push_rect(outer_rect, tileink_radius(border_radius), tileink_brush);
        return;
    }

    let stroke_rect = KurboRect::new(
        outer_rect.x0 + bw.left as f64 * 0.5,
        outer_rect.y0 + bw.top as f64 * 0.5,
        outer_rect.x1 - bw.right as f64 * 0.5,
        outer_rect.y1 - bw.bottom as f64 * 0.5,
    );
    if stroke_rect.width() <= 0.0 || stroke_rect.height() <= 0.0 {
        return;
    }

    scene.push_rect_stroke_widths(
        stroke_rect,
        tileink_border_center_radius(border_radius, bw),
        StrokeWidths {
            top: bw.top,
            right: bw.right,
            bottom: bw.bottom,
            left: bw.left,
        },
        tileink_brush,
    );
}

#[cfg(test)]
mod paint_tests;

#[cfg(test)]
mod tests;
