use std::{cell::Cell, rc::Rc};

/// Paint and native input visibility independent of layout participation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PaintVisibility {
    /// Use the nearest physical layout ancestor's paint visibility.
    #[default]
    Inherit,
    /// Show this element, including inside a paint-hidden ancestor.
    Visible,
    /// Hide this element while retaining its measured geometry.
    Hidden,
}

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
