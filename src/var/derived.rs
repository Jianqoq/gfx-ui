//! Derived values own source registrations; notifications own only weak dependency metadata.
use super::{Dependency, State, StateCell, Variable, VariableCell, WatchHandle};
use std::{
    cell::{Cell, Ref, RefCell},
    rc::Rc,
};

mod bindings;
use bindings::{Bindings, Computation};

/// Computed reactive state for `Copy` values.
///
/// `computed` declares all inputs once and recomputes once per notification batch. Individual
/// `bind_*` closures remain separate computations. All compute closures must be pure.
/// Clearing or replacing a binding cancels its captured callbacks, including pending batch work.
/// Retaining `as_state()` alone keeps the value alive without owning its producer.
#[derive(Default, Clone)]
pub struct DerivedCell<T: Copy> {
    state: StateCell<T>,
    bindings: Bindings,
}
impl<T: Copy> DerivedCell<T> {
    pub fn new(value: T) -> Self {
        Self {
            state: StateCell::new(value),
            bindings: Bindings::default(),
        }
    }
    pub fn as_state(&self) -> &StateCell<T> {
        &self.state
    }
    pub fn get(&self) -> Rc<Cell<T>> {
        self.state.get()
    }
    pub fn get_val(&self) -> T {
        self.state.get_val()
    }
    pub fn set(&self, value: T) {
        self.state.set(value);
    }
    pub fn dependency(&self) -> Dependency {
        self.state.dependency()
    }
    pub fn clear_bindings(&self) {
        self.bindings.clear();
    }
    pub fn watch(&self, callback: impl Fn(T) + 'static) -> WatchHandle
    where
        T: 'static,
    {
        self.state.watch(callback)
    }

    /// Compute an initial value and register every state read by `compute` as a dependency.
    pub fn computed(
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> T + 'static,
    ) -> Self
    where
        T: 'static,
    {
        Self::computed_with(inputs, compute, StateCell::set)
    }
    /// Like `computed`, but unchanged outputs stop downstream propagation.
    pub fn computed_eq(
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> T + 'static,
    ) -> Self
    where
        T: PartialEq + 'static,
    {
        Self::computed_with(inputs, compute, StateCell::set_if_changed)
    }
    fn computed_with(
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> T + 'static,
        publish: fn(&StateCell<T>, T),
    ) -> Self
    where
        T: 'static,
    {
        let result = Self::new(compute());
        let state = result.state.clone();
        let computation = Computation::default();
        let callback = computation.callback(compute, move |value| publish(&state, value));
        for Dependency(source) in inputs {
            result.bindings.insert(
                &source,
                &result.state.node,
                callback.clone(),
                computation.clone(),
            );
        }
        result
    }

    /// Replace the binding from this source and compute its initial output immediately.
    /// Panics before changing registrations or output if this would create a dependency cycle.
    pub fn bind_cell<U: Copy + 'static>(
        &self,
        source: &StateCell<U>,
        compute: impl Fn(U) -> T + 'static,
    ) where
        T: 'static,
    {
        let input = source.clone();
        let state = self.state.clone();
        let computation = Computation::default();
        let callback = computation.callback(
            move || compute(input.get_val()),
            move |value| state.set(value),
        );
        self.bindings.insert(
            &source.node,
            &self.state.node,
            callback.clone(),
            computation,
        );
        callback();
    }
    /// The closure receives the state so it controls the lifetime of source borrows.
    pub fn bind_state<U: 'static>(
        &self,
        source: &State<U>,
        compute: impl Fn(&State<U>) -> T + 'static,
    ) where
        T: 'static,
    {
        let input = source.clone();
        let state = self.state.clone();
        let computation = Computation::default();
        let callback = computation.callback(move || compute(&input), move |value| state.set(value));
        self.bindings.insert(
            &source.node,
            &self.state.node,
            callback.clone(),
            computation,
        );
        callback();
    }
}
impl<T: Copy> From<&DerivedCell<T>> for VariableCell<T> {
    fn from(value: &DerivedCell<T>) -> Self {
        value.as_state().into()
    }
}

/// Computed reactive state for non-`Copy` values. See [`DerivedCell`] for scheduling semantics.
#[derive(Default)]
pub struct Derived<T> {
    state: State<T>,
    bindings: Bindings,
}
impl<T> Clone for Derived<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            bindings: self.bindings.clone(),
        }
    }
}
impl<T> Derived<T> {
    pub fn new(value: T) -> Self {
        Self {
            state: State::new(value),
            bindings: Bindings::default(),
        }
    }
    pub fn as_state(&self) -> &State<T> {
        &self.state
    }
    pub fn get_state(&self) -> Rc<RefCell<T>> {
        self.state.get()
    }
    pub fn get(&self) -> Ref<'_, T> {
        self.state.get_ref()
    }
    pub fn set(&self, value: T) {
        self.state.set(value);
    }
    pub fn dependency(&self) -> Dependency {
        self.state.dependency()
    }
    pub fn clear_bindings(&self) {
        self.bindings.clear();
    }
    pub fn watch(&self, callback: impl Fn() + 'static) -> WatchHandle
    where
        T: 'static,
    {
        self.state.watch(callback)
    }

    /// Compute once initially; after `batch`, compute once from the final values of all inputs.
    pub fn computed(
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> T + 'static,
    ) -> Self
    where
        T: 'static,
    {
        Self::computed_with(inputs, compute, State::set)
    }
    /// Like `computed`, but unchanged outputs stop downstream propagation.
    pub fn computed_eq(
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> T + 'static,
    ) -> Self
    where
        T: PartialEq + 'static,
    {
        Self::computed_with(inputs, compute, State::set_if_changed)
    }
    fn computed_with(
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> T + 'static,
        publish: fn(&State<T>, T),
    ) -> Self
    where
        T: 'static,
    {
        let result = Self::new(compute());
        let state = result.state.clone();
        let computation = Computation::default();
        let callback = computation.callback(compute, move |value| publish(&state, value));
        for Dependency(source) in inputs {
            result.bindings.insert(
                &source,
                &result.state.node,
                callback.clone(),
                computation.clone(),
            );
        }
        result
    }
    /// Replace the computation owned for one source. The closure must be pure.
    pub fn bind_cell<U: Copy + 'static>(
        &self,
        source: &StateCell<U>,
        compute: impl Fn(U) -> T + 'static,
    ) where
        T: 'static,
    {
        let input = source.clone();
        let state = self.state.clone();
        let computation = Computation::default();
        let callback = computation.callback(
            move || compute(input.get_val()),
            move |value| state.set(value),
        );
        self.bindings.insert(
            &source.node,
            &self.state.node,
            callback.clone(),
            computation,
        );
        callback();
    }
    /// Select a value from the source's shared borrow. Do not write state inside `compute`.
    pub fn bind_state<U: 'static>(&self, source: &State<U>, compute: impl Fn(&U) -> T + 'static)
    where
        T: 'static,
    {
        let input = source.clone();
        let state = self.state.clone();
        let computation = Computation::default();
        // End the input borrow when compute returns, before publication can notify observers.
        let callback = computation.callback(
            move || compute(&input.get_ref()),
            move |value| state.set(value),
        );
        self.bindings.insert(
            &source.node,
            &self.state.node,
            callback.clone(),
            computation,
        );
        callback();
    }
}
impl<T> From<&Derived<T>> for Variable<T> {
    fn from(value: &Derived<T>) -> Self {
        value.as_state().into()
    }
}
#[cfg(test)]
mod tests;
