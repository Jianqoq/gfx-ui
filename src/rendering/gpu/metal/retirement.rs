use super::*;
pub(super) struct Frame {
    pub command: Option<Object<dyn MTLCommandBuffer>>,
    pub rendering: tileink::NativeSubmission,
}
impl Frame {
    fn complete(&self) -> anyhow::Result<bool> {
        if let Some(command) = &self.command {
            match command.status() {
                MTLCommandBufferStatus::Error => {
                    anyhow::bail!("Metal presentation failed: {:?}", command.error())
                }
                MTLCommandBufferStatus::Completed => {}
                _ => return Ok(false),
            }
        }
        self.rendering
            .is_complete()
            .map_err(super::super::native_error)
    }
    fn wait(&self) -> anyhow::Result<()> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !self.complete()? {
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "Metal frame completion timeout"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok(())
    }
    fn retire(self) -> anyhow::Result<()> {
        self.rendering.wait().map_err(super::super::native_error)
    }
}
impl Host {
    pub(super) fn retire_ready(&mut self) -> anyhow::Result<()> {
        loop {
            let Some(frame) = self.frames.front() else {
                return Ok(());
            };
            match frame.complete() {
                Ok(false) => return Ok(()),
                Err(e) => {
                    self.failed = true;
                    return Err(e);
                }
                Ok(true) => self.frames.pop_front().unwrap().retire()?,
            }
        }
    }
    pub(super) fn wait_oldest(&mut self) -> anyhow::Result<()> {
        if let Some(frame) = self.frames.front() {
            if let Err(e) = frame.wait() {
                self.failed = true;
                return Err(e);
            }
            self.frames.pop_front().unwrap().retire()?;
        }
        Ok(())
    }
    pub fn close(&mut self) {
        while !self.frames.is_empty() {
            if let Err(e) = self.wait_oldest() {
                log::error!("Metal shutdown: {e:#}");
                break;
            }
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.close();
        for frame in self.frames.drain(..) {
            std::mem::forget(frame);
        }
    }
}
