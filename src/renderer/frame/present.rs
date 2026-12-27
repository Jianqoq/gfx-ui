use super::{RendererFrame, record::RecordedFrame};
use crate::{frame::FrameAttempt, renderer::Renderer, rendering::screenshot::Screenshot};

impl Renderer {
    pub(super) fn present_scene(
        &mut self,
        recorded: RecordedFrame,
        frame: &mut RendererFrame<'_>,
    ) -> crate::errors::Result<FrameAttempt<Option<Screenshot>>> {
        let acquired = match self.gpu.acquire()? {
            FrameAttempt::Complete(frame) => frame,
            FrameAttempt::Deferred(reason) => {
                return Ok(FrameAttempt::Deferred(reason));
            }
            FrameAttempt::Retry(reason) => {
                return Ok(FrameAttempt::Retry(reason));
            }
        };
        let submission = self.render_tileink(frame.font_system, acquired.target()?)?;
        let pending_screenshot =
            self.gpu
                .prepare_present(&acquired, &submission, frame.screenshot_region)?;

        match self.gpu.present(acquired, submission)? {
            FrameAttempt::Complete(()) => {}
            FrameAttempt::Deferred(reason) => {
                return Ok(FrameAttempt::Deferred(reason));
            }
            FrameAttempt::Retry(reason) => {
                return Ok(FrameAttempt::Retry(reason));
            }
        }
        // Commit damage only after submission. Timeout/occlusion must retain the previous bounds
        // so the next successful frame still clears them.
        self.last_overlay_bounds = recorded.overlay_bounds;
        frame.scene.presented_foregrounds = recorded.foregrounds;
        self.last_presented_viewport = self.surface;
        self.has_presented = true;
        let screenshot = pending_screenshot
            .map(|pending| pending.finish())
            .transpose()?;
        Ok(FrameAttempt::Complete(screenshot))
    }
}
