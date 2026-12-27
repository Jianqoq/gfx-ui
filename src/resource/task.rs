use super::{CancellationToken, LoadFuture, Outcome, ResourceCompletion};
use crate::utils::async_executor::AsyncExecutor;
use std::{
    any::Any,
    future::poll_fn,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    task::Poll,
};

pub(super) fn panic_error(payload: Box<dyn Any + Send>) -> anyhow::Error {
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic payload");
    anyhow::anyhow!("resource loader panicked: {message}")
}

pub(super) fn spawn<T: Send + Sync + 'static>(
    executor: &AsyncExecutor,
    owner: Arc<()>,
    request: Arc<()>,
    cancellation: CancellationToken,
    mut future: LoadFuture<T>,
) {
    let sender = executor.sender().clone();
    executor.handle().spawn(async move {
        // Catch poll panics in this one task rather than creating a second task/JoinHandle for
        // every request. A panicking loader must settle the UI state rather than strand Loading.
        let guarded = poll_fn(|context| {
            match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(context))) {
                Ok(result) => result,
                Err(payload) => Poll::Ready(Err(panic_error(payload))),
            }
        });
        let outcome = tokio::select! {
            biased;
            _ = cancellation.cancelled() => Outcome::Cancelled,
            result = guarded => Outcome::Finished(result),
        };
        drop(future);
        if let Err(error) = sender.send(ResourceCompletion {
            owner,
            request,
            outcome,
        }) {
            log::error!("send resource completion: {error}");
        }
    });
}
