use super::*;
use crate::var::{CheckedDerivedCell, WatchHandle, batch};
use std::{error::Error, fmt, rc::Weak};

#[test]
fn clearing_a_copy_binding_cancels_its_current_dispatch_callback() {
    let source = StateCell::new(1);
    let output = DerivedCell::new(0);
    let retire = output.clone();
    let _first = source.watch(move |_| {
        retire.clear_bindings();
        retire.set(99);
    });
    output.bind_cell(&source, |value| value * 2);
    source.set(2);
    assert_eq!(output.get_val(), 99);
}

#[test]
fn clearing_an_owned_binding_cancels_its_current_dispatch_callback() {
    let source = State::new("first".to_owned());
    let output = Derived::new(String::new());
    let retire = output.clone();
    let _first = source.watch(move || {
        retire.clear_bindings();
        retire.set("retired".to_owned());
    });
    output.bind_state(&source, |value| value.to_uppercase());
    source.set("second".to_owned());
    assert_eq!(&*output.get(), "retired");
}

#[test]
fn replacing_a_copy_binding_cancels_its_old_dispatch_without_clearing_other_inputs() {
    let source = State::new("a".to_owned());
    let other = StateCell::new(0);
    let output = DerivedCell::new(0);
    let rebind = output.clone();
    let input = source.clone();
    let _first =
        source.watch(move || rebind.bind_state(&input, |value| value.get_ref().len() * 10));
    output.bind_state(&source, |value| value.get_ref().len());
    output.bind_cell(&other, |value| value);
    source.set("two".to_owned());
    assert_eq!(output.get_val(), 30);
    other.set(7);
    assert_eq!(output.get_val(), 7);
}

#[test]
fn replacing_an_owned_binding_cancels_its_old_dispatch_callback() {
    let source = StateCell::new(1);
    let output = Derived::new(String::new());
    let rebind = output.clone();
    let input = source.clone();
    let _first = source.watch(move |_| rebind.bind_cell(&input, |value| format!("new-{value}")));
    output.bind_cell(&source, |value| format!("old-{value}"));
    source.set(2);
    assert_eq!(&*output.get(), "new-2");
}

#[test]
fn dropping_the_copy_owner_cancels_queued_work_even_when_its_value_is_retained() {
    let source = StateCell::new(1);
    let owner = Rc::new(RefCell::new(None::<DerivedCell<i32>>));
    let retire = owner.clone();
    let _first = source.watch(move |_| {
        retire.borrow_mut().take();
    });
    let output = DerivedCell::computed([source.dependency()], {
        let source = source.clone();
        move || source.get_val() * 2
    });
    let value = output.as_state().clone();
    *owner.borrow_mut() = Some(output);
    source.set(2);
    assert_eq!(value.get_val(), 2);
}

#[test]
fn dropping_the_owned_owner_cancels_queued_work_even_when_its_value_is_retained() {
    let source = StateCell::new(1);
    let owner = Rc::new(RefCell::new(None::<Derived<String>>));
    let retire = owner.clone();
    let _first = source.watch(move |_| {
        retire.borrow_mut().take();
    });
    let output = Derived::computed([source.dependency()], {
        let source = source.clone();
        move || source.get_val().to_string()
    });
    let value = output.as_state().clone();
    *owner.borrow_mut() = Some(output);
    source.set(2);
    assert_eq!(&*value.get_ref(), "1");
}

#[test]
fn replacing_one_computed_input_preserves_the_computation_on_its_remaining_inputs() {
    let (a, b) = (StateCell::new(1), StateCell::new(2));
    let output = Rc::new(RefCell::new(None::<DerivedCell<i32>>));
    let replace = output.clone();
    let input = a.clone();
    let _first = a.watch(move |_| {
        replace
            .borrow()
            .as_ref()
            .unwrap()
            .bind_cell(&input, |value| value * 100)
    });
    let sum = DerivedCell::computed([a.dependency(), b.dependency()], {
        let (a, b) = (a.clone(), b.clone());
        move || a.get_val() + b.get_val()
    });
    *output.borrow_mut() = Some(sum.clone());
    a.set(3);
    assert_eq!(sum.get_val(), 300);
    b.set(4);
    assert_eq!(sum.get_val(), 7);
}

struct DropAction {
    value: u32,
    action: Rc<dyn Fn()>,
}
impl Drop for DropAction {
    fn drop(&mut self) {
        (self.action)();
    }
}

