//! Native coverage regression: glyph edges must remain sharp after DPI, scroll and zoom changes.
use super::{Gpu, renderer::Scene};
use crate::{
    Color,
    build::Widget,
    core::RenderCtx,
    elements::{
        Callout, CanvasScene, CanvasView, Checkerboard, Icon, IconBrush, IconDrawCommand,
        IconDrawList, IconLineCap, IconLineJoin, IconPath, IconPathCommand, Rect, Svg, Triangle,
    },
    layout::StyleExt,
    macros::component,
    prelude::{absolute, px},
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::{Screenshot, ScreenshotRegion},
    },
    testing::{semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};
use peniko::kurbo::Affine;
use std::cell::Cell;

#[component(hierarchy: root { line path svg rect callout checker triangle canvas })]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    line: Icon,
    #[child]
    path: Icon,
    #[child]
    svg: Svg,
    #[child]
    rect: Rect,
    #[child]
    callout: Callout,
    #[child]
    checker: Checkerboard,
    #[child]
    triangle: Triangle,
    #[child]
    canvas: CanvasView,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Fixture::build(build).unwrap();
        fixture
            .root
            .width(px(384.0))
            .height(px(160.0))
            .color(Color::TRANSPARENT);
        let brush = IconBrush::Solid { color: [255; 4] };
        fixture.line.draws(IconDrawList::new(vec![
            IconDrawCommand::Line {
                x1: 4.2,
                y1: 8.2,
                x2: 20.2,
                y2: 8.2,
                width: 2.0,
                line_cap: IconLineCap::Butt,
                brush: brush.clone(),
            },
            IconDrawCommand::Line {
                x1: 12.2,
                y1: 4.2,
                x2: 12.2,
                y2: 20.2,
                width: 2.0,
                line_cap: IconLineCap::Butt,
                brush: brush.clone(),
            },
        ]));
        fixture
            .path
            .draws(IconDrawList::new(vec![IconDrawCommand::StrokePath {
                path: IconPath::new(vec![
                    IconPathCommand::MoveTo { x: 4.2, y: 8.2 },
                    IconPathCommand::LineTo { x: 20.2, y: 8.2 },
                    IconPathCommand::MoveTo { x: 12.2, y: 4.2 },
                    IconPathCommand::LineTo { x: 12.2, y: 20.2 },
                ]),
                width: 2.0,
                line_cap: IconLineCap::Butt,
                line_join: IconLineJoin::Miter,
                brush,
            }]));
        fixture.svg.pixel_snap(true).data(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path fill="none" stroke="white" stroke-width="2" d="M4.2 8.2H20.2M12.2 4.2V20.2"/></svg>"#).unwrap();
        for (icon, left) in [(&mut fixture.line, 8.0), (&mut fixture.path, 48.0)] {
            icon.position(absolute())
                .inset_left(px(left))
                .inset_top(px(8.0))
                .width(px(24.0))
                .height(px(24.0));
            icon.view_box(peniko::kurbo::Rect::new(0.0, 0.0, 24.0, 24.0));
        }
        fixture
            .svg
            .position(absolute())
            .inset_left(px(88.0))
            .inset_top(px(8.0))
            .width(px(16.0))
            .height(px(16.0));
        fixture.rect.color(Color::WHITE).pixel_snap(true);
        fixture.callout.color(Color::WHITE).pixel_snap(true);
        fixture
            .checker
            .colors(Color::WHITE, Color::WHITE)
            .pixel_snap(true);
        fixture.triangle.color(Color::WHITE).pixel_snap(true);
        fn surface(widget: &mut impl StyleExt, left: f32) {
            widget
                .position(absolute())
                .inset_left(px(left))
                .inset_top(px(48.0))
                .width(px(24.3))
                .height(px(24.7));
        }
        surface(&mut *fixture.rect, 8.0);
        surface(&mut *fixture.callout, 48.0);
        surface(&mut *fixture.checker, 88.0);
        surface(&mut *fixture.triangle, 128.0);
        let recordings = std::rc::Rc::new(Cell::new(0));
        let observed = recordings.clone();
        let committed_size = std::rc::Rc::new(Cell::new((0.0, 0.0)));
        let expected_size = committed_size.clone();
        fixture
            .canvas
            .scene(CanvasScene::new(move |canvas, metrics| {
                assert_eq!((metrics.width, metrics.height), expected_size.get());
                observed.set(observed.get() + 1);
                canvas.push_rect(
                    peniko::kurbo::Rect::new(0.2, 0.2, 20.2, 20.2),
                    tileink::Radius::all(0.0),
                    tileink::Brush::Solid(crate::rendering::backend::PaintColor::WHITE),
                );
                Ok(())
            }));
        surface(&mut *fixture.canvas, 168.0);
        semantic_snapshot(fixture.as_mut(), build, (384.0, 160.0)).unwrap();
        committed_size.set(fixture.canvas.get_base().get_size());
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        let mut swash = cosmic_text::SwashCache::new();
        for dpi in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
            let size = ((384.0 * dpi) as u32, (160.0 * dpi) as u32);
            let mut immediate_renderer = gpu.create_renderer(size).unwrap();
            let mut retained_renderer = gpu.create_renderer(size).unwrap();
            let mut retained = RetainedUiScene::new(
                tileink::CanvasSurface::from_logical((384, 160), dpi).unwrap(),
            )
            .unwrap();
            for zoom in [1.0, 1.25, 2.0] {
                // Switching alignment must not rebuild data scenes or round their local data.
                fixture.canvas.pixel_snap(zoom != 1.25);
                for scroll in [0.7, 1.13, 6.37] {
                    let transform = Affine::translate((0.3, scroll)) * Affine::scale(zoom);
                    for base in [
                        fixture.line.get_base_mut(),
                        fixture.path.get_base_mut(),
                        fixture.svg.get_base_mut(),
                        fixture.rect.get_base_mut(),
                        fixture.callout.get_base_mut(),
                        fixture.checker.get_base_mut(),
                        fixture.triangle.get_base_mut(),
                        fixture.canvas.get_base_mut(),
                    ] {
                        base.set_ancestor_presentation(transform, false);
                    }
                    let mut exact = [Vec::new(), Vec::new()];
                    // A subtree gate must reproduce exact primitive painting, then restore
                    // fitted geometry without a relayout or rebuilding data callbacks.
                    for phase in 0..3 {
                        fixture.root.pixel_snap_scope(phase != 0);
                        fixture.line.pixel_snap(phase != 1);
                        fixture.path.pixel_snap(phase != 1);
                        fixture.svg.pixel_snap(phase != 1);
                        fixture.rect.pixel_snap(phase != 1);
                        fixture.callout.pixel_snap(phase != 1);
                        fixture.checker.pixel_snap(phase != 1);
                        fixture.triangle.pixel_snap(phase != 1);
                        // The scope suppresses canvas fitting too; the exact-data reference
                        // must use the same policy without rerunning the data callback.
                        fixture.canvas.pixel_snap(phase == 2 && zoom != 1.25);
                        for use_retained in [false, true] {
                            // Immediate uploads must not overwrite the retained renderer's persistent buffers.
                            let renderer = if use_retained {
                                &mut retained_renderer
                            } else {
                                &mut immediate_renderer
                            };
                            let mut canvas = tileink::Canvas::new(384, 160, dpi);
                            let mut recorder = RetainedFrameRecorder::new((384, 160), dpi);
                            let redraw = Cell::new(false);
                            let mut ctx = RenderCtx {
                                declared_clip_anchor: None,
                                text_glyph_fill: None,
                                pixel_snap_allowed: true,
                                pixel_snap_reference: None,
                                window,
                                font_system: build.font_system,
                                swash_cache: &mut swash,
                                text_context: &mut text,
                                show_caret: false,
                                window_focused: true,
                                window_size: (384.0, 160.0),
                                target_canvas: &mut canvas,
                                renderer,
                                fresh_renderer_resources: false,
                                redraw_signal: &redraw,
                                retained_frame: use_retained.then_some(&mut recorder),
                                deferred_layout: None,
                                layout_paint_context: None,
                                foreground: None,
                                foreground_frame: None,
                                drag_preview_source: None,
                                portal_owners_present: false,
                                rendering_drag_preview: false,
                                drag_preview_companion_transform: Affine::IDENTITY,
                            };
                            let failed: crate::errors::Result<()> =
                                ctx.with_pixel_snap_scope(false, |ctx| {
                                    assert!(!ctx.pixel_snap_allowed());
                                    ctx.with_pixel_snap_scope(true, |ctx| {
                                        assert!(
                                            !ctx.pixel_snap_allowed(),
                                            "a child cannot override a moving ancestor"
                                        );
                                        Ok::<(), crate::errors::AppError>(())
                                    })?;
                                    Err(crate::errors::AppError::InvalidTransform {
                                        id: fixture.root.id(),
                                    })
                                });
                            assert!(failed.is_err());
                            assert!(
                                ctx.pixel_snap_allowed(),
                                "scope errors must not leak to siblings"
                            );
                            let retry = ctx.with_pixel_snap_scope(false, |ctx| {
                                assert!(!ctx.pixel_snap_allowed());
                                crate::build::Recording::<()>::Break(
                                    crate::build::RecordingStop::Retry(
                                        crate::errors::FrameRetryReason::HookInvalidatedFrame,
                                    ),
                                )
                            });
                            assert!(matches!(
                                retry,
                                crate::build::Recording::Break(crate::build::RecordingStop::Retry(
                                    _
                                ))
                            ));
                            assert!(
                                ctx.pixel_snap_allowed(),
                                "normal retry must restore the ancestor scope"
                            );
                            assert!(matches!(
                                ctx.render_widget_tree(fixture.as_mut()),
                                crate::build::Recording::Continue(())
                            ));
                            assert!(ctx.pixel_snap_allowed());
                            let scene = if use_retained {
                                retained
                                    .apply(recorder.finish(canvas.clone()).unwrap())
                                    .unwrap();
                                Scene::Retained(retained.scene())
                            } else {
                                Scene::Immediate(&canvas)
                            };
                            let target = gpu.capture_target(size).unwrap();
                            let submission = renderer
                                .render(scene, &mut fonts, &mut text, target.target())
                                .unwrap();
                            let capture = gpu
                                .read_capture(
                                    target,
                                    ScreenshotRegion::new(0, 0, size.0, size.1),
                                    submission,
                                )
                                .unwrap()
                                .finish()
                                .unwrap();
                            match phase {
                                0 => exact[usize::from(use_retained)] = capture.rgba8().to_vec(),
                                1 => assert_eq!(
                                    capture.rgba8(),
                                    exact[usize::from(use_retained)],
                                    "subtree suspension must equal exact primitive paint"
                                ),
                                _ => {}
                            }
                            if phase != 2 {
                                continue;
                            }
                            for (kind, left) in [
                                ("Rect", 8.0),
                                ("Callout", 48.0),
                                ("Checkerboard", 88.0),
                                ("Triangle", 128.0),
                            ] {
                                check_surface(&capture, kind, left, zoom, scroll, f64::from(dpi));
                            }
                            check_svg_coverage(
                                &capture,
                                zoom,
                                scroll,
                                f64::from(dpi),
                                use_retained,
                            );
                            for (kind, left) in [("SDF line", 8.0), ("path", 48.0)] {
                                check_edges(
                                    &capture,
                                    kind,
                                    left,
                                    zoom,
                                    scroll,
                                    f64::from(dpi),
                                    use_retained,
                                );
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(
            recordings.get(),
            5,
            "only the five DPI changes may rerun CanvasScene"
        );
    });
}

fn check_edges(
    image: &Screenshot,
    kind: &str,
    left: f64,
    zoom: f64,
    scroll: f64,
    dpi: f64,
    retained: bool,
) {
    let ox = ((left * zoom + 0.3) * dpi).round();
    let oy = ((8.0 * zoom + scroll) * dpi).round();
    let width = (2.0 * zoom * dpi).round().max(1.0);
    let phase = (width % 2.0) * 0.5;
    let center = |coordinate: f64| (coordinate * zoom * dpi - phase).round() + phase;
    for horizontal in [true, false] {
        let edge = if horizontal {
            oy + center(8.2) - width * 0.5
        } else {
            ox + center(12.2) - width * 0.5
        };
        let from = edge as u32 - 2;
        for sample in from..from + width as u32 + 4 {
            let (x, y) = if horizontal {
                ((ox + 6.0 * zoom * dpi) as u32, sample)
            } else {
                (sample, (oy + 16.0 * zoom * dpi) as u32)
            };
            let alpha = image.rgba8()[((y * image.region().width + x) * 4 + 3) as usize];
            let expected = if f64::from(sample) >= edge && f64::from(sample) < edge + width {
                255
            } else {
                0
            };
            assert!(
                (i16::from(alpha) - expected).abs() <= 2,
                "{kind}: dpi {dpi}, zoom {zoom}, scroll {scroll}, retained {retained}, horizontal {horizontal}, pixel ({x},{y}) alpha {alpha}, expected {expected}"
            );
        }
    }
}

fn check_surface(image: &Screenshot, kind: &str, left: f64, zoom: f64, scroll: f64, dpi: f64) {
    let edge = ((left * zoom + 0.3) * dpi).round() as u32;
    let top = ((48.0 * zoom + scroll) * dpi).round();
    let y = (top + (f64::from(24.7_f32) * zoom * dpi).round() * 0.5) as u32;
    for x in edge - 2..edge + 3 {
        let alpha = image.rgba8()[((y * image.region().width + x) * 4 + 3) as usize];
        let expected = if x >= edge { 255 } else { 0 };
        assert!(
            (i16::from(alpha) - expected).abs() <= 2,
            "{kind}: dpi {dpi}, zoom {zoom}, scroll {scroll}, pixel ({x},{y}) alpha {alpha}, expected {expected}"
        );
    }
}

// A 24-unit SVG at 16 logical pixels has a 4/3-pixel stroke at 1x. Viewport alignment
// must not round that authored width to 1px or shift its internal centerlines.
fn check_svg_coverage(image: &Screenshot, zoom: f64, scroll: f64, dpi: f64, retained: bool) {
    let ox = ((88.0 * zoom + 0.3) * dpi).round();
    let oy = ((8.0 * zoom + scroll) * dpi).round();
    let scale = (16.0 / 24.0) * zoom * dpi;
    let width = 2.0 * scale;
    for horizontal in [true, false] {
        let center = if horizontal {
            oy + 8.2 * scale
        } else {
            ox + 12.2 * scale
        };
        let start = center - width * 0.5;
        for sample in (start.floor() as u32 - 1)..=(start + width).ceil() as u32 + 1 {
            let (x, y) = if horizontal {
                ((ox + 6.0 * scale) as u32, sample)
            } else {
                (sample, (oy + 16.0 * scale) as u32)
            };
            let alpha = image.rgba8()[((y * image.region().width + x) * 4 + 3) as usize];
            let coverage = ((f64::from(sample) + 1.0).min(start + width)
                - f64::from(sample).max(start))
            .clamp(0.0, 1.0);
            let expected = (coverage * 255.0).round() as i16;
            assert!(
                (i16::from(alpha) - expected).abs() <= 2,
                "SVG coverage: dpi={dpi} zoom={zoom} scroll={scroll} retained={retained} horizontal={horizontal} pixel=({x},{y}) alpha={alpha}, expected={expected}"
            );
        }
    }
}
