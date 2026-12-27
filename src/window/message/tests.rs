use super::*;

#[test]
fn unregistered_messages_are_errors_and_do_not_arm_the_wake_gate() {
    crate::testing::with_message_bus::<u32, _>(|sender, receiver| {
        let error = sender.send("unregistered").unwrap_err();
        assert!(
            matches!(error.downcast_ref::<AppError>(), Some(AppError::MessageTypeNotRegistered(id)) if *id == TypeId::of::<&str>())
        );
        assert!(!sender.wake_pending.load(Ordering::Acquire));
        sender.send(7_u32).unwrap();
        assert_eq!(receiver.try_recv::<u32>().unwrap(), 7);
    });
}

#[test]
fn registration_is_typed_and_duplicate_registration_preserves_queued_messages() {
    let event_loop =
        crate::window::platform_event_loop::NativeEventLoop::<AppEvent>::new().unwrap();
    let mut builder = MessageBusBuilder::new();
    builder
        .register::<u32>()
        .register::<String>()
        .register::<u32>();
    let (sender, receiver) =
        builder.build(event_loop.create_proxy(), AutomationChangeHub::default());
    assert!(sender.has_type::<u32>() && receiver.has_type::<u32>());
    assert!(!sender.has_type::<i32>() && !receiver.has_type::<i32>());
    sender.send(1_u32).unwrap();
    sender.send("separate".to_owned()).unwrap();
    sender.send(2_u32).unwrap();
    assert_eq!(receiver.try_recv::<String>().unwrap(), "separate");
    assert_eq!(receiver.try_recv::<u32>().unwrap(), 1);
    assert_eq!(receiver.try_recv::<u32>().unwrap(), 2);
    receiver.begin_dispatch_cycle();
    drop(receiver);
    let error = sender.send(3_u32).unwrap_err();
    assert!(matches!(
        error.downcast_ref::<AppError>(),
        Some(AppError::MessageSend(_))
    ));
    assert!(!sender.wake_pending.load(Ordering::Acquire));
}

#[test]
fn one_dispatch_drains_only_its_initial_message_snapshot() {
    let (sender, receiver) = channel::unbounded();
    sender.send(1).unwrap();
    let mut values = Vec::new();

    let drained = drain_channel(&receiver, |value| {
        values.push(value);
        if value == 1 {
            sender.send(2).unwrap();
        }
        Ok(())
    })
    .unwrap();

    assert_eq!(drained, 1);
    assert_eq!(values, [1]);
    assert_eq!(receiver.try_recv(), Ok(2));
}
