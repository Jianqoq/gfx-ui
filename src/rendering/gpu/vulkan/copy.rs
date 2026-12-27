use super::{device::Device, swapchain::Swapchain};
use anyhow::Result;
use ash::vk;
use std::sync::Arc;

pub(super) struct Commands {
    device: Arc<Device>,
    pool: vk::CommandPool,
    command: vk::CommandBuffer,
    pub acquired: vk::Semaphore,
    pub fence: vk::Fence,
    pub present_fence: vk::Fence,
}
impl Commands {
    pub fn new(device: Arc<Device>) -> Result<Self> {
        let mut this = Self {
            device,
            pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            acquired: vk::Semaphore::null(),
            fence: vk::Fence::null(),
            present_fence: vk::Fence::null(),
        };
        unsafe {
            this.pool = this.device.raw.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(this.device.family),
                None,
            )?;
            this.command = this.device.raw.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(this.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            this.acquired = this
                .device
                .raw
                .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            this.fence = this
                .device
                .raw
                .create_fence(&vk::FenceCreateInfo::default(), None)?;
            this.present_fence = this
                .device
                .raw
                .create_fence(&vk::FenceCreateInfo::default(), None)?;
        }
        Ok(this)
    }
    pub fn is_complete(&self, copy: bool, present: bool) -> Result<bool> {
        unsafe {
            if copy && !self.device.raw.get_fence_status(self.fence)? {
                return Ok(false);
            }
            if present && !self.device.raw.get_fence_status(self.present_fence)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    pub fn wait(&self, copy: bool, present: bool) -> Result<()> {
        let fences = [self.fence, self.present_fence];
        let required = match (copy, present) {
            (true, true) => &fences[..],
            (true, false) => &fences[..1],
            (false, true) => &fences[1..],
            (false, false) => return Ok(()),
        };
        unsafe {
            self.device
                .raw
                .wait_for_fences(required, true, 60_000_000_000)?;
        }
        Ok(())
    }
    pub fn submit(
        &self,
        source: vk::Image,
        chain: &Swapchain,
        index: usize,
        size: [u32; 2],
    ) -> Result<()> {
        unsafe {
            let device = &self.device.raw;
            device.reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            device.begin_command_buffer(
                self.command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let destination = chain.images[index];
            let barrier = vk::ImageMemoryBarrier::default()
                .image(destination)
                .subresource_range(range)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .old_layout(if chain.initialized[index].get() {
                    vk::ImageLayout::PRESENT_SRC_KHR
                } else {
                    vk::ImageLayout::UNDEFINED
                })
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
            // Chain the layout transition after the acquisition wait at TRANSFER.
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            let layers = vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1);
            if chain.format == vk::Format::R8G8B8A8_UNORM {
                device.cmd_copy_image(
                    self.command,
                    source,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    destination,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::ImageCopy::default()
                        .src_subresource(layers)
                        .dst_subresource(layers)
                        .extent(vk::Extent3D {
                            width: size[0],
                            height: size[1],
                            depth: 1,
                        })],
                );
            } else {
                let offsets = [
                    vk::Offset3D::default(),
                    vk::Offset3D {
                        x: size[0] as i32,
                        y: size[1] as i32,
                        z: 1,
                    },
                ];
                device.cmd_blit_image(
                    self.command,
                    source,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    destination,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::ImageBlit::default()
                        .src_subresource(layers)
                        .dst_subresource(layers)
                        .src_offsets(offsets)
                        .dst_offsets(offsets)],
                    vk::Filter::NEAREST,
                );
            }
            let barrier = barrier
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::empty());
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            device.end_command_buffer(self.command)?;
            device.reset_fences(&[self.fence])?;
            device.queue_submit(
                self.device.queue,
                &[vk::SubmitInfo::default()
                    .wait_semaphores(&[self.acquired])
                    .wait_dst_stage_mask(&[vk::PipelineStageFlags::TRANSFER])
                    .command_buffers(&[self.command])
                    .signal_semaphores(&[chain.finished[index]])],
                self.fence,
            )?;
        }
        Ok(())
    }
}
impl Drop for Commands {
    fn drop(&mut self) {
        unsafe {
            self.device.raw.destroy_fence(self.fence, None);
            self.device.raw.destroy_fence(self.present_fence, None);
            self.device.raw.destroy_semaphore(self.acquired, None);
            self.device.raw.destroy_command_pool(self.pool, None);
        }
    }
}
