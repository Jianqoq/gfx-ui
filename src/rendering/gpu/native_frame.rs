#[cfg(not(feature = "metal"))]
use tileink::NativeContext;
use tileink::NativeTexture;

/// Keeps the imported image and its device alive through submission/presentation.
pub(crate) struct Frame {
    pub texture: NativeTexture,
    pub history: tileink::ExternalTextureHistoryId,
    #[cfg(feature = "metal")]
    pub lease: std::rc::Rc<super::metal::FrameLease>,
    #[cfg(not(feature = "metal"))]
    pub context: NativeContext,
    #[cfg(feature = "dx12")]
    pub incoming: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
    #[cfg(feature = "vulkan")]
    pub incoming: tileink::native_interop::vulkan::ImageState,
}

impl Frame {
    #[cfg(feature = "vulkan")]
    pub fn vulkan_target(&self) -> anyhow::Result<super::renderer::Target<'_>> {
        Ok(super::renderer::Target::Window(unsafe {
            self.context
                .vulkan_target_use(
                    tileink::NativeRenderTarget::persistent(&self.texture, self.history),
                    tileink::native_interop::vulkan::TargetSynchronization {
                        incoming: self.incoming,
                        outgoing: super::vulkan::transfer_source(),
                        waits: Vec::new(),
                        signals: Vec::new(),
                        owner: std::rc::Rc::new(self.texture.clone()),
                    },
                )
                .map_err(super::native_error)?
        }))
    }
    #[cfg(feature = "dx12")]
    pub fn dx12_target(&self) -> anyhow::Result<super::renderer::Target<'_>> {
        use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATE_COPY_SOURCE;
        // The host owns this resource and uses the same direct queue. Its only
        // intervening operation is a read-only copy, preserving COPY_SOURCE.
        Ok(super::renderer::Target::Window(unsafe {
            self.context
                .dx12_target_use(
                    tileink::NativeRenderTarget::persistent(&self.texture, self.history),
                    tileink::native_interop::dx12::TargetSynchronization {
                        incoming: self.incoming,
                        outgoing: D3D12_RESOURCE_STATE_COPY_SOURCE,
                        waits: Vec::new(),
                        signals: Vec::new(),
                    },
                )
                .map_err(super::native_error)?
        }))
    }
}

#[cfg(feature = "metal")]
impl Frame {
    pub fn metal_target(&self) -> super::renderer::Target<'_> {
        // Host and Tileink share one ordered queue. The host owns the imported
        // texture and does not access it concurrently outside this frame flow.
        super::renderer::Target::Window(unsafe {
            tileink::NativeRenderTarget::persistent(&self.texture, self.history)
                .with_metal_synchronization(Default::default())
        })
    }
}
