//! Imperative compiled sequences use the same native layout, hit and retained-paint path.
use super::*;
use crate::{
    motion::{
        MotionValue,
        timeline::{Position, SegmentOptions, Sequence},
    },
    var::StateCell,
};
use peniko::kurbo::Affine;
use std::collections::BTreeMap;

#[component(hierarchy:root {body})]
struct SequenceFixture {
    #[child]
    root: Rect,
    #[child]
    #[opacity]
    body: Rect,
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut fixture = SequenceFixture::build(build).unwrap();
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
            .height(px(20.0))
            .color(Color::RED);
        let translation = StateCell::new(Affine::IDENTITY);
        let alpha = StateCell::new(1.0_f32);
        fixture.body.translate(&translation).opacity(&alpha);
        let x = MotionValue::new(0.0).unwrap();
        let opacity = MotionValue::new(1.0).unwrap();
        let output = translation.clone();
        build
            .motion(fixture.body.id())
            .unwrap()
            .bind(&x, move |value| {
                output.set_if_changed(Affine::translate((value, 0.0)));
                Ok(())
            })
            .unwrap();
        let output = alpha.clone();
        build
            .motion(fixture.body.id())
            .unwrap()
            .bind(&opacity, move |value| {
                output.set_if_changed(value as f32);
                Ok(())
            })
            .unwrap();
        let mut sequence = Sequence::default();
        sequence
            .keyframes(
                1,
                [Some(0.0), Some(40.0)],
                SegmentOptions {
                    duration: 100.0,
                    easing: vec![Ease::Linear],
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap();
        sequence
            .keyframes(
                2,
                [Some(1.0), Some(0.5)],
                SegmentOptions {
                    duration: 50.0,
                    easing: vec![Ease::Linear],
                    ..Default::default()
                },
                Position::Absolute(25.0),
            )
            .unwrap();
        let bindings = BTreeMap::from([(1, x), (2, opacity)]);
        let group = build
            .motion(fixture.body.id())
            .unwrap()
            .animate_sequence(&sequence, &bindings, Default::default(), None)
            .unwrap();
        group.pause().unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for time in [0, 25, 50, 75, 100] {
                group.seek(f64::from(time)).unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(fixture.as_mut(), build, (160.0, 80.0)).unwrap();
                let left = 10.0 + 40.0 * f64::from(time) / 100.0;
                assert!(
                    fixture
                        .body
                        .contains_point(((left + 20.0) as f32, 20.0))
                        .unwrap()
                );
                assert!(
                    !fixture
                        .body
                        .contains_point(((left - 1.0) as f32, 20.0))
                        .unwrap()
                );
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(fixture.as_mut())
                });
                let x = ((left + 20.0) * f64::from(dpi)) as usize;
                let y = (20.0 * dpi) as usize;
                let pixel = &image.rgba8()[(y * frames.size.0 as usize + x) * 4..][..4];
                let alpha = 1.0 - 0.5 * ((f64::from(time) - 25.0) / 50.0).clamp(0.0, 1.0);
                assert!(
                    (f64::from(pixel[0]) - 255.0 * alpha).abs() <= 1.0,
                    "sequence at {time}ms dpi {dpi}: {pixel:?}"
                );
                assert_eq!(&pixel[1..], &[0, 0, 255]);
            }
        }
        fixture.drop_widget(build).unwrap();
        assert!(!group.is_alive());
        assert!(!build.motion_manager.has_running_animations());
    });
}
