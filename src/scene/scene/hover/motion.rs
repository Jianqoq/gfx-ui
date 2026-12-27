//! Motion hover owns pointer boundaries independently of routed `Hovered` callbacks.
use super::Scene;
use crate::{ids::ElementId, interaction::flags::Interaction, layout::LayoutTree, var::StateCell};
use fxhash::FxHashMap;
use smallvec::SmallVec;
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

pub(crate) struct MotionHover {
    pub(crate) active: StateCell<bool>,
    pub(crate) owns_hoverable: Cell<bool>,
}

struct Pressed {
    owner: ElementId,
    deferred_leave: bool,
}

#[derive(Default)]
pub(crate) struct HoverGestures {
    owners: FxHashMap<ElementId, Weak<MotionHover>>,
    inside: SmallVec<[ElementId; 8]>,
    pressed: SmallVec<[Pressed; 8]>,
}

impl HoverGestures {
    pub(crate) fn register(&mut self, owner: ElementId) -> Rc<MotionHover> {
        if let Some(hover) = self.get(owner) {
            return hover;
        }
        let hover = Rc::new(MotionHover {
            active: StateCell::new(false),
            owns_hoverable: Cell::new(false),
        });
        self.owners.insert(owner, Rc::downgrade(&hover));
        hover
    }

    pub(crate) fn get(&self, owner: ElementId) -> Option<Rc<MotionHover>> {
        self.owners.get(&owner).and_then(Weak::upgrade)
    }

    pub(crate) fn remove(&mut self, owner: ElementId) {
        if let Some(hover) = self.get(owner) {
            hover.active.set_if_changed(false);
        }
        self.owners.remove(&owner);
        self.inside.retain(|id| *id != owner);
        self.pressed.retain(|press| press.owner != owner);
    }

    pub(in crate::scene) fn press(&mut self) {
        self.pressed
            .extend(self.inside.iter().map(|&owner| Pressed {
                owner,
                deferred_leave: false,
            }));
    }

    pub(in crate::scene) fn release(&mut self) {
        for press in self.pressed.drain(..) {
            if press.deferred_leave
                && let Some(hover) = self.owners.get(&press.owner).and_then(Weak::upgrade)
            {
                hover.active.set_if_changed(false);
            }
        }
    }

    pub(in crate::scene) fn reset_where(&mut self, mut reset: impl FnMut(ElementId) -> bool) {
        let owners = &self.owners;
        let mut keep = |owner| {
            if !reset(owner) {
                return true;
            }
            if let Some(hover) = owners.get(&owner).and_then(Weak::upgrade) {
                hover.active.set_if_changed(false);
            }
            false
        };
        self.inside.retain(|id| keep(*id));
        self.pressed.retain(|press| keep(press.owner));
    }

    fn reconcile(
        &mut self,
        hits: &[ElementId],
        can_enter: bool,
        available: impl Fn(ElementId) -> bool,
    ) {
        self.reset_where(|owner| !available(owner));
        let next: SmallVec<[ElementId; 8]> = hits
            .iter()
            .copied()
            .filter(|id| {
                self.owners
                    .get(id)
                    .is_some_and(|lease| lease.strong_count() != 0)
                    && available(*id)
            })
            .collect();
        for &id in &self.inside {
            if next.contains(&id) {
                continue;
            }
            if let Some(press) = self.pressed.iter_mut().find(|press| press.owner == id) {
                // A pointerdown on this owner defers its leave until the window's
                // pointerup/cancel, even when there is no draggable capture.
                press.deferred_leave = true;
            } else if let Some(hover) = self.get(id) {
                hover.active.set_if_changed(false);
            }
        }
        if can_enter {
            for &id in next.iter().rev().filter(|id| !self.inside.contains(id)) {
                if let Some(press) = self.pressed.iter_mut().find(|press| press.owner == id) {
                    press.deferred_leave = false;
                }
                if let Some(hover) = self.get(id) {
                    hover.active.set_if_changed(true);
                }
            }
        }
        self.inside = next;
    }
}

impl Scene {
    pub(crate) fn reconcile_motion_hover(&mut self, tree: &LayoutTree) {
        if !self.pointer_position_known || self.motion_hover.owners.is_empty() {
            return;
        }
        let hits = if self.pointer_input_blocked {
            &[]
        } else {
            self.pointer_hit_path.as_slice()
        };
        let can_enter = !self.is_dragging() && !crate::motion::has_active_drag(self, tree);
        let flags = &self.flags;
        self.motion_hover.reconcile(hits, can_enter, |id| {
            flags
                .get(&id)
                .is_some_and(|flags| flags.accepts(Interaction::HOVERABLE))
        });
    }
}
