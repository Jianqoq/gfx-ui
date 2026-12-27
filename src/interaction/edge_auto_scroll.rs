use crate::motion::Ease;
use std::{cell::Cell, rc::Rc, time::Duration};

use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    motion::binding::{BindingId, BindingRepeat, NumberMotion, property::Keyframe},
    scene::event_ctx::EventCtx,
};

const DEFAULT_EDGE_EXTENT: f32 = 32.0;
const DEFAULT_MAX_SPEED: f32 = 720.0;

/// Axes along which continuous edge auto-scroll may operate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeScrollAxis {
    Horizontal,
    Vertical,
    Both,
}

/// Validated geometry and motion policy for [`EdgeAutoScroll`].
/// Numeric fields are private; Default and the checked setters are their only constructors.
#[derive(Clone, Copy)]
pub struct EdgeAutoScrollOptions {
    axis: EdgeScrollAxis,
    edge_extent: f32,
    max_speed: f32,
    area: Option<ElementId>,
}

impl Default for EdgeAutoScrollOptions {
    fn default() -> Self {
        Self {
            axis: EdgeScrollAxis::Both,
            edge_extent: DEFAULT_EDGE_EXTENT,
            max_speed: DEFAULT_MAX_SPEED,
            area: None,
        }
    }
}

impl EdgeAutoScrollOptions {
    pub fn axis(mut self, axis: EdgeScrollAxis) -> Self {
        self.axis = axis;
        self
    }

    /// Set the edge zone without changing a finite authored subpixel extent.
    ///
    /// # Errors
    /// Rejects nonfinite or nonpositive values before a runtime can be constructed.
    pub fn edge_extent(mut self, pixels: f32) -> anyhow::Result<Self> {
        anyhow::ensure!(
            pixels.is_finite() && pixels > 0.0,
            "EdgeAutoScroll.edge_extent must be finite and positive, got {pixels}"
        );
        self.edge_extent = pixels;
        Ok(self)
    }

    /// Set the maximum speed; zero explicitly disables motion.
    ///
    /// # Errors
    /// Rejects nonfinite or negative speed.
    pub fn max_speed(mut self, pixels_per_second: f32) -> anyhow::Result<Self> {
        self.max_speed =
            crate::elements::geometry::non_negative(pixels_per_second, "EdgeAutoScroll.max_speed")?;
        Ok(self)
    }

    /// Measure edge proximity against `area` rather than the animation owner.
    pub fn area(mut self, area: &impl Widget) -> Self {
        self.area = Some(area.id());
        self
    }
}

struct EdgeAutoScrollState {
    velocity: Cell<(f32, f32)>,
    position: Cell<Option<(f32, f32)>>,
    last_progress: Cell<f32>,
    running: Cell<bool>,
    ticked: Cell<bool>,
    frame_errors: crate::errors::FrameErrorReporter,
    scroll_by: Rc<dyn Fn(f32, f32) -> anyhow::Result<()>>,
}

impl EdgeAutoScrollState {
    fn sample(&self, progress: f32) {
        match self.tick(progress) {
            Ok(()) => self.frame_errors.clear(),
            Err(error) => self.frame_errors.report(error),
        }
    }

    fn tick(&self, progress: f32) -> anyhow::Result<()> {
        if !self.running.get() {
            return Ok(());
        }
        let previous = self.last_progress.get();
        let elapsed = if progress >= previous {
            progress - previous
        } else {
            progress + 1.0 - previous
        };
        let (x, y) = self.velocity.get();
        (self.scroll_by)(x * elapsed, y * elapsed)?;
        self.last_progress.set(progress);
        self.ticked.set(true);
        Ok(())
    }

    fn reset(&self) -> bool {
        let was_running = self.running.replace(false);
        self.velocity.set((0.0, 0.0));
        self.position.set(None);
        self.last_progress.set(0.0);
        self.ticked.set(false);
        // The operation is no longer active. Its permanent animation template must not keep a
        // cancelled callback failure alive and poison later frames until widget destruction.
        self.frame_errors.clear();
        was_running
    }
}

