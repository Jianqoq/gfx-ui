//! Native acceptance shared by the main-thread macOS runner and Windows libtest.
use super::{Gpu, renderer::Scene};
use crate::{
    frame::FrameAttempt,
    rendering::{config::RenderConfig, screenshot::ScreenshotRegion},
    window::{
        app_event::AppEvent,
        platform_event_loop::NativeEventLoop,
        platform_window::{PlatformWindow, PlatformWindowOptions},
    },
};

pub(crate) fn run() {
    let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
    #[cfg(target_os = "macos")]
    crate::window::native_scope_tests::run(&event_loop);
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Backend frame lifetime regression",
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
    #[cfg(target_os = "macos")]
    crate::window::platform_event_loop::accessibility::verify_native_accessibility(
        &window,
        &event_loop,
    );
    window.show().unwrap();
    crate::renderer::verify_resize_images(window.clone(), &event_loop);
    verify_history_exhaustion(&window);
    #[cfg(feature = "vulkan")]
    verify_outdated_preflight_preserves_resources(&window);
    #[cfg(target_os = "macos")]
    crate::window::platform_window::verify_window_state(&window);
    #[cfg(feature = "vulkan")]
    let validate_teardown;
    {
        let mut config = RenderConfig::default();
        // Exercise explicit swapchain capacity independently of resource slots.
        config.presentation.preferred_buffer_count = std::num::NonZeroU32::new(3);
        let mut gpu = Gpu::new(window.clone(), (320, 240), config).unwrap();
        crate::renderer::verify_drawing_resources(&mut gpu, &window);
        #[cfg(feature = "vulkan")]
        {
            let host = &gpu.backend;
            validate_teardown = host.teardown_check();
        }
        #[cfg(feature = "metal")]
        {
            // Abandoning an acquired frame must return its drawable even when no
            // rendering submission exists; the next resize/acquire must remain legal.
            let FrameAttempt::Complete(aborted) = gpu.acquire().unwrap() else {
                panic!("initial acquisition deferred")
            };
            drop(aborted);
        }
        #[cfg(feature = "metal")]
        gpu.backend.verify_content_opacity(false);
        super::peer_order_tests::verify(&mut gpu, &event_loop);
        super::opacity_tests::verify(&mut gpu, &window);
        super::motion_tests::verify(&mut gpu, &window);
        super::icon_pixel_tests::verify(&mut gpu, &window);
        super::pixel_reference_tests::verify(&mut gpu, &window);
        super::current_color_tests::verify(&mut gpu, &window);
        super::text_content_box_tests::verify(&mut gpu, &window);
        super::text_selection_paint_tests::verify(&mut gpu, &window);
        super::text_transform_tests::verify(&mut gpu, &window);
        super::rich_text_pixel_tests::verify(&mut gpu, &window);
        super::text_glyph_fill_tests::verify(&mut gpu, &window);
        super::shadow_pixel_tests::verify(&mut gpu);
        super::backdrop_pixel_tests::verify(&mut gpu);
        super::backdrop_pixel_tests::verify_saturation_preserves_gaussian_halo(&mut gpu);
        super::backdrop_pixel_tests::verify_shadow_exclusion(&mut gpu);
        super::backdrop_widget_tests::verify(&mut gpu, &window);
        #[cfg(feature = "metal")]
        let opaque = crate::var::DerivedCell::new(true);
        #[cfg(feature = "metal")]
        let _opacity_binding = window.bind_opaque_content(&opaque);
        #[cfg(feature = "metal")]
        {
            // A declaration for the next image must not relabel the previous one
            // if the attempted frame is abandoned before presentation.
            let FrameAttempt::Complete(aborted) = gpu.acquire().unwrap() else {
                panic!("opacity acquisition deferred")
            };
            drop(aborted);
            gpu.backend.verify_content_opacity(false);
        }
        let mut renderer = gpu.create_renderer((320, 240)).unwrap();
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        #[cfg(feature = "metal")]
        {
            let mut canvas = tileink::Canvas::new(320, 240, 1.0);
            canvas.push_rect(
                peniko::kurbo::Rect::new(0.0, 0.0, 320.0, 240.0),
                tileink::Radius::ZERO,
                peniko::Color::from_rgb8(17, 31, 53),
            );
            let frame = acquire_ready(&mut gpu, &event_loop);
            let submission = renderer
                .render(
                    Scene::Immediate(&canvas),
                    &mut fonts,
                    &mut text,
                    frame.target().unwrap(),
                )
                .unwrap();
            gpu.backend.defer_next_drawable();
            assert!(matches!(
                gpu.present(frame, submission).unwrap(),
                FrameAttempt::Deferred(crate::frame::FrameDeferReason::Timeout)
            ));
            gpu.backend.verify_unpresented_rendering_receipt();
            gpu.backend.verify_content_opacity(false);
            // Reconfigure before retiring the unpresented render. Its old target
            // and staging must stay alive while the next generation is allocated.
            for size in [(400, 300), (320, 240)] {
                window.request_inner_size(size).unwrap();
                gpu.resize(size).unwrap();
                gpu.begin_configuration().unwrap();
                gpu.finish_configuration().unwrap();
                gpu.backend.verify_unpresented_rendering_receipt();
            }
        }
        let mut captures = Vec::new();
        let mut previous_allocation = None;
        for (width, height) in [(320, 240), (320, 240), (320, 240), (400, 300), (240, 180)] {
            assert_eq!(
                window.request_inner_size((width, height)).unwrap(),
                crate::window::native_window::NativeResize::Applied((width, height))
            );
            gpu.resize((width, height)).unwrap();
            gpu.begin_configuration().unwrap();
            gpu.finish_configuration().unwrap();
            #[cfg(feature = "metal")]
            gpu.backend.verify_presentation_geometry();
            {
                let allocation = gpu.backend.target_allocation();
                assert!(allocation.1[0] >= width && allocation.1[1] >= height);
                if let Some((identity, capacity)) = previous_allocation {
                    if width == 240 || capacity == allocation.1 {
                        assert_eq!(
                            identity, allocation.0,
                            "resize within capacity must reuse the allocation"
                        );
                    } else {
                        assert_ne!(identity, allocation.0, "growth must replace the target");
                    }
                }
                previous_allocation = Some(allocation);
            }
            #[cfg(feature = "vulkan")]
            if width == 400 {
                // Retained old generations prove resize did not drain in-flight slots.
                assert!(
                    gpu.backend.retired_frame_generations() > 0,
                    "old swapchain must stay pinned until its copy and present complete"
                );
            }
            let mut canvas = tileink::Canvas::new(width, height, 1.0);
            canvas.push_rect(
                peniko::kurbo::Rect::new(0.0, 0.0, width as f64, height as f64),
                tileink::Radius::ZERO,
                peniko::Color::from_rgb8(17, 31, 53),
            );
            canvas.push_rect(
                peniko::kurbo::Rect::new(5.25, 4.5, 25.75, 20.0),
                tileink::Radius::all(3.0),
                peniko::Color::from_rgba8(211, 91, 37, 139),
            );
            #[cfg(feature = "metal")]
            opaque.set(width != 240);
            let frame = acquire_ready(&mut gpu, &event_loop);
            let submission = renderer
                .render(
                    Scene::Immediate(&canvas),
                    &mut fonts,
                    &mut text,
                    frame.target().unwrap(),
                )
                .unwrap();
            // The first two submissions remain asynchronous; capture waits are
            // explicit and start only once the frame-slot ring has wrapped.
            let region = (!captures.is_empty() || width != 320)
                .then_some(ScreenshotRegion::new(0, 0, width, height));
            let pending = gpu.prepare_present(&frame, &submission, region).unwrap();
            assert!(matches!(
                gpu.present(frame, submission).unwrap(),
                FrameAttempt::Complete(())
            ));
            #[cfg(feature = "metal")]
            gpu.backend.verify_content_opacity(width != 240);
            if let Some(pending) = pending {
                captures.push(pending.finish().unwrap());
            }
        }
        // Independent widget capture uses a separate renderer/target and must
        // not borrow the window's incremental target history.
        let target = gpu.capture_target((9, 7)).unwrap();
        let mut capture_renderer = gpu.create_renderer((9, 7)).unwrap();
        let mut canvas = tileink::Canvas::new(9, 7, 1.0);
        canvas.push_rect(
            peniko::kurbo::Rect::new(0.0, 0.0, 9.0, 7.0),
            tileink::Radius::ZERO,
            peniko::Color::from_rgba8(64, 128, 192, 128),
        );
        let submission = capture_renderer
            .render(
                Scene::Immediate(&canvas),
                &mut fonts,
                &mut text,
                target.target(),
            )
            .unwrap();
        captures.push(
            gpu.read_capture(target, ScreenshotRegion::new(2, 1, 4, 3), submission)
                .unwrap()
                .finish()
                .unwrap(),
        );
        assert_eq!(captures.len(), 3);
        assert_eq!(captures[2].region(), ScreenshotRegion::new(2, 1, 4, 3));
        gpu.backend.check_validation().unwrap();
        // Compare backend runs as separate binaries: mutually exclusive Cargo
        // features must never be unified merely to build a parity harness.
        if let Some(directory) = std::env::var_os("GFX_UI_BACKEND_CAPTURE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            for (index, capture) in captures.iter().enumerate() {
                capture
                    .save(directory.join(format!("frame-{index}.png")))
                    .unwrap();
            }
        }
        {
            // Resize can supersede an unacquired swapchain. Keep target capacity
            // while handing off several generations without rendering between them.
            let allocation = gpu.backend.target_allocation();
            for size in [(241, 181), (243, 183), (240, 180)] {
                let outcome = window.request_inner_size(size).unwrap();
                let applied = window.raw_physical_size().unwrap();
                assert_eq!(
                    outcome,
                    crate::window::native_window::NativeResize::Applied(applied)
                );
                // AppKit rounds fractional logical points to whole points. GPU
                // configuration must follow the actual backing extent, not the request.
                let tolerance = window.scale_factor().unwrap().ceil() as u32 - 1;
                assert!(applied.0.abs_diff(size.0) <= tolerance);
                assert!(applied.1.abs_diff(size.1) <= tolerance);
                assert_eq!(window.raw_physical_size().unwrap(), applied);
                gpu.resize(applied).unwrap();
                gpu.begin_configuration().unwrap();
                gpu.finish_configuration().unwrap();
                assert_eq!(gpu.backend.target_allocation(), allocation);
            }
        }
        // Close with outstanding work as well: prior explicit screenshots must
        // not hide a teardown bug by leaving the whole device idle.
        let mut closing = tileink::Canvas::new(240, 180, 1.0);
        closing.push_rect(
            peniko::kurbo::Rect::new(0.0, 0.0, 240.0, 180.0),
            tileink::Radius::ZERO,
            peniko::Color::from_rgb8(29, 53, 71),
        );
        for _ in 0..2 {
            let frame = acquire_ready(&mut gpu, &event_loop);
            let submission = renderer
                .render(
                    Scene::Immediate(&closing),
                    &mut fonts,
                    &mut text,
                    frame.target().unwrap(),
                )
                .unwrap();
            gpu.prepare_present(&frame, &submission, None).unwrap();
            assert!(matches!(
                gpu.present(frame, submission).unwrap(),
                FrameAttempt::Complete(())
            ));
        }
        {
            let target = gpu.capture_target((9, 7)).unwrap();
            let capture_submission = capture_renderer
                .render(
                    Scene::Immediate(&canvas),
                    &mut fonts,
                    &mut text,
                    target.target(),
                )
                .unwrap();
            // The two presents above may still own both frame slots. Honor normal
            // deferral before injecting the failure, then require the exact error.
            let frame = acquire_ready(&mut gpu, &event_loop);
            let submission = renderer
                .render(
                    Scene::Immediate(&closing),
                    &mut fonts,
                    &mut text,
                    frame.target().unwrap(),
                )
                .unwrap();
            // Inject the result of a failed target rebuild through the same latch
            // used by configure, then exercise all public frame/capture barriers.
            let _ = gpu
                .backend
                .configuration
                .complete::<()>(Err(anyhow::anyhow!("injected rebuild failure")));
            assert!(gpu.begin_configuration().is_err());
            assert!(gpu.finish_configuration().is_err());
            let expected = "native surface configuration failed: injected rebuild failure";
            assert_eq!(gpu.acquire().err().unwrap().to_string(), expected);
            assert!(gpu.capture_target((9, 7)).is_err());
            assert!(gpu.create_renderer((9, 7)).is_err());
            assert_eq!(
                gpu.prepare_present(&frame, &submission, None)
                    .err()
                    .unwrap()
                    .to_string(),
                expected
            );
            assert_eq!(
                gpu.present(frame, submission).err().unwrap().to_string(),
                expected
            );
            assert_eq!(
                gpu.read_capture(
                    target,
                    ScreenshotRegion::new(0, 0, 9, 7),
                    capture_submission
                )
                .err()
                .unwrap()
                .to_string(),
                expected
            );
        }
    }
    #[cfg(feature = "vulkan")]
    validate_teardown().unwrap();
    #[cfg(target_os = "macos")]
    crate::window::platform_event_loop::verify_nested_window_creation(&event_loop);
    #[cfg(target_os = "macos")]
    {
        let id = window.id();
        drop(window);
        crate::window::platform_event_loop::accessibility::assert_released(id);
    }
}

