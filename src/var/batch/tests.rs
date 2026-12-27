use super::super::{Derived, DerivedCell, KeyedList, ListPatch, State, StateCell, batch};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

#[test]
fn nested_batches_publish_final_values_and_return_normally() {
    let source = StateCell::new(0);
    let derived = source.map(|v| v * 2);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let output = calls.clone();
    let _watch = derived.watch(move |v| output.borrow_mut().push(v));
    assert_eq!(
        batch(|| {
            source.set(1);
            assert_eq!(source.get_val(), 1);
            assert_eq!(derived.get_val(), 0);
            assert_eq!(
                batch(|| {
                    source.set(2);
                    42
                }),
                42
            );
            source.set(3);
            7
        }),
        7
    );
    assert_eq!(derived.get_val(), 6);
    assert_eq!(&*calls.borrow(), &[6]);
    source.set(4);
    assert_eq!(&*calls.borrow(), &[6, 8]);
}

#[test]
fn diamond_computes_once_and_observers_see_settled_branches() {
    let source = StateCell::new(1);
    let left = source.map(|v| v * 2);
    let right = source.map(|v| v * 3);
    let count = Rc::new(Cell::new(0));
    let total = DerivedCell::computed(
        [left.dependency(), right.dependency(), left.dependency()],
        {
            let count = count.clone();
            move || {
                count.set(count.get() + 1);
                left.get_val() + right.get_val()
            }
        },
    );
    let seen = Rc::new(RefCell::new(Vec::new()));
    let output = seen.clone();
    let final_value = total.clone();
    let _watch = source.watch(move |_| output.borrow_mut().push(final_value.get_val()));
    batch(|| {
        source.set(2);
        source.set(3);
    });
    assert_eq!(total.get_val(), 15);
    assert_eq!(count.get(), 2);
    assert_eq!(&*seen.borrow(), &[15]);
}

#[test]
fn mixed_sources_and_equality_stop_unchanged_branches() {
    let number = StateCell::new(1);
    let label = State::new("items".to_string());
    let text = Derived::computed([number.dependency(), label.dependency()], {
        let (number, label) = (number.clone(), label.clone());
        move || format!("{} {}", number.get_val(), label.get_ref())
    });
    batch(|| {
        number.set(2);
        label.set("rows".into());
    });
    assert_eq!(&*text.get(), "2 rows");
    let parity = DerivedCell::computed_eq([number.dependency()], {
        let number = number.clone();
        move || number.get_val() % 2
    });
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let _watch = parity.watch(move |_| count.set(count.get() + 1));
    batch(|| number.set(4));
    assert_eq!(calls.get(), 0);
    batch(|| number.set(5));
    assert_eq!(calls.get(), 1);
}

#[test]
fn independent_bindings_run_once_each_and_publish_once() {
    let (a, b) = (StateCell::new(0), StateCell::new(0));
    let value = DerivedCell::new(0);
    let calls = Rc::new(Cell::new(0));
    for source in [&a, &b] {
        let count = calls.clone();
        value.bind_cell(source, move |v| {
            count.set(count.get() + 1);
            v
        });
    }
    let seen = Rc::new(Cell::new(0));
    let count = seen.clone();
    let _watch = value.watch(move |_| count.set(count.get() + 1));
    batch(|| {
        a.set(1);
        b.set(1);
        a.set(2);
        b.set(2);
    });
    assert_eq!(value.get_val(), 2);
    assert_eq!(calls.get(), 4);
    assert_eq!(seen.get(), 1);
}

#[test]
fn registrations_changed_before_flush_use_latest_graph() {
    let source = StateCell::new(1);
    let value = source.map(|v| v * 2);
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let watch = source.watch(move |_| count.set(count.get() + 1));
    batch(|| {
        source.set(2);
        drop(watch);
        value.clear_bindings();
        value.bind_cell(&source, |v| v * 3);
        source.set(4);
    });
    assert_eq!(value.get_val(), 12);
    assert_eq!(calls.get(), 0);
}

#[test]
fn cycle_rejected_before_changing_values_or_registrations() {
    let a = DerivedCell::new(1);
    let b = a.as_state().map(|v| v + 1);
    let c = b.as_state().map(|v| v + 1);
    assert!(catch_unwind(AssertUnwindSafe(|| a.bind_cell(c.as_state(), |v| v))).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| a.bind_cell(a.as_state(), |v| v))).is_err());
    assert_eq!(a.get_val(), 1);
    batch(|| a.set(5));
    assert_eq!(c.get_val(), 7);
}

