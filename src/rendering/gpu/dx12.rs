//! DXGI host ownership and frame retirement. Tileink renders to a persistent
//! RGBA8 UAV; presentation performs one same-format GPU copy.
use crate::{
    frame::{FrameAttempt, FrameDeferReason},
    rendering::config::PresentationConfig,
    window::platform_window::PlatformWindow,
};
use anyhow::{Result, anyhow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use tileink::native_interop::dx12::{ContextDescriptor, TextureDescriptor};
use tileink::{NativeContext, NativeSubmission, NativeTargetSubmission, NativeTexture};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        Graphics::{
            Direct3D::*,
            Direct3D12::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};
mod composition;
#[cfg(test)]
mod composition_tests;
mod copy;
#[cfg(test)]
mod copy_tests;
#[cfg(test)]
mod motion_benchmark;
mod presentation;
#[cfg(test)]
mod tests;
struct Frame {
    copy: copy::Commands,
    completion: u64,
    rendering: Option<NativeSubmission>,
}
pub(crate) struct Host {
    policy: presentation::Policy,
    image: Option<NativeTexture>,
    source: Option<ID3D12Resource>,
    frames: Vec<Frame>,
    context: NativeContext,
    swapchain: IDXGISwapChain3,
    composition: composition::Composition,
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    serial: u64,
    size: [u32; 2],
    capacity: [u32; 2],
    pub history_generation: u64,
    index: usize,
    unconfirmed: bool,
    configuration_pending: bool,
    pub incoming: D3D12_RESOURCE_STATES,
    pub requested_size: [u32; 2],
    pub(super) configuration: super::native_configuration::Configuration,
    window: Arc<PlatformWindow>,
}

fn create_factory() -> Result<IDXGIFactory4> {
    unsafe {
        #[cfg(test)]
        {
            use anyhow::Context;
            use std::sync::OnceLock;

            // All test hosts enter here before creating a device. Tileink serializes D3D12
            // validation, but DXGI can still defer its own debug setup until the first
            // composition swapchain. Finish it once so concurrent swapchains never see
            // a partially initialized debug interface.
            static DXGI_DEBUG: OnceLock<windows::core::Result<()>> = OnceLock::new();
            NativeContext::enable_dx12_validation().map_err(super::native_error)?;
            DXGI_DEBUG
                .get_or_init(|| {
                    CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_DEBUG).map(drop)
                })
                .clone()
                .context("initialize DXGI validation for DX12 tests")?;
        }
        Ok(CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?)
    }
}

