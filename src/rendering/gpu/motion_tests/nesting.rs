use super::*;

#[component(hierarchy:root {body})]
struct Nested {
    #[child]
    root: Rect,
    #[child]
    body: Motion<Motion<Rect>>,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Nested::build(build).unwrap();
        fixture
            .root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        fixture
            .body
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(40.0))
            .height(px(20.0));
        fixture.body.view.view.color(Color::RED);
        let transition = tween(100.0).easing(Ease::Linear);
        fixture
            .body
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(visual().opacity(1.0))
                    .animate(visual().x(10.0).opacity(0.5))
                    .transition(transition),
            )
            .unwrap();
        fixture
            .body
            .view
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(visual().opacity(0.8))
                    .animate(visual().x(20.0).opacity(0.4))
                    .transition(transition),
            )
            .unwrap();
        fixture.body.controller().pause().unwrap();
        fixture.body.view.controller().pause().unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for elapsed in [0, 50, 100] {
                build
                    .motion_manager
                    .seek_component_animations(&fixture.body.id(), Duration::from_millis(elapsed))
                    .unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                let p = elapsed as f64 / 100.0;
                let x = 30.0 + 30.0 * p;
                assert!(fixture.body.contains_point((x as f32, 20.0)).unwrap());
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(fixture.as_mut())
                });
                let index = (((20.0 * dpi) as u32 * frames.size.0 + (x * f64::from(dpi)) as u32)
                    * 4) as usize;
                let pixel = &image.rgba8()[index..index + 4];
                let expected = 255.0 * (1.0 - 0.5 * p) * (0.8 - 0.4 * p);
                assert!(
                    (f64::from(pixel[0]) - expected).abs() <= 2.0,
                    "nested Motion opacity at {elapsed}ms dpi {dpi}: {pixel:?}"
                );
                assert_eq!(&pixel[1..], &[0, 0, 255]);
            }
        }
        fixture.drop_widget(build).unwrap();
        assert!(!build.motion_manager.has_running_animations());
    });
}
