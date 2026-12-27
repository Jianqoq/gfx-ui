use super::*;
use crate::{
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    motion::{Ease, Layout, tween},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[crate::macros::component(hierarchy:root {clip {panel} cover})]
struct Fixture {
    #[child]
    root: Rect,
    #[child]
    #[clip]
    clip: Rect,
    #[child]
    #[portal]
    panel: Motion<Rect>,
    #[child]
    cover: Rect,
}

#[test]
fn while_in_view_uses_the_portals_independent_clip_domain() {
    use crate::motion::visual;
    with_build_context(|ctx| {
        let mut f = Fixture::build(ctx).unwrap();
        f.root.width(px(300.0)).height(px(200.0));
        f.clip.position(absolute()).width(px(20.0)).height(px(20.0));
        f.panel
            .position(absolute())
            .inset_left(px(80.0))
            .width(px(20.0))
            .height(px(20.0));
        f.panel
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().opacity(0.25))
                    .animate(visual().opacity(0.25))
                    .while_in_view(visual().opacity(1.0))
                    .transition(tween(0.0)),
            )
            .unwrap();
        let controller = f.panel.controller();
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(controller.current(Property::Opacity).unwrap(), 1.0);
        f.panel.inset_left(px(330.0));
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(controller.current(Property::Opacity).unwrap(), 0.25);
    });
}
#[test]
fn portal_projection_escapes_clips_and_agrees_with_hit_testing_after_ancestor_movement() {
    with_build_context(|ctx| {
        let mut f = Fixture::build(ctx).unwrap();
        f.root.width(px(300.0)).height(px(200.0));
        f.clip.position(absolute()).width(px(20.0)).height(px(20.0));
        f.panel
            .position(absolute())
            .inset_left(px(80.0))
            .width(px(20.0))
            .height(px(20.0));
        f.cover
            .position(absolute())
            .inset_left(px(80.0))
            .width(px(100.0))
            .height(px(20.0));
        f.panel
            .configure_motion(
                ctx,
                MotionProps::new()
                    .layout(Layout::PositionAndSize)
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        f.panel.inset_left(px(120.0)).width(px(40.0));
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        ctx.motion_manager.pause_all();
        ctx.motion_manager
            .seek_component_animations(&f.panel.id(), std::time::Duration::from_millis(50))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        let before = f.panel.get_base().world_bounds();
        assert!((before.x0 - 100.0).abs() < 1e-8);
        let mut hit = BoxHitTestResult::new();
        f.hit_test_tree(&mut hit, (110.0, 10.0), None).unwrap();
        assert_eq!(hit.entries().first().unwrap().target, f.panel.id());
        f.clip.translate(Affine::translate((-30.0, 0.0)));
        settled_semantic_snapshot(f.as_mut(), ctx, (300.0, 200.0)).unwrap();
        let after = f.panel.get_base().world_bounds();
        assert!((after.x0 - (before.x0 - 30.0)).abs() < 1e-8);
    });
}
