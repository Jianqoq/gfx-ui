use super::*;
use crate::{
    frame::{FrameAttempt, FrameDeferReason},
    rendering::{config::RenderConfig, gpu::Gpu},
    window::{
        app_event::AppEvent, platform_event_loop::NativeEventLoop,
        platform_window::PlatformWindowOptions,
    },
};

#[test]
fn concurrent_first_factories_load_dxgi_debug_before_device_creation() {
    use windows::{Win32::System::LibraryLoader::GetModuleHandleW, core::w};

    // A device created by an earlier test can load the DLL and mask a cold-start regression.
    const WORKER: &str = "GFX_UI_DXGI_STARTUP_WORKER";
    if std::env::var_os(WORKER).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(WORKER, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        return;
    }

    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                start.wait();
                let _factory = create_factory().unwrap();
                assert!(
                    unsafe { GetModuleHandleW(w!("DXGIDebug.dll")) }.is_ok(),
                    "DXGI validation must be ready before a device or swapchain exists"
                );
            });
        }
    });
}

#[test]
fn logical_resize_reuses_swapchain_capacity_without_retiring_pending_frames() {
    let (_event_loop, mut gpu) = test_gpu();
    gpu.backend.requested_size = [192, 136];
    gpu.backend.configure().unwrap();
    let desc = unsafe { gpu.backend.swapchain.GetDesc1().unwrap() };
    assert_eq!([desc.Width, desc.Height], gpu.backend.capacity);
    let identity = unsafe {
        gpu.backend
            .swapchain
            .GetBuffer::<ID3D12Resource>(0)
            .unwrap()
            .as_raw() as usize
    };
    gpu.backend.frames[0].completion = 1;
    let fence = gpu.backend.fence.clone();
    let (done, receive) = std::sync::mpsc::channel();
    // Release a regressed blocking wait so failure cannot hang the GPU test suite.
    let cleanup = std::thread::spawn(move || {
        let blocked = receive
            .recv_timeout(std::time::Duration::from_secs(2))
            .is_err();
        unsafe { fence.Signal(1).unwrap() };
        blocked
    });
    gpu.backend.requested_size = [176, 128];
    let result = gpu.backend.configure();
    let _ = done.send(());
    assert!(
        !cleanup.join().unwrap(),
        "logical resize waited for an in-flight frame"
    );
    result.unwrap();
    assert_eq!(gpu.backend.size, [176, 128]);
    // Check the actual pending work; the removed timing adapter only ever exposed zero.
    assert_eq!(gpu.backend.frames[0].completion, 1);
    assert_eq!(
        unsafe {
            gpu.backend
                .swapchain
                .GetBuffer::<ID3D12Resource>(0)
                .unwrap()
                .as_raw() as usize
        },
        identity
    );
    gpu.backend.check_validation().unwrap();
}

#[test]
fn resize_keeps_presented_pixels_unscaled_until_the_next_frame() {
    let (_event_loop, mut gpu) = test_gpu();
    // Root-cause regression: a HWND changes size before its next frame is ready.
    // A composition foreground must retain natural bounds and identity mapping.
    for size in [[160, 120], [192, 136], [144, 112]] {
        gpu.backend.requested_size = size;
        gpu.backend.configure().unwrap();
        let desc = unsafe { gpu.backend.swapchain.GetDesc1().unwrap() };
        assert_eq!(desc.Scaling, DXGI_SCALING_STRETCH);
        let mut matrix = DXGI_MATRIX_3X2_F::default();
        unsafe {
            gpu.backend
                .swapchain
                .GetMatrixTransform(&mut matrix)
                .unwrap()
        };
        assert_eq!(
            [
                matrix._11, matrix._12, matrix._21, matrix._22, matrix._31, matrix._32
            ],
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
        );
        let (mut width, mut height) = (0, 0);
        unsafe {
            gpu.backend
                .swapchain
                .GetSourceSize(&mut width, &mut height)
                .unwrap()
        };
        // A smaller SetSourceSize scales the source inside the buffer even with
        // NONE scaling. Leave the source at capacity and clip via the HWND.
        assert_eq!([width, height], gpu.backend.capacity);
        assert_eq!([desc.Width, desc.Height], gpu.backend.capacity);
        assert!(desc.Width >= size[0] && desc.Height >= size[1]);
    }
    gpu.backend.check_validation().unwrap();
}

#[test]
fn resize_retirement_starts_after_cpu_layout_at_the_configuration_join() {
    let (_event_loop, mut gpu) = test_gpu();
    gpu.resize((192, 136)).unwrap();
    // The entry barrier must not start work for a resize that has not begun.
    gpu.finish_configuration().unwrap();
    assert_eq!(gpu.backend.size, [160, 120]);
    gpu.begin_configuration().unwrap();
    // This interval belongs to CPU-only layout; no buffer retirement/recreation yet.
    assert_eq!(gpu.backend.size, [160, 120]);
    gpu.finish_configuration().unwrap();
    assert_eq!(gpu.backend.size, [192, 136]);
    let generation = gpu.backend.history_generation;
    // Cleanup after a caught layout panic must join once, not redo configuration
    // or replace the target at the next frame's entry barrier.
    gpu.finish_configuration().unwrap();
    assert_eq!(gpu.backend.history_generation, generation);
    gpu.resize((144, 112)).unwrap();
    gpu.begin_configuration().unwrap();
    gpu.finish_configuration().unwrap();
    assert_eq!(gpu.backend.size, [144, 112]);
    gpu.backend.check_validation().unwrap();
}

