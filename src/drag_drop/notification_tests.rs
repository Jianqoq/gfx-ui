use super::*;
use crate::errors::{AppError, TeardownErrors};

#[test]
fn target_and_source_cleanup_failures_are_both_inspectable() {
    let target: DragCallback<&str> = Rc::new(|_| {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "target denied").into())
    });
    let source: DragCallback<&str> = Rc::new(|_| {
        Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "source closed").into())
    });
    let event = drag_event(
        DragDropPhase::Failed,
        DragEventSource {
            payload: Rc::new("payload"),
            source: ElementId::new(1),
            grab_offset: None,
        },
        None,
        (0.0, 0.0),
        None,
        None,
    );
    let left = DragDropEvent {
        phase: DragDropPhase::Left,
        target: Some(ElementId::new(2)),
        ..event.clone()
    };
    let error = notify_cancellation_callbacks(Some(&target), Some(&left), Some(&source), &event)
        .unwrap_err();
    let failures = error.downcast_ref::<TeardownErrors>().unwrap().errors();
    let kinds = failures
        .iter()
        .map(|error| match error {
            AppError::Other(error) => error.downcast_ref::<std::io::Error>().unwrap().kind(),
            _ => panic!("expected original callback IO error"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::BrokenPipe
        ]
    );
}

#[test]
fn cleanup_success_preserves_primary_error_and_failure_appends_every_cause() {
    let primary = || {
        anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "primary denied",
        ))
    };
    let error = TeardownErrors::with_cleanup(primary(), Ok(()));
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    let mut cleanup = TeardownErrors::default();
    cleanup.record_error(anyhow::anyhow!("target cleanup failed").into());
    cleanup.record_error(anyhow::anyhow!("source cleanup failed").into());
    let error = TeardownErrors::with_cleanup(primary(), cleanup.finish_anyhow());
    let failures = error.downcast_ref::<TeardownErrors>().unwrap().errors();
    assert_eq!(failures.len(), 3);
    assert!(failures[0].to_string().contains("primary denied"));
    assert!(failures[1].to_string().contains("target cleanup failed"));
    assert!(failures[2].to_string().contains("source cleanup failed"));
}
