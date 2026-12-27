//! Cloneable native callback failures preserve their original error chain across queued dispatch.
use std::{fmt, sync::Arc};

/// A poisoned native publication may contain partial state. Propagate the failure instead of
/// recovering its guard or unwinding through an OS callback, which aborts the process.
#[cfg(any(target_os = "windows", test))]
pub(super) fn native_state<'a, T>(
    state: &'a std::sync::Mutex<T>,
    description: &'static str,
) -> anyhow::Result<std::sync::MutexGuard<'a, T>> {
    state
        .lock()
        .map_err(|_| anyhow::anyhow!("native {description} mutex is poisoned"))
}

#[derive(Debug, thiserror::Error)]
#[error("native event loop is closed")]
pub(crate) struct EventLoopClosed;

#[derive(Clone, Debug)]
pub(crate) struct NativeFailure(Arc<anyhow::Error>);

impl From<anyhow::Error> for NativeFailure {
    fn from(error: anyhow::Error) -> Self {
        Self(Arc::new(error))
    }
}

impl fmt::Display for NativeFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.0.as_ref(), formatter)
    }
}

impl std::error::Error for NativeFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref().as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poisoned_native_state_reports_failure_without_recovering_its_partial_value() {
        let state = std::sync::Mutex::new(0);
        *native_state(&state, "regression state").unwrap() = 1;
        let result = std::panic::catch_unwind(|| {
            let mut value = state.lock().unwrap();
            *value = 2;
            panic!("interrupted native state update");
        });
        assert!(result.is_err());
        for _ in 0..2 {
            let error = native_state(&state, "regression state").unwrap_err();
            assert!(error.to_string().contains("regression state"));
            assert!(error.to_string().contains("poisoned"));
        }
    }

    #[test]
    fn queued_failure_clones_keep_the_original_typed_cause() {
        let failure = NativeFailure::from(
            anyhow::Error::new(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "native query rejected",
            ))
            .context("reading native geometry"),
        );
        let queued = failure.clone();
        drop(failure);
        let error = anyhow::Error::new(queued);
        assert!(format!("{error:#}").contains("reading native geometry"));
        assert!(error.chain().any(|cause| {
            cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|cause| cause.kind() == std::io::ErrorKind::PermissionDenied)
        }));
    }
}
