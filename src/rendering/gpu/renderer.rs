//! The selected native renderer owns window and capture submissions.
use crate::rendering::{backend, image_registry::ImageRegistry};
mod native;
use tileink::NativeRenderer as BackendRenderer;

#[repr(transparent)]
pub(crate) struct FrameRenderer {
    backend: BackendRenderer,
}
pub(crate) enum Scene<'a> {
    Immediate(&'a backend::Canvas),
    Retained(&'a backend::RetainedScene),
}
pub(crate) enum Target<'a> {
    Window(tileink::NativeTargetUse<'a>),
    Capture(&'a tileink::NativeTexture),
}
pub(crate) enum Submission {
    Window(tileink::NativeTargetSubmission),
    Capture(tileink::NativeSubmission),
}
impl FrameRenderer {
    pub fn new(backend: BackendRenderer) -> Self {
        Self { backend }
    }
    pub fn enable_frame_diagnostics(&mut self) {
        self.backend.set_profile_capacity(1);
        let mut config = self.backend.incremental_render_config();
        config.capture_active_tiles = true;
        self.backend.set_incremental_render_config(config);
    }
    pub fn latest_profile(&self) -> Option<&backend::FrameProfile> {
        self.backend.frame_profiles().back()
    }
    #[cfg(test)]
    pub fn incremental_render_stats(&self) -> backend::IncrementalRenderStats {
        self.backend.incremental_render_stats()
    }
}
impl ImageRegistry for FrameRenderer {
    fn contains_image(&self, key: tileink::ImageKey) -> bool {
        self.backend.contains_image(key)
    }
    fn insert_image(&mut self, key: tileink::ImageKey, image: std::rc::Rc<tileink::Image>) -> bool {
        self.backend.insert_image(key, image)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renderer_has_the_concrete_backend_layout() {
        assert_eq!(
            std::mem::size_of::<FrameRenderer>(),
            std::mem::size_of::<BackendRenderer>()
        );
        assert_eq!(
            std::mem::align_of::<FrameRenderer>(),
            std::mem::align_of::<BackendRenderer>()
        );
    }
}
