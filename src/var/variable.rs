use super::{Derived, DerivedCell, State, StateCell, Subscription};
use crate::{ids::ElementId, utils::flags::flag::Flag};
use std::{
    cell::{Cell, Ref, RefCell},
    rc::{Rc, Weak},
};

#[derive(Default)]
/// Element-owned property value for `Copy` data.
///
/// `VariableCell` can either be:
///
/// - a plain value, created from `T`; or
/// - a bound value, created internally by `VariableCell::bind_state`.
///
/// When bound, it stores a subscription handle. Rebinding or assigning a plain
/// value automatically cancels the previous subscription.
pub struct VariableCell<T: Copy> {
    value: Rc<Cell<T>>,
    subscription: Option<Subscription>,
    live_reader: RefCell<Weak<super::live_cell::LiveBinding<T>>>,
}

impl<T: Copy> Clone for VariableCell<T> {
    /// Clone the current value reference without cloning subscription ownership.
    ///
    /// This avoids a subtle bug: if cloned variables shared a subscription
    /// handle, rebinding the clone could unsubscribe the original element
    /// property. The clone should read the same value, but it should not own the
    /// original property's subscription.
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            subscription: None,
            live_reader: RefCell::default(),
        }
    }
}

impl<T: Copy> Drop for VariableCell<T> {
    /// Remove the property subscription when the owning element/property is
    /// destroyed.
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

impl<T: Copy> VariableCell<T> {
    /// Create a variable from an existing shared value cell.
    pub fn new(value: Rc<Cell<T>>) -> Self {
        Self {
            value,
            subscription: None,
            live_reader: RefCell::default(),
        }
    }
    /// Read the current value.
    pub fn get(&self) -> T {
        self.value.get()
    }

    /// Retain a read-only alias of this property, rather than a snapshot of its current source.
    /// The binding indirection is allocated lazily; ordinary property reads keep their fast path.
    pub(crate) fn get_live_cell(&self) -> super::LiveCell<T> {
        let mut reader = self.live_reader.borrow_mut();
        if let Some(binding) = reader.upgrade() {
            return super::LiveCell(binding);
        }
        let live = super::LiveCell::from(self.value.clone());
        *reader = Rc::downgrade(&live.0);
        live
    }
    fn refresh_live_reader(&self) {
        if let Some(reader) = self.live_reader.borrow().upgrade() {
            *reader.borrow_mut() = self.value.clone();
        }
    }

    /// Replace the value inside this VariableCell's existing shared cell.
    ///
    /// Framework-owned sampled outputs use this to keep previously returned handles live.
    pub(crate) fn replace_local(&self, value: T) {
        self.value.set(value);
    }

    /// Store a plain value and unsubscribe from any previous state source.
    pub(crate) fn set_value(&mut self, value: T) {
        self.unsubscribe();
        self.value = Rc::new(Cell::new(value));
        self.refresh_live_reader();
    }

    /// Assign a static value and report whether the effective value changed.
    ///
    /// Equality can skip invalidation but cannot keep an obsolete subscription alive.
    pub(crate) fn set_value_if_changed(&mut self, value: T) -> bool
    where
        T: PartialEq,
    {
        let changed = self.get() != value;
        if changed || self.subscription.is_some() {
            self.set_value(value);
        }
        changed
    }

    /// Bind this property to a state source.
    ///
    /// This first removes any previous binding, then stores the state's shared
    /// value cell and subscribes the element's dirty flag to future updates.
    pub(crate) fn bind_state(
        &mut self,
        state: &StateCell<T>,
        id: ElementId,
        flag: Rc<Cell<Flag>>,
        redraw_signal: Rc<Cell<bool>>,
        dirty_flag: Flag,
    ) {
        self.unsubscribe();
        self.value = state.get();
        self.refresh_live_reader();
        self.subscription = Some(state.subscribe(id, flag, redraw_signal, dirty_flag));
    }

    /// Cancel the current state subscription, if this variable owns one.
    fn unsubscribe(&mut self) {
        self.subscription = None;
    }
}

impl<T: Copy> From<T> for VariableCell<T> {
    fn from(value: T) -> Self {
        VariableCell::new(Rc::new(Cell::new(value)))
    }
}

impl<T: Copy> From<Rc<Cell<T>>> for VariableCell<T> {
    fn from(value: Rc<Cell<T>>) -> Self {
        VariableCell::new(value)
    }
}

#[derive(Default)]
/// Element-owned property value for non-`Copy` data.
///
/// This is the `RefCell` equivalent of [`VariableCell`]. It has the same
/// binding and unsubscribe semantics, but render code borrows the value.
pub struct Variable<T> {
    value: Rc<RefCell<T>>,
    subscription: Option<Subscription>,
    /// Keeps an owned derived source alive when a property is bound through a
    /// temporary mapping (for example `StateCell<Color> -> Brush`).
    derived_owner: Option<Derived<T>>,
}

impl<T> Clone for Variable<T> {
    /// Clone the current value reference without cloning subscription ownership.
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            subscription: None,
            derived_owner: None,
        }
    }
}

