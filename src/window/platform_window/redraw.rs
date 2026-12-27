//! Framework paint epochs and owned native one-shot deadlines.
use super::*;

pub(super) fn next_redraw_epoch(current: u64) -> u64 {
    current.wrapping_add(1).max(1)
}

pub(super) fn mark_redraw_requested(pending: &AtomicU64, epoch: u64) -> bool {
    pending.swap(epoch, Ordering::AcqRel) == 0
}

pub(super) fn complete_redraw_request(pending: &AtomicU64, epoch: u64) -> bool {
    epoch != 0
        && pending
            .compare_exchange(epoch, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
}

pub(super) fn redraw_timer_delay_ms(deadline: Instant, now: Instant) -> u32 {
    deadline
        .saturating_duration_since(now)
        .as_nanos()
        .div_ceil(1_000_000)
        .clamp(
            u128::from(USER_TIMER_MINIMUM),
            u128::from(USER_TIMER_MAXIMUM),
        ) as u32
}

fn arm_native_timer(hwnd: HWND, deadline: Instant, now: Instant) -> anyhow::Result<()> {
    let delay = redraw_timer_delay_ms(deadline, now);
    if unsafe { SetTimer(Some(hwnd), REDRAW_TIMER_ID, delay, None) } == 0 {
        return Err(anyhow::Error::new(windows::core::Error::from_thread())
            .context("arming native redraw timer"));
    }
    Ok(())
}

impl WindowDispatch {
    pub(crate) fn consume_redraw_deadline(&self, hwnd: HWND, now: Instant) -> anyhow::Result<bool> {
        let mut deadline = native_state(&self.scheduled_redraw, "redraw deadline")?;
        // KillTimer leaves queued WM_TIMER messages intact. Only the current accepted deadline
        // owns a wake; a replaced future deadline cannot be consumed by an old queued message.
        if !deadline.is_due(now) {
            if let Some(next) = deadline.get() {
                // User32 caps long intervals. Rearm the remaining interval rather than waiting
                // another full capped period; an old early message still produces no frame.
                arm_native_timer(hwnd, next, now)?;
            }
            return Ok(false);
        }
        unsafe { KillTimer(Some(hwnd), REDRAW_TIMER_ID) }?;
        deadline.cancel();
        Ok(true)
    }

    pub(crate) fn retire_redraw_deadline(&self) {
        match native_state(&self.scheduled_redraw, "redraw deadline") {
            Ok(mut deadline) => deadline.cancel(),
            Err(error) => self.report_failure(error),
        }
    }
}

impl PlatformWindow {
    pub fn request_redraw(&self) {
        let hwnd = match self.live_hwnd("invalidating native client for redraw") {
            Ok(hwnd) => hwnd,
            Err(error) => {
                self.dispatch.report_failure(error);
                return;
            }
        };
        let (epoch, first_pending) = self.queue_redraw_request();
        if first_pending && !unsafe { InvalidateRect(Some(hwnd), None, false) }.as_bool() {
            complete_redraw_request(&self.dispatch.pending_redraw_epoch, epoch);
            // InvalidateRect documents Boolean failure, without promising GetLastError. Attaching
            // the thread's unrelated last error fabricated the cause of failed redraw requests.
            self.dispatch.report_failure(anyhow::anyhow!(
                "invalidating native client for redraw failed"
            ));
        }
    }

    fn queue_redraw_request(&self) -> (u64, bool) {
        let previous = self
            .dispatch
            .redraw_epoch
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                Some(next_redraw_epoch(current))
            })
            .expect("redraw epoch update is infallible");
        let epoch = next_redraw_epoch(previous);
        (
            epoch,
            mark_redraw_requested(&self.dispatch.pending_redraw_epoch, epoch),
        )
    }

    /// Preserve an occluded frame until the next native paint without spinning acquisitions.
    pub(crate) fn arm_redraw_for_next_paint(&self) {
        let _ = self.queue_redraw_request();
    }

    pub(crate) fn pending_redraw_epoch(&self) -> u64 {
        self.dispatch.pending_redraw_epoch.load(Ordering::Acquire)
    }

    pub(crate) fn complete_redraw_epoch(&self, epoch: u64) {
        complete_redraw_request(&self.dispatch.pending_redraw_epoch, epoch);
    }

    /// Keep a deferred frame alive through native message loops. Failure stays a failure rather
    /// than silently changing the requested deadline into an immediate redraw.
    pub(crate) fn request_redraw_at(&self, deadline: Instant) {
        let update = (|| -> anyhow::Result<()> {
            let hwnd = self.live_hwnd("arming native redraw timer")?;
            let mut pending = native_state(&self.dispatch.scheduled_redraw, "redraw deadline")?;
            arm_native_timer(hwnd, deadline, Instant::now())?;
            pending.schedule(deadline);
            Ok(())
        })();
        if let Err(error) = update {
            self.dispatch.report_failure(error);
        }
    }

    pub(crate) fn cancel_scheduled_redraw(&self) {
        let update = (|| -> anyhow::Result<()> {
            let mut pending = native_state(&self.dispatch.scheduled_redraw, "redraw deadline")?;
            if pending.get().is_some() {
                unsafe { KillTimer(Some(self.hwnd), REDRAW_TIMER_ID) }?;
                pending.cancel();
            }
            Ok(())
        })();
        if let Err(error) = update {
            self.dispatch.report_failure(error);
        }
    }
}
