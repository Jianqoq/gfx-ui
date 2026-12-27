//! Immutable dispatch views with explicit owner cancellation.
//!
//! Registrations copy only when dispatch currently shares the affected map/list. Ordinary
//! notifications clone one Rc, and cancellation invalidates every older view of that owner.
use crate::ids::ElementId;
use fxhash::FxHashMap;
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

/// A weak lifetime marker for the current handler group at one owner/event kind.
/// It does not retain callbacks and becomes dead on removal/replacement or window teardown.
#[derive(Clone, Default)]
pub struct HandlerScope(Weak<Cell<bool>>);
impl HandlerScope {
    pub fn is_alive(&self) -> bool {
        self.0.upgrade().is_some_and(|active| active.get())
    }
}

/// One optional observer's lifetime, independent of the owner's other event callbacks.
pub(crate) struct HandlerLease {
    scope: HandlerScope,
    active: Rc<Cell<bool>>,
}
impl HandlerLease {
    pub(super) fn new(scope: HandlerScope, active: Rc<Cell<bool>>) -> Self {
        Self { scope, active }
    }
    pub(crate) fn is_alive(&self) -> bool {
        self.scope.is_alive() && self.active.get()
    }
}
impl Drop for HandlerLease {
    fn drop(&mut self) {
        self.active.set(false);
    }
}

pub(crate) struct Handler<C: ?Sized> {
    invoked: Cell<bool>,
    lease: Option<Rc<Cell<bool>>>,
    callback: C,
}

impl<C> Handler<C> {
    pub(crate) fn new(callback: C) -> Self {
        Self {
            invoked: Cell::new(false),
            lease: None,
            callback,
        }
    }
    pub(super) fn owned(callback: C, active: Rc<Cell<bool>>) -> Self {
        Self {
            invoked: Cell::new(false),
            lease: Some(active),
            callback,
        }
    }
}
impl<C: ?Sized> Handler<C> {
    fn is_active(&self) -> bool {
        self.lease.as_ref().is_none_or(|active| active.get())
    }
}

pub(crate) struct HandlerList<C: ?Sized> {
    active: Rc<Cell<bool>>,
    has_owned: bool,
    handlers: Rc<Vec<Rc<Handler<C>>>>,
}

impl<C: ?Sized> Default for HandlerList<C> {
    fn default() -> Self {
        Self {
            active: Rc::new(Cell::new(true)),
            has_owned: false,
            handlers: Rc::new(Vec::new()),
        }
    }
}

impl<C: ?Sized> Clone for HandlerList<C> {
    fn clone(&self) -> Self {
        Self {
            active: self.active.clone(),
            has_owned: self.has_owned,
            handlers: self.handlers.clone(),
        }
    }
}

impl<C: ?Sized> HandlerList<C> {
    pub(crate) fn len(&self) -> usize {
        if self.has_owned {
            self.handlers
                .iter()
                .filter(|handler| handler.is_active())
                .count()
        } else {
            self.handlers.len()
        }
    }

    pub(crate) fn callbacks(&self) -> impl Iterator<Item = &C> {
        self.handlers
            .iter()
            .take_while(|_| self.active.get())
            .filter(|handler| handler.is_active())
            .map(|handler| &handler.callback)
    }

    /// Claim immediately before invocation. An error retires that attempted callback, while
    /// callbacks not reached by the dispatcher remain registered for the next notification.
    pub(crate) fn once_callbacks(&self) -> impl Iterator<Item = &C> {
        self.handlers
            .iter()
            .take_while(|_| self.active.get())
            .filter(|handler| handler.is_active())
            .filter_map(|handler| (!handler.invoked.replace(true)).then_some(&handler.callback))
    }
}

pub(crate) struct HandlerRegistry<C: ?Sized> {
    entries: Rc<FxHashMap<ElementId, HandlerList<C>>>,
}

impl<C: ?Sized> Default for HandlerRegistry<C> {
    fn default() -> Self {
        Self {
            entries: Rc::new(FxHashMap::default()),
        }
    }
}

impl<C: ?Sized> HandlerRegistry<C> {
    pub(crate) fn register(&mut self, id: ElementId, callback: Rc<Handler<C>>) {
        let list = Rc::make_mut(&mut self.entries).entry(id).or_default();
        list.has_owned |= callback.lease.is_some();
        Rc::make_mut(&mut list.handlers).push(callback);
    }

    pub(crate) fn scope(&self, id: ElementId) -> HandlerScope {
        HandlerScope(
            self.entries
                .get(&id)
                .map(|list| Rc::downgrade(&list.active))
                .unwrap_or_default(),
        )
    }

    pub(crate) fn get(&self, id: &ElementId) -> Option<&HandlerList<C>> {
        self.entries.get(id)
    }
    pub(crate) fn keys(&self) -> impl Iterator<Item = &ElementId> {
        self.entries.keys()
    }
    pub(crate) fn contains_key(&self, id: &ElementId) -> bool {
        self.entries.get(id).is_some_and(|list| list.len() != 0)
    }
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn callback_count(&self, id: &ElementId) -> usize {
        self.get(id).map_or(0, HandlerList::len)
    }

    pub(crate) fn remove(&mut self, id: &ElementId) {
        if let Some(list) = self.entries.get(id) {
            list.active.set(false);
            Rc::make_mut(&mut self.entries).remove(id);
        }
    }

    pub(crate) fn snapshot(&self) -> HandlerSnapshot<C> {
        HandlerSnapshot {
            entries: self.entries.clone(),
        }
    }

    pub(crate) fn prune_retired(&mut self, id: ElementId) {
        if !self
            .entries
            .get(&id)
            .is_some_and(|list| list.handlers.iter().any(|handler| !handler.is_active()))
        {
            return;
        }
        let entries = Rc::make_mut(&mut self.entries);
        let list = entries.get_mut(&id).unwrap();
        Rc::make_mut(&mut list.handlers).retain(|handler| handler.is_active());
        list.has_owned = list.handlers.iter().any(|handler| handler.lease.is_some());
        if list.handlers.is_empty() {
            list.active.set(false);
            entries.remove(&id);
        }
    }

    pub(crate) fn retire_invoked(&mut self) {
        if !self
            .entries
            .values()
            .any(|list| list.handlers.iter().any(|handler| handler.invoked.get()))
        {
            return;
        }
        Rc::make_mut(&mut self.entries).retain(|_, list| {
            if list.handlers.iter().any(|handler| handler.invoked.get()) {
                Rc::make_mut(&mut list.handlers).retain(|handler| !handler.invoked.get());
            }
            let keep = !list.handlers.is_empty();
            if !keep {
                list.active.set(false);
            }
            keep
        });
    }
}

impl<C: ?Sized> Drop for HandlerRegistry<C> {
    fn drop(&mut self) {
        for list in self.entries.values() {
            list.active.set(false);
        }
    }
}

pub(crate) struct HandlerSnapshot<C: ?Sized> {
    entries: Rc<FxHashMap<ElementId, HandlerList<C>>>,
}

impl<C: ?Sized> HandlerSnapshot<C> {
    pub(crate) fn get(&self, id: &ElementId) -> Option<&HandlerList<C>> {
        self.entries.get(id)
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&ElementId, &HandlerList<C>)> {
        self.entries.iter()
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests;