impl<T> Drop for Variable<T> {
    /// Remove the property subscription when the owning element/property is
    /// destroyed.
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

impl<T> Variable<T> {
    /// Create a variable from an existing shared value cell.
    pub fn new(value: Rc<RefCell<T>>) -> Self {
        Self {
            value,
            subscription: None,
            derived_owner: None,
        }
    }
    /// Borrow the current value.
    pub fn get(&self) -> Ref<'_, T> {
        self.value.borrow()
    }

    /// Replace the value inside this Variable's existing shared cell.
    ///
    /// This is reserved for framework-owned local values such as an animation's sampled output.
    /// Bound element properties must continue through `handle_arg` so subscription ownership and
    /// invalidation remain correct.
    pub(crate) fn replace_local(&self, value: T) {
        *self.value.borrow_mut() = value;
    }

    /// Store a plain value and unsubscribe from any previous state source.
    pub(crate) fn set_value(&mut self, value: T) {
        self.unsubscribe();
        self.derived_owner = None;
        self.value = Rc::new(RefCell::new(value));
    }

    /// Bind this property to a state source.
    pub(crate) fn bind_state(
        &mut self,
        state: &State<T>,
        id: ElementId,
        flag: Rc<Cell<Flag>>,
        redraw_signal: Rc<Cell<bool>>,
        dirty_flag: Flag,
    ) {
        self.unsubscribe();
        self.derived_owner = None;
        self.value = state.get();
        self.subscription = Some(state.subscribe(id, flag, redraw_signal, dirty_flag));
    }

    /// Bind to an owned derived source and retain the mapping that drives it.
    pub(crate) fn bind_derived(
        &mut self,
        derived: Derived<T>,
        id: ElementId,
        flag: Rc<Cell<Flag>>,
        redraw_signal: Rc<Cell<bool>>,
        dirty_flag: Flag,
    ) {
        self.unsubscribe();
        self.value = derived.as_state().get();
        self.subscription = Some(
            derived
                .as_state()
                .subscribe(id, flag, redraw_signal, dirty_flag),
        );
        self.derived_owner = Some(derived);
    }

    /// Cancel the current state subscription, if this variable owns one.
    fn unsubscribe(&mut self) {
        self.subscription = None;
    }
}

impl<T> From<T> for Variable<T> {
    fn from(value: T) -> Self {
        Variable::new(Rc::new(RefCell::new(value)))
    }
}

impl<T> From<Derived<T>> for Variable<T> {
    fn from(derived: Derived<T>) -> Self {
        // Ownership transfer must retain the computation, as binding an owned VarArg does.
        // Converting only its State would destroy the producer and freeze the returned value.
        Self {
            value: derived.as_state().get(),
            subscription: None,
            derived_owner: Some(derived),
        }
    }
}

impl<T> From<Rc<RefCell<T>>> for Variable<T> {
    fn from(value: Rc<RefCell<T>>) -> Self {
        Variable::new(value)
    }
}

pub enum VarCellArg<'a, T> {
    /// Assign a plain value. The target property stops listening to state.
    Value(T),
    /// Bind to a reactive state source. The target property will redraw when
    /// the state is updated.
    State(&'a StateCell<T>),
}

impl<'a, T> From<T> for VarCellArg<'a, T> {
    fn from(value: T) -> Self {
        VarCellArg::Value(value)
    }
}

impl<'a, T: Copy> From<VariableCell<T>> for VarCellArg<'a, T> {
    fn from(value: VariableCell<T>) -> Self {
        VarCellArg::Value(value.get())
    }
}

impl<'a, T: Copy> From<&'a VariableCell<T>> for VarCellArg<'a, T> {
    fn from(value: &'a VariableCell<T>) -> Self {
        VarCellArg::Value(value.get())
    }
}

impl<'a, T> From<&'a StateCell<T>> for VarCellArg<'a, T> {
    fn from(state: &'a StateCell<T>) -> Self {
        VarCellArg::State(state)
    }
}

impl<'a, T: Copy> From<&'a DerivedCell<T>> for VarCellArg<'a, T> {
    fn from(state: &'a DerivedCell<T>) -> Self {
        VarCellArg::State(state.as_state())
    }
}

pub enum VarArg<'a, T> {
    /// Assign a plain value. The target property stops listening to state.
    Value(T),
    /// Bind to a reactive state source. The target property will redraw when
    /// the state is updated.
    State(&'a State<T>),

    /// An owned derived source. The destination property retains this value so
    /// its upstream mappings stay subscribed for the lifetime of the binding.
    StateVal(Derived<T>),
}

impl<'a, T> From<T> for VarArg<'a, T> {
    fn from(value: T) -> Self {
        VarArg::Value(value)
    }
}

impl<'a, T> From<&'a mut State<T>> for VarArg<'a, T> {
    fn from(state: &'a mut State<T>) -> Self {
        VarArg::State(state)
    }
}

impl<'a, T> From<&'a State<T>> for VarArg<'a, T> {
    fn from(state: &'a State<T>) -> Self {
        VarArg::State(state)
    }
}

impl<'a, T> From<&'a Derived<T>> for VarArg<'a, T> {
    fn from(state: &'a Derived<T>) -> Self {
        VarArg::State(state.as_state())
    }
}

impl<'a, T> From<Derived<T>> for VarArg<'a, T> {
    fn from(val: Derived<T>) -> Self {
        VarArg::StateVal(val)
    }
}
