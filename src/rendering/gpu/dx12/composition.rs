use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Direct3D12::*,
        DirectComposition::*,
        Dxgi::{IDXGIFactory4, IDXGISwapChain3},
    },
};
mod background;
pub(super) use background::Background;

// Keep the complete composition tree alive for the swapchain's lifetime.
#[derive(Clone)]
pub(super) struct Composition {
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    _foreground: IDCompositionVisual,
    _background: IDCompositionVisual,
    _background_scale: IDCompositionScaleTransform,
    pub background: Background,
}

impl Composition {
    pub fn new(
        hwnd: HWND,
        swapchain: &IDXGISwapChain3,
        factory: &IDXGIFactory4,
        queue: &ID3D12CommandQueue,
    ) -> windows::core::Result<Self> {
        unsafe {
            let device: IDCompositionDevice = DCompositionCreateDevice2(None)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let visual = device.CreateVisual()?;
            let foreground = device.CreateVisual()?;
            foreground.SetContent(swapchain)?;
            let background = Background::new(factory, queue)?;
            let background_visual = device.CreateVisual()?;
            background_visual.SetContent(&background.swapchain)?;
            let scale = device.CreateScaleTransform()?;
            // The window clips this solid layer. Cover every supported viewport,
            // including growth while its next GPU frame has not been submitted.
            scale.SetScaleX2(D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION as f32)?;
            scale.SetScaleY2(D3D12_REQ_TEXTURE2D_U_OR_V_DIMENSION as f32)?;
            background_visual.SetTransform(&scale)?;
            visual.AddVisual(&background_visual, false, None)?;
            visual.AddVisual(&foreground, true, &background_visual)?;
            target.SetRoot(&visual)?;
            device.Commit()?;
            Ok(Self {
                _device: device,
                _target: target,
                _visual: visual,
                _foreground: foreground,
                _background: background_visual,
                _background_scale: scale,
                background,
            })
        }
    }
}
