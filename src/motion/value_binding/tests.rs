use super::*;
use crate::{build::Widget, elements::Rect, testing::with_build_context};
use std::cell::{Cell, RefCell};

#[test]
fn related_values_publish_one_complete_snapshot_with_alias_slots() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let a = MotionValue::new(1.0).unwrap();
        let b = MotionValue::new(2.0).unwrap();
        let writes = Rc::new(RefCell::new(Vec::new()));
        let output = writes.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind_values(&[a.clone(), b.clone(), a.clone()], move |values| {
                output.borrow_mut().push(values.to_vec());
                Ok(())
            })
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        a.set(10.0, 0.0).unwrap();
        a.set(11.0, 0.0).unwrap();
        b.set(20.0, 0.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(
            *writes.borrow(),
            vec![vec![1.0, 2.0, 1.0], vec![11.0, 20.0, 11.0]]
        );
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(writes.borrow().len(), 2);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn a_larger_attribute_group_keeps_every_slot_without_extra_publications() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let values = (0..8)
            .map(|i| MotionValue::new(f64::from(i)).unwrap())
            .collect::<Vec<_>>();
        let writes = Rc::new(Cell::new(0));
        let count = writes.clone();
        let snapshot = Rc::new(Cell::new([0.0; 8]));
        let output = snapshot.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind_values(&values, move |values| {
                output.set(values.try_into().unwrap());
                count.set(count.get() + 1);
                Ok(())
            })
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(snapshot.get(), [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        values[0].set(10.0, 0.0).unwrap();
        values[7].set(70.0, 0.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(snapshot.get(), [10.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 70.0]);
        assert_eq!(writes.get(), 2);
    });
}

#[test]
fn grouped_native_output_rejection_defers_completion_until_the_full_snapshot_is_accepted() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let a = MotionValue::new(0.0).unwrap();
        let b = MotionValue::new(0.0).unwrap();
        let reject = Rc::new(Cell::new(true));
        let completed = Rc::new(Cell::new(0));
        let failure = reject.clone();
        let mut motion = ctx.motion(owner.id()).unwrap();
        motion
            .bind_values(&[a.clone(), b.clone()], move |values| {
                assert_eq!(values, &[1.0, 2.0]);
                anyhow::ensure!(!failure.get(), "native output rejected");
                Ok(())
            })
            .unwrap();
        let done = completed.clone();
        let handle = motion
            .register(
                gfx_motion::Keyframes::new([0.0, 1.0], 100.0).unwrap(),
                gfx_motion::tween(100.0),
                move |sample, time| {
                    a.set(sample.value, time)?;
                    b.set(sample.value * 2.0, time)?;
                    Ok(())
                },
                Some(Box::new(move || done.set(done.get() + 1))),
            )
            .unwrap();
        handle.complete().unwrap();
        assert!(ctx.motion_manager.update_animations().is_err());
        assert_eq!(completed.get(), 0);
        reject.set(false);
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(completed.get(), 1);
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn any_group_input_destruction_retires_all_subscriptions_without_a_frame() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let a = MotionValue::new(1.0).unwrap();
        let b = MotionValue::new(2.0).unwrap();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let binding = ctx
            .motion(owner.id())
            .unwrap()
            .bind_values(&[a, b.clone()], move |_| {
                std::hint::black_box(&resource);
                Ok(())
            })
            .unwrap();
        assert!(
            !binding.is_alive(),
            "the temporary first input has already been destroyed"
        );
        assert!(weak.upgrade().is_none());
        b.set(3.0, 0.0).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn group_inputs_validate_before_registering_any_native_work() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let a = MotionValue::new(1.0).unwrap();
        let b = MotionValue::new(2.0).unwrap();
        b.destroy();
        let mut motion = ctx.motion(owner.id()).unwrap();
        assert!(motion.bind_values(&[], |_| Ok(())).is_err());
        assert!(motion.bind_values(&[a.clone(), b], |_| Ok(())).is_err());
        a.set(3.0, 0.0).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn grouped_binding_can_destroy_an_input_from_its_own_output() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let a = MotionValue::new(1.0).unwrap();
        let b = MotionValue::new(2.0).unwrap();
        let input = a.clone();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let binding = ctx
            .motion(owner.id())
            .unwrap()
            .bind_values(&[a.clone(), b.clone()], move |_| {
                std::hint::black_box(&resource);
                input.destroy();
                Ok(())
            })
            .unwrap();
        assert!(binding.is_alive());
        ctx.motion_manager.update_animations().unwrap();
        assert!(!binding.is_alive());
        assert!(weak.upgrade().is_none());
        b.set(3.0, 0.0).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn destroying_the_input_retires_a_retained_binding_without_another_frame() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let value = MotionValue::new(10.0).unwrap();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let binding = ctx
            .motion(owner.id())
            .unwrap()
            .bind(&value, move |_| {
                std::hint::black_box(&resource);
                Ok(())
            })
            .unwrap();
        value.destroy();
        assert!(!binding.is_alive());
        assert!(weak.upgrade().is_none());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn a_binding_can_stop_itself_and_drop_its_callback_captures_outside_the_registry() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let value = MotionValue::new(10.0).unwrap();
        let slot = Rc::new(RefCell::new(None::<ValueBinding>));
        let observed = slot.clone();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let binding = ctx
            .motion(owner.id())
            .unwrap()
            .bind(&value, move |_| {
                std::hint::black_box(&resource);
                observed.borrow().as_ref().unwrap().stop();
                Ok(())
            })
            .unwrap();
        *slot.borrow_mut() = Some(binding.clone());
        ctx.motion_manager.update_animations().unwrap();
        assert!(!binding.is_alive());
        assert!(weak.upgrade().is_none());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn reentrant_value_changes_are_deferred_to_the_next_frame_snapshot() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let value = MotionValue::new(1.0).unwrap();
        let input = value.clone();
        let writes = Rc::new(Cell::new(0));
        let output = writes.clone();
        ctx.motion(owner.id())
            .unwrap()
            .bind(&value, move |value| {
                output.set(output.get() + 1);
                if value == 1.0 {
                    input.set(2.0, 0.0)?;
                }
                Ok(())
            })
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(writes.get(), 1);
        assert!(ctx.motion_manager.has_running_animations());
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(writes.get(), 2);
        assert!(!ctx.motion_manager.has_running_animations());
        owner.drop_widget(ctx).unwrap();
        value.set(3.0, 1.0).unwrap();
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
