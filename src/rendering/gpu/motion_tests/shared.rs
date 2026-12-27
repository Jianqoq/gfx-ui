use super::*;

#[component(hierarchy:root {a b})]
struct Shared {
    #[child]
    root: Rect,
    #[child]
    a: Motion<Rect>,
    #[child]
    b: Motion<Rect>,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut view = Shared::build(build).unwrap();
        view.root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        view.a
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(40.0))
            .height(px(20.0));
        view.b
            .position(absolute())
            .inset_left(px(90.0))
            .inset_top(px(10.0))
            .width(px(60.0))
            .height(px(20.0));
        view.a.view.color(Color::RED);
        view.b.view.color(Color::BLUE);
        let props = || {
            MotionProps::new()
                .layout_id("selection")
                .transition(tween(100.0).easing(Ease::Linear))
        };
        view.a.configure_motion(build, props()).unwrap();
        settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
        view.b.configure_motion(build, props()).unwrap();
        settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
        build.motion_manager.pause_all();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for elapsed in [0, 25, 50, 75, 100] {
                build
                    .motion_manager
                    .seek_component_animations(&view.b.id(), Duration::from_millis(elapsed))
                    .unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
                let p = elapsed as f64 / 100.0;
                let left = 10.0 + 80.0 * p;
                let width = 40.0 + 20.0 * p;
                let x = left + width / 2.0;
                for bounds in [
                    view.a.get_base().world_bounds(),
                    view.b.get_base().world_bounds(),
                ] {
                    assert!((bounds.x0 - left).abs() < 1e-8);
                    assert!((bounds.width() - width).abs() < 1e-8);
                }
                assert!(!view.a.contains_point((x as f32, 20.0)).unwrap());
                assert!(view.b.contains_point((x as f32, 20.0)).unwrap());
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(view.as_mut())
                });
                let index = (((20.0 * dpi) as u32 * frames.size.0 + (x * f64::from(dpi)) as u32)
                    * 4) as usize;
                let pixel = &image.rgba8()[index..index + 4];
                let alpha = gfx_motion::layout::Crossfade::sample(1.0, 1.0, p).unwrap();
                let expected = [
                    255.0 * alpha.follow * (1.0 - alpha.lead),
                    0.0,
                    255.0 * alpha.lead,
                ];
                for (&actual, expected) in pixel[..3].iter().zip(expected) {
                    assert!(
                        (f64::from(actual) - expected).abs() <= 2.0,
                        "shared layout at {elapsed}ms dpi {dpi}: {pixel:?}"
                    );
                }
                assert_eq!(pixel[3], 255);
            }
        }
        view.drop_widget(build).unwrap();
        assert!(!build.motion_manager.has_running_animations());
    });
}
