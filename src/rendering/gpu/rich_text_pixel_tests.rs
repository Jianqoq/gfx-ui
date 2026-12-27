//! Native span colors and interaction decorations must reach paint without reshaping the source.
use super::{Gpu, renderer::Scene};
use crate::{
    Brush, Color,
    build::Widget,
    core::RenderCtx,
    elements::{Text, TextSelection},
    layout::StyleExt,
    prelude::*,
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    text::{RichText, TextSpan, TextSpanPaint, TextSpanPaints, TextSpanStyle, TextUnderline},
    var::State,
    window::platform_window::PlatformWindow,
};
use cosmic_text::Cursor;
use std::cell::Cell;
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    for rich in [true, false] {
        with_build_context(|build| {
            let mut spans = Vec::new();
            for (index, color) in [Some(Color::RED), Some(Color::BLUE), None]
                .into_iter()
                .enumerate()
            {
                let mut span = TextSpan::new("MMMM ");
                span.metadata = index + 1;
                span.style = TextSpanStyle {
                    color,
                    ..Default::default()
                };
                spans.push(span);
            }
            let paints = State::new(TextSpanPaints::default());
            let mut label = Text::build(build).unwrap();
            if rich {
                label.rich_text(RichText::new(spans).unwrap());
            } else {
                label.text("MMMM MMMM MMMM ".to_owned());
            }
            label
                .span_paints(&paints)
                .color(Brush::Solid(Color::GREEN))
                .font_size(28.)
                .line_height(42.)
                .width(px(450.))
                .height(px(60.));
            semantic_snapshot(label.as_mut(), build, (450., 60.)).unwrap();
            let ranges: Vec<_> = (0..3)
                .map(|i| {
                    label
                        .range_rects(TextSelection::new(
                            Some(Cursor::new(0, i * 5)),
                            Some(Cursor::new(0, (i + 1) * 5)),
                        ))
                        .unwrap()[0]
                })
                .collect();
            let bar_y = tileink::text_layout_runs(&label.get_buffer())
                .next()
                .unwrap()
                .line_y
                + 4.;
            let mut fonts = tileink::TextFontSystem::new();
            let mut text = tileink::TextContext::new();
            let mut swash = cosmic_text::SwashCache::new();
            for dpi in [1., 1.25, 2.] {
                let surface = tileink::CanvasSurface::from_logical((450, 60), dpi).unwrap();
                let size = surface.physical_size();
                let mut immediate = gpu.create_renderer(size).unwrap();
                let mut retained_renderer = gpu.create_renderer(size).unwrap();
                let mut retained = RetainedUiScene::new(surface).unwrap();
                for use_retained in [false, true] {
                    for phase in 0..3 {
                        let pointer = label
                            .get_buffer()
                            .layout_runs()
                            .next()
                            .unwrap()
                            .glyphs
                            .as_ptr();
                        label.get_buffer_mut().set_redraw(false);
                        paints.set(if phase == 1 {
                            let colors: &[Color] = if rich {
                                &[Color::GREEN, Color::RED, Color::BLUE]
                            } else {
                                &[Color::RED]
                            };
                            TextSpanPaints::new(colors.iter().enumerate().map(|(i, &color)| {
                                TextSpanPaint {
                                    metadata: if rich { i + 1 } else { 0 },
                                    color: Some(color),
                                    underline: Some(TextUnderline::new(3., 2.).unwrap()),
                                }
                            }))
                            .unwrap()
                        } else {
                            TextSpanPaints::default()
                        });
                        let renderer = if use_retained {
                            &mut retained_renderer
                        } else {
                            &mut immediate
                        };
                        let mut canvas = tileink::Canvas::new(450, 60, dpi);
                        let mut recorder = RetainedFrameRecorder::new((450, 60), dpi);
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
                            window_size: (450., 60.),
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
                            drag_preview_companion_transform: peniko::kurbo::Affine::IDENTITY,
                        };
                        assert!(ctx.render_widget_tree(label.as_mut()).is_continue());
                        if phase > 0 {
                            assert!(
                                !label.get_buffer().redraw(),
                                "interaction paint must not reshape source"
                            );
                            assert_eq!(
                                label
                                    .get_buffer()
                                    .layout_runs()
                                    .next()
                                    .unwrap()
                                    .glyphs
                                    .as_ptr(),
                                pointer
                            );
                        }
                        let scene = if use_retained {
                            retained.apply(recorder.finish(canvas).unwrap()).unwrap();
                            Scene::Retained(retained.scene())
                        } else {
                            Scene::Immediate(&canvas)
                        };
                        let target = gpu.capture_target(size).unwrap();
                        let submission = renderer
                            .render(scene, &mut fonts, &mut text, target.target())
                            .unwrap();
                        let image = gpu
                            .read_capture(
                                target,
                                ScreenshotRegion::new(0, 0, size.0, size.1),
                                submission,
                            )
                            .unwrap()
                            .finish()
                            .unwrap();
                        let expected = match (rich, phase == 1) {
                            (true, true) => [1, 0, 2],
                            (true, false) => [0, 2, 1],
                            (false, true) => [0; 3],
                            (false, false) => [1; 3],
                        };
                        for (index, &(x, y, w, h)) in ranges.iter().enumerate() {
                            let mut counts = [0; 3];
                            for py in (y * dpi).ceil() as usize..((y + h) * dpi).floor() as usize {
                                for px in
                                    (x * dpi).ceil() as usize..((x + w) * dpi).floor() as usize
                                {
                                    let pixel =
                                        &image.rgba8()[(py * size.0 as usize + px) * 4..][..4];
                                    if pixel[3] > 120
                                        && let Some(kind) = kind(pixel)
                                    {
                                        counts[kind] += 1;
                                    }
                                }
                            }
                            assert!(
                                counts[expected[index]] > 40,
                                "span color rich={rich} dpi={dpi} retained={use_retained} phase={phase} span={index} counts={counts:?}"
                            );
                            let bx = ((x + w * 0.5) * dpi) as usize;
                            let by = (bar_y * dpi) as usize;
                            let bar = &image.rgba8()[(by * size.0 as usize + bx) * 4..][..4];
                            if phase == 1 {
                                assert_eq!(kind(bar), Some(expected[index]));
                                assert!(bar[3] > 240);
                            } else {
                                assert_eq!(bar[3], 0, "clearing paint removes its underline");
                            }
                        }
                    }
                }
            }
        });
    }
}
fn kind(pixel: &[u8]) -> Option<usize> {
    if pixel[0] > 150 && pixel[1] < 60 && pixel[2] < 60 {
        Some(0)
    } else if pixel[1] > 150 && pixel[0] < 60 && pixel[2] < 60 {
        Some(1)
    } else if pixel[2] > 150 && pixel[0] < 60 && pixel[1] < 60 {
        Some(2)
    } else {
        None
    }
}
