use super::*;
use crate::elements::Rect;

#[test]
fn cleanup_lookup_failure_preserves_owned_cleanup_and_original_errors() {
    crate::testing::with_build_context(|ctx| {
        let before_redraw = ctx.redraw_signal.get();
        let before_caret = *ctx.caret_blink_timer;
        let transaction = ctx.begin_candidate_transaction().unwrap();
        let mut candidate = Rect::build(ctx).unwrap();
        let id = candidate.id();
        candidate.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
        ctx.event_hooks.on_unmount(
            id,
            Box::new(move |ctx| {
                // An internal cleanup fault invalidates the token. The rollback driver must retain
                // its last known owner list, report this phase, and preserve every original cause.
                ctx.tree
                    .rollback_candidate_transaction(transaction.layout)?;
                ctx.redraw_signal.set(true);
                *ctx.caret_blink_timer = Some(Instant::now());
                Err(
                    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "cleanup denied")
                        .into(),
                )
            }),
        );
        let error = ctx.rollback_candidate_transaction(transaction).unwrap_err();
        let failures = error.downcast_ref::<TeardownErrors>().unwrap().errors();
        assert!(failures.iter().any(|error| match error {
            crate::errors::AppError::Other(source) =>
                source.downcast_ref::<std::io::Error>().is_some(),
            _ => false,
        }));
        assert!(failures.iter().any(|error| {
            error
                .to_string()
                .contains("candidate node lookup after cleanup")
        }));
        assert!(!ctx.tree.has_node(id));
        assert!(!ctx.event_hooks.on_clicked.contains_key(&id));
        assert_eq!(ctx.redraw_signal.get(), before_redraw);
        assert_eq!(*ctx.caret_blink_timer, before_caret);
    });
}

#[test]
fn external_model_owner_validation_respects_candidate_and_retired_ownership() {
    crate::testing::with_build_context(|ctx| {
        let committed = Rect::build(ctx).unwrap();
        let committed_id = committed.id();
        ctx.validate_owner(committed_id).unwrap();
        let transaction = ctx.begin_candidate_transaction().unwrap();
        assert!(
            ctx.validate_owner(committed_id).is_err(),
            "candidate could reconfigure an already committed model"
        );
        let candidate = Rect::build(ctx).unwrap();
        let candidate_id = candidate.id();
        ctx.validate_owner(candidate_id).unwrap();
        ctx.rollback_candidate_transaction(transaction).unwrap();
        assert!(
            ctx.validate_owner(candidate_id).is_err(),
            "retired candidate still authorized a model mutation"
        );
        ctx.validate_owner(committed_id).unwrap();
        ctx.remove(committed_id).unwrap();
        assert!(ctx.validate_owner(committed_id).is_err());
    });
}
