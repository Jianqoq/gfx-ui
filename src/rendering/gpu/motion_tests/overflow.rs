//! Composited alpha must fade overflowing, overlapping children once without changing layout.
use super::*;

#[component(hierarchy:root {lower upper})]
struct Content {
    #[child]
    #[opacity]
    root: Rect,
    #[child]
    lower: Rect,
    #[child]
    upper: Rect,
}
#[component(hierarchy:root {body})]
struct OverflowFixture {
    #[child]
    root: Rect,
    #[child]
    body: Motion<Content>,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = OverflowFixture::build(build).unwrap();
        fixture
            .root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        fixture
            .body
            .view
            .root
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(4.0))
            .height(px(4.0))
            .color(Color::TRANSPARENT)
            .opacity(0.5);
        fixture
            .body
            .view
            .lower
            .position(absolute())
            .inset_left(px(0.0))
            .inset_top(px(0.0))
            .width(px(40.0))
            .height(px(40.0))
            .color(Color::BLUE);
        fixture
            .body
            .view
            .upper
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(30.0))
            .height(px(30.0))
            .color(Color::RED);
        fixture
            .body
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(visual().opacity(1.0))
                    .animate(visual().opacity(0.5))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        fixture.body.controller().pause().unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for time in [0, 25, 50, 75, 100] {
                fixture.body.controller().seek(f64::from(time)).unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                let bounds = fixture.body.get_base().world_bounds();
                assert_eq!((bounds.width(), bounds.height()), (4.0, 4.0));
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(fixture.as_mut())
                });
                let alpha = 0.5 * (1.0 - 0.5 * f64::from(time) / 100.0);
                for (position, channel) in [((30.0, 30.0), 0), ((15.0, 30.0), 2)] {
                    let x = (position.0 * dpi) as usize;
                    let y = (position.1 * dpi) as usize;
                    let pixel = &image.rgba8()[(y * frames.size.0 as usize + x) * 4..][..4];
                    assert!(
                        (f64::from(pixel[channel]) - 255.0 * alpha).abs() <= 1.0,
                        "overflow group at {time}ms, dpi {dpi}: {pixel:?}"
                    );
                    assert_eq!(pixel[1], 0);
                    assert_eq!(
                        pixel[if channel == 0 { 2 } else { 0 }],
                        0,
                        "subtree opacity must composite overlap before applying alpha"
                    );
                    assert_eq!(pixel[3], 255);
                }
            }
        }
        fixture.drop_widget(build).unwrap();
        assert!(!build.motion_manager.has_running_animations());
    });
}
