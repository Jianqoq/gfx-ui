use super::{Gesture, Scene, TouchContact, TouchPhase};
use crate::{
    build::Widget,
    input::ModifiersState,
    interaction::{TouchPoint, touch::TouchFrame},
    layout::LayoutTree,
};
use smallvec::SmallVec;

#[derive(Default)]
pub(in crate::scene) struct TouchSequence {
    active: Option<Sequence>,
    last_frame: Option<u32>,
    claimed_release: bool,
}

struct Sequence {
    gesture: Gesture,
    points: SmallVec<[TouchPoint; 2]>,
}

impl Sequence {
    fn point(&self, id: u32) -> Option<TouchPoint> {
        self.points
            .binary_search_by_key(&id, |point| point.id)
            .ok()
            .map(|index| self.points[index])
    }
}

impl TouchSequence {
    pub(super) fn suppresses_click(&self) -> bool {
        self.claimed_release
            || self
                .active
                .as_ref()
                .is_some_and(|active| active.gesture.claim.is_claimed())
    }
}

impl Scene {
    pub(crate) fn touch_frame_at<W: Widget>(
        &mut self,
        tree: &LayoutTree,
        root: Option<&W>,
        frame: TouchFrame,
        modifiers: ModifiersState,
    ) -> crate::errors::Result<()> {
        // Win32 sends a message for each changed contact in a shared frame.
        if self.touch_sequence.last_frame.replace(frame.id) == Some(frame.id) {
            return Ok(());
        }
        // Keep receiving release frames even if the last observer hides or unmounts. The
        // next down clears the retained compatibility-click claim even with no observers.
        let origin = if self.touch_sequence.active.is_none() {
            let Some(first) = frame
                .contacts
                .iter()
                .find(|contact| contact.phase == TouchPhase::Started)
            else {
                return Ok(());
            };
            self.touch_sequence.claimed_release = false;
            if self
                .touch_sequence_observers
                .as_ref()
                .is_none_or(|observers| observers.is_empty())
            {
                return Ok(());
            }
            Some(first.position)
        } else {
            None
        };
        let active = self.touch_sequence.active.as_ref();
        let previous = |id| active.and_then(|active| active.point(id));
        if frame
            .contacts
            .iter()
            .any(|contact| contact.phase == TouchPhase::Cancelled && previous(contact.id).is_some())
        {
            return self.cancel_touch_sequence(tree, None);
        }
        if origin.is_none()
            && !frame
                .contacts
                .iter()
                .any(|contact| previous(contact.id).is_some())
        {
            return Ok(());
        }
        let mut points = SmallVec::<[TouchPoint; 2]>::new();
        let mut released = SmallVec::<[u32; 2]>::new();
        let mut sum = (0., 0.);
        for contact in &frame.contacts {
            if matches!(contact.phase, TouchPhase::Started | TouchPhase::Moved) {
                let last = previous(contact.id);
                points.push(TouchPoint {
                    id: contact.id,
                    origin: last.map_or(contact.position, |point| point.origin),
                    previous_position: last.map_or(contact.position, |point| point.position),
                    position: contact.position,
                });
                sum.0 += contact.position.0;
                sum.1 += contact.position.1;
            } else if contact.phase == TouchPhase::Ended && previous(contact.id).is_some() {
                if contact.id == frame.reported_id {
                    released.insert(0, contact.id);
                } else {
                    released.push(contact.id);
                }
            }
        }
        if points.is_empty() {
            if let Some(active) = self.touch_sequence.active.as_mut() {
                active.gesture.sample_time = frame.sample_time;
                active.gesture.modifiers = modifiers;
            }
            return self.finish_touch_sequence(tree, TouchPhase::Ended, &released);
        }
        points.sort_unstable_by_key(|point| point.id);
        let count = points.len();
        let position = (sum.0 / count as f32, sum.1 / count as f32);
        let (phase, contacts_changed) = if let Some(active) = self.touch_sequence.active.as_mut() {
            let changed = active
                .points
                .iter()
                .map(|point| point.id)
                .ne(points.iter().map(|point| point.id));
            active.points = points;
            active.gesture.position = position;
            active.gesture.modifiers = modifiers;
            active.gesture.sample_time = frame.sample_time;
            (TouchPhase::Moved, changed)
        } else {
            self.touch_sequence.active = Some(Sequence {
                points,
                gesture: Gesture {
                    target: self.touch_target(tree, root, origin.unwrap())?,
                    position,
                    modifiers,
                    claim: TouchContact::new(),
                    sample_time: frame.sample_time,
                },
            });
            (TouchPhase::Started, false)
        };
        let active = self.touch_sequence.active.as_ref().unwrap();
        let event = active
            .gesture
            .event(tree, phase)
            .with_contacts(&active.points, contacts_changed, frame.reported_id)
            .with_released(&released);
        if let Some(observers) = self.touch_sequence_observers.as_ref() {
            observers.notify(event, |owner| tree.node(owner).is_ok())?;
        }
        Ok(())
    }

    pub(crate) fn cancel_touch_sequence(
        &mut self,
        tree: &LayoutTree,
        id: Option<u32>,
    ) -> crate::errors::Result<()> {
        if let Some(id) = id
            && !self
                .touch_sequence
                .active
                .as_ref()
                .is_some_and(|active| active.point(id).is_some())
        {
            return Ok(());
        }
        self.finish_touch_sequence(tree, TouchPhase::Cancelled, &[])
    }

    fn finish_touch_sequence(
        &mut self,
        tree: &LayoutTree,
        phase: TouchPhase,
        released: &[u32],
    ) -> crate::errors::Result<()> {
        let Some(active) = self.touch_sequence.active.take() else {
            return Ok(());
        };
        self.touch_sequence.claimed_release = active.gesture.claim.end();
        if let Some(observers) = self.touch_sequence_observers.as_ref() {
            observers.notify(
                active.gesture.event(tree, phase).with_released(released),
                |owner| tree.node(owner).is_ok(),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
