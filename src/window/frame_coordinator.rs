use std::{cell::Cell, num::NonZeroUsize, ops::ControlFlow};

use crate::{
    errors::AppError,
    frame::{FrameAttempt, FrameTransaction, MAX_FRAME_STABILIZATION_ATTEMPTS},
};

/// Owns retry, abort, and stalled-frame state for one window.
///
/// Keeping this state together prevents renderer, UI, and platform scheduling paths from each
/// interpreting a different representation of the same frame transaction.
#[derive(Default)]
pub(crate) struct FrameCoordinator {
    stalled: bool,
    // A stamp exists only while the pending count is non-zero. Preserve that invariant in the
    // representation so Option reuses the NonZeroUsize niche and WindowState stays within its
    // guarded call-stack budget.
    last_terminal_pending_stamp: Option<PendingDynamicMutationStamp>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PendingDynamicMutationStamp {
    generation: u64,
    pending_count: NonZeroUsize,
}

impl PendingDynamicMutationStamp {
    fn from_raw((generation, pending_count): (u64, usize)) -> Option<Self> {
        Some(Self {
            generation,
            pending_count: NonZeroUsize::new(pending_count)?,
        })
    }
}

impl FrameCoordinator {
    pub(crate) fn invalidate(&mut self) {
        self.stalled = false;
        self.last_terminal_pending_stamp = None;
    }

    /// Accept a queued redraw unless it belongs to the same already-stalled frame.
    pub(crate) fn begin_redraw(&mut self, newly_invalidated: bool) -> bool {
        if !self.stalled {
            return true;
        }
        if !newly_invalidated {
            return false;
        }
        self.stalled = false;
        true
    }

    pub(crate) fn run<C, T>(
        &mut self,
        context: &mut C,
        redraw_signal: &Cell<bool>,
        mut attempt: impl FnMut(&mut C, bool) -> crate::errors::Result<FrameAttempt<T>>,
        mut abort: impl FnMut(&mut C),
        mut pending_stamp_after_abort: impl FnMut(&C) -> Option<(u64, usize)>,
    ) -> crate::errors::Result<FrameTransaction<T>> {
        let mut run_attempt = |context: &mut C, advance_frame_inputs| {
            redraw_signal.set(false);
            let outcome = match attempt(context, advance_frame_inputs) {
                Ok(outcome) => outcome,
                Err(error) => {
                    abort(context);
                    // Restore a dynamic batch's wake if an earlier failing widget prevented
                    // traversal from reaching it. Repeated errors for the same stamp stay quiet.
                    if let Some(stamp) = pending_stamp_after_abort(context)
                        .and_then(PendingDynamicMutationStamp::from_raw)
                    {
                        if self.last_terminal_pending_stamp != Some(stamp) {
                            redraw_signal.set(true);
                        }
                        self.last_terminal_pending_stamp = Some(stamp);
                    }
                    return ControlFlow::Break(Err(error));
                }
            };
            match outcome {
                FrameAttempt::Complete(output) => {
                    // Keep invalidations raised after the renderer's recording barrier for the
                    // next frame, even though this transaction completed successfully.
                    self.stalled = false;
                    self.last_terminal_pending_stamp = None;
                    ControlFlow::Break(Ok(FrameTransaction::Presented(output)))
                }
                FrameAttempt::Deferred(reason) => {
                    redraw_signal.set(true);
                    self.stalled = false;
                    self.last_terminal_pending_stamp = None;
                    abort(context);
                    ControlFlow::Break(Ok(FrameTransaction::Deferred(reason)))
                }
                FrameAttempt::Retry(reason) => ControlFlow::Continue(reason),
            }
        };
        // One initial attempt plus at most 63 retries preserves the explicit 64-attempt bound.
        // A retry carries its reason, so the bounded loop has a real error result after exhaustion
        // rather than an unreachable tail or an invented/default retry reason.
        let mut last_retry = match run_attempt(context, true) {
            ControlFlow::Break(result) => return result,
            ControlFlow::Continue(reason) => reason,
        };
        for _ in 1..MAX_FRAME_STABILIZATION_ATTEMPTS {
            match run_attempt(context, false) {
                ControlFlow::Break(result) => return result,
                ControlFlow::Continue(reason) => last_retry = reason,
            }
        }
        redraw_signal.set(false);
        self.stalled = true;
        abort(context);
        Err(AppError::FrameDidNotStabilize {
            attempts: MAX_FRAME_STABILIZATION_ATTEMPTS,
            last_retry,
        })
    }

    #[cfg(test)]
    fn is_stalled(&self) -> bool {
        self.stalled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        errors::FrameRetryReason,
        frame::{FrameDeferReason, FrameTransaction},
        ids::ElementId,
    };

    #[derive(Default)]
    struct TestFrame {
        attempts: usize,
        aborted: bool,
    }

    #[test]
    fn pending_dynamic_stamp_reuses_the_nonzero_count_niche() {
        assert_eq!(
            std::mem::size_of::<Option<PendingDynamicMutationStamp>>(),
            std::mem::size_of::<PendingDynamicMutationStamp>()
        );
        assert_eq!(PendingDynamicMutationStamp::from_raw((7, 0)), None);
        assert_ne!(
            PendingDynamicMutationStamp::from_raw((7, 1)),
            PendingDynamicMutationStamp::from_raw((7, 2))
        );
        assert_ne!(
            PendingDynamicMutationStamp::from_raw((7, 1)),
            PendingDynamicMutationStamp::from_raw((8, 1))
        );
    }

