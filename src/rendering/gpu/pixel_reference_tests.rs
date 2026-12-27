//! Fitting must precede presentation: native primitives match one projected resting recording.
use super::{
    Gpu,
    renderer::{FrameRenderer, Scene},
};
use crate::{
    Color,
    build::{BuildContext, Recording, Widget},
    core::RenderCtx,
    elements::{Icon, IconBrush, IconDrawCommand, IconDrawList, IconLineCap, Rect, Svg, Text},
    layout::StyleExt,
    macros::component,
    prelude::*,
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::{Screenshot, ScreenshotRegion},
    },
    testing::{semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};
use peniko::kurbo::Affine;
use std::cell::Cell;
mod layout_layer;
mod scopes;
mod shared_layout_layer;
mod text_baseline;
mod window_foreground;

#[component(hierarchy: root { group { label symbol line surface } })]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    #[clip]
    group: Rect,
    #[child]
    label: Text,
    #[child]
    symbol: Svg,
    #[child]
    line: Icon,
    #[child]
    surface: Rect,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    layout_layer::verify(gpu, window);
    shared_layout_layer::verify(gpu, window);
    shared_layout_layer::verify_batch(gpu, window);
    shared_layout_layer::verify_collected_batch(gpu, window);
    verify_foreground_scope(gpu, window);
    window_foreground::verify(gpu, window);
    text_baseline::verify(gpu, window);
    with_build_context(|build| {
        build.set_pixel_align(true);
        let mut view = Fixture::build(build).unwrap();
        view.root.width(px(240.)).height(px(120.));
        view.group
            .position(absolute())
            .inset_left(px(6.25))
            .inset_top(px(4.5))
            .width(px(160.))
            .height(px(75.))
            .opacity(0.8);
        view.label
            .position(absolute())
            .inset_left(px(12.25))
            .inset_top(px(12.5))
            .width(px(170.))
            .height(px(24.))
            .pad_left(px(0.25))
            .pad_top(px(0.2))
            .text("Inter 123 Labels".to_owned())
            .font_size(13.)
            .line_height(18.)
            .color(Color::WHITE);
        view.symbol.position(absolute()).inset_left(px(12.25)).inset_top(px(52.5)).width(px(16.)).height(px(16.))
            .data(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path fill="none" stroke="white" stroke-width="2" d="M4 4V20H20"/></svg>"#).unwrap();
        view.line
            .position(absolute())
            .inset_left(px(52.25))
            .inset_top(px(52.5))
            .width(px(16.))
            .height(px(16.))
            .view_box(peniko::kurbo::Rect::new(0., 0., 16., 16.))
            .draws(IconDrawList::new(vec![IconDrawCommand::Line {
                x1: 3.2,
                y1: 3.2,
                x2: 3.2,
                y2: 13.2,
                width: 1.0,
                line_cap: IconLineCap::Butt,
                brush: IconBrush::Solid { color: [255; 4] },
            }]));
        view.surface
            .position(absolute())
            .inset_left(px(93.75))
            .inset_top(px(52.5))
            .width(px(24.3))
            .height(px(24.7))
            .color(Color::WHITE);
        view.label
            .underline(Some(crate::text::TextUnderline::new(1., 1.).unwrap()));
        semantic_snapshot(view.as_mut(), build, (240., 120.)).unwrap();
        let selection = view.label.selection_handle();
        selection.select_all();
        selection.set_visible(true);
        for resting in [
            Affine::IDENTITY,
            Affine::translate((13.25, -17.5)) * Affine::scale(1.25),
        ] {
            for dpi in [1., 1.25, 1.5, 2.] {
                let mut frames = Frames::new(gpu, dpi);
                presentation(view.as_mut(), resting);
                let rest = frames.record(window, build, view.as_mut(), None, None);
                let caret = selection.caret_rect(18., 1.).unwrap();
                let selection_rects = selection.selection_rects();
                assert!(!selection_rects.is_empty());
                for affine in [
                    Affine::translate((12.13, 3.37)) * Affine::scale(0.997),
                    Affine::translate((0.013, 0.037)) * Affine::scale(0.99999),
                    Affine::IDENTITY,
                    Affine::translate((-12.13, -3.37)) * Affine::scale(0.997),
                    Affine::translate((0.013, 0.037)) * Affine::rotate(0.03),
                    Affine::IDENTITY,
                ] {
                    let current = resting * affine;
                    let projection = if current == resting {
                        Affine::IDENTITY
                    } else {
                        current * resting.inverse()
                    };
                    presentation(view.as_mut(), current);
                    let mut recorder = RetainedFrameRecorder::new((240, 120), dpi);
                    let retained = frames.record(
                        window,
                        build,
                        view.as_mut(),
                        Some((resting, current)),
                        Some(&mut recorder),
                    );
                    frames
                        .retained
                        .apply(recorder.finish(retained).unwrap())
                        .unwrap();
                    let actual =
                        frames.record(window, build, view.as_mut(), Some((resting, current)), None);
                    assert_exact_rect(selection.caret_rect(18., 1.).unwrap(), caret, projection);
                    for (actual, rest) in selection
                        .selection_rects()
                        .into_iter()
                        .zip(&selection_rects)
                    {
                        assert_exact_rect(actual, *rest, projection);
                    }
                    let mut expected = tileink::Canvas::new(240, 120, dpi);
                    expected.append_transformed(&rest, projection);
                    let expected = frames.capture(gpu, Scene::Immediate(&expected));
                    assert!(
                        expected
                            .rgba8()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|rgba| rgba[3] > 0),
                        "reference must contain native ink"
                    );
                    let immediate = frames.capture(gpu, Scene::Immediate(&actual));
                    assert_ink(&expected, &immediate, dpi, affine, "immediate");
                    let target = gpu.capture_target(frames.physical).unwrap();
                    let submission = frames
                        .renderer
                        .render(
                            Scene::Retained(frames.retained.scene()),
                            &mut frames.fonts,
                            &mut frames.text,
                            target.target(),
                        )
                        .unwrap();
                    let retained = gpu
                        .read_capture(
                            target,
                            ScreenshotRegion::new(0, 0, frames.physical.0, frames.physical.1),
                            submission,
                        )
                        .unwrap()
                        .finish()
                        .unwrap();
                    assert_ink(&expected, &retained, dpi, affine, "retained");
                }
            }
        }
        view.drop_widget(build).unwrap();
    });
}

