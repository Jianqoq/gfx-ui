//! Real GPU regressions for canvas ownership and recorded/submitted source separation.
use super::{RenderingMode, RetainedSource, WindowResources};
use crate::rendering::{backend, gpu::Gpu, screenshot::ScreenshotRegion};

fn fill(canvas: &mut backend::Canvas, color: [u8; 3]) {
    canvas.push_rect(
        backend::kurbo::Rect::new(0.0, 0.0, 320.0, 240.0),
        tileink::Radius::ZERO,
        backend::PaintColor::from_rgb8(color[0], color[1], color[2]),
    );
}

fn assert_pixels(
    resources: &mut WindowResources,
    gpu: &mut Gpu,
    fonts: &mut cosmic_text::FontSystem,
    color: [u8; 3],
) {
    let texture = gpu.capture_target((320, 240)).unwrap();
    let submission = resources.render(fonts, texture.target()).unwrap();
    let screenshot = gpu
        .read_capture(texture, ScreenshotRegion::new(0, 0, 320, 240), submission)
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(
        &screenshot.rgba8()[..4],
        &[color[0], color[1], color[2], 255]
    );
}

pub(crate) fn verify(gpu: &mut Gpu, _window: &crate::window::platform_window::PlatformWindow) {
    #[cfg(target_os = "windows")]
    super::text_tests::verify(gpu, _window);
    verify_text_options(gpu);
    verify_fractional_viewports(gpu);
    let mut fonts = cosmic_text::FontSystem::new();
    let mut immediate = WindowResources::new(
        gpu,
        backend::CanvasSurface::from_physical((320, 240), 1.0).unwrap(),
        false,
        true,
        crate::rendering::config::RenderConfig::default().text,
    )
    .unwrap();
    let RenderingMode::Immediate { canvas } = &mut immediate.mode else {
        panic!("immediate mode was not constructed")
    };
    fill(canvas, [200, 30, 50]);
    assert_pixels(&mut immediate, gpu, &mut fonts, [200, 30, 50]);
    let RenderingMode::Immediate { canvas } = &immediate.mode else {
        panic!("submission changed window mode")
    };
    assert_eq!(
        canvas.draw_count(),
        1,
        "submission must not take the owned canvas"
    );

    let mut retained = WindowResources::new(
        gpu,
        backend::CanvasSurface::from_physical((320, 240), 1.0).unwrap(),
        true,
        true,
        crate::rendering::config::RenderConfig::default().text,
    )
    .unwrap();
    let RenderingMode::Retained(state) = &mut retained.mode else {
        panic!("retained mode was not constructed")
    };
    let mut stable = backend::Canvas::new(320, 240, 1.0);
    fill(&mut stable, [30, 200, 50]);
    let frame = state
        .scene
        .begin_frame(backend::CanvasSurface::from_physical((320, 240), 1.0).unwrap());
    state.scene.apply(frame.finish(stable).unwrap()).unwrap();
    fill(&mut state.canvas, [30, 50, 200]);
    assert_pixels(&mut retained, gpu, &mut fonts, [30, 200, 50]);
    let RenderingMode::Retained(state) = &mut retained.mode else {
        panic!("window mode changed")
    };
    state.recorded = RetainedSource::Transition;
    assert_pixels(&mut retained, gpu, &mut fonts, [30, 50, 200]);

    let RenderingMode::Retained(state) = &mut retained.mode else {
        panic!("window mode changed")
    };
    assert_eq!(state.submitted, RetainedSource::Transition);
    state.recorded = RetainedSource::Stable;
    // Merely recording the next source cannot relabel the last successful GPU submission.
    assert_eq!(state.submitted, RetainedSource::Transition);
    assert_pixels(&mut retained, gpu, &mut fonts, [30, 200, 50]);
    let RenderingMode::Retained(state) = &retained.mode else {
        panic!("window mode changed")
    };
    assert_eq!(state.submitted, RetainedSource::Stable);
    assert_eq!(
        state.canvas.draw_count(),
        1,
        "retained submission must preserve transition storage"
    );
}

// Exercise the real GPU producers: a positive sub-point surface must paint every backing pixel
// in immediate, stable retained and transition modes, without changing its physical dimensions.
fn verify_fractional_viewports(gpu: &mut Gpu) {
    let mut fonts = cosmic_text::FontSystem::new();
    for (physical, scale) in [((1, 1), 4.0), ((13, 7), 2.0), ((17, 11), 1.25)] {
        let surface = backend::CanvasSurface::from_physical(physical, scale).unwrap();
        let logical = surface.logical_size();
        let paint = |canvas: &mut backend::Canvas| {
            canvas.push_rect(
                backend::kurbo::Rect::new(0.0, 0.0, logical.0, logical.1),
                backend::Radius::ZERO,
                backend::PaintColor::from_rgb8(200, 30, 50),
            );
        };
        for retained in [false, true] {
            let mut resources = WindowResources::new(
                gpu,
                surface,
                retained,
                false,
                crate::rendering::config::RenderConfig::default().text,
            )
            .unwrap();
            let attempts = match &mut resources.mode {
                RenderingMode::Immediate { canvas } => {
                    paint(canvas);
                    1
                }
                RenderingMode::Retained(state) => {
                    let mut canvas = backend::Canvas::with_surface(surface);
                    paint(&mut canvas);
                    let frame = state.scene.begin_frame(surface);
                    state.scene.apply(frame.finish(canvas).unwrap()).unwrap();
                    paint(&mut state.canvas);
                    2
                }
            };
            for _ in 0..attempts {
                let target = gpu.capture_target(physical).unwrap();
                let submission = resources.render(&mut fonts, target.target()).unwrap();
                let image = gpu
                    .read_capture(
                        target,
                        ScreenshotRegion::new(0, 0, physical.0, physical.1),
                        submission,
                    )
                    .unwrap()
                    .finish()
                    .unwrap();
                assert_eq!(
                    image.rgba8().len(),
                    physical.0 as usize * physical.1 as usize * 4
                );
                assert!(
                    image
                        .rgba8()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|pixel| *pixel == [200, 30, 50, 255])
                );
                if let RenderingMode::Retained(state) = &mut resources.mode {
                    state.recorded = RetainedSource::Transition;
                }
            }
        }
    }
}

// Explicit glyph policies must reach both retained drawing contexts, including resize recording.
fn verify_text_options(gpu: &mut Gpu) {
    let defaults = crate::rendering::config::RenderConfig::default().text;
    let mut explicit = defaults;
    explicit.subpixel_mode = backend::TextSubpixelMode::Bgr;
    explicit.composite_mode = backend::TextCompositeMode::Srgb;
    explicit.alpha_mask_embolden = 0.125;
    for options in [defaults, explicit] {
        let resources = WindowResources::new(
            gpu,
            backend::CanvasSurface::from_physical((320, 240), 1.0).unwrap(),
            true,
            false,
            options,
        )
        .unwrap();
        assert_eq!(resources.main.text.raster_options(), options);
        let RenderingMode::Retained(state) = resources.mode else {
            unreachable!()
        };
        assert_eq!(state.transition.text.raster_options(), options);
    }
}
