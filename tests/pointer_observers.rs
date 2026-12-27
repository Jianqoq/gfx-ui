use gfx_ui::{build::Widget, elements::Rect, testing::with_build_context};
use std::{cell::RefCell, rc::Rc};

#[test]
fn pointer_registrations_retire_with_the_actual_owner_and_release_callbacks() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let moves_resource = Rc::new(());
        let buttons_resource = Rc::new(());
        let moves_weak = Rc::downgrade(&moves_resource);
        let buttons_weak = Rc::downgrade(&buttons_resource);
        let moves = ctx
            .pointer_observer(owner.id(), move |_| {
                let _ = &moves_resource;
                Ok(())
            })
            .unwrap();
        let buttons = ctx
            .pointer_button_observer(owner.id(), move |_| {
                let _ = &buttons_resource;
                Ok(())
            })
            .unwrap();
        assert!(moves.is_alive());
        assert!(buttons.is_alive());
        assert!(!moves.is_enabled());
        assert!(!buttons.is_enabled());
        moves.set_enabled(true);
        buttons.set_enabled(true);
        owner.drop_widget(ctx).unwrap();
        assert!(moves_weak.upgrade().is_none());
        assert!(buttons_weak.upgrade().is_none());
        assert!(!moves.is_alive());
        assert!(!buttons.is_alive());
        assert!(!moves.set_enabled(true));
        assert!(!buttons.set_enabled(true));
    });
}
#[test]
fn rejected_pointer_observer_owners_cannot_retain_the_rejected_callback() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        owner.drop_widget(ctx).unwrap();
        let resource = Rc::new(());
        let weak = Rc::downgrade(&resource);
        assert!(
            ctx.pointer_button_observer(id, move |_| {
                let _ = &resource;
                Ok(())
            })
            .is_err()
        );
        assert!(weak.upgrade().is_none());
    });
}
#[test]
fn retained_button_handles_cannot_keep_window_callbacks_alive() {
    let retained = RefCell::new(None);
    let resource = Rc::new(());
    let weak = Rc::downgrade(&resource);
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let observer = ctx
            .pointer_button_observer(owner.id(), move |_| {
                let _ = &resource;
                Ok(())
            })
            .unwrap();
        observer.set_enabled(true);
        retained.replace(Some(observer));
    });
    let handle = retained.borrow();
    let handle = handle.as_ref().unwrap();
    assert!(!handle.is_alive());
    assert!(!handle.is_enabled());
    assert!(!handle.set_enabled(true));
    assert!(weak.upgrade().is_none());
}
