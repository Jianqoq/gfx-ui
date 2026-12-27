//! Tight leading must not blend a translucent selection twice in overlapping font boxes.
use super::{Gpu, renderer::Scene};
use crate::{
    Color,
    build::Widget,
    core::RenderCtx,
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::*,
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    text::{Family, TextWrap},
    window::platform_window::PlatformWindow,
};
use std::cell::Cell;
#[component(hierarchy:root {reference text})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    reference: Rect,
    #[child]
    text: Text,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        build
            .font_system
            .db_mut()
            .load_font_data(include_bytes!("../../../tests/fonts/Inter.ttf").to_vec());
        let mut fixture = Fixture::build(build).unwrap();
        fixture
            .root
            .width(px(400.))
            .height(px(120.))
            .color(Color::WHITE);
        let blue = Color::rgba(0, 105, 202, 0.5);
        fixture
            .reference
            .position(absolute())
            .inset_left(px(216.))
            .inset_top(px(24.))
            .width(px(120.))
            .height(px(64.))
            .color(blue);
        fixture
            .text
            .position(absolute())
            .inset_left(px(16.))
            .inset_top(px(24.))
            .width(px(160.))
            .height(px(64.))
            .text("MMMM\nMMMM".to_owned())
            .family(Family::Name("Inter"))
            .font_size(16.)
            .line_height(10.)
            .color(Color::BLACK)
            .selection_color(blue)
            .selection_foreground(Color::TRANSPARENT)
            .wrap(TextWrap::None);
        semantic_snapshot(fixture.as_mut(), build, (400., 120.)).unwrap();
        let handle = fixture.text.selection_handle();
        handle.select_all();
        handle.set_visible(true);
        semantic_snapshot(fixture.as_mut(), build, (400., 120.)).unwrap();
        let boxes = fixture
            .text
            .inline_range_geometry(handle.get(), build.font_system)
            .unwrap()
            .into_window_rects();
        assert_eq!(boxes.len(), 2);
        let top = boxes[0].1.max(boxes[1].1);
        let bottom = (boxes[0].1 + boxes[0].3).min(boxes[1].1 + boxes[1].3);
        assert!(
            bottom - top > 2.,
            "the regression must exercise overlapping font extents"
        );
        let sample = (
            boxes[0].0 + boxes[0].2.min(boxes[1].2) * 0.5,
            (top + bottom) * 0.5,
        );
        let mut fonts = tileink::TextFontSystem::new();
        let mut text_context = tileink::TextContext::new();
        let mut swash = cosmic_text::SwashCache::new();
        for dpi in [1., 1.25, 2.] {
            let size = ((400. * dpi) as u32, (120. * dpi) as u32);
            for use_retained in [false, true] {
                let mut renderer = gpu.create_renderer(size).unwrap();
                let mut canvas = tileink::Canvas::new(400, 120, dpi);
                let mut recorder = RetainedFrameRecorder::new((400, 120), dpi);
                let mut retained = RetainedUiScene::new(
                    tileink::CanvasSurface::from_logical((400, 120), dpi).unwrap(),
                )
                .unwrap();
                let redraw = Cell::new(false);
                let mut ctx = RenderCtx {
                    declared_clip_anchor: None,
                    text_glyph_fill: None,
                    pixel_snap_allowed: true,
                    pixel_snap_reference: None,
                    window,
                    font_system: build.font_system,
                    swash_cache: &mut swash,
                    text_context: &mut text_context,
                    show_caret: false,
                    window_focused: true,
                    window_size: (400., 120.),
                    target_canvas: &mut canvas,
                    renderer: &mut renderer,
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
                assert!(ctx.render_widget_tree(fixture.as_mut()).is_continue());
                let scene = if use_retained {
                    retained.apply(recorder.finish(canvas).unwrap()).unwrap();
                    Scene::Retained(retained.scene())
                } else {
                    Scene::Immediate(&canvas)
                };
                let target = gpu.capture_target(size).unwrap();
                let submission = renderer
                    .render(scene, &mut fonts, &mut text_context, target.target())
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
                let pixel = |x: f32, y: f32| {
                    let i = (((y * dpi).floor() as usize) * size.0 as usize
                        + (x * dpi).floor() as usize)
                        * 4;
                    &image.rgba8()[i..i + 4]
                };
                let expected = pixel(240., 60.);
                let actual = pixel(sample.0, sample.1);
                assert!(
                    expected
                        .iter()
                        .zip(actual)
                        .all(|(a, b)| a.abs_diff(*b) <= 1),
                    "selection alpha union dpi={dpi} retained={use_retained}: {actual:?} != one fill {expected:?}"
                );
            }
        }
    });
}
