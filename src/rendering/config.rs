//! Application rendering choices. Requested values are never silently relabelled as effective ones.

use std::num::NonZeroU32;

/// Display scheduling policy, separate from swapchain capacity and resource reuse.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PresentMode {
    /// Backend-selected presentation, preferring synchronized modes.
    /// Native Vulkan prefers Mailbox when supported, otherwise FIFO.
    /// Native DX12 discards superseded flip frames without enabling tearing.
    /// Explicit VSync retains FIFO queuing.
    #[default]
    Auto,
    VSync,
    Immediate,
    Mailbox,
}

/// Window presentation preferences. Backends report the negotiated image count separately.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PresentationConfig {
    pub mode: PresentMode,
    /// Requested swapchain capacity. Vulkan may allocate more images.
    pub preferred_buffer_count: Option<NonZeroU32>,
    /// Bound resource slots used for overlapping CPU preparation and GPU execution.
    /// Defaults to three for native DX12, two for other backends.
    pub max_frames_in_flight: NonZeroU32,
}

impl Default for PresentationConfig {
    fn default() -> Self {
        Self {
            mode: PresentMode::Auto,
            preferred_buffer_count: None,
            // DX12 fences include Present; a third slot avoids retrying a pending
            // display submission while preserving the caller's explicit bound.
            max_frames_in_flight: NonZeroU32::new(if cfg!(feature = "dx12") { 3 } else { 2 })
                .unwrap(),
        }
    }
}

/// Rendering defaults for the backend selected by Cargo features.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderConfig {
    pub presentation: PresentationConfig,
    /// Native glyph-mask policy, shared by stable, resize and capture renderers.
    /// Windows UI defaults to grayscale: composed RGBA surfaces do not promise physical RGB stripes.
    pub text: super::backend::TextRasterOptions,
}
impl Default for RenderConfig {
    fn default() -> Self {
        let text = super::backend::TextRasterOptions::new();
        Self {
            presentation: PresentationConfig::default(),
            text: if cfg!(target_os = "windows") {
                text.with_subpixel_mode(super::backend::TextSubpixelMode::None)
            } else {
                text
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_text_policy_preserves_font_weight_and_color_transfer() {
        let text = RenderConfig::default().text;
        let masks = super::super::backend::TextRasterOptions::new();
        assert_eq!(text.alpha_mask_embolden, masks.alpha_mask_embolden);
        assert_eq!(text.subpixel_mask_embolden, masks.subpixel_mask_embolden);
        assert_eq!(text.composite_mode, masks.composite_mode);
        assert_eq!(
            text.subpixel_mode,
            if cfg!(target_os = "windows") {
                super::super::backend::TextSubpixelMode::None
            } else {
                masks.subpixel_mode
            }
        );
    }
}
