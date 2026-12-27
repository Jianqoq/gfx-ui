use super::device::Device;
use anyhow::{Result, anyhow};
use ash::vk;
use std::{rc::Rc, sync::Arc};

pub(super) struct Allocation {
    device: Arc<Device>,
    pub image: vk::Image,
    memory: vk::DeviceMemory,
}
impl Allocation {
    pub fn new(device: Arc<Device>, size: [u32; 2]) -> Result<Rc<Self>> {
        let mut target = Self {
            device,
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
        };
        unsafe {
            target.image = target.device.raw.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_UNORM)
                    .extent(vk::Extent3D {
                        width: size[0],
                        height: size[1],
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .usage(
                        vk::ImageUsageFlags::STORAGE
                            | vk::ImageUsageFlags::SAMPLED
                            | vk::ImageUsageFlags::TRANSFER_SRC
                            | vk::ImageUsageFlags::TRANSFER_DST,
                    ),
                None,
            )?;
            let requirements = target
                .device
                .raw
                .get_image_memory_requirements(target.image);
            let properties = target
                .device
                .instance()
                .get_physical_device_memory_properties(target.device.physical);
            let index = (0..properties.memory_type_count)
                .find(|&index| {
                    requirements.memory_type_bits & (1 << index) != 0
                        && properties.memory_types[index as usize]
                            .property_flags
                            .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .ok_or_else(|| anyhow!("no device-local Vulkan render-target memory"))?;
            target.memory = target.device.raw.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(index),
                None,
            )?;
            target
                .device
                .raw
                .bind_image_memory(target.image, target.memory, 0)?;
        }
        Ok(Rc::new(target))
    }
    pub fn import(
        self: &Rc<Self>,
        context: &tileink::NativeContext,
        size: [u32; 2],
    ) -> Result<tileink::NativeTexture> {
        unsafe {
            context
                .import_vulkan_texture(tileink::native_interop::vulkan::TextureDescriptor {
                    image: self.image,
                    size,
                    initialized: false,
                    initial_layout: vk::ImageLayout::UNDEFINED,
                    final_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    owner: self.clone(),
                })
                .map_err(super::super::native_error)
        }
    }
}
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            self.device.raw.destroy_image(self.image, None);
            self.device.raw.free_memory(self.memory, None);
        }
    }
}
