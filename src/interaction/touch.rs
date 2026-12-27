//! Raw touch uses the hit ancestry at contact start, independently of mouse promotion.
use crate::{
    ids::ElementId, input::ModifiersState, interaction::WindowPointer, layout::LayoutTree,
};
use smallvec::SmallVec;
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

pub(crate) struct TouchInput {
    pub id: u32,
    pub phase: TouchPhase,
    pub position: (f32, f32),
    pub modifiers: ModifiersState,
    pub sample_time: Option<Duration>,
}

#[derive(Clone, Debug)]
pub(crate) struct TouchFrame {
    pub id: u32,
    pub reported_id: u32,
    pub contacts: SmallVec<[TouchFrameContact; 2]>,
    pub sample_time: Option<Duration>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TouchFrameContact {
    pub id: u32,
    pub phase: TouchPhase,
    pub position: (f32, f32),
}

/// One active contact in a touch sequence. Positions use logical window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchPoint {
    /// Identifies this contact until it lifts.
    pub id: u32,
    /// The position where this contact first landed.
    pub origin: (f32, f32),
    /// Position in the preceding frame, or the down position for a new contact.
    pub previous_position: (f32, f32),
    /// The position in the current native frame.
    pub position: (f32, f32),
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum ContactState {
    #[default]
    Active,
    Claimed,
    Ended,
}

/// A claim on a live touch gesture. Keeping this handle cannot retain a widget or a window.
#[derive(Clone)]
pub struct TouchContact(Rc<Cell<ContactState>>);
impl TouchContact {
    pub(crate) fn new() -> Self {
        Self(Rc::default())
    }

    /// Consume this live contact's compatibility mouse click after recognizing a gesture.
    pub fn claim(&self) -> bool {
        if self.0.get() == ContactState::Ended {
            return false;
        }
        self.0.set(ContactState::Claimed);
        true
    }

    pub(crate) fn is_claimed(&self) -> bool {
        self.0.get() == ContactState::Claimed
    }

    pub(crate) fn end(&self) -> bool {
        self.0.replace(ContactState::Ended) == ContactState::Claimed
    }
}

#[derive(Clone, Copy)]
pub struct WindowTouch<'a> {
    pub phase: TouchPhase,
    pub position: (f32, f32),
    pub modifiers: ModifiersState,
    contact: &'a TouchContact,
    origin: WindowPointer<'a>,
    sample_time: Option<Duration>,
    points: &'a [TouchPoint],
    released: &'a [u32],
    reported_id: Option<u32>,
    contacts_changed: bool,
}
impl<'a> WindowTouch<'a> {
    pub(crate) fn new(
        phase: TouchPhase,
        position: (f32, f32),
        modifiers: ModifiersState,
        target: Option<ElementId>,
        contact: &'a TouchContact,
        tree: &'a LayoutTree,
        sample_time: Option<Duration>,
    ) -> Self {
        Self {
            phase,
            position,
            modifiers,
            contact,
            origin: WindowPointer::new(position, target, tree, &[], modifiers)
                .with_device(super::PointerDevice::Touch),
            sample_time,
            points: &[],
            released: &[],
            reported_id: None,
            contacts_changed: false,
        }
    }

    pub(crate) fn with_contacts(
        mut self,
        points: &'a [TouchPoint],
        changed: bool,
        reported_id: u32,
    ) -> Self {
        self.points = points;
        self.contacts_changed = changed;
        self.reported_id = Some(reported_id);
        self
    }

    pub(crate) fn with_released(mut self, released: &'a [u32]) -> Self {
        self.released = released;
        self
    }

    /// IDs of contacts released in this native frame. If the first pointer notification
    /// was a release, its ID comes first. Any remaining releases follow the frame's
    /// order. Primary observers and cancelled sequences return an empty slice.
    pub fn released_ids(self) -> &'a [u32] {
        self.released
    }

    /// Number of contacts still down in this frame. Primary observers see at most one.
    pub fn active_contacts(self) -> usize {
        if matches!(self.phase, TouchPhase::Started | TouchPhase::Moved) {
            self.points.len().max(1)
        } else {
            0
        }
    }

    /// Active contacts in one frame, ordered by ID, for sequence observers. Each contact
    /// keeps its own down position when other contacts join or lift. Primary observers and
    /// terminal sequence events return an empty slice.
    pub fn points(self) -> &'a [TouchPoint] {
        self.points
    }

    /// ID of the contact whose native pointer message first delivered this frame.
    /// It may be absent from `points()` when the message lifts that contact.
    /// Primary observers and terminal sequence events return `None`.
    pub fn reported_id(self) -> Option<u32> {
        self.reported_id
    }

    /// On a sequence's move, indicates that the centroid changed its contributing contacts.
    /// Rebase centroid deltas at this position. Individual contacts keep their own origins.
    pub fn contacts_changed(self) -> bool {
        self.contacts_changed
    }

    /// Whether the original contact hit this owner or one of its descendants.
    pub fn started_within(self, owner: ElementId) -> bool {
        self.origin.is_within(owner)
    }

    /// The original hit and its nearest-to-farthest ancestors in its physical layout domain.
    /// Scroll consumers use this path so a floating surface cannot pan a logical owner behind it.
    pub fn origin_path(self) -> impl Iterator<Item = ElementId> + 'a {
        self.origin.local_ancestor_ids()
    }

    pub fn contact(self) -> TouchContact {
        self.contact.clone()
    }

    /// Native input time from a monotonic system counter. Use differences between samples.
    /// Cancellation and input without a native timestamp return `None`.
    pub fn sample_time(self) -> Option<Duration> {
        self.sample_time
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build::Widget, elements::Rect, testing::with_build_context};

    #[test]
    fn the_original_touch_route_stops_at_the_physical_root() {
        with_build_context(|ctx| {
            let outside = Rect::build(ctx).unwrap();
            let surface = Rect::build(ctx).unwrap();
            let viewport = Rect::build(ctx).unwrap();
            let hit = Rect::build(ctx).unwrap();
            ctx.tree
                .set_children(outside.id(), &[surface.id()])
                .unwrap();
            ctx.tree
                .set_children(surface.id(), &[viewport.id()])
                .unwrap();
            ctx.tree.set_children(viewport.id(), &[hit.id()]).unwrap();
            ctx.set_window_layout_root(surface.as_ref(), true).unwrap();
            let contact = TouchContact::new();
            for phase in [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended] {
                let touch = WindowTouch::new(
                    phase,
                    (8., 9.),
                    ModifiersState::empty(),
                    Some(hit.id()),
                    &contact,
                    ctx.tree,
                    None,
                );
                assert!(touch.started_within(outside.id()));
                assert_eq!(
                    touch.origin_path().collect::<Vec<_>>(),
                    [hit.id(), viewport.id(), surface.id()]
                );
            }
            let miss = WindowTouch::new(
                TouchPhase::Started,
                (0., 0.),
                ModifiersState::empty(),
                None,
                &contact,
                ctx.tree,
                None,
            );
            assert_eq!(miss.origin_path().next(), None);
        });
    }

    #[test]
    fn native_touch_claim_cannot_escape_its_contact_lifetime() {
        let tap = TouchContact::new();
        assert!(!tap.end());
        assert!(!tap.claim());
        let hold = TouchContact::new();
        let delayed = hold.clone();
        assert!(delayed.claim());
        assert!(hold.is_claimed());
        assert!(hold.end());
        assert!(!delayed.claim());
        assert!(!hold.end());
        assert!(!TouchContact::new().is_claimed());
    }
}
