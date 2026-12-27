use std::{cell::Cell, time::Instant};

use crate::build::WidgetTraceCollect;
use crate::{
    app::Window,
    build::Widget,
    elements::build::WidgetInit,
    window::{input_dispatch, multi_window::AppVisitor, window::WindowState},
};

mod window_event;

pub(crate) use window_event::WindowEventVisitor;

/// Schedule a coherent accessibility frame after application messages, whose handlers can mutate
/// arbitrary semantic state without touching a visual property.
pub(crate) struct AccessibilitySyncVisitor;

impl AppVisitor for AccessibilitySyncVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        window: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        self.visit_window(window);
        Ok(())
    }
}

impl AccessibilitySyncVisitor {
    fn visit_window<W: Widget + WidgetInit + 'static>(&self, window: &mut Window<W>) {
        if let Some(state) = &window.state {
            input_dispatch::request_accessibility_sync(&state.ui, &state.window);
        }
    }
}

pub(crate) struct IdleVisitor {
    pub earliest_wake: Option<Instant>,
    pub redraw_now: Instant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RedrawPacing {
    Idle,
    Now,
    At(Instant),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WindowPacing {
    redraw: RedrawPacing,
    next_wake: Option<Instant>,
}

fn pace_redraw(
    redraw_signal: &Cell<bool>,
    now: Instant,
    next_frame: Instant,
    needs_redraw: bool,
) -> RedrawPacing {
    if !needs_redraw {
        RedrawPacing::Idle
    } else if now >= next_frame {
        // Preserve the logical invalidation until the requested native paint enters the frame
        // transaction. The HWND token coalesces messages but cannot distinguish this request from
        // an older stale paint after the platform batch is reordered.
        redraw_signal.set(true);
        RedrawPacing::Now
    } else {
        // `take_redraw_requested` consumed the one-shot signal. Preserve it across the timed wait
        // or a fast-starting window can lose its only initial WM_PAINT and remain blank forever.
        redraw_signal.set(true);
        RedrawPacing::At(next_frame)
    }
}

impl AppVisitor for IdleVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        self.visit_window(slot)
    }
}

impl IdleVisitor {
    fn visit_window<W: Widget + WidgetInit + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        let Some(state) = &mut slot.state else {
            return Ok(());
        };
        schedule_window(state, self.redraw_now, &mut self.earliest_wake);

        Ok(())
    }
}

fn register_wake(earliest: &mut Option<Instant>, deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        *earliest = Some(earliest.map_or(deadline, |current| current.min(deadline)));
    }
}

fn window_pacing<W: Widget>(state: &mut WindowState<W>, now: Instant) -> Option<WindowPacing> {
    let ui = &mut state.ui;
    let next_frame = state.last_frame_time + state.frame_interval;
    let callback_schedule = ui.scene().frame_callbacks.schedule(now);
    let redraw_requested = ui.take_redraw_requested();
    if !state.frame_coordinator.begin_redraw(redraw_requested) {
        // Continuous animation/drag/caret sources describe the same failed frame. Only a new state
        // invalidation or resize may resume a window after the stabilization guard.
        return None;
    }
    let animation_schedule = ui.animation_schedule(now);
    let continuous = animation_schedule.continuous || ui.is_dragging();
    let caret_due = ui.update_caret();
    let redraw = pace_redraw(
        &ui.redraw_signal,
        now,
        next_frame,
        redraw_requested || continuous || caret_due || callback_schedule.ready,
    );
    let mut next_wake = animation_schedule.next_wake;
    register_wake(&mut next_wake, callback_schedule.next_wake);
    register_wake(&mut next_wake, ui.next_caret_toggle_time());
    if let RedrawPacing::At(deadline) = redraw {
        register_wake(&mut next_wake, Some(deadline));
    }
    Some(WindowPacing { redraw, next_wake })
}

fn schedule_window<W: Widget>(
    state: &mut WindowState<W>,
    redraw_now: Instant,
    earliest: &mut Option<Instant>,
) {
    let Some(pacing) = window_pacing(state, redraw_now) else {
        return;
    };
    if pacing.redraw == RedrawPacing::Now {
        state.window.request_redraw();
    }
    register_wake(earliest, pacing.next_wake);
}

pub(crate) struct AnyOpenVisitor {
    pub any_open: bool,
}

impl AppVisitor for AnyOpenVisitor {
    fn visit<W: Widget + WidgetInit + WidgetTraceCollect + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        self.visit_window(slot)
    }
}

impl AnyOpenVisitor {
    fn visit_window<W: Widget + WidgetInit + 'static>(
        &mut self,
        slot: &mut Window<W>,
    ) -> crate::errors::Result<()> {
        if slot.is_open() {
            self.any_open = true;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, time::Duration};

    use super::{RedrawPacing, pace_redraw};

    #[test]
    fn early_one_shot_redraw_survives_until_its_frame_deadline() {
        let signal = Cell::new(false);
        let now = std::time::Instant::now();
        let deadline = now + Duration::from_millis(7);

        assert_eq!(
            pace_redraw(&signal, now, deadline, true),
            RedrawPacing::At(deadline)
        );
        assert!(signal.get());
        signal.set(false);
        assert_eq!(
            pace_redraw(&signal, deadline, deadline, true),
            RedrawPacing::Now
        );
        assert!(signal.get());
    }
}
