//! Test document, clip and portal foregrounds under the real GPU recording paths.
use super::*;
use crate::{
    core::foreground::ForegroundFrame,
    elements::DynChildren,
    hit_test::result::BoxHitTestResult,
    motion::{Motion, MotionProps, visual},
};
use std::rc::Rc;

#[component(hierarchy: root {
    base {badge}
    peer
    clip {clip_base {clip_badge} clip_peer}
    portal {portal_base {portal_badge} portal_peer}
    cover
    motion_base {motion_badge motion_inner_peer}
    motion_outer_peer
    promoted
})]
struct WindowForeground {
    #[child]
    root: Rect,
    #[child]
    base: Rect,
    #[child]
    badge: Rect,
    #[child]
    peer: Rect,
    #[child]
    #[clip]
    clip: Rect,
    #[child]
    clip_base: Rect,
    #[child]
    clip_badge: Rect,
    #[child]
    clip_peer: Rect,
    #[child]
    #[portal]
    portal: Rect,
    #[child]
    portal_base: Rect,
    #[child]
    portal_badge: Rect,
    #[child]
    portal_peer: Rect,
    #[child]
    #[portal(1)]
    cover: Rect,
    #[child]
    motion_base: Motion<Rect>,
    #[child]
    motion_badge: Rect,
    #[child]
    motion_inner_peer: Rect,
    #[child]
    motion_outer_peer: Rect,
    #[child]
    promoted: PromotedOwner,
}

#[component(hierarchy: root)]
struct PromotedOwner {
    #[child]
    root: DynChildren,
}

