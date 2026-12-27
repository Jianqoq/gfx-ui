use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use rustc_hash::{FxHashMap, FxHashSet};
use slotmap::SlotMap;

use super::{Subscription, batch, subscription::Subscriber};
use crate::{ids::ElementId, utils::flags::flag::Flag};

pub(super) type Callback = Rc<dyn Fn()>;

pub(super) trait BindingLifetime {
    fn is_active(&self) -> bool;
}

pub(super) struct BindingTarget {
    node: Weak<NotificationNode>,
    active: Cell<bool>,
    lifetime: Option<Rc<dyn BindingLifetime>>,
}

impl BindingTarget {
    pub(super) fn is_live(&self) -> bool {
        self.active.get() && self.lifetime.as_ref().is_none_or(|scope| scope.is_active())
    }

    pub(super) fn upgrade(&self) -> Option<Rc<NotificationNode>> {
        if !self.is_live() {
            return None;
        }
        self.node.upgrade()
    }

    fn retire(&self) {
        self.active.set(false);
    }
}

/// An owned, type-erased input to [`super::Derived::computed`] or
/// [`super::DerivedCell::computed`]. Create it with a state's `dependency()` method.
#[derive(Clone)]
pub struct Dependency(pub(super) Rc<NotificationNode>);

/// Drop-owned registration. Ordinary observers finish their current dispatch snapshot; derived
/// bindings retire immediately, including callbacks already captured by a dispatch or batch.
#[derive(Default)]
pub struct WatchHandle {
    cleanup: Option<Box<dyn FnOnce()>>,
    binding: Option<Rc<BindingTarget>>,
}
impl WatchHandle {
    fn new(cleanup: impl FnOnce() + 'static, binding: Option<Rc<BindingTarget>>) -> Self {
        Self {
            cleanup: Some(Box::new(cleanup)),
            binding,
        }
    }

    pub(super) fn retire_binding(&self) {
        if let Some(binding) = &self.binding {
            binding.retire();
        }
    }
}
impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.retire_binding();
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}

slotmap::new_key_type! { struct WatcherId; }

#[derive(Clone)]
pub(super) struct Watcher {
    pub(super) callback: Callback,
    pub(super) target: Option<Rc<BindingTarget>>,
}

impl Watcher {
    fn is_live(&self) -> bool {
        self.target.as_ref().is_none_or(|target| target.is_live())
    }
}

#[derive(Default)]
pub(super) struct WatcherRegistry {
    entries: SlotMap<WatcherId, Watcher>,
    order: Vec<WatcherId>,
    dispatch: Rc<[Watcher]>,
}
impl WatcherRegistry {
    fn insert(&mut self, watcher: Watcher) -> (WatcherId, Rc<[Watcher]>) {
        let id = self.entries.insert(watcher);
        self.order.push(id);
        (id, self.rebuild_dispatch())
    }
    fn remove(&mut self, id: WatcherId) -> Rc<[Watcher]> {
        // Only the drop-owned cleanup for this ID removes it. Retired captures remain in the
        // old dispatch until the caller releases the registry borrow.
        drop(self.entries.remove(id));
        self.order.retain(|candidate| *candidate != id);
        self.rebuild_dispatch()
    }
    pub(super) fn dispatch(&self) -> Rc<[Watcher]> {
        self.dispatch.clone()
    }
    fn rebuild_dispatch(&mut self) -> Rc<[Watcher]> {
        // SlotMap iteration follows storage slots, whose reuse can place a new observer before
        // older ones. Preserve registration order independently of reusable identity storage.
        let next = self
            .order
            .iter()
            .map(|id| self.entries[*id].clone())
            .collect::<Vec<_>>()
            .into();
        std::mem::replace(&mut self.dispatch, next)
    }
}

