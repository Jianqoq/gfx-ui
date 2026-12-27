//! Gaussian foreground blur includes paint outside the animated root's layout box.
use super::*;
#[component(hierarchy:root {body {content}})]
struct BlurFixture {
    #[child]
    root: Rect,
    #[child]
    body: Motion<Rect>,
    #[child]
    content: Rect,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut f = BlurFixture::build(build).unwrap();
        f.root.width(px(160.0)).height(px(80.0)).color(Color::BLACK);
        f.body
            .position(absolute())
            .inset_left(px(20.0))
            .inset_top(px(20.0))
            .width(px(4.0))
            .height(px(4.0));
        f.content
            .position(absolute())
            .width(px(60.0))
            .height(px(40.0))
            .color(Color::RED);
        f.body
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(visual().blur(0.0).opacity(1.0))
                    .animate(visual().blur(4.0).opacity(0.5))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        f.body.controller().pause().unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for time in [0, 25, 50, 100, 75, 0, 100] {
                f.body.controller().seek(f64::from(time)).unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(f.as_mut(), build, (160.0, 80.0)).unwrap();
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(f.as_mut())
                });
                let pixel = |x: f32, y: f32| {
                    let index =
                        (((y * dpi) as u32 * frames.size.0 + (x * dpi) as u32) * 4) as usize;
                    &image.rgba8()[index..index + 4]
                };
                let center = pixel(50.0, 40.0);
                let alpha = 1.0 - f64::from(time) / 200.0;
                assert!(
                    (f64::from(center[0]) - 255.0 * alpha).abs() <= 2.0,
                    "blur overflow center time={time}, dpi={dpi}: {center:?}"
                );
                let edge = pixel(19.0, 40.0);
                if time == 0 {
                    assert_eq!(edge, &[0, 0, 0, 255]);
                } else {
                    assert!(
                        edge[0] > 0 && edge[0] < center[0],
                        "foreground halo: {edge:?}"
                    );
                }
                assert_eq!(pixel(100.0, 40.0), &[0, 0, 0, 255]);
            }
        }
        f.drop_widget(build).unwrap();
        assert!(!build.motion_manager.has_running_animations());
    });
}
