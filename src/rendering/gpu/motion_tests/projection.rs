//! Projected corners, descendant clips and hard CSS shadows keep their authored screen units.
use super::*;
use crate::{
    motion::Layout,
    props::{BorderRadius, RectShadow},
};
#[component(hierarchy:root {body {content}})]
struct ProjectionFixture {
    #[child]
    root: Rect,
    #[child]
    #[clip]
    #[opacity]
    body: Motion<Rect>,
    #[child]
    content: Rect,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut view = ProjectionFixture::build(build).unwrap();
        view.root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        view.body
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(60.0))
            .height(px(30.0));
        view.body
            .view
            .opacity(0.5)
            .color(Color::RED)
            .border_radius(BorderRadius::all(10.0))
            .shadow(RectShadow::new(12.0, 0.0, 0.0).outer(), Color::WHITE);
        view.content
            .position(absolute())
            .width(px(150.0))
            .height(px(100.0))
            .color(Color::BLUE);
        view.body
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(gfx_motion::variants::visual().opacity(0.5))
                    .layout(Layout::PositionAndSize)
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
        view.body.width(px(100.0)).height(px(45.0));
        settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
        build.motion_manager.pause_all();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for elapsed in [0, 25, 50, 75, 100] {
                build
                    .motion_manager
                    .seek_component_animations(&view.body.id(), Duration::from_millis(elapsed))
                    .unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
                let p = elapsed as f64 / 100.0;
                let right = 70.0 + 40.0 * p;
                let middle = 25.0 + 7.5 * p;
                assert!((view.body.get_base().world_bounds().x1 - right).abs() < 1e-8);
                assert!(!view.body.contains_point((12.0, 12.0)).unwrap());
                assert!(view.body.contains_point((20.0, 12.0)).unwrap());
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(view.as_mut())
                });
                let pixel = |x: f64, y: f64| {
                    let i = (((y * f64::from(dpi)) as u32 * frames.size.0
                        + (x * f64::from(dpi)) as u32)
                        * 4) as usize;
                    &image.rgba8()[i..i + 4]
                };
                assert_eq!(
                    pixel(11.0, 11.0),
                    &[0, 0, 0, 255],
                    "rounded clip at {elapsed} dpi {dpi}"
                );
                assert_eq!(pixel(20.0, 12.0), &[0, 0, 64, 255]);
                assert_eq!(
                    pixel(right + 8.0, middle),
                    &[64, 64, 64, 255],
                    "shadow offset at {elapsed} dpi {dpi}"
                );
                assert_eq!(
                    pixel(right + 15.0, middle),
                    &[0, 0, 0, 255],
                    "shadow extent at {elapsed} dpi {dpi}"
                );
            }
        }
        view.drop_widget(build).unwrap();
        assert!(!build.motion_manager.has_running_animations());
    });
}
