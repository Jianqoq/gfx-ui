use crate::window::automation::{
    ResizeEdge, Screenshot, ScreenshotRegion, UiAction, UiActionOutput, UiAutomationError,
};

use super::UiAutomation;

impl UiAutomation {
    /// Resize the real window in physical pixels and wait until the platform reports the applied
    /// size.
    pub async fn resize(&self, width: u32, height: u32) -> Result<(u32, u32), UiAutomationError> {
        match self.perform(UiAction::Resize { width, height }).await? {
            UiActionOutput::Resized { width, height } => Ok((width, height)),
            _ => Err(UiAutomationError::ActionFailed(
                "resize returned no applied size".into(),
            )),
        }
    }

    /// Resize one native edge and wait until the resulting frame is presented.
    ///
    /// `extent` is the target physical client height for top/bottom and width for left/right. The
    /// opposite edge stays at its current screen coordinate.
    pub async fn resize_from_edge(
        &self,
        edge: ResizeEdge,
        extent: u32,
    ) -> Result<(u32, u32), UiAutomationError> {
        match self
            .perform(UiAction::ResizeFromEdge { edge, extent })
            .await?
        {
            UiActionOutput::Resized { width, height } => Ok((width, height)),
            _ => Err(UiAutomationError::ActionFailed(
                "edge resize returned no applied size".into(),
            )),
        }
    }

    /// Render a new frame and capture a physical-pixel region as sRGB RGBA8.
    ///
    /// The origin is the render target's top-left corner. This waits for GPU readback; ordinary
    /// frames do not incur readback overhead.
    pub async fn screenshot(
        &self,
        region: impl Into<ScreenshotRegion>,
    ) -> Result<Screenshot, UiAutomationError> {
        match self
            .perform(UiAction::Screenshot {
                region: region.into(),
            })
            .await?
        {
            UiActionOutput::Screenshot(screenshot) => Ok(screenshot),
            _ => Err(UiAutomationError::ActionFailed(
                "screenshot returned no pixels".into(),
            )),
        }
    }

    /// Render and capture the complete physical window render target.
    pub async fn screenshot_full(&self) -> Result<Screenshot, UiAutomationError> {
        match self.perform(UiAction::ScreenshotFull).await? {
            UiActionOutput::Screenshot(screenshot) => Ok(screenshot),
            _ => Err(UiAutomationError::ActionFailed(
                "full screenshot returned no pixels".into(),
            )),
        }
    }

    pub async fn render_frame(&self) -> Result<(), UiAutomationError> {
        self.applied(UiAction::RenderFrame).await
    }
}

impl UiAutomation {
    /// Resize in logical points using the scale of the target window at dispatch.
    /// Returns the actual applied physical size, after its frame is presented.
    pub async fn resize_logical(
        &self,
        width: u32,
        height: u32,
    ) -> Result<(u32, u32), UiAutomationError> {
        match self
            .perform(UiAction::ResizeLogical { width, height })
            .await?
        {
            UiActionOutput::Resized { width, height } => Ok((width, height)),
            _ => Err(UiAutomationError::ActionFailed(
                "resize returned no applied size".into(),
            )),
        }
    }
    /// Capture logical layout bounds as physical RGBA8 pixels. This is useful
    /// with semantic bounds on Retina and fractional-scale displays.
    pub async fn screenshot_logical(
        &self,
        region: impl Into<ScreenshotRegion>,
    ) -> Result<Screenshot, UiAutomationError> {
        match self
            .perform(UiAction::ScreenshotLogical {
                region: region.into(),
            })
            .await?
        {
            UiActionOutput::Screenshot(image) => Ok(image),
            _ => Err(UiAutomationError::ActionFailed(
                "capture returned no pixels".into(),
            )),
        }
    }
}
