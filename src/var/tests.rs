use std::{cell::RefCell, rc::Rc};

use super::{Derived, DerivedCell, State, StateCell};

#[test]
fn state_cell_watch_triggers_and_stops_after_drop() {
    let source = StateCell::new(1_i32);
    let observed = StateCell::new(0_i32);

    let handle = source.watch({
        let observed = observed.clone();
        move |value| observed.set(value * 2)
    });

    source.set(3);
    assert_eq!(observed.get_val(), 6);

    drop(handle);
    source.set(5);
    assert_eq!(observed.get_val(), 6);
}

#[test]
fn reused_watcher_slots_preserve_observer_registration_order() {
    let source = StateCell::new(0);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let first = source.watch(|_| {});
    let record = observed.clone();
    let _second = source.watch(move |_| record.borrow_mut().push(2));
    drop(first);
    let record = observed.clone();
    let _third = source.watch(move |_| record.borrow_mut().push(3));
    source.set(1);
    assert_eq!(&*observed.borrow(), &[2, 3]);
}

#[test]
fn dropping_a_watcher_can_drop_another_handle_from_the_same_registry() {
    let source = StateCell::new(false);
    let nested = source.watch(|_| {});
    let outer = source.watch(move |_| {
        let _ = &nested;
    });

    drop(outer);
}

#[test]
fn state_cell_set_if_changed_skips_noop_updates() {
    let source = StateCell::new(1_i32);
    let updates = StateCell::new(0_usize);

    let _handle = source.watch({
        let updates = updates.clone();
        move |_| updates.set(updates.get_val() + 1)
    });

    source.set_if_changed(1);
    assert_eq!(updates.get_val(), 0);

    source.set_if_changed(2);
    assert_eq!(source.get_val(), 2);
    assert_eq!(updates.get_val(), 1);
}

#[test]
fn state_cell_map_recomputes_derived_values() {
    let source = StateCell::new(2_i32);
    let doubled = source.map(|value| value * 2);
    let label = source.map_state(|value| format!("count={value}"));

    assert_eq!(doubled.get_val(), 4);
    assert_eq!(label.get().as_str(), "count=2");

    source.set(5);
    assert_eq!(doubled.get_val(), 10);
    assert_eq!(label.get().as_str(), "count=5");
}

#[test]
fn state_selector_recomputes_derived_values() {
    #[derive(PartialEq)]
    struct AppState {
        page: &'static str,
        unread: usize,
    }

    let app = State::new(AppState {
        page: "home",
        unread: 2,
    });
    let is_home = app.selector_cell(|state| state.page == "home");
    let unread_text = app.selector(|state| format!("{} unread", state.unread));

    assert!(is_home.get_val());
    assert_eq!(unread_text.get().as_str(), "2 unread");

    app.set(AppState {
        page: "settings",
        unread: 3,
    });
    assert!(!is_home.get_val());
    assert_eq!(unread_text.get().as_str(), "3 unread");
}

#[test]
fn derived_cell_recomputes_from_multiple_sources() {
    let hovered = StateCell::new(false);
    let selected = StateCell::new(false);
    let bg = DerivedCell::new(0_u8);

    bg.bind_cell(&hovered, {
        let hovered = hovered.clone();
        let selected = selected.clone();
        move |_| match (hovered.get_val(), selected.get_val()) {
            (true, _) => 2,
            (false, true) => 1,
            (false, false) => 0,
        }
    });

    bg.bind_cell(&selected, {
        let hovered = hovered.clone();
        let selected = selected.clone();
        move |_| match (hovered.get_val(), selected.get_val()) {
            (true, _) => 2,
            (false, true) => 1,
            (false, false) => 0,
        }
    });

    assert_eq!(bg.get_val(), 0);

    selected.set(true);
    assert_eq!(bg.get_val(), 1);

    hovered.set(true);
    assert_eq!(bg.get_val(), 2);

    hovered.set(false);
    assert_eq!(bg.get_val(), 1);
}

#[test]
fn derived_recomputes_from_copy_and_ref_sources() {
    let count = StateCell::new(2_usize);
    let label = State::new(String::from("items"));
    let text = Derived::new(String::from("2 items"));

    text.bind_cell(&count, {
        let count = count.clone();
        let label = label.clone();
        move |_| format!("{} {}", count.get_val(), label.get_ref())
    });

    text.bind_state(&label, {
        let count = count.clone();
        move |label| format!("{} {}", count.get_val(), label)
    });

    assert_eq!(text.get().as_str(), "2 items");

    count.set(3);
    assert_eq!(text.get().as_str(), "3 items");

    label.set(String::from("rows"));
    assert_eq!(text.get().as_str(), "3 rows");
}

#[test]
fn state_watch_reentrant_set_can_normalize_value() {
    let source = State::new(String::from("  hello  "));
    let source_clone = source.clone();

    let _handle = source.watch(move || {
        let trimmed = {
            let value = source_clone.get_ref();
            value.trim().to_string()
        };
        if source_clone.get_ref().as_str() != trimmed {
            source_clone.set(trimmed);
        }
    });

    source.set(String::from("  world  "));
    assert_eq!(source.get_ref().as_str(), "world");
}

