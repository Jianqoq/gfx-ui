//! Logical content positions must retain precision independently of painted pixels.
use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn logical_position_and_observation_preserve_each_subpixel_change_on_both_axes() {
    fn check<D: ScrollAxis>() {
        let redraw = Rc::new(Cell::new(false));
        let state = ScrollBarState::new(redraw.clone());
        state.viewport_size.set((100., 100.));
        state.content_size.set((500., 500.));
        let controller = ScrollController::<D> {
            state,
            phantom: PhantomData,
        };
        let changes = Rc::new(RefCell::new(Vec::new()));
        let observed = changes.clone();
        let watch = controller.watch_logical_offset(move |value| observed.borrow_mut().push(value));
        assert_eq!(controller.logical_offset(), 0.);
        assert!(changes.borrow().is_empty());
        assert!(!controller.set_offset(0.25).unwrap());
        assert_eq!(controller.logical_offset(), 0.25);
        assert_eq!(controller.offset(), 0.);
        assert!(
            !redraw.get(),
            "logical observation alone does not require another painted frame"
        );
        assert!(!controller.set_offset(0.75).unwrap());
        assert_eq!(controller.logical_offset(), 0.75);
        controller.set_offset(0.75).unwrap();
        controller.set_offset(1.25).unwrap();
        controller.set_offset(999.).unwrap();
        assert_eq!(controller.logical_offset(), 400.);
        controller.set_offset(-10.).unwrap();
        assert_eq!(controller.logical_offset(), 0.);
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(controller.set_offset(invalid).is_err());
        }
        assert_eq!(*changes.borrow(), vec![0.25, 0.75, 1.25, 400., 0.]);
        drop(watch);
        controller.set_offset(20.5).unwrap();
        assert_eq!(*changes.borrow(), vec![0.25, 0.75, 1.25, 400., 0.]);
    }
    check::<ScrollHorizontal>();
    check::<ScrollVertical>();
}

#[test]
fn elastic_presentation_does_not_change_the_logical_content_position() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100., 100.));
    state.content_size.set((100., 500.));
    let controller = ScrollControllerY {
        state: state.clone(),
        phantom: PhantomData,
    };
    controller.set_offset(80.25).unwrap();
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let _watch = controller.watch_logical_offset(move |_| seen.set(seen.get() + 1));
    let mut spring = SpringState::new(0.5);
    spring.set_overscroll(20., 100.);
    state.spring.set(Some(spring));
    assert_ne!(controller.offset(), 80.);
    assert_eq!(controller.logical_offset(), 80.25);
    assert_eq!(count.get(), 0);
    state.spring.set(None);
    assert_eq!(controller.offset(), 80.);
    assert_eq!(controller.logical_offset(), 80.25);
}

#[test]
fn committed_metric_clamping_publishes_the_precise_new_position() {
    use crate::testing::with_build_context;
    with_build_context(|ctx| {
        let mut bar = ScrollBarY::build(ctx).unwrap();
        bar.set_metrics((100., 100.), (100., 500.), None).unwrap();
        let controller = bar.controller();
        controller.set_offset(380.5).unwrap();
        let changes = Rc::new(RefCell::new(Vec::new()));
        let observed = changes.clone();
        let _watch =
            controller.watch_logical_offset(move |value| observed.borrow_mut().push(value));
        bar.set_metrics((100., 100.), (100., 220.75), None).unwrap();
        assert_eq!(controller.logical_offset(), 120.75);
        assert_eq!(controller.offset(), 120.);
        assert_eq!(*changes.borrow(), vec![120.75]);
        bar.set_metrics((100., 100.), (100., 220.75), None).unwrap();
        assert_eq!(*changes.borrow(), vec![120.75]);
        assert!(
            bar.set_metrics((100., 100.), (100., f32::NAN), None)
                .is_err()
        );
        assert_eq!(controller.logical_offset(), 120.75);
        assert_eq!(*changes.borrow(), vec![120.75]);
    });
}
