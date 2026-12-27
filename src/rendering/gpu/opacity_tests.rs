//! Compare real Rect and Callout opacity scopes against the same cached text/vector scene without layers.
use super::{Gpu, renderer::Scene};
use crate::{
    Color,
    build::{Opacitable, Widget},
    core::RenderCtx,
    elements::{Callout, Rect, Svg, Text},
    layout::StyleExt,
    macros::component,
    prelude::{absolute, flex_column, px},
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};
use std::cell::Cell;

#[component(hierarchy: outer { inner { surface { label icon } } })]
struct Fixture {
    #[child]
    outer: Callout,
    #[child]
    #[view_transform]
    inner: Rect,
    #[child]
    #[clip]
    surface: Rect,
    #[child]
    label: Text,
    #[child]
    icon: Svg,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    for overflowing in [false, true] {
        verify_case(gpu, window, overflowing);
    }
}
fn verify_case(gpu: &mut Gpu, window: &PlatformWindow, overflowing: bool) {
    with_build_context(|build| {
        #[cfg(target_os = "macos")]
        {
            build.default_font = crate::text::Family::Name(".SF NS");
        }
        let mut fixture = Fixture::build(build).unwrap();
        fixture
            .outer
            .width(px(240.0))
            .height(px(80.0))
            .flex_direction(flex_column())
            .color(Color::TRANSPARENT);
        fixture
            .inner
            .width(px(240.0))
            .height(px(80.0))
            .flex_direction(flex_column())
            .color(Color::TRANSPARENT);
        // Root regressions: the clip separates background and text batches, but alpha applies
        // once to their combined pixels. The group must include its shadow rather than crop it
        // to the rounded layout box. The outer group leaves room for the inner shadow.
        fixture.outer.pad_left(px(20.0)).pad_top(px(10.0));
        fixture
            .inner
            .width(px(200.0))
            .height(px(60.0))
            .color(Color::TRANSPARENT)
            .shadow(crate::props::RectShadow::new(0.0, 2.0, 2.0), Color::WHITE);
        fixture
            .surface
            .width(px(200.0))
            .height(px(60.0))
            .color(Color::WHITE);
        if !overflowing {
            fixture.inner.ring(3.0, Color::WHITE);
        }
        if overflowing {
            // Opacity is not a clip: a short control can own a larger thumb/text/vector subtree.
            // Keep this layout intentionally small so expanding component geometry cannot hide it.
            fixture.outer.height(px(4.0));
            fixture.inner.height(px(4.0)).clear_shadow();
            fixture
                .surface
                .position(absolute())
                .inset_left(px(0.0))
                .inset_top(px(0.0));
        }
        fixture
            .label
            .text("Parquet Catalog".to_owned())
            .font_size(13.0)
            .line_height(26.0)
            .width(px(200.0))
            .height(px(26.0))
            .overflow(crate::text_sys::overflow::TextOverflow::Clip)
            .pixel_snap(true)
            .color(Color::rgb(26, 32, 42));
        fixture.icon.width(px(24.0)).height(px(24.0)).data(r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="white" d="M2 12L9 19L22 3L19 1L9 13L5 9Z"/></svg>"#).unwrap();
        semantic_snapshot(fixture.as_mut(), build, (240.0, 80.0)).unwrap();
        let mut renderer = gpu.create_renderer((480, 160)).unwrap();
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        let mut swash = cosmic_text::SwashCache::new();
        let mut retained =
            RetainedUiScene::new(tileink::CanvasSurface::from_logical((240, 80), 2.0).unwrap())
                .unwrap();
        for scale in [0.8, 0.9, 0.99, 1.0] {
            fixture
                .inner
                .translate(peniko::kurbo::Affine::scale_non_uniform(1.0, scale));
            fixture.inner.pixel_snap_scope(scale == 1.0);
            semantic_snapshot(fixture.as_mut(), build, (240.0, 80.0)).unwrap();
            let mut reference = Vec::new();
            for alpha in [
                None,
                Some(1.0_f32),
                Some(0.95),
                Some(0.5),
                Some(0.0),
                Some(1.0),
            ] {
                let mut canvas = tileink::Canvas::new(240, 80, 2.0);
                let mut recorder = RetainedFrameRecorder::new((240, 80), 2.0);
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
                    window_size: (240.0, 80.0),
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
                if let Some(alpha) = alpha {
                    fixture.outer.opacity(alpha);
                    fixture.inner.opacity(alpha);
                    fixture.outer.begin_opacity(&mut ctx).unwrap();
                    fixture.inner.begin_opacity(&mut ctx).unwrap();
                }
                assert!(matches!(
                    ctx.render_widget_tree(fixture.as_mut()),
                    crate::build::Recording::Continue(())
                ));
                if alpha.is_some() {
                    fixture.inner.end_opacity(&mut ctx).unwrap();
                    fixture.outer.end_opacity(&mut ctx).unwrap();
                }
                retained.apply(recorder.finish(canvas).unwrap()).unwrap();
                let target = gpu.capture_target((480, 160)).unwrap();
                let submission = renderer
                    .render(
                        Scene::Retained(retained.scene()),
                        &mut fonts,
                        &mut text,
                        target.target(),
                    )
                    .unwrap();
                let capture = gpu
                    .read_capture(target, ScreenshotRegion::new(0, 0, 480, 160), submission)
                    .unwrap()
                    .finish()
                    .unwrap();
                if let Some(alpha) = alpha {
                    for (actual, expected) in capture
                        .rgba8()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(reference.as_chunks::<4>().0.iter())
                    {
                        // Compare premultiplied RGB as well as alpha: a coverage-only assertion
                        // misses text becoming darker when its opacity boundary is inserted.
                        for channel in 0..3 {
                            let actual_color =
                                f32::from(actual[channel]) * f32::from(actual[3]) / 255.0;
                            let expected_color =
                                f32::from(expected[channel]) * f32::from(expected[3]) / 255.0
                                    * alpha
                                    * alpha;
                            assert!(
                                (actual_color - expected_color).abs() <= 3.0,
                                "overflow {overflowing}, scale {scale}, nested opacity {alpha} changed text color: {actual:?}, reference={expected:?}"
                            );
                        }
                        let expected_alpha = f32::from(expected[3]) * alpha * alpha;
                        assert!(
                            (f32::from(actual[3]) - expected_alpha).abs() <= 2.0,
                            "overflow {overflowing}, nested opacity {alpha} changed glyph/vector coverage: {actual:?}, reference={expected:?}"
                        );
                    }
                } else {
                    reference = capture.rgba8().to_vec();
                    assert!(
                        reference
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .filter(|pixel| pixel[3] > 0)
                            .count()
                            > 100
                    );
                }
            }
        }
    });
}
