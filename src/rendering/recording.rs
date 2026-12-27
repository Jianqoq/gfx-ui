//! CPU recording control flow. Expected preparation retries are distinct from failed work.
use crate::errors::{AppError, FrameRetryReason};
use std::ops::ControlFlow;

/// A completed paint value or an explicit stop, propagated by standard `ControlFlow` semantics.
pub type Recording<T = ()> = ControlFlow<RecordingStop, T>;

/// Why the current CPU recording pass cannot continue.
#[derive(Debug)]
pub enum RecordingStop {
    /// Expected preparation invalidation; repeat within the frame coordinator's fixed budget.
    Retry(FrameRetryReason),
    /// An actual paint/resource failure, preserving its application error and original source.
    Error(AppError),
}

/// Preserve a fallible paint operation's actual error while entering the recording protocol.
pub trait RecordingResultExt<T> {
    fn recording(self) -> Recording<T>;
}

impl<T, E: Into<AppError>> RecordingResultExt<T> for Result<T, E> {
    fn recording(self) -> Recording<T> {
        match self {
            Ok(value) => ControlFlow::Continue(value),
            Err(error) => ControlFlow::Break(RecordingStop::Error(error.into())),
        }
    }
}

/// Close a recording scope exactly once before propagating success, retry or a real failure.
pub trait RecordingScopeExt<T> {
    fn finish_scope(self, close: impl FnOnce() -> crate::errors::Result<()>) -> Recording<T>;
}
impl<T> RecordingScopeExt<T> for Recording<T> {
    fn finish_scope(self, close: impl FnOnce() -> crate::errors::Result<()>) -> Recording<T> {
        match self {
            Recording::Continue(value) => {
                close().recording()?;
                Recording::Continue(value)
            }
            Recording::Break(RecordingStop::Retry(reason)) => {
                close().recording()?;
                Recording::Break(RecordingStop::Retry(reason))
            }
            Recording::Break(RecordingStop::Error(error)) => match close() {
                Ok(()) => Recording::Break(RecordingStop::Error(error)),
                Err(cleanup) => {
                    let mut errors = crate::errors::TeardownErrors::default();
                    errors.record_error(error);
                    errors.record_error(cleanup);
                    // A declared recording failure remains a failure even if a caller supplied
                    // an empty aggregate. Never turn Error into Continue while closing a scope.
                    Recording::Break(RecordingStop::Error(anyhow::Error::new(errors).into()))
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_retry_stops_later_work_without_becoming_an_error() {
        let mut later = false;
        let stopped = (|| {
            Recording::<()>::Break(RecordingStop::Retry(FrameRetryReason::HookInvalidatedFrame))?;
            later = true;
            Recording::Continue(())
        })();
        assert!(matches!(
            stopped,
            Recording::Break(RecordingStop::Retry(FrameRetryReason::HookInvalidatedFrame))
        ));
        assert!(!later);
    }

    #[test]
    fn successful_recording_preserves_values_and_real_failures_preserve_the_original_source() {
        assert!(matches!(
            Ok::<_, AppError>(42).recording(),
            Recording::Continue(42)
        ));
        let source = std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "paint resource denied",
        );
        let failed = Err::<(), _>(anyhow::Error::from(source)).recording();
        let Recording::Break(RecordingStop::Error(AppError::Other(error))) = failed else {
            panic!("expected actual paint error");
        };
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
    #[test]
    fn scopes_close_once_on_success_retry_and_real_failure() {
        use std::cell::Cell;
        let closed = Cell::new(0);
        let value = Recording::Continue(42).finish_scope(|| {
            closed.set(closed.get() + 1);
            Ok(())
        });
        assert!(matches!(value, Recording::Continue(42)));
        let retry =
            Recording::<()>::Break(RecordingStop::Retry(FrameRetryReason::HookInvalidatedFrame))
                .finish_scope(|| {
                    closed.set(closed.get() + 1);
                    Ok(())
                });
        assert!(matches!(
            retry,
            Recording::Break(RecordingStop::Retry(FrameRetryReason::HookInvalidatedFrame))
        ));
        let id = crate::ids::ElementId::new(103);
        let failed =
            Recording::<()>::Break(RecordingStop::Retry(FrameRetryReason::HookInvalidatedFrame))
                .finish_scope(|| {
                    closed.set(closed.get() + 1);
                    Err(AppError::InvalidTransform { id })
                });
        assert!(
            matches!(failed,Recording::Break(RecordingStop::Error(AppError::InvalidTransform{id:actual})) if actual==id)
        );
        assert_eq!(closed.get(), 3);
    }
    #[test]
    fn scope_failure_keeps_both_the_original_paint_error_and_close_error() {
        use std::cell::Cell;
        let closed = Cell::new(false);
        let render_id = crate::ids::ElementId::new(101);
        let close_id = crate::ids::ElementId::new(102);
        let result = Recording::<()>::Break(RecordingStop::Error(AppError::InvalidTransform {
            id: render_id,
        }))
        .finish_scope(|| {
            closed.set(true);
            Err(AppError::InvalidTransform { id: close_id })
        });
        assert!(closed.get());
        let Recording::Break(RecordingStop::Error(AppError::Other(error))) = result else {
            panic!("expected combined recording failure")
        };
        let errors = error
            .downcast_ref::<crate::errors::TeardownErrors>()
            .unwrap();
        assert_eq!(errors.errors().len(), 2);
    }
    #[test]
    fn declared_recording_errors_never_become_success_for_empty_error_aggregates() {
        let empty =
            || AppError::Other(anyhow::Error::new(crate::errors::TeardownErrors::default()));
        let clean = Recording::<()>::Break(RecordingStop::Error(empty())).finish_scope(|| Ok(()));
        assert!(matches!(clean, Recording::Break(RecordingStop::Error(_))));
        let failed =
            Recording::<()>::Break(RecordingStop::Error(empty())).finish_scope(|| Err(empty()));
        assert!(matches!(failed, Recording::Break(RecordingStop::Error(_))));
    }
}