/// Values remain generic; notification ownership and dependency edges do not. This lets a batch
/// retain state notifications without adding a `'static` bound to ordinary reads and writes.
#[derive(Default)]
pub(super) struct NotificationNode {
    pub(super) revision: Cell<u64>,
    subscribers: Rc<RefCell<FxHashMap<ElementId, Subscriber>>>,
    pub(super) watchers: RefCell<WatcherRegistry>,
}
impl NotificationNode {
    pub(super) fn id(self: &Rc<Self>) -> usize {
        Rc::as_ptr(self) as usize
    }

    pub(super) fn notify(self: &Rc<Self>) {
        // Values commit before observer delivery, including inside a notification batch.
        self.revision.set(
            self.revision
                .get()
                .checked_add(1)
                .expect("state publication revision space is not exhausted"),
        );
        if batch::enqueue(self) {
            return;
        }
        self.mark_dirty();
        // Keep synchronous notifications allocation-free. Ordinary watcher removal affects the
        // next dispatch; retired bindings cancel immediately. No registry borrow crosses callbacks.
        let snapshot = self.watchers.borrow().dispatch();
        for watcher in snapshot.iter() {
            if watcher.is_live() {
                (watcher.callback)();
            }
        }
    }

    pub(super) fn mark_dirty(&self) {
        self.subscribers.borrow_mut().retain(|_, sub| {
            let Some(dirty) = sub.dirty.upgrade() else {
                return false;
            };
            let mut flags = dirty.get();
            for flag in sub.dirty_flags.keys() {
                flags.add(*flag);
            }
            dirty.set(flags);
            if let Some(redraw) = sub.redraw_signal.upgrade() {
                redraw.set(true);
            }
            true
        });
    }

    pub(super) fn watch(self: &Rc<Self>, callback: Callback) -> WatchHandle {
        self.register(Watcher {
            callback,
            target: None,
        })
    }

    pub(super) fn watch_binding(
        self: &Rc<Self>,
        target: &Rc<Self>,
        callback: Callback,
        lifetime: Option<Rc<dyn BindingLifetime>>,
    ) -> WatchHandle {
        // Reject invalid graphs at binding time, before publishing or changing either value.
        // Following weak metadata edges is iterative so deeply nested derived chains are safe.
        let mut pending = vec![target.clone()];
        let mut visited = FxHashSet::default();
        while let Some(node) = pending.pop() {
            assert!(
                !Rc::ptr_eq(&node, self),
                "reactive bindings cannot form a dependency cycle"
            );
            if visited.insert(node.id()) {
                let snapshot = node.watchers.borrow().dispatch();
                pending.extend(
                    snapshot
                        .iter()
                        .filter_map(|watch| watch.target.as_ref()?.upgrade()),
                );
            }
        }
        self.register(Watcher {
            callback,
            target: Some(Rc::new(BindingTarget {
                node: Rc::downgrade(target),
                active: Cell::new(true),
                lifetime,
            })),
        })
    }

    fn register(self: &Rc<Self>, watcher: Watcher) -> WatchHandle {
        let binding = watcher.target.clone();
        let (id, retired) = self.watchers.borrow_mut().insert(watcher);
        drop(retired);
        let node = self.clone();
        WatchHandle::new(
            move || {
                let retired = node.watchers.borrow_mut().remove(id);
                // A callback may own another handle into this same registry.
                drop(retired);
            },
            binding,
        )
    }

    pub(super) fn subscribe(
        &self,
        id: ElementId,
        flag: Rc<Cell<Flag>>,
        redraw_signal: Rc<Cell<bool>>,
        dirty_flag: Flag,
    ) -> Subscription {
        self.subscribers
            .borrow_mut()
            .entry(id)
            .and_modify(|sub| {
                sub.dirty = Rc::downgrade(&flag);
                sub.redraw_signal = Rc::downgrade(&redraw_signal);
                *sub.dirty_flags.entry(dirty_flag).or_insert(0) += 1;
            })
            .or_insert_with(|| Subscriber {
                dirty: Rc::downgrade(&flag),
                redraw_signal: Rc::downgrade(&redraw_signal),
                dirty_flags: FxHashMap::from_iter([(dirty_flag, 1)]),
            });
        Subscription::new(self.subscribers.clone(), id, dirty_flag)
    }
}
