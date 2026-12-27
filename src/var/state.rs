use super::{
    Dependency, Derived, DerivedCell, Subscription, Variable, VariableCell, WatchHandle,
    watch::NotificationNode,
};
use crate::{ids::ElementId, utils::flags::flag::Flag};
use std::{
    cell::{Cell, Ref, RefCell},
    rc::Rc,
};

#[derive(Default)]
/// Shared reactive state for `Copy` values.
///
/// `StateCell` is used for cheap copyable values such as `Color`, `f32`, and
/// booleans. Most bound properties store an `Rc<Cell<T>>` returned by
/// [`StateCell::get`]; framework-owned state such as an element transform may retain the
/// `StateCell` itself so it can also be updated directly.
///
/// Updating the value with [`StateCell::set`] marks all live subscribers dirty.
pub struct StateCell<T> {
    value: Rc<Cell<T>>,
    pub(super) node: Rc<NotificationNode>,
}

impl<T> Clone for StateCell<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            node: self.node.clone(),
        }
    }
}

impl<T: Copy> StateCell<T> {
    /// Create a new reactive state source.
    pub fn new(value: T) -> Self {
        Self {
            value: Rc::new(Cell::new(value)),
            node: Rc::new(NotificationNode::default()),
        }
    }
    /// Return the shared value cell used by bound element properties.
    ///
    /// Rendering reads through this `Rc<Cell<T>>`. Because the `Rc` is shared,
    /// a later [`StateCell::set`] is visible to every currently bound property.
    pub fn get(&self) -> Rc<Cell<T>> {
        self.value.clone()
    }

    /// Return the current value directly.
    pub fn get_val(&self) -> T {
        self.value.get()
    }

    /// Set the value and mark all live subscribers dirty.
    ///
    /// Dead subscribers are removed lazily. If an element was destroyed, its
    /// `dirty` flag can no longer be upgraded from `Weak` to `Rc`, so `retain`
    /// drops that entry.
    pub fn set(&self, value: T) {
        self.value.set(value);
        self.node.notify();
    }

    /// Set the value only when it differs from the current value.
    ///
    /// This avoids marking subscribers dirty and running watchers for no-op
    /// assignments.
    pub fn set_if_changed(&self, value: T)
    where
        T: PartialEq,
    {
        if self.value.get() != value {
            self.set(value);
        }
    }

    /// Create a derived `Copy` value from this state.
    pub fn map<U: Copy + 'static>(&self, compute: impl Fn(T) -> U + 'static) -> DerivedCell<U>
    where
        T: 'static,
    {
        let source = self.clone();
        DerivedCell::computed([self.dependency()], move || compute(source.get_val()))
    }

    /// Create a derived non-`Copy` value from this state.
    pub fn map_state<U: 'static>(&self, compute: impl Fn(T) -> U + 'static) -> Derived<U>
    where
        T: 'static,
    {
        let source = self.clone();
        Derived::computed([self.dependency()], move || compute(source.get_val()))
    }

    /// Register a callback that runs whenever the state is updated.
    ///
    /// The returned handle owns the watcher registration. Dropping the handle
    /// removes the callback.
    pub fn watch(&self, callback: impl Fn(T) + 'static) -> WatchHandle
    where
        T: 'static,
    {
        let value = self.value.clone();
        self.node.watch(Rc::new(move || callback(value.get())))
    }

    /// Publication revision shared by clones. Advances before observers/batches run;
    /// no-op `set_if_changed` does not advance it. Not a value hash or cross-source identity.
    pub fn revision(&self) -> u64 {
        self.node.revision.get()
    }

    /// A dependency for a multi-source computed value. List every state read by its compute closure.
    pub fn dependency(&self) -> Dependency {
        Dependency(self.node.clone())
    }

    /// Subscribe an element property to this state source.
    ///
    /// The returned [`Subscription`] must be kept by the property. When the
    /// property rebinds to another state or becomes a plain value, that handle
    /// is used to remove the old subscription.
    pub(crate) fn subscribe(
        &self,
        id: ElementId,
        flag: Rc<Cell<Flag>>,
        redraw_signal: Rc<Cell<bool>>,
        dirty_flag: Flag,
    ) -> Subscription {
        self.node.subscribe(id, flag, redraw_signal, dirty_flag)
    }
}

