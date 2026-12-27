//! Desktop regression: GPU readback cannot detect compositor scaling or exposed gaps.
use super::tests;
use crate::{
    Color,
    frame::FrameAttempt,
    rendering::{
        config::{PresentMode, PresentationConfig},
        gpu::{
            Gpu,
            renderer::{FrameRenderer, Scene},
        },
    },
    window::{app_event::AppEvent, platform_event_loop::NativeEventLoop},
};
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::{
        Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute},
        Gdi::*,
    },
    UI::WindowsAndMessaging::*,
};

#[test]
#[ignore = "requires an unobstructed interactive Windows desktop"]
fn enlarged_window_before_next_frame_keeps_pixels_and_theme_background() {
    let mut supports_tearing = false;
    for mode in [
        PresentMode::Auto,
        PresentMode::VSync,
        PresentMode::Immediate,
    ] {
        if mode == PresentMode::Immediate && !supports_tearing {
            continue;
        }
        let (event_loop, mut gpu) = tests::test_gpu_with_presentation(PresentationConfig {
            mode,
            ..Default::default()
        });
        supports_tearing = gpu.backend.policy.supports_tearing;
        let color = crate::var::DerivedCell::new(Color::rgb(255, 0, 255));
        let _binding = gpu.backend.window.bind_resize_background(&color);
        let hwnd = gpu.backend.window.hwnd();
        unsafe {
            // Native show/restore animation is independent of renderer pixel mapping.
            let disabled = 1i32;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&disabled as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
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
        let mut renderer = gpu.create_renderer((160, 120)).unwrap();
        let mut canvas = tileink::Canvas::new(160, 120, 1.0);
        canvas.push_rect(
            peniko::kurbo::Rect::new(0.0, 0.0, 160.0, 120.0),
            tileink::Radius::ZERO,
            peniko::Color::WHITE,
        );
        canvas.push_rect(
            peniko::kurbo::Rect::new(9.0, 7.0, 13.0, 11.0),
            tileink::Radius::ZERO,
            peniko::Color::from_rgb8(255, 0, 0),
        );
        present(&mut gpu, &event_loop, &mut renderer, &canvas);
        wait_for_pixel(hwnd, 20, 20, 0x00ff_ffff);
        wait_for_pixel(hwnd, 10, 8, 0x0000_00ff);
        let marker = screen_pixels(hwnd, 6, 4, 10, 10);

        // Deliberately keep the old frame after doubling the actual HWND size.
        // This reproduces GPU-delayed growth beyond allocated swapchain capacity.
        gpu.backend.window.request_inner_size((320, 240)).unwrap();
        unsafe { DwmFlush().unwrap() };
        assert_eq!(
            screen_pixels(hwnd, 6, 4, 10, 10),
            marker,
            "resize changed fixed pixels"
        );
        wait_for_pixel(hwnd, 300, 200, 0x00ff_00ff);

        color.set(Color::BLACK);
        present(&mut gpu, &event_loop, &mut renderer, &canvas);
        wait_for_pixel(hwnd, 300, 200, 0);
        assert!(
            gpu.backend
                .composition
                .background
                .acquire(Color::BLACK)
                .unwrap()
                .is_none(),
            "an unchanged background must not require another GPU clear/present"
        );
        unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        present(&mut gpu, &event_loop, &mut renderer, &canvas);
        wait_for_pixel(hwnd, 20, 20, 0x00ff_ffff);
        assert_eq!(
            screen_pixels(hwnd, 6, 4, 10, 10),
            marker,
            "restore changed fixed pixels"
        );
        wait_for_pixel(hwnd, 300, 200, 0);
        gpu.backend.check_validation().unwrap();
    }
}

fn present(
    gpu: &mut Gpu,
    event_loop: &NativeEventLoop<AppEvent>,
    renderer: &mut FrameRenderer,
    canvas: &tileink::Canvas,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let frame = crate::rendering::gpu::native_acceptance::acquire_ready(gpu, event_loop);
        let submission = renderer
            .render(
                Scene::Immediate(canvas),
                &mut tileink::TextFontSystem::new(),
                &mut tileink::TextContext::new(),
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
        assert!(
            std::time::Instant::now() < deadline,
            "present remained unavailable"
        );
        event_loop
            .wait_and_dispatch(Some(std::time::Instant::now()), |_| {})
            .unwrap();
    }
    gpu.backend.check_validation().unwrap();
}

fn wait_for_pixel(hwnd: HWND, x: i32, y: i32, expected: u32) {
    // Synchronize with actual composition and native show/restore animations.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while screen_pixel(hwnd, x, y) != expected && std::time::Instant::now() < deadline {
        unsafe { DwmFlush().unwrap() };
    }
    assert_eq!(
        screen_pixel(hwnd, x, y),
        expected,
        "desktop pixel ({x}, {y})"
    );
}

fn screen_pixel(hwnd: HWND, x: i32, y: i32) -> u32 {
    screen_pixels(hwnd, x, y, 1, 1)[0]
}

fn screen_pixels(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> Vec<u32> {
    unsafe {
        let mut point = POINT { x, y };
        assert!(ClientToScreen(hwnd, &mut point).as_bool());
        let dc = GetDC(None);
        assert!(!dc.is_invalid());
        let memory = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, width, height);
        let old = SelectObject(memory, bitmap.into());
        let copied = BitBlt(
            memory,
            0,
            0,
            width,
            height,
            Some(dc),
            point.x,
            point.y,
            SRCCOPY | CAPTUREBLT,
        );
        let pixels = (0..height)
            .flat_map(|py| (0..width).map(move |px| GetPixel(memory, px, py).0))
            .collect();
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, dc);
        copied.unwrap();
        pixels
    }
}