/// Binding-driven continuous scrolling for a stationary captured edge drag.
///
/// Call [`Self::update`] for each pointer sample and [`Self::stop`] when the gesture ends. The
/// callback receives content-pixel deltas on the framework animation timeline, so subpixel motion
/// cannot lose the next frame merely because the painted scroll offset has not changed yet.
#[derive(Clone)]
pub struct EdgeAutoScroll {
    id: BindingId,
    trigger: NumberMotion,
    state: Rc<EdgeAutoScrollState>,
    options: EdgeAutoScrollOptions,
    area: ElementId,
}

impl EdgeAutoScroll {
    pub fn build(
        ctx: &mut BuildContext<'_>,
        owner: &impl Widget,
        options: EdgeAutoScrollOptions,
        scroll_by: impl Fn(f32, f32) -> anyhow::Result<()> + 'static,
    ) -> Self {
        let state = Rc::new(EdgeAutoScrollState {
            velocity: Cell::new((0.0, 0.0)),
            position: Cell::new(None),
            last_progress: Cell::new(0.0),
            running: Cell::new(false),
            ticked: Cell::new(false),
            frame_errors: ctx.error_reporter(),
            scroll_by: Rc::new(scroll_by),
        });
        let callback_state = Rc::clone(&state);
        let (id, trigger) = ctx
            .motion_manager
            .binding(owner.id(), Duration::from_secs(1))
            .easing(Ease::Linear)
            .repeat(BindingRepeat::Repeat, None)
            .property(
                [
                    Keyframe {
                        time: 0.0,
                        value: 0.0.into(),
                    },
                    Keyframe {
                        time: 1.0,
                        value: 1.0.into(),
                    },
                ],
                move |progress| callback_state.sample(progress),
            )
            .build_with_trigger();
        Self {
            id,
            trigger,
            state,
            options,
            area: options.area.unwrap_or_else(|| owner.id()),
        }
    }

    /// Update the retained pointer and start, retarget, or stop edge motion from current geometry.
    ///
    /// # Errors
    /// A failed live size lookup or invalid pointer/target geometry stops motion and returns its
    /// actual error. An unpublished area remains an ordinary inactive domain.
    pub fn update<E>(&self, ctx: &mut EventCtx<'_, E>, position: (f32, f32)) -> anyhow::Result<()> {
        let Some(origin) = ctx.global_pos(self.area) else {
            self.stop(ctx);
            return Ok(());
        };
        let size = match ctx.size(self.area) {
            Ok(size) => size,
            Err(error) => {
                self.stop(ctx);
                return Err(error);
            }
        };
        let result = self.update_from_geometry(ctx, position, origin, size);
        if result.is_err() {
            self.stop(ctx);
        }
        result
    }

    fn update_from_geometry<E>(
        &self,
        ctx: &mut EventCtx<'_, E>,
        position: (f32, f32),
        origin: (f32, f32),
        size: (f32, f32),
    ) -> anyhow::Result<()> {
        let local = (
            f64::from(position.0) - f64::from(origin.0),
            f64::from(position.1) - f64::from(origin.1),
        );
        let velocity = edge_velocity(
            local,
            size,
            self.options.axis,
            self.options.edge_extent,
            self.options.max_speed,
        )?;
        if velocity == (0.0, 0.0) {
            self.stop(ctx);
            return Ok(());
        }

        self.state.position.set(Some(position));
        self.state.velocity.set(velocity);
        if !self.state.running.replace(true) {
            self.state.frame_errors.clear();
            self.state.last_progress.set(0.0);
            self.state.ticked.set(false);
            // A callback-safe cancellation may still be queued after disabling and re-enabling a
            // component. Retire it before starting this new captured-pointer transaction.
            ctx.cancel_animation(self.id);
            ctx.forward_animation(self.id);
        }
        Ok(())
    }

    /// Stop immediately from an event callback.
    pub fn stop<E>(&self, ctx: &mut EventCtx<'_, E>) {
        self.state.reset();
        ctx.cancel_animation(self.id);
    }

    /// Stop from a callback without an [`EventCtx`].
    ///
    /// The motion callback becomes inert synchronously; the trigger retires the manager timeline
    /// at the start of its next update.
    pub fn cancel(&self) {
        if self.state.reset() {
            self.trigger.cancel();
        }
    }

    /// Stop immediately during component setup or teardown.
    pub fn stop_from_build(&self, ctx: &mut BuildContext<'_>) {
        self.state.reset();
        ctx.motion_manager.cancel_animation(self.id);
    }

