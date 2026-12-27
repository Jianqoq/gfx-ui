use windows::Win32::Graphics::{
    Direct3D12::*,
    Dxgi::{Common::*, *},
};

/// A single solid texel covers exposed client area without allocating a
/// desktop-sized texture or stretching any foreground UI pixels.
#[derive(Clone)]
pub struct Background {
    pub swapchain: IDXGISwapChain3,
    color: Option<crate::Color>,
}

impl Background {
    pub fn new(factory: &IDXGIFactory4, queue: &ID3D12CommandQueue) -> windows::core::Result<Self> {
        unsafe {
            use windows::core::Interface;
            let swapchain = factory
                .CreateSwapChainForComposition(
                    queue,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: 1,
                        Height: 1,
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: 2,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                        Scaling: DXGI_SCALING_STRETCH,
                        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                        ..Default::default()
                    },
                    None,
                )?
                .cast()?;
            Ok(Self {
                swapchain,
                color: None,
            })
        }
    }

    pub fn acquire(&self, color: crate::Color) -> windows::core::Result<Option<ID3D12Resource>> {
        if self.color == Some(color) {
            return Ok(None);
        }
        unsafe {
            self.swapchain
                .GetBuffer(self.swapchain.GetCurrentBackBufferIndex())
                .map(Some)
        }
    }

    pub fn present(&mut self, color: crate::Color) -> windows::core::HRESULT {
        let status = unsafe { self.swapchain.Present(0, DXGI_PRESENT_DO_NOT_WAIT) };
        record_present(&mut self.color, color, status);
        status
    }
}

fn record_present(
    cache: &mut Option<crate::Color>,
    color: crate::Color,
    status: windows::core::HRESULT,
) {
    // Rejected or occluded presents must leave the desired color pending for retry.
    if status == windows::core::HRESULT(0) {
        *cache = Some(color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_accepted_present_updates_the_background_cache() {
        use windows::{Win32::Foundation::DXGI_STATUS_OCCLUDED, core::HRESULT};
        let old = crate::Color::rgb(1, 2, 3);
        let desired = crate::Color::rgb(4, 5, 6);
        for initial in [None, Some(old)] {
            let mut cache = initial;
            for rejected in [
                DXGI_ERROR_WAS_STILL_DRAWING,
                DXGI_STATUS_OCCLUDED,
                DXGI_ERROR_DEVICE_REMOVED,
            ] {
                record_present(&mut cache, desired, rejected);
                assert_eq!(cache, initial);
            }
            record_present(&mut cache, desired, HRESULT(0));
            assert_eq!(cache, Some(desired));
        }
    }
}
