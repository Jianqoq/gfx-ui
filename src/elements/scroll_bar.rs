use std::marker::PhantomData;

mod axis;
mod behavior;
mod controller;
mod geometry;
mod layout;
mod press;
mod state;
mod widget;

#[cfg(test)]
use widget::resolve_cross_axis_thickness;

pub use axis::{ScrollAxis, ScrollHorizontal, ScrollVertical};
pub(crate) use controller::MotionScrollMetrics;
pub use controller::ScrollController;
#[cfg(test)]
use geometry::calculate as calculate_geometry;
pub use press::ScrollBarPressMotion;
use state::{ScrollBarState, SpringState};

use crate::{
    build::{BuildContext, Widget},
    elements::{Empty, Rect, Triangle},
    interaction::flags::Interaction,
    layout::layout::StyleExt,
    var::VariableCell,
};

pub type ScrollBarX = ScrollBar<ScrollHorizontal>;
pub type ScrollBarY = ScrollBar<ScrollVertical>;
pub type ScrollControllerX = ScrollController<ScrollHorizontal>;
pub type ScrollControllerY = ScrollController<ScrollVertical>;

const AUTOMATIC_WHEEL_VIEWPORT_FRACTION: f32 = 0.1;
const AUTOMATIC_WHEEL_MIN_SENSITIVITY: f32 = 40.0;
const AUTOMATIC_WHEEL_MAX_SENSITIVITY: f32 = 120.0;

fn automatic_wheel_sensitivity(viewport: f32) -> anyhow::Result<f32> {
    crate::elements::geometry::non_negative(viewport, "ScrollBar.viewport")?;
    Ok(if viewport > 0.0 {
        (viewport * AUTOMATIC_WHEEL_VIEWPORT_FRACTION).clamp(
            AUTOMATIC_WHEEL_MIN_SENSITIVITY,
            AUTOMATIC_WHEEL_MAX_SENSITIVITY,
        )
    } else {
        0.0
    })
}

#[derive(macros::WidgetTrace)]
pub struct ScrollBar<D> {
    #[widget_trace]
    root: Box<Empty>,
    /// Draggable scroll position indicator.
    #[widget_trace]
    pub thumb: Box<Rect>,
    /// Stable interaction surface for the thumb, independent from its painted thickness.
    #[doc(hidden)]
    #[widget_trace]
    pub thumb_target: Box<Empty>,
    /// Stable interaction surface for rail paging, independent from the painted background.
    #[widget_trace]
    pub(crate) rail_target: Box<Empty>,
    /// Full scrollbar rail background. Set its brush to transparent for no painted background.
    #[widget_trace]
    pub background: Box<Rect>,
    #[widget_trace]
    decrement_target: Box<Empty>,
    #[widget_trace]
    increment_target: Box<Empty>,
    /// SDF triangle at the decreasing-offset endpoint.
    #[widget_trace]
    pub decrement_arrow: Box<Triangle>,
    /// SDF triangle at the increasing-offset endpoint.
    #[widget_trace]
    pub increment_arrow: Box<Triangle>,
    state: ScrollBarState,
    rail_origin: (f32, f32),
    paint_thickness: VariableCell<f32>,
    centered_paint: bool,
    phantom: PhantomData<D>,
}

impl<D: ScrollAxis> ScrollBar<D> {
    fn visual_offset(&self) -> f32 {
        self.state.visual_offset()
    }

    pub fn get_offset(&self) -> f32 {
        self.visual_offset()
    }

    pub fn set_offset(&mut self, offset: f32) -> anyhow::Result<bool> {
        self.controller().set_offset(offset)
    }

    pub fn controller(&self) -> ScrollController<D> {
        ScrollController {
            state: self.state.clone(),
            phantom: PhantomData,
        }
    }

    fn sync_visual_visibility(&mut self, active: bool) {
        self.state.active.set_if_changed(active);
        let active = active && self.root.is_visible();
        if !active {
            self.state.cancel_press();
        }
        let show_endpoints = active && self.state.show_endpoints.get_val();
        for widget in [&mut self.background, &mut self.thumb] {
            widget.style_mut().set_inherited_visibility(active);
        }
        self.thumb_target
            .style_mut()
            .set_inherited_visibility(active);
        self.rail_target
            .style_mut()
            .set_inherited_visibility(active);
        for widget in [&mut self.decrement_target, &mut self.increment_target] {
            widget.style_mut().set_inherited_visibility(show_endpoints);
        }
        for widget in [&mut self.decrement_arrow, &mut self.increment_arrow] {
            widget.style_mut().set_inherited_visibility(show_endpoints);
        }
    }

    /// Route wheel and semantic scroll input received by a viewport through this scrollbar.
    ///
    /// The thumb is usually a sibling or descendant of the clipped viewport, so registering wheel
    /// input only on the thumb would make scrolling depend on the pointer being over the thumb.
    /// A composite scrolling widget should install its viewport once during `setup_events`.
    pub fn install_scroll_target(&self, target: &mut impl Widget, ctx: &mut BuildContext) -> &Self {
        let state = self.state.clone();
        target.on_wheel(ctx, move |event_ctx| {
            if Self::handle_wheel(&state, event_ctx)? {
                event_ctx.request_redraw();
            }
            Ok(())
        });
        let state = self.state.clone();
        target.on_scroll_by(ctx, move |event_ctx| {
            if Self::handle_scroll_by(&state, event_ctx)? {
                event_ctx.request_redraw();
            }
            Ok(())
        });
        self
    }

