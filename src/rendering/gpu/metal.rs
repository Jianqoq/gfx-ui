//! AppKit presentation with a persistent RGBA target and an ordered Metal queue.
//! The UI and Tileink retain their existing transaction/history/capture semantics.
mod policy;
mod present;
#[cfg(test)]
mod present_tests;
mod retirement;
use crate::{
    frame::{FrameAttempt, FrameDeferReason},
    rendering::config::PresentationConfig,
    window::platform_window::PlatformWindow,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::NSView;
use objc2_core_foundation::CGSize;
use objc2_metal::*;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{collections::VecDeque, sync::Arc};
use tileink::native_interop::metal::{ContextDescriptor, TextureDescriptor};
use tileink::{NativeContext, NativeTargetSubmission, NativeTexture};
type Object<T> = Retained<ProtocolObject<T>>;

fn target_descriptor(capacity: (u32, u32)) -> Retained<MTLTextureDescriptor> {
    let desc = MTLTextureDescriptor::new();
    desc.setTextureType(MTLTextureType::Type2D);
    desc.setPixelFormat(MTLPixelFormat::RGBA8Unorm);
    // SAFETY: validated viewport and bounded shared capacity policy.
    unsafe {
        desc.setWidth(capacity.0 as usize);
        desc.setHeight(capacity.1 as usize);
    }
    desc.setStorageMode(MTLStorageMode::Private);
    desc.setHazardTrackingMode(MTLHazardTrackingMode::Tracked);
    // Tileink's fine stage renders into this imported texture as a color attachment.
    desc.setUsage(
        MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite | MTLTextureUsage::RenderTarget,
    );
    desc
}

/// Exclusive access to the persistent target during one frame attempt. Aborting
/// drops this lease without borrowing a scarce Core Binding drawable.
pub(crate) struct FrameLease;
pub(super) struct Host {
    pub requested_size: [u32; 2],
    pub configuration: super::native_configuration::Configuration,
    pub history_generation: u64,
    context: NativeContext,
    device: Object<dyn MTLDevice>,
    queue: Object<dyn MTLCommandQueue>,
    layer: Retained<CAMetalLayer>,
    opaque_content: bool,
    #[cfg(feature = "native-window-tests")]
    defer_drawable: bool,
    pipeline: Object<dyn MTLRenderPipelineState>,
    target: Option<(NativeTexture, Object<dyn MTLTexture>)>,
    acquired: std::rc::Weak<FrameLease>,
    frames: VecDeque<retirement::Frame>,
    policy: policy::Policy,
    size: [u32; 2],
    name: String,
    failed: bool,
    // Keep the NSView/window alive until all frame owners and the layer retire.
    window: Arc<PlatformWindow>,
}
impl Host {
    pub fn new(
        window: Arc<PlatformWindow>,
        size: (u32, u32),
        config: PresentationConfig,
    ) -> anyhow::Result<Self> {
        let policy = policy::Policy::new(config)?;
        let device = if let Ok(id) = std::env::var("GFX_UI_METAL_GPU") {
            MTLCopyAllDevices()
                .iter()
                .find(|device| format!("{:016x}", device.registryID()) == id)
                .ok_or_else(|| anyhow::anyhow!("requested Metal registry ID unavailable"))?
        } else {
            MTLCreateSystemDefaultDevice()
                .ok_or_else(|| anyhow::anyhow!("Metal device unavailable"))?
        };
        let queue = device
            .newCommandQueue()
            .ok_or_else(|| anyhow::anyhow!("Metal queue creation failed"))?;
        // SAFETY: one UI-thread owner serializes host and Tileink submissions on
        // this queue. Imported pixels are never modified by an unrelated owner.
        let context = unsafe {
            NativeContext::from_metal(ContextDescriptor {
                device: device.clone(),
                queue: queue.clone(),
            })
        }
        .map_err(super::native_error)?;
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        layer.setFramebufferOnly(true);
        layer.setAllowsNextDrawableTimeout(true);
        layer.setMaximumDrawableCount(policy.buffers);
        layer.setDisplaySyncEnabled(policy.vsync);
        layer.setOpaque(false);
        // Present new pixels in the same Core Binding transaction as AppKit's
        // resized layer bounds; asynchronous presentation stretches the old frame.
        layer.setPresentsWithTransaction(true);
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            anyhow::bail!("Metal presentation requires an AppKit NSView")
        };
        // SAFETY: the owning PlatformWindow guarantees a live NSView on the UI
        // thread. It outlives this host, which exclusively controls its Metal layer.
        let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
        view.setWantsLayer(true);
        view.setLayer(Some(&layer));
        let pipeline = present::pipeline(&device)?;
        let name = device.name().to_string();
        log::info!(
            "native/Metal: {name}, registry {:016x}, BGRA8Unorm, buffers {}, slots {}, vsync {}",
            device.registryID(),
            policy.buffers,
            policy.in_flight,
            policy.vsync
        );
        let mut host = Self {
            requested_size: [size.0, size.1],
            configuration: Default::default(),
            history_generation: 0,
            context,
            device,
            queue,
            layer,
            opaque_content: false,
            #[cfg(feature = "native-window-tests")]
            defer_drawable: false,
            pipeline,
            target: None,
            acquired: Default::default(),
            frames: VecDeque::new(),
            policy,
            size: [0, 0],
            name,
            failed: false,
            window,
        };
        host.configure()?;
        Ok(host)
    }
    pub fn context(&self) -> &NativeContext {
        &self.context
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn max_dimension(&self) -> u32 {
        16384
    }
    pub fn configure(&mut self) -> anyhow::Result<()> {
        self.configuration.check()?;
        let result = self.configure_target();
        self.configuration.complete(result)
    }
    fn configure_target(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.failed, "Metal host has unconfirmed work");
        let size = self.requested_size;
        anyhow::ensure!(
            size.iter().all(|&n| n > 0 && n <= self.max_dimension()),
            "unsupported Metal viewport"
        );
        if self.size == size {
            return Ok(());
        }
        anyhow::ensure!(
            self.acquired.upgrade().is_none(),
            "cannot resize an acquired Metal frame"
        );
        let current = self
            .target
            .as_ref()
            .map_or((0, 0), |(texture, _)| texture.size());
        if let Some(capacity) = crate::rendering::target_capacity::resized_capacity(
            current,
            (size[0], size[1]),
            self.max_dimension(),
        ) {
            let history = super::native_history::next(self.history_generation)?;
            let desc = target_descriptor(capacity);
            let texture = self
                .device
                .newTextureWithDescriptor(&desc)
                .ok_or_else(|| anyhow::anyhow!("Metal target allocation failed"))?;
            let imported = unsafe {
                self.context.import_metal_texture(TextureDescriptor {
                    texture: texture.clone(),
                    initialized: false,
                })
            }
            .map_err(super::native_error)?;
            self.target = Some((imported, texture));
            self.history_generation = history;
        }
        self.layer
            .setDrawableSize(CGSize::new(size[0] as f64, size[1] as f64));
        self.size = size;
        Ok(())
    }
    pub fn acquire(
        &mut self,
    ) -> anyhow::Result<FrameAttempt<(NativeTexture, std::rc::Rc<FrameLease>)>> {
        self.configuration.check()?;
        anyhow::ensure!(!self.failed, "Metal host failed");
        anyhow::ensure!(
            self.acquired.upgrade().is_none(),
            "previous Metal frame was not presented"
        );
        let extent = self.window.raw_physical_size()?;
        if extent.0 == 0 || extent.1 == 0 {
            return Ok(FrameAttempt::Deferred(FrameDeferReason::Occluded));
        }
        self.retire_ready()?;
        if self.frames.len() >= self.policy.in_flight {
            self.wait_oldest()?;
        }
        let lease = std::rc::Rc::new(FrameLease);
        self.acquired = std::rc::Rc::downgrade(&lease);
        Ok(FrameAttempt::Complete((
            self.target.as_ref().unwrap().0.clone(),
            lease,
        )))
    }
    pub fn present(
        &mut self,
        lease: std::rc::Rc<FrameLease>,
        submission: NativeTargetSubmission,
    ) -> anyhow::Result<FrameAttempt<()>> {
        self.configuration.check()?;
        anyhow::ensure!(
            self.acquired
                .upgrade()
                .is_some_and(|current| std::rc::Rc::ptr_eq(&current, &lease)),
            "stale Metal frame"
        );
        self.acquired = Default::default();
        // Tileink has already submitted to this ordered queue. Retain its receipt
        // before any fallible presentation work, including drawable timeout. GPU
        // rendering can now overlap display backpressure instead of starting after it.
        self.frames.push_back(retirement::Frame {
            command: None,
            rendering: submission.submission,
        });
        let Some(drawable) = self.next_drawable() else {
            return Ok(FrameAttempt::Deferred(FrameDeferReason::Timeout));
        };
        let command = self
            .queue
            .commandBuffer()
            .ok_or_else(|| anyhow::anyhow!("Metal presentation command"))?;
        present::encode(
            &command,
            &self.pipeline,
            &self.target.as_ref().unwrap().1,
            &drawable.texture(),
        )?;
        self.frames.back_mut().unwrap().command = Some(command.clone());
        command.commit();
        // Transactional presentation must run on this UI thread, after scheduling.
        // presentDrawable on the command buffer would present asynchronously and
        // bypass the window geometry transaction. This waits for scheduling only,
        // not GPU completion; frame receipts still own in-flight resources.
        command.waitUntilScheduled();
        // Commit the declaration with the new pixels. Changing it during acquire
        // would mislabel the previous image when an attempted frame is abandoned.
        let opaque = self.window.opaque_content();
        if opaque != self.opaque_content {
            self.layer.setOpaque(opaque);
            self.opaque_content = opaque;
        }
        drawable.present();
        Ok(FrameAttempt::Complete(()))
    }
    fn next_drawable(&mut self) -> Option<Object<dyn CAMetalDrawable>> {
        #[cfg(feature = "native-window-tests")]
        if std::mem::take(&mut self.defer_drawable) {
            return None;
        }
        self.layer.nextDrawable()
    }
    #[cfg(feature = "native-window-tests")]
    pub fn defer_next_drawable(&mut self) {
        self.defer_drawable = true;
    }
    #[cfg(feature = "native-window-tests")]
    pub fn verify_unpresented_rendering_receipt(&self) {
        assert!(self.frames.iter().any(|frame| frame.command.is_none()));
    }
    #[cfg(feature = "native-window-tests")]
    pub fn verify_content_opacity(&self, expected: bool) {
        assert_eq!(self.layer.isOpaque(), expected);
    }
    #[cfg(feature = "native-window-tests")]
    pub fn verify_presentation_geometry(&self) {
        assert!(
            self.layer.presentsWithTransaction(),
            "window geometry and pixels must commit together"
        );
        assert_eq!(
            self.layer.drawableSize(),
            CGSize::new(self.size[0] as f64, self.size[1] as f64)
        );
    }
    #[cfg(feature = "native-window-tests")]
    pub fn target_allocation(&self) -> (u64, [u32; 2]) {
        let (_, texture) = self.target.as_ref().unwrap();
        (
            std::ptr::from_ref(&**texture) as *const () as u64,
            [texture.width() as u32, texture.height() as u32],
        )
    }
    #[cfg(feature = "native-window-tests")]
    pub fn check_validation(&mut self) -> anyhow::Result<()> {
        self.context.check_validation().map_err(super::native_error)
    }
}