fn verify_foreground_scope(gpu: &mut Gpu, window: &PlatformWindow) {
    use crate::{
        elements::DynChildren, hit_test::result::BoxHitTestResult,
        testing::settled_semantic_snapshot,
    };
    use std::rc::Rc;
    with_build_context(|build| {
        for nested_clip in [false, true] {
            let mut scope = DynChildren::build(build).unwrap();
            scope.width(px(50.)).height(px(40.)).clip_children(true);
            scope.foreground_scope(true);
            let raised = Rc::new(Cell::new(None));
            let leaf_id = raised.clone();
            scope
                .handle()
                .push_with::<DynChildren, _>(move |wrapper, _| {
                    wrapper
                        .position(absolute())
                        .width(px(40.))
                        .height(px(40.))
                        .clip_children(nested_clip);
                    wrapper
                        .handle()
                        .push_with::<Rect, _>(move |leaf, ctx| {
                            leaf_id.set(Some(leaf.id()));
                            leaf.position(absolute())
                                .inset_left(px(12.))
                                .inset_top(px(10.))
                                .width(px(20.))
                                .height(px(20.))
                                .color(Color::rgb(255, 0, 0))
                                .scoped_foreground(true);
                            leaf.on_activated(ctx, |_| Ok(()));
                            Ok(())
                        })
                        .map_err(anyhow::Error::from)?;
                    Ok(())
                })
                .unwrap();
            let peer = Rc::new(Cell::new(None));
            let peer_id = peer.clone();
            scope
                .handle()
                .push_with::<Rect, _>(move |leaf, ctx| {
                    peer_id.set(Some(leaf.id()));
                    leaf.position(absolute())
                        .inset_left(px(20.))
                        .width(px(40.))
                        .height(px(40.))
                        .color(Color::rgb(0, 0, 255));
                    leaf.on_activated(ctx, |_| Ok(()));
                    Ok(())
                })
                .unwrap();
            settled_semantic_snapshot(scope.as_mut(), build, (240., 120.)).unwrap();
            settled_semantic_snapshot(scope.as_mut(), build, (240., 120.)).unwrap();
            let mut frames = Frames::new(gpu, 1.);
            for retained in [false, true] {
                let mut recorder = RetainedFrameRecorder::new((240, 120), 1.);
                let canvas =
                    frames.record_with(window, build, retained.then_some(&mut recorder), |ctx| {
                        ctx.render_widget_tree(scope.as_mut())
                    });
                let shot = if retained {
                    let mut scene = RetainedUiScene::new(canvas.surface()).unwrap();
                    scene.apply(recorder.finish(canvas).unwrap()).unwrap();
                    frames.capture(gpu, Scene::Retained(scene.scene()))
                } else {
                    frames.capture(gpu, Scene::Immediate(&canvas))
                };
                let pixel = |x: usize, y: usize| &shot.rgba8()[((y * 240 + x) * 4)..][..4];
                assert_eq!(pixel(16, 15), [255, 0, 0, 255]);
                assert_eq!(
                    pixel(25, 15),
                    if nested_clip {
                        [0, 0, 255, 255]
                    } else {
                        [255, 0, 0, 255]
                    }
                );
                assert_eq!(pixel(55, 15)[3], 0);
                let mut hit = BoxHitTestResult::new();
                assert!(scope.hit_test(&mut hit, (25., 15.), None).unwrap());
                assert_eq!(
                    hit.entries()[0].target,
                    if nested_clip {
                        peer.get().unwrap()
                    } else {
                        raised.get().unwrap()
                    }
                );
            }
        }
    });
}

