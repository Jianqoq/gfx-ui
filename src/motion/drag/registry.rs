//! Per-window drag locks and innermost native hit ancestry, independent of prepare order.
use super::{Drag, Raw};
use crate::{ids::ElementId, interaction::WindowPointer};
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

#[derive(Default)]
pub(in crate::motion) struct Registry {
    nodes: RefCell<FxHashMap<ElementId, Weak<RefCell<Raw>>>>,
    axes: RefCell<[Weak<Cell<bool>>; 2]>,
}
impl Registry {
    pub fn is_active(&self) -> bool {
        self.axes
            .borrow()
            .iter()
            .any(|axis| axis.upgrade().is_some_and(|lease| lease.get()))
    }
    pub(super) fn insert(&self, owner: ElementId, raw: &Rc<RefCell<Raw>>) {
        self.nodes.borrow_mut().insert(owner, Rc::downgrade(raw));
    }
    pub(super) fn remove(&self, owner: ElementId) {
        self.nodes.borrow_mut().remove(&owner);
    }
    pub(super) fn nearest(&self, pointer: WindowPointer<'_>, owner: ElementId, axes: Drag) -> bool {
        let Some(distance) = pointer.distance_to(owner) else {
            return false;
        };
        !self.nodes.borrow().iter().any(|(id, node)| {
            if *id == owner
                || !pointer
                    .distance_to(*id)
                    .is_some_and(|depth| depth < distance)
            {
                return false;
            }
            node.upgrade().is_some_and(|raw| {
                let raw = raw.borrow();
                raw.alive
                    && raw.options.listener
                    && !raw.options.propagation
                    && axes
                        .axes()
                        .iter()
                        .any(|axis| raw.options.axes.contains(*axis))
            })
        })
    }
    pub(super) fn acquire(&self, axes: Drag) -> Option<Rc<Cell<bool>>> {
        let selected = [
            axes.contains(super::Property::X),
            axes.contains(super::Property::Y),
        ];
        let mut locks = self.axes.borrow_mut();
        if locks
            .iter()
            .zip(selected)
            .any(|(lock, selected)| selected && lock.upgrade().is_some_and(|lock| lock.get()))
        {
            return None;
        }
        let lease = Rc::new(Cell::new(true));
        for (lock, selected) in locks.iter_mut().zip(selected) {
            if selected {
                *lock = Rc::downgrade(&lease);
            }
        }
        Some(lease)
    }
}
