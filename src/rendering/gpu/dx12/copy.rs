use anyhow::Result;
use std::mem::ManuallyDrop;
use windows::{Win32::Graphics::Direct3D12::*, core::Interface};
pub(super) struct Targets<'a> {
    pub viewport: &'a ID3D12Resource,
    pub background: Option<&'a ID3D12Resource>,
}
#[derive(Clone)]
pub struct Commands {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    rtv: ID3D12DescriptorHeap,
}
impl Commands {
    pub fn new(device: &ID3D12Device) -> Result<Self> {
        unsafe {
            let allocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            let rtv = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 2,
                ..Default::default()
            })?;
            Ok(Self {
                allocator,
                list,
                rtv,
            })
        }
    }
    /// Reset only after completion, releasing old swapchain references without reallocating commands.
    pub fn release_references(&self) -> Result<()> {
        unsafe {
            self.allocator.Reset()?;
            self.list.Reset(&self.allocator, None)?;
            self.list.Close()?;
        }
        Ok(())
    }
    pub fn submit(
        &self,
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        source: &ID3D12Resource,
        targets: Targets<'_>,
        size: [u32; 2],
        background: crate::Color,
    ) -> Result<()> {
        unsafe {
            let destination = targets.viewport;
            self.allocator.Reset()?;
            self.list.Reset(&self.allocator, None)?;
            transition(
                &self.list,
                destination,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            let rtv = self.rtv.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(destination, None, rtv);
            let background_rgba = [
                f32::from(background.r) / 255.0,
                f32::from(background.g) / 255.0,
                f32::from(background.b) / 255.0,
                1.0,
            ];
            // Root-cause fix: spare swapchain capacity must never retain content
            // from an older viewport when Windows reveals it during live resize.
            self.list.ClearRenderTargetView(rtv, &background_rgba, None);
            if let Some(background_image) = targets.background {
                transition(
                    &self.list,
                    background_image,
                    D3D12_RESOURCE_STATE_PRESENT,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                );
                let background_rtv = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: rtv.ptr
                        + device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV)
                            as usize,
                };
                device.CreateRenderTargetView(background_image, None, background_rtv);
                self.list
                    .ClearRenderTargetView(background_rtv, &background_rgba, None);
                transition(
                    &self.list,
                    background_image,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    D3D12_RESOURCE_STATE_PRESENT,
                );
            }
            transition(
                &self.list,
                destination,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COPY_DEST,
            );
            // Capacity may exceed the client extent; copy only the logical viewport.
            let mut source_location = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(source.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                ..Default::default()
            };
            let mut destination_location = D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(destination.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                ..Default::default()
            };
            self.list.CopyTextureRegion(
                &destination_location,
                0,
                0,
                0,
                &source_location,
                Some(&D3D12_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: size[0],
                    bottom: size[1],
                    back: 1,
                }),
            );
            ManuallyDrop::drop(&mut source_location.pResource);
            ManuallyDrop::drop(&mut destination_location.pResource);
            transition(
                &self.list,
                destination,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_PRESENT,
            );
            self.list.Close()?;
            queue.ExecuteCommandLists(&[Some(self.list.cast()?)]);
            Ok(())
        }
    }
}
pub(super) fn transition(
    list: &ID3D12GraphicsCommandList,
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) {
    unsafe {
        let mut barrier = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: ManuallyDrop::new(Some(resource.clone())),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: before,
                    StateAfter: after,
                }),
            },
            ..Default::default()
        };
        list.ResourceBarrier(std::slice::from_ref(&barrier));
        ManuallyDrop::drop(&mut (*barrier.Anonymous.Transition).pResource);
    }
}
