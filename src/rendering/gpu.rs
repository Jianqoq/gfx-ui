//! Window GPU implementations; shared UI state remains in Renderer.
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod backdrop_pixel_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod backdrop_widget_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod current_color_tests;
#[cfg(feature = "dx12")]
mod dx12;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod icon_pixel_tests;
#[cfg(all(target_os = "macos", feature = "metal"))]
mod metal;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod motion_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
pub(crate) mod native_acceptance;
mod native_configuration;
mod native_frame;
mod native_gpu;
mod native_history;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod opacity_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod peer_order_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod pixel_reference_tests;
pub(crate) mod renderer;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod rich_text_pixel_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod shadow_pixel_tests;
#[cfg(all(test, windows))]
mod testing;
#[cfg(all(test, windows))]
mod tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod text_content_box_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod text_glyph_fill_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod text_selection_paint_tests;
#[cfg(any(
    all(test, windows),
    all(target_os = "macos", feature = "native-window-tests")
))]
mod text_transform_tests;
#[cfg(feature = "vulkan")]
mod vulkan;

use crate::rendering::screenshot::{Screenshot, ScreenshotRegion};
#[cfg(feature = "dx12")]
use dx12::Host as Backend;
#[cfg(all(target_os = "macos", feature = "metal"))]
use metal::Host as Backend;
#[cfg(feature = "vulkan")]
use vulkan::Host as Backend;

#[repr(transparent)]
pub(crate) struct Gpu {
    backend: Backend,
}
#[repr(transparent)]
pub(crate) struct Frame {
    backend: native_frame::Frame,
}
#[repr(transparent)]
pub(crate) struct CaptureTarget {
    texture: tileink::NativeTexture,
}
pub(crate) struct Readback {
    pending: tileink::NativeImageSubmission,
    region: ScreenshotRegion,
}
impl Readback {
    pub fn finish(self) -> anyhow::Result<Screenshot> {
        super::screenshot::from_native_image(
            self.pending.readback().map_err(native_error)?,
            self.region,
        )
    }
}
impl Frame {
    pub fn target(&self) -> anyhow::Result<renderer::Target<'_>> {
        #[cfg(feature = "dx12")]
        {
            self.backend.dx12_target()
        }
        #[cfg(feature = "vulkan")]
        {
            self.backend.vulkan_target()
        }
        #[cfg(feature = "metal")]
        {
            Ok(self.backend.metal_target())
        }
    }
}
impl CaptureTarget {
    pub fn target(&self) -> renderer::Target<'_> {
        renderer::Target::Capture(&self.texture)
    }
}

impl Gpu {
    pub fn check_size(&self, size: (u32, u32)) -> crate::errors::Result<()> {
        let max = self.max_dimension();
        if size.0 > max || size.1 > max {
            return Err(crate::errors::AppError::TextureTooLarge {
                width: size.0,
                height: size.1,
                max,
            });
        }
        if size.0 == 0 || size.1 == 0 {
            return Err(crate::errors::AppError::TextureZeroSize {
                width: size.0,
                height: size.1,
            });
        }
        Ok(())
    }
}

fn native_error(error: tileink::NativeError) -> anyhow::Error {
    // Native errors may own thread-affine driver objects; the UI error channel
    // requires Send + Sync, so transfer the diagnostic rather than those objects.
    anyhow::anyhow!("Tileink native rendering: {error}")
}
