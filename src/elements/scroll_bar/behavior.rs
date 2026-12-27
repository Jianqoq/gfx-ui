use super::{
    ScrollAxis, ScrollBar, automatic_wheel_sensitivity,
    controller::scroll_state_by,
    state::{DragState, ScrollBarState},
};
use crate::{
    elements::geometry::{finite, non_negative},
    interaction::component_event::{DragStarted, Dragging, ScrollBy, Wheel},
    scene::event_ctx::EventCtx,
};

pub(super) struct ScrollConsumption {
    pub visual_changed: bool,
    pub consumed: f64,
    pub fully_consumed: bool,
}

impl ScrollConsumption {
    pub(super) fn consumed_device_delta(&self, device_delta: f32, sensitivity: f32) -> f32 {
        if self.fully_consumed {
            device_delta
        } else {
            (self.consumed / f64::from(sensitivity)) as f32
        }
    }
}

impl<D: ScrollAxis> ScrollBar<D> {
    pub(super) fn wheel_sensitivity(state: &ScrollBarState) -> anyhow::Result<f32> {
        match state.sensitivity.get_val() {
            Some(value) => finite(value, "ScrollBar.sensitivity"),
            None => automatic_wheel_sensitivity(D::viewport(state.viewport_size.get_val())),
        }
    }

    pub(super) fn handle_drag_started(
        state: &ScrollBarState,
        event: &DragStarted,
    ) -> anyhow::Result<()> {
        state.validate_parameters()?;
        state.cancel_press();
        let start_cursor = finite(D::cursor_abs_started(event), "ScrollBar.drag_cursor")?;
        let logical_offset = state.logical_offset.get_val();
        let start_offset = state
            .spring
            .get_val()
            .map_or(f64::from(logical_offset), |spring| {
                spring.drag_start_offset(logical_offset)
            });
        state.drag_state.set(DragState {
            start_cursor,
            start_offset,
        });
        Ok(())
    }

    pub(super) fn handle_drag(state: &ScrollBarState, event: &Dragging) -> anyhow::Result<()> {
        let Some(geometry) = state.geometry::<D>()? else {
            return Ok(());
        };
        let thumb_travel = geometry.thumb_travel();
        if thumb_travel == 0.0 {
            return Ok(());
        }
        let cursor = finite(D::cursor_abs(event), "ScrollBar.drag_cursor")?;
        let drag_state = state.drag_state.get_val();
        let delta_cursor = f64::from(cursor) - f64::from(drag_state.start_cursor);
        let max = f64::from(state.max_offset::<D>());
        let raw = drag_state.start_offset + delta_cursor / f64::from(thumb_travel) * max;
        let logical = raw.clamp(0.0, max);
        if let Some(mut spring) = state.spring.get_val() {
            spring.set_overscroll(raw - logical, D::viewport(state.viewport_size.get_val()));
            state.spring.set(Some(spring));
        }
        state.logical_offset.set(logical.floor() as f32);
        Ok(())
    }

    pub(super) fn consume_content_delta(
        state: &ScrollBarState,
        delta: f64,
    ) -> anyhow::Result<ScrollConsumption> {
        let previous_visual = state.visual_offset();
        let consumed_offset = scroll_state_by::<D>(state, -delta)?;
        let fully_consumed = consumed_offset == -delta;
        Ok(ScrollConsumption {
            visual_changed: previous_visual != state.visual_offset(),
            consumed: if fully_consumed {
                delta
            } else {
                -consumed_offset
            },
            fully_consumed,
        })
    }

    pub(super) fn apply_content_delta(state: &ScrollBarState, delta: f64) -> anyhow::Result<bool> {
        Ok(Self::consume_content_delta(state, delta)?.visual_changed)
    }

    pub(super) fn apply_wheel_delta(
        state: &ScrollBarState,
        device_delta: f32,
    ) -> anyhow::Result<(bool, f32)> {
        let device_delta = finite(device_delta, "ScrollBar.wheel_delta")?;
        let sensitivity = Self::wheel_sensitivity(state)?;
        if sensitivity == 0.0 {
            return Ok((false, 0.0));
        }
        if device_delta != 0.0 {
            state.cancel_press();
        }
        let consumption =
            Self::consume_content_delta(state, f64::from(device_delta) * f64::from(sensitivity))?;
        Ok((
            consumption.visual_changed,
            consumption.consumed_device_delta(device_delta, sensitivity),
        ))
    }

    pub(super) fn handle_wheel(
        state: &ScrollBarState,
        event_ctx: &mut EventCtx<Wheel>,
    ) -> anyhow::Result<bool> {
        let (x, y) = event_ctx.remaining_delta();
        let (changed, consumed) = Self::apply_wheel_delta(state, D::delta(x, y))?;
        let (x, y) = D::delta_vector(consumed);
        event_ctx.consume_delta(x, y);
        Ok(changed)
    }

    pub(super) fn handle_scroll_by(
        state: &ScrollBarState,
        event_ctx: &mut EventCtx<ScrollBy>,
    ) -> anyhow::Result<bool> {
        let remaining = event_ctx.remaining_delta();
        if D::delta(remaining.0, remaining.1) != 0.0 {
            state.cancel_press();
        }
        let consumption =
            Self::consume_content_delta(state, f64::from(D::delta(remaining.0, remaining.1)))?;
        let consumed = D::delta_vector(consumption.consumed as f32);
        event_ctx.consume_delta(consumed.0, consumed.1);
        Ok(consumption.visual_changed)
    }

    pub(super) fn activate_endpoint(
        state: &ScrollBarState,
        increment: bool,
    ) -> anyhow::Result<bool> {
        let step = f64::from(non_negative(
            state.line_step.get_val(),
            "ScrollBar.line_step",
        )?);
        state.cancel_press();
        Self::apply_content_delta(state, if increment { -step } else { step })
    }

    pub(super) fn activate_background(state: &ScrollBarState, cursor: f32) -> anyhow::Result<bool> {
        finite(cursor, "ScrollBar.rail_cursor")?;
        let (thumb_start, thumb_end) = state.thumb_axis_range.get_val();
        let page = f64::from(non_negative(
            state
                .page_step
                .get_val()
                .unwrap_or_else(|| D::viewport(state.viewport_size.get_val())),
            "ScrollBar.page_step",
        )?);
        let delta = if cursor < thumb_start {
            page
        } else if cursor > thumb_end {
            -page
        } else {
            return Ok(false);
        };
        Self::apply_content_delta(state, delta)
    }
}
