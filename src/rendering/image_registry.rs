//! Image registration used during CPU scene recording, independent of GPU commands.

use std::rc::Rc;

/// Resources referenced by image brushes in the current recording destination.
///
/// Widgets register decoded images without accessing a device or command queue.
/// Each renderer owns its registry so offscreen captures and resize renderers can
/// repopulate their resources independently of cached widget geometry.
pub trait ImageRegistry {
    fn contains_image(&self, key: tileink::ImageKey) -> bool;
    fn insert_image(&mut self, key: tileink::ImageKey, image: Rc<tileink::Image>) -> bool;
}

impl ImageRegistry for tileink::NativeRenderer {
    fn contains_image(&self, key: tileink::ImageKey) -> bool {
        self.image_resource(key).is_some()
    }

    fn insert_image(&mut self, key: tileink::ImageKey, image: Rc<tileink::Image>) -> bool {
        tileink::NativeRenderer::insert_image(self, key, image)
    }
}

/// Stable and resize recordings consume the same widget paint state. Publish each changed
/// image to both destinations before that state becomes clean, including same-key replacement.
/// The decoded pixels remain shared; resizing itself does not decode or re-register images.
pub(crate) struct WindowImages<'a> {
    pub(crate) stable: &'a mut dyn ImageRegistry,
    pub(crate) transition: &'a mut dyn ImageRegistry,
}

impl ImageRegistry for WindowImages<'_> {
    fn contains_image(&self, key: tileink::ImageKey) -> bool {
        self.stable.contains_image(key) && self.transition.contains_image(key)
    }

    fn insert_image(&mut self, key: tileink::ImageKey, image: Rc<tileink::Image>) -> bool {
        let stable = self.stable.insert_image(key, image.clone());
        let transition = self.transition.insert_image(key, image);
        stable || transition
    }
}