#[derive(Default)]
/// Shared reactive state for non-`Copy` values.
///
/// This is the `RefCell` equivalent of [`StateCell`]. It is used for values
/// such as `String`, where render code borrows the current value instead of
/// copying it.
pub struct State<T> {
    value: Rc<RefCell<T>>,
    pub(super) node: Rc<NotificationNode>,
}

impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            node: self.node.clone(),
        }
    }
}

impl<T> State<T> {
    /// Create a new reactive state source.
    pub fn new(value: T) -> Self {
        Self {
            value: Rc::new(RefCell::new(value)),
            node: Rc::new(NotificationNode::default()),
        }
    }
    /// Return the shared value cell used by bound element properties.
    pub fn get(&self) -> Rc<RefCell<T>> {
        self.value.clone()
    }

    /// Borrow the current value directly.
    pub fn get_ref(&self) -> Ref<'_, T> {
        self.value.borrow()
    }

    /// Replace the value and mark all live subscribers dirty.
    pub fn set(&self, value: T) {
        self.value.replace(value);
        self.notify_changed();
    }

    /// Mutate the value in place and notify subscribers after the mutation.
    pub fn update<R>(&self, update: impl FnOnce(&mut T) -> R) -> R {
        let result = {
            let mut value = self.value.borrow_mut();
            update(&mut value)
        };
        self.notify_changed();
        result
    }

    /// Mutate the value in place and notify subscribers only when the mutation succeeds.
    pub fn try_update<R, E>(&self, update: impl FnOnce(&mut T) -> Result<R, E>) -> Result<R, E> {
        let result = {
            let mut value = self.value.borrow_mut();
            update(&mut value)
        }?;
        self.notify_changed();
        Ok(result)
    }

    fn notify_changed(&self) {
        self.node.notify();
    }

    /// Set the value only when it differs from the current value.
    ///
    /// This avoids marking subscribers dirty and running watchers for no-op
    /// assignments.
    pub fn set_if_changed(&self, value: T)
    where
        T: PartialEq,
    {
        if *self.value.borrow() != value {
            self.set(value);
        }
    }

    /// Create a derived non-`Copy` value by selecting from this state.
    ///
    /// The selector receives a shared borrow of the current value. It should be
    /// a pure read of the source state.
    pub fn selector<U: 'static>(&self, select: impl Fn(&T) -> U + 'static) -> Derived<U>
    where
        T: 'static,
    {
        let source = self.clone();
        Derived::computed([self.dependency()], move || select(&source.get_ref()))
    }

    /// Create a derived `Copy` value by selecting from this state.
    ///
    /// The selector receives a shared borrow of the current value. It should be
    /// a pure read of the source state.
    pub fn selector_cell<U: Copy + 'static>(
        &self,
        select: impl Fn(&T) -> U + 'static,
    ) -> DerivedCell<U>
    where
        T: 'static,
    {
        let source = self.clone();
        DerivedCell::computed([self.dependency()], move || select(&source.get_ref()))
    }

    /// Register a callback that runs whenever the state is updated.
    ///
    /// The returned handle owns the watcher registration. Dropping the handle
    /// removes the callback.
    pub fn watch(&self, callback: impl Fn() + 'static) -> WatchHandle
    where
        T: 'static,
    {
        self.node.watch(Rc::new(callback))
    }

    /// Publication revision shared by clones. Advances before observers/batches run;
    /// no-op `set_if_changed` does not advance it. Not a value hash or cross-source identity.
    pub fn revision(&self) -> u64 {
        self.node.revision.get()
    }

    /// A dependency for a multi-source computed value. List every state read by its compute closure.
    pub fn dependency(&self) -> Dependency {
        Dependency(self.node.clone())
    }

    /// Subscribe an element property to this state source.
    pub(crate) fn subscribe(
        &self,
        id: ElementId,
        flag: Rc<Cell<Flag>>,
        redraw_signal: Rc<Cell<bool>>,
        dirty_flag: Flag,
    ) -> Subscription {
        self.node.subscribe(id, flag, redraw_signal, dirty_flag)
    }
}

impl<T: Copy> From<&StateCell<T>> for VariableCell<T> {
    fn from(val: &StateCell<T>) -> Self {
        VariableCell::new(val.value.clone())
    }
}

impl<T> From<&State<T>> for Variable<T> {
    fn from(val: &State<T>) -> Self {
        Variable::new(val.value.clone())
    }
}
