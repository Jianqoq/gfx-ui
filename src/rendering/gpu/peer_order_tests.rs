//! Repeatedly reorder a cached clip group against an unchanged cached leaf.
//! A correct CPU sibling traversal must also reach the retained compositor's final pixels.
use super::{Gpu, renderer::Scene};
use crate::rendering::{
    backend::{Canvas, CanvasSurface, RetainedLayerDescriptor, RetainedNodeId},
    retained_frame::RetainedUiScene,
    screenshot::ScreenshotRegion,
};
use peniko::kurbo::{Affine, Point, Rect};
use std::rc::Rc;

fn canvas(color: peniko::Color, width: f64) -> Rc<Canvas> {
    let mut canvas = Canvas::new(320, 240, 1.);
    canvas.push_rect(
        Rect::new(20., 20., 20. + width, 60.),
        tileink::Radius::ZERO,
        color,
    );
    Rc::new(canvas)
}
pub(super) fn verify(
    gpu: &mut Gpu,
    event_loop: &crate::window::platform_event_loop::NativeEventLoop<
        crate::window::app_event::AppEvent,
    >,
) {
    for persistent in [false, true] {
        verify_target(gpu, event_loop, persistent);
    }
}
fn verify_target(
    gpu: &mut Gpu,
    event_loop: &crate::window::platform_event_loop::NativeEventLoop<
        crate::window::app_event::AppEvent,
    >,
    persistent: bool,
) {
    let surface = CanvasSurface::from_logical((320, 240), 1.).unwrap();
    let mut retained = RetainedUiScene::new(surface).unwrap();
    let mut renderer = gpu.create_renderer((320, 240)).unwrap();
    let mut fonts = tileink::TextFontSystem::new();
    let mut text = tileink::TextContext::new();
    let label = canvas(peniko::Color::from_rgb8(37, 99, 235), 300.);
    let track = canvas(peniko::Color::from_rgb8(22, 163, 74), 300.);
    let indicator = canvas(peniko::Color::from_rgb8(245, 158, 11), 150.);
    let mut background = Canvas::new(320, 240, 1.);
    background.push_rect(
        Rect::new(0., 0., 320., 240.),
        tileink::Radius::ZERO,
        peniko::Color::WHITE,
    );
    let background = Rc::new(background);
    let label_id = RetainedNodeId::new(101, 1);
    let clip_id = RetainedNodeId::new(102, 1);
    let track_id = RetainedNodeId::new(103, 1);
    let indicator_id = RetainedNodeId::new(104, 1);
    for phase in 0..8 {
        // Repeated unchanged frames exercise both sparse recorder payloads and compositor reuse.
        for repeat in 0..3 {
            let mut recorder = retained.begin_frame(surface);
            let mut direct = Canvas::new(320, 240, 1.);
            recorder
                .append_cached(
                    &mut direct,
                    RetainedNodeId::new(100, 1),
                    &background,
                    Affine::IDENTITY,
                )
                .unwrap();
            if phase % 2 == 0 {
                recorder
                    .append_cached(&mut direct, label_id, &label, Affine::IDENTITY)
                    .unwrap();
            }
            recorder
                .append_cached(&mut direct, track_id, &track, Affine::IDENTITY)
                .unwrap();
            recorder
                .begin_layer(
                    &mut direct,
                    clip_id,
                    1,
                    RetainedLayerDescriptor::ClipSdf {
                        sdf: tileink::Sdf::Rect(tileink::SdfRect {
                            start: Point::new(20., 20.),
                            end: Point::new(320., 60.),
                            radius: tileink::Radius::ZERO,
                        }),
                        transform: Affine::IDENTITY,
                    },
                )
                .unwrap();
            recorder
                .append_cached(&mut direct, indicator_id, &indicator, Affine::IDENTITY)
                .unwrap();
            recorder.end_layer(&mut direct, clip_id).unwrap();
            if phase % 2 == 1 {
                recorder
                    .append_cached(&mut direct, label_id, &label, Affine::IDENTITY)
                    .unwrap();
            }
            retained.apply(recorder.finish(direct).unwrap()).unwrap();
            let capture = if persistent {
                let frame = super::native_acceptance::acquire_ready(gpu, event_loop);
                let submission = renderer
                    .render(
                        Scene::Retained(retained.scene()),
                        &mut fonts,
                        &mut text,
                        frame.target().unwrap(),
                    )
                    .unwrap();
                let readback = gpu
                    .prepare_present(
                        &frame,
                        &submission,
                        Some(ScreenshotRegion::new(0, 0, 320, 80)),
                    )
                    .unwrap()
                    .unwrap();
                // A busy or occluded native Present can defer after GPU work/readback was
                // accepted. These assertions concern the submitted persistent texture.
                let _presentation = gpu.present(frame, submission).unwrap();
                readback.finish().unwrap()
            } else {
                let target = gpu.capture_target((320, 240)).unwrap();
                let submission = renderer
                    .render(
                        Scene::Retained(retained.scene()),
                        &mut fonts,
                        &mut text,
                        target.target(),
                    )
                    .unwrap();
                gpu.read_capture(target, ScreenshotRegion::new(0, 0, 320, 80), submission)
                    .unwrap()
                    .finish()
                    .unwrap()
            };
            if persistent {
                let stats = renderer.incremental_render_stats();
                if repeat > 0 {
                    assert_eq!(
                        stats.dirty_tiles, 0,
                        "unchanged frames keep the zero-damage fast path"
                    );
                } else if phase > 0 {
                    assert!(
                        stats.dirty_tiles > 0 && !stats.full_redraw,
                        "peer reordering must produce local damage without forcing a full redraw: {stats:?}"
                    );
                }
            }
            let colors = if phase % 2 == 0 {
                [[245, 158, 11], [22, 163, 74]]
            } else {
                [[37, 99, 235]; 2]
            };
            for (x, expected) in [40, 240].into_iter().zip(colors) {
                let offset = (40 * 320 + x) * 4;
                let actual = &capture.rgba8()[offset..offset + 3];
                assert!(
                    actual
                        .iter()
                        .zip(expected)
                        .all(|(&a, b)| a.abs_diff(b) <= 1),
                    "persistent={persistent} clip/leaf peer reorder phase {phase} repeat {repeat}: {actual:?}, expected {expected:?}; incremental={:?}",
                    renderer.incremental_render_stats()
                );
            }
        }
    }
}
