//! A sampled layer rasterizes overlapping paint before interpolating the completed group.
use super::*;
use crate::build::RecordingResultExt;
use crate::rendering::{
    FractionalLayoutLayer,
    backend::{
        Canvas, CanvasSurface, PaintColor, Radius, RetainedNodeId,
        kurbo::{Point, Rect},
    },
};
use std::rc::Rc;

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let dpi = 1.5;
        let mut frames = Frames::new(gpu, dpi);
        let mut group = FractionalLayoutLayer::default();
        let mut canvas = Canvas::new(240, 120, dpi);
        let translucent = PaintColor::from_rgba8(255, 255, 255, 128);
        canvas.push_rect(Rect::new(23., 27., 70., 56.), Radius::ZERO, translucent);
        canvas.push_rect(Rect::new(41., 27., 90., 66.), Radius::ZERO, translucent);
        let canvas = Rc::new(canvas);
        let bounds = Rect::new(23., 27., 90., 66.);
        let layer_id = RetainedNodeId::new(1, 0);
        let child_id = RetainedNodeId::new(1, 1);

        for (origin, (dx, dy)) in [
            (Point::new(7., 9.), (0.5, 0.5)),
            (Point::new(8., 9.), (0., 0.5)),
            (Point::new(8., 8.), (0., 0.)),
            (Point::new(7., 9.), (0.5, 0.5)),
        ] {
            let mut source = Canvas::new(240, 120, dpi);
            source.append_transformed(
                &canvas,
                Affine::translate((-dx / f64::from(dpi), -dy / f64::from(dpi))),
            );
            let source = frames.capture(gpu, Scene::Immediate(&source));
            let mut paint = |ctx: &mut RenderCtx<'_>| {
                group.record(ctx, layer_id, bounds, origin, |ctx, shift| {
                    ctx.append_cached_scene(child_id, &canvas, Affine::translate(shift))
                        .recording()
                })
            };
            let immediate = frames.record_with(window, build, None, &mut paint);
            let immediate = frames.capture(gpu, Scene::Immediate(&immediate));
            let mut recorder = RetainedFrameRecorder::new((240, 120), dpi);
            let retained = frames.record_with(window, build, Some(&mut recorder), &mut paint);
            frames
                .retained
                .apply(recorder.finish(retained).unwrap())
                .unwrap();
            let actual = super::layout_layer::capture_retained(&mut frames, gpu);
            assert!(
                immediate.rgba8() == actual.rgba8(),
                "retained sampling at origin {origin:?}"
            );
            super::layout_layer::compare_alpha(&source, &actual, frames.physical, dx, dy);

            // At this common edge, independently filtering the shapes would deposit about
            // 112 alpha. A single filter deposits half of the combined 192 alpha.
            if dy == 0.5 {
                let at_edge = ((40 * frames.physical.0 + 75) * 4 + 3) as usize;
                let alpha = actual.rgba8()[at_edge];
                assert!(alpha.abs_diff(96) <= 1, "shared edge alpha {alpha}");
            }
        }
    });
}

pub(super) fn verify_batch(gpu: &mut Gpu, window: &PlatformWindow) {
    use crate::rendering::{
        FractionalLayoutBatch, FractionalPaintChunk, FractionalPaintComposition,
    };
    with_build_context(|build| {
        let scale = 1.5;
        let mut frames = Frames::new(gpu, scale);
        let surface = CanvasSurface::from_logical((240, 120), scale).unwrap();
        let mut batch = FractionalLayoutBatch::default();
        let mut manual = FractionalLayoutLayer::default();
        let mut track = Canvas::new(240, 120, scale);
        let bounds = Rect::new(175., 25., 187., 107.);
        track.push_rect(bounds, Radius::all(4.), PaintColor::WHITE);
        let track = Rc::new(track);
        let empty = Rc::new(Canvas::new(240, 120, scale));
        let layer = RetainedNodeId::new(12, 0);
        let track_id = RetainedNodeId::new(12, 1);
        let hit_id = RetainedNodeId::new(12, 2);
        let mut first = None;
        for hit_x in [None, Some(174.), Some(173.), None] {
            if hit_x == Some(174.) {
                // An offscreen pass can observe no layer without advancing the live
                // retained frame. Recreating it must invalidate the live descriptor.
                frames.record_with(window, build, None, |ctx| batch.record(ctx, &[], 10_000.));
            }
            let mut chunks = vec![FractionalPaintChunk {
                id: track_id,
                canvas: &track,
                transform: Affine::IDENTITY,
                hit_bounds: None,
                composition: FractionalPaintComposition::Start(layer),
            }];
            if let Some(x) = hit_x {
                chunks.push(FractionalPaintChunk {
                    id: hit_id,
                    canvas: &empty,
                    transform: Affine::IDENTITY,
                    hit_bounds: Some(Rect::new(x, 60., 176., 75.)),
                    composition: FractionalPaintComposition::Join,
                });
            }

            let expected = frames.record_with(window, build, None, |ctx| {
                manual.record(
                    ctx,
                    layer,
                    bounds,
                    Point::new(hit_x.unwrap_or(175.), 25.),
                    |ctx, shift| {
                        ctx.append_cached_scene(track_id, &track, Affine::translate(shift))
                            .recording()
                    },
                )
            });
            let expected = frames.capture(gpu, Scene::Immediate(&expected));
            let immediate = frames.record_with(window, build, None, |ctx| {
                batch.record(ctx, &chunks, 10_000.)
            });
            let immediate = frames.capture(gpu, Scene::Immediate(&immediate));
            if let Some(first) = &first {
                if hit_x == Some(174.) {
                    assert_ne!(
                        expected.rgba8(),
                        first,
                        "the changed layer origin must change actual pixels"
                    );
                } else {
                    assert_eq!(expected.rgba8(), first);
                }
            } else {
                first = Some(expected.rgba8().to_vec());
            }
            let mut recorder = frames.retained.begin_frame(surface);
            let retained = frames.record_with(window, build, Some(&mut recorder), |ctx| {
                batch.record(ctx, &chunks, 10_000.)
            });
            frames
                .retained
                .apply(recorder.finish(retained).unwrap())
                .unwrap();
            let actual = super::layout_layer::capture_retained(&mut frames, gpu);
            assert!(
                immediate.rgba8() == expected.rgba8(),
                "immediate and expected at hit x {hit_x:?}"
            );
            assert!(
                actual.rgba8() == expected.rgba8(),
                "retained and expected at hit x {hit_x:?}"
            );
        }
    });
}

