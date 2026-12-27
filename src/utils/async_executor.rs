use std::future::Future;

use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use crate::message::MessageSender;

#[derive(Clone)]
pub struct AsyncExecutor {
    handle: Handle,
    global_cancel_token: CancellationToken,
    sender: MessageSender,
}

impl AsyncExecutor {
    pub fn new(handle: Handle, sender: MessageSender) -> Self {
        Self {
            handle,
            global_cancel_token: CancellationToken::new(),
            sender,
        }
    }

    /// A fresh cancellation scope on the same runtime and message bus. Cancelling the parent
    /// cancels its children; cancelling a child leaves its parent and siblings running.
    /// Cloning an executor shares its existing scope rather than creating a new one.
    pub fn child_scope(&self) -> Self {
        Self {
            handle: self.handle.clone(),
            global_cancel_token: self.global_cancel_token.child_token(),
            sender: self.sender.clone(),
        }
    }

    pub fn global_cancel_token(&self) -> &CancellationToken {
        &self.global_cancel_token
    }

    pub fn sender(&self) -> &MessageSender {
        &self.sender
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    pub fn spawn_blocking<F>(&self, task: F)
    where
        F: FnOnce(MessageSender) -> anyhow::Result<()> + Send + 'static,
    {
        let global_cancel_token = self.global_cancel_token.clone();
        let sender = self.sender.clone();
        self.handle.spawn(async move {
            tokio::select! {
                _ = global_cancel_token.cancelled() => {
                    log::warn!("task cancelled");
                }
                result = tokio::task::spawn_blocking(move || task(sender)) => {
                    match result {
                        Ok(Err(e)) => log::error!("task error: {:?}", e),
                        Err(e) => log::error!("blocking task panicked: {:?}", e),
                        Ok(Ok(())) => {}
                    }
                }
            }
        });
    }

    pub fn spawn<F, Fut: Future<Output = anyhow::Result<()>> + Send + 'static>(&self, task: F)
    where
        F: FnOnce(MessageSender) -> Fut + Send + 'static,
    {
        let global_cancel_token = self.global_cancel_token.clone();
        let sender = self.sender.clone();
        self.handle.spawn(async move {
            tokio::select! {
                _ = global_cancel_token.cancelled() => {
                    log::warn!("task cancelled");
                }
                result = task(sender.clone()) => {
                    if let Err(e) = result {
                        log::error!("task error: {:?}", e);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
