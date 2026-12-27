//! A computation is owned by its registered inputs; retained dispatches cannot keep it active.
use super::super::{
    WatchHandle,
    watch::{Callback, NotificationNode},
};
use fxhash::FxHashMap;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
pub(super) struct Computation(Rc<()>);

impl Computation {
    pub(super) fn callback<T: 'static>(
        &self,
        compute: impl Fn() -> T + 'static,
        publish: impl Fn(T) + 'static,
    ) -> Callback {
        let owner = Rc::downgrade(&self.0);
        Rc::new(move || {
            if owner.upgrade().is_none() {
                return;
            }
            let value = compute();
            if owner.upgrade().is_some() {
                publish(value);
            }
        })
    }
}

struct Registration {
    // Release the producer identity before handle cleanup can drop user captures.
    _computation: Computation,
    handle: WatchHandle,
}

#[derive(Default)]
struct BindingSet {
    registrations: RefCell<FxHashMap<usize, Registration>>,
}

impl Drop for BindingSet {
    fn drop(&mut self) {
        for registration in self.registrations.get_mut().values() {
            registration.handle.retire_binding();
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Bindings(Rc<BindingSet>);

impl Bindings {
    pub(super) fn insert(
        &self,
        source: &Rc<NotificationNode>,
        target: &Rc<NotificationNode>,
        callback: Callback,
        computation: Computation,
    ) {
        // Validate and register before replacement: a rejected cycle preserves the old value
        // and inputs. Every source retains its own registration even for a shared computation.
        let handle = source.watch_binding(target, callback, None);
        let retired = self.0.registrations.borrow_mut().insert(
            source.id(),
            Registration {
                _computation: computation,
                handle,
            },
        );
        drop(retired);
    }

    pub(super) fn clear(&self) {
        let retired = self.0.registrations.take();
        // Invalidate every edge before any captured value is dropped or can reenter the graph.
        for registration in retired.values() {
            registration.handle.retire_binding();
        }
        drop(retired);
    }
}
