//! Owner-scoped observation of window input and committed pointer hits.
use crate::{errors::TeardownErrors, ids::ElementId};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::{Rc, Weak},
};

/// Hardware source of a native or emulated pointing event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerDevice {
    #[default]
    Mouse,
    Pen,
    Touch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerHoverRefresh {
    HitTest,
    Boundary,
}

pub(crate) struct ButtonObservation<'a> {
    pub device: Option<PointerDevice>,
    pub scene: &'a crate::scene::scene::Scene,
    pub release_click: Option<&'a Cell<Option<ElementId>>>,
}

/// Borrowed current pointer geometry and the resolved frontmost native hit target.
/// Ancestry follows the real layout tree, including logical portal ownership.
#[derive(Clone, Copy)]
pub struct WindowPointer<'a> {
    pub position: (f32, f32),
    pub target: Option<ElementId>,
    /// Observed held buttons after the latest transition; borrowing never allocates on a move.
    pub buttons: &'a [crate::input::MouseButton],
    /// Modifier state captured with this pointer observation, including queued button events.
    pub modifiers: crate::input::ModifiersState,
    tree: &'a crate::layout::LayoutTree,
    click_suppression: Option<&'a Cell<bool>>,
    device: PointerDevice,
    hover_refresh: Option<PointerHoverRefresh>,
    touch_interrupted: bool,
    button: Option<&'a ButtonObservation<'a>>,
}
impl<'a> WindowPointer<'a> {
    pub(crate) fn new(
        position: (f32, f32),
        target: Option<ElementId>,
        tree: &'a crate::layout::LayoutTree,
        buttons: &'a [crate::input::MouseButton],
        modifiers: crate::input::ModifiersState,
    ) -> Self {
        Self {
            position,
            target,
            tree,
            click_suppression: None,
            device: PointerDevice::Mouse,
            hover_refresh: None,
            touch_interrupted: false,
            button: None,
            buttons,
            modifiers,
        }
    }
    pub(crate) fn with_device(mut self, device: PointerDevice) -> Self {
        self.device = device;
        self
    }

    /// Source of the latest position sample, retained across stationary hover refreshes.
    pub fn device(&self) -> PointerDevice {
        self.device
    }

    /// This observation comes from a stationary re-hit of committed geometry.
    pub fn is_hover_refresh(&self) -> bool {
        self.hover_refresh.is_some()
    }

    /// A stationary update driven by layout, a transform, or a real button/scroll action.
    /// Eligibility or visibility alone can refresh the physical hit without a boundary event.
    pub fn is_boundary_refresh(&self) -> bool {
        self.hover_refresh == Some(PointerHoverRefresh::Boundary)
    }

    pub(crate) fn with_hover_refresh(mut self, hover_refresh: Option<PointerHoverRefresh>) -> Self {
        self.hover_refresh = hover_refresh;
        self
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

    pub(crate) fn local_ancestor_ids(self) -> impl Iterator<Item = ElementId> + 'a {
        self.tree.local_ancestor_ids(self.target)
    }
    pub(crate) fn with_click_suppression(mut self, suppression: &'a Cell<bool>) -> Self {
        self.click_suppression = Some(suppression);
        self
    }

    pub(crate) fn with_button_context(mut self, button: &'a ButtonObservation<'a>) -> Self {
        self.button = Some(button);
        self
    }
    pub(crate) fn with_touch_interruption(mut self, interrupted: bool) -> Self {
        self.touch_interrupted = interrupted;
        self
    }

    /// Another finger joined the held primary touch contact before this move.
    pub fn touch_interrupted(&self) -> bool {
        self.touch_interrupted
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
use registry::{Buttons, Keys, Moves, Observer, Touches};
pub(crate) type PointerObservers = registry::Observers<Moves>;
pub(crate) type PointerButtonObservers = registry::Observers<Buttons>;
pub(crate) type KeyboardObservers = registry::Observers<Keys>;
pub(crate) type TouchObservers = registry::Observers<Touches>;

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

impl PointerButtonEvent<'_> {
    /// The source delivered with this press or release. Cancellation has no device message.
    pub fn device(&self) -> Option<PointerDevice> {
        self.pointer.button.and_then(|button| button.device)
    }

    /// Queue one synthetic primary click on an ancestor of the sampled release hit.
    ///
    /// Available during regular button observation of a real release. The click runs
    /// after the observer callbacks and rechecks the target's current pointer scope.
    /// A gesture should call this only when the ordinary click route cannot deliver
    /// its activation.
    pub fn request_release_click(&self, target: ElementId) -> bool {
        let Some(request) = self.pointer.button.and_then(|button| button.release_click) else {
            return false;
        };
        if request.get().is_some() || !self.pointer.is_within(target) {
            return false;
        }
        request.set(Some(target));
        true
    }

    /// Whether the actual hit or any of its ancestors exposes one of these roles.
    /// This can leave a press to a nested editor without guessing from visual geometry.
    pub fn target_is_within_role(&self, roles: &[crate::semantics::SemanticRole]) -> bool {
        let Some((target, button)) = self.pointer.target.zip(self.pointer.button) else {
            return false;
        };
        self.pointer.tree.node(target).is_ok_and(|node| {
            node.ancestors().any(|node| {
                button
                    .scene
                    .published_semantic_role(node.id())
                    .is_some_and(|role| roles.contains(&role))
            })
        })
    }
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
/// Disabled initially. Receives native primary touch before compatibility mouse promotion.
#[derive(Clone)]
pub struct TouchObserver(Observer<Touches>);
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
handle!(TouchObserver, Touches);
#[cfg(test)]
mod tests;
