use super::*;
use crate::{
    elements::Rect,
    motion::{Ease, tween, visual},
    testing::{settled_semantic_snapshot, with_build_context},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

thread_local! { static OBSERVED: RefCell<Option<MotionController>> = const { RefCell::new(None) }; }
#[test]
fn function_variants_receive_custom_current_and_velocity_and_can_read_the_live_controller() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let props = MotionProps::new()
            .custom(100.0_f64)
            .initial(visual().x(10.0))
            .variant_resolver("open", move |inputs| {
                observed.set(observed.get() + 1);
                OBSERVED.with(|control| {
                    let control = control.borrow();
                    assert!(
                        control
                            .as_ref()
                            .unwrap()
                            .current(Property::X)
                            .unwrap()
                            .is_finite()
                    );
                });
                let target = *inputs.custom::<f64>().unwrap();
                assert!(inputs.velocity.get(Property::X).is_finite());
                Ok(visual().x(target + inputs.current.get(Property::X)))
            })
            .animate_variant("open")
            .transition(tween(100.0).easing(Ease::Linear));
        OBSERVED.with(|control| *control.borrow_mut() = Some(widget.controller()));
        widget.configure_motion(ctx, props.clone()).unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert_eq!(
            calls.get(),
            1,
            "unchanged labels do not repeatedly invoke a resolver during stabilization"
        );
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 60.0);
        widget
            .configure_motion(ctx, props.custom(200.0_f64))
            .unwrap();
        assert_eq!(calls.get(), 2);
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 260.0);
        OBSERVED.with(|control| *control.borrow_mut() = None);
    });
}
#[test]
fn invalid_function_variants_do_not_change_the_live_descriptor_or_tracks() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let props = MotionProps::new()
            .custom(20.0_f64)
            .variant_resolver("target", |inputs| {
                Ok(visual().x(*inputs.custom::<f64>().unwrap()))
            })
            .animate_variant("target")
            .transition(tween(100.0));
        widget.configure_motion(ctx, props.clone()).unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert!(
            widget
                .configure_motion(ctx, props.custom(f64::NAN))
                .is_err()
        );
        widget.controller().complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 20.0);
        let invalid = MotionProps::new()
            .variant_resolver("size", |_| Ok(visual().set(Property::PathLength, 20.0)))
            .animate_variant("size");
        assert!(widget.configure_motion(ctx, invalid).is_err());
        assert_eq!(widget.controller().current(Property::X).unwrap(), 20.0);
    });
}
struct ReadOnDrop(MotionController, Rc<Cell<bool>>);
impl Drop for ReadOnDrop {
    fn drop(&mut self) {
        assert!(self.0.current(Property::X).unwrap().is_finite());
        self.1.set(true);
    }
}
fn resource_props(widget: &Motion<Rect>, resource: Rc<()>, dropped: Rc<Cell<bool>>) -> MotionProps {
    let probe = ReadOnDrop(widget.controller(), dropped);
    MotionProps::new()
        .variant_resolver("rest", move |_| {
            std::hint::black_box((&probe, &resource));
            Ok(visual().x(20.0))
        })
        .animate_variant("rest")
}
#[test]
fn function_variant_resources_retire_on_actual_owner_removal_even_with_a_controller_cycle() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        let dropped = Rc::new(Cell::new(false));
        let props = resource_props(&widget, resource, dropped.clone());
        widget.configure_motion(ctx, props).unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        widget.drop_widget(ctx).unwrap();
        assert!(
            weak.upgrade().is_none(),
            "owner retirement must break resolver/controller cycles"
        );
        assert!(dropped.get());
    });
}
#[test]
fn function_variant_resources_can_read_the_controller_when_the_descriptor_is_replaced() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let dropped = Rc::new(Cell::new(false));
        let props = resource_props(&widget, Rc::new(()), dropped.clone());
        widget.configure_motion(ctx, props).unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            widget.configure_motion(ctx, MotionProps::new()).map(|_| ())
        }));
        assert!(
            result.is_ok(),
            "resolver resources cannot be destroyed under the configuration borrow"
        );
        result.unwrap().unwrap();
        assert!(dropped.get());
    });
}

#[test]
fn an_animate_resolver_observes_the_applied_initial_snapshot() {
    with_build_context(|ctx| {
        let mut widget = Motion::<Rect>::build(ctx).unwrap();
        let observed = Rc::new(Cell::new(f64::NAN));
        let current = observed.clone();
        widget
            .configure_motion(
                ctx,
                MotionProps::new()
                    .initial(visual().x(10.0))
                    .variant_resolver("target", move |inputs| {
                        current.set(inputs.current.get(Property::X));
                        Ok(visual().x(inputs.current.get(Property::X) + 100.0))
                    })
                    .animate_variant("target")
                    .transition(tween(100.0).easing(Ease::Linear)),
            )
            .unwrap();
        settled_semantic_snapshot(widget.as_mut(), ctx, (300.0, 100.0)).unwrap();
        assert_eq!(observed.get(), 10.0);
        widget.controller().pause().unwrap();
        widget.controller().seek(50.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(widget.controller().current(Property::X).unwrap(), 60.0);
    });
}
