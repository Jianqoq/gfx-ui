//! Application-owned asynchronous data. Tasks send typed completions through the existing app
//! message boundary; background results change UI state only when the owner applies a current completion.
use std::{cell::RefCell, future::Future, pin::Pin, rc::Rc, sync::Arc};

use crate::{
    utils::async_executor::AsyncExecutor,
    var::{Derived, DerivedCell, State, WatchHandle},
};
pub use tokio_util::sync::CancellationToken;

mod state;
mod task;
#[cfg(test)]
mod tests;

pub use state::{ResourceState, ResourceStatus};

type LoadFuture<T> = Pin<Box<dyn Future<Output = anyhow::Result<T>> + Send>>;
type Loader<T> = Rc<dyn Fn(CancellationToken) -> LoadFuture<T>>;

struct Retry<T> {
    executor: AsyncExecutor,
    loader: Loader<T>,
}
struct Active {
    identity: Arc<()>,
    cancellation: CancellationToken,
}
impl Drop for Active {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

struct Inner<T> {
    owner: Arc<()>,
    state: State<ResourceState<T>>,
    active: RefCell<Option<Active>>,
    retry: RefCell<Option<Rc<Retry<T>>>>,
}
impl<T> Drop for Inner<T> {
    fn drop(&mut self) {
        drop(self.active.get_mut().take());
    }
}

/// Cloneable UI-thread handle. Dropping the last handle cancels its active request. Keeping a
/// selector or a snapshot alive does not keep the request owner alive. Output crosses the existing
/// message bus, so `load` requires `T: Send + Sync`; the loader factory itself runs on the UI thread.
pub struct AsyncResource<T> {
    inner: Rc<Inner<T>>,
}
impl<T> Clone for AsyncResource<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}
impl<T> Default for AsyncResource<T> {
    fn default() -> Self {
        Self {
            inner: Rc::new(Inner {
                owner: Arc::new(()),
                state: State::new(ResourceState::Idle),
                active: RefCell::new(None),
                retry: RefCell::new(None),
            }),
        }
    }
}

/// A single task result. Register this type with `AppRunner::on_message` and call the owning
/// resource's `apply`. It carries no UI handle, and cannot keep a destroyed resource alive.
/// Multiple resources of the same output type can be routed with `belongs_to`.
pub struct ResourceCompletion<T> {
    owner: Arc<()>,
    request: Arc<()>,
    outcome: Outcome<T>,
}
enum Outcome<T> {
    Finished(anyhow::Result<T>),
    Cancelled,
}
impl<T> ResourceCompletion<T> {
    pub fn belongs_to(&self, resource: &AsyncResource<T>) -> bool {
        Arc::ptr_eq(&self.owner, &resource.inner.owner)
    }
}

impl<T: 'static> AsyncResource<T> {
    pub fn new() -> Self {
        Self::default()
    }
    /// Cheap owned snapshot; no borrow is held across user callbacks or subsequent requests.
    pub fn snapshot(&self) -> ResourceState<T> {
        self.inner.state.get_ref().clone()
    }
    /// Reactive selection suitable for an ordinary component property binding.
    pub fn select<U: 'static>(
        &self,
        select: impl Fn(&ResourceState<T>) -> U + 'static,
    ) -> Derived<U> {
        self.inner.state.selector(select)
    }
    pub fn select_cell<U: Copy + 'static>(
        &self,
        select: impl Fn(&ResourceState<T>) -> U + 'static,
    ) -> DerivedCell<U> {
        self.inner.state.selector_cell(select)
    }
    pub fn watch(&self, callback: impl Fn() + 'static) -> WatchHandle {
        self.inner.state.watch(callback)
    }

    /// Apply a result only while both its owner and exact request are current. Cancellation,
    /// replacement and owner destruction cannot be undone by an already queued completion.
    /// Returns whether this completion was accepted. User observers may start another request.
    pub fn apply(&self, completion: ResourceCompletion<T>) -> bool {
        if !completion.belongs_to(self) || !self.is_current(&completion.request) {
            return false;
        }
        let active = self.inner.active.borrow_mut().take();
        // Scope cancellation can race with a result already queued on the application bus.
        // Inspect the live token before dropping Active (whose Drop also cancels the token).
        let cancelled = active
            .as_ref()
            .is_some_and(|active| active.cancellation.is_cancelled());
        drop(active);
        let previous = self.snapshot().shared_value();
        let outcome = if cancelled {
            Outcome::Cancelled
        } else {
            completion.outcome
        };
        self.inner.state.set(match outcome {
            Outcome::Finished(Ok(value)) => ResourceState::Ready(Rc::new(value)),
            Outcome::Finished(Err(error)) => ResourceState::Failed {
                error: Rc::new(error),
                previous,
            },
            Outcome::Cancelled => settled(previous),
        });
        true
    }

    /// Cancel only the active request. The last successful value and retry factory are retained;
    /// the state becomes Ready when a value exists, or Idle otherwise. No active request is a no-op.
    pub fn cancel(&self) -> bool {
        let active = self.inner.active.borrow_mut().take();
        if active.is_none() {
            return false;
        }
        drop(active);
        self.inner
            .state
            .set(settled(self.snapshot().shared_value()));
        true
    }

    /// Cancel and forget the value, error and retry factory. Subsequent reload returns false.
    pub fn clear(&self) {
        let active = self.inner.active.borrow_mut().take();
        let retry = self.inner.retry.borrow_mut().take();
        drop(active);
        self.inner.state.set(ResourceState::Idle);
        // A factory destructor is user code too; never release it under an internal borrow.
        drop(retry);
    }

    fn is_current(&self, request: &Arc<()>) -> bool {
        self.inner
            .active
            .borrow()
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(&active.identity, request))
    }
}

