use super::{
    Renderer, RendererFrame,
    frame::{RecordingResources, record_capture_scene},
};
use crate::{
    build::{Recording, RecordingStop, Widget},
    frame::FrameAttempt,
    rendering::{
        backend,
        capture::CaptureSize,
        screenshot::{Screenshot, ScreenshotRegion},
    },
};

impl Renderer {
    pub(crate) fn capture<W: Widget>(
        &mut self,
        root: &mut Option<Box<W>>,
        frame: RendererFrame<'_>,
        size: CaptureSize,
    ) -> crate::errors::Result<FrameAttempt<Screenshot>> {
        // Retire work left by a caught layout panic and reject terminal configuration failure
        // before any renderer entry can poll, record, or submit GPU work.
        match self.gpu.finish_configuration()? {
            FrameAttempt::Complete(()) => {}
            FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
        }
        self.capture_frame(root, frame, size)
    }

    fn capture_frame<W: Widget>(
        &mut self,
        root: &mut Option<Box<W>>,
        mut frame: RendererFrame<'_>,
        size: CaptureSize,
    ) -> crate::errors::Result<FrameAttempt<Screenshot>> {
        let physical = size.physical()?;
        self.gpu.check_size(physical)?;
        let Some(root) = root.as_deref_mut() else {
            return Err(anyhow::anyhow!("offscreen capture has no root widget").into());
        };

        let surface =
            backend::CanvasSurface::from_logical((size.width, size.height), size.scale_factor)
                .map_err(anyhow::Error::from)?;
        let previous_surface = self.surface;
        let previous_prepared_size = self.prepared_logical_size;
        let previous_pre_layout_size = self.prepared_pre_layout_size;
        self.surface = surface;
        self.prepared_logical_size = self.logical_extent();
        self.prepared_pre_layout_size = self.logical_extent();

        let result = (|| {
            if let FrameAttempt::Retry(reason) = self.prepare_layout(root, &mut frame)? {
                return Ok(FrameAttempt::Retry(reason));
            }
            let texture = self.gpu.capture_target(physical)?;
            let mut capture_renderer = self.gpu.create_renderer(physical)?;
            let mut capture_text_context = backend::TextContext::new();
            capture_text_context.set_raster_options(self.resources.main.text.raster_options());
            let mut capture_swash_cache = cosmic_text::SwashCache::new();
            // Recording can prepare cached scenes and glyphs through RenderCtx, not only during
            // the final Tileink submission. Isolate all three mutable caches so an immediate
            // capture cannot replace the live window's retained GPU state.
            let mut canvas = backend::Canvas::new(size.width, size.height, size.scale_factor);
            match record_capture_scene(
                root,
                &mut frame,
                &mut canvas,
                RecordingResources::new(
                    &mut capture_swash_cache,
                    &mut capture_text_context,
                    &mut capture_renderer,
                    true,
                ),
            ) {
                Recording::Continue(()) => {}
                Recording::Break(RecordingStop::Retry(reason)) => {
                    return Ok(FrameAttempt::Retry(reason));
                }
                Recording::Break(RecordingStop::Error(error)) => return Err(error),
            }
            let submission = capture_renderer.render(
                crate::rendering::gpu::renderer::Scene::Immediate(&canvas),
                frame.font_system,
                &mut capture_text_context,
                texture.target(),
            )?;
            let region = ScreenshotRegion::new(0, 0, physical.0, physical.1);
            let screenshot = self
                .gpu
                .read_capture(texture, region, submission)?
                .finish()?;
            Ok(FrameAttempt::Complete(screenshot))
        })();

        self.surface = previous_surface;
        self.prepared_logical_size = previous_prepared_size;
        self.prepared_pre_layout_size = previous_pre_layout_size;
        result
    }
}
