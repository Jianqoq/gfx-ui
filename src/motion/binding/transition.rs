use std::time::Duration;

/// Controls whether a visual response is applied synchronously or animated.
///
/// Wrap this type in [`Option`] when the visual response itself is optional. Keeping presence
/// separate from transition behavior lets the same type describe hover, press, focus, and other
/// visual feedback without coupling it to a widget's event policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionPolicy {
    /// Apply the target visual state synchronously.
    Instant,
    /// Interpolate to the target visual state over the supplied duration.
    Animated(Duration),
}

impl MotionPolicy {
    /// Resolve a zero-duration animation to the allocation-free instant path.
    pub const fn normalized(self) -> Self {
        match self {
            Self::Animated(Duration::ZERO) => Self::Instant,
            transition => transition,
        }
    }

    /// Return the effective animation duration, or [`None`] for the synchronous path.
    ///
    /// A zero-duration animation is synchronous, so callers can use this method to avoid
    /// constructing animation-manager state that can never produce an intermediate frame.
    pub const fn duration(self) -> Option<Duration> {
        match self.normalized() {
            Self::Instant => None,
            Self::Animated(duration) => Some(duration),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_duration_animation_normalizes_to_instant() {
        assert_eq!(
            MotionPolicy::Animated(Duration::ZERO).normalized(),
            MotionPolicy::Instant
        );
    }

    #[test]
    fn normalization_preserves_every_other_transition() {
        let animated = MotionPolicy::Animated(Duration::from_millis(120));
        assert_eq!(MotionPolicy::Instant.normalized(), MotionPolicy::Instant);
        assert_eq!(animated.normalized(), animated);
    }

    #[test]
    fn duration_excludes_synchronous_transitions() {
        let duration = Duration::from_millis(120);
        assert_eq!(MotionPolicy::Instant.duration(), None);
        assert_eq!(MotionPolicy::Animated(Duration::ZERO).duration(), None);
        assert_eq!(MotionPolicy::Animated(duration).duration(), Some(duration));
    }
}
