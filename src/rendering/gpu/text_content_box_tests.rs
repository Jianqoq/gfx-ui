//! A padded Text must rasterize like the same Text inside an equivalently padded container.
use super::{Gpu, renderer::Scene};
use crate::{
    Brush, Color,
    build::{Recording, RecordingStop, Widget},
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
    text::{TextEllipsize, TextOverflow, TextUnderline, TextWrap},
    var::StateCell,
    window::platform_window::PlatformWindow,
};
use std::cell::Cell;

#[component(hierarchy:root {reference {label} direct})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    reference: Rect,
    #[child]
    label: Text,
    #[child]
    direct: Text,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    for pixel_align in [false, true] {
        with_build_context(|build| {
            build.set_pixel_align(pixel_align);
            let mut fixture = Fixture::build(build).unwrap();
            fixture
                .root
                .width(px(400.))
                .height(px(120.))
                .color(Color::WHITE);
            fixture
                .reference
                .position(absolute())
                .inset_left(px(16.))
                .inset_top(px(24.))
                .width(px(160.))
                .height(px(64.))
                .flex_direction(flex_column());
            fixture
                .direct
                .position(absolute())
                .inset_left(px(216.))
                .inset_top(px(24.))
                .width(px(160.))
                .height(px(64.));
            for text in [&mut fixture.label, &mut fixture.direct] {
                text.text("Padded text with a long tail".to_owned())
                    .color(Brush::Solid(Color::BLACK))
                    .font_size(16.)
                    .line_height(24.);
                text.wrap(TextWrap::None);
                text.overflow(TextOverflow::Clip);
                text.underline(Some(TextUnderline::new(2., 2.).unwrap()));
            }
            let ellipsize = StateCell::new(TextEllipsize::None);
            fixture.direct.ellipsize(&ellipsize);
            let mut fonts = tileink::TextFontSystem::new();
            let mut text_context = tileink::TextContext::new();
            let mut swash = cosmic_text::SwashCache::new();
            for dpi in [1., 1.25, 2.] {
                let size = ((400. * dpi) as u32, (120. * dpi) as u32);
                let mut immediate = gpu.create_renderer(size).unwrap();
                let mut retained_renderer = gpu.create_renderer(size).unwrap();
                let mut retained = RetainedUiScene::new(
                    tileink::CanvasSurface::from_logical((400, 120), dpi).unwrap(),
                )
                .unwrap();
                for (index, (left, right, top, bottom)) in [
                    (6., 8., 4., 6.),
                    (14., 0., 8., 2.),
                    (6.5, 7.5, 4.25, 5.75),
                    (6.5, 8., 4.25, 6.),
                ]
                .into_iter()
                .enumerate()
                {
                    // Reconfigure the same retained leaves without changing either border box.
                    fixture
                        .reference
                        .pad_left(px(left))
                        .pad_right(px(right))
                        .pad_top(px(top))
                        .pad_bottom(px(bottom))
                        .border(px(1.));
                    fixture
                        .direct
                        .pad_left(px(left))
                        .pad_right(px(right))
                        .pad_top(px(top))
                        .pad_bottom(px(bottom))
                        .border(px(1.));
                    fixture
                        .label
                        .text("Padded text with a long tail".to_owned());
                    fixture.label.ellipsize(TextEllipsize::None);
                    ellipsize.set(if index % 2 == 1 {
                        TextEllipsize::End(std::num::NonZeroUsize::new(1).unwrap())
                    } else {
                        TextEllipsize::None
                    });
                    semantic_snapshot(fixture.as_mut(), build, (400., 120.)).unwrap();
                    if index % 2 == 1 {
                        let cutoff = fixture
                            .direct
                            .get_buffer()
                            .layout_runs()
                            .flat_map(|r| r.glyphs)
                            .find(|g| g.start == g.end)
                            .expect("prepared ellipsis glyph")
                            .start;
                        // Independent plain-text reference: the renderer must draw the actual
                        // virtual ellipsis glyph, and invalidate the former retained glyph scene.
                        fixture
                            .label
                            .text(format!("{}…", &"Padded text with a long tail"[..cutoff]));
                        semantic_snapshot(fixture.as_mut(), build, (400., 120.)).unwrap();
                    }
                    let direct_layout = build.tree.layout(fixture.direct.id()).unwrap();
                    let content_width = direct_layout.size.width
                        - direct_layout.padding.left
                        - direct_layout.padding.right
                        - direct_layout.border.left
                        - direct_layout.border.right;
                    assert_eq!(
                        fixture.label.get_size().0,
                        content_width,
                        "reference/direct content extent, dpi={dpi} inset=({left},{top})"
                    );
                    for text in [&mut fixture.label, &mut fixture.direct] {
                        let selection = text.selection_handle();
                        selection.select_all();
                        // A virtual ellipsis has no source character; its literal reference does.
                        // Compare selection only while both buffers have identical source text.
                        selection.set_visible(index == 2);
                    }
                    for use_retained in [false, true] {
                        let renderer = if use_retained {
                            &mut retained_renderer
                        } else {
                            &mut immediate
                        };
                        let mut canvas = tileink::Canvas::new(400, 120, dpi);
                        let mut recorder = RetainedFrameRecorder::new((400, 120), dpi);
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
                        assert!(ctx.render_widget_tree(fixture.as_mut()).is_continue());
                        if index == 3 && use_retained {
                            // A reactive policy change after layout must not record the old glyphs.
                            ellipsize.set(TextEllipsize::None);
                            assert!(matches!(
                                fixture.direct.render(&mut ctx),
                                Recording::Break(RecordingStop::Retry(_))
                            ));
                        }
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
                        let bytes = image.rgba8();
                        let offset = (200. * dpi) as usize;
                        let mut ink = 0;
                        for y in (24. * dpi) as usize..(88. * dpi) as usize {
                            for x in (16. * dpi) as usize..(176. * dpi) as usize {
                                let a = (y * size.0 as usize + x) * 4;
                                let b = (y * size.0 as usize + x + offset) * 4;
                                let expected = &bytes[a..a + 4];
                                let actual = &bytes[b..b + 4];
                                ink += usize::from(expected[..3].iter().any(|c| *c < 200));
                                assert!(
                                    expected
                                        .iter()
                                        .zip(actual)
                                        .all(|(a, b)| a.abs_diff(*b) <= 1),
                                    "content box pixel_align={pixel_align} dpi={dpi} inset=({left},{top}) retained={use_retained} at ({x},{y}): {actual:?} != {expected:?}"
                                );
                            }
                        }
                        assert!(
                            ink > 30,
                            "the reference must actually paint text dpi={dpi} retained={use_retained}"
                        );
                    }
                }
            }
        });
    }
}
