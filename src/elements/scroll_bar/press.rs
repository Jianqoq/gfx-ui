//! Classic press-to-scroll gestures share the scrollbar's committed geometry and Motion clock.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gfx_motion::{AnimationHandle, Ease, tween};

use super::{
    ScrollAxis, ScrollBar, controller::apply_state_offset, geometry::ScrollBarGeometry,
    state::ScrollBarState,
};
use crate::{
    build::{BuildContext, Widget},
    input::MouseButton,
    interaction::{PointerButtonChange, PointerButtonObserver, PointerObserver},
};

/// Timing for pointer-initiated steps and the linear motion of a held scrollbar part.
#[derive(Clone, Copy)]
pub struct ScrollBarPressMotion {
    pub step_duration: Duration,
    pub step_easing: Ease,
    pub hold_delay: Duration,
    /// Hold velocity in multiples of the initial line or page step per second.
    pub steps_per_second: f64,
}

#[derive(Clone, Copy)]
enum Part {
    Endpoint { forward: bool },
    Track { forward: bool },
}

impl Part {
    fn forward(self) -> bool {
        match self {
            Self::Endpoint { forward } | Self::Track { forward } => forward,
        }
    }
}

#[derive(Clone, Copy)]
struct Rail {
    origin: (f32, f32),
    size: (f32, f32),
    geometry: ScrollBarGeometry,
}

