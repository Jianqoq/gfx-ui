//! Native regression: cached widget images survive stable/resize renderer handoffs.
use super::{Renderer, RendererFrame, RendererOptions};
use crate::{
    build::{Recording, Widget},
    elements::Rect,
    layout::StyleExt,
    prelude::px,
    rendering::{config::RenderConfig, screenshot::ScreenshotRegion},
    testing::{semantic_snapshot, with_build_context},
    utils::{
        async_executor::AsyncExecutor,
        brush::{Brush, ImageBrush},
    },
    window::{
        app_event::AppEvent, automation::AutomationChangeHub, message::MessageBusBuilder,
        platform_event_loop::NativeEventLoop, platform_window::PlatformWindow,
        surface_sizes::SurfaceSizes,
    },
};
use std::sync::Arc;

pub(crate) fn verify(window: Arc<PlatformWindow>, event_loop: &NativeEventLoop<AppEvent>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (sender, _receiver) =
        MessageBusBuilder::new().build(event_loop.create_proxy(), AutomationChangeHub::default());
    let executor = AsyncExecutor::new(runtime.handle().clone(), sender);
    with_build_context(|build| {
        let mut renderer = pollster::block_on(Renderer::new(
            window.clone(),
            SurfaceSizes::from_physical((320, 240), 1.0).unwrap(),
            RendererOptions {
                show_profile: false,
                retained: true,
                default_font: build.default_font,
                render_config: RenderConfig::default(),
            },
        ))
        .unwrap();
        let mut root = Rect::build(build).unwrap();
        let mut pixels = [237, 154, 32, 255];
        let mut image = ImageBrush::from_rgba8(1, 1, pixels.to_vec()).unwrap();
        root.width(px(32.0))
            .height(px(32.0))
            .color(Brush::Image(image.clone()));
        // Each size change uses the transition renderer; the following stable paint uses main.
        // Replace the same image slot in both modes so neither can keep obsolete pixels.
        for (step, width) in [320, 400, 400, 480, 480, 480, 320, 320]
            .into_iter()
            .enumerate()
        {
            if step == 3 || step == 5 {
                pixels = if step == 3 {
                    [31, 170, 80, 255]
                } else {
                    [49, 91, 230, 255]
                };
                image = image.replacing_rgba8(1, 1, pixels.to_vec()).unwrap();
                root.color(Brush::Image(image.clone()));
            }
            semantic_snapshot(root.as_mut(), build, (width as f32, 240.0)).unwrap();
            renderer
                .resize_viewport(SurfaceSizes::from_physical((width, 240), 1.0).unwrap())
                .unwrap();
            renderer.gpu.begin_configuration().unwrap();
            renderer.gpu.finish_configuration().unwrap();
            let mut global_pos = Default::default();
            let mut layout_global_pos = Default::default();
            let mut frame = RendererFrame {
                tree: build.tree,
                global_pos: &mut global_pos,
                layout_global_pos: &mut layout_global_pos,
                font_system: build.font_system,
                event_hooks: build.event_hooks,
                command_registry: build.command_registry,
                motion_manager: build.motion_manager,
                scene: build.scene,
                window: &window,
                caret_blink_timer: build.caret_blink_timer,
                show_caret: false,
                async_executor: &executor,
                redraw_signal: build.redraw_signal,
                screenshot_region: None,
                advance_frame_inputs: false,
                devtools: None,
            };
            assert!(matches!(
                renderer.record_scene(root.as_mut(), &mut frame),
                Recording::Continue(_)
            ));
            let target = renderer.gpu.capture_target((width, 240)).unwrap();
            let submission = renderer
                .render_tileink(frame.font_system, target.target())
                .unwrap();
            let captured = renderer
                .gpu
                .read_capture(target, ScreenshotRegion::new(0, 0, 32, 32), submission)
                .unwrap()
                .finish()
                .unwrap();
            assert_eq!(
                &captured.rgba8()[..4],
                &pixels,
                "image lost or stale at renderer handoff {step}"
            );
            // Commit the captured viewport just as successful window presentation does, without
            // relying on compositor timing to choose the next recording source.
            renderer.last_presented_viewport = renderer.surface;
        }
    });
}
