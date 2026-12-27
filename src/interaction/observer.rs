//! Owner-scoped observation of real window input, independent of component handler ownership.
use crate::{errors::TeardownErrors, ids::ElementId};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::{Rc, Weak},
};
/// Borrowed current pointer geometry and the resolved frontmost native hit target.
/// Ancestry follows the real layout tree, including logical portal ownership.
#[derive(Clone, Copy)]
pub struct WindowPointer<'a> {
    pub position: (f32, f32),
    pub target: Option<ElementId>,
    /// Observed held buttons after the latest transition; borrowing never allocates on a move.
    pub buttons: &'a [crate::input::MouseButton],
    tree: &'a crate::layout::LayoutTree,
    click_suppression: Option<&'a Cell<bool>>,
}
impl<'a> WindowPointer<'a> {
    pub(crate) fn new(
        position: (f32, f32),
        target: Option<ElementId>,
        tree: &'a crate::layout::LayoutTree,
        buttons: &'a [crate::input::MouseButton],
    ) -> Self {
        Self {
            position,
            target,
            tree,
            click_suppression: None,
            buttons,
        }
    }
    pub fn is_within(&self, owner: ElementId) -> bool {
        self.target.is_some_and(|target| {
            target == owner
                || self
                    .tree
                    .node(target)
                    .is_ok_and(|node| node.ancestors().any(|node| node.id() == owner))
        })
    }
    pub(crate) fn distance_to(&self, owner: ElementId) -> Option<usize> {
        let target = self.target?;
        if target == owner {
            return Some(0);
        }
        self.tree
            .node(target)
            .ok()?
            .ancestors()
            .position(|node| node.id() == owner)
    }
    pub(crate) fn with_click_suppression(mut self, suppression: &'a Cell<bool>) -> Self {
        self.click_suppression = Some(suppression);
        self
    }
    /// A recognized gesture consumes the primary click while preserving the real
    /// mouse-up and held-button lifetime. The flag belongs to this press only.
    pub fn suppress_primary_click(&self) {
        if self.buttons.contains(&crate::input::MouseButton::Left)
            && let Some(suppression) = self.click_suppression
        {
            suppression.set(true);
        }
    }
}

mod registry;
use registry::{Buttons, Keys, Moves, Observer};
pub(crate) type PointerObservers = registry::Observers<Moves>;
pub(crate) type PointerButtonObservers = registry::Observers<Buttons>;
pub(crate) type KeyboardObservers = registry::Observers<Keys>;

/// Keyboard focus is resolved before delivery. Cancellation also covers native window focus loss.
#[derive(Clone, Copy, Debug)]
pub enum WindowKeyEvent<'a> {
    Input {
        input: &'a crate::input::KeyInput,
        modifiers: crate::input::ModifiersState,
        target: Option<ElementId>,
    },
    Cancelled,
}

/// An observed mouse-pointer transition; pointer-up occurs only on the final real release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButtonChange {
    /// A newly observed button. `first` starts a mouse-pointer transaction.
    Pressed {
        button: crate::input::MouseButton,
        first: bool,
    },
    /// A real release. Only `last` ends a mouse-pointer transaction.
    Released {
        button: crate::input::MouseButton,
        last: bool,
    },
    /// Retire one button, or all buttons for `None`; cancellation is never a real release.
    Cancelled {
        button: Option<crate::input::MouseButton>,
    },
}
/// Geometry and held-button snapshot belong to this transition, not a later queued change.
#[derive(Clone, Copy)]
pub struct PointerButtonEvent<'a> {
    pub pointer: WindowPointer<'a>,
    pub change: PointerButtonChange,
}
/// Disabled initially; observes moves only. Handles cannot retain callbacks beyond their owner.
#[derive(Clone)]
pub struct PointerObserver(Observer<Moves>);
/// Disabled initially; observes button transitions anywhere, independently of press hit ownership.
#[derive(Clone)]
pub struct PointerButtonObserver(Observer<Buttons>);
/// Disabled initially; observes keyboard delivery without consuming input or granting activation.
#[derive(Clone)]
pub struct KeyboardObserver(Observer<Keys>);
macro_rules! handle {
    ($name:ident,$family:ty) => {
        impl $name {
            pub fn is_alive(&self) -> bool {
                self.0.is_alive()
            }
            pub fn is_enabled(&self) -> bool {
                self.0.is_enabled()
            }
            pub fn set_enabled(&self, enabled: bool) -> bool {
                self.0.set_enabled(enabled)
            }
        }
        impl registry::Owner<$family> {
            pub(crate) fn handle(&self) -> $name {
                $name(self.handle.clone())
            }
        }
    };
}
handle!(PointerObserver, Moves);
handle!(PointerButtonObserver, Buttons);
handle!(KeyboardObserver, Keys);
#[cfg(test)]
mod tests;
