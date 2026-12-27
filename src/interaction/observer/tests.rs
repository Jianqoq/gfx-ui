use super::*;
#[test]
fn observers_are_disabled_by_default_independent_and_respect_live_owner_availability() {
    let registry = PointerObservers::default();
    let points = Rc::new(RefCell::new(Vec::new()));
    let output = points.clone();
    let owner = registry.register(ElementId::new(1), move |point| {
        output.borrow_mut().push(point.position);
        Ok(())
    });
    notify(&registry, (4.0, 5.0), |_| true).unwrap();
    assert!(points.borrow().is_empty());
    let handle = owner.handle();
    handle.set_enabled(true);
    notify(&registry, (4.0, 5.0), |_| false).unwrap();
    assert!(points.borrow().is_empty());
    notify(&registry, (4.0, 5.0), |_| true).unwrap();
    assert_eq!(*points.borrow(), vec![(4.0, 5.0)]);
    handle.set_enabled(false);
    notify(&registry, (6.0, 7.0), |_| true).unwrap();
    assert_eq!(points.borrow().len(), 1);
}
#[test]
fn disabling_and_reenabling_a_copied_listener_waits_until_the_next_pointer_event() {
    let registry = PointerObservers::default();
    let next = Rc::new(RefCell::new(None::<PointerObserver>));
    let source = next.clone();
    let count = Rc::new(Cell::new(0));
    let output = count.clone();
    let once = Cell::new(false);
    let first = registry.register(ElementId::new(1), move |_| {
        if !once.replace(true) {
            let next = source.borrow();
            let handle = next.as_ref().unwrap();
            handle.set_enabled(false);
            handle.set_enabled(true);
        }
        Ok(())
    });
    let second = registry.register(ElementId::new(2), move |_| {
        output.set(output.get() + 1);
        Ok(())
    });
    next.replace(Some(second.handle()));
    first.handle().set_enabled(true);
    second.handle().set_enabled(true);
    notify(&registry, (0.0, 0.0), |_| true).unwrap();
    assert_eq!(count.get(), 0);
    notify(&registry, (0.0, 0.0), |_| true).unwrap();
    assert_eq!(count.get(), 1);
}
#[test]
fn an_error_or_panic_does_not_starve_independent_observers() {
    let registry = PointerObservers::default();
    let count = Rc::new(Cell::new(0));
    let output = count.clone();
    let error = registry.register(ElementId::new(1), |_| anyhow::bail!("rejected"));
    let panic = registry.register(ElementId::new(2), |_| panic!("observer panic"));
    let okay = registry.register(ElementId::new(3), move |_| {
        output.set(output.get() + 1);
        Ok(())
    });
    for handle in [error.handle(), panic.handle(), okay.handle()] {
        handle.set_enabled(true);
    }
    assert!(notify(&registry, (0.0, 0.0), |_| true).is_err());
    assert_eq!(count.get(), 1);
}
#[test]
fn retaining_a_handle_cannot_retain_callback_resources_after_owner_or_window_drop() {
    let registry = PointerObservers::default();
    let resource = Rc::new(());
    let weak = Rc::downgrade(&resource);
    let owner = registry.register(ElementId::new(1), move |_| {
        let _ = &resource;
        Ok(())
    });
    let handle = owner.handle();
    handle.set_enabled(true);
    drop(owner);
    assert!(weak.upgrade().is_none());
    assert!(!handle.is_alive());
    assert!(!handle.set_enabled(true));
    assert!(registry.0.borrow().is_empty());
    let owner = registry.register(ElementId::new(2), |_| Ok(()));
    let handle = owner.handle();
    handle.set_enabled(true);
    drop(registry);
    assert!(!handle.is_alive());
}

fn notify(
    registry: &PointerObservers,
    point: (f32, f32),
    available: impl Fn(ElementId) -> bool,
) -> crate::errors::Result<()> {
    let tree = crate::layout::LayoutTree::new();
    registry.notify(
        WindowPointer::new(
            point,
            None,
            &tree,
            &[],
            crate::input::ModifiersState::empty(),
        ),
        available,
    )
}
#[test]
fn pointer_ancestry_uses_the_actual_frontmost_hit_instead_of_guessing_from_bounds() {
    let mut tree = crate::layout::LayoutTree::new();
    let root = tree.new_leaf(Default::default()).unwrap();
    let overlay = tree.new_leaf(Default::default()).unwrap();
    let covered = tree.new_leaf(Default::default()).unwrap();
    let label = tree.new_leaf(Default::default()).unwrap();
    tree.set_children(root, &[covered, overlay]).unwrap();
    tree.set_children(overlay, &[label]).unwrap();
    let event = WindowPointer::new(
        (10.0, 10.0),
        Some(label),
        &tree,
        &[],
        crate::input::ModifiersState::empty(),
    );
    assert!(event.is_within(label));
    assert!(event.is_within(overlay));
    assert!(event.is_within(root));
    assert!(!event.is_within(covered));
    assert!(
        !WindowPointer::new(
            (10.0, 10.0),
            None,
            &tree,
            &[],
            crate::input::ModifiersState::empty()
        )
        .is_within(root)
    );
}

