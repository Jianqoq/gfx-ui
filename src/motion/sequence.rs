use super::{AnimationGroup, MotionContext, MotionValue, PlaybackOptions, timeline::Sequence};
use std::collections::BTreeMap;

impl MotionContext<'_> {
    /// Play compiled property tracks in this real native owner's existing animation scope.
    /// Dropping the returned weak controls does not stop playback; unmount retires the group.
    pub fn animate_sequence(
        &mut self,
        sequence: &Sequence,
        bindings: &BTreeMap<u64, MotionValue>,
        options: PlaybackOptions,
        complete: Option<Box<dyn Fn()>>,
    ) -> anyhow::Result<AnimationGroup> {
        Ok(self
            .runtime
            .animate_sequence(&self.scope, sequence, bindings, options, complete)?)
    }
}

#[cfg(test)]
mod tests;
