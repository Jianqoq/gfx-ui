//! One owned, fallible computation with an explicit window-frame failure boundary.
use rustc_hash::FxHashSet;
use std::{
    cell::{Cell, Ref, RefCell},
    rc::Rc,
};

use super::{
    Dependency, State, StateCell, WatchHandle,
    watch::{BindingLifetime, Callback, NotificationNode},
};
use crate::errors::FrameErrorReporter;

struct Scope {
    active: Cell<bool>,
    errors: FrameErrorReporter,
}

impl BindingLifetime for Scope {
    fn is_active(&self) -> bool {
        self.active.get()
    }
}

impl Scope {
    fn retire(&self) {
        if self.active.replace(false) {
            self.errors.clear();
        }
    }
}

struct Computation {
    scope: Rc<Scope>,
    _inputs: Vec<WatchHandle>,
}

impl Drop for Computation {
    fn drop(&mut self) {
        // A dispatch snapshot may still retain the callback. Cancel it before dropping source
        // registrations or error values, whose destructors may rebind this output.
        self.scope.retire();
    }
}

#[derive(Clone)]
struct Binding(Rc<RefCell<Computation>>);

impl Binding {
    fn new(errors: FrameErrorReporter) -> Self {
        Self(Rc::new(RefCell::new(Computation {
            scope: Rc::new(Scope {
                active: Cell::new(true),
                errors,
            }),
            _inputs: Vec::new(),
        })))
    }

    fn new_scope(&self) -> Rc<Scope> {
        Rc::new(Scope {
            active: Cell::new(false),
            errors: self.0.borrow().scope.errors.clone(),
        })
    }

    fn replace(&self, next: Computation) {
        let scope = next.scope.clone();
        let previous = std::mem::replace(&mut *self.0.borrow_mut(), next);
        scope.active.set(true);
        drop(previous);
    }

    fn clear(&self) -> Rc<Scope> {
        let scope = self.new_scope();
        self.replace(Computation {
            scope: scope.clone(),
            _inputs: Vec::new(),
        });
        scope
    }

    fn check(&self) -> crate::errors::Result<()> {
        let errors = self.0.borrow().scope.errors.clone();
        errors.check()
    }

    fn bind<T: 'static, E: Into<anyhow::Error> + 'static>(
        &self,
        inputs: impl IntoIterator<Item = Dependency>,
        target: &Rc<NotificationNode>,
        compute: impl Fn() -> Result<T, E> + 'static,
        publish: impl Fn(T) + 'static,
    ) {
        let scope = self.new_scope();
        let sampled_scope = scope.clone();
        let callback: Callback = Rc::new(move || {
            if !sampled_scope.active.get() {
                return;
            }
            let sample = compute().map_err(Into::into);
            if !sampled_scope.active.get() {
                return;
            }
            match sample {
                Ok(value) => {
                    sampled_scope.errors.clear();
                    if sampled_scope.active.get() {
                        publish(value);
                    }
                }
                Err(error) => sampled_scope.errors.report(error),
            }
        });
        // Prepare all edges before replacing the old computation. A rejected cycle drops this
        // inactive candidate, preserving both the previous value and its registrations.
        let mut handles = Vec::new();
        let mut registered = FxHashSet::default();
        for Dependency(input) in inputs {
            if registered.insert(input.id()) {
                handles.push(input.watch_binding(target, callback.clone(), Some(scope.clone())));
            }
        }
        self.replace(Computation {
            scope,
            _inputs: handles,
        });
        callback();
    }
}

/// A `Copy` value published only by successful samples of one owned computation.
///
/// Supply a dedicated `BuildContext::error_reporter()`. Computation closures are pure. Invalid
/// samples leave the last successful value stored, while the frame/automation boundary reports
/// the error; that stored value cannot make the failed frame succeed. Rebinding, clearing or
/// dropping the final clone retires that computation's error and source registrations.
pub struct CheckedDerivedCell<T: Copy> {
    state: StateCell<T>,
    binding: Binding,
}

impl<T: Copy> Clone for CheckedDerivedCell<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            binding: self.binding.clone(),
        }
    }
}

