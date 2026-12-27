use std::collections::VecDeque;

use rustc_hash::{FxHashMap, FxHashSet};

use super::UiActionRequestParts;
use crate::window::platform_window::PlatformWindowId;

/// Preserves per-window automation ordering while a surface-deferred action waits for a present.
///
/// The queue is intentionally runner-owned: widget and renderer code report a deferred
/// transaction, while the event-loop boundary decides when it is safe to resume the action.
#[derive(Default)]
pub(crate) struct UiActionDispatchQueue {
    actions: FxHashMap<PlatformWindowId, VecDeque<UiActionRequestParts>>,
    waiting_for_present: FxHashSet<PlatformWindowId>,
    resume_scheduled: FxHashSet<PlatformWindowId>,
}

impl UiActionDispatchQueue {
    pub(crate) fn submit(&mut self, request: UiActionRequestParts) -> Option<UiActionRequestParts> {
        let target = request.target;
        if self.actions.contains_key(&target)
            || self.waiting_for_present.contains(&target)
            || self.resume_scheduled.contains(&target)
        {
            self.actions.entry(target).or_default().push_back(request);
            None
        } else {
            Some(request)
        }
    }

    pub(crate) fn defer(&mut self, request: UiActionRequestParts) {
        let target = request.target;
        self.actions.entry(target).or_default().push_front(request);
        self.waiting_for_present.insert(target);
        self.resume_scheduled.remove(&target);
    }

    pub(crate) fn take_after_present(
        &mut self,
        target: PlatformWindowId,
    ) -> Option<UiActionRequestParts> {
        self.waiting_for_present
            .remove(&target)
            .then(|| self.pop_front(target))
            .flatten()
    }

    pub(crate) fn schedule_next(&mut self, target: PlatformWindowId) -> bool {
        !self.waiting_for_present.contains(&target)
            && self.actions.contains_key(&target)
            && self.resume_scheduled.insert(target)
    }

    pub(crate) fn take_scheduled(
        &mut self,
        target: PlatformWindowId,
    ) -> Option<UiActionRequestParts> {
        self.resume_scheduled
            .remove(&target)
            .then(|| self.pop_front(target))
            .flatten()
    }

    pub(crate) fn drain_target(
        &mut self,
        target: PlatformWindowId,
    ) -> impl Iterator<Item = UiActionRequestParts> {
        self.waiting_for_present.remove(&target);
        self.resume_scheduled.remove(&target);
        self.actions.remove(&target).unwrap_or_default().into_iter()
    }

    fn pop_front(&mut self, target: PlatformWindowId) -> Option<UiActionRequestParts> {
        let (request, empty) = {
            let actions = self.actions.get_mut(&target)?;
            let request = actions.pop_front();
            (request, actions.is_empty())
        };
        if empty {
            self.actions.remove(&target);
        }
        request
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::automation::UiAction;

    fn request(target: PlatformWindowId, action: UiAction) -> UiActionRequestParts {
        UiActionRequestParts {
            target,
            action,
            change_source: None,
            completion: None,
        }
    }

    #[test]
    fn deferred_action_blocks_later_actions_until_a_present() {
        let target = PlatformWindowId::next().unwrap();
        let mut queue = UiActionDispatchQueue::default();
        let first = request(target, UiAction::RenderFrame);
        let second = request(target, UiAction::ResetInput);

        queue.defer(first);
        assert!(queue.submit(second).is_none());
        assert!(matches!(
            queue.take_after_present(target).unwrap().action,
            UiAction::RenderFrame
        ));
        assert!(queue.schedule_next(target));
        assert!(matches!(
            queue.take_scheduled(target).unwrap().action,
            UiAction::ResetInput
        ));
    }

    #[test]
    fn repeated_present_cannot_skip_the_scheduled_head() {
        let target = PlatformWindowId::next().unwrap();
        let mut queue = UiActionDispatchQueue::default();
        queue.defer(request(target, UiAction::RenderFrame));
        assert!(
            queue
                .submit(request(target, UiAction::ResetInput))
                .is_none()
        );

        let _ = queue.take_after_present(target).unwrap();
        assert!(queue.schedule_next(target));
        assert!(queue.take_after_present(target).is_none());
        assert!(matches!(
            queue.take_scheduled(target).unwrap().action,
            UiAction::ResetInput
        ));
    }

    #[test]
    fn deferred_ordering_is_isolated_per_window() {
        let deferred = PlatformWindowId::next().unwrap();
        let ready = PlatformWindowId::next().unwrap();
        let mut queue = UiActionDispatchQueue::default();

        queue.defer(request(deferred, UiAction::RenderFrame));
        assert!(
            queue
                .submit(request(deferred, UiAction::ResetInput))
                .is_none()
        );
        assert!(matches!(
            queue.submit(request(ready, UiAction::ResetInput)),
            Some(UiActionRequestParts {
                action: UiAction::ResetInput,
                ..
            })
        ));
    }

    #[test]
    fn closing_a_window_drains_deferred_and_queued_actions_in_fifo_order() {
        let target = PlatformWindowId::next().unwrap();
        let mut queue = UiActionDispatchQueue::default();
        queue.defer(request(target, UiAction::RenderFrame));
        assert!(
            queue
                .submit(request(target, UiAction::ResetInput))
                .is_none()
        );

        let drained: Vec<_> = queue
            .drain_target(target)
            .map(|request| request.action)
            .collect();
        assert!(matches!(
            drained.as_slice(),
            [UiAction::RenderFrame, UiAction::ResetInput]
        ));
        assert!(matches!(
            queue.submit(request(target, UiAction::ResetInput)),
            Some(UiActionRequestParts {
                action: UiAction::ResetInput,
                ..
            })
        ));
    }
}
