//! CSS retargeting metadata. The existing Motion playback still samples every segment.
use gfx_motion::{Sample, Transition, transition::Animation};

#[derive(Clone, Copy)]
pub(crate) struct CssReversal<T> {
    adjusted_start: T,
    pub(crate) factor: f64,
}

impl<T: Copy + PartialEq> CssReversal<T> {
    pub(crate) fn new(start: T) -> Self {
        Self {
            adjusted_start: start,
            factor: 1.0,
        }
    }

    pub(crate) fn retarget(self, end: T, current: T, next: T, progress: f64) -> Self {
        if next == self.adjusted_start {
            Self {
                adjusted_start: end,
                factor: (progress * self.factor + (1.0 - self.factor))
                    .abs()
                    .clamp(0.0, 1.0),
            }
        } else {
            Self::new(current)
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct CssTween {
    start: f64,
    reversal: CssReversal<f64>,
}

impl CssTween {
    pub(super) fn eligible(transition: Transition) -> bool {
        matches!(transition.animation, Animation::Tween { .. })
            && transition.playback.repeat == Some(0)
    }

    pub(super) fn retarget(start: f64, target: f64, previous: Option<(Self, f64, Sample)>) -> Self {
        let mut reversal = CssReversal::new(start);
        if let Some((old, end, sample)) = previous
            && !sample.done
        {
            // For a two-keyframe scalar tween, the accepted value yields the exact easing
            // progress up to floating-point precision. It also covers eased overshoot.
            let span = end - old.start;
            let progress = (sample.value - old.start) / span;
            if span.is_finite() && progress.is_finite() {
                reversal = old.reversal.retarget(end, start, target, progress);
            }
        }
        Self { start, reversal }
    }

    pub(super) fn transition(self, mut authored: Transition) -> Transition {
        let Animation::Tween { duration, .. } = &mut authored.animation else {
            return authored;
        };
        *duration *= self.reversal.factor;
        // CSS shortens a negative delay along with the active duration. A positive delay
        // remains the authored wait before the reverse transition starts.
        if authored.playback.delay < 0.0 {
            return authored.delay(authored.playback.delay * self.reversal.factor);
        }
        authored
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_css_reversals_keep_history_and_shorten_only_negative_delay() {
        let outgoing = CssTween::retarget(1.0, 0.0, None);
        let incoming = CssTween::retarget(
            0.75,
            1.0,
            Some((
                outgoing,
                0.0,
                Sample {
                    value: 0.75,
                    velocity: 0.0,
                    done: false,
                },
            )),
        );
        let outgoing_again = CssTween::retarget(
            0.875,
            0.0,
            Some((
                incoming,
                1.0,
                Sample {
                    value: 0.875,
                    velocity: 0.0,
                    done: false,
                },
            )),
        );
        let shortened = outgoing_again.transition(gfx_motion::tween(800.0).delay(-80.0));
        assert!(matches!(
            shortened.animation,
            Animation::Tween {
                duration: 700.0,
                ..
            }
        ));
        assert_eq!(shortened.playback.delay, -70.0);
        assert_eq!(
            outgoing_again
                .transition(gfx_motion::tween(800.0).delay(80.0))
                .playback
                .delay,
            80.0
        );
        assert!(!CssTween::eligible(gfx_motion::spring()));
        let mut repeated = gfx_motion::tween(800.0);
        repeated.playback.repeat = Some(1);
        assert!(!CssTween::eligible(repeated));
    }
}
