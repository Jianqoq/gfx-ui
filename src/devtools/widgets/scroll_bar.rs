//! Shared scrollbar styling and interaction visuals for component-owned scrolling surfaces.

use std::time::Duration;

use gfx_ui::{
    Color, MotionPolicy,
    build::{BuildContext, Widget},
    elements::{ScrollAxis, ScrollBar},
    props::BorderRadius,
    var::{CheckedDerivedCell, DerivedCell, StateCell},
};

mod motion;

pub(crate) use motion::ScrollBarMotion;

/// Controls when scrollbar chrome is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollBarVisibility {
    /// Keep the scrollbar chrome painted whenever the content overflows.
    #[default]
    Always,
    /// Paint the scrollbar while its ScrollArea is hovered or its viewport is wheel-scrolling.
    ///
    /// `show_delay` requires the pointer to remain over the ScrollArea before revealing it;
    /// leaving during that delay cancels the reveal. `hide_delay` independently delays
    /// disappearance. Wheel input uses the same delays and transition; the hide delay begins after
    /// the wheel gesture becomes idle.
    OnHover {
        transition: MotionPolicy,
        show_delay: Option<Duration>,
        hide_delay: Option<Duration>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollBarStyle {
    /// Painted cross-axis thickness while idle and during wheel-only scrolling.
    pub resting_thickness: f32,
    /// Painted cross-axis thickness on hover/drag, at least the resting thickness.
    pub hover_thickness: f32,
    /// Stable pointer extent, at least the hover thickness. This never animates.
    pub hit_thickness: f32,
    /// Transition used when the painted thickness moves between its resting and hover values.
    pub thickness_transition: MotionPolicy,
    /// Minimum thumb extent along the scrolling axis.
    pub min_thumb: f32,
    /// Corner radius shared by the rail and thumb.
    pub border_radius: f32,
    /// Policy controlling when scrollbar chrome is painted.
    pub visibility: ScrollBarVisibility,
}

impl Default for ScrollBarStyle {
    fn default() -> Self {
        Self {
            resting_thickness: 6.0,
            hover_thickness: 6.0,
            hit_thickness: 6.0,
            thickness_transition: MotionPolicy::Instant,
            min_thumb: 20.0,
            border_radius: 3.0,
            visibility: ScrollBarVisibility::Always,
        }
    }
}

impl ScrollBarStyle {
    pub(crate) fn validate(self) -> anyhow::Result<Self> {
        for (value, property) in [
            (self.resting_thickness, "ScrollBarStyle.resting_thickness"),
            (self.hover_thickness, "ScrollBarStyle.hover_thickness"),
            (self.hit_thickness, "ScrollBarStyle.hit_thickness"),
            (self.min_thumb, "ScrollBarStyle.min_thumb"),
            (self.border_radius, "ScrollBarStyle.border_radius"),
        ] {
            crate::devtools::widgets::geometry::non_negative(value, property)?;
        }
        anyhow::ensure!(
            self.hover_thickness >= self.resting_thickness,
            "scrollbar hover thickness must cover the resting thickness"
        );
        anyhow::ensure!(
            self.hit_thickness >= self.hover_thickness,
            "scrollbar hit thickness must cover the painted thickness"
        );
        Ok(self)
    }
}

/// Shared color and interaction state for component-owned scrollbars.
///
/// The fade is applied directly to the thumb, track, and endpoint brushes. It deliberately does
/// not use widget opacity, which would allocate a layer for simple solid-color primitives.
pub(crate) struct ScrollBarVisual {
    base_color: DerivedCell<Color>,
    color: CheckedDerivedCell<Color>,
    base_track_color: DerivedCell<Color>,
    track_color: CheckedDerivedCell<Color>,
    progress: StateCell<f32>,
    expansion_progress: StateCell<f32>,
    paint_thickness: CheckedDerivedCell<f32>,
    visibility: ScrollBarVisibility,
    thickness_transition: MotionPolicy,
    expands: bool,
}

impl ScrollBarVisual {
    fn new(ctx: &BuildContext) -> Self {
        let base_color = DerivedCell::new(Color::TRANSPARENT);
        let progress = StateCell::new(1.0);
        let color = CheckedDerivedCell::new(Color::TRANSPARENT, ctx.error_reporter());
        let base_track_color = DerivedCell::new(Color::TRANSPARENT);
        let track_color = CheckedDerivedCell::new(Color::TRANSPARENT, ctx.error_reporter());
        let expansion_progress = StateCell::new(0.0);
        let paint_thickness = CheckedDerivedCell::new(
            ScrollBarStyle::default().resting_thickness,
            ctx.error_reporter(),
        );
        bind_visible_color(&color, &base_color, &progress);
        bind_visible_color(&track_color, &base_track_color, &progress);
        Self {
            base_color,
            color,
            base_track_color,
            track_color,
            progress,
            expansion_progress,
            paint_thickness,
            visibility: ScrollBarVisibility::Always,
            thickness_transition: MotionPolicy::Instant,
            expands: false,
        }
    }

    pub(crate) fn attach<D: ScrollAxis>(
        scroll_bar: &mut ScrollBar<D>,
        ctx: &mut BuildContext,
    ) -> gfx_ui::errors::Result<Self> {
        let visual = Self::new(ctx);
        let (color, track, thickness) = (
            visual.color.clone(),
            visual.track_color.clone(),
            visual.paint_thickness.clone(),
        );
        ctx.on_unmount(scroll_bar.id(), move |_| {
            color.clear_bindings();
            track.clear_bindings();
            thickness.clear_bindings();
            Ok(())
        })?;
        scroll_bar.thumb.color(visual.color.as_state());
        scroll_bar.decrement_arrow.color(visual.color.as_state());
        scroll_bar.increment_arrow.color(visual.color.as_state());
        scroll_bar.background.color(visual.track_color.as_state());
        Ok(visual)
    }

    pub(crate) fn set_color(&self, color: Color) {
        self.base_color.clear_bindings();
        self.base_color.set(color);
    }

    pub(crate) fn bind_color(&self, color: &StateCell<Color>) {
        self.base_color.clear_bindings();
        self.base_color.bind_cell(color, |color| color);
    }

    pub(crate) fn set_track_color(&self, color: Color) {
        self.base_track_color.clear_bindings();
        self.base_track_color.set(color);
    }

    pub(crate) fn apply_style<D: ScrollAxis>(
        &mut self,
        scroll_bar: &mut ScrollBar<D>,
        style: ScrollBarStyle,
    ) {
        // Public style entry points validate before changing either axis or component state.
        self.apply_visibility(style.visibility);
        self.apply_thickness(style);
        scroll_bar
            .interaction_thickness(style.hit_thickness)
            .bind_paint_thickness(self.paint_thickness.as_state())
            .min_thumb(style.min_thumb);
        scroll_bar
            .thumb
            .border_radius(BorderRadius::all(style.border_radius));
        // The rail and thumb are one visual scrollbar. Rounding only the thumb leaves square
        // endpoints visible while the thumb fades in over a painted track.
        scroll_bar
            .background
            .border_radius(BorderRadius::all(style.border_radius));
    }

    fn apply_thickness(&mut self, style: ScrollBarStyle) {
        self.thickness_transition = style.thickness_transition;
        self.expands = style.hover_thickness > style.resting_thickness;
        self.expansion_progress.set_if_changed(0.0);
        let progress = self.expansion_progress.clone();
        self.paint_thickness
            .bind_eq([progress.dependency()], move || {
                thickness_at_progress(
                    style.resting_thickness,
                    style.hover_thickness,
                    progress.get_val(),
                )
            });
    }

    fn apply_visibility(&mut self, visibility: ScrollBarVisibility) {
        self.visibility = visibility;
        self.progress.set_if_changed(match visibility {
            ScrollBarVisibility::Always => 1.0,
            ScrollBarVisibility::OnHover { .. } => 0.0,
        });
    }

    pub(crate) fn wire<D: ScrollAxis>(
        &self,
        scroll_bar: &mut ScrollBar<D>,
        viewport: &mut impl Widget,
        ctx: &mut BuildContext,
    ) -> Option<ScrollBarMotion> {
        if self.visibility == ScrollBarVisibility::Always && !self.expands {
            return None;
        }

        let motion = ScrollBarMotion::new(
            ctx,
            // The viewport remains visible for the whole interaction. Owning delayed work on the
            // thumb would stall it if a resize removed overflow and hid the thumb mid-transition.
            viewport.id(),
            &self.progress,
            self.visibility,
            &self.expansion_progress,
            self.thickness_transition,
            self.expands,
        );
        let hover_areas = [viewport.id(), scroll_bar.id()];
        let show_motion = motion.clone();
        viewport.on_hovered(ctx, move |ctx| {
            show_motion.owner_pointer_enter(ctx);
            Ok(())
        });
        let hide_motion = motion.clone();
        viewport.on_hovered_out(ctx, move |ctx| {
            hide_motion.owner_pointer_leave_if_outside(ctx, &hover_areas, ctx.event.x, ctx.event.y);
            Ok(())
        });
        let show_motion = motion.clone();
        scroll_bar.on_hovered(ctx, move |ctx| {
            show_motion.scrollbar_pointer_enter(ctx);
            Ok(())
        });
        let hide_motion = motion.clone();
        let scrollbar_id = scroll_bar.id();
        scroll_bar.on_hovered_out(ctx, move |ctx| {
            hide_motion.scrollbar_pointer_leave_if_outside(
                ctx,
                scrollbar_id,
                &hover_areas,
                ctx.event.x,
                ctx.event.y,
            );
            Ok(())
        });
        let drag_motion = motion.clone();
        scroll_bar.thumb_target.on_drag_started(ctx, move |ctx| {
            drag_motion.drag_start(ctx);
            Ok(())
        });
        let drag_motion = motion.clone();
        let scrollbar_id = scroll_bar.id();
        scroll_bar.thumb_target.on_drag_ended(ctx, move |ctx| {
            drag_motion.drag_end_if_outside(
                ctx,
                scrollbar_id,
                &hover_areas,
                ctx.event.x,
                ctx.event.y,
            );
            Ok(())
        });
        let wheel_motion = motion.clone();
        let wheel_scroll = scroll_bar.controller();
        viewport.on_wheel(ctx, move |ctx| {
            // A viewport can own both axes. Gate activity by this axis's delta so a vertical wheel
            // does not reveal the horizontal thumb (or vice versa) merely because it can scroll.
            if has_scroll_activity(
                wheel_scroll.max_offset(),
                D::delta(ctx.event.delta_x, ctx.event.delta_y),
            )? {
                wheel_motion.wheel_activity(ctx);
            }
            Ok(())
        });
        let thumb_wheel_motion = motion.clone();
        let thumb_wheel_scroll = scroll_bar.controller();
        scroll_bar.on_wheel(ctx, move |ctx| {
            if has_scroll_activity(
                thumb_wheel_scroll.max_offset(),
                D::delta(ctx.event.delta_x, ctx.event.delta_y),
            )? {
                thumb_wheel_motion.wheel_activity(ctx);
            }
            Ok(())
        });
        Some(motion)
    }
}

fn has_scroll_activity(max_offset: f32, delta: f32) -> anyhow::Result<bool> {
    // max_offset comes from the checked ScrollController. Wheel deltas enter through the native
    // event boundary and must fail explicitly even if this axis has no overflow.
    crate::devtools::widgets::geometry::finite(delta, "ScrollBar.wheel_delta")?;
    Ok(delta != 0.0 && max_offset > 0.0)
}

fn bind_visible_color(
    output: &CheckedDerivedCell<Color>,
    base: &DerivedCell<Color>,
    progress: &StateCell<f32>,
) {
    let (base, progress) = (base.clone(), progress.clone());
    output.bind_eq([base.dependency(), progress.dependency()], move || {
        color_with_progress(base.get_val(), progress.get_val())
    });
}

fn color_with_progress(color: Color, progress: f32) -> anyhow::Result<Color> {
    let progress =
        crate::devtools::widgets::geometry::finite(progress, "ScrollBar.visibility_progress")?
            .clamp(0.0, 1.0);
    Ok(Color {
        a: (f32::from(color.a) * progress).round() as u8,
        ..color
    })
}

fn thickness_at_progress(resting: f32, hover: f32, progress: f32) -> anyhow::Result<f32> {
    let progress = f64::from(
        crate::devtools::widgets::geometry::finite(progress, "ScrollBar.expansion_progress")?
            .clamp(0.0, 1.0),
    );
    Ok(((1.0 - progress) * f64::from(resting) + progress * f64::from(hover)) as f32)
}

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod tests;
