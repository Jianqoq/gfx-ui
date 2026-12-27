use super::*;
use crate::{
    rendering::{config::RenderConfig, gpu::Gpu},
    window::{
        app_event::AppEvent, platform_event_loop::NativeEventLoop,
        platform_window::PlatformWindowOptions,
    },
};

fn test_gpu() -> (NativeEventLoop<AppEvent>, Arc<PlatformWindow>, Gpu) {
    let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Vulkan window tests",
            inner_size: Some((320, 240)),
            minimum_inner_size: (0, 0),
            position: Some((100, 100)),
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    let mut gpu = pollster::block_on(Gpu::new(
        window.clone(),
        (320, 240),
        RenderConfig::default(),
    ))
    .unwrap();
    gpu.begin_configuration().unwrap();
    assert!(matches!(
        gpu.finish_configuration().unwrap(),
        FrameAttempt::Complete(())
    ));
    (event_loop, window, gpu)
}

#[test]
fn swapchain_starts_without_external_overlay_layers() {
    use windows::{Win32::System::LibraryLoader::GetModuleHandleW, core::w};

    // Check a live swapchain. Setting an opt-out after creating the instance leaves the
    // overlay in its dispatch chain, even though the environment looks correct.
    let (_events, _window, mut gpu) = test_gpu();
    for (variable, module) in [
        ("DISABLE_RTSS_LAYER", w!("RTSSVkLayer64.dll")),
        ("DISABLE_GAMEPP_LAYER", w!("GPP_VKLayer64.dll")),
    ] {
        assert!(
            unsafe { GetModuleHandleW(module) }.is_err(),
            "{variable} did not prevent overlay loading"
        );
        // Also exercise the opt-outs on machines without these overlays installed.
        assert_eq!(std::env::var(variable).as_deref(), Ok("1"), "{variable}");
    }
    gpu.backend.check_validation().unwrap();
}

#[test]
#[ignore = "requires an unobstructed interactive Windows desktop"]
fn exact_extent_keeps_desktop_pixels_during_resize() {
    use crate::rendering::gpu::renderer::Scene;
    use windows::Win32::{Graphics::Dwm::*, UI::WindowsAndMessaging::*};
    let (events, window, mut gpu) = test_gpu();
    let FrameAttempt::Complete(plan) = surface_plan::Plan::query(
        &gpu.backend.device,
        [320, 240],
        gpu.backend.config,
        &mut super::surface_formats::SurfaceFormats::default(),
    )
    .unwrap() else {
        panic!("valid viewport deferred")
    };
    if !plan.pixel_mapping {
        return;
    }
    let hwnd = window.hwnd();
    unsafe {
        let disabled = 1i32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&disabled as *const i32).cast(),
            4,
        )
        .unwrap();
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            100,
            100,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        DwmFlush().unwrap();
    }
    let mut renderer = gpu.create_renderer((320, 240)).unwrap();
    let mut fonts = tileink::TextFontSystem::new();
    let mut text = tileink::TextContext::new();
    for size in [(320, 240), (260, 180), (320, 240)] {
        window.request_inner_size(size).unwrap();
        gpu.resize(size).unwrap();
        let mut canvas = tileink::Canvas::new(size.0, size.1, 1.0);
        canvas.push_rect(
            peniko::kurbo::Rect::new(0., 0., size.0 as f64, size.1 as f64),
            tileink::Radius::ZERO,
            peniko::Color::WHITE,
        );
        canvas.push_rect(
            peniko::kurbo::Rect::new(9., 7., 13., 11.),
            tileink::Radius::ZERO,
            peniko::Color::from_rgb8(255, 0, 0),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let frame = crate::rendering::gpu::native_acceptance::acquire_ready(&mut gpu, &events);
            let submission = renderer
                .render(
                    Scene::Immediate(&canvas),
                    &mut fonts,
                    &mut text,
                    frame.target().unwrap(),
                )
                .unwrap();
            gpu.prepare_present(&frame, &submission, None).unwrap();
            if matches!(
                gpu.present(frame, submission).unwrap(),
                FrameAttempt::Complete(())
            ) {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
        }
        let chain = gpu.backend.chain.as_ref().unwrap().handle;
        gpu.begin_configuration().unwrap();
        assert!(matches!(
            gpu.finish_configuration().unwrap(),
            FrameAttempt::Complete(())
        ));
        assert_eq!(
            gpu.backend.chain.as_ref().unwrap().handle,
            chain,
            "unchanged native extent must keep its swapchain"
        );
        gpu.backend.check_validation().unwrap();
        wait_for_pixel(hwnd, 20, 20, 0x00ffffff);
        wait_for_pixel(hwnd, 10, 8, 0x000000ff);
        wait_for_pixel(hwnd, size.0 as i32 - 10, size.1 as i32 - 10, 0x00ffffff);
        // Read the compositor, not the offscreen render target. Enlargement before
        // a new frame must not stretch the 4x4 marker. Win32 may fill newly
        // exposed client pixels until the next present, regardless of image capacity.
        window.request_inner_size((320, 240)).unwrap();
        unsafe {
            DwmFlush().unwrap();
        }
        for y in 5..13 {
            for x in 7..15 {
                let expected = if (9..13).contains(&x) && (7..11).contains(&y) {
                    0x000000ff
                } else {
                    0x00ffffff
                };
                assert_eq!(desktop_pixel(hwnd, x, y), expected, "marker ({x},{y})");
            }
        }
    }
    gpu.backend.check_validation().unwrap();
}

fn desktop_pixel(hwnd: windows::Win32::Foundation::HWND, x: i32, y: i32) -> u32 {
    use windows::Win32::{Foundation::POINT, Graphics::Gdi::*};
    unsafe {
        let mut point = POINT { x, y };
        assert!(ClientToScreen(hwnd, &mut point).as_bool());
        let dc = GetDC(None);
        assert!(!dc.is_invalid());
        let pixel = GetPixel(dc, point.x, point.y).0;
        ReleaseDC(None, dc);
        pixel
    }
}
fn wait_for_pixel(hwnd: windows::Win32::Foundation::HWND, x: i32, y: i32, expected: u32) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while desktop_pixel(hwnd, x, y) != expected && std::time::Instant::now() < deadline {
        unsafe {
            windows::Win32::Graphics::Dwm::DwmFlush().unwrap();
        }
    }
    assert_eq!(desktop_pixel(hwnd, x, y), expected, "desktop ({x},{y})");
}