impl Host {
    pub fn new(
        window: Arc<PlatformWindow>,
        size: (u32, u32),
        config: PresentationConfig,
    ) -> Result<Self> {
        unsafe {
            let factory = create_factory()?;
            let mut tearing = 0u32;
            let supports_tearing = factory.cast::<IDXGIFactory5>().is_ok_and(|factory| {
                factory
                    .CheckFeatureSupport(
                        DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                        (&mut tearing as *mut u32).cast(),
                        std::mem::size_of::<u32>() as u32,
                    )
                    .is_ok()
                    && tearing != 0
            });
            let policy = presentation::Policy::new(config, supports_tearing)?;
            let adapter = factory.EnumAdapters1(0)?;
            let mut device = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?;
            let device: ID3D12Device = device.ok_or_else(|| anyhow!("missing DX12 device"))?;
            #[cfg(test)]
            {
                let description = adapter.GetDesc1()?;
                let end = description
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(description.Description.len());
                let name = String::from_utf16_lossy(&description.Description[..end]);
                let id = device.GetAdapterLuid();
                let mut luid = [0; 8];
                luid[..4].copy_from_slice(&id.LowPart.to_le_bytes());
                luid[4..].copy_from_slice(&id.HighPart.to_le_bytes());
                super::testing::identity("native/DX12", &name, &luid)?;
            }
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })?;
            let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
                return Err(anyhow!("expected Win32 window"));
            };

            let swapchain: IDXGISwapChain3 = factory
                .CreateSwapChainForComposition(
                    &queue,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: size.0,
                        Height: size.1,
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: policy.buffers,
                        Flags: if policy.supports_tearing {
                            DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32
                        } else {
                            0
                        },
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                        // Composition requires STRETCH, but the foreground visual
                        // has an identity mapping and the full-capacity source.
                        Scaling: DXGI_SCALING_STRETCH,
                        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                        ..Default::default()
                    },
                    None,
                )?
                .cast()?;
            let composition = composition::Composition::new(
                HWND(handle.hwnd.get() as *mut _),
                &swapchain,
                &factory,
                &queue,
            )?;
            let context = NativeContext::from_dx12(ContextDescriptor {
                device: device.clone(),
                queue: queue.clone(),
                validation: cfg!(test),
            })
            .map_err(super::native_error)?;
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let mut frames = Vec::new();
            for _ in 0..config.max_frames_in_flight.get() {
                frames.push(Frame {
                    copy: copy::Commands::new(&device)?,
                    completion: 0,
                    rendering: None,
                });
            }
            let mut this = Self {
                requested_size: [size.0, size.1],
                configuration: super::native_configuration::Configuration::default(),
                window,
                policy,
                image: None,
                source: None,
                frames,
                context,
                swapchain,
                composition,
                device,
                queue,
                fence,
                serial: 0,
                size: [size.0, size.1],
                capacity: [size.0, size.1],
                history_generation: 0,
                index: 0,
                unconfirmed: false,
                configuration_pending: false,
                incoming: D3D12_RESOURCE_STATE_COMMON,
            };
            let history = super::native_history::next(this.history_generation)?;
            this.create_target(this.capacity, history)?;
            Ok(this)
        }
    }
    fn create_target(&mut self, capacity: [u32; 2], history: u64) -> Result<()> {
        // DXGI flip buffers cannot be UAV targets on this host. Render directly
        // into a persistent host RGBA8 allocation, then perform one GPU-only copy.
        unsafe {
            let mut resource = None;
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: capacity[0] as u64,
                    Height: capacity[1],
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut resource,
            )?;
            let resource: ID3D12Resource =
                resource.ok_or_else(|| anyhow!("missing host render target"))?;
            self.image = Some(
                self.context
                    .import_dx12_texture(TextureDescriptor {
                        resource: resource.clone(),
                        initialized: false,
                        initial_state: D3D12_RESOURCE_STATE_COMMON,
                        final_state: D3D12_RESOURCE_STATE_COPY_SOURCE,
                    })
                    .map_err(super::native_error)?,
            );
            self.source = Some(resource);
            self.capacity = capacity;
            self.history_generation = history;
            self.incoming = D3D12_RESOURCE_STATE_COMMON;
        }
        Ok(())
    }
    fn wait(&mut self, index: usize) -> Result<()> {
        let frame = &mut self.frames[index];
        unsafe {
            if self.fence.GetCompletedValue() == u64::MAX {
                return Err(anyhow!("DX12 device removed"));
            }
            if self.fence.GetCompletedValue() < frame.completion {
                // A null event makes this explicit frame-retirement call block.
                self.fence
                    .SetEventOnCompletion(frame.completion, HANDLE::default())?;
            }
        }
        if let Some(rendering) = frame.rendering.take() {
            rendering.wait().map_err(super::native_error)?;
        }
        Ok(())
    }
    fn try_wait(&mut self, index: usize) -> Result<bool> {
        let completed = unsafe { self.fence.GetCompletedValue() };
        anyhow::ensure!(completed != u64::MAX, "DX12 device removed");
        let frame = &self.frames[index];
        if completed < frame.completion {
            return Ok(false);
        }
        if let Some(rendering) = &frame.rendering
            && !rendering.is_complete().map_err(super::native_error)?
        {
            return Ok(false);
        }
        self.wait(index)?;
        Ok(true)
    }
    fn retire(&mut self) -> Result<()> {
        for index in 0..self.frames.len() {
            self.wait(index)?;
        }
        Ok(())
    }
}
impl Host {
    pub fn context(&self) -> &NativeContext {
        &self.context
    }
    #[cfg(test)]
    pub fn target_allocation(&self) -> (u64, [u32; 2]) {
        (
            self.source.as_ref().unwrap().as_raw() as usize as u64,
            self.capacity,
        )
    }
    #[cfg(test)]
    pub fn check_validation(&mut self) -> Result<()> {
        self.retire()?;
        self.context.check_validation().map_err(super::native_error)
    }
    pub fn configure(&mut self) -> Result<()> {
        self.configuration_pending = false;
        self.configuration.check()?;
        let result = self.configure_target();
        self.configuration.complete(result)
    }
    pub fn begin_configuration(&mut self) -> Result<()> {
        self.configuration.check()?;
        // Layout needs only CPU state. Let the previous frame finish while layout
        // runs, then pay only the remaining retirement wait at the mandatory join.
        self.configuration_pending = true;
        Ok(())
    }
    pub fn finish_configuration(&mut self) -> Result<()> {
        if self.configuration_pending {
            self.configure()
        } else {
            self.configuration.check()
        }
    }
    fn configure_target(&mut self) -> Result<()> {
        if self.unconfirmed {
            anyhow::bail!("DX12 host has an unconfirmed submission");
        }
        let size = self.requested_size;
        let capacity = crate::rendering::target_capacity::resized_capacity(
            (self.capacity[0], self.capacity[1]),
            (size[0], size[1]),
            D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION,
        );
        if capacity.is_some() || self.image.is_none() {
            let capacity = capacity.map_or(self.capacity, |(width, height)| [width, height]);
            let history = super::native_history::next(self.history_generation)?;
            self.retire()?;
            // Reset completed command lists to release their back-buffer references.
            for frame in &mut self.frames {
                frame.copy.release_references()?;
            }
            unsafe {
                self.swapchain.ResizeBuffers(
                    self.policy.buffers,
                    capacity[0],
                    capacity[1],
                    DXGI_FORMAT_R8G8B8A8_UNORM,
                    if self.policy.supports_tearing {
                        DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING
                    } else {
                        DXGI_SWAP_CHAIN_FLAG(0)
                    },
                )?;
            }
            self.create_target(capacity, history)?;
        }
        // The identity visual preserves coordinates while capacity is reused. The
        // host copy initializes spare pixels, so growth cannot expose old content.
        self.size = size;
        Ok(())
    }
    pub fn acquire(&mut self) -> Result<FrameAttempt<NativeTexture>> {
        self.configuration.check()?;
        if self.size != self.requested_size || self.image.is_none() {
            self.configure()?;
        }
        if self.unconfirmed {
            anyhow::bail!("DX12 host has an unconfirmed submission");
        }
        // CPU frame slots are independent of DXGI buffer capacity.
        self.index = self.serial as usize % self.frames.len();
        // Root-cause fix: GPU waits inside WM_PAINT also stall Windows' modal
        // title-bar move loop. Retain this slot and let the scheduler retry.
        if !self.try_wait(self.index)? {
            return Ok(FrameAttempt::Deferred(FrameDeferReason::Timeout));
        }
        Ok(FrameAttempt::Complete(self.image.as_ref().unwrap().clone()))
    }
    pub fn present(
        &mut self,
        submission: NativeTargetSubmission,
    ) -> Result<crate::frame::FrameAttempt<()>> {
        let color = self.window.resize_background();
        let frame = &mut self.frames[self.index];
        if submission.outgoing.state != D3D12_RESOURCE_STATE_COPY_SOURCE {
            return Err(anyhow!("unexpected DX12 output state"));
        }
        self.incoming = D3D12_RESOURCE_STATE_COPY_SOURCE;
        frame.rendering = Some(submission.submission);
        unsafe {
            let destination: ID3D12Resource = self
                .swapchain
                .GetBuffer(self.swapchain.GetCurrentBackBufferIndex())?;
            let background = self.composition.background.acquire(color)?;
            self.unconfirmed = true;
            frame.copy.submit(
                &self.device,
                &self.queue,
                self.source.as_ref().unwrap(),
                copy::Targets {
                    viewport: &destination,
                    background: background.as_ref(),
                },
                self.size,
                color,
            )?;
            self.serial += 1;
            // Completion covers host copy commands, beyond Tileink's own fence.
            let status = self.swapchain.Present(
                self.policy.interval,
                DXGI_PRESENT_DO_NOT_WAIT
                    | if self.policy.allow_tearing {
                        DXGI_PRESENT_ALLOW_TEARING
                    } else {
                        DXGI_PRESENT(0)
                    },
            );
            let background_status = if background.is_some() {
                self.composition.background.present(color)
            } else {
                windows::core::HRESULT(0)
            };
            // A busy Present still leaves the host copy in flight. Fence it
            // before returning Deferred so retry cannot reset its allocator early.
            self.queue.Signal(&self.fence, self.serial)?;
            frame.completion = self.serial;
            self.unconfirmed = false;
            presentation::composed_outcome(status, background_status)
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        if self.unconfirmed || self.retire().is_err() {
            // A failed fence signal cannot prove host copy/present completion.
            // Keep the complete GPU ownership chain, just as Tileink does internally.
            std::mem::forget((
                self.window.clone(),
                self.device.clone(),
                self.queue.clone(),
                self.fence.clone(),
                self.swapchain.clone(),
                self.composition.clone(),
                self.image.clone(),
                self.source.clone(),
                self.context.clone(),
                self.frames
                    .iter()
                    .map(|frame| frame.copy.clone())
                    .collect::<Vec<_>>(),
            ));
        }
    }
}
