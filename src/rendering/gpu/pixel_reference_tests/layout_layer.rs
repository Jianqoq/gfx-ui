//! Compare native sampled surface paint with an independent reconstruction from source pixels.
use super::*;
use crate::elements::RectPixelSnapGrid;

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        build.set_pixel_align(true);
        let mut surface = Rect::build(build).unwrap();
        surface
            .width(px(51.))
            .height(px(17.))
            .pill_border_radius()
            .color(Color::WHITE)
            .pixel_snap_grid(RectPixelSnapGrid::Layout);
        semantic_snapshot(surface.as_mut(), build, (240., 120.)).unwrap();

        for (dpi, poses) in [
            (
                0.625,
                [((70.6, 33.3), (0.75, 0.625)), ((68.6, 32.3), (0.5, 0.))],
            ),
            (1., [((70.6, 33.3), (0., 0.)), ((68.6, 32.3), (0., 0.))]),
            (
                1.25,
                [((70.6, 33.3), (0.5, 0.25)), ((68.6, 32.3), (0., 0.))],
            ),
            (1.5, [((70.6, 33.3), (0., 0.5)), ((69.6, 32.3), (0.5, 0.))]),
            (2., [((70.6, 33.3), (0., 0.)), ((68.6, 32.3), (0., 0.))]),
        ] {
            let mut frames = Frames::new(gpu, dpi);
            for ((x, y), (phase_x, phase_y)) in poses {
                surface.sample_fractional_layout_layer(false);
                surface.get_base_mut().set_ancestor_presentation(
                    Affine::translate((x - phase_x / f64::from(dpi), y - phase_y / f64::from(dpi))),
                    false,
                );
                let source = frames.record_with(window, build, None, |ctx| {
                    ctx.render_widget_tree(surface.as_mut())
                });
                let source = frames.capture(gpu, Scene::Immediate(&source));
                surface
                    .get_base_mut()
                    .set_ancestor_presentation(Affine::translate((x, y)), false);
                let hit = surface
                    .contains_point((x as f32 + 25., y as f32 + 8.))
                    .unwrap();
                assert!(hit);
                assert!(
                    !surface
                        .contains_point((x as f32 - 1., y as f32 + 8.))
                        .unwrap()
                );
                surface.sample_fractional_layout_layer(true);
                let immediate = frames.record_with(window, build, None, |ctx| {
                    ctx.render_widget_tree(surface.as_mut())
                });
                let immediate = frames.capture(gpu, Scene::Immediate(&immediate));
                let mut recorder = RetainedFrameRecorder::new((240, 120), dpi);
                let retained = frames.record_with(window, build, Some(&mut recorder), |ctx| {
                    ctx.render_widget_tree(surface.as_mut())
                });
                frames
                    .retained
                    .apply(recorder.finish(retained).unwrap())
                    .unwrap();
                // Retain the same graph across phase changes, including transitions to direct
                // paint, so the filter's region and damage are exercised as well as its pixels.
                let retained = capture_retained(&mut frames, gpu);
                assert_eq!(
                    immediate.rgba8(),
                    retained.rgba8(),
                    "retained layout layer at {dpi} ({x}, {y})"
                );
                compare_alpha(&source, &immediate, frames.physical, phase_x, phase_y);
            }
            surface.sample_fractional_layout_layer(false);
        }
        surface.drop_widget(build).unwrap();
    });
}

pub(super) fn capture_retained(frames: &mut Frames, gpu: &mut Gpu) -> Screenshot {
    let target = gpu.capture_target(frames.physical).unwrap();
    let submission = frames
        .renderer
        .render(
            Scene::Retained(frames.retained.scene()),
            &mut frames.fonts,
            &mut frames.text,
            target.target(),
        )
        .unwrap();
    gpu.read_capture(
        target,
        ScreenshotRegion::new(0, 0, frames.physical.0, frames.physical.1),
        submission,
    )
    .unwrap()
    .finish()
    .unwrap()
}

pub(super) fn compare_alpha(
    source: &Screenshot,
    actual: &Screenshot,
    (width, height): (u32, u32),
    dx: f64,
    dy: f64,
) {
    if dx == 0. && dy == 0. {
        assert_eq!(source.rgba8(), actual.rgba8());
        return;
    }
    let alpha = |x: u32, y: u32| f64::from(source.rgba8()[((y * width + x) * 4 + 3) as usize]);
    assert!(
        source
            .rgba8()
            .iter()
            .skip(3)
            .step_by(4)
            .any(|&alpha| alpha != 0)
    );
    assert_ne!(source.rgba8(), actual.rgba8());
    for y in 1..height {
        for x in 1..width {
            let expected = (alpha(x, y) * (1. - dx) * (1. - dy)
                + alpha(x - 1, y) * dx * (1. - dy)
                + alpha(x, y - 1) * (1. - dx) * dy
                + alpha(x - 1, y - 1) * dx * dy)
                .round() as u8;
            let actual = actual.rgba8()[((y * width + x) * 4 + 3) as usize];
            assert!(
                expected.abs_diff(actual) <= 1,
                "alpha at ({x}, {y}), sample ({dx}, {dy}): {expected} versus {actual}"
            );
        }
    }
}
