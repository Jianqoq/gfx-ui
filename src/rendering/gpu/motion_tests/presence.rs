//! Retained exiting subtrees keep painting while disappearing from real hit/semantic traversal.
use super::*;
use crate::motion::{AnimatePresence, PresenceChild};

#[component(hierarchy:root {body})]
struct PresenceFixture {
    #[child]
    root: Rect,
    #[child]
    body: AnimatePresence<u32>,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    for dpi in [1.0, 1.25, 2.0] {
        with_build_context(|build| {
            let mut fixture = PresenceFixture::build(build).unwrap();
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
                .width(px(140.0))
                .height(px(60.0));
            fixture
                .body
                .reconcile([(
                    1,
                    PresenceChild::new::<Rect>(|widget, ctx| {
                        widget
                            .view
                            .width(px(40.0))
                            .height(px(20.0))
                            .color(Color::RED)
                            .automation_id("exiting");
                        widget.on_clicked(ctx, crate::input::MouseButton::Left, |_| Ok(()));
                        widget.configure_motion(
                            ctx,
                            MotionProps::new()
                                .animate(visual().x(0.0).opacity(1.0))
                                .exit(visual().x(40.0).opacity(0.0))
                                .transition(tween(100.0).easing(Ease::Linear)),
                        )?;
                        Ok(())
                    }),
                )])
                .unwrap();
            for _ in 0..3 {
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
            }
            let child = fixture.body.element(&1).unwrap();
            fixture.body.reconcile([]).unwrap();
            settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
            build.motion_manager.pause_all();
            let mut frames = Frames::new(gpu, dpi);
            for elapsed in [0, 25, 50, 75, 100] {
                build
                    .motion_manager
                    .seek_component_animations(&child, Duration::from_millis(elapsed))
                    .unwrap();
                build.motion_manager.update_animations().unwrap();
                let semantics =
                    settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                assert!(
                    semantics
                        .nodes
                        .iter()
                        .all(|node| node.automation_id.as_deref() != Some("exiting"))
                );
                let left = 10.0 + 40.0 * elapsed as f64 / 100.0;
                let mut hit = crate::hit_test::result::BoxHitTestResult::default();
                fixture
                    .hit_test(&mut hit, ((left + 20.0) as f32, 20.0), None)
                    .unwrap();
                assert!(hit.entries().iter().all(|entry| entry.target != child));
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(fixture.as_mut())
                });
                let x = ((left + 20.0) * f64::from(dpi)) as usize;
                let y = (20.0 * dpi) as usize;
                let pixel = &image.rgba8()[(y * frames.size.0 as usize + x) * 4..][..4];
                assert!(
                    (f64::from(pixel[0]) - 255.0 * (1.0 - elapsed as f64 / 100.0)).abs() <= 1.0,
                    "Presence at {elapsed}ms, dpi {dpi}: {pixel:?}"
                );
                assert_eq!(&pixel[1..], &[0, 0, 255]);
            }
            for _ in 0..3 {
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
            }
            assert!(fixture.body.is_empty());
            assert!(!build.tree.has_node(child));
            assert!(!build.motion_manager.has_running_animations());
            fixture.drop_widget(build).unwrap();
        });
    }
}