#[cfg(feature = "vulkan")]
fn verify_outdated_preflight_preserves_resources(window: &std::sync::Arc<PlatformWindow>) {
    let size = window.raw_physical_size().unwrap();
    let mut gpu = Gpu::new(window.clone(), size, RenderConfig::default()).unwrap();
    gpu.begin_configuration().unwrap();
    assert!(matches!(
        gpu.finish_configuration().unwrap(),
        FrameAttempt::Complete(())
    ));
    let allocation = gpu.backend.target_allocation();
    let history = gpu.backend.history_generation;

    // The UI can prepare an older extent while Win32 has already committed the next size.
    // Preflight must defer before retiring the old chain/target, and a fresh request must recover.
    gpu.resize((size.0 + 1, size.1)).unwrap();
    gpu.begin_configuration().unwrap();
    assert!(matches!(
        gpu.finish_configuration().unwrap(),
        FrameAttempt::Deferred(crate::frame::FrameDeferReason::Outdated)
    ));
    gpu.backend.configuration.check().unwrap();
    assert_eq!(gpu.backend.target_allocation(), allocation);
    assert_eq!(gpu.backend.history_generation, history);
    gpu.resize(size).unwrap();
    gpu.begin_configuration().unwrap();
    assert!(matches!(
        gpu.finish_configuration().unwrap(),
        FrameAttempt::Complete(())
    ));
    assert_eq!(gpu.backend.target_allocation(), allocation);
    assert!(matches!(gpu.acquire().unwrap(), FrameAttempt::Complete(_)));
}

