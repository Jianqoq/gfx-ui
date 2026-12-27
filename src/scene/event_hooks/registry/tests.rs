use super::*;
use std::cell::RefCell;

type Callback = dyn Fn() -> anyhow::Result<()>;

fn register(
    registry: &mut HandlerRegistry<Callback>,
    id: ElementId,
    call: impl Fn() -> anyhow::Result<()> + 'static,
) {
    registry.register(id, Rc::new(Handler::new(call)));
}

#[test]
fn reentrant_registration_is_deferred_and_keeps_registration_order() {
    let id = ElementId::new(1);
    let mut registry = HandlerRegistry::<Callback>::default();
    let calls = Rc::new(RefCell::new(Vec::new()));
    for value in [1, 2] {
        let calls = calls.clone();
        register(&mut registry, id, move || {
            calls.borrow_mut().push(value);
            Ok(())
        });
    }
    let snapshot = registry.snapshot();
    let calls_for_new = calls.clone();
    register(&mut registry, id, move || {
        calls_for_new.borrow_mut().push(3);
        Ok(())
    });
    for call in snapshot.get(&id).unwrap().callbacks() {
        call().unwrap();
    }
    assert_eq!(*calls.borrow(), [1, 2]);
    for call in registry.snapshot().get(&id).unwrap().callbacks() {
        call().unwrap();
    }
    assert_eq!(*calls.borrow(), [1, 2, 1, 2, 3]);
}

#[test]
fn cancellation_stops_an_active_snapshot_and_same_id_registration_is_new_ownership() {
    let id = ElementId::new(2);
    let mut registry = HandlerRegistry::<Callback>::default();
    let calls = Rc::new(RefCell::new(Vec::new()));
    for value in [1, 2] {
        let calls = calls.clone();
        register(&mut registry, id, move || {
            calls.borrow_mut().push(value);
            Ok(())
        });
    }
    let snapshot = registry.snapshot();
    let mut old_calls = snapshot.get(&id).unwrap().callbacks();
    old_calls.next().unwrap()().unwrap();
    registry.remove(&id);
    let next = calls.clone();
    register(&mut registry, id, move || {
        next.borrow_mut().push(3);
        Ok(())
    });
    assert!(old_calls.next().is_none());
    for call in registry.snapshot().get(&id).unwrap().callbacks() {
        call().unwrap();
    }
    assert_eq!(*calls.borrow(), [1, 3]);
}

#[test]
fn snapshot_covers_all_owners_before_any_callback_changes_another_owner() {
    let first = ElementId::new(3);
    let second = ElementId::new(4);
    let mut registry = HandlerRegistry::<Callback>::default();
    register(&mut registry, first, || Ok(()));
    register(&mut registry, second, || Ok(()));
    let snapshot = registry.snapshot();
    register(&mut registry, second, || Ok(()));
    assert_eq!(snapshot.get(&second).unwrap().callbacks().count(), 1);
    assert_eq!(registry.callback_count(&second), 2);
}

#[test]
fn once_failure_retires_only_attempted_calls_and_preserves_new_registrations() {
    let id = ElementId::new(5);
    let mut registry = HandlerRegistry::<Callback>::default();
    register(&mut registry, id, || anyhow::bail!("failed once"));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let second = calls.clone();
    register(&mut registry, id, move || {
        second.borrow_mut().push(2);
        Ok(())
    });
    let snapshot = registry.snapshot();
    let next = calls.clone();
    register(&mut registry, id, move || {
        next.borrow_mut().push(3);
        Ok(())
    });
    assert!(snapshot.get(&id).unwrap().once_callbacks().next().unwrap()().is_err());
    drop(snapshot);
    registry.retire_invoked();
    assert_eq!(registry.callback_count(&id), 2);
    let snapshot = registry.snapshot();
    for call in snapshot.get(&id).unwrap().once_callbacks() {
        call().unwrap();
    }
    drop(snapshot);
    registry.retire_invoked();
    assert_eq!(*calls.borrow(), [2, 3]);
    assert!(registry.is_empty());
}