impl Rail {
    fn limit<D: ScrollAxis>(self, part: Part, pointer: (f32, f32), range: f64) -> Option<f64> {
        let local = (pointer.0 - self.origin.0, pointer.1 - self.origin.1);
        if !(0.0..self.size.0).contains(&local.0) || !(0.0..self.size.1).contains(&local.1) {
            return None;
        }
        let axis = D::cursor_pos(local.0, local.1);
        let endpoint = self.geometry.endpoint_extent;
        let track_end = D::viewport(self.size) - endpoint;
        match part {
            Part::Endpoint { forward: false } => (axis < endpoint).then_some(0.0),
            Part::Endpoint { forward: true } => (axis >= track_end).then_some(range),
            Part::Track { forward } => {
                let travel = self.geometry.thumb_travel();
                if !(endpoint..track_end).contains(&axis) || travel <= 0.0 {
                    return None;
                }
                // Invert the same travel used by painting and drag. A forward page stops
                // at the thumb's trailing edge; a backward page uses its leading edge.
                let edge = if forward {
                    self.geometry.thumb_len
                } else {
                    0.0
                };
                let fraction =
                    f64::from(axis - self.geometry.track_start - edge) / f64::from(travel);
                Some((fraction * range).clamp(0.0, range))
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Held {
    part: Part,
    pointer: (f32, f32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoldPhase {
    Waiting,
    Running,
    Paused,
}

pub(super) struct PressMotion {
    timing: Cell<ScrollBarPressMotion>,
    rail: Cell<Option<Rail>>,
    held: Cell<Option<Held>>,
    step: RefCell<Option<(f64, AnimationHandle)>>,
    hold: RefCell<Option<AnimationHandle>>,
    phase: Cell<HoldPhase>,
    elapsed: Cell<f64>,
    moves: PointerObserver,
    buttons: PointerButtonObserver,
}

impl PressMotion {
    pub fn place(&self, origin: (f32, f32), size: (f32, f32), geometry: ScrollBarGeometry) {
        self.rail.set(Some(Rail {
            origin,
            size,
            geometry,
        }));
    }

    pub fn cancel(&self) {
        self.release();
        self.finish_step();
    }

    fn finish_step(&self) {
        if let Some((_, step)) = self.step.borrow_mut().take() {
            step.retire();
        }
    }

    fn release(&self) {
        self.held.set(None);
        self.moves.set_enabled(false);
        self.buttons.set_enabled(false);
        if let Some(hold) = self.hold.borrow_mut().take() {
            hold.retire();
        }
    }

    fn reachable<D: ScrollAxis>(&self, state: &ScrollBarState) -> Option<bool> {
        let held = self.held.get()?;
        let rail = self.rail.get()?;
        let limit = rail.limit::<D>(held.part, held.pointer, f64::from(state.max_offset::<D>()))?;
        let position = state.logical_offset.get_val();
        let forward = held.part.forward();
        // Use the committed offset precision so a stopped thumb does not wake for a sub-ULP move.
        let available = if forward {
            (limit as f32) > position
        } else {
            (limit as f32) < position
        };
        available.then_some(forward)
    }

    fn follow_pointer<D: ScrollAxis>(
        &self,
        state: &ScrollBarState,
        pointer: (f32, f32),
    ) -> anyhow::Result<()> {
        let Some(mut held) = self.held.get() else {
            return Ok(());
        };
        held.pointer = pointer;
        self.held.set(Some(held));
        if self.phase.get() != HoldPhase::Waiting {
            self.set_running(self.reachable::<D>(state).is_some())?;
        }
        Ok(())
    }

    fn set_running(&self, running: bool) -> Result<(), gfx_motion::Error> {
        let next = if running {
            HoldPhase::Running
        } else {
            HoldPhase::Paused
        };
        if self.phase.replace(next) == next {
            return Ok(());
        }
        if let Some(hold) = self.hold.borrow().as_ref() {
            if running {
                hold.play()?;
            } else {
                hold.pause()?;
            }
        }
        Ok(())
    }

    fn sample_hold<D: ScrollAxis>(
        &self,
        state: &ScrollBarState,
        seconds: f64,
        velocity: f64,
    ) -> Result<(), gfx_motion::Error> {
        let delta = (seconds - self.elapsed.replace(seconds)).max(0.0) * velocity;
        let Some(forward) = self.reachable::<D>(state) else {
            return self.set_running(false);
        };
        // A queued sample may follow a pause. Consume its phase without replaying that motion.
        if self.phase.get() != HoldPhase::Paused {
            let current = f64::from(state.logical_offset.get_val());
            let range = f64::from(state.max_offset::<D>());
            let offset = if forward {
                current + delta
            } else {
                current - delta
            };
            // Commit the crossing sample before pausing. The pressed track changes
            // as the painted thumb comes under the pointer.
            let offset = offset.clamp(0.0, range);
            apply_state_offset(state, offset as f32);
            if self.reachable::<D>(state).is_none() {
                return self.set_running(false);
            }
        }
        if self.phase.get() == HoldPhase::Waiting {
            self.phase.set(HoldPhase::Running);
        }
        Ok(())
    }

    fn start<D: ScrollAxis>(
        self: &Rc<Self>,
        ctx: &mut BuildContext<'_>,
        owner: crate::ids::ElementId,
        state: &ScrollBarState,
        part: Part,
        pointer: (f32, f32),
    ) -> anyhow::Result<()> {
        let timing = self.timing.get();
        state.validate_parameters()?;
        let step = match part {
            Part::Endpoint { .. } => state.line_step.get_val(),
            Part::Track { .. } => state
                .page_step
                .get_val()
                .unwrap_or_else(|| D::viewport(state.viewport_size.get_val())),
        };
        let start = f64::from(state.logical_offset.get_val());
        // A second press retargets the step that is already in flight. Using the
        // displayed sample as its destination would lose part of the first click.
        let pending = self
            .step
            .borrow()
            .as_ref()
            .map_or(start, |(target, _)| *target);
        let range = f64::from(state.max_offset::<D>());
        let step = f64::from(step);
        let destination = (if part.forward() {
            pending + step
        } else {
            pending - step
        })
        .clamp(0.0, range);
        self.cancel();
        if destination == start {
            return Ok(());
        }
        let velocity = step * timing.steps_per_second;
        anyhow::ensure!(
            velocity.is_finite(),
            "scrollbar hold velocity must be finite"
        );
        let initial = tween(timing.step_duration.as_secs_f64() * 1000.0).easing(timing.step_easing);
        let initial_generator = initial.generator(start, destination, 0.0)?;
        let mut hold = tween(1000.0)
            .easing(Ease::Linear)
            .delay(timing.hold_delay.as_secs_f64() * 1000.0);
        hold.playback.repeat = None;
        let hold_generator = hold.generator(0.0, 1.0, 0.0)?;
        let mut motion = ctx.motion(owner)?;
        let finish = Rc::downgrade(self);
        let initial_state = state.clone();
        let initial_handle = motion.register(
            initial_generator,
            initial,
            move |sample, _| {
                apply_state_offset(&initial_state, sample.value as f32);
                Ok(())
            },
            Some(Box::new(move || {
                if let Some(press) = finish.upgrade() {
                    press.finish_step();
                }
            })),
        )?;
        let retained = Rc::downgrade(self);
        let hold_state = state.clone();
        let hold_handle = motion.register_with_phase(
            hold_generator,
            hold,
            move |sample, _, phase| {
                if !phase.delayed
                    && let Some(press) = retained.upgrade()
                {
                    press.sample_hold::<D>(
                        &hold_state,
                        phase.iteration as f64 + sample.value,
                        velocity,
                    )?;
                }
                Ok(())
            },
            None,
        );
        let hold_handle = match hold_handle {
            Ok(handle) => handle,
            Err(error) => {
                initial_handle.retire();
                return Err(error);
            }
        };
        self.held.set(Some(Held { part, pointer }));
        self.phase.set(HoldPhase::Waiting);
        self.elapsed.set(0.0);
        self.step.replace(Some((destination, initial_handle)));
        self.hold.replace(Some(hold_handle));
        self.moves.set_enabled(true);
        self.buttons.set_enabled(true);
        Ok(())
    }
}

impl<D: ScrollAxis> ScrollBar<D> {
    /// Animate left-button line and page presses. Discrete semantic activation remains immediate.
    /// Move, release, focus loss and capture cancellation use native pointer observations.
    pub fn set_press_motion(
        &mut self,
        ctx: &mut BuildContext<'_>,
        timing: ScrollBarPressMotion,
    ) -> anyhow::Result<()> {
        ctx.validate_widget_owner(self)?;
        anyhow::ensure!(
            timing.step_duration <= timing.hold_delay
                && timing.steps_per_second.is_finite()
                && timing.steps_per_second > 0.0,
            "scrollbar hold must start after the step and have finite positive speed"
        );
        if let Some(press) = self.state.press_motion.borrow().as_ref() {
            press.cancel();
            press.timing.set(timing);
            return Ok(());
        }

        let owner = self.id();
        let state = self.state.clone();
        let moves = ctx.pointer_observer(owner, move |pointer| {
            if let Some(press) = state.press_motion.borrow().as_ref() {
                press.follow_pointer::<D>(&state, pointer.position)?;
            }
            Ok(())
        })?;
        let state = self.state.clone();
        let buttons = ctx.pointer_button_observer(owner, move |event| {
            let shared = state.press_motion.borrow();
            let Some(press) = shared.as_ref() else {
                return Ok(());
            };
            match event.change {
                PointerButtonChange::Released {
                    button: MouseButton::Left,
                    ..
                } => press.release(),
                PointerButtonChange::Cancelled {
                    button: None | Some(MouseButton::Left),
                } => press.cancel(),
                _ => {}
            }
            Ok(())
        })?;
        let press = Rc::new(PressMotion {
            timing: Cell::new(timing),
            rail: Cell::new(None),
            held: Cell::new(None),
            step: RefCell::default(),
            hold: RefCell::default(),
            phase: Cell::new(HoldPhase::Waiting),
            elapsed: Cell::new(0.0),
            moves,
            buttons,
        });
        for (target, direction) in [
            (&mut self.decrement_target, Some(false)),
            (&mut self.increment_target, Some(true)),
            (&mut self.rail_target, None),
        ] {
            let state = self.state.clone();
            let press = press.clone();
            target.on_mouse_down(ctx, MouseButton::Left, move |event| {
                let pointer = (event.event.x, event.event.y);
                let part = if let Some(forward) = direction {
                    Part::Endpoint { forward }
                } else {
                    let axis = D::cursor_pos(pointer.0, pointer.1);
                    let (start, end) = state.thumb_axis_range.get_val();
                    if (start..=end).contains(&axis) {
                        return Ok(());
                    }
                    Part::Track {
                        forward: axis > end,
                    }
                };
                press.start::<D>(&mut event.build_context()?, owner, &state, part, pointer)
            });
        }
        self.state.press_motion.replace(Some(press));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{elements::scroll_bar::ScrollHorizontal, testing::with_build_context};

    #[test]
    fn held_page_stops_at_the_thumb_and_resumes_without_replaying_paused_motion() {
        with_build_context(|ctx| {
            type Axis = ScrollHorizontal;
            let mut bar = ScrollBar::<Axis>::build(ctx).unwrap();
            bar.show_endpoints(true)
                .endpoint_extent(18.0)
                .round_thumb_length(true);
            bar.set_metrics((180.0, 0.0), (660.0, 0.0), Some((180.0, 15.0)))
                .unwrap();
            bar.set_press_motion(
                ctx,
                ScrollBarPressMotion {
                    step_duration: Duration::from_millis(150),
                    step_easing: Ease::Linear,
                    hold_delay: Duration::from_millis(250),
                    steps_per_second: 20.0,
                },
            )
            .unwrap();
            let press = bar.state.press_motion.borrow().as_ref().unwrap().clone();
            let geometry = bar.state.geometry::<Axis>().unwrap().unwrap();
            press.place((5.0, 10.0), (180.0, 15.0), geometry);
            press
                .start::<Axis>(
                    ctx,
                    bar.id(),
                    &bar.state,
                    Part::Track { forward: true },
                    (130.0, 17.0),
                )
                .unwrap();

            // The sample that brings the thumb under the pointer is committed whole.
            // Subsequent samples may not move the scroll position until re-entry.
            press.step.borrow().as_ref().unwrap().1.seek(150.0).unwrap();
            ctx.motion_manager.update_animations().unwrap();
            assert_eq!(bar.controller().logical_offset(), 180.0);
            let old_limit = press
                .rail
                .get()
                .unwrap()
                .limit::<Axis>(Part::Track { forward: true }, (130.0, 17.0), 480.0)
                .unwrap();
            press
                .sample_hold::<Axis>(&bar.state, 0.038, 3600.0)
                .unwrap();
            let stopped = f64::from(bar.controller().logical_offset());
            assert!((stopped - 316.8).abs() < 0.001);
            assert!(stopped > old_limit);
            assert!(press.phase.get() == HoldPhase::Paused);

            press
                .follow_pointer::<Axis>(&bar.state, (155.0, 0.0))
                .unwrap();
            press.sample_hold::<Axis>(&bar.state, 0.45, 3600.0).unwrap();
            assert_eq!(f64::from(bar.controller().logical_offset()), stopped);
            press
                .follow_pointer::<Axis>(&bar.state, (155.0, 20.0))
                .unwrap();
            press.sample_hold::<Axis>(&bar.state, 0.46, 3600.0).unwrap();
            assert!((f64::from(bar.controller().logical_offset()) - stopped - 36.0).abs() < 0.001);

            let active = press.hold.borrow().as_ref().unwrap().clone();
            press.release();
            assert!(!active.is_alive());
            assert!(!press.moves.is_enabled());
            assert!(!press.buttons.is_enabled());

            bar.controller().reset();
            let endpoint = Part::Endpoint { forward: true };
            let point = (183.0, 17.0);
            press
                .start::<Axis>(ctx, bar.id(), &bar.state, endpoint, point)
                .unwrap();
            press.release();
            press.step.borrow().as_ref().unwrap().1.seek(60.0).unwrap();
            ctx.motion_manager.update_animations().unwrap();
            assert!((0.0..40.0).contains(&bar.controller().logical_offset()));
            press
                .start::<Axis>(ctx, bar.id(), &bar.state, endpoint, point)
                .unwrap();
            press.release();
            press.step.borrow().as_ref().unwrap().1.seek(150.0).unwrap();
            ctx.motion_manager.update_animations().unwrap();
            assert_eq!(bar.controller().logical_offset(), 80.0);
        });
    }
}
