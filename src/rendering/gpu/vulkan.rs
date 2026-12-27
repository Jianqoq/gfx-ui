//! Vulkan rendering, presentation queues, and WSI ownership. Acquire is delayed until the
//! host copy so a failed scene recording never strands an acquired image.
mod configuration;
mod copy;
mod device;
mod pixel_mapping;
mod presentation;
#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod resize_tests;
mod retirement;
mod surface_formats;
mod surface_plan;
mod swapchain;
mod target;
#[cfg(test)]
mod validation;

use crate::{
    frame::{FrameAttempt, FrameDeferReason},
    rendering::config::PresentationConfig,
    window::platform_window::PlatformWindow,
};
use anyhow::Result;
use ash::vk;
use std::{rc::Rc, sync::Arc};
use tileink::native_interop::vulkan::ImageState;
use tileink::{NativeContext, NativeTargetSubmission, NativeTexture};

use retirement::Slot;
pub(crate) struct Host {
    worker: Option<configuration::Configuration>,
    image: Option<NativeTexture>,
    source: Option<Rc<target::Allocation>>,
    slots: Vec<Slot>,
    context: NativeContext,
    chain: Option<Rc<swapchain::Swapchain>>,
    device: Arc<device::Device>,
    config: PresentationConfig,
    size: [u32; 2],
    capacity: [u32; 2],
    pub history_generation: u64,
    slot: usize,
    rebuild: bool,
    unconfirmed: bool,
    pub requested_size: [u32; 2],
    pub(super) configuration: super::native_configuration::Configuration,
    pub incoming: ImageState,
}
pub(super) fn transfer_source() -> ImageState {
    ImageState {
        layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        stages: vk::PipelineStageFlags::TRANSFER,
        access: vk::AccessFlags::TRANSFER_READ,
        queue_family: vk::QUEUE_FAMILY_IGNORED,
    }
}
impl Host {
    pub fn new(
        window: Arc<PlatformWindow>,
        size: (u32, u32),
        config: PresentationConfig,
    ) -> Result<Self> {
        let (device, context) = device::Device::new(window)?;
        let mut slots = Vec::new();
        for _ in 0..config.max_frames_in_flight.get() {
            slots.push(Slot {
                commands: copy::Commands::new(device.clone())?,
                pending: false,
                present_pending: false,
                rendering: None,
                chain: None,
                source: None,
            });
        }
        Ok(Self {
            worker: Some(configuration::Configuration::new(device.clone())?),
            image: None,
            source: None,
            slots,
            context,
            chain: None,
            device,
            config,
            size: [0; 2],
            capacity: [0; 2],
            history_generation: 0,
            slot: 0,
            rebuild: true,
            unconfirmed: false,
            requested_size: [size.0, size.1],
            configuration: super::native_configuration::Configuration::default(),
            incoming: ImageState {
                layout: vk::ImageLayout::UNDEFINED,
                stages: vk::PipelineStageFlags::TOP_OF_PIPE,
                access: vk::AccessFlags::empty(),
                queue_family: vk::QUEUE_FAMILY_IGNORED,
            },
        })
    }
    pub fn context(&self) -> &NativeContext {
        &self.context
    }
    pub fn name(&self) -> &str {
        &self.device.name
    }
    pub fn max_dimension(&self) -> u32 {
        self.device.limits.max_image_dimension2_d
    }
    #[cfg(test)]
    pub fn target_allocation(&self) -> (u64, [u32; 2]) {
        use ash::vk::Handle;
        (self.source.as_ref().unwrap().image.as_raw(), self.capacity)
    }
    #[cfg(test)]
    pub fn retired_frame_generations(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| {
                slot.chain
                    .as_ref()
                    .is_some_and(|chain| chain.handle != self.chain.as_ref().unwrap().handle)
            })
            .count()
    }
    #[cfg(test)]
    pub fn check_validation(&mut self) -> Result<()> {
        self.finish_configuration()?;
        self.retire()?;
        validation::check(self.device.validation_messages())?;
        self.context.check_validation().map_err(super::native_error)
    }
    #[cfg(test)]
    pub fn teardown_check(&self) -> Box<dyn Fn() -> Result<()>> {
        let messages = self.device.validation_messages().clone();
        Box::new(move || validation::check(&messages))
    }
    fn retire(&mut self) -> Result<()> {
        for slot in &mut self.slots {
            slot.wait()?;
        }
        Ok(())
    }
    pub fn configure(&mut self) -> Result<FrameAttempt<()>> {
        self.begin_configuration()?;
        self.finish_configuration()
    }
    pub fn begin_configuration(&mut self) -> Result<()> {
        self.configuration.check()?;
        self.finish_configuration()?;
        let result = (|| {
            anyhow::ensure!(
                !self.unconfirmed,
                "Vulkan host has an unconfirmed submission"
            );
            if self.rebuild || self.size != self.requested_size {
                // Fresh capability queries overlap CPU layout. Create/destroy
                // stay on the HWND thread because those WSI calls can SendMessage.
                self.worker
                    .as_mut()
                    .unwrap()
                    .begin(configuration::Request {
                        size: self.requested_size,
                        config: self.config,
                    })?;
            }
            Ok(())
        })();
        self.configuration.complete(result)
    }
    pub fn finish_configuration(&mut self) -> Result<FrameAttempt<()>> {
        self.configuration.check()?;
        let result = (|| {
            let Some(outcome) = self.worker.as_mut().unwrap().finish()? else {
                return Ok(FrameAttempt::Complete(()));
            };
            let (size, plan) = match outcome {
                FrameAttempt::Complete(plan) => plan,
                FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
                FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
            };
            let replacement = if let Some(capacity) =
                crate::rendering::target_capacity::resized_capacity(
                    (self.capacity[0], self.capacity[1]),
                    (size[0], size[1]),
                    self.max_dimension(),
                ) {
                Some((
                    capacity,
                    super::native_history::next(self.history_generation)?,
                ))
            } else {
                None
            };
            let old = self
                .chain
                .as_ref()
                .map_or(vk::SwapchainKHR::null(), |chain| chain.handle);
            self.chain = Some(Rc::new(swapchain::Swapchain::new(
                self.device.clone(),
                plan,
                old,
            )?));
            if let Some((capacity, history)) = replacement {
                let capacity = [capacity.0, capacity.1];
                let allocation = target::Allocation::new(self.device.clone(), capacity)?;
                self.image = Some(allocation.import(&self.context, capacity)?);
                self.capacity = capacity;
                self.history_generation = history;
                self.source = Some(allocation);
                self.incoming = ImageState {
                    layout: vk::ImageLayout::UNDEFINED,
                    stages: vk::PipelineStageFlags::TOP_OF_PIPE,
                    access: vk::AccessFlags::empty(),
                    queue_family: vk::QUEUE_FAMILY_IGNORED,
                };
            }
            self.size = size;
            self.rebuild = false;
            Ok(FrameAttempt::Complete(()))
        })();
        self.configuration.complete(result)
    }
    pub fn acquire(&mut self) -> Result<FrameAttempt<NativeTexture>> {
        match self.finish_configuration()? {
            FrameAttempt::Complete(()) => {}
            FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
        }
        self.configuration.check()?;
        if self.rebuild || self.size != self.requested_size {
            match self.configure()? {
                FrameAttempt::Complete(()) => {}
                FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
                FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
            }
        }
        if self.unconfirmed {
            anyhow::bail!("Vulkan host has an unconfirmed submission");
        }
        // Root-cause fix: WM_PAINT runs inside Windows' modal move loop. Waiting
        // here stalls window positioning behind GPU work. Preserve this frame's
        // resources and let the scheduler retry after returning to Windows.
        if !self.slots[self.slot].try_wait()? {
            return Ok(FrameAttempt::Deferred(FrameDeferReason::Timeout));
        }
        Ok(FrameAttempt::Complete(self.image.as_ref().unwrap().clone()))
    }
    pub fn present(&mut self, submission: NativeTargetSubmission) -> Result<FrameAttempt<()>> {
        self.finish_configuration()?;
        if submission.outgoing.state != transfer_source() {
            anyhow::bail!("unexpected Vulkan output state");
        }
        self.incoming = transfer_source();
        let slot = &mut self.slots[self.slot];
        slot.rendering = Some(submission.submission);
        let chain = self.chain.as_ref().unwrap();
        unsafe {
            let (index, suboptimal) = match self.device.swapchains.acquire_next_image(
                chain.handle,
                // WSI availability must not introduce a second blocking wait
                // after nonblocking frame-slot admission.
                0,
                slot.commands.acquired,
                vk::Fence::null(),
            ) {
                Ok(result) => result,
                Err(vk::Result::TIMEOUT | vk::Result::NOT_READY) => {
                    return Ok(FrameAttempt::Deferred(FrameDeferReason::Timeout));
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.rebuild = true;
                    return Ok(FrameAttempt::Deferred(FrameDeferReason::Outdated));
                }
                Err(error) => return Err(error.into()),
            };
            // On any later failure, rebuild before another acquire. The signalled
            // acquire semaphore cannot be reused unless its wait was consumed.
            self.rebuild = true;
            self.unconfirmed = true;
            slot.chain = Some(chain.clone());
            slot.source = self.source.clone();
            slot.commands.submit(
                self.source.as_ref().unwrap().image,
                chain,
                index as usize,
                self.size,
            )?;
            self.unconfirmed = false;
            slot.pending = true;
            chain.initialized[index as usize].set(true);
            self.device
                .raw
                .reset_fences(&[slot.commands.present_fence])?;
            let fences = [slot.commands.present_fence];
            let mut completion = vk::SwapchainPresentFenceInfoEXT::default().fences(&fences);
            slot.present_pending = true;
            self.unconfirmed = true;
            let result = self.device.swapchains.queue_present(
                self.device.present_queue,
                &vk::PresentInfoKHR::default()
                    .wait_semaphores(&[chain.finished[index as usize]])
                    .swapchains(&[chain.handle])
                    .image_indices(&[index])
                    .push_next(&mut completion),
            );
            self.slot = (self.slot + 1) % self.slots.len();
            match result {
                Ok(changed) => {
                    self.unconfirmed = false;
                    self.rebuild = suboptimal || changed;
                    Ok(FrameAttempt::Complete(()))
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.unconfirmed = false;
                    Ok(FrameAttempt::Deferred(FrameDeferReason::Outdated))
                }
                Err(error) => Err(error.into()),
            }
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        drop(self.worker.take());
        if self.unconfirmed || self.retire().is_err() {
            // Unknown completion must retain every host allocation and imported
            // owner; releasing only the context would leave WSI handles dangling.
            std::mem::forget((
                self.image.take(),
                self.source.take(),
                std::mem::take(&mut self.slots),
                self.chain.take(),
                self.context.clone(),
                self.device.clone(),
            ));
        }
    }
}
