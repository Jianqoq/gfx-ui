use super::*;
use crate::testing::with_message_bus;

#[test]
fn child_scopes_isolate_cancellation_and_share_the_runtime_and_message_bus() {
    with_message_bus::<u32, _>(|sender, receiver| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let parent = AsyncExecutor::new(runtime.handle().clone(), sender.clone());
        let first = parent.child_scope();
        let second = parent.child_scope();
        let descendant = first.child_scope();
        let first_clone = first.clone();
        first_clone.global_cancel_token().cancel();
        assert!(first.global_cancel_token().is_cancelled());
        assert!(descendant.global_cancel_token().is_cancelled());
        assert!(!parent.global_cancel_token().is_cancelled());
        assert!(!second.global_cancel_token().is_cancelled());
        second.spawn(|sender| async move { sender.send(42_u32) });
        let value = runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    if let Ok(value) = receiver.try_recv::<u32>() {
                        break value;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap()
        });
        assert_eq!(value, 42);
        parent.global_cancel_token().cancel();
        assert!(second.global_cancel_token().is_cancelled());
        assert!(parent.child_scope().global_cancel_token().is_cancelled());
    });
}
