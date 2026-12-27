use super::*;
use crate::{build::Widget, elements::Rect, testing::with_build_context, var::StateCell};
#[test]
fn inputs_coalesce_and_retirement_releases_resources_even_with_retained_handles() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let redraw = Rc::new(Cell::new(false));
        let sources = Sources::new(redraw.clone());
        let signal = StateCell::new(0);
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let source = sources.register(owner.id(), move |_| {
            std::hint::black_box(&resource);
            calls.set(calls.get() + 1);
            Ok(true)
        });
        let observed = Rc::downgrade(&source);
        source.retain(signal.watch(move |_| {
            if let Some(source) = observed.upgrade() {
                source.dirty();
            }
        }));
        signal.set(1);
        signal.set(2);
        signal.set(3);
        sources.update_inputs(1.0).unwrap();
        assert_eq!(count.get(), 1);
        assert!(!sources.has_pending());
        sources.retire(owner.id());
        assert!(!source.is_alive());
        assert!(weak.upgrade().is_none());
        redraw.set(false);
        signal.set(4);
        assert!(!redraw.get());
        assert!(!sources.has_pending());
    });
}
#[test]
fn reentrant_invalidations_wait_for_the_next_finite_snapshot_and_outputs_are_separate() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let sources = Sources::new(Rc::new(Cell::new(false)));
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let self_ref = Rc::new(RefCell::new(Weak::<Source>::new()));
        let input_ref = self_ref.clone();
        let input = sources.register(owner.id(), move |_| {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                input_ref.borrow().upgrade().unwrap().dirty();
            }
            Ok(true)
        });
        *self_ref.borrow_mut() = Rc::downgrade(&input);
        let outputs = Rc::new(Cell::new(0));
        let observed = outputs.clone();
        let output = sources.register_output(owner.id(), move |_| {
            observed.set(observed.get() + 1);
            Ok(true)
        });
        sources.update_inputs(1.0).unwrap();
        assert_eq!(count.get(), 1);
        assert_eq!(outputs.get(), 0);
        assert!(sources.has_pending());
        sources.update_outputs(1.0).unwrap();
        assert_eq!(outputs.get(), 1);
        sources.update_inputs(2.0).unwrap();
        assert_eq!(count.get(), 2);
        assert!(!sources.has_pending());
        drop(output);
    });
}
