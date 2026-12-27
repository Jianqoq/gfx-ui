use crate::{ids::ElementId, utils::flags::flag::Flag};
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

/// One element subscribed to one state source.
///
/// A single element can bind several properties to the same state. For example,
/// both `Rect::color` and `Rect::border_color` may subscribe the same
/// `ElementId` to the same [`super::StateCell<Color>`]. For that reason
/// `dirty_flags` is a reference-counted map rather than a single bitset:
///
/// - key: which dirty bit should be raised when the state changes;
/// - value: how many element properties currently need that dirty bit.
pub(super) struct Subscriber {
    pub(super) dirty: Weak<Cell<Flag>>,
    pub(super) redraw_signal: Weak<Cell<bool>>,
    pub(super) dirty_flags: FxHashMap<Flag, usize>,
}

/// A property-owned handle to a state subscription.
///
/// `Subscription` is intentionally stored by [`super::VariableCell`] / [`super::Variable`],
/// not by the element or by the state caller. That makes the ownership rule
/// simple:
///
/// - the property that created the subscription is responsible for removing it;
/// - replacing the property's value or binding it to another state first calls
///   `unsubscribe`;
/// - dropping the property also calls `unsubscribe`, so destroyed elements do
///   not leave dead entries behind in the state source;
/// - cloned variables do not clone this handle, because a clone is just a value
///   snapshot/reference and must not be able to cancel the original property's
///   subscription.
pub(crate) struct Subscription {
    subscribers: Rc<RefCell<FxHashMap<ElementId, Subscriber>>>,
    id: ElementId,
    dirty_flag: Flag,
    active: bool,
}

impl Subscription {
    pub(super) fn new(
        subscribers: Rc<RefCell<FxHashMap<ElementId, Subscriber>>>,
        id: ElementId,
        dirty_flag: Flag,
    ) -> Self {
        Self {
            subscribers,
            id,
            dirty_flag,
            active: true,
        }
    }

    /// Remove one property subscription from the source state's subscriber map.
    ///
    /// The subscriber entry is removed only when no dirty flags remain for the
    /// element. This preserves other properties of the same element that may
    /// still be bound to the same state source.
    pub(crate) fn unsubscribe(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut subscribers = self.subscribers.borrow_mut();
        let Some(subscriber) = subscribers.get_mut(&self.id) else {
            return;
        };

        let should_remove_flag =
            if let Some(count) = subscriber.dirty_flags.get_mut(&self.dirty_flag) {
                *count = count.saturating_sub(1);
                *count == 0
            } else {
                false
            };

        if should_remove_flag {
            subscriber.dirty_flags.remove(&self.dirty_flag);
        }

        if subscriber.dirty_flags.is_empty() {
            subscribers.remove(&self.id);
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}
