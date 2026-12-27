//! Frame slots pin the exact swapchain and source generations used by host copies.
//! Copy completion alone does not retire WSI resources: wait for presentation too.
use super::{copy, swapchain::Swapchain, target::Allocation};
use anyhow::Result;
use std::rc::Rc;
use tileink::NativeSubmission;

pub(super) struct Slot {
    pub commands: copy::Commands,
    pub pending: bool,
    pub present_pending: bool,
    pub rendering: Option<NativeSubmission>,
    pub chain: Option<Rc<Swapchain>>,
    pub source: Option<Rc<Allocation>>,
}
impl Slot {
    /// Poll before retiring: a window callback must never wait for GPU/display progress.
    /// Keep all owners and pending flags intact until every submission has completed.
    pub fn try_wait(&mut self) -> Result<bool> {
        if !self
            .commands
            .is_complete(self.pending, self.present_pending)?
        {
            return Ok(false);
        }
        if let Some(rendering) = &self.rendering
            && !rendering
                .is_complete()
                .map_err(super::super::native_error)?
        {
            return Ok(false);
        }
        self.wait()?;
        Ok(true)
    }
    pub fn wait(&mut self) -> Result<()> {
        self.commands.wait(self.pending, self.present_pending)?;
        if let Some(rendering) = self.rendering.take() {
            rendering.wait().map_err(super::super::native_error)?;
        }
        self.pending = false;
        self.present_pending = false;
        self.chain = None;
        self.source = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "retirement_tests.rs"]
mod tests;
