use std::{cell::Cell, rc::Rc};

#[derive(Clone, Debug)]
pub struct Visibility {
    pub(crate) self_visible: crate::var::LiveCell<bool>,
    pub(crate) parent_visible: Rc<Cell<bool>>,
}

impl Visibility {
    pub fn is_visible(&self) -> bool {
        self.self_visible.get() && self.parent_visible.get()
    }
    pub fn get_parent_visible(&self) -> bool {
        self.parent_visible.get()
    }
    pub fn get_self_visible(&self) -> bool {
        self.self_visible.get()
    }
}
