use super::{AsyncExecutor, UiAutomation, Widget, WidgetInit, Window};
use crate::message::MessageSender;
use std::{future::Future, pin::Pin};
use tokio_util::sync::CancellationToken;

pub(super) struct Task {
    factory: TaskFactory,
    active: Option<CancellationToken>,
}
type TaskFactory = Box<
    dyn Fn(MessageSender, UiAutomation) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>>
        + Send,
>;

impl<W: Widget + WidgetInit + 'static> Window<W> {
    /// Register a factory that starts on each open. Each start replaces the preceding run.
    pub fn spawn_task<F, Fut>(mut self, task_id: usize, task: F) -> Self
    where
        F: Fn(MessageSender) -> Fut + Send + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.tasks.insert(
            task_id,
            Task::new(Box::new(move |sender, _| Box::pin(task(sender)))),
        );
        self
    }

    /// Start an async task with a driver for this window once it opens.
    pub fn spawn_automation_task<F, Fut>(mut self, task_id: usize, task: F) -> Self
    where
        F: Fn(UiAutomation) -> Fut + Send + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.tasks.insert(
            task_id,
            Task::new(Box::new(move |_, automation| Box::pin(task(automation)))),
        );
        self
    }

    /// Start a registered task in the current window scope, replacing its previous run.
    /// Returns false if the window is closed, its scope is cancelled, or the id is unknown.
    pub fn start_task(&mut self, task_id: usize) -> bool {
        let Some(state) = &self.state else {
            return false;
        };
        let Some(task) = self.tasks.get_mut(&task_id) else {
            return false;
        };
        let automation = state
            .async_executor
            .sender()
            .ui_automation(state.window.id());
        task.launch(task_id, &state.async_executor, automation)
    }

    /// Cancel the current run without disabling this task's reusable factory.
    pub fn cancel_task(&mut self, task_id: usize) {
        if let Some(task) = self.tasks.get_mut(&task_id) {
            task.cancel();
        }
    }

    /// Start one unregistered task in the current window scope. Returns false while closed or
    /// cancelled; use the application executor directly for work that should outlive this window.
    pub fn spawn_async_task<F, Fut>(&self, task: F) -> bool
    where
        F: FnOnce(MessageSender) -> Fut + Send + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let Some(executor) = self.async_executor() else {
            return false;
        };
        if executor.global_cancel_token().is_cancelled() {
            return false;
        }
        executor.spawn(task);
        true
    }
}

impl Task {
    fn new(factory: TaskFactory) -> Self {
        Self {
            factory,
            active: None,
        }
    }

    fn cancel(&mut self) {
        if let Some(token) = self.active.take() {
            token.cancel();
        }
    }

    pub(super) fn launch(
        &mut self,
        task_id: usize,
        executor: &AsyncExecutor,
        automation: UiAutomation,
    ) -> bool {
        if executor.global_cancel_token().is_cancelled() {
            return false;
        }
        self.cancel();
        // A run owns a fresh child token. Reusing a cancelled registration token disabled all
        // later starts; sharing it across starts also left replaced runs alive until close.
        let token = executor.global_cancel_token().child_token();
        self.active = Some(token.clone());
        let future = (self.factory)(executor.sender().clone(), automation);
        executor.handle().spawn(async move {
            tokio::select! {
                biased;
                _ = token.cancelled() => log::debug!("window task cancelled: {task_id}"),
                result = future => {
                    if let Err(error) = result { log::error!("window task {task_id}: {error:?}"); }
                }
            }
        });
        true
    }
}
impl Drop for Task {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests;
