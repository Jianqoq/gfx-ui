use crate::{
    build::Widget,
    elements::Rect,
    errors::TeardownErrors,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};

#[test]
fn erased_application_errors_preserve_context_and_the_typed_root_cause() {
    let original = anyhow::Error::from(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "invalid source",
    ))
    .context("decode")
    .context("prepare");
    let error = crate::errors::AppError::from(original);
    assert_eq!(error.to_string(), "prepare");
    let error = anyhow::Error::new(error);
    let causes = error.chain().map(ToString::to_string).collect::<Vec<_>>();
    assert!(causes.iter().any(|cause| cause == "decode"));
    assert!(error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::InvalidData)
    }));
}

#[test]
fn reactive_failures_block_frames_until_their_source_recovers() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        let invalid = StateCell::new(false);
        let reporter = ctx.error_reporter();
        let watch_reporter = reporter.clone();
        let _watch = invalid.watch(move |invalid| {
            if invalid {
                watch_reporter.report(anyhow::Error::from(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid reactive input",
                )));
            } else {
                watch_reporter.clear();
            }
        });
        ctx.redraw_signal.set(false);
        invalid.set(true);
        assert!(ctx.redraw_signal.get());
        for _ in 0..2 {
            let error = semantic_snapshot(root.as_mut(), ctx, (100.0, 100.0)).unwrap_err();
            let chain = anyhow::Error::from(error);
            assert!(chain.chain().any(|source| {
                source
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::InvalidData)
            }));
        }
        ctx.redraw_signal.set(false);
        invalid.set(false);
        assert!(ctx.redraw_signal.get());
        semantic_snapshot(root.as_mut(), ctx, (100.0, 100.0)).unwrap();
    });
}

#[test]
fn failure_owners_replace_clear_and_retire_only_their_own_error() {
    with_build_context(|ctx| {
        let first = ctx.error_reporter();
        let second = first.new_owner();
        first.report(anyhow::anyhow!("first"));
        second.report(anyhow::anyhow!("second"));
        first.report(anyhow::anyhow!("updated first"));
        let crate::errors::AppError::Other(error) = ctx.scene.check_reactive_errors().unwrap_err()
        else {
            panic!("expected observed errors")
        };
        let errors = error.downcast_ref::<TeardownErrors>().unwrap();
        assert_eq!(
            errors
                .errors()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["updated first", "second"]
        );
        let retained = first.clone();
        drop(first);
        second.clear();
        assert_eq!(
            ctx.scene.check_reactive_errors().unwrap_err().to_string(),
            "updated first"
        );
        drop(retained);
        ctx.scene.check_reactive_errors().unwrap();
    });
}