#[test]
fn state_watcher_can_remove_another_watcher_during_notification() {
    let source = State::new(String::from("initial"));
    let calls = StateCell::new(0_u32);
    let removed = source.watch({
        let calls = calls.clone();
        move || calls.set(calls.get_val() + 1)
    });
    let removed = Rc::new(RefCell::new(Some(removed)));
    let _remover = source.watch({
        let removed = Rc::clone(&removed);
        move || drop(removed.borrow_mut().take())
    });

    source.set(String::from("first"));
    source.set(String::from("second"));

    assert_eq!(
        calls.get_val(),
        1,
        "a watcher removed during dispatch must be absent from the next notification"
    );
}

#[test]
fn state_notification_reuses_the_persistent_watcher_snapshot() {
    let source = State::new(String::from("initial"));
    let _first = source.watch(|| {});
    let before = source.node.watchers.borrow().dispatch();

    source.set(String::from("changed"));

    let after_notification = source.node.watchers.borrow().dispatch();
    assert!(Rc::ptr_eq(&before, &after_notification));

    let _second = source.watch(|| {});
    let after_registration = source.node.watchers.borrow().dispatch();
    assert!(
        !Rc::ptr_eq(&before, &after_registration),
        "only subscription changes should rebuild the dispatch snapshot"
    );
}

#[test]
fn state_set_if_changed_skips_noop_updates() {
    let source = State::new(String::from("same"));
    let updates = StateCell::new(0_usize);

    let _handle = source.watch({
        let updates = updates.clone();
        move || updates.set(updates.get_val() + 1)
    });

    source.set_if_changed(String::from("same"));
    assert_eq!(updates.get_val(), 0);

    source.set_if_changed(String::from("changed"));
    assert_eq!(source.get_ref().as_str(), "changed");
    assert_eq!(updates.get_val(), 1);
}

#[test]
fn derived_cell_rebinding_same_source_replaces_old_binding() {
    let source = StateCell::new(1_i32);
    let derived = DerivedCell::new(0_i32);
    let recompute_count = StateCell::new(0_usize);

    derived.bind_cell(&source, {
        let recompute_count = recompute_count.clone();
        move |value| {
            recompute_count.set(recompute_count.get_val() + 1);
            value
        }
    });

    derived.bind_cell(&source, {
        let recompute_count = recompute_count.clone();
        move |value| {
            recompute_count.set(recompute_count.get_val() + 1);
            value * 10
        }
    });

    assert_eq!(recompute_count.get_val(), 2);
    assert_eq!(derived.get_val(), 10);

    source.set(2);

    // Rebinding the same source replaces the previous watcher.
    assert_eq!(recompute_count.get_val(), 3);
    assert_eq!(derived.get_val(), 20);
}

#[test]
fn derived_rebinding_same_source_replaces_old_binding() {
    let source = State::new(String::from("a"));
    let derived = Derived::new(String::from(""));
    let recompute_count = StateCell::new(0_usize);

    derived.bind_state(&source, {
        let recompute_count = recompute_count.clone();
        move |value| {
            recompute_count.set(recompute_count.get_val() + 1);
            value.to_uppercase()
        }
    });

    derived.bind_state(&source, {
        let recompute_count = recompute_count.clone();
        move |value| {
            recompute_count.set(recompute_count.get_val() + 1);
            format!("{}!", value)
        }
    });

    assert_eq!(recompute_count.get_val(), 2);
    assert_eq!(derived.get().as_str(), "a!");

    source.set(String::from("b"));

    // Rebinding the same source replaces the previous watcher.
    assert_eq!(recompute_count.get_val(), 3);
    assert_eq!(derived.get().as_str(), "b!");
}

#[test]
fn source_revisions_publish_before_reentrant_observers_and_batch_delivery() {
    let s = State::new(vec![1]);
    assert_eq!(s.revision(), 0);
    let observed = std::rc::Rc::new(std::cell::Cell::new(0));
    let copy = observed.clone();
    let source = s.clone();
    let _watch = s.watch(move || copy.set(source.revision()));
    super::batch(|| {
        s.set(vec![2]);
        assert_eq!(s.revision(), 1);
        assert_eq!(observed.get(), 0);
        s.set(vec![3]);
        assert_eq!(s.revision(), 2);
    });
    assert_eq!(observed.get(), 2);
    s.set_if_changed(vec![3]);
    assert_eq!(s.revision(), 2);
    s.update(|v| v.push(4));
    assert_eq!(s.revision(), 3);
    assert_eq!(s.clone().revision(), 3);
    let c = StateCell::new(1);
    c.set(2);
    assert_eq!(c.revision(), 1);
    c.set_if_changed(2);
    assert_eq!(c.revision(), 1);
}