fn presentation(view: &mut Fixture, presentation: Affine) {
    for base in [
        view.group.get_base_mut(),
        view.label.get_base_mut(),
        view.symbol.get_base_mut(),
        view.line.get_base_mut(),
        view.surface.get_base_mut(),
    ] {
        base.set_ancestor_presentation(presentation, false);
    }
}

fn assert_exact_rect(
    actual: (f32, f32, f32, f32),
    rest: (f32, f32, f32, f32),
    presentation: Affine,
) {
    let (x, y, w, h) = rest;
    let expected = presentation.transform_rect_bbox(peniko::kurbo::Rect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + w),
        f64::from(y + h),
    ));
    for (actual, expected) in [actual.0, actual.1, actual.2, actual.3].into_iter().zip([
        expected.x0,
        expected.y0,
        expected.width(),
        expected.height(),
    ]) {
        assert!(
            (f64::from(actual) - expected).abs() < 1e-4,
            "text editing geometry must retain exact presentation"
        );
    }
}

fn assert_ink(
    expected: &Screenshot,
    actual: &Screenshot,
    dpi: f32,
    presentation: Affine,
    path: &str,
) {
    let changed = expected
        .rgba8()
        .iter()
        .zip(actual.rgba8())
        .filter(|(a, b)| a.abs_diff(**b) > 2)
        .count();
    assert_eq!(
        changed, 0,
        "DPI {dpi} presentation {presentation:?} changed {path} fitted native ink"
    );
}

struct Frames {
    dpi: f32,
    physical: (u32, u32),
    renderer: FrameRenderer,
    fonts: tileink::TextFontSystem,
    text: tileink::TextContext,
    swash: cosmic_text::SwashCache,
    retained: RetainedUiScene,
    layout_batch: crate::rendering::FractionalLayoutBatch,
}
impl Frames {
    fn new(gpu: &mut Gpu, dpi: f32) -> Self {
        let surface = tileink::CanvasSurface::from_logical((240, 120), dpi).unwrap();
        let physical = surface.physical_size();
        Self {
            dpi,
            physical,
            renderer: gpu.create_renderer(physical).unwrap(),
            fonts: tileink::TextFontSystem::new(),
            text: tileink::TextContext::new(),
            swash: cosmic_text::SwashCache::new(),
            retained: RetainedUiScene::new(surface).unwrap(),
            layout_batch: Default::default(),
        }
    }
    fn record(
        &mut self,
        window: &PlatformWindow,
        build: &mut BuildContext<'_>,
        view: &mut Fixture,
        reference: Option<(Affine, Affine)>,
        recorder: Option<&mut RetainedFrameRecorder>,
    ) -> tileink::Canvas {
        self.record_with(window, build, recorder, |ctx| {
            scopes::verify(ctx, view.root.as_mut());
            if let Some((resting, current)) = reference {
                ctx.with_pixel_snap_reference_between(resting, current, |ctx| {
                    ctx.render_widget_tree(view)
                })
                .unwrap()
            } else {
                ctx.render_widget_tree(view)
            }
        })
    }
    fn record_with(
        &mut self,
        window: &PlatformWindow,
        build: &mut BuildContext<'_>,
        recorder: Option<&mut RetainedFrameRecorder>,
        draw: impl FnOnce(&mut RenderCtx<'_>) -> Recording,
    ) -> tileink::Canvas {
        let mut canvas = tileink::Canvas::new(240, 120, self.dpi);
        let redraw = Cell::new(false);
        let mut ctx = RenderCtx {
            declared_clip_anchor: None,
            text_glyph_fill: None,
            pixel_snap_allowed: true,
            pixel_snap_reference: None,
            window,
            font_system: build.font_system,
            swash_cache: &mut self.swash,
            text_context: &mut self.text,
            show_caret: false,
            window_focused: true,
            window_size: (240., 120.),
            target_canvas: &mut canvas,
            renderer: &mut self.renderer,
            fresh_renderer_resources: false,
            redraw_signal: &redraw,
            retained_frame: recorder,
            deferred_layout: None,
            layout_paint_context: Some(crate::core::layout_paint::LayoutPaintContext {
                batch: &mut self.layout_batch,
                tree: build.tree,
                flags: &build.scene.flags,
            }),
            foreground: None,
            foreground_frame: None,
            drag_preview_source: None,
            portal_owners_present: false,
            rendering_drag_preview: false,
            drag_preview_companion_transform: Affine::IDENTITY,
        };
        let recording = draw(&mut ctx);
        let recording = ctx.finish_layout_paint(recording);
        assert!(matches!(recording, Recording::Continue(())));
        assert!(
            ctx.pixel_snap_reference.is_none(),
            "reference must not leak into following siblings"
        );
        canvas
    }
    fn capture(&mut self, gpu: &mut Gpu, scene: Scene<'_>) -> Screenshot {
        let target = gpu.capture_target(self.physical).unwrap();
        let submission = self
            .renderer
            .render(scene, &mut self.fonts, &mut self.text, target.target())
            .unwrap();
        gpu.read_capture(
            target,
            ScreenshotRegion::new(0, 0, self.physical.0, self.physical.1),
            submission,
        )
        .unwrap()
        .finish()
        .unwrap()
    }
}
