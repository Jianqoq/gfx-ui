use std::{cell::Cell, marker::PhantomData};

use super::{ScrollAxis, ScrollBar, state::ScrollBarState};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct MotionScrollMetrics {
    pub ready: bool,
    pub position: f64,
    pub container: f64,
    pub content: f64,
}

/// Cloneable control surface for deterministic programmatic scrolling.
///
/// Shares reactive state without retaining or borrowing the widget tree. Invalid motion returns
/// an error before changing state; finite motion is clipped to the committed scroll range.
#[derive(Clone)]
pub struct ScrollController<D> {
    pub(super) state: ScrollBarState,
    pub(super) phantom: PhantomData<D>,
}

pub(super) fn apply_state_offset(state: &ScrollBarState, offset: f32) -> bool {
    let previous_visual = state.visual_offset();
    if let Some(mut spring) = state.spring.get_val()
        && spring.overscroll != 0.0
    {
        spring.overscroll = 0.0;
        spring.spring_offset = 0.0;
        state.spring.set(Some(spring));
    }
    state.logical_offset.set_if_changed(offset);
    let visual_changed = previous_visual != state.visual_offset();
    // Logical offsets are consumed during layout, rather than through an element binding.
    if visual_changed {
        state.redraw_signal.set(true);
    }
    visual_changed
}

pub(super) fn scroll_state_by<D: ScrollAxis>(
    state: &ScrollBarState,
    delta: f64,
) -> anyhow::Result<f64> {
    anyhow::ensure!(
        delta.is_finite(),
        "ScrollBar delta must be finite, got {delta}"
    );
    if delta == 0.0 {
        return Ok(0.0);
    }
    let current = f64::from(state.logical_offset.get_val());
    let requested = current + delta;
    let next = requested.clamp(0.0, f64::from(state.max_offset::<D>()));
    apply_state_offset(state, next as f32);
    Ok(if next == requested {
        delta
    } else {
        next - current
    })
}

impl<D: ScrollAxis> ScrollController<D> {
    pub(crate) fn motion_metrics(&self) -> MotionScrollMetrics {
        let elastic = self
            .state
            .spring
            .get_val()
            .map_or(0.0, |spring| f64::from(spring.spring_offset));
        MotionScrollMetrics {
            ready: self.state.metrics_ready(),
            position: f64::from(self.state.logical_offset.get_val()) + elastic,
            container: f64::from(self.viewport_extent()),
            content: f64::from(self.content_extent()),
        }
    }
    pub(crate) fn motion_signal(&self) -> crate::var::DerivedCell<MotionScrollMetrics> {
        let control = self.clone();
        crate::var::DerivedCell::computed_eq(
            [
                self.state.logical_offset.dependency(),
                self.state.viewport_size.dependency(),
                self.state.content_size.dependency(),
                self.state.spring.dependency(),
                self.state.motion_readiness().dependency(),
            ],
            move || control.motion_metrics(),
        )
    }
    /// Pixel-aligned presentation position, including elastic displacement.
    pub fn offset(&self) -> f32 {
        self.state.visual_offset()
    }

    /// Exact committed content position, excluding elastic presentation displacement.
    /// Intent thresholds and anchor preservation must not use the rounded painted position.
    pub fn logical_offset(&self) -> f32 {
        self.state.logical_offset.get_val()
    }

    /// Observe exact content-position changes, including motion inside one painted pixel.
    /// Repeated values and elastic-only displacement do not notify. The returned handle owns
    /// cancellation; observing logical state alone does not schedule additional paint frames.
    pub fn watch_logical_offset(
        &self,
        callback: impl Fn(f32) + 'static,
    ) -> crate::var::WatchHandle {
        let observed = Cell::new(self.logical_offset());
        self.state.logical_offset.watch(move |offset| {
            if observed.replace(offset) != offset {
                callback(offset);
            }
        })
    }

    pub fn viewport_extent(&self) -> f32 {
        D::viewport(self.state.viewport_size.get_val())
    }

    pub fn content_extent(&self) -> f32 {
        D::content(self.state.content_size.get_val())
    }

    pub fn max_offset(&self) -> f32 {
        self.state.max_offset::<D>()
    }

    /// Set an explicit position, retiring spring displacement, and report a painted-pixel change.
    pub fn set_offset(&self, offset: f32) -> anyhow::Result<bool> {
        crate::elements::geometry::finite(offset, "ScrollBar.offset")?;
        self.state.cancel_press();
        Ok(apply_state_offset(
            &self.state,
            offset.clamp(0.0, self.max_offset()),
        ))
    }

    /// Return to the leading edge and retire spring displacement.
    pub fn reset(&self) -> bool {
        self.state.cancel_press();
        apply_state_offset(&self.state, 0.0)
    }

    /// Move right/down by a finite delta and return its actual clamped movement.
    pub fn scroll_by(&self, delta: f32) -> anyhow::Result<f32> {
        crate::elements::geometry::finite(delta, "ScrollBar.delta")?;
        if delta != 0.0 {
            self.state.cancel_press();
        }
        Ok(scroll_state_by::<D>(&self.state, f64::from(delta))? as f32)
    }

    /// Stop an animated pointer scroll before another input claims the position.
    pub fn cancel_pointer_press(&self) {
        self.state.cancel_press();
    }

    /// Apply a device-wheel delta using this axis's live sensitivity and range.
    ///
    /// Returns the amount consumed in device units with its original content-motion sign.
    /// A composite can use this when routing a wheel delta to a different axis.
    pub fn scroll_wheel(&self, delta: f32) -> anyhow::Result<f32> {
        let (_, consumed) = ScrollBar::<D>::apply_wheel_delta(&self.state, delta)?;
        Ok(consumed)
    }

    /// Observe pixel-aligned content-position updates without exposing mutable scrollbar state.
    pub fn watch_offset(&self, callback: impl Fn(f32) + 'static) -> crate::var::WatchHandle {
        let observed = Cell::new(self.offset());
        self.state.logical_offset.watch(move |offset| {
            let offset = offset.floor();
            if observed.replace(offset) != offset {
                callback(offset);
            }
        })
    }
}