#[test]
fn untouched_once_owners_survive_other_owner_dispatch() {
    let ready = ElementId::new(6);
    let hidden = ElementId::new(7);
    let mut registry = HandlerRegistry::<Callback>::default();
    register(&mut registry, ready, || Ok(()));
    register(&mut registry, hidden, || Ok(()));
    let snapshot = registry.snapshot();
    for call in snapshot.get(&ready).unwrap().once_callbacks() {
        call().unwrap();
    }
    drop(snapshot);
    registry.retire_invoked();
    assert!(!registry.contains_key(&ready));
    assert_eq!(registry.callback_count(&hidden), 1);
}

#[test]
fn dropping_registry_cancels_surviving_snapshots() {
    let id = ElementId::new(8);
    let mut registry = HandlerRegistry::<Callback>::default();
    register(&mut registry, id, || Ok(()));
    let snapshot = registry.snapshot();
    drop(registry);
    assert_eq!(snapshot.get(&id).unwrap().callbacks().count(), 0);
}

#[test]
fn handler_scope_dies_with_its_exact_group_even_when_old_dispatch_views_survive() {
    let id = ElementId::new(1);
    let mut registry = HandlerRegistry::<dyn Fn()>::default();
    registry.register(id, Rc::new(Handler::new(|| {})));
    let old = registry.scope(id);
    assert!(old.is_alive());
    let old_snapshot = registry.snapshot();
    registry.remove(&id);
    assert!(!old.is_alive());
    registry.register(id, Rc::new(Handler::new(|| {})));
    let current = registry.scope(id);
    assert!(current.is_alive());
    assert!(!old.is_alive());
    let current_snapshot = registry.snapshot();
    drop(registry);
    assert!(!current.is_alive());
    drop((old_snapshot, current_snapshot));
}
#[test]
fn one_observer_can_retire_during_dispatch_without_cancelling_authored_callbacks() {
    let id = ElementId::new(9);
    let mut registry = HandlerRegistry::<dyn Fn()>::default();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let normal = calls.clone();
    registry.register(
        id,
        Rc::new(Handler::new(move || normal.borrow_mut().push(1))),
    );
    let active = Rc::new(Cell::new(true));
    let owned = calls.clone();
    registry.register(
        id,
        Rc::new(Handler::owned(
            move || owned.borrow_mut().push(2),
            active.clone(),
        )),
    );
    let lease = HandlerLease::new(registry.scope(id), active);
    let group = registry.scope(id);
    let snapshot = registry.snapshot();
    let mut dispatch = snapshot.get(&id).unwrap().callbacks();
    dispatch.next().unwrap()();
    drop(lease);
    registry.prune_retired(id);
    assert!(
        dispatch.next().is_none(),
        "retirement also invalidates the old immutable view"
    );
    assert!(group.is_alive());
    assert_eq!(registry.callback_count(&id), 1);
    for call in registry.snapshot().get(&id).unwrap().callbacks() {
        call();
    }
    assert_eq!(*calls.borrow(), [1, 1]);
}
#[test]
fn retired_observer_captures_drop_after_the_last_active_dispatch_view() {
    struct Capture(Rc<Cell<usize>>);
    impl Drop for Capture {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let id = ElementId::new(10);
    let mut registry = HandlerRegistry::<dyn Fn()>::default();
    let dropped = Rc::new(Cell::new(0));
    let captured = Capture(dropped.clone());
    let active = Rc::new(Cell::new(true));
    registry.register(
        id,
        Rc::new(Handler::owned(
            move || {
                let _ = &captured;
            },
            active.clone(),
        )),
    );
    let lease = HandlerLease::new(registry.scope(id), active);
    let snapshot = registry.snapshot();
    drop(lease);
    registry.prune_retired(id);
    assert!(!registry.contains_key(&id));
    assert_eq!(dropped.get(), 0);
    drop(snapshot);
    assert_eq!(dropped.get(), 1);
}