    /// Route all wheel and semantic scrolling through the containing viewport.
    ///
    /// Composite viewports use this during setup so a wheel over the rail follows the
    /// viewport's axis policy. Thumb dragging and rail paging keep their own handlers.
    pub fn delegate_scroll_input_to(
        &mut self,
        viewport: &mut impl Widget,
        ctx: &mut BuildContext,
    ) -> &mut Self {
        self.pass_scroll_input_to_ancestor();
        self.install_scroll_target(viewport, ctx);
        self
    }

    /// Let wheel and semantic scroll input reach an ancestor's existing scroll policy.
    ///
    /// This preserves the scrollbar's native thumb, track and endpoint pointer handlers.
    pub fn pass_scroll_input_to_ancestor(&mut self) -> &mut Self {
        self.root
            .get_base_mut()
            .remove_interaction(Interaction::SCROLLABLE | Interaction::SEMANTIC_SCROLLABLE);
        self
    }

    /// The native decrement and increment hit surfaces, in physical order.
    pub fn endpoint_targets_mut(&mut self) -> (&mut Empty, &mut Empty) {
        (&mut self.decrement_target, &mut self.increment_target)
    }

    /// Round proportional thumb length to a whole logical pixel before placing or dragging it.
    pub fn round_thumb_length(&mut self, round: bool) -> &mut Self {
        if self.state.round_thumb_length.get_val() != round {
            self.state.round_thumb_length.set(round);
            self.root.get_base().request_redraw();
        }
        self
    }

    pub fn min_thumb(&mut self, value: f32) -> &mut Self {
        if self.state.min_thumb.get_val() != value {
            self.state.min_thumb.set(value);
            self.root.get_base().request_redraw();
        }
        self
    }

    pub fn thickness(&mut self, value: f32) -> &mut Self {
        self.interaction_thickness(value);
        self.paint_thickness(value);
        self
    }

    /// Set the stable cross-axis pointer extent without changing the painted thickness.
    pub fn interaction_thickness(&mut self, value: f32) -> &mut Self {
        self.state.interaction_thickness.set(value);
        self.invalidate_painted_geometry();
        self
    }

    /// Set a fixed painted thickness without changing the pointer extent.
    pub fn paint_thickness(&mut self, value: f32) -> &mut Self {
        self.paint_thickness.set_value(value);
        self.invalidate_painted_geometry();
        self
    }

    /// Center the painted rail parts inside their pointer strip when enabled.
    /// The default aligns the paint to the outside edge of the viewport.
    pub fn center_paint(&mut self, centered: bool) -> &mut Self {
        if self.centered_paint != centered {
            self.centered_paint = centered;
            self.invalidate_painted_geometry();
        }
        self
    }

    /// Bind the painted thickness while retaining a stable pointer extent.
    pub fn bind_paint_thickness(&mut self, value: &crate::var::StateCell<f32>) -> &mut Self {
        self.paint_thickness.bind_state(
            value,
            self.root.id(),
            self.root.get_base().get_common_dirty(),
            self.root.get_base().get_redraw_signal(),
            Self::SIZE_DIRTY,
        );
        self.invalidate_painted_geometry();
        self
    }

    fn invalidate_painted_geometry(&mut self) {
        self.root.get_base_mut().add_common_dirty(Self::SIZE_DIRTY);
        self.root.get_base().request_redraw();
    }

