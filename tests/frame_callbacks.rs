use gfx_ui::{
    build::{BuildContext, FrameCallbackTrigger, Widget},
    elements::Rect,
    testing::{semantic_snapshot, with_build_context},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
fn frame(root: &mut Rect, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
    semantic_snapshot(root, ctx, (320.0, 240.0))?;
    Ok(())
}
#[test]
fn reusable_next_frame_requests_coalesce_cancel_and_retire_with_the_owner() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        let count = Rc::new(Cell::new(0));
        let out = count.clone();
        let callback = ctx
            .frame_callback(root.id(), move || {
                out.set(out.get() + 1);
                Ok(())
            })
            .unwrap();
        assert!(callback.request());
        assert!(callback.request());
        assert_eq!(count.get(), 0);
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 1);
        callback.request();
        callback.cancel();
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 1);
        callback.request();
        root.drop_widget(ctx).unwrap();
        assert!(!callback.is_alive());
        assert!(!callback.request());
        let mut next = Rect::build(ctx).unwrap();
        frame(&mut next, ctx).unwrap();
        assert_eq!(count.get(), 1);
    });
}
#[test]
fn requests_made_inside_a_frame_callback_wait_for_the_following_frame() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        let count = Rc::new(Cell::new(0));
        let handle = Rc::new(RefCell::new(None::<FrameCallbackTrigger>));
        let repeat = handle.clone();
        let out = count.clone();
        let callback = ctx
            .frame_callback(root.id(), move || {
                out.set(out.get() + 1);
                if out.get() < 2 {
                    repeat.borrow().as_ref().unwrap().request();
                }
                Ok(())
            })
            .unwrap();
        *handle.borrow_mut() = Some(callback.clone());
        callback.request();
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 1);
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 2);
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 2);
    });
}
#[test]
fn cancel_and_rerequest_cannot_use_an_older_frame_reservation() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        let count = Rc::new(Cell::new(0));
        let out = count.clone();
        let later = ctx
            .frame_callback(root.id(), move || {
                out.set(out.get() + 1);
                Ok(())
            })
            .unwrap();
        let target = later.clone();
        let first = ctx
            .frame_callback(root.id(), move || {
                target.cancel();
                target.request();
                Ok(())
            })
            .unwrap();
        first.request();
        later.request();
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 0);
        frame(&mut root, ctx).unwrap();
        assert_eq!(count.get(), 1);
    });
}

#[test]
fn retained_handles_cannot_keep_window_callback_resources_alive() {
    struct Resource(Rc<Cell<bool>>);
    impl Drop for Resource {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let released = Rc::new(Cell::new(false));
    let retained = Rc::new(RefCell::new(None::<FrameCallbackTrigger>));
    let output = retained.clone();
    let flag = released.clone();
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let resource = Resource(flag);
        let callback = ctx
            .frame_callback(owner.id(), move || {
                let _ = &resource;
                Ok(())
            })
            .unwrap();
        *output.borrow_mut() = Some(callback);
    });
    assert!(!retained.borrow().as_ref().unwrap().is_alive());
    assert!(
        released.get(),
        "an external trigger retained a dead window's application callback"
    );
}
#[test]
fn callbacks_drain_after_errors_and_panics_and_are_consumed_only_once() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        let called = Rc::new(Cell::new(false));
        let output = called.clone();
        let first = ctx
            .frame_callback(root.id(), || anyhow::bail!("expected frame failure"))
            .unwrap();
        let second = ctx
            .frame_callback(root.id(), || panic!("expected frame panic"))
            .unwrap();
        let third = ctx
            .frame_callback(root.id(), move || {
                output.set(true);
                Ok(())
            })
            .unwrap();
        first.request();
        second.request();
        third.request();
        assert!(frame(&mut root, ctx).is_err());
        assert!(called.get());
        frame(&mut root, ctx).unwrap();
    });
}
#[test]
fn rejected_owners_and_actual_owner_removal_release_caller_resources() {
    struct Resource(Rc<Cell<bool>>);
    impl Drop for Resource {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        let id = root.id();
        root.drop_widget(ctx).unwrap();
        let dropped = Rc::new(Cell::new(false));
        let resource = Resource(dropped.clone());
        assert!(
            ctx.frame_callback(id, move || {
                let _ = &resource;
                Ok(())
            })
            .is_err()
        );
        assert!(dropped.get());
        let mut owner = Rect::build(ctx).unwrap();
        let released = Rc::new(Cell::new(false));
        let resource = Resource(released.clone());
        let callback = ctx
            .frame_callback(owner.id(), move || {
                let _ = &resource;
                Ok(())
            })
            .unwrap();
        owner.drop_widget(ctx).unwrap();
        assert!(released.get());
        assert!(!callback.is_alive());
    });
}