fn pending_computed_inputs(clear_all: bool) {
    let (a, b, trigger) = (StateCell::new(1), StateCell::new(2), StateCell::new(0));
    let target = Rc::new(RefCell::new(Weak::<DerivedCell<u32>>::new()));
    let armed = Rc::new(Cell::new(false));
    let action: Rc<dyn Fn()> = {
        let (target, armed, a) = (target.clone(), armed.clone(), a.clone());
        Rc::new(move || {
            if armed.get() {
                let output = target.borrow().upgrade().unwrap();
                if clear_all {
                    output.clear_bindings();
                }
                output.bind_cell(&a, |value| value * 1000);
            }
        })
    };
    let middle = Derived::new(DropAction {
        value: 0,
        action: action.clone(),
    });
    middle.bind_cell(&trigger, move |value| DropAction {
        value,
        action: action.clone(),
    });
    let calls = Rc::new(Cell::new(0));
    let total = Rc::new(DerivedCell::computed(
        [a.dependency(), b.dependency(), middle.dependency()],
        {
            let (a, b, middle, calls) = (a.clone(), b.clone(), middle.clone(), calls.clone());
            move || {
                calls.set(calls.get() + 1);
                a.get_val() + b.get_val() + middle.get().value
            }
        },
    ));
    *target.borrow_mut() = Rc::downgrade(&total);
    calls.set(0);
    armed.set(true);
    batch(|| {
        a.set(3);
        b.set(4);
        trigger.set(1);
    });
    assert_eq!(total.get_val(), if clear_all { 3000 } else { 8 });
    assert_eq!(calls.get(), usize::from(!clear_all));
    armed.set(false);
}

#[test]
fn a_coalesced_job_runs_when_a_later_input_remains_live_after_its_first_input_retires() {
    pending_computed_inputs(false);
}

#[test]
fn a_coalesced_job_stops_when_all_its_input_bindings_retire() {
    pending_computed_inputs(true);
}

#[test]
fn plain_observer_removal_still_affects_only_subsequent_dispatches() {
    let source = StateCell::new(0);
    let second = Rc::new(RefCell::new(None::<WatchHandle>));
    let retire = second.clone();
    let _first = source.watch(move |_| {
        retire.borrow_mut().take();
    });
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    *second.borrow_mut() = Some(source.watch(move |_| count.set(count.get() + 1)));
    source.set(1);
    source.set(2);
    assert_eq!(calls.get(), 1);
}

#[test]
fn source_borrows_end_before_the_derived_value_notifies_observers() {
    let source = State::new("a".to_owned());
    let output = Derived::new(String::new());
    output.bind_state(&source, |value| value.to_uppercase());
    let (input, value) = (source.clone(), output.as_state().clone());
    let _normalize = output.watch(move || {
        let normalize = value.get_ref().as_str() == "B";
        if normalize {
            input.set("c".to_owned());
        }
    });
    source.set("b".to_owned());
    assert_eq!(&*output.get(), "C");
}

#[test]
fn an_owned_variable_retains_its_derived_producer_until_the_variable_drops() {
    let source = StateCell::new(1);
    let derived = source.map_state(|value| value.to_string());
    let variable: Variable<String> = derived.into();
    let read_only = variable.clone();
    source.set(2);
    assert_eq!(&*variable.get(), "2");
    assert_eq!(&*read_only.get(), "2");
    drop(variable);
    source.set(3);
    assert_eq!(&*read_only.get(), "2");
}

#[test]
fn dropping_an_owned_variable_cancels_a_producer_in_the_current_dispatch() {
    let source = StateCell::new(1);
    let owner = Rc::new(RefCell::new(None::<Variable<String>>));
    let retire = owner.clone();
    let _first = source.watch(move |_| {
        retire.borrow_mut().take();
    });
    let variable: Variable<String> = source.map_state(|value| value.to_string()).into();
    let read_only = variable.clone();
    *owner.borrow_mut() = Some(variable);
    source.set(2);
    assert_eq!(&*read_only.get(), "1");
}

thread_local! { static ON_ERROR_DROP: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) }; }
#[derive(Debug)]
struct RebindOnDrop;
impl fmt::Display for RebindOnDrop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("rebind on drop")
    }
}
impl Error for RebindOnDrop {}
impl Drop for RebindOnDrop {
    fn drop(&mut self) {
        let callback = ON_ERROR_DROP.with(|slot| slot.borrow_mut().take());
        if let Some(callback) = callback {
            callback();
        }
    }
}

#[test]
fn a_retired_checked_edge_is_absent_from_cycle_validation_during_error_destruction() {
    crate::testing::with_build_context(|ctx| {
        let first = DerivedCell::new(1);
        let second = CheckedDerivedCell::new(0, ctx.error_reporter());
        second.bind([first.dependency()], || {
            Err::<i32, _>(anyhow::Error::new(RebindOnDrop))
        });
        let (target, input) = (first.clone(), second.as_state().clone());
        ON_ERROR_DROP.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                target.bind_cell(&input, |value| value + 1)
            }))
        });
        second.clear_bindings();
        second.check().unwrap();
        assert_eq!(first.get_val(), 1);
        second.as_state().set(7);
        assert_eq!(first.get_val(), 8);
    });
}
