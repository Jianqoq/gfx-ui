//! A native wake is owned by its accepted deadline, not by an already queued OS message.
use std::time::Instant;

#[derive(Default)]
pub(super) struct RedrawDeadline(Option<Instant>);

impl RedrawDeadline {
    pub(super) fn schedule(&mut self, deadline: Instant) {
        self.0 = Some(deadline);
    }

    pub(super) fn cancel(&mut self) {
        self.0 = None;
    }

    pub(super) fn get(&self) -> Option<Instant> {
        self.0
    }

    pub(super) fn is_due(&self, now: Instant) -> bool {
        self.0.is_some_and(|deadline| deadline <= now)
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn take_due(&mut self, now: Instant) -> bool {
        if !self.is_due(now) {
            return false;
        }
        self.cancel();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn cancelled_or_replaced_deadlines_cannot_be_consumed_by_stale_wakes() {
        let now = Instant::now();
        let mut redraw = RedrawDeadline::default();
        assert!(!redraw.take_due(now));
        redraw.schedule(now);
        redraw.cancel();
        assert!(!redraw.take_due(now + Duration::from_secs(1)));
        redraw.schedule(now);
        let later = now + Duration::from_secs(2);
        redraw.schedule(later);
        assert!(!redraw.take_due(now + Duration::from_secs(1)));
        assert_eq!(redraw.get(), Some(later));
        assert!(redraw.take_due(later));
        assert_eq!(redraw.get(), None);
        assert!(!redraw.take_due(later + Duration::from_secs(1)));
    }
}
