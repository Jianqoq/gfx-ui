//! A read-only property alias follows rebinding without retaining a state subscription.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
pub(super) type LiveBinding<T> = RefCell<Rc<Cell<T>>>;
#[derive(Clone, Debug)]
pub(crate) struct LiveCell<T: Copy>(pub(super) Rc<LiveBinding<T>>);
impl<T: Copy> LiveCell<T> {
    pub(crate) fn get(&self) -> T {
        self.0.borrow().get()
    }
    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl<T: Copy> From<Rc<Cell<T>>> for LiveCell<T> {
    fn from(cell: Rc<Cell<T>>) -> Self {
        Self(Rc::new(RefCell::new(cell)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ids::ElementId,
        utils::flags::flag::Flag,
        var::{StateCell, VariableCell},
    };
    #[test]
    fn live_property_reader_follows_rebinding_while_clones_and_retired_sources_remain_independent()
    {
        let mut property = VariableCell::from(1);
        let reader = property.get_live_cell();
        assert!(reader.ptr_eq(&property.get_live_cell()));
        let original = StateCell::new(2);
        let replacement = StateCell::new(3);
        let dirty = Rc::new(Cell::new(Flag::from(0)));
        let redraw = Rc::new(Cell::new(false));
        property.bind_state(
            &original,
            ElementId::new(7),
            dirty.clone(),
            redraw.clone(),
            Flag::from(1),
        );
        assert_eq!(reader.get(), 2);
        original.set(4);
        assert_eq!(reader.get(), 4);
        property.bind_state(
            &replacement,
            ElementId::new(7),
            dirty,
            redraw,
            Flag::from(1),
        );
        original.set(9);
        assert_eq!(reader.get(), 3);
        let copy = property.clone();
        let copied_reader = copy.get_live_cell();
        assert!(!reader.ptr_eq(&copied_reader));
        property.set_value(5);
        assert_eq!(reader.get(), 5);
        assert_eq!(copied_reader.get(), 3);
        assert_eq!(
            replacement.get_val(),
            3,
            "assigning the property must not mutate its former state source"
        );
        replacement.set(6);
        assert_eq!(reader.get(), 5);
        assert_eq!(copied_reader.get(), 6);
    }
}
