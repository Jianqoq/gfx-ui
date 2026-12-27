use super::*;
use crate::{build::Widget, elements::Rect, testing::with_build_context, var::StateCell};
use gfx_motion::{
    Ease,
    timeline::{Position, SegmentOptions},
};
use std::{cell::Cell, rc::Rc};
fn sequence() -> Sequence {
    let mut sequence = Sequence::default();
    for (track, target) in [(1, 100.0), (2, 200.0)] {
        sequence
            .keyframes(
                track,
                [Some(0.0), Some(target)],
                SegmentOptions {
                    duration: 100.0,
                    easing: vec![Ease::Linear],
                    ..Default::default()
                },
                Position::Absolute(0.0),
            )
            .unwrap();
    }
    sequence
}
#[test]
fn native_group_completion_follows_every_final_bound_output_and_retries_rejected_values() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let a = MotionValue::new(0.0).unwrap();
        let b = MotionValue::new(0.0).unwrap();
        let native_a = StateCell::new(0.0);
        let native_b = StateCell::new(0.0);
        let rejected = Rc::new(Cell::new(true));
        let accepted = native_a.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind(&a, move |value| {
                accepted.set_if_changed(value);
                Ok(())
            })
            .unwrap();
        let accepted = native_b.clone();
        let reject = rejected.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind(&b, move |value| {
                if value == 200.0 && reject.get() {
                    anyhow::bail!("terminal native output rejected");
                }
                accepted.set_if_changed(value);
                Ok(())
            })
            .unwrap();
        let completed = Rc::new(Cell::new(0));
        let count = completed.clone();
        let observed_a = native_a.clone();
        let observed_b = native_b.clone();
        let bindings = BTreeMap::from([(1, a), (2, b)]);
        let group = ctx
            .motion(owner.id())
            .unwrap()
            .animate_sequence(
                &sequence(),
                &bindings,
                Default::default(),
                Some(Box::new(move || {
                    assert_eq!((observed_a.get_val(), observed_b.get_val()), (100.0, 200.0));
                    count.set(count.get() + 1);
                })),
            )
            .unwrap();
        group.complete().unwrap();
        assert!(ctx.motion_manager.update_animations().is_err());
        assert_eq!(completed.get(), 0);
        assert_eq!(native_a.get_val(), 100.0);
        rejected.set(false);
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(completed.get(), 1);
        assert!(!ctx.motion_manager.has_running_animations());
        owner.drop_widget(ctx).unwrap();
        assert!(!group.is_alive());
    });
}
#[test]
fn native_unmount_releases_sequence_callbacks_and_weak_control_drop_keeps_playback() {
    struct Capture(Rc<Cell<usize>>);
    impl Drop for Capture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let dropped = Rc::new(Cell::new(0));
        let capture = Capture(dropped.clone());
        let bindings = BTreeMap::from([
            (1, MotionValue::new(0.0).unwrap()),
            (2, MotionValue::new(0.0).unwrap()),
        ]);
        let group = ctx
            .motion(owner.id())
            .unwrap()
            .animate_sequence(
                &sequence(),
                &bindings,
                Default::default(),
                Some(Box::new(move || {
                    let _ = &capture;
                })),
            )
            .unwrap();
        let observer = group.clone();
        drop(group);
        assert!(observer.is_alive());
        assert!(ctx.motion_manager.has_running_animations());
        owner.drop_widget(ctx).unwrap();
        assert!(!observer.is_alive());
        assert_eq!(dropped.get(), 1);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
