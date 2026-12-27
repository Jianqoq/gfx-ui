//! Composited alpha must fade overflowing, overlapping children once without changing layout.
use super::*;
use crate::elements::DynChildren;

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

#[component(hierarchy:root)]
struct DynamicAlias {
    #[child]
    #[opacity]
    root: DynChildren,
}

#[component(hierarchy:root {alias {authored} sibling})]
struct DynamicGroupFixture {
    #[child]
    root: Rect,
    #[child]
    alias: DynamicAlias,
    #[child]
    authored: Rect,
    #[child]
    sibling: Rect,
}

pub(super) fn verify_dynamic_group(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = DynamicGroupFixture::build(build).unwrap();
        fixture
            .root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        fixture
            .alias
            .root
            .position(absolute())
            .inset_left(px(10.0))
            .inset_top(px(10.0))
            .width(px(10.0))
            .height(px(10.0))
            .surface_mut()
            .color(Color::GREEN);
        fixture
            .alias
            .root
            .handle()
            .push_with::<Rect, _>(|rect, _| {
                rect.position(absolute())
                    .inset_left(px(16.0))
                    .inset_top(px(5.0))
                    .width(px(20.0))
                    .height(px(20.0))
                    .color(Color::BLUE);
                Ok(())
            })
            .unwrap();
        fixture
            .authored
            .position(absolute())
            .inset_left(px(6.0))
            .inset_top(px(4.0))
            .width(px(20.0))
            .height(px(20.0))
            .color(Color::RED);
        fixture
            .sibling
            .position(absolute())
            .inset_left(px(70.0))
            .inset_top(px(10.0))
            .width(px(10.0))
            .height(px(20.0))
            .color(Color::WHITE);
        settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();

        let mut frames = Frames::new(gpu, 1.0);
        for (group, opacity) in [
            (false, 0.5),
            (true, 0.5),
            (true, 0.75),
            (true, 1.0),
            (true, 0.0),
            (false, 0.5),
        ] {
            fixture
                .alias
                .root
                .group_opacity(group)
                .surface_mut()
                .opacity(opacity);
            let image = frames.capture(gpu, window, build, None, |ctx| {
                ctx.render_widget_tree(fixture.as_mut())
            });
            let alpha = (255.0_f32 * opacity).round() as u8;
            for ((x, y), expected) in [
                ((12, 12), [0, alpha, 0]),
                // Externally declared red covers the dynamic blue. Mixing twice would leave blue
                // behind or reduce the red to alpha squared.
                ((29, 20), [if group { alpha } else { 255 }, 0, 0]),
                ((42, 22), [0, 0, alpha]),
                ((74, 18), [255; 3]),
            ] {
                let pixel = &image.rgba8()[(y * 160 + x) * 4..][..4];
                for (actual, expected) in pixel.iter().zip(expected) {
                    assert!(
                        actual.abs_diff(expected) <= 1,
                        "dynamic group={group}, opacity={opacity} at ({x},{y}): {pixel:?}"
                    );
                }
                assert_eq!(pixel[3], 255);
            }
        }
        // The same retained node can be an authored root with static and dynamic children.
        // Source changes fade their overlap once, including pixels beyond the tiny owner.
        let source = crate::var::StateCell::new(0.5);
        fixture
            .alias
            .root
            .group_opacity(false)
            .surface_mut()
            .opacity(1.0);
        fixture.alias.bind_subtree_opacity(Some(&source)).unwrap();
        assert!(
            fixture
                .alias
                .bind_subtree_opacity(Some(&crate::var::StateCell::new(f32::NAN)))
                .is_err()
        );
        for (bound, opacity) in [
            (true, 0.5),
            (true, 0.0),
            (true, 1.0),
            (true, 0.75),
            (false, 1.0),
        ] {
            if bound {
                source.set(opacity);
            } else {
                fixture.alias.bind_subtree_opacity(None).unwrap();
                source.set(0.0);
            }
            let image = frames.capture(gpu, window, build, None, |ctx| {
                ctx.render_widget_tree(fixture.as_mut())
            });
            let alpha = (255.0_f32 * opacity).round() as u8;
            for ((x, y), expected) in [
                ((12, 12), [0, alpha, 0, 255]),
                ((29, 20), [alpha, 0, 0, 255]),
                ((42, 22), [0, 0, alpha, 255]),
                ((74, 18), [255; 4]),
            ] {
                let pixel = &image.rgba8()[(y * 160 + x) * 4..][..4];
                assert!(
                    pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                    "bound={bound}, opacity={opacity} at ({x},{y}): {pixel:?}"
                );
            }
        }
    });
}
