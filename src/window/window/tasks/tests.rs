use super::*;
use crate::{testing::with_message_bus, window::platform_window::PlatformWindowId};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::runtime::{Builder, Runtime};

fn with_task(test: impl FnOnce(&Runtime, AsyncExecutor, UiAutomation)) {
    with_message_bus::<u32, _>(|sender, _| {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let executor = AsyncExecutor::new(runtime.handle().clone(), sender.clone());
        let automation = sender.ui_automation(PlatformWindowId::next().unwrap());
        test(&runtime, executor, automation);
    });
}
fn wait_count(runtime: &Runtime, counter: &AtomicUsize, expected: usize) {
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            while counter.load(Ordering::SeqCst) != expected {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    });
}

#[test]
fn cancelling_a_task_does_not_disable_later_starts_of_its_factory() {
    with_task(|runtime, executor, automation| {
        let completed = Arc::new(AtomicUsize::new(0));
        let observed = completed.clone();
        let mut task = Task::new(Box::new(move |_, _| {
            let observed = observed.clone();
            Box::pin(async move {
                tokio::task::yield_now().await;
                observed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        }));
        assert!(task.launch(1, &executor, automation.clone()));
        wait_count(runtime, &completed, 1);
        task.cancel();
        assert!(task.launch(1, &executor, automation));
        wait_count(runtime, &completed, 2);
        assert_eq!(
            completed.load(Ordering::SeqCst),
            2,
            "a restarted task needs a fresh cancellation token"
        );
    });
}

struct DropCounter(Arc<AtomicUsize>);
impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
#[test]
fn replacement_drop_and_scope_cancellation_drop_pending_runs() {
    with_task(|runtime, executor, automation| {
        let dropped = Arc::new(AtomicUsize::new(0));
        let observed = dropped.clone();
        let mut task = Task::new(Box::new(move |_, _| {
            let guard = DropCounter(observed.clone());
            Box::pin(async move {
                let _guard = guard;
                std::future::pending::<anyhow::Result<()>>().await
            })
        }));
        task.launch(1, &executor, automation.clone());
        let retired = task.active.clone().unwrap();
        task.launch(1, &executor, automation.clone());
        assert!(retired.is_cancelled());
        wait_count(runtime, &dropped, 1);
        executor.global_cancel_token().cancel();
        wait_count(runtime, &dropped, 2);
        assert!(!task.launch(1, &executor, automation.clone()));
        // Reuse the factory with a different live scope, then drop the registration itself.
        let live = AsyncExecutor::new(executor.handle().clone(), executor.sender().clone());
        assert!(task.launch(1, &live, automation));
        let token = task.active.clone().unwrap();
        drop(task);
        assert!(token.is_cancelled());
        wait_count(runtime, &dropped, 3);
        assert!(!live.global_cancel_token().is_cancelled());
    });
}