impl<T: Copy> CheckedDerivedCell<T> {
    pub fn new(initial: T, errors: FrameErrorReporter) -> Self {
        Self {
            state: StateCell::new(initial),
            binding: Binding::new(errors),
        }
    }
    pub fn as_state(&self) -> &StateCell<T> {
        &self.state
    }
    pub fn dependency(&self) -> Dependency {
        self.state.dependency()
    }
    pub fn get_val(&self) -> T {
        self.state.get_val()
    }
    pub fn check(&self) -> crate::errors::Result<()> {
        self.binding.check()
    }
    pub fn clear_bindings(&self) {
        self.binding.clear();
    }
    /// Replace the computation with an authored value. A reentrant replacement takes precedence.
    pub fn set(&self, value: T) {
        if self.binding.clear().active.get() {
            self.state.set(value);
        }
    }
    pub fn set_if_changed(&self, value: T)
    where
        T: PartialEq,
    {
        if self.binding.clear().active.get() {
            self.state.set_if_changed(value);
        }
    }
    /// Replace every input as one computation, recomputed once per notification batch.
    ///
    /// # Panics
    /// A dependency cycle is rejected before replacing the existing computation.
    pub fn bind<E: Into<anyhow::Error> + 'static>(
        &self,
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> Result<T, E> + 'static,
    ) where
        T: 'static,
    {
        let state = self.state.clone();
        self.binding
            .bind(inputs, &self.state.node, compute, move |value| {
                state.set(value)
            });
    }
    /// Like `bind`, but unchanged successful values stop downstream propagation.
    ///
    /// # Panics
    /// A dependency cycle is rejected before replacing the existing computation.
    pub fn bind_eq<E: Into<anyhow::Error> + 'static>(
        &self,
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> Result<T, E> + 'static,
    ) where
        T: PartialEq + 'static,
    {
        let state = self.state.clone();
        self.binding
            .bind(inputs, &self.state.node, compute, move |value| {
                state.set_if_changed(value)
            });
    }
}

/// Non-`Copy` counterpart of `CheckedDerivedCell`, with the same publication/error lifecycle.
pub struct CheckedDerived<T> {
    state: State<T>,
    binding: Binding,
}

impl<T> Clone for CheckedDerived<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            binding: self.binding.clone(),
        }
    }
}

impl<T> CheckedDerived<T> {
    pub fn new(initial: T, errors: FrameErrorReporter) -> Self {
        Self {
            state: State::new(initial),
            binding: Binding::new(errors),
        }
    }
    pub fn as_state(&self) -> &State<T> {
        &self.state
    }
    pub fn dependency(&self) -> Dependency {
        self.state.dependency()
    }
    pub fn get(&self) -> Ref<'_, T> {
        self.state.get_ref()
    }
    pub fn check(&self) -> crate::errors::Result<()> {
        self.binding.check()
    }
    pub fn clear_bindings(&self) {
        self.binding.clear();
    }
    pub fn set(&self, value: T) {
        if self.binding.clear().active.get() {
            self.state.set(value);
        }
    }
    pub fn set_if_changed(&self, value: T)
    where
        T: PartialEq,
    {
        if self.binding.clear().active.get() {
            self.state.set_if_changed(value);
        }
    }
    /// Replace every input as one computation, preserving the old registration on a cycle.
    ///
    /// # Panics
    /// Panics for a dependency cycle before publishing or replacing the old computation.
    pub fn bind<E: Into<anyhow::Error> + 'static>(
        &self,
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> Result<T, E> + 'static,
    ) where
        T: 'static,
    {
        let state = self.state.clone();
        self.binding
            .bind(inputs, &self.state.node, compute, move |value| {
                state.set(value)
            });
    }
    /// Like `bind`, but suppresses unchanged successful outputs.
    ///
    /// # Panics
    /// Panics for a dependency cycle before publishing or replacing the old computation.
    pub fn bind_eq<E: Into<anyhow::Error> + 'static>(
        &self,
        inputs: impl IntoIterator<Item = Dependency>,
        compute: impl Fn() -> Result<T, E> + 'static,
    ) where
        T: PartialEq + 'static,
    {
        let state = self.state.clone();
        self.binding
            .bind(inputs, &self.state.node, compute, move |value| {
                state.set_if_changed(value)
            });
    }
}

#[cfg(test)]
mod tests;
