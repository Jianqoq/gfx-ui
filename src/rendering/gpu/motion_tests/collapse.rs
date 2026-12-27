//! Finite collapse affects presentation only and removes/restores real retained paint.
use super::*;
use peniko::kurbo::Affine;

#[component(hierarchy: root { body })]
struct Collapsing {
    #[child]
    root: Rect,
    #[child]
    body: Motion<Content>,
}
#[component(hierarchy: root { child })]
struct Content {
    #[child]
    root: Rect,
    #[child]
    child: Rect,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = Collapsing::build(build).unwrap();
        fixture
            .root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        fixture
            .body
            .position(absolute())
            .inset_left(px(40.0))
            .inset_top(px(20.0))
            .width(px(80.0))
            .height(px(40.0));
        fixture.body.view.root.color(Color::RED);
        fixture
            .body
            .view
            .child
            .width(px(20.0))
            .height(px(15.0))
            .color(Color::BLUE)
            .translate(Affine::rotate(0.73));
        for dpi in [1.0, 1.25, 2.0] {
            fixture
                .body
                .configure_motion(
                    build,
                    MotionProps::new()
                        .initial(visual().scale_x(1.0).rotate(31.0))
                        .animate(visual().scale_x(-1.0).rotate(31.0))
                        .transition(tween(100.0).easing(Ease::Linear)),
                )
                .unwrap();
            fixture.body.controller().pause().unwrap();
            let mut frames = Frames::new(gpu, dpi);
            for time in [0.0, 25.0, 50.0, 75.0, 100.0] {
                fixture.body.controller().seek(time).unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(fixture.as_mut())
                });
                let painted = image
                    .rgba8()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] > 10 || pixel[2] > 10);
                assert_eq!(
                    painted,
                    time != 50.0,
                    "collapsed paint at {time}ms / {dpi}x"
                );
            }
            fixture
                .body
                .configure_motion(
                    build,
                    MotionProps::new().animate(visual().scale_x(1.0).rotate(0.0)),
                )
                .unwrap();
            fixture.body.controller().complete().unwrap();
            build.motion_manager.update_animations().unwrap();
            for collapsed in [true, false] {
                fixture.body.view.root.translate(if collapsed {
                    Affine::scale_non_uniform(0.0, 1.0)
                } else {
                    Affine::IDENTITY
                });
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(fixture.as_mut())
                });
                assert!(
                    image
                        .rgba8()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel[2] > 10),
                    "ordinary local collapse must preserve overflow-visible child paint"
                );
                assert_eq!(
                    image
                        .rgba8()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel[0] > 10),
                    !collapsed
                );
            }
        }
    });
}
