//! Owner retirement must also run when the window drops its unmount registration uncalled.
use super::Node;
use crate::{ids::ElementId, motion::registry::Registry};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

pub(super) struct Retirement {
    node: Weak<RefCell<Node>>,
    registry: Weak<Registry>,
    owner: ElementId,
}
impl Retirement {
    pub fn new(node: &Rc<RefCell<Node>>, registry: &Rc<Registry>, owner: ElementId) -> Self {
        Self {
            node: Rc::downgrade(node),
            registry: Rc::downgrade(registry),
            owner,
        }
    }
}
impl Drop for Retirement {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            registry.remove(self.owner, &self.node);
        }
        let Some(node) = self.node.upgrade() else {
            return;
        };
        let (
            props,
            props_binding,
            channels,
            subscription,
            exit_group,
            geometry,
            shared,
            measurement,
        ) = {
            let mut node = node.borrow_mut();
            if !node.alive {
                return;
            }
            node.alive = false;
            node.changed();
            node.direct.clear();
            node.declarations.clear();
            node.active.clear();
            node.animate_keys.clear();
            node.target_keys.clear();
            node.exit_keys.clear();
            node.last_bounds = None;
            (
                std::mem::take(&mut node.props),
                node.props_binding.take(),
                std::mem::take(&mut node.channels),
                node.subscription.take(),
                node.exit_group.take(),
                node.geometry.take(),
                node.shared.take(),
                node.measurement.take(),
            )
        };
        // Handles are control references, not ownership. Explicit retirement stops drivers even
        // if another caller retains one. Publish/destroy resources outside the Node borrow:
        // geometry watchers and resolver/custom destructors can query this retired controller.
        for channel in channels.values() {
            channel.handle.retire();
        }
        if let Some(geometry) = &geometry {
            geometry.bounds.set_if_changed(None);
        }
        drop((
            props,
            props_binding,
            channels,
            subscription,
            exit_group,
            geometry,
            shared,
            measurement,
        ));
    }
}
