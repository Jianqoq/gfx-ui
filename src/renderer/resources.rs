//! Window drawing resources and submission identity are owned by their rendering mode.
use crate::rendering::{
    backend,
    gpu::{
        Gpu,
        renderer::{Scene, Submission, Target},
    },
    retained_frame::RetainedUiScene,
};

pub(super) struct DrawingResources {
    pub(super) renderer: backend::FrameRenderer,
    pub(super) text: backend::TextContext,
}

impl DrawingResources {
    fn new(
        gpu: &Gpu,
        physical: (u32, u32),
        diagnostics: bool,
        text_options: backend::TextRasterOptions,
    ) -> anyhow::Result<Self> {
        let mut renderer = gpu.create_renderer(physical)?;
        if diagnostics {
            let mut config = renderer.incremental_render_config();
            config.capture_active_tiles = true;
            renderer.set_incremental_render_config(config);
        }
        let mut text = backend::TextContext::new();
        text.set_raster_options(text_options);
        Ok(Self { renderer, text })
    }

    fn render(
        &mut self,
        scene: Scene<'_>,
        fonts: &mut cosmic_text::FontSystem,
        target: Target<'_>,
    ) -> anyhow::Result<Submission> {
        self.renderer.render(scene, fonts, &mut self.text, target)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RetainedSource {
    Stable,
    Transition,
}

impl RetainedSource {
    pub(super) fn recording(viewport_changed: bool, native_size_move: bool, last: Self) -> Self {
        if viewport_changed || (native_size_move && last == Self::Transition) {
            Self::Transition
        } else {
            Self::Stable
        }
    }
}

pub(super) enum RenderingMode {
    Immediate { canvas: Box<backend::Canvas> },
    Retained(Box<RetainedResources>),
}

pub(super) struct RetainedResources {
    pub(super) transition: DrawingResources,
    pub(super) canvas: backend::Canvas,
    pub(super) scene: RetainedUiScene,
    pub(super) recorded: RetainedSource,
    pub(super) submitted: RetainedSource,
}

pub(super) struct WindowResources {
    pub(super) main: DrawingResources,
    pub(super) mode: RenderingMode,
}

impl WindowResources {
    pub(super) fn new(
        gpu: &Gpu,
        surface: backend::CanvasSurface,
        retained: bool,
        diagnostics: bool,
        text_options: backend::TextRasterOptions,
    ) -> anyhow::Result<Self> {
        let physical = surface.physical_size();
        let main = DrawingResources::new(gpu, physical, diagnostics, text_options)?;
        let canvas = backend::Canvas::with_surface(surface);
        let mode = if retained {
            RenderingMode::Retained(Box::new(RetainedResources {
                transition: DrawingResources::new(gpu, physical, diagnostics, text_options)?,
                canvas,
                scene: RetainedUiScene::new(surface)?,
                recorded: RetainedSource::Stable,
                submitted: RetainedSource::Stable,
            }))
        } else {
            // Both mode payloads have stable heap ownership; the mode discriminant does not
            // reserve the large immediate Canvas inside every retained window's resources.
            RenderingMode::Immediate {
                canvas: Box::new(canvas),
            }
        };
        Ok(Self { main, mode })
    }

    pub(super) fn stats(&self) -> backend::IncrementalRenderStats {
        match &self.mode {
            RenderingMode::Immediate { .. } => self.main.renderer.incremental_render_stats(),
            RenderingMode::Retained(state) => match state.submitted {
                RetainedSource::Stable => self.main.renderer.incremental_render_stats(),
                RetainedSource::Transition => state.transition.renderer.incremental_render_stats(),
            },
        }
    }

    pub(super) fn render(
        &mut self,
        fonts: &mut cosmic_text::FontSystem,
        target: Target<'_>,
    ) -> anyhow::Result<Submission> {
        match &mut self.mode {
            RenderingMode::Immediate { canvas } => {
                self.main.render(Scene::Immediate(canvas), fonts, target)
            }
            RenderingMode::Retained(state) => {
                let source = state.recorded;
                let submission = match source {
                    RetainedSource::Stable => {
                        self.main
                            .render(Scene::Retained(state.scene.scene()), fonts, target)
                    }
                    RetainedSource::Transition => {
                        state
                            .transition
                            .render(Scene::Immediate(&state.canvas), fonts, target)
                    }
                }?;
                state.submitted = source;
                Ok(submission)
            }
        }
    }
}

#[cfg(any(
    all(test, target_os = "windows"),
    all(feature = "native-window-tests", target_os = "macos")
))]
pub(super) mod native_tests;

#[cfg(all(test, target_os = "windows"))]
mod text_tests;

#[cfg(test)]
mod tests {
    use super::RetainedSource::{self, Stable, Transition};

    #[test]
    fn resize_recording_preserves_transition_ownership_until_the_native_gesture_ends() {
        assert_eq!(RetainedSource::recording(true, true, Stable), Transition);
        assert_eq!(
            RetainedSource::recording(false, true, Transition),
            Transition
        );
        assert_eq!(
            RetainedSource::recording(true, true, Transition),
            Transition
        );
        assert_eq!(RetainedSource::recording(false, false, Transition), Stable);
        assert_eq!(RetainedSource::recording(false, true, Stable), Stable);
        assert_eq!(RetainedSource::recording(true, false, Stable), Transition);
    }
}