impl<T: Send + Sync + 'static> AsyncResource<T> {
    /// Replace the request and remember its factory for retry/reload. Previous successful data
    /// remains available while loading or after failure. Register `ResourceCompletion<T>` first;
    /// setup errors leave the existing request and state unchanged. Loader failures and panics
    /// become Failed state. Cancellation drops the future; blocking work must cooperate with its
    /// supplied token because Rust cannot forcibly stop an already running blocking closure.
    pub fn load<Fut: Future<Output = anyhow::Result<T>> + Send + 'static>(
        &self,
        executor: &AsyncExecutor,
        loader: impl Fn(CancellationToken) -> Fut + 'static,
    ) -> anyhow::Result<()> {
        self.start(Rc::new(Retry {
            executor: executor.clone(),
            loader: Rc::new(move |token| Box::pin(loader(token))),
        }))
    }

    /// Repeat the most recent factory with a fresh request and cancellation token. Returns false
    /// before the first load or after clear; it can retry a failure or refresh successful data.
    pub fn reload(&self) -> anyhow::Result<bool> {
        let retry = self.inner.retry.borrow().clone();
        let Some(retry) = retry else {
            return Ok(false);
        };
        self.start(retry)?;
        Ok(true)
    }

    fn start(&self, retry: Rc<Retry<T>>) -> anyhow::Result<()> {
        anyhow::ensure!(
            retry.executor.sender().has_type::<ResourceCompletion<T>>(),
            "register ResourceCompletion<T> with AppRunner::on_message before loading a resource"
        );
        anyhow::ensure!(
            !retry.executor.global_cancel_token().is_cancelled(),
            "resource executor has been cancelled"
        );
        let cancellation = retry.executor.global_cancel_token().child_token();
        let request = Arc::new(());
        let retired_factory = self.inner.retry.replace(Some(retry.clone()));
        let old = self.inner.active.replace(Some(Active {
            identity: request.clone(),
            cancellation: cancellation.clone(),
        }));
        drop(old);
        let previous = self.snapshot().shared_value();
        self.inner.state.set(ResourceState::Loading { previous });
        // Loading observers may cancel, clear or replace this request synchronously. A stale
        // factory must not even run, and a reentrant factory must not spawn its obsolete future.
        if !self.is_current(&request) {
            return Ok(());
        }
        let future = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (retry.loader)(cancellation.clone())
        }));
        match future {
            Ok(future) if self.is_current(&request) => task::spawn(
                &retry.executor,
                self.inner.owner.clone(),
                request,
                cancellation,
                future,
            ),
            Ok(_) => {}
            Err(payload) => {
                self.apply(ResourceCompletion {
                    owner: self.inner.owner.clone(),
                    request,
                    outcome: Outcome::Finished(Err(task::panic_error(payload))),
                });
            }
        }
        drop(retired_factory);
        Ok(())
    }
}

fn settled<T>(value: Option<Rc<T>>) -> ResourceState<T> {
    value.map_or(ResourceState::Idle, ResourceState::Ready)
}
