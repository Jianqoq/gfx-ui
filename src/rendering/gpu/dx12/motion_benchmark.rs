//! Reproducible real-widget frame distributions; explicit opt-in keeps normal tests deterministic.
use crate::{
    build::Widget,
    core::RenderCtx,
    elements::Rect,
    layout::StyleExt,
    motion::{AnimationType, Ease, Layout, Motion, MotionController, MotionProps, tween, visual},
    prelude::*,
    rendering::{
        gpu::renderer::Scene,
        retained_frame::{RetainedFrameRecorder, RetainedUiScene},
    },
    scene::finalize::finalize_root_scene,
    testing::{settled_semantic_snapshot, with_build_context},
    var::StateCell,
};
use std::{cell::Cell, time::Instant};
mod timer;
macro_rules! tiles {
    ($($name:ident),*)=> {
        #[crate::macros::component(hierarchy:root {$($name)*})]
        struct Fixture {#[child] root:Rect,$(#[child] $name:Motion<Rect>,)*}
        impl Fixture {fn each(&mut self,mut visit:impl FnMut(&mut Motion<Rect>,usize)) {let mut index=0;$(visit(&mut self.$name,index);index+=1;)*assert_eq!(index,64);}}
    }
}
tiles!(
    t0, t1, t2, t3, t4, t5, t6, t7, t8, t9, t10, t11, t12, t13, t14, t15, t16, t17, t18, t19, t20,
    t21, t22, t23, t24, t25, t26, t27, t28, t29, t30, t31, t32, t33, t34, t35, t36, t37, t38, t39,
    t40, t41, t42, t43, t44, t45, t46, t47, t48, t49, t50, t51, t52, t53, t54, t55, t56, t57, t58,
    t59, t60, t61, t62, t63
);
fn ms(time: Instant) -> f64 {
    time.elapsed().as_secs_f64() * 1000.0
}
fn distribution(values: &[f64]) -> serde_json::Value {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let p = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    serde_json::json!({"min":sorted[0],"p50":p(0.5),"p95":p(0.95),"p99":p(0.99),"max":sorted[sorted.len()-1]})
}
#[test]
#[ignore = "explicit real-window profiling; set GFX_MOTION_BENCH_OUTPUT"]
fn motion_frame_distributions() {
    let output = std::env::var_os("GFX_MOTION_BENCH_OUTPUT").expect("profile output path");
    let (_events, mut gpu) = super::tests::test_gpu();
    let window = gpu.backend.window.clone();
    window.show().unwrap();
    window.request_inner_size((800, 480)).unwrap();
    gpu.resize((800, 480)).unwrap();
    gpu.begin_configuration().unwrap();
    gpu.finish_configuration().unwrap();
    let mut timer = timer::Timer::new(&gpu.backend).unwrap();
    let mut workloads = Vec::new();
    for kind in ["visual", "layout_projection", "real_dimensions"] {
        with_build_context(|build| {
            let mut fixture = Fixture::build(build).unwrap();
            fixture
                .root
                .width(px(800.0))
                .height(px(480.0))
                .color(crate::Color::BLACK);
            let mut positions = Vec::new();
            let mut controls = Vec::<MotionController>::new();
            fixture.each(|tile, index| {
                let left = StateCell::new(taffy::LengthPercentageAuto::length(
                    (index % 8) as f32 * 90.0 + 10.0,
                ));
                tile.position(absolute())
                    .inset_left(&left)
                    .inset_top(px((index / 8) as f32 * 52.0 + 10.0))
                    .width(px(50.0))
                    .height(px(30.0));
                tile.view.color(crate::Color::BLUE);
                let mut props = MotionProps::new().transition(tween(1000.0).easing(Ease::Linear));
                if kind == "layout_projection" {
                    props = props.layout(Layout::PositionAndSize);
                } else {
                    props = props.while_hover(if kind == "visual" {
                        visual().x(30.0).opacity(0.5)
                    } else {
                        visual().width(70.0).height(45.0)
                    });
                }
                tile.configure_motion(build, props).unwrap();
                positions.push(left);
                controls.push(tile.controller());
            });
            settled_semantic_snapshot(fixture.as_mut(), build, (800.0, 480.0)).unwrap();
            let mut renderer = gpu.create_renderer((800, 480)).unwrap();
            let mut retained = RetainedUiScene::new(
                tileink::CanvasSurface::from_logical((800, 480), 1.0).unwrap(),
            )
            .unwrap();
            let mut fonts = tileink::TextFontSystem::new();
            let mut text = tileink::TextContext::new();
            let mut swash = cosmic_text::SwashCache::new();
            let redraw = Cell::new(false);
            let mut global = rustc_hash::FxHashMap::default();
            let mut layout_global = rustc_hash::FxHashMap::default();
            let mut samples = Vec::<[f64; 7]>::new();
            let mut previous = Instant::now();
            for frame in 0..330 {
                let began = Instant::now();
                let interval = began.duration_since(previous).as_secs_f64() * 1000.0;
                previous = began;
                if frame % 90 == 0 {
                    let active = frame / 90 % 2 == 0;
                    for (index, control) in controls.iter().enumerate() {
                        if kind == "layout_projection" {
                            positions[index].set(taffy::LengthPercentageAuto::length(
                                (index % 8) as f32 * 90.0 + 10.0 + if active { 20.0 } else { 0.0 },
                            ));
                        } else {
                            control
                                .set_active(build, AnimationType::Hover, active)
                                .unwrap();
                        }
                    }
                }
                build.motion_manager.update_animations().unwrap();
                let prepare = ms(began);
                let mut layout_ms = 0.0;
                let mut finalize_ms = 0.0;
                for _ in 0..crate::frame::MAX_FRAME_STABILIZATION_ATTEMPTS {
                    let start = Instant::now();
                    build.begin_dynamic_mutation_phase().unwrap();
                    fixture.before_compute_layout(build, true).unwrap();
                    build.finish_dynamic_mutation_phase().unwrap();
                    build.compute_layout(fixture.id(), (800.0, 480.0)).unwrap();
                    layout_ms += ms(start);
                    let start = Instant::now();
                    let mut retry = false;
                    finalize_root_scene(
                        fixture.as_mut(),
                        build,
                        &mut global,
                        &mut layout_global,
                        false,
                        build.default_font,
                        &mut retry,
                    )
                    .unwrap();
                    finalize_ms += ms(start);
                    if !retry {
                        break;
                    }
                }
                let start = Instant::now();
                let mut canvas = tileink::Canvas::new(800, 480, 1.0);
                let mut recorder = RetainedFrameRecorder::new((800, 480), 1.0);
                let mut ctx = RenderCtx {
                    declared_clip_anchor: None,
                    text_glyph_fill: None,
                    pixel_snap_allowed: true,
                    pixel_snap_reference: None,
                    window: &window,
                    font_system: build.font_system,
                    swash_cache: &mut swash,
                    text_context: &mut text,
                    show_caret: false,
                    window_focused: true,
                    window_size: (800.0, 480.0),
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
                retained.apply(recorder.finish(canvas).unwrap()).unwrap();
                let record = ms(start);
                let crate::frame::FrameAttempt::Complete(acquired) = gpu.acquire().unwrap() else {
                    panic!("profile frame deferred");
                };
                timer.begin().unwrap();
                let start = Instant::now();
                let submission = renderer
                    .render(
                        Scene::Retained(retained.scene()),
                        &mut fonts,
                        &mut text,
                        acquired.target().unwrap(),
                    )
                    .unwrap();
                let submit_cpu = ms(start);
                let gpu_ms = timer.end_ms().unwrap();
                gpu.present(acquired, submission).unwrap();
                if frame >= 30 {
                    samples.push([
                        prepare,
                        layout_ms,
                        finalize_ms,
                        record,
                        submit_cpu,
                        gpu_ms,
                        interval,
                    ]);
                }
            }
            fixture.drop_widget(build).unwrap();
            build.motion_manager.update_animations().unwrap();
            assert!(!build.motion_manager.has_running_animations());
            let names = [
                "animation_cpu_ms",
                "layout_and_prepare_ms",
                "scene_finalize_ms",
                "paint_record_ms",
                "render_submit_cpu_ms",
                "gpu_render_ms",
                "cpu_frame_interval_ms",
            ];
            let metrics = names
                .into_iter()
                .enumerate()
                .map(|(index, name)| {
                    (
                        name.to_owned(),
                        distribution(
                            &samples
                                .iter()
                                .map(|sample| sample[index])
                                .collect::<Vec<_>>(),
                        ),
                    )
                })
                .collect::<serde_json::Map<_, _>>();
            workloads.push(serde_json::json!({"kind":kind,"nodes":64,"warmup_frames":30,"sample_frames":samples.len(),"metrics_ms":metrics,"samples_ms":samples}));
        });
    }
    gpu.backend.check_validation().unwrap();
    let value = serde_json::json!({"backend":"DX12","physical_gpu_luid":std::env::var("TILEINK_NATIVE_GPU").ok(),"validation":true,"viewport":[800,480],"dpi":1.0,"presentation":"native window, serial timestamp completion, CPU frame starts (not display scanout)","gpu_method":"D3D12 timestamp heap; queue gate excludes CPU command-recording gaps; render uploads and passes included; present copy excluded","workloads":workloads});
    std::fs::write(output, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}