#[test]
fn exposed_resize_area_tracks_theme_without_retaining_the_window() {
    use crate::{Color, var::DerivedCell};
    let (_event_loop, mut gpu) = test_gpu();
    let window = Arc::downgrade(&gpu.backend.window);
    let color = DerivedCell::new(Color::WHITE);
    let binding = gpu.backend.window.bind_resize_background(&color);
    for value in [Color::WHITE, Color::rgb(17, 31, 53), Color::TRANSPARENT] {
        color.set(value);
        assert_eq!(
            gpu.backend.window.resize_background(),
            Color::rgb(value.r, value.g, value.b),
        );
    }
    drop(binding);
    color.set(Color::WHITE);
    assert_eq!(gpu.backend.window.resize_background(), Color::BLACK);
    let _binding = gpu.backend.window.bind_resize_background(&color);
    gpu.backend.check_validation().unwrap();
    drop(gpu);
    assert!(window.upgrade().is_none());
    color.set(Color::BLACK);
}

pub(super) fn test_gpu() -> (NativeEventLoop<AppEvent>, Gpu) {
    test_gpu_with_presentation(PresentationConfig::default())
}

pub(super) fn test_gpu_with_presentation(
    presentation: PresentationConfig,
) -> (NativeEventLoop<AppEvent>, Gpu) {
    let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Nonblocking DX12 frame admission",
            inner_size: Some((160, 120)),
            minimum_inner_size: (0, 0),
            position: Some((100, 100)),
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    let gpu = pollster::block_on(Gpu::new(
        window,
        (160, 120),
        RenderConfig {
            presentation,
            ..Default::default()
        },
    ))
    .unwrap();
    (event_loop, gpu)
}

#[test]
fn busy_frame_admission_returns_to_windows_before_gpu_completion() {
    let (_event_loop, mut gpu) = test_gpu();
    gpu.backend.frames[0].completion = 1;
    // The fence remains unsignaled until acquire returns: no assumed GPU speed
    // or timer can turn a busy frame into a ready frame before the assertion.
    let attempt = gpu.acquire();
    unsafe {
        gpu.backend.fence.Signal(1).unwrap();
    }
    let attempt = attempt.unwrap();
    assert!(matches!(
        attempt,
        FrameAttempt::Deferred(FrameDeferReason::Timeout)
    ));
    assert_eq!(gpu.backend.frames[0].completion, 1);
    assert!(matches!(gpu.acquire().unwrap(), FrameAttempt::Complete(_)));

    // A submitted render without host-copy completion must also defer. Queue-side
    // Wait is asynchronous; only this test's CPU Signal can release the work.
    let mut renderer =
        tileink::NativeRenderer::with_context(gpu.backend.context(), 160, 120).unwrap();
    let texture = gpu.backend.image.as_ref().unwrap().clone();
    let gate: ID3D12Fence = unsafe {
        gpu.backend
            .device
            .CreateFence(0, D3D12_FENCE_FLAG_NONE)
            .unwrap()
    };
    unsafe {
        gpu.backend.queue.Wait(&gate, 1).unwrap();
    }
    let rendering = renderer
        .render_with_text_to_texture(
            &tileink::Canvas::new(160, 120, 1.0),
            &mut tileink::TextFontSystem::new(),
            &mut tileink::TextContext::new(),
            &texture,
        )
        .unwrap_or_else(|error| {
            unsafe {
                gate.Signal(1).unwrap();
            }
            panic!("rendering-only submission failed: {error}");
        });
    gpu.backend.frames[0].rendering = Some(rendering);
    let attempt = gpu.acquire();
    let retained = gpu.backend.frames[0].rendering.is_some();
    unsafe {
        gate.Signal(1).unwrap();
    }
    assert!(matches!(
        attempt.unwrap(),
        FrameAttempt::Deferred(FrameDeferReason::Timeout)
    ));
    assert!(retained);
    gpu.backend.wait(0).unwrap();
    assert!(matches!(gpu.acquire().unwrap(), FrameAttempt::Complete(_)));
    assert!(gpu.backend.frames[0].rendering.is_none());
    gpu.backend.check_validation().unwrap();
}

#[test]
fn default_pipeline_can_prepare_a_third_frame_but_respects_an_explicit_two_slot_bound() {
    for explicit_two in [false, true] {
        let mut config = PresentationConfig::default();
        if explicit_two {
            config.max_frames_in_flight = std::num::NonZeroU32::new(2).unwrap();
        }
        let (_event_loop, mut gpu) = test_gpu_with_presentation(config);
        // Model two pending host-copy/present fences without depending on GPU speed.
        // A two-slot ring retries the first frame and loses an entire pacing interval.
        gpu.backend.frames[0].completion = 1;
        gpu.backend.frames[1].completion = 2;
        gpu.backend.serial = 2;
        let attempt = gpu.acquire();
        unsafe { gpu.backend.fence.Signal(2).unwrap() };
        assert_eq!(
            matches!(attempt.unwrap(), FrameAttempt::Complete(_)),
            !explicit_two
        );
        assert_eq!(gpu.backend.frames.len(), if explicit_two { 2 } else { 3 });
        gpu.backend.check_validation().unwrap();
    }
}
