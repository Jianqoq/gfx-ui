//! Selection must use glyph paint's content-local affine, including padding and ancestor zoom.
use super::{Gpu, renderer::Scene};
use crate::{
    Brush, Color,
    build::Widget,
    core::RenderCtx,
    elements::Text,
    layout::StyleExt,
    prelude::*,
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::ScreenshotRegion,
    },
    testing::{semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};
use peniko::kurbo::Affine;
use std::cell::Cell;
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut label = Text::build(build).unwrap();
        label
            .text("Word".to_owned())
            .color(Brush::Solid(Color::TRANSPARENT))
            .font_size(14.)
            .line_height(21.)
            .width(px(100.))
            .height(px(40.))
            .pad_left(px(4.))
            .pad_top(px(3.));
        semantic_snapshot(label.as_mut(), build, (220., 100.)).unwrap();
        let selection = label.selection_handle();
        selection.select_all();
        selection.set_visible(true);
        let source = label.range_rects(selection.get()).unwrap()[0];
        let scale = 1.25;
        let expected = (
            source.0 * scale + 11.,
            source.1 * scale + 17.,
            source.2 * scale,
            source.3 * scale,
        );
        label.get_base_mut().set_ancestor_presentation(
            Affine::translate((11., 17.)) * Affine::scale(f64::from(scale)),
            false,
        );
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        let mut swash = cosmic_text::SwashCache::new();
        for dpi in [1., 1.25, 2.] {
            let surface = tileink::CanvasSurface::from_logical((220, 100), dpi).unwrap();
            let size = surface.physical_size();
            let mut immediate = gpu.create_renderer(size).unwrap();
            let mut retained_renderer = gpu.create_renderer(size).unwrap();
            let mut retained = RetainedUiScene::new(surface).unwrap();
            for use_retained in [false, true] {
                let renderer = if use_retained {
                    &mut retained_renderer
                } else {
                    &mut immediate
                };
                let mut canvas = tileink::Canvas::new(220, 100, dpi);
                let mut recorder = RetainedFrameRecorder::new((220, 100), dpi);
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
                    window_size: (220., 100.),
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
                assert!(ctx.render_widget_tree(label.as_mut()).is_continue());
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
                let mut bounds = (size.0, size.1, 0, 0);
                let mut count = 0;
                for (i, pixel) in image.rgba8().as_chunks::<4>().0.iter().enumerate() {
                    if pixel[3] > 120 && pixel[0] < 30 && pixel[1] > 50 && pixel[2] > 200 {
                        let x = i as u32 % size.0;
                        let y = i as u32 / size.0;
                        bounds = (
                            bounds.0.min(x),
                            bounds.1.min(y),
                            bounds.2.max(x + 1),
                            bounds.3.max(y + 1),
                        );
                        count += 1;
                    }
                }
                assert!(count > 40, "selection must actually paint");
                for (actual, logical) in [
                    (bounds.0, expected.0),
                    (bounds.1, expected.1),
                    (bounds.2, expected.0 + expected.2),
                    (bounds.3, expected.1 + expected.3),
                ] {
                    assert!(
                        (actual as f32 - logical * dpi).abs() <= 1.01,
                        "selection zoom geometry dpi={dpi} retained={use_retained} actual={bounds:?} expected={expected:?}"
                    );
                }
            }
        }
    });
}
