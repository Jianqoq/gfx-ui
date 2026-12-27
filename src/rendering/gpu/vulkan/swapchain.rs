use super::device::Device;
use anyhow::Result;
use ash::vk;
use std::{cell::Cell, sync::Arc};

pub(super) struct Swapchain {
    device: Arc<Device>,
    pub handle: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub finished: Vec<vk::Semaphore>,
    pub format: vk::Format,
    pub initialized: Vec<Cell<bool>>,
}
impl Swapchain {
    pub fn new(
        device: Arc<Device>,
        plan: super::surface_plan::Plan,
        old: vk::SwapchainKHR,
    ) -> Result<Self> {
        unsafe {
            let super::surface_plan::Plan {
                policy,
                format,
                alpha,
                transform,
                pixel_mapping,
            } = plan;
            let mut mapping = vk::SwapchainPresentScalingCreateInfoEXT::default()
                .scaling_behavior(vk::PresentScalingFlagsEXT::ONE_TO_ONE)
                .present_gravity_x(vk::PresentGravityFlagsEXT::MIN)
                .present_gravity_y(vk::PresentGravityFlagsEXT::MIN);
            let mut create = vk::SwapchainCreateInfoKHR::default()
                .flags(vk::SwapchainCreateFlagsKHR::DEFERRED_MEMORY_ALLOCATION_EXT)
                .old_swapchain(old)
                .surface(device.surface())
                .min_image_count(policy.count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(policy.extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::TRANSFER_DST)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(transform)
                .composite_alpha(alpha)
                .present_mode(policy.mode)
                .clipped(true);
            // Keep exact client dimensions, but make resize pixel mapping explicit.
            // Drivers without this capability retain the native default policy.
            if pixel_mapping {
                create = create.push_next(&mut mapping);
            }
            let handle = device.swapchains.create_swapchain(&create, None)?;
            let mut chain = Self {
                device,
                handle,
                images: vec![],
                finished: vec![],
                format: format.format,
                initialized: vec![],
            };
            chain.images = chain.device.swapchains.get_swapchain_images(handle)?;
            chain.initialized = vec![Cell::new(false); chain.images.len()];
            for _ in &chain.images {
                chain.finished.push(
                    chain
                        .device
                        .raw
                        .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?,
                );
            }
            Ok(chain)
        }
    }
}
impl Drop for Swapchain {
    fn drop(&mut self) {
        unsafe {
            for semaphore in &self.finished {
                self.device.raw.destroy_semaphore(*semaphore, None);
            }
            self.device.swapchains.destroy_swapchain(self.handle, None);
        }
    }
}
