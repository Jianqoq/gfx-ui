use super::*;
use crate::{message::MessageReceiver, testing::with_message_bus};
use std::{
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tokio::runtime::{Builder, Runtime};

fn with_resource<T: Send + Sync + 'static>(
    test: impl FnOnce(AsyncResource<T>, &Runtime, &AsyncExecutor, &MessageReceiver),
) {
    with_message_bus::<ResourceCompletion<T>, _>(|sender, receiver| {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let executor = AsyncExecutor::new(runtime.handle().clone(), sender.clone());
        test(AsyncResource::new(), &runtime, &executor, receiver);
    });
}
fn next<T: Send + Sync + 'static>(
    runtime: &Runtime,
    receiver: &MessageReceiver,
) -> ResourceCompletion<T> {
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Ok(result) = receiver.try_recv() {
                    return result;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    })
}

#[test]
fn nonclone_outputs_cross_the_message_boundary_and_publish_reactive_ui_state() {
    struct Value(u32);
    with_resource::<Value>(|resource, runtime, executor, receiver| {
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
        assert!(!resource.reload().unwrap());
        let status = resource.select_cell(ResourceState::status);
        let label =
            resource.select(|state| format!("value={:?}", state.value().map(|value| value.0)));
        resource
            .load(executor, |_| async { Ok(Value(42)) })
            .unwrap();
        assert_eq!(status.get_val(), ResourceStatus::Loading);
        let completion = next(runtime, receiver);
        assert!(completion.belongs_to(&resource.clone()));
        assert!(resource.apply(completion));
        assert_eq!(resource.snapshot().value().unwrap().0, 42);
        assert_eq!(status.get_val(), ResourceStatus::Ready);
        assert_eq!(label.get().as_str(), "value=Some(42)");
    });
}

#[test]
fn refreshing_failure_retry_and_cancel_preserve_the_last_successful_value() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        resource.load(executor, |_| async { Ok(7) }).unwrap();
        resource.apply(next(runtime, receiver));
        let attempts = Rc::new(Cell::new(0));
        let tried = attempts.clone();
        resource
            .load(executor, move |_| {
                let attempt = tried.get();
                tried.set(attempt + 1);
                async move {
                    anyhow::ensure!(attempt != 0, "request failed");
                    Ok(9)
                }
            })
            .unwrap();
        assert_eq!(resource.snapshot().value(), Some(&7));
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().status(), ResourceStatus::Failed);
        assert_eq!(resource.snapshot().value(), Some(&7));
        assert_eq!(
            resource.snapshot().error().unwrap().to_string(),
            "request failed"
        );
        assert!(resource.reload().unwrap());
        assert_eq!(resource.snapshot().value(), Some(&7));
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().value(), Some(&9));
        resource
            .load(executor, |_| std::future::pending::<anyhow::Result<u32>>())
            .unwrap();
        assert!(resource.cancel());
        assert_eq!(resource.snapshot().status(), ResourceStatus::Ready);
        assert_eq!(resource.snapshot().value(), Some(&9));
        assert!(!resource.cancel());
        resource.clear();
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
        assert!(!resource.reload().unwrap());
    });
}

#[test]
fn queued_out_of_order_results_and_wrong_owners_do_not_change_state_or_notify() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        let other = AsyncResource::<u32>::new();
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let _watch = resource.watch(move || observed.set(observed.get() + 1));
        resource.load(executor, |_| async { Ok(1) }).unwrap();
        let obsolete = next(runtime, receiver);
        assert!(!obsolete.belongs_to(&other));
        resource.load(executor, |_| async { Ok(2) }).unwrap();
        let current = next(runtime, receiver);
        assert!(resource.apply(current));
        assert_eq!(calls.get(), 3);
        assert!(!resource.apply(obsolete));
        assert_eq!(calls.get(), 3);
        assert_eq!(resource.snapshot().value(), Some(&2));
        other.load(executor, |_| async { Ok(99) }).unwrap();
        assert!(!resource.apply(next(runtime, receiver)));
        assert_eq!(calls.get(), 3);
        assert_eq!(resource.snapshot().value(), Some(&2));
        resource.load(executor, |_| async { Ok(3) }).unwrap();
        let queued = next(runtime, receiver);
        assert!(resource.cancel());
        let calls_before = calls.get();
        assert!(!resource.apply(queued));
        assert_eq!(calls.get(), calls_before);
        assert_eq!(resource.snapshot().value(), Some(&2));
        resource.load(executor, |_| async { Ok(4) }).unwrap();
        let queued = next(runtime, receiver);
        resource.clear();
        let calls_before = calls.get();
        assert!(!resource.apply(queued));
        assert_eq!(calls.get(), calls_before);
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
    });
}

struct DropCounter(Arc<AtomicUsize>);
impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn cancellation_drops_pending_futures_and_last_owner_drop_cancels_without_retaining_ui() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        let dropped = Arc::new(AtomicUsize::new(0));
        let task_dropped = dropped.clone();
        let tokens = Rc::new(RefCell::new(Vec::new()));
        let task_tokens = tokens.clone();
        resource
            .load(executor, move |token| {
                task_tokens.borrow_mut().push(token);
                let guard = DropCounter(task_dropped.clone());
                async move {
                    let _guard = guard;
                    std::future::pending::<anyhow::Result<u32>>().await
                }
            })
            .unwrap();
        assert!(resource.cancel());
        assert!(tokens.borrow()[0].is_cancelled());
        assert!(!resource.apply(next(runtime, receiver)));
        assert_eq!(dropped.load(Ordering::SeqCst), 1);
        resource.reload().unwrap();
        let selection = resource.select_cell(ResourceState::status);
        let weak = Rc::downgrade(&resource.inner);
        let last = resource.clone();
        drop(resource);
        assert!(!tokens.borrow()[1].is_cancelled());
        drop(last);
        assert!(tokens.borrow()[1].is_cancelled());
        assert!(weak.upgrade().is_none());
        drop(next::<u32>(runtime, receiver));
        assert_eq!(dropped.load(Ordering::SeqCst), 2);
        assert_eq!(selection.get_val(), ResourceStatus::Loading);
    });
}

