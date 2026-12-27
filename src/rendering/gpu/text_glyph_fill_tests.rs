//! Actual glyph paint in a common title-space gradient, with authored color recovery.
use super::{Gpu, renderer::Scene};
use crate::{
    Color,
    build::Widget,
    core::RenderCtx,
    elements::{DynChildren, Rect, Svg, Text},
    layout::StyleExt,
    macros::component,
    prelude::{absolute, px},
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    text::{RichText, TextGlyphFill, TextSpan, TextSpanStyle},
    utils::gradient::{ColorStop, GradientStops},
    var::State,
    window::platform_window::PlatformWindow,
};
use peniko::kurbo::{Affine, Point};
use std::{cell::Cell, rc::Rc};

#[component(hierarchy:root {scope {first second icon} sibling})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    scope: DynChildren,
    #[child]
    first: Text,
    #[child]
    second: Text,
    #[child]
    icon: Svg,
    #[child]
    sibling: Text,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Fixture::build(build).unwrap();
        let fill = State::new(None);
        fixture.root.width(px(240.)).height(px(52.));
        fixture
            .scope
            .position(absolute())
            .inset_left(px(14.))
            .width(px(175.))
            .height(px(52.));
        fixture.scope.clip_children(true).text_glyph_fill(&fill);
        for (text, left) in [
            (fixture.first.as_mut(), 4.),
            (fixture.second.as_mut(), 116.),
            (fixture.sibling.as_mut(), 196.),
        ] {
            text.position(absolute())
                .inset_left(px(left))
                .width(px(40.))
                .height(px(48.));
            text.text("MM".to_owned())
                .font_size(22.)
                .line_height(30.)
                .color(Color::GREEN);
        }
        let mut span = TextSpan::new("MM");
        span.style = TextSpanStyle {
            color: Some(Color::GREEN),
            ..Default::default()
        };
        fixture.second.rich_text(RichText::new([span]).unwrap());
        fixture
            .icon
            .position(absolute())
            .inset_left(px(67.))
            .inset_top(px(5.))
            .width(px(15.))
            .height(px(15.));
        fixture.icon.data(r##"<svg width="15" height="15" xmlns="http://www.w3.org/2000/svg"><rect width="15" height="15" fill="#00ff00"/></svg>"##).unwrap();
        semantic_snapshot(fixture.as_mut(), build, (240., 52.)).unwrap();

        let mut text = tileink::TextContext::new();
        let mut fonts = tileink::TextFontSystem::new();
        let mut swash = cosmic_text::SwashCache::new();
        let stops = Rc::new(GradientStops {
            stops: vec![
                ColorStop {
                    position: 0.,
                    color: Color::BLUE,
                },
                ColorStop {
                    position: 1.,
                    color: Color::RED,
                },
            ],
        });
        for dpi in [1., 1.25, 2.] {
            let surface = tileink::CanvasSurface::from_logical((240, 52), dpi).unwrap();
            let size = surface.physical_size();
            let mut immediate = gpu.create_renderer(size).unwrap();
            let mut persistent = gpu.create_renderer(size).unwrap();
            let mut retained = RetainedUiScene::new(surface).unwrap();
            for use_retained in [false, true] {
                for (direction, expected) in [(0, [1, 1]), (1, [2, 0]), (-1, [0, 2]), (0, [1, 1])] {
                    fill.set((direction != 0).then(|| TextGlyphFill {
                        start: Point::new(if direction == 1 { 60. } else { 100. }, 0.),
                        end: Point::new(if direction == 1 { 100. } else { 60. }, 0.),
                        stops: stops.clone(),
                    }));
                    let renderer = if use_retained {
                        &mut persistent
                    } else {
                        &mut immediate
                    };
                    let mut canvas = tileink::Canvas::with_surface(surface);
                    let mut recorder = RetainedFrameRecorder::new((240, 52), dpi);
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
                        window_size: (240., 52.),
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
                    assert!(ctx.render_widget_tree(fixture.as_mut()).is_continue());
                    assert!(
                        ctx.text_glyph_fill.is_none(),
                        "the title must restore its paint scope"
                    );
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
                    for (lo, hi, channel) in [
                        (14., 65., expected[0]),
                        (125., 176., expected[1]),
                        (81., 96., 1),
                        (191., 238., 1),
                    ] {
                        let mut counts = [0; 3];
                        for y in 0..size.1 as usize {
                            for x in (lo * dpi).ceil() as usize..(hi * dpi).floor() as usize {
                                let p = &image.rgba8()[4 * (y * size.0 as usize + x)..][..4];
                                for i in 0..3 {
                                    if p[3] > 175
                                        && p[i] > 175
                                        && p[(i + 1) % 3] < 60
                                        && p[(i + 2) % 3] < 60
                                    {
                                        counts[i] += 1;
                                    }
                                }
                            }
                        }
                        assert!(
                            counts[channel] > 30 && counts.iter().sum::<usize>() == counts[channel],
                            "glyph fill dpi={dpi} retained={use_retained} direction={direction} x={lo} counts={counts:?}"
                        );
                    }
                }
            }
        }
    });
}
