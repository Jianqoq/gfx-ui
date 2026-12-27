//! Validated shared presentation snapshots and their weak handoff links.
use super::Key;
use crate::{
    motion::projection::Pose,
    var::{StateCell, WatchHandle},
};
use gfx_motion::{
    AnimationHandle, PlaybackState,
    layout::{Box2, Crossfade},
};
use std::{
    cell::{Cell, RefCell},
    rc::Weak,
};

#[derive(Clone, Copy)]
pub(in crate::motion) struct Snapshot {
    pub bounds: Box2,
    pub opacity: f64,
    pub values: super::Values,
}

pub(in crate::motion) struct State {
    pub(super) id: u32,
    pub(super) key: Key,
    pub(super) live: Cell<bool>,
    pub(super) present: Cell<bool>,
    pub(super) dependency: Cell<Option<u64>>,
    pub(super) crossfade: Cell<bool>,
    pub(super) hidden: Cell<bool>,
    pub(in crate::motion) lead: RefCell<Weak<State>>,
    pub(super) follow_watch: RefCell<Option<WatchHandle>>,
    pub(in crate::motion) pending: Cell<Option<Snapshot>>,
    pub(super) source: Cell<Option<Snapshot>>,
    pub(super) pose: Cell<Option<Pose>>,
    pub(in crate::motion) progress: StateCell<f64>,
    pub(super) handle: RefCell<Option<AnimationHandle>>,
    pub(super) opacity: Cell<f64>,
    pub(super) values: Cell<super::Values>,
    pub(super) measured: Cell<bool>,
    pub(super) followers: Cell<bool>,
    pub(super) wake: StateCell<u64>,
}
impl State {
    pub(super) fn invalidate(&self) {
        self.wake.set(self.wake.get_val().wrapping_add(1));
    }
    pub(in crate::motion) fn is_lead(&self) -> bool {
        self.lead
            .borrow()
            .upgrade()
            .is_some_and(|lead| lead.id == self.id)
    }
    pub(in crate::motion) fn projected(&self) -> Option<Box2> {
        self.pending
            .get()
            .map(|s| s.bounds)
            .or_else(|| {
                self.pose
                    .get()
                    .and_then(|pose| pose.bounds(self.progress.get_val()).ok())
            })
            .or_else(|| {
                (!self.measured.get())
                    .then(|| self.source.get().map(|s| s.bounds))
                    .flatten()
            })
    }
    pub(super) fn snapshot(&self) -> Option<Snapshot> {
        let bounds = if self.is_lead() {
            self.projected()
        } else {
            self.lead
                .borrow()
                .upgrade()
                .and_then(|lead| lead.projected())
                .or_else(|| self.projected())
        }?;
        Some(Snapshot {
            bounds,
            opacity: self.alpha(self.opacity.get()).ok()?,
            values: self.snapshot_values()?,
        })
    }
    pub(in crate::motion) fn follow_bounds(&self) -> Option<Box2> {
        (!self.is_lead())
            .then(|| {
                self.lead
                    .borrow()
                    .upgrade()
                    .and_then(|lead| lead.projected())
            })
            .flatten()
    }
    pub(in crate::motion) fn alpha(&self, own: f64) -> Result<f64, gfx_motion::Error> {
        if self.hidden.get() {
            return Ok(0.0);
        }
        let Some(lead) = self.lead.borrow().upgrade() else {
            return Ok(own);
        };
        if !lead.crossfade.get() {
            return Ok(if lead.id == self.id { own } else { 0.0 });
        }
        let Some(source) = lead.source.get() else {
            return Ok(if lead.id == self.id { own } else { 0.0 });
        };
        let alpha = Crossfade::sample(source.opacity, lead.opacity.get(), lead.progress.get_val())?;
        Ok(if lead.id == self.id {
            alpha.lead
        } else {
            alpha.follow
        })
    }
    pub(in crate::motion) fn publish(
        &self,
        pose: Option<Pose>,
        handle: Option<AnimationHandle>,
        opacity: f64,
    ) -> bool {
        self.opacity.set(opacity);
        self.measured.set(true);
        let changed = self.pose.replace(pose) != pose;
        *self.handle.borrow_mut() = handle;
        changed && self.is_lead() && self.followers.get()
    }
    pub(super) fn pending_exit(&self) -> bool {
        let Some(lead) = self.lead.borrow().upgrade() else {
            return false;
        };
        lead.pending.get().is_some()
            || lead.source.get().is_some()
                && lead.handle.borrow().as_ref().is_some_and(|handle| {
                    handle.has_pending()
                        || handle.current().is_some_and(|sample| !sample.done)
                            && matches!(
                                handle.state(),
                                Some(
                                    PlaybackState::Idle
                                        | PlaybackState::Running
                                        | PlaybackState::Paused
                                )
                            )
                })
    }
}
