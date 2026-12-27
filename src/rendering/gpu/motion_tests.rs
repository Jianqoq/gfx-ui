//! Native GPU readback and native hit geometry across sampled Motion frames.
use super::{
    Gpu,
    renderer::{FrameRenderer, Scene},
};
use crate::{
    Color,
    build::{BuildContext, Widget},
    core::RenderCtx,
    elements::Rect,
    layout::StyleExt,
    macros::component,
    motion::{Ease, Motion, MotionProps, tween, visual},
    prelude::*,
    rendering::{
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
        screenshot::{Screenshot, ScreenshotRegion},
    },
    testing::{settled_semantic_snapshot, with_build_context},
    window::platform_window::PlatformWindow,
};
use std::{cell::Cell, time::Duration};
mod blur;
mod collapse;
mod nesting;
mod overflow;
mod presence;
mod projection;
mod sequence;
mod shared;
mod svg;

#[component(hierarchy:root {body})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    body: Motion<Rect>,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    verify_samples(gpu, window);
    overflow::verify(gpu, window);
    overflow::verify_dynamic_group(gpu, window);
    presence::verify(gpu, window);
    sequence::verify(gpu, window);
    collapse::verify(gpu, window);
    nesting::verify(gpu, window);
    shared::verify(gpu, window);
    svg::verify(gpu, window);
    blur::verify(gpu, window);
    projection::verify(gpu, window);
}
fn verify_samples(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Fixture::build(build).unwrap();
        fixture
            .root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        fixture
            .body
            .view
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(40.0))
            .height(px(20.0))
            .color(Color::RED);
        fixture
            .body
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(visual().x(0.0).opacity(1.0))
                    .animate(visual().x(40.0).opacity(0.5))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        fixture.body.controller().pause().unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            let size = frames.size;
            for (preview, elapsed) in [0, 1, 2]
                .into_iter()
                .flat_map(|preview| [0, 25, 50, 75, 100].map(|ms| (preview, ms)))
            {
                build
                    .motion_manager
                    .seek_component_animations(&fixture.body.id(), Duration::from_millis(elapsed))
                    .unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                let progress = elapsed as f64 / 100.0;
                let left = 10.0 + 40.0 * progress;
                assert!(
                    fixture
                        .body
                        .contains_point(((left + 20.0) as f32, 20.0))
                        .unwrap()
                );
                assert!(
                    !fixture
                        .body
                        .contains_point(((left - 5.0) as f32, 20.0))
                        .unwrap()
                );
                let image = frames.capture(
                    gpu,
                    window,
                    build,
                    (preview != 0).then_some(fixture.body.id()),
                    |ctx| record(ctx, fixture.as_mut(), preview == 2),
                );
                let x = ((left + 20.0) * f64::from(dpi)) as usize;
                let y = (20.0 * dpi) as usize;
                let pixel = &image.rgba8()[(y * size.0 as usize + x) * 4..][..4];
                let expected = 255.0 * (1.0 - 0.5 * progress);
                assert!(
                    (f64::from(pixel[0]) - expected).abs() <= 1.0,
                    "Motion opacity at {elapsed}ms dpi {dpi}, preview {preview}: {pixel:?}"
                );
                assert_eq!(&pixel[1..], &[0, 0, 255]);
            }
        }
        fixture.drop_widget(build).unwrap();
        assert!(!build.motion_manager.has_running_animations());
    });
}

struct Frames {
    dpi: f32,
    size: (u32, u32),
    renderer: FrameRenderer,
    reference_renderer: FrameRenderer,
    fonts: tileink::TextFontSystem,
    text: tileink::TextContext,
    swash: cosmic_text::SwashCache,
    retained: RetainedUiScene,
}
impl Frames {
    fn new(gpu: &mut Gpu, dpi: f32) -> Self {
        let size = ((160.0 * dpi) as u32, (80.0 * dpi) as u32);
        Self {
            dpi,
            size,
            renderer: gpu.create_renderer(size).unwrap(),
            reference_renderer: gpu.create_renderer(size).unwrap(),
            fonts: tileink::TextFontSystem::new(),
            text: tileink::TextContext::new(),
            swash: cosmic_text::SwashCache::new(),
            retained: RetainedUiScene::new(
                tileink::CanvasSurface::from_logical((160, 80), dpi).unwrap(),
            )
            .unwrap(),
        }
    }
    fn capture(
        &mut self,
        gpu: &mut Gpu,
        window: &PlatformWindow,
        build: &mut BuildContext<'_>,
        preview: Option<crate::ids::ElementId>,
        mut record: impl FnMut(&mut RenderCtx<'_>) -> crate::build::Recording,
    ) -> Screenshot {
        let mut canvas = tileink::Canvas::new(160, 80, self.dpi);
        let mut reference_canvas = tileink::Canvas::new(160, 80, self.dpi);
        let mut recorder = RetainedFrameRecorder::new((160, 80), self.dpi);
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
            window_size: (160.0, 80.0),
            target_canvas: &mut canvas,
            renderer: &mut self.renderer,
            fresh_renderer_resources: false,
            redraw_signal: &redraw,
            retained_frame: Some(&mut recorder),
            deferred_layout: None,
            layout_paint_context: None,
            foreground: None,
            foreground_frame: None,
            drag_preview_source: preview,
            portal_owners_present: false,
            rendering_drag_preview: false,
            drag_preview_companion_transform: peniko::kurbo::Affine::IDENTITY,
        };
        assert!(matches!(
            record(&mut ctx),
            crate::build::Recording::Continue(())
        ));
        ctx.target_canvas = &mut reference_canvas;
        ctx.retained_frame = None;
        ctx.rendering_drag_preview = false;
        assert!(matches!(
            record(&mut ctx),
            crate::build::Recording::Continue(())
        ));
        self.retained
            .apply(recorder.finish(canvas).unwrap())
            .unwrap();
        let target = gpu.capture_target(self.size).unwrap();
        let submission = self
            .renderer
            .render(
                Scene::Retained(self.retained.scene()),
                &mut self.fonts,
                &mut self.text,
                target.target(),
            )
            .unwrap();
        let image = gpu
            .read_capture(
                target,
                ScreenshotRegion::new(0, 0, self.size.0, self.size.1),
                submission,
            )
            .unwrap()
            .finish()
            .unwrap();
        let target = gpu.capture_target(self.size).unwrap();
        let submission = self
            .reference_renderer
            .render(
                Scene::Immediate(&reference_canvas),
                &mut self.fonts,
                &mut self.text,
                target.target(),
            )
            .unwrap();
        let reference = gpu
            .read_capture(
                target,
                ScreenshotRegion::new(0, 0, self.size.0, self.size.1),
                submission,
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
            "Motion retained/immediate mismatch at dpi {}",
            self.dpi
        );
        image
    }
}

// The wrapper can also be the window root. Generated parent traversal handles its
// own preview roots; direct root traversal must preserve the wrapper's opacity too.
fn record(ctx: &mut RenderCtx<'_>, fixture: &mut Fixture, root: bool) -> crate::build::Recording {
    if root {
        ctx.render_widget(fixture.root.as_mut())?;
        ctx.render_widget_tree(fixture.body.as_mut())
    } else {
        ctx.render_widget_tree(fixture)
    }
}