    /// Remove this runtime when its dynamic owner is replaced before ordinary widget teardown.
    pub fn retire(&self, ctx: &mut BuildContext<'_>) {
        self.state.reset();
        ctx.motion_manager.remove_animation_id(self.id);
    }

    /// Return the retained pointer once after an animation tick.
    ///
    /// Scroll-dependent hit testing can consume this after translated layout has committed.
    pub fn take_tick_position(&self) -> Option<(f32, f32)> {
        self.state
            .ticked
            .replace(false)
            .then(|| self.state.position.get())
            .flatten()
    }
}

fn edge_velocity(
    position: (f64, f64),
    size: (f32, f32),
    axis: EdgeScrollAxis,
    edge_extent: f32,
    max_speed: f32,
) -> anyhow::Result<(f32, f32)> {
    anyhow::ensure!(
        position.0.is_finite() && position.1.is_finite(),
        "EdgeAutoScroll local pointer must be finite"
    );
    crate::elements::geometry::validate_size(size)?;
    if size.0 == 0.0 || size.1 == 0.0 {
        return Ok((0.0, 0.0));
    }
    // Authored edge/speed were checked before construction. f64 keeps a positive subpixel
    // half-extent positive, so no epsilon rail or invalid-input substitution is required.
    let max_speed = f64::from(max_speed);
    let component = |position: f64, extent: f32| {
        let extent = f64::from(extent);
        let edge = f64::from(edge_extent).min(extent * 0.5);
        if position < edge {
            -max_speed * (1.0 - position.max(0.0) / edge)
        } else if position > extent - edge {
            max_speed * (1.0 - (extent - position).max(0.0) / edge)
        } else {
            0.0
        }
    };
    let velocity = match axis {
        EdgeScrollAxis::Horizontal => (component(position.0, size.0), 0.0),
        EdgeScrollAxis::Vertical => (0.0, component(position.1, size.1)),
        EdgeScrollAxis::Both => (component(position.0, size.0), component(position.1, size.1)),
    };
    Ok((velocity.0 as f32, velocity.1 as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_a_failed_scroll_retires_its_frame_error_and_late_samples() {
        let frame_errors = crate::testing::with_build_context(|ctx| ctx.error_reporter());
        let calls = Rc::new(Cell::new(0));
        let captured = calls.clone();
        let state = EdgeAutoScrollState {
            velocity: Cell::new((400.0, 0.0)),
            position: Cell::new(Some((100.0, 10.0))),
            last_progress: Cell::new(0.0),
            running: Cell::new(true),
            ticked: Cell::new(false),
            frame_errors: frame_errors.clone(),
            scroll_by: Rc::new(move |_, _| {
                captured.set(captured.get() + 1);
                anyhow::bail!("scroll failed");
            }),
        };
        state.sample(0.25);
        assert!(frame_errors.check().is_err());
        assert!(state.reset());
        assert!(frame_errors.check().is_ok());
        state.sample(0.5);
        assert_eq!(calls.get(), 1);
        assert!(!state.ticked.get());
    }

    #[test]
    fn invalid_authored_motion_options_fail_before_runtime_construction() {
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(
                EdgeAutoScrollOptions::default()
                    .edge_extent(invalid)
                    .is_err()
            );
        }
        for invalid in [-1.0, f32::NAN, f32::INFINITY] {
            assert!(EdgeAutoScrollOptions::default().max_speed(invalid).is_err());
        }
        assert_eq!(
            EdgeAutoScrollOptions::default()
                .edge_extent(1.0e-20)
                .unwrap()
                .edge_extent,
            1.0e-20
        );
        assert_eq!(
            EdgeAutoScrollOptions::default()
                .max_speed(0.0)
                .unwrap()
                .max_speed,
            0.0
        );
    }

    #[test]
    fn empty_targets_are_inactive_but_invalid_target_values_are_errors() {
        assert_eq!(
            edge_velocity(
                (0.0, 0.0),
                (100.0, 0.0),
                EdgeScrollAxis::Horizontal,
                32.0,
                100.0
            )
            .unwrap(),
            (0.0, 0.0)
        );
        assert!(
            edge_velocity(
                (f64::NAN, 0.0),
                (100.0, 100.0),
                EdgeScrollAxis::Horizontal,
                32.0,
                100.0
            )
            .is_err()
        );
        assert!(
            edge_velocity(
                (0.0, 0.0),
                (100.0, -1.0),
                EdgeScrollAxis::Horizontal,
                32.0,
                100.0
            )
            .is_err()
        );
    }

    #[test]
    fn subpixel_targets_use_their_actual_edge_zone_without_an_epsilon_floor() {
        for extent in [1.0e-20_f32, 10.0] {
            let velocity = edge_velocity(
                (0.0, f64::from(extent) * 0.5),
                (extent, extent),
                EdgeScrollAxis::Both,
                32.0,
                100.0,
            )
            .unwrap();
            assert_eq!(velocity, (-100.0, 0.0));
        }
    }

    #[test]
    fn callback_failure_does_not_commit_a_successful_tick_or_lose_retry_time() {
        let fail = Rc::new(Cell::new(true));
        let fail_callback = fail.clone();
        let delta = Rc::new(Cell::new(0.0));
        let captured = delta.clone();
        let state = EdgeAutoScrollState {
            velocity: Cell::new((400.0, 0.0)),
            position: Cell::new(Some((100.0, 10.0))),
            last_progress: Cell::new(0.0),
            running: Cell::new(true),
            ticked: Cell::new(false),
            frame_errors: crate::testing::with_build_context(|ctx| ctx.error_reporter()),
            scroll_by: Rc::new(move |x, _| {
                anyhow::ensure!(!fail_callback.get(), "scroll transport failed");
                captured.set(x);
                Ok(())
            }),
        };
        assert!(state.tick(0.25).is_err());
        assert_eq!(state.last_progress.get(), 0.0);
        assert!(!state.ticked.get());
        fail.set(false);
        state.tick(0.25).unwrap();
        assert_eq!(delta.get(), 100.0);
        assert!(state.ticked.get());
    }

    #[test]
    fn velocity_is_zero_in_the_center_and_proportional_at_edges() {
        assert_eq!(
            edge_velocity(
                (50.0, 50.0),
                (100.0, 100.0),
                EdgeScrollAxis::Both,
                20.0,
                400.0,
            )
            .unwrap(),
            (0.0, 0.0)
        );
        assert_eq!(
            edge_velocity(
                (10.0, 95.0),
                (100.0, 100.0),
                EdgeScrollAxis::Both,
                20.0,
                400.0,
            )
            .unwrap(),
            (-200.0, 300.0)
        );
    }

    #[test]
    fn velocity_clamps_for_small_empty_and_non_finite_targets() {
        assert_eq!(
            edge_velocity(
                (2.5, 5.0),
                (10.0, 10.0),
                EdgeScrollAxis::Horizontal,
                32.0,
                100.0,
            )
            .unwrap(),
            (-50.0, 0.0)
        );
        assert_eq!(
            edge_velocity((0.0, 0.0), (0.0, 0.0), EdgeScrollAxis::Both, 32.0, 100.0,).unwrap(),
            (0.0, 0.0)
        );
        assert!(
            edge_velocity(
                (f64::NAN, 0.0),
                (100.0, f32::INFINITY),
                EdgeScrollAxis::Both,
                32.0,
                100.0
            )
            .is_err()
        );
    }

    #[test]
    fn reset_makes_late_animation_samples_inert() {
        let deltas = Rc::new(Cell::new((0.0, 0.0)));
        let captured = Rc::clone(&deltas);
        let state = EdgeAutoScrollState {
            velocity: Cell::new((400.0, 0.0)),
            position: Cell::new(Some((100.0, 10.0))),
            last_progress: Cell::new(0.0),
            running: Cell::new(true),
            ticked: Cell::new(false),
            frame_errors: crate::testing::with_build_context(|ctx| ctx.error_reporter()),
            scroll_by: Rc::new(move |x, y| {
                captured.set((x, y));
                Ok(())
            }),
        };

        state.tick(0.25).unwrap();
        assert_eq!(deltas.get(), (100.0, 0.0));
        assert!(state.ticked.get());

        state.reset();
        state.tick(0.5).unwrap();
        assert_eq!(deltas.get(), (100.0, 0.0));
        assert!(!state.ticked.get());
    }
}