#[test]
fn global_cancellation_settles_the_resource_and_a_cancelled_executor_cannot_restart_it() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        resource
            .load(executor, |_| std::future::pending::<anyhow::Result<u32>>())
            .unwrap();
        executor.global_cancel_token().cancel();
        assert!(resource.apply(next(runtime, receiver)));
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
        assert!(resource.reload().is_err());
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
    });
}

#[test]
fn global_cancellation_wins_over_an_already_queued_successful_refresh() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        resource.load(executor, |_| async { Ok(1) }).unwrap();
        resource.apply(next(runtime, receiver));
        resource.load(executor, |_| async { Ok(2) }).unwrap();
        let queued = next(runtime, receiver);
        executor.global_cancel_token().cancel();
        assert!(resource.apply(queued));
        assert_eq!(
            resource.snapshot().value(),
            Some(&1),
            "cancelled scope must not publish a queued value"
        );
        assert_eq!(resource.snapshot().status(), ResourceStatus::Ready);
    });
}

#[test]
fn missing_message_registration_leaves_state_and_retry_unchanged_without_running_the_factory() {
    with_message_bus::<u32, _>(|sender, _| {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let executor = AsyncExecutor::new(runtime.handle().clone(), sender.clone());
        let resource = AsyncResource::<u32>::new();
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        assert!(
            resource
                .load(&executor, move |_| {
                    observed.set(observed.get() + 1);
                    async { Ok(1) }
                })
                .is_err()
        );
        assert_eq!(calls.get(), 0);
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
        assert!(!resource.reload().unwrap());
    });
}

#[test]
fn loading_observers_can_replace_or_cancel_a_request_before_its_factory_runs() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        let once = Rc::new(Cell::new(false));
        let ran = once.clone();
        let nested = resource.clone();
        let executor = executor.clone();
        let nested_executor = executor.clone();
        let _watch = resource.watch(move || {
            if nested.snapshot().status() == ResourceStatus::Loading && !ran.replace(true) {
                nested.load(&nested_executor, |_| async { Ok(2) }).unwrap();
            }
        });
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        resource
            .load(&executor, move |_| {
                observed.set(observed.get() + 1);
                async { Ok(1) }
            })
            .unwrap();
        assert_eq!(calls.get(), 0);
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().value(), Some(&2));
    });
    with_resource::<u32>(|resource, _, executor, _| {
        let nested = resource.clone();
        let _watch = resource.watch(move || {
            if nested.snapshot().status() == ResourceStatus::Loading {
                nested.cancel();
            }
        });
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        resource
            .load(executor, move |_| {
                observed.set(observed.get() + 1);
                async { Ok(1) }
            })
            .unwrap();
        assert_eq!(calls.get(), 0);
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
    });
}

#[test]
fn a_reentrant_factory_and_completion_observer_cannot_overwrite_the_newest_request() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        let nested = resource.clone();
        let nested_executor = executor.clone();
        resource
            .load(executor, move |_| {
                nested.load(&nested_executor, |_| async { Ok(2) }).unwrap();
                async { Ok(1) }
            })
            .unwrap();
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().value(), Some(&2));
        let nested = resource.clone();
        let _watch = resource.watch(move || {
            if nested.snapshot().status() == ResourceStatus::Ready {
                nested.clear();
            }
        });
        resource.load(executor, |_| async { Ok(3) }).unwrap();
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().status(), ResourceStatus::Idle);
        assert!(!resource.reload().unwrap());
    });
}

#[test]
fn panicking_factories_and_futures_settle_failed_state_and_can_be_retried() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        resource
            .load(executor, |_| -> std::future::Ready<anyhow::Result<u32>> {
                panic!("factory failure")
            })
            .unwrap();
        assert_eq!(resource.snapshot().status(), ResourceStatus::Failed);
        assert!(
            resource
                .snapshot()
                .error()
                .unwrap()
                .to_string()
                .contains("factory failure")
        );
        resource
            .load(executor, |_| {
                std::future::poll_fn(|_| -> std::task::Poll<anyhow::Result<u32>> {
                    panic!("future failure")
                })
            })
            .unwrap();
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().status(), ResourceStatus::Failed);
        assert!(
            resource
                .snapshot()
                .error()
                .unwrap()
                .to_string()
                .contains("future failure")
        );
        resource.load(executor, |_| async { Ok(4) }).unwrap();
        resource.apply(next(runtime, receiver));
        assert_eq!(resource.snapshot().value(), Some(&4));
    });
}

#[test]
fn resource_selectors_coalesce_under_explicit_reactive_batches() {
    with_resource::<u32>(|resource, runtime, executor, receiver| {
        let status = resource.select_cell(ResourceState::status);
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let _watch = status.watch(move |_| observed.set(observed.get() + 1));
        crate::var::batch(|| {
            resource.load(executor, |_| async { Ok(5) }).unwrap();
            resource.apply(next(runtime, receiver));
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(status.get_val(), ResourceStatus::Ready);
    });
}
