//! Actual default UI text: neutral edges and crisp cached glyphs at fractional layout origins.
use super::{RenderingMode, WindowResources};
use crate::{
    Color,
    build::{RenderCtx, Widget},
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::{absolute, px},
    rendering::{backend, gpu::Gpu, screenshot::ScreenshotRegion},
    testing::{semantic_snapshot, with_build_context},
    window::{platform_window::PlatformWindow, window::WindowConfig},
};
use std::cell::Cell;
#[component(hierarchy:root {first second})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    first: Text,
    #[child]
    second: Text,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    for dpi in [1.0, 1.25, 2.0] {
        for (background, foreground) in [(255, 23), (10, 250)] {
            with_build_context(|build| {
                build.set_pixel_align(WindowConfig::default().pixel_align);
                let mut fixture = Fixture::build(build).unwrap();
                fixture
                    .root
                    .width(px(400.0))
                    .height(px(120.0))
                    .color(Color::rgb(background, background, background));
                for (text, x, y) in [
                    (&mut fixture.first, 20.0, 20.0),
                    (&mut fixture.second, 20.5, 60.5),
                ] {
                    text.text("Cancel".to_owned())
                        .family(crate::text::Family::Name("Segoe UI"))
                        .font_size(14.0)
                        .line_height(20.0)
                        .color(Color::rgb(foreground, foreground, foreground))
                        .position(absolute())
                        .inset_left(px(x))
                        .inset_top(px(y))
                        .width(px(160.0))
                        .height(px(24.0));
                }
                semantic_snapshot(fixture.as_mut(), build, (400.0, 120.0)).unwrap();
                assert_eq!(
                    fixture.second.get_base().get_global_pos(),
                    (20.5, 60.5),
                    "paint fitting must not round Taffy or hit geometry"
                );
                let surface = backend::CanvasSurface::from_logical((400, 120), dpi).unwrap();
                let physical = surface.physical_size();
                let mut resources = WindowResources::new(
                    gpu,
                    surface,
                    false,
                    false,
                    crate::rendering::config::RenderConfig::default().text,
                )
                .unwrap();
                let mut swash = cosmic_text::SwashCache::new();
                let redraw = Cell::new(false);
                let RenderingMode::Immediate { canvas } = &mut resources.mode else {
                    unreachable!()
                };
                {
                    let mut ctx = RenderCtx {
                        declared_clip_anchor: None,
                        text_glyph_fill: None,
                        pixel_snap_allowed: true,
                        pixel_snap_reference: None,
                        window,
                        font_system: build.font_system,
                        swash_cache: &mut swash,
                        text_context: &mut resources.main.text,
                        show_caret: false,
                        window_focused: true,
                        window_size: (400.0, 120.0),
                        target_canvas: canvas,
                        renderer: &mut resources.main.renderer,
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
                        drag_preview_companion_transform: backend::kurbo::Affine::IDENTITY,
                    };
                    assert!(matches!(
                        ctx.render_widget_tree(fixture.as_mut()),
                        crate::build::Recording::Continue(())
                    ));
                }
                // Direct recording places the glyphs at their raster phase before sampling.
                // Compare it in the same capture so old/new atlas contents and GPU differ only
                // in how the widget places the cached scene.
                for (text, x, y) in [
                    (&mut fixture.first, 20.0_f64, 20.0_f64),
                    (&mut fixture.second, 20.5, 60.5),
                ] {
                    let layout = resources
                        .main
                        .text
                        .layout_buffer(build.font_system, &mut text.get_buffer_mut());
                    let scale = f64::from(dpi);
                    let phase_x = (x * scale * 4.0).round() / (scale * 4.0);
                    let pixel_y = (y * scale).round() / scale;
                    canvas.push_text_layout(
                        &layout,
                        backend::kurbo::Point::new(phase_x + 200.0, pixel_y),
                        backend::PaintColor::from_rgba8(foreground, foreground, foreground, 255),
                    );
                }
                let target = gpu.capture_target(physical).unwrap();
                let submission = resources
                    .render(build.font_system, target.target())
                    .unwrap();
                let capture = gpu
                    .read_capture(
                        target,
                        ScreenshotRegion::new(0, 0, physical.0, physical.1),
                        submission,
                    )
                    .unwrap()
                    .finish()
                    .unwrap();
                let rgba = capture.rgba8();
                let pixel = |x: usize, y: usize| {
                    let i = (y * physical.0 as usize + x) * 4;
                    &rgba[i..i + 4]
                };
                let colored = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[0].abs_diff(p[1]) > 1 || p[1].abs_diff(p[2]) > 1)
                    .count();
                assert_eq!(
                    colored, 0,
                    "neutral native UI text must not acquire RGB color fringes (dpi {dpi})"
                );
                let mut ink = 0;
                let reference_offset = (200.0 * dpi) as usize;
                for y in 0..physical.1 as usize {
                    for x in 0..reference_offset {
                        let actual = pixel(x, y);
                        let expected = pixel(x + reference_offset, y);
                        ink += usize::from(expected[0] != background);
                        assert_eq!(
                            actual, expected,
                            "cached glyphs must match direct phase-aware rasterization at {dpi}x ({x},{y})"
                        );
                    }
                }
                assert!(ink > 10, "a blank capture cannot prove text clarity");
            });
        }
    }
}