pub(super) fn verify_collected_batch(gpu: &mut Gpu, window: &PlatformWindow) {
    use crate::rendering::FractionalPaintComposition;
    with_build_context(|build| {
        let scale = 1.5;
        let mut frames = Frames::new(gpu, scale);
        let surface = CanvasSurface::from_logical((240, 120), scale).unwrap();
        let mut manual = FractionalLayoutLayer::default();
        let track_bounds = Rect::new(175., 25., 187., 107.);
        let sibling_bounds = Rect::new(174., 90., 206., 108.);
        let overlay = Rect::new(178., 39., 189., 63.);
        let layer = RetainedNodeId::new(14, 0);
        let track_id = RetainedNodeId::new(14, 1);
        let sibling_id = RetainedNodeId::new(14, 2);
        let mut track = Canvas::new(240, 120, scale);
        track.push_rect(track_bounds, Radius::all(4.), PaintColor::WHITE);
        let track = Rc::new(track);
        let mut sibling = Canvas::new(240, 120, scale);
        sibling.push_rect(
            sibling_bounds,
            Radius::all(4.),
            PaintColor::from_rgb8(240, 50, 0),
        );
        let sibling = Rc::new(sibling);
        let expected = frames.record_with(window, build, None, |ctx| {
            manual.record(
                ctx,
                layer,
                track_bounds.union(sibling_bounds),
                Point::new(174., 25.),
                |ctx, shift| {
                    ctx.append_cached_scene(track_id, &track, Affine::translate(shift))
                        .recording()?;
                    ctx.append_cached_scene(sibling_id, &sibling, Affine::translate(shift))
                        .recording()
                },
            )?;
            ctx.target_canvas
                .push_rect(overlay, Radius::ZERO, PaintColor::BLACK);
            Recording::Continue(())
        });
        let expected = frames.capture(gpu, Scene::Immediate(&expected));
        let paint = |ctx: &mut RenderCtx<'_>| {
            assert!(
                ctx.defer_layout_leaf(
                    track_id,
                    Some(&track),
                    Affine::IDENTITY,
                    Some(track_bounds),
                    FractionalPaintComposition::Related {
                        owner: layer,
                        layer
                    }
                )
                .recording()?
            );
            ctx.append_cached_scene(sibling_id, &sibling, Affine::IDENTITY)
                .recording()?;
            ctx.target_canvas
                .push_rect(overlay, Radius::ZERO, PaintColor::BLACK);
            Recording::Continue(())
        };
        let immediate = frames.record_with(window, build, None, paint);
        let immediate = frames.capture(gpu, Scene::Immediate(&immediate));
        let mut recorder = frames.retained.begin_frame(surface);
        let retained = frames.record_with(window, build, Some(&mut recorder), paint);
        frames
            .retained
            .apply(recorder.finish(retained).unwrap())
            .unwrap();
        let retained = super::layout_layer::capture_retained(&mut frames, gpu);
        assert!(
            expected.rgba8() == immediate.rgba8(),
            "group plus later direct paint in immediate path"
        );
        assert!(
            expected.rgba8() == retained.rgba8(),
            "group plus later direct paint in retained path"
        );
    });
}
