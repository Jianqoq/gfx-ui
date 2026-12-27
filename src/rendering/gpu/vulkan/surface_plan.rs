//! Fresh capability selection; contains no swapchain creation/destruction or queue operation.
use super::{device::Device, presentation::Policy};
use crate::frame::FrameAttempt;
use crate::rendering::config::PresentationConfig;
use anyhow::{Result, anyhow};
use ash::vk;

pub(super) struct Plan {
    pub pixel_mapping: bool,
    pub policy: Policy,
    pub format: vk::SurfaceFormatKHR,
    pub alpha: vk::CompositeAlphaFlagsKHR,
    pub transform: vk::SurfaceTransformFlagsKHR,
}
impl Plan {
    pub fn query(
        device: &Device,
        size: [u32; 2],
        config: PresentationConfig,
        formats: &mut super::surface_formats::SurfaceFormats,
    ) -> Result<FrameAttempt<Self>> {
        unsafe {
            let modes = device
                .surfaces()
                .get_physical_device_surface_present_modes(device.physical, device.surface())?;
            let mode = super::presentation::select_mode(config.mode, &modes)?;
            let (caps, scaling) = device.presentation_capabilities(mode)?;
            if !caps
                .supported_usage_flags
                .contains(vk::ImageUsageFlags::TRANSFER_DST)
            {
                anyhow::bail!("Vulkan surface does not support GPU presentation copies");
            }
            let policy = match Policy::new(config, size, &caps, mode)? {
                FrameAttempt::Complete(policy) => policy,
                FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
                FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
            };
            let pixel_mapping =
                super::pixel_mapping::supported(&scaling, caps.current_transform, policy.extent);
            let formats = formats.query(device)?;
            // UNORM preserves Tileink's encoded channel values; an sRGB blit would encode again.
            let format = [vk::Format::R8G8B8A8_UNORM, vk::Format::B8G8R8A8_UNORM]
                .into_iter()
                .find_map(|wanted| {
                    formats
                        .iter()
                        .find(|f| {
                            f.format == wanted && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                        })
                        .copied()
                })
                .ok_or_else(|| anyhow!("Vulkan surface has no supported RGBA/BGRA UNORM format"))?;
            if format.format != vk::Format::R8G8B8A8_UNORM {
                for (format, flag) in [
                    (vk::Format::R8G8B8A8_UNORM, vk::FormatFeatureFlags::BLIT_SRC),
                    (format.format, vk::FormatFeatureFlags::BLIT_DST),
                ] {
                    if !device
                        .instance()
                        .get_physical_device_format_properties(device.physical, format)
                        .optimal_tiling_features
                        .contains(flag)
                    {
                        anyhow::bail!("Vulkan device cannot swizzle the presentation format");
                    }
                }
            }
            let alpha = [
                vk::CompositeAlphaFlagsKHR::OPAQUE,
                vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
            ]
            .into_iter()
            .find(|alpha| caps.supported_composite_alpha.contains(*alpha))
            .ok_or_else(|| anyhow!("Vulkan surface lacks a supported alpha mode"))?;
            Ok(FrameAttempt::Complete(Self {
                pixel_mapping,
                policy,
                format,
                alpha,
                transform: caps.current_transform,
            }))
        }
    }
}