fn verify_history_exhaustion(window: &std::sync::Arc<PlatformWindow>) {
    let mut gpu = Gpu::new(window.clone(), (320, 240), RenderConfig::default()).unwrap();
    // Native allocation is published by configuration, not Gpu::new. Establish the
    // original target before checking that history exhaustion preserves it.
    gpu.begin_configuration().unwrap();
    gpu.finish_configuration().unwrap();
    let original = gpu.backend.target_allocation();
    gpu.backend.history_generation = u64::MAX;
    window.request_inner_size((800, 600)).unwrap();
    gpu.resize((800, 600)).unwrap();
    let error = gpu
        .begin_configuration()
        .and_then(|()| gpu.finish_configuration())
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("native target history exhausted")
    );
    assert_eq!(gpu.backend.history_generation, u64::MAX);
    assert_eq!(
        gpu.backend.target_allocation(),
        original,
        "exhaustion must be checked before target replacement"
    );
    assert!(gpu.acquire().is_err());
    assert!(gpu.capture_target((9, 7)).is_err());
    drop(gpu);
    window.request_inner_size((320, 240)).unwrap();
}

// A busy Vulkan slot or a pending AppKit event can temporarily defer acquisition.
pub(crate) fn acquire_ready<T: Send + 'static>(
    gpu: &mut Gpu,
    event_loop: &NativeEventLoop<T>,
) -> super::Frame {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match gpu.acquire().unwrap() {
            FrameAttempt::Complete(frame) => return frame,
            FrameAttempt::Retry(reason) => panic!("unexpected window retry: {reason:?}"),
            FrameAttempt::Deferred(reason) => assert!(
                std::time::Instant::now() < deadline,
                "window stayed unavailable: {reason:?}"
            ),
        }
        event_loop
            .wait_and_dispatch(Some(std::time::Instant::now()), |_| {})
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