    /// Override automatic wheel scaling with a fixed content-space multiplier.
    pub fn sensitivity(&mut self, value: f32) -> &mut Self {
        if self.state.sensitivity.get_val() != Some(value) {
            self.state.sensitivity.set(Some(value));
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Restore the default wheel multiplier derived from the live viewport extent.
    pub fn automatic_sensitivity(&mut self) -> &mut Self {
        if self.state.sensitivity.get_val().is_some() {
            self.state.sensitivity.set(None);
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Show decrement/increment SDF triangle endpoints over the shared scrollbar background.
    pub fn show_endpoints(&mut self, show: bool) -> &mut Self {
        if self.state.show_endpoints.get_val() != show {
            self.state.show_endpoints.set(show);
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Axis length of each endpoint's pointer hit target.
    pub fn endpoint_extent(&mut self, extent: f32) -> &mut Self {
        if self.state.endpoint_extent.get_val() != extent {
            self.state.endpoint_extent.set(extent);
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Set the square layout extent of each triangle glyph inside its larger hit target.
    pub fn arrow_extent(&mut self, extent: f32) -> &mut Self {
        if self.state.arrow_extent.get_val() != extent {
            self.state.arrow_extent.set(extent);
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Blank space between each endpoint hit target and the usable thumb rail.
    pub fn endpoint_gap(&mut self, gap: f32) -> &mut Self {
        if self.state.endpoint_gap.get_val() != gap {
            self.state.endpoint_gap.set(gap);
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Set the uniform SDF rounding radius for both endpoint triangles.
    pub fn arrow_corner_radius(&mut self, radius: f32) -> &mut Self {
        self.decrement_arrow.corner_radius(radius);
        self.increment_arrow.corner_radius(radius);
        self
    }

    /// Content-space distance applied by one endpoint activation.
    pub fn line_step(&mut self, step: f32) -> &mut Self {
        if self.state.line_step.get_val() != step {
            self.state.line_step.set(step);
            self.root.get_base().request_redraw();
        }
        self
    }

    /// Set a content-space page increment for track presses. None uses the viewport extent.
    pub fn page_step(&mut self, step: Option<f32>) -> &mut Self {
        if self.state.page_step.get_val() != step {
            self.state.page_step.set(step);
            self.root.get_base().request_redraw();
        }
        self
    }

    pub fn enable_spring(&mut self, elasticity: f32) -> anyhow::Result<()> {
        anyhow::ensure!(
            elasticity.is_finite() && elasticity > 0.0,
            "ScrollBar spring elasticity must be finite and positive, got {elasticity}"
        );
        self.state.spring.set(Some(SpringState::new(elasticity)));
        self.root.get_base().request_redraw();
        Ok(())
    }

    /// Replace a complete measured metric set and clamp once against its new range.
    ///
    /// Validation precedes every write. Updating viewport and content separately can otherwise
    /// erase a valid offset against a transient old range during a growing layout.
    pub fn set_metrics(
        &mut self,
        viewport: (f32, f32),
        content: (f32, f32),
        rail: Option<(f32, f32)>,
    ) -> anyhow::Result<()> {
        self.apply_metrics(viewport, content, rail)?;
        self.state.mark_measured(true, true);
        Ok(())
    }

    fn apply_metrics(
        &mut self,
        viewport: (f32, f32),
        content: (f32, f32),
        rail: Option<(f32, f32)>,
    ) -> anyhow::Result<()> {
        let active = self
            .state
            .geometry_with_sizes::<D>(viewport, rail, content)?
            .is_some();
        let old_viewport = self.state.viewport_size.get_val();
        let changed = old_viewport != viewport
            || self.state.content_size.get_val() != content
            || self.state.rail_size.get_val() != rail;
        if changed {
            self.state.cancel_press();
        }
        self.state.viewport_size.set_if_changed(viewport);
        self.state.content_size.set_if_changed(content);
        self.state.rail_size.set_if_changed(rail);
        self.state.clamp_offset::<D>();
        if D::viewport(old_viewport) != D::viewport(viewport)
            && let Some(mut spring) = self.state.spring.get_val()
        {
            if D::viewport(viewport) == 0.0 {
                spring.overscroll = 0.0;
                spring.spring_offset = 0.0;
            } else {
                spring.set_overscroll(spring.overscroll, D::viewport(viewport));
            }
            self.state.spring.set(Some(spring));
        }
        self.sync_visual_visibility(active);
        if changed {
            self.root.get_base().request_redraw();
        }
        Ok(())
    }

    pub fn set_content_size(&mut self, content_size: (f32, f32)) -> anyhow::Result<()> {
        self.apply_metrics(
            self.state.viewport_size.get_val(),
            content_size,
            self.state.rail_size.get_val(),
        )?;
        self.state.mark_measured(false, true);
        Ok(())
    }

    pub fn set_viewport_size(&mut self, viewport_size: (f32, f32)) -> anyhow::Result<()> {
        self.apply_metrics(
            viewport_size,
            self.state.content_size.get_val(),
            self.state.rail_size.get_val(),
        )?;
        self.state.mark_measured(true, false);
        Ok(())
    }

    /// Override the painted rail independently from the content viewport used for scroll math.
    pub fn set_rail_size(&mut self, rail_size: (f32, f32)) -> anyhow::Result<()> {
        self.apply_metrics(
            self.state.viewport_size.get_val(),
            self.state.content_size.get_val(),
            Some(rail_size),
        )
    }

    /// Offset the whole painted and interactive rail from its owner in local layout coordinates.
    /// This leaves viewport extents and the controller's physical offset unchanged.
    pub fn set_rail_origin(&mut self, origin: (f32, f32)) -> anyhow::Result<bool> {
        use crate::elements::geometry::finite;
        finite(origin.0, "ScrollBar.rail_origin.x")?;
        finite(origin.1, "ScrollBar.rail_origin.y")?;
        if self.rail_origin == origin {
            return Ok(false);
        }
        self.rail_origin = origin;
        self.root.get_base().request_redraw();
        Ok(true)
    }

    /// Restore the policy where the painted rail follows the content viewport size.
    pub fn reset_rail_size(&mut self) -> anyhow::Result<()> {
        self.apply_metrics(
            self.state.viewport_size.get_val(),
            self.state.content_size.get_val(),
            None,
        )
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod validation_tests;

#[cfg(test)]
mod logical_position_tests;
