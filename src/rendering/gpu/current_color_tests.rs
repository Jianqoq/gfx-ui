//! Actual GPU proof: inherited currentColor, ownership changes and paint caching in both paths.
use super::{Gpu, renderer::Scene};
use crate::{
    Brush, Color,
    build::{Recording, RecordingStop, Widget},
    core::RenderCtx,
    elements::{Rect, Svg},
    layout::StyleExt,
    macros::component,
    prelude::{absolute, px},
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    text::TextStyle,
    var::State,
    window::platform_window::PlatformWindow,
};
use std::cell::Cell;
#[component(hierarchy:root {icon})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    icon: Svg,
}
fn style(color: Color) -> TextStyle {
    TextStyle {
        color: Some(Brush::Solid(color)),
        ..Default::default()
    }
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Fixture::build(build).unwrap();
        fixture
            .root
            .width(px(32.0))
            .height(px(32.0))
            .color(Color::WHITE);
        fixture
            .icon
            .position(absolute())
            .inset_left(px(4.0))
            .inset_top(px(4.0))
            .width(px(24.0))
            .height(px(24.0));
        fixture.icon.data(r#"<svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg"><path d="M2 2h16v16H2z" fill="currentColor"/></svg>"#).unwrap();
        let source = State::new(style(Color::rgb(170, 30, 50)));
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        let mut swash = cosmic_text::SwashCache::new();
        for dpi in [1.0_f32, 1.25, 2.0] {
            let size = ((32.0 * dpi) as u32, (32.0 * dpi) as u32);
            let mut immediate = gpu.create_renderer(size).unwrap();
            let mut retained_renderer = gpu.create_renderer(size).unwrap();
            let mut retained =
                RetainedUiScene::new(tileink::CanvasSurface::from_logical((32, 32), dpi).unwrap())
                    .unwrap();
            for phase in 0..5 {
                let expected: [u8; 4] = match phase {
                    0 => {
                        source.set(style(Color::rgb(170, 30, 50)));
                        build
                            .provide_text_style(fixture.root.id(), &source)
                            .unwrap();
                        fixture.icon.inherit_current_color(build).unwrap();
                        [170, 30, 50, 255]
                    }
                    1 => {
                        source.set(style(Color::rgb(20, 90, 180)));
                        [20, 90, 180, 255]
                    }
                    2 => {
                        fixture.icon.current_color(Color::WHITE);
                        [255, 255, 255, 255]
                    }
                    3 => {
                        build
                            .provide_text_style(fixture.root.id(), TextStyle::default())
                            .unwrap();
                        fixture.icon.inherit_current_color(build).unwrap();
                        [0, 0, 0, 255]
                    }
                    _ => {
                        source.set(style(Color::rgba(255, 0, 0, 0.5)));
                        build
                            .provide_text_style(fixture.root.id(), &source)
                            .unwrap();
                        [255, 127, 127, 255]
                    }
                };
                semantic_snapshot(fixture.as_mut(), build, (32.0, 32.0)).unwrap();
                for use_retained in [false, true] {
                    let renderer = if use_retained {
                        &mut retained_renderer
                    } else {
                        &mut immediate
                    };
                    let mut canvas = tileink::Canvas::new(32, 32, dpi);
                    let mut recorder = RetainedFrameRecorder::new((32, 32), dpi);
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
                        window_size: (32.0, 32.0),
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
                    assert!(matches!(
                        ctx.render_widget_tree(fixture.as_mut()),
                        Recording::Continue(())
                    ));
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
                    let point = (16.0 * dpi) as usize;
                    let index = (point * size.0 as usize + point) * 4;
                    let pixel = &image.rgba8()[index..index + 4];
                    for (channel, want) in pixel.iter().zip(expected) {
                        assert!(
                            (i16::from(*channel) - i16::from(want)).abs() <= 1,
                            "currentColor dpi={dpi} phase={phase} retained={use_retained}: {pixel:?}, expected {expected:?}"
                        );
                    }
                }
            }
            // A declaration changed after preparation must not record the old cached SVG color.
            let mut canvas = tileink::Canvas::new(32, 32, dpi);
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
                window_size: (32.0, 32.0),
                target_canvas: &mut canvas,
                renderer: &mut immediate,
                fresh_renderer_resources: false,
                redraw_signal: &redraw,
                retained_frame: None,
                deferred_layout: None,
                layout_paint_context: None,
                foreground: None,
                foreground_frame: None,
                drag_preview_source: None,
                portal_owners_present: false,
                rendering_drag_preview: false,
                drag_preview_companion_transform: peniko::kurbo::Affine::IDENTITY,
            };
            source.set(style(Color::BLACK));
            assert!(matches!(
                fixture.icon.render(&mut ctx),
                Recording::Break(RecordingStop::Retry(_))
            ));
        }
    });
}