#[test]
fn button_observation_preserves_borrowed_snapshot_and_is_independent_of_moves() {
    use crate::input::MouseButton;
    let moves = PointerObservers::default();
    let buttons = PointerButtonObservers::default();
    let move_count = Rc::new(Cell::new(0));
    let output = move_count.clone();
    let move_owner = moves.register(ElementId::new(1), move |_| {
        output.set(output.get() + 1);
        Ok(())
    });
    move_owner.handle().set_enabled(true);
    let held = [MouseButton::Left, MouseButton::Other(500)];
    let address = held.as_ptr() as usize;
    let count = Rc::new(Cell::new(0));
    let output = count.clone();
    let owner = buttons.register(ElementId::new(2), move |event| {
        assert_eq!(
            event.change,
            PointerButtonChange::Released {
                button: MouseButton::Right,
                last: false
            }
        );
        assert_eq!(
            event.pointer.buttons,
            [MouseButton::Left, MouseButton::Other(500)]
        );
        assert_eq!(event.pointer.buttons.as_ptr() as usize, address);
        assert_eq!(event.pointer.position, (30., 40.));
        assert_eq!(event.pointer.target, None);
        assert_eq!(
            event.pointer.modifiers,
            crate::input::ModifiersState::CONTROL | crate::input::ModifiersState::SHIFT
        );
        output.set(output.get() + 1);
        Ok(())
    });
    let tree = crate::layout::LayoutTree::new();
    let event = PointerButtonEvent {
        pointer: WindowPointer::new(
            (30., 40.),
            None,
            &tree,
            &held,
            crate::input::ModifiersState::CONTROL | crate::input::ModifiersState::SHIFT,
        ),
        change: PointerButtonChange::Released {
            button: MouseButton::Right,
            last: false,
        },
    };
    buttons.notify(event, |_| true).unwrap();
    assert_eq!(count.get(), 0, "button observers start disabled");
    owner.handle().set_enabled(true);
    buttons.notify(event, |_| true).unwrap();
    assert_eq!(count.get(), 1);
    assert_eq!(move_count.get(), 0);
    notify(&moves, (0., 0.), |_| true).unwrap();
    assert_eq!(move_count.get(), 1);
    assert_eq!(count.get(), 1);
}
#[test]
fn button_cleanup_runs_independent_observers_after_failures_and_retires_owned_resources() {
    let registry = PointerButtonObservers::default();
    let error = registry.register(ElementId::new(1), |_| anyhow::bail!("button rejection"));
    let panic = registry.register(ElementId::new(2), |_| panic!("button panic"));
    let resource = Rc::new(());
    let weak = Rc::downgrade(&resource);
    let count = Rc::new(Cell::new(0));
    let output = count.clone();
    let owner = registry.register(ElementId::new(3), move |event| {
        let _ = &resource;
        assert!(event.pointer.buttons.is_empty());
        assert_eq!(
            event.change,
            PointerButtonChange::Cancelled { button: None }
        );
        output.set(output.get() + 1);
        Ok(())
    });
    let handle = owner.handle();
    for h in [error.handle(), panic.handle(), handle.clone()] {
        h.set_enabled(true);
    }
    let tree = crate::layout::LayoutTree::new();
    let event = PointerButtonEvent {
        pointer: WindowPointer::new(
            (0., 0.),
            None,
            &tree,
            &[],
            crate::input::ModifiersState::empty(),
        ),
        change: PointerButtonChange::Cancelled { button: None },
    };
    assert!(registry.notify(event, |_| true).is_err());
    assert_eq!(count.get(), 1);
    drop(owner);
    assert!(weak.upgrade().is_none());
    assert!(!handle.is_alive());
    assert!(!handle.set_enabled(true));
    drop(registry);
    assert!(!error.handle().is_alive());
}
#[test]
fn reenabled_button_listener_cannot_receive_a_stale_copied_transition() {
    let registry = PointerButtonObservers::default();
    let next = Rc::new(RefCell::new(None::<PointerButtonObserver>));
    let source = next.clone();
    let once = Cell::new(false);
    let first = registry.register(ElementId::new(1), move |_| {
        if !once.replace(true) {
            let handle = source.borrow().as_ref().unwrap().clone();
            handle.set_enabled(false);
            handle.set_enabled(true);
        }
        Ok(())
    });
    let count = Rc::new(Cell::new(0));
    let output = count.clone();
    let second = registry.register(ElementId::new(2), move |_| {
        output.set(output.get() + 1);
        Ok(())
    });
    next.replace(Some(second.handle()));
    first.handle().set_enabled(true);
    second.handle().set_enabled(true);
    let tree = crate::layout::LayoutTree::new();
    let event = PointerButtonEvent {
        pointer: WindowPointer::new(
            (0., 0.),
            None,
            &tree,
            &[],
            crate::input::ModifiersState::empty(),
        ),
        change: PointerButtonChange::Cancelled { button: None },
    };
    registry.notify(event, |_| true).unwrap();
    assert_eq!(count.get(), 0);
    registry.notify(event, |_| true).unwrap();
    assert_eq!(count.get(), 1);
}
