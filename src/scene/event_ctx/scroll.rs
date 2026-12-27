use super::EventCtx;
use crate::interaction::component_event::{ScrollBy, Wheel};

fn consume_axis_delta(remaining: f32, consumed: f32) -> f32 {
    if !remaining.is_finite()
        || !consumed.is_finite()
        || remaining == 0.0
        || consumed == 0.0
        || remaining.signum() != consumed.signum()
    {
        return remaining;
    }
    if consumed.abs() >= remaining.abs() {
        0.0
    } else {
        remaining - consumed
    }
}

impl<Event> EventCtx<'_, Event> {
    fn remaining_scroll_delta(&self) -> (f32, f32) {
        self.remaining_scroll_delta
    }

    fn consume_scroll_delta(&mut self, consumed_x: f32, consumed_y: f32) {
        let (remaining_x, remaining_y) = self.remaining_scroll_delta;
        self.remaining_scroll_delta = (
            consume_axis_delta(remaining_x, consumed_x),
            consume_axis_delta(remaining_y, consumed_y),
        );
    }
}

impl EventCtx<'_, Wheel> {
    /// Device-wheel delta not yet consumed by an earlier handler on this propagation path.
    pub fn remaining_delta(&self) -> (f32, f32) {
        self.remaining_scroll_delta()
    }

    /// Consume device-wheel delta so only the unused remainder can reach a scrolling ancestor.
    /// Opposite-direction and non-finite values are ignored; over-consumption clamps to zero.
    pub fn consume_delta(&mut self, consumed_x: f32, consumed_y: f32) {
        self.consume_scroll_delta(consumed_x, consumed_y);
    }
}

impl EventCtx<'_, ScrollBy> {
    /// Semantic content-space delta not yet consumed by an earlier handler in this transaction.
    pub fn remaining_delta(&self) -> (f32, f32) {
        self.remaining_scroll_delta()
    }

    /// Consume semantic content-space delta before another controller handles the remainder.
    /// Opposite-direction and non-finite values are ignored; over-consumption clamps to zero.
    pub fn consume_delta(&mut self, consumed_x: f32, consumed_y: f32) {
        self.consume_scroll_delta(consumed_x, consumed_y);
    }
}

#[cfg(test)]
mod tests {
    use super::consume_axis_delta;

    #[test]
    fn scroll_consumption_preserves_only_a_same_direction_remainder() {
        assert_eq!(consume_axis_delta(10.0, 4.0), 6.0);
        assert_eq!(consume_axis_delta(-10.0, -4.0), -6.0);
        assert_eq!(consume_axis_delta(10.0, 10.0), 0.0);
        assert_eq!(consume_axis_delta(10.0, 20.0), 0.0);
        assert_eq!(consume_axis_delta(10.0, -4.0), 10.0);
        assert_eq!(consume_axis_delta(10.0, f32::NAN), 10.0);
    }
}
