use super::*;
use std::time::Duration;
fn owner(callbacks: &FrameCallbacks, count: Rc<Cell<usize>>) -> FrameCallbackOwner {
    callbacks.register(ElementId::new(1), Rc::new(Cell::new(false)), move || {
        count.set(count.get() + 1);
        Ok(())
    })
}
#[test]
fn delayed_frame_callback_does_not_fire_on_an_earlier_frame() {
    let callbacks = FrameCallbacks::default();
    let count = Rc::new(Cell::new(0));
    let owner = owner(&callbacks, count.clone());
    assert!(owner.trigger().request_after(Duration::from_secs(30)));
    callbacks.run().unwrap();
    assert_eq!(
        count.get(),
        0,
        "a delayed callback must not become an immediate frame callback"
    );
}
#[test]
fn an_unrepresentable_delay_preserves_the_previously_queued_request() {
    let callbacks = FrameCallbacks::default();
    let count = Rc::new(Cell::new(0));
    let owner = owner(&callbacks, count.clone());
    assert!(owner.trigger().request());
    assert!(!owner.trigger().request_after(Duration::MAX));
    callbacks.run().unwrap();
    assert_eq!(count.get(), 1);
}

#[test]
fn delay_uses_a_deadline_instead_of_continuous_frames_and_restarts_atomically() {
    let callbacks = FrameCallbacks::default();
    let count = Rc::new(Cell::new(0));
    let owner = owner(&callbacks, count.clone());
    let trigger = owner.trigger();
    trigger.request_after(Duration::from_secs(30));
    let first = callbacks.schedule(Instant::now());
    assert!(!first.ready);
    let deadline = first.next_wake.unwrap();
    assert!(callbacks.has_pending());
    assert!(!callbacks.has_ready());
    callbacks
        .run_at(deadline - Duration::from_nanos(1))
        .unwrap();
    assert_eq!(count.get(), 0);
    trigger.request_after(Duration::from_secs(60));
    let later = callbacks.schedule(Instant::now()).next_wake.unwrap();
    assert!(later > deadline);
    callbacks.run_at(deadline).unwrap();
    assert_eq!(count.get(), 0);
    callbacks.run_at(later).unwrap();
    assert_eq!(count.get(), 1);
    assert!(!callbacks.has_pending());
}
#[test]
fn immediate_request_brings_forward_a_delayed_delivery_and_owner_drop_cancels_its_deadline() {
    let callbacks = FrameCallbacks::default();
    let count = Rc::new(Cell::new(0));
    let owner = owner(&callbacks, count.clone());
    let trigger = owner.trigger();
    trigger.request_after(Duration::from_secs(60));
    trigger.request();
    trigger.request();
    callbacks.run().unwrap();
    assert_eq!(count.get(), 1);
    trigger.request_after(Duration::from_secs(60));
    drop(owner);
    assert!(!trigger.is_alive());
    assert!(!callbacks.has_pending());
    assert_eq!(callbacks.schedule(Instant::now()).next_wake, None);
    callbacks
        .run_at(Instant::now() + Duration::from_secs(120))
        .unwrap();
    assert_eq!(count.get(), 1);
}
#[test]
fn an_earlier_callback_can_cancel_a_due_request_already_copied_into_the_snapshot() {
    let callbacks = FrameCallbacks::default();
    let count = Rc::new(Cell::new(0));
    let owner = owner(&callbacks, count.clone());
    let trigger = owner.trigger();
    trigger.request_after(Duration::from_secs(30));
    let deadline = callbacks.schedule(Instant::now()).next_wake.unwrap();
    let cancel = callbacks.register(ElementId::new(2), Rc::new(Cell::new(false)), move || {
        trigger.cancel();
        Ok(())
    });
    cancel.trigger().request();
    callbacks.run_at(deadline).unwrap();
    assert_eq!(count.get(), 0);
    assert!(!callbacks.has_pending());
}
#[test]
fn zero_delay_requested_by_a_callback_waits_for_the_following_frame() {
    let callbacks = FrameCallbacks::default();
    let count = Rc::new(Cell::new(0));
    let output = count.clone();
    let slot = Rc::new(RefCell::new(None::<FrameCallbackTrigger>));
    let source = slot.clone();
    let owner = callbacks.register(ElementId::new(1), Rc::new(Cell::new(false)), move || {
        output.set(output.get() + 1);
        if output.get() == 1 {
            source
                .borrow()
                .as_ref()
                .unwrap()
                .request_after(Duration::ZERO);
        }
        Ok(())
    });
    slot.replace(Some(owner.trigger()));
    owner.trigger().request();
    callbacks.run().unwrap();
    assert_eq!(count.get(), 1);
    assert!(callbacks.has_ready());
    callbacks.run().unwrap();
    assert_eq!(count.get(), 2);
}