fn place(rect: &mut Rect, x: f32, y: f32, width: f32, height: f32, color: Color) {
    rect.position(absolute())
        .inset_left(px(x))
        .inset_top(px(y))
        .width(px(width))
        .height(px(height))
        .color(color);
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = WindowForeground::build(build).unwrap();
        let red = Color::rgb(255, 0, 0);
        let blue = Color::rgb(0, 0, 255);
        let green = Color::rgb(0, 255, 0);
        let clear = Color::TRANSPARENT;
        fixture.root.width(px(240.)).height(px(120.)).color(clear);
        place(&mut fixture.base, 0., 0., 40., 40., clear);
        place(&mut fixture.badge, 12., 10., 20., 20., red);
        place(&mut fixture.peer, 20., 0., 40., 40., blue);
        place(&mut fixture.clip, 0., 40., 50., 40., clear);
        place(&mut fixture.clip_base, 0., 0., 40., 40., clear);
        place(&mut fixture.clip_badge, 12., 10., 20., 20., red);
        place(&mut fixture.clip_peer, 20., 0., 40., 40., blue);
        place(&mut fixture.portal, 0., 80., 50., 40., clear);
        place(&mut fixture.portal_base, 0., 0., 40., 40., clear);
        place(&mut fixture.portal_badge, 12., 10., 20., 20., red);
        place(&mut fixture.portal_peer, 20., 0., 40., 40., blue);
        place(&mut fixture.cover, 30., 90., 6., 12., green);
        fixture.cover.on_activated(build, |_| Ok(()));
        place(&mut fixture.motion_base.view, 80., 0., 40., 40., clear);
        place(&mut fixture.motion_badge, 12., 10., 20., 20., red);
        place(&mut fixture.motion_inner_peer, 10., 0., 30., 40., green);
        place(&mut fixture.motion_outer_peer, 100., 0., 40., 40., blue);
        fixture.motion_outer_peer.on_activated(build, |_| Ok(()));
        let promoted = fixture.promoted.root.as_mut();
        place(promoted.surface_mut(), 160., 40., 40., 40., blue);
        promoted.scoped_foreground(true);
        build.register_foreground_owner(promoted.id()).unwrap();
        let promoted_child = Rc::new(Cell::new(None));
        let child_id = promoted_child.clone();
        promoted
            .handle()
            .push_with::<Rect, _>(move |child, build| {
                place(child.as_mut(), 10., 10., 20., 20., red);
                child.on_activated(build, |_| Ok(()));
                child_id.set(Some(child.id()));
                Ok(())
            })
            .unwrap();
        for badge in [
            &mut fixture.badge,
            &mut fixture.clip_badge,
            &mut fixture.portal_badge,
            &mut fixture.motion_badge,
        ] {
            badge.scoped_foreground(true);
            badge.on_activated(build, |_| Ok(()));
            build.register_foreground_owner(badge.id()).unwrap();
        }
        let mut frames = Frames::new(gpu, 1.);
        for (name, target, isolates) in [
            ("identity transform", visual().x(0.0), true),
            ("opaque", visual().opacity(1.0), false),
            ("identity blur", visual().blur(0.0), true),
            ("removed blur", visual(), false),
            ("restored transform", visual().x(0.0), true),
        ] {
            build.redraw_signal.set(false);
            fixture
                .motion_base
                .configure_motion(build, MotionProps::new().animate(target))
                .unwrap();
            let requested_frame = build.redraw_signal.get();
            semantic_snapshot(fixture.as_mut(), build, (240., 120.)).unwrap();
            let (overlap_color, overlap_target) = if isolates {
                ([0, 0, 255, 255], fixture.motion_outer_peer.id())
            } else {
                ([255, 0, 0, 255], fixture.motion_badge.id())
            };
            for retained in [false, true] {
                let mut recorder = RetainedFrameRecorder::new((240, 120), 1.);
                let plan = build.scene.foreground_owners.plan(build.tree).unwrap();
                let portals = build.scene.has_portal_owners();
                let mut recorded = None;
                let canvas =
                    frames.record_with(window, build, retained.then_some(&mut recorder), |ctx| {
                        ctx.foreground_frame = Some(ForegroundFrame::new(plan));
                        ctx.portal_owners_present = portals;
                        let result = ctx.render_widget_tree(fixture.as_mut());
                        recorded = ctx.foreground_frame.take().map(ForegroundFrame::into_hits);
                        result
                    });
                let shot = if retained {
                    let mut scene = RetainedUiScene::new(canvas.surface()).unwrap();
                    scene.apply(recorder.finish(canvas).unwrap()).unwrap();
                    frames.capture(gpu, Scene::Retained(scene.scene()))
                } else {
                    frames.capture(gpu, Scene::Immediate(&canvas))
                };
                build.scene.presented_foregrounds = recorded.map(Rc::new);
                for (x, y, color, target) in [
                    (25_usize, 15_usize, [255, 0, 0, 255], fixture.badge.id()),
                    (25, 55, [255, 0, 0, 255], fixture.clip_badge.id()),
                    (25, 95, [255, 0, 0, 255], fixture.portal_badge.id()),
                    (31, 95, [0, 255, 0, 255], fixture.cover.id()),
                    // A promoted root must keep its own surface under its descendants, even
                    // when generated and dynamic wrappers share the same element ID.
                    (
                        175,
                        55,
                        [255, 0, 0, 255],
                        promoted_child.get().expect("promoted child mounted"),
                    ),
                    // Identity effects keep the badge above local peers but below outside
                    // siblings, in both paint and pointer dispatch.
                    (95, 15, [255, 0, 0, 255], fixture.motion_badge.id()),
                    (105, 15, overlap_color, overlap_target),
                ] {
                    assert_eq!(
                        &shot.rgba8()[((y * 240 + x) * 4)..][..4],
                        color,
                        "{name} pixel ({x}, {y}), retained {retained}"
                    );
                    let mut hit = BoxHitTestResult::new();
                    assert!(
                        build
                            .scene
                            .hit_presented_tree(fixture.as_ref(), &mut hit, (x as f32, y as f32))
                            .unwrap()
                    );
                    assert_eq!(hit.entries()[0].target, target);
                }
                assert_eq!(
                    shot.rgba8()[(55 * 240 + 55) * 4 + 3],
                    0,
                    "hard clip contains its foreground scope"
                );
            }
            assert!(requested_frame, "{name} scope change must request a frame");
        }
    });
}