    #[test]
    fn only_the_first_attempt_advances_animations() {
        let signal = Cell::new(true);
        let mut coordinator = FrameCoordinator::default();
        let mut frame = TestFrame::default();
        let mut advances = Vec::new();

        let output = coordinator
            .run(
                &mut frame,
                &signal,
                |frame, advance| {
                    frame.attempts += 1;
                    advances.push(advance);
                    if frame.attempts == 1 {
                        Ok(FrameAttempt::Retry(FrameRetryReason::HookInvalidatedFrame))
                    } else {
                        Ok(FrameAttempt::Complete(17))
                    }
                },
                |frame| frame.aborted = true,
                |_| None,
            )
            .unwrap();

        assert_eq!(output, FrameTransaction::Presented(17));
        assert_eq!(advances, [true, false]);
        assert!(!frame.aborted);
        assert!(!coordinator.is_stalled());
    }

    #[test]
    fn every_attempt_consumes_only_the_redraw_it_is_servicing() {
        let signal = Cell::new(true);
        let mut coordinator = FrameCoordinator::default();
        let mut frame = TestFrame::default();
        let mut observed = Vec::new();

        coordinator
            .run(
                &mut frame,
                &signal,
                |frame, _| {
                    observed.push(signal.get());
                    frame.attempts += 1;
                    if frame.attempts == 1 {
                        signal.set(true);
                        Ok(FrameAttempt::Retry(FrameRetryReason::HookInvalidatedFrame))
                    } else {
                        Ok(FrameAttempt::Complete(()))
                    }
                },
                |_| {},
                |_| None,
            )
            .unwrap();

        // The initial queued redraw and the invalidation raised by a rejected attempt are each
        // consumed immediately before their attempt. A completed attempt may instead leave new
        // next-frame work pending, as covered by the regression below.
        assert_eq!(observed, [false, false]);
        assert!(!signal.get());
    }

    #[test]
    fn successful_attempt_preserves_next_frame_invalidation_created_during_that_attempt() {
        let signal = Cell::new(true);
        let mut coordinator = FrameCoordinator::default();
        let mut frame = TestFrame::default();

        coordinator
            .run(
                &mut frame,
                &signal,
                |_, _| {
                    signal.set(true);
                    Ok(FrameAttempt::Complete(()))
                },
                |_| {},
                |_| None,
            )
            .unwrap();

        // Regression: a reactive write while recording can invalidate a sibling that was already
        // recorded. State subscriptions only raise this signal, so commit must leave it pending.
        assert!(signal.get());
    }

    #[test]
    fn unavailable_surface_defers_without_consuming_the_pending_frame() {
        let signal = Cell::new(true);
        let mut coordinator = FrameCoordinator::default();
        let mut frame = TestFrame::default();

        let outcome = coordinator
            .run(
                &mut frame,
                &signal,
                |_, _| Ok(FrameAttempt::<()>::Deferred(FrameDeferReason::Occluded)),
                |frame| frame.aborted = true,
                |_| None,
            )
            .unwrap();

        assert!(matches!(
            outcome,
            FrameTransaction::Deferred(FrameDeferReason::Occluded)
        ));
        assert!(signal.get());
        assert!(frame.aborted);
        assert!(!coordinator.is_stalled());
    }

    #[test]
    fn non_converging_frame_aborts_once_and_waits_for_new_work() {
        let signal = Cell::new(true);
        let mut coordinator = FrameCoordinator::default();
        let mut frame = TestFrame::default();

        let error = coordinator
            .run(
                &mut frame,
                &signal,
                |frame, _| {
                    frame.attempts += 1;
                    signal.set(true);
                    Ok(FrameAttempt::<()>::Retry(
                        FrameRetryReason::WidgetSceneNotUpdated {
                            widget: "Rect",
                            id: ElementId::new(7),
                        },
                    ))
                },
                |frame| frame.aborted = true,
                |_| Some((7, 1)),
            )
            .unwrap_err();

        assert!(matches!(
            error,
            AppError::FrameDidNotStabilize { attempts: 64, .. }
        ));
        assert_eq!(frame.attempts, 64);
        assert!(frame.aborted);
        // Pending work from the non-converging transaction must not defeat the bounded-stall
        // latch and create an infinite native redraw loop.
        assert!(!signal.get());
        assert!(coordinator.is_stalled());
        assert!(!coordinator.begin_redraw(false));
        assert!(coordinator.begin_redraw(true));
        assert!(!coordinator.is_stalled());
    }

    #[test]
    fn terminal_error_aborts_without_latching_the_scheduler() {
        let signal = Cell::new(true);
        let mut coordinator = FrameCoordinator::default();
        let mut frame = TestFrame::default();
        let id = ElementId::new(9);

        let error = coordinator
            .run(
                &mut frame,
                &signal,
                |_, _| Err::<FrameAttempt<()>, _>(AppError::InvalidTransform { id }),
                |frame| frame.aborted = true,
                |_| None,
            )
            .unwrap_err();

        assert!(matches!(error, AppError::InvalidTransform { id: actual } if actual == id));
        assert!(frame.aborted);
        assert!(!coordinator.is_stalled());
    }
}
