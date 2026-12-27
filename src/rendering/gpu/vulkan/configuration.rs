//! Query capabilities during layout; all swapchain operations stay on the HWND thread.
use super::{device::Device, surface_plan::Plan};
use crate::frame::FrameAttempt;
use crate::rendering::config::PresentationConfig;
use anyhow::{Result, anyhow};
use std::{
    sync::{Arc, mpsc},
    thread,
};

pub(super) struct Request {
    pub size: [u32; 2],
    pub config: PresentationConfig,
}

pub(super) type Configuration = Worker<FrameAttempt<([u32; 2], Plan)>>;

impl Configuration {
    pub fn new(device: Arc<Device>) -> Result<Self> {
        let mut formats = super::surface_formats::SurfaceFormats::default();
        Self::spawn(move |request| {
            Ok(
                Plan::query(&device, request.size, request.config, &mut formats)?
                    .map(|plan| (request.size, plan)),
            )
        })
    }
}

pub(super) struct Worker<T> {
    requests: Option<mpsc::SyncSender<Request>>,
    completed: mpsc::Receiver<Result<T>>,
    thread: Option<thread::JoinHandle<()>>,
    pending: bool,
}

impl<T: Send + 'static> Worker<T> {
    fn spawn(mut configure: impl FnMut(Request) -> Result<T> + Send + 'static) -> Result<Self> {
        let (requests, incoming) = mpsc::sync_channel(1);
        let (outgoing, completed) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("gfx-ui-vulkan-configure".into())
            .spawn(move || {
                while let Ok(request) = incoming.recv() {
                    if outgoing.send(configure(request)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests: Some(requests),
            completed,
            thread: Some(thread),
            pending: false,
        })
    }

    pub fn begin(&mut self, request: Request) -> Result<()> {
        anyhow::ensure!(!self.pending, "Vulkan configuration is already pending");
        self.requests
            .as_ref()
            .unwrap()
            .send(request)
            .map_err(|_| anyhow!("Vulkan configuration worker stopped"))?;
        self.pending = true;
        Ok(())
    }

    pub fn finish(&mut self) -> Result<Option<T>> {
        if !self.pending {
            return Ok(None);
        }
        self.pending = false;
        let result = self
            .completed
            .recv()
            .map_err(|_| anyhow!("Vulkan configuration worker stopped"))?;
        result.map(Some)
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        // Only capability queries run here: Win32 WSI calls that can SendMessage
        // must never participate in this blocking join. Results contain no handles.
        self.requests.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
#[path = "configuration_tests.rs"]
mod tests;
