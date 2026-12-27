use super::value::Value;
use crate::motion::{MotionPolicy, css_reversal::CssReversal};
use std::time::Duration;
pub(super) struct Frame {
    pub(super) current: Value,
    from: Value,
    pub(super) target: Value,
    reversal: CssReversal<Value>,
    progress: f32,
    pub(super) active: bool,
}
impl Frame {
    pub(super) fn new(value: Value) -> Self {
        Self {
            current: value,
            from: value,
            target: value,
            reversal: CssReversal::new(value),
            progress: 1.,
            active: false,
        }
    }
    pub(super) fn retarget(&mut self, next: Value, policy: MotionPolicy) -> Option<Duration> {
        if self.target == next && !matches!(policy, MotionPolicy::Instant) {
            return None;
        }
        let reversal =
            self.reversal
                .retarget(self.target, self.current, next, f64::from(self.progress));
        let duration = policy
            .duration()
            .map(|duration| duration.mul_f64(reversal.factor));
        if self.current == next || duration.is_none_or(|d| d.is_zero()) {
            self.current = next;
            self.from = next;
            self.target = next;
            self.reversal = CssReversal::new(next);
            self.progress = 1.;
            self.active = false;
            return None;
        }
        self.target = next;
        self.from = self.current;
        self.reversal = reversal;
        self.progress = 0.;
        self.active = true;
        duration
    }
    pub(super) fn sample(&mut self, progress: f32) -> bool {
        let previous = (self.current, self.active);
        self.progress = progress;
        self.current = self.from.mix(self.target, progress);
        // Eased progress may cross 1 before the timeline ends. Presentation is needed
        // precisely while its value differs from the live target, not while p < 1.
        previous != (self.current, self.active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_target_reverses_toward_its_actual_start_instead_of_the_abandoned_target() {
        let duration = Duration::from_secs(1);
        let policy = MotionPolicy::Animated(duration);
        let mut frame = Frame::new(Value::Number(0.0));
        frame.retarget(Value::Number(1.0), policy);
        frame.sample(0.5);
        frame.retarget(Value::Number(2.0), policy);
        frame.sample(0.25);
        assert_eq!(frame.current, Value::Number(0.875));
        assert_eq!(frame.retarget(Value::Number(1.0), policy), Some(duration));
    }
}
