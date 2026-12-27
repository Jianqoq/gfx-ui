//! Shared native window behavior for the compile-time selected host.
use super::{Backend, CaptureTarget, Frame, Gpu, Readback, native_error, native_frame, renderer};
use crate::{
    frame::FrameAttempt,
    rendering::{
        config::RenderConfig, profile_overlay::ProfileOverlayState, screenshot::ScreenshotRegion,
    },
    window::platform_window::PlatformWindow,
};
use std::sync::Arc;

impl Gpu {
    pub async fn new(
        window: Arc<PlatformWindow>,
        size: (u32, u32),
        config: RenderConfig,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            backend: Backend::new(window, size, config.presentation)?,
        })
    }
    pub fn create_renderer(&self, size: (u32, u32)) -> anyhow::Result<renderer::FrameRenderer> {
        self.backend.configuration.check()?;
        Ok(renderer::FrameRenderer::new(
            tileink::NativeRenderer::with_context(self.backend.context(), size.0, size.1)
                .map_err(native_error)?,
        ))
    }
    pub fn profile_header(&self, enabled: bool) -> ProfileOverlayState {
        #[cfg(feature = "dx12")]
        {
            ProfileOverlayState::new(enabled, "native/DX12", "DX12 adapter")
        }
        #[cfg(feature = "metal")]
        {
            ProfileOverlayState::new(enabled, "native/Metal", self.backend.name())
        }
        #[cfg(feature = "vulkan")]
        {
            ProfileOverlayState::new(enabled, "native/Vulkan", self.backend.name())
        }
    }
    pub(super) fn max_dimension(&self) -> u32 {
        #[cfg(feature = "dx12")]
        {
            windows::Win32::Graphics::Direct3D12::D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION
        }
        #[cfg(any(feature = "vulkan", feature = "metal"))]
        {
            self.backend.max_dimension()
        }
    }
    pub fn resize(&mut self, size: (u32, u32)) -> crate::errors::Result<()> {
        self.check_size(size)?;
        self.backend.requested_size = [size.0, size.1];
        Ok(())
    }
    pub fn begin_configuration(&mut self) -> crate::errors::Result<()> {
        #[cfg(any(feature = "vulkan", feature = "dx12"))]
        return Ok(self.backend.begin_configuration()?);
        #[cfg(feature = "metal")]
        Ok(self.backend.configure()?)
    }
    pub fn finish_configuration(&mut self) -> crate::errors::Result<FrameAttempt<()>> {
        #[cfg(feature = "vulkan")]
        {
            Ok(self.backend.finish_configuration()?)
        }
        #[cfg(feature = "dx12")]
        {
            self.backend.finish_configuration()?;
            Ok(FrameAttempt::Complete(()))
        }
        #[cfg(feature = "metal")]
        {
            self.backend.configuration.check()?;
            Ok(FrameAttempt::Complete(()))
        }
    }
    #[cfg(feature = "metal")]
    pub fn close(&mut self) {
        self.backend.close();
    }
    pub fn acquire(&mut self) -> crate::errors::Result<FrameAttempt<Frame>> {
        let gpu = &mut self.backend;
        #[cfg(any(feature = "dx12", feature = "vulkan"))]
        let texture = match gpu.acquire()? {
            FrameAttempt::Complete(texture) => texture,
            FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
        };
        #[cfg(feature = "metal")]
        let (texture, lease) = match gpu.acquire()? {
            FrameAttempt::Complete(texture) => texture,
            FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
        };
        let frame = native_frame::Frame {
            texture,
            #[cfg(feature = "metal")]
            lease,
            history: tileink::ExternalTextureHistoryId::new(gpu.history_generation),
            #[cfg(not(feature = "metal"))]
            context: gpu.context().clone(),
            #[cfg(not(feature = "metal"))]
            incoming: gpu.incoming,
        };
        let frame = Frame { backend: frame };
        Ok(FrameAttempt::Complete(frame))
    }
    pub fn prepare_present(
        &mut self,
        frame: &Frame,
        submission: &renderer::Submission,
        region: Option<ScreenshotRegion>,
    ) -> anyhow::Result<Option<Readback>> {
        self.backend.configuration.check()?;
        let renderer::Submission::Window(submission) = submission else {
            anyhow::bail!("unexpected window submission")
        };
        #[cfg(not(feature = "metal"))]
        {
            self.backend.incoming = submission.outgoing.state;
        }
        #[cfg(feature = "metal")]
        let _ = submission;
        region
            .map(|region| {
                Ok(Readback {
                    pending: frame.backend.texture.readback().map_err(native_error)?,
                    region,
                })
            })
            .transpose()
    }
    pub fn present(
        &mut self,
        _frame: Frame,
        submission: renderer::Submission,
    ) -> anyhow::Result<FrameAttempt<()>> {
        self.backend.configuration.check()?;
        let renderer::Submission::Window(submission) = submission else {
            anyhow::bail!("unexpected window submission")
        };
        #[cfg(feature = "metal")]
        {
            self.backend.present(_frame.backend.lease, submission)
        }
        #[cfg(not(feature = "metal"))]
        {
            self.backend.present(submission)
        }
    }
    pub fn capture_target(&self, size: (u32, u32)) -> anyhow::Result<CaptureTarget> {
        self.backend.configuration.check()?;
        self.check_size(size)?;
        Ok(CaptureTarget {
            texture: self
                .backend
                .context()
                .create_texture(size.0, size.1)
                .map_err(native_error)?,
        })
    }
    pub fn read_capture(
        &self,
        target: CaptureTarget,
        region: ScreenshotRegion,
        submission: renderer::Submission,
    ) -> anyhow::Result<Readback> {
        self.backend.configuration.check()?;
        let texture = target.texture;
        // Keep the submission alive until the dependent readback is queued.
        let renderer::Submission::Capture(_submission) = submission else {
            anyhow::bail!("expected a capture submission")
        };
        Ok(Readback {
            pending: texture.readback().map_err(native_error)?,
            region,
        })
    }
}
