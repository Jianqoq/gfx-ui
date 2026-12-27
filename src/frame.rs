mod callback;
pub use callback::FrameCallbackTrigger;
pub(crate) use callback::FrameCallbacks;

use crate::errors::FrameRetryReason;

pub(crate) const MAX_FRAME_STABILIZATION_ATTEMPTS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FrameDeferReason {
    Timeout,
    Occluded,
    // Native WSI preflight or acquisition no longer matches the prepared viewport.
    #[cfg(feature = "vulkan")]
    Outdated,
}

/// Result of one non-blocking frame attempt.
///
/// `Deferred` preserves work when the native surface cannot present. `Retry` is expected
/// stabilization control flow. CPU recording produces an explicit `Recording` outcome, which
/// enters this frame protocol before coordination.
#[derive(Debug)]
pub(crate) enum FrameAttempt<T> {
    Complete(T),
    Deferred(FrameDeferReason),
    Retry(FrameRetryReason),
}

impl<T> FrameAttempt<T> {
    pub(crate) fn map<U>(self, map: impl FnOnce(T) -> U) -> FrameAttempt<U> {
        match self {
            Self::Complete(output) => FrameAttempt::Complete(map(output)),
            Self::Deferred(reason) => FrameAttempt::Deferred(reason),
            Self::Retry(reason) => FrameAttempt::Retry(reason),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FrameTransaction<T> {
    Presented(T),
    Deferred(FrameDeferReason),
}
