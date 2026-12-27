//! Same-element backdrop/opacity through real widget scopes, retained updates and cached paint.
use super::{Gpu, renderer::Scene};
use crate::{
    Color,
    build::Widget,
    core::RenderCtx,
    elements::Rect,
    layout::StyleExt,
    macros::component,
    prelude::*,
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};
use std::cell::Cell;

#[component(hierarchy:root {dark light overlay {child nested}})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    dark: Rect,
    #[child]
    light: Rect,
    #[child]
    #[opacity]
    overlay: Rect,
    #[child]
    child: Rect,
    #[child]
    #[opacity]
    nested: Rect,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Fixture::build(build).unwrap();
        fixture.root.width(px(160.0)).height(px(100.0));
        fixture
            .dark
            .position(absolute())
            .inset_left(px(0.0))
            .inset_top(px(0.0))
            .width(px(160.0))
            .height(px(100.0))
            .color(Color::BLACK);
        fixture
            .light
            .position(absolute())
            .inset_left(px(80.0))
            .inset_top(px(0.0))
            .width(px(80.0))
            .height(px(100.0))
            .color(Color::WHITE);
        fixture
            .overlay
            .position(absolute())
            .inset_left(px(80.0))
            .inset_top(px(20.0))
            .width(px(60.0))
            .height(px(60.0))
            .border_radius(crate::props::BorderRadius::all(12.0))
            .color(Color::rgba(0, 0, 0, 0.25))
            .backdrop_blur(4.0);
        fixture
            .child
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(6.0))
            .height(px(6.0))
            .color(Color::rgb(255, 0, 0));
        fixture
            .nested
            .position(absolute())
            .inset_left(px(0.0))
            .inset_top(px(40.0))
            .width(px(10.0))
            .height(px(12.0))
            .backdrop_blur(2.0)
            .opacity(0.6);
        semantic_snapshot(fixture.as_mut(), build, (160.0, 100.0)).unwrap();
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        let mut swash = cosmic_text::SwashCache::new();
        for dpi in [1.0_f32, 1.25, 2.0] {
            let size = ((160.0 * dpi) as u32, (100.0 * dpi) as u32);
            let mut renderer = gpu.create_renderer(size).unwrap();
            let mut reference_renderer = gpu.create_renderer(size).unwrap();
            let mut retained = RetainedUiScene::new(
                tileink::CanvasSurface::from_logical((160, 100), dpi).unwrap(),
            )
            .unwrap();
            for (alpha, background, child_left) in [
                (0.5_f32, 255, 10.0_f32),
                (0.25, 255, 20.0),
                (0.25, 64, 10.0),
                (0.0, 192, 20.0),
                (1.0, 192, 20.0),
                (0.5, 255, 10.0),
                (0.5, 255, 20.0),
            ] {
                fixture.overlay.opacity(alpha);
                fixture.child.inset_left(px(child_left));
                fixture
                    .light
                    .color(Color::rgb(background, background, background));
                semantic_snapshot(fixture.as_mut(), build, (160.0, 100.0)).unwrap();
                let mut canvas = tileink::Canvas::new(160, 100, dpi);
                let mut recorder = RetainedFrameRecorder::new((160, 100), dpi);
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
                    window_size: (160.0, 100.0),
                    target_canvas: &mut canvas,
                    renderer: &mut renderer,
                    fresh_renderer_resources: false,
                    redraw_signal: &redraw,
                    retained_frame: Some(&mut recorder),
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
                    crate::build::Recording::Continue(())
                ));
                let mut reference_canvas = tileink::Canvas::new(160, 100, dpi);
                ctx.target_canvas = &mut reference_canvas;
                ctx.retained_frame = None;
                assert!(matches!(
                    ctx.render_widget_tree(fixture.as_mut()),
                    crate::build::Recording::Continue(())
                ));
                retained.apply(recorder.finish(canvas).unwrap()).unwrap();
                let target = gpu.capture_target(size).unwrap();
                let submission = renderer
                    .render(
                        Scene::Retained(retained.scene()),
                        &mut fonts,
                        &mut text,
                        target.target(),
                    )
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
                let reference_target = gpu.capture_target(size).unwrap();
                let reference_submission = reference_renderer
                    .render(
                        Scene::Immediate(&reference_canvas),
                        &mut fonts,
                        &mut text,
                        reference_target.target(),
                    )
                    .unwrap();
                let reference = gpu
                    .read_capture(
                        reference_target,
                        ScreenshotRegion::new(0, 0, size.0, size.1),
                        reference_submission,
                    )
                    .unwrap()
                    .finish()
                    .unwrap();
                assert!(
                    image
                        .rgba8()
                        .iter()
                        .zip(reference.rgba8())
                        .all(|(a, b)| (i16::from(*a) - i16::from(*b)).abs() <= 1),
                    "retained nested backdrop differs from a full repaint at dpi {dpi}, opacity {alpha}"
                );
                let pixel = |x: f32, y: f32| {
                    let x = (x * dpi).floor() as usize;
                    let y = (y * dpi).floor() as usize;
                    &image.rgba8()[(y * size.0 as usize + x) * 4..][..4]
                };
                let ratio = ((2.0 * dpi).floor() / dpi + 0.5 / dpi) / 4.0;
                let step = ratio / 64.0;
                let integral: f32 = (0..64)
                    .map(|i| {
                        let x = (i as f32 + 0.5) * step;
                        (-0.5 * x * x).exp() * step
                    })
                    .sum();
                let gaussian = 0.5 + integral / (2.0 * std::f32::consts::PI).sqrt();
                let shade = 1.0 - f32::from(Color::rgba(0, 0, 0, 0.25).a) / 255.0;
                let expected = f32::from(background) * (1.0 - alpha + alpha * gaussian * shade);
                let actual = pixel(82.0, 50.0);
                assert!(
                    (f32::from(actual[0]) - expected).abs() <= 5.0,
                    "same-element backdrop at dpi {dpi}, opacity {alpha}, background {background}: {actual:?}, expected {expected}"
                );
                assert_eq!((actual[0], actual[0]), (actual[1], actual[2]));
                let foreground = pixel(82.0 + child_left, 32.0);
                for (i, source) in [255.0, 0.0, 0.0].into_iter().enumerate() {
                    let expected = source * alpha + f32::from(background) * (1.0 - alpha);
                    assert!(
                        (f32::from(foreground[i]) - expected).abs() <= 1.0,
                        "foreground faded more than once: {foreground:?}"
                    );
                }
                assert_eq!(pixel(79.0, 50.0), [0, 0, 0, 255]);
            }
        }
    });
}
