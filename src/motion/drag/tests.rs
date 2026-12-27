use super::*;
use crate::{elements::Rect, motion::MotionProps, testing::with_build_context};
#[test]
fn collapsed_parent_cancels_capture_and_cannot_start_again_until_geometry_recovers() {
    with_build_context(|ctx| {
        let view = Rect::build(ctx).unwrap();
        let mut drag = DragState::new(view.as_ref(), ctx).unwrap();
        assert!(drag.geometry(Affine::IDENTITY, false).unwrap());
        drag.raw.borrow_mut().start(Point::new(20.0, 10.0), true);
        assert!(drag.raw.borrow().tracking);
        assert!(
            !drag
                .geometry(Affine::scale_non_uniform(0.0, 1.0), true)
                .unwrap()
        );
        assert!(!drag.raw.borrow().tracking);
        drag.raw.borrow_mut().start(Point::new(20.0, 10.0), true);
        assert!(!drag.raw.borrow().tracking);
        assert!(matches!(
            drag.raw.borrow().queue.back(),
            Some(Input::End {
                cancelled: true,
                ..
            })
        ));
        assert!(drag.geometry(Affine::scale(2.0), false).unwrap());
        drag.raw.borrow_mut().start(Point::new(20.0, 10.0), true);
        assert!(drag.raw.borrow().tracking);
        assert_eq!(drag.raw.borrow().origin, Point::new(10.0, 5.0));
        assert!(drag.geometry(Affine::scale(f64::NAN), true).is_err());
    });
}
#[test]
fn deferred_start_preserves_the_pointer_down_coordinate_basis() {
    with_build_context(|ctx| {
        let view = Rect::build(ctx).unwrap();
        let control = MotionController::new(view.as_ref(), ctx).unwrap();
        control.configure(ctx, MotionProps::new()).unwrap();
        let mut drag = DragState::new(view.as_ref(), ctx).unwrap();
        drag.configure(options::Options {
            axes: Drag::X,
            momentum: false,
            ..Default::default()
        });
        drag.geometry(Affine::translate((10.0, 0.0)), false)
            .unwrap();
        drag.raw.borrow_mut().start(Point::new(20.0, 0.0), true);
        drag.geometry(Affine::translate((20.0, 0.0)), false)
            .unwrap();
        let time = drag.raw.borrow().time() + 10.0;
        drag.raw.borrow_mut().push(Input::Move {
            point: Point::new(31.0, 0.0),
            time,
        });
        drag.apply(view.as_ref(), ctx, &control, true).unwrap();
        assert!(
            !control.0.borrow().active.contains(&AnimationType::Drag),
            "the local pointer moved only one unit despite the parent moving"
        );
        assert_eq!(control.current(Property::X).unwrap(), 0.0);
    });
}
#[test]
fn drag_locks_are_per_axis_atomic_and_release_after_owner_retirement() {
    let locks = registry::Registry::default();
    let x = locks.acquire(Drag::X).unwrap();
    assert!(locks.acquire(Drag::Both).is_none());
    let y = locks.acquire(Drag::Y).unwrap();
    drop(x);
    assert!(locks.acquire(Drag::Both).is_none());
    y.set(false);
    assert!(
        locks.acquire(Drag::Both).is_some(),
        "an unmounted owner can invalidate its retained lease immediately"
    );
    assert!(
        registry::Registry::default().acquire(Drag::Both).is_some(),
        "another window has independent locks"
    );
}
#[test]
fn queued_input_cannot_start_a_drag_after_logical_exit() {
    with_build_context(|ctx| {
        let view = Rect::build(ctx).unwrap();
        let control = MotionController::new(view.as_ref(), ctx).unwrap();
        control
            .configure(
                ctx,
                MotionProps::new().exit(gfx_motion::variants::visual().opacity(0.0)),
            )
            .unwrap();
        let mut drag = DragState::new(view.as_ref(), ctx).unwrap();
        drag.configure(options::Options {
            axes: Drag::X,
            momentum: false,
            ..Default::default()
        });
        drag.geometry(Affine::IDENTITY, false).unwrap();
        drag.raw.borrow_mut().start(Point::ZERO, true);
        let time = drag.raw.borrow().time();
        drag.raw.borrow_mut().push(Input::Move {
            point: Point::new(50.0, 0.0),
            time,
        });
        control.set_active(ctx, AnimationType::Exit, true).unwrap();
        drag.apply(view.as_ref(), ctx, &control, true).unwrap();
        assert!(!control.0.borrow().active.contains(&AnimationType::Drag));
        assert_eq!(control.current(Property::X).unwrap(), 0.0);
    });
}

#[test]
fn target_modifier_runs_once_at_release_and_never_during_option_validation() {
    use std::cell::Cell;
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    let options = options::Options {
        axes: Drag::X,
        transition: DragTransition {
            modify_target: Some(DragTargetModifier::new(move |property, target| {
                assert_eq!(property, Property::X);
                observed.set(observed.get() + 1);
                Ok((target / 100.0).round() * 100.0)
            })),
            ..Default::default()
        },
        ..Default::default()
    };
    options.validate().unwrap();
    assert_eq!(calls.get(), 0);
    let mut driver =
        gfx_motion::Generator::from(options.inertia(Property::X, 20.0, 120.0, false).unwrap());
    for time in [0.0, 50.0, 2000.0, 100000.0] {
        driver.sample(time).unwrap();
    }
    assert_eq!(driver.sample(100000.0).unwrap().value, 100.0);
    assert_eq!(calls.get(), 1);
}

#[test]
fn a_new_drag_cannot_capture_or_snap_before_accepted_geometry() {
    with_build_context(|ctx| {
        let view = Rect::build(ctx).unwrap();
        let mut drag = DragState::new(view.as_ref(), ctx).unwrap();
        drag.raw.borrow_mut().start(Point::new(100.0, 50.0), true);
        assert!(
            !drag.raw.borrow().tracking,
            "unmeasured identity geometry must not start capture"
        );
        assert!(drag.raw.borrow().queue.is_empty());
        drag.geometry(Affine::IDENTITY, false).unwrap();
        drag.raw.borrow_mut().start(Point::new(100.0, 50.0), true);
        assert!(drag.raw.borrow().tracking);
    });
}