#[test]
fn body_panic_flushes_writes_and_observer_panic_releases_scheduler() {
    let source = StateCell::new(0);
    let output = source.map(|v| v + 1);
    assert!(
        catch_unwind(AssertUnwindSafe(|| batch(|| {
            source.set(1);
            panic!("body");
        })))
        .is_err()
    );
    assert_eq!(output.get_val(), 2);
    let watch = source.watch(|_| panic!("observer"));
    assert!(catch_unwind(AssertUnwindSafe(|| batch(|| source.set(2)))).is_err());
    drop(watch);
    batch(|| source.set(3));
    assert_eq!(output.get_val(), 4);
}

#[test]
fn reentrant_observer_writes_settle_before_next_observer() {
    let source = StateCell::new(0);
    let derived = source.map(|v| v * 2);
    let input = source.clone();
    let _normalize = source.watch(move |v| {
        if v % 2 != 0 {
            batch(|| input.set(v + 1));
        }
    });
    let observed = Rc::new(RefCell::new(Vec::new()));
    let seen = observed.clone();
    let _watch = source.watch(move |_| seen.borrow_mut().push(derived.get_val()));
    batch(|| source.set(3));
    assert!(observed.borrow().iter().all(|value| *value == 8));
}

#[test]
fn generic_borrowed_values_and_keyed_journal_survive_batching() {
    let owned = String::from("borrowed");
    let borrowed = State::new(owned.as_str());
    batch(|| borrowed.set(&owned[1..]));
    assert_eq!(*borrowed.get_ref(), "orrowed");
    let rows = KeyedList::new([(1, 10), (2, 20), (3, 30)]).unwrap();
    let model = rows.model();
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    let _watch = model.watch_changes(move |change| {
        assert_eq!(change.remap_index(1), Some(0));
        count.set(count.get() + 1);
    });
    batch(|| {
        rows.replace(1, 11).unwrap();
        rows.apply([ListPatch::Move { key: 2, to: 0 }]).unwrap();
    });
    assert_eq!(changes.get(), 1);
    assert_eq!(&*rows.get_ref(), &[20, 11, 30]);
}

#[test]
fn batch_invalidates_live_element_properties_at_the_boundary() {
    use crate::{ids::ElementId, utils::flags::flag::Flag};
    let source = StateCell::new(0);
    let dirty = Rc::new(Cell::new(Flag::EMPTY));
    let redraw = Rc::new(Cell::new(false));
    let id = ElementId::new(1);
    let layout = crate::utils::flags::common::CommonFlag::LAYOUT_DIRTY;
    // The subscription keeps weak references. The element owns both signals through the flush.
    let subscription = source.subscribe(id, dirty.clone(), redraw.clone(), layout);
    batch(|| {
        source.set(1);
        source.set(2);
        assert!(dirty.get().is_empty());
        assert!(!redraw.get());
        assert_eq!(source.get_val(), 2);
    });
    assert_eq!(dirty.get(), layout);
    assert!(redraw.get());
    drop(subscription);
    dirty.set(Flag::EMPTY);
    redraw.set(false);
    batch(|| source.set(3));
    assert!(dirty.get().is_empty());
    assert!(!redraw.get());
}

#[test]
fn computed_initialization_runs_once_and_releases_input_registrations() {
    let source = StateCell::new(1);
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let value = source.map(move |v| {
        count.set(count.get() + 1);
        v
    });
    assert_eq!(calls.get(), 1);
    drop(value);
    batch(|| source.set(2));
    assert_eq!(calls.get(), 1);
}

#[test]
fn independent_sources_notify_in_first_write_order() {
    let (a, b) = (StateCell::new(0), StateCell::new(0));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let left = seen.clone();
    let _a = a.watch(move |v| left.borrow_mut().push(("a", v)));
    let right = seen.clone();
    let _b = b.watch(move |v| right.borrow_mut().push(("b", v)));
    batch(|| {
        a.set(1);
        b.set(2);
        a.set(3);
    });
    assert_eq!(&*seen.borrow(), &[("a", 3), ("b", 2)]);
}
