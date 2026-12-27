use crate::{build::BuildContext, ids::ElementId};
use gfx_motion::{AnimationHandle, Generator, MotionValue, Runtime, Sample, Scope, Transition};
use std::{collections::HashMap, rc::Rc, time::Instant};

pub(crate) struct NativeRuntime {
    epoch: Instant,
    pub(crate) runtime: Runtime,
    scopes: HashMap<ElementId, Scope>,
    pub(crate) sources: super::sources::Sources,
}
impl NativeRuntime {
    pub(crate) fn new(epoch: Instant, redraw: Rc<std::cell::Cell<bool>>) -> Self {
        Self {
            epoch,
            sources: super::sources::Sources::new(redraw.clone()),
            runtime: Runtime::with_wake(Some(Rc::new(move || redraw.set(true)))),
            scopes: HashMap::new(),
        }
    }
    fn time(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.epoch).as_secs_f64() * 1000.0
    }
    pub(crate) fn context(&mut self, owner: ElementId) -> MotionContext<'_> {
        self.runtime
            .sync_time(self.time(Instant::now()))
            .expect("native monotonic clock");
        let scope = self
            .scopes
            .entry(owner)
            .or_insert_with(|| self.runtime.scope())
            .clone();
        MotionContext {
            runtime: &mut self.runtime,
            scope,
            owner,
            sources: &self.sources,
            scene: None,
            tree: None,
        }
    }
    pub(crate) fn update(&mut self, now: Instant) -> anyhow::Result<()> {
        let time = self.time(now);
        self.runtime.sync_time(time)?;
        self.sources.begin_frame();
        self.sources.update_inputs(time)?;
        let mut failure = None;
        let result = self.runtime.update_with_commit(time, || {
            self.sources
                .update_outputs(time)
                .map(|_| ())
                .map_err(|error| {
                    failure = Some(error);
                    gfx_motion::Error::OutputRejected
                })
        });
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(result?)
    }
    pub(crate) fn flush_sources(&mut self) -> anyhow::Result<bool> {
        let changed = self.sources.update_inputs(self.runtime.time())?;
        let time = self.runtime.time();
        let values = self.runtime.values();
        let pending = values.has_pending();
        values.flush(time)?;
        let outputs = self.sources.update_outputs(time)?;
        Ok(changed || pending || outputs)
    }
    pub(crate) fn has_running(&self) -> bool {
        self.runtime.has_running() || self.sources.has_pending()
    }
    pub(crate) fn schedule(&self, now: Instant) -> crate::motion::binding::manager::MotionSchedule {
        let wake = self.runtime.wake(self.time(now));
        crate::motion::binding::manager::MotionSchedule {
            continuous: wake.continuous || self.sources.has_pending(),
            next_wake: wake
                .after_ms
                .and_then(|ms| std::time::Duration::try_from_secs_f64(ms / 1000.0).ok())
                .and_then(|delay| now.checked_add(delay)),
        }
    }
    pub(crate) fn remove(&mut self, owner: ElementId) {
        self.sources.retire(owner);
        if let Some(scope) = self.scopes.remove(&owner) {
            self.runtime.retire(&scope).expect("local motion scope");
        }
    }
    pub(crate) fn seek(&self, owner: ElementId, time: std::time::Duration) -> anyhow::Result<()> {
        if let Some(scope) = self.scopes.get(&owner) {
            for handle in self.runtime.handles(scope)? {
                handle.seek(time.as_secs_f64() * 1000.0)?;
            }
        }
        Ok(())
    }
    pub(crate) fn cancel(&self, owner: ElementId) {
        if let Some(scope) = self.scopes.get(&owner) {
            for handle in self.runtime.handles(scope).expect("local motion scope") {
                let _ = handle.cancel();
            }
        }
    }
}

pub struct MotionContext<'a> {
    pub(crate) runtime: &'a mut Runtime,
    pub(crate) scope: Scope,
    pub(crate) owner: ElementId,
    pub(crate) sources: &'a super::sources::Sources,
    pub(crate) scene: Option<&'a mut crate::scene::scene::Scene>,
    pub(crate) tree: Option<&'a crate::layout::LayoutTree>,
}
impl MotionContext<'_> {
    pub fn values(&mut self) -> &mut gfx_motion::value::ValueGraph {
        self.runtime.values()
    }
    pub(crate) fn register_playback(
        &mut self,
        playback: gfx_motion::Playback,
        output: impl Fn(Sample, f64) -> Result<(), gfx_motion::Error> + 'static,
        complete: Option<Box<dyn Fn()>>,
    ) -> anyhow::Result<AnimationHandle> {
        Ok(self
            .runtime
            .register_playback(&self.scope, playback, output, complete)?)
    }
    pub fn animate(
        &mut self,
        value: &MotionValue,
        target: f64,
        transition: Transition,
    ) -> anyhow::Result<AnimationHandle> {
        let generator =
            transition.generator(value.get(), target, value.velocity(self.runtime.time()))?;
        Ok(self
            .runtime
            .animate(&self.scope, value, generator, transition.playback)?)
    }
    pub fn register(
        &mut self,
        generator: impl Into<Generator>,
        transition: Transition,
        output: impl Fn(Sample, f64) -> Result<(), gfx_motion::Error> + 'static,
        complete: Option<Box<dyn Fn()>>,
    ) -> anyhow::Result<AnimationHandle> {
        Ok(self.runtime.register(
            &self.scope,
            generator,
            transition.playback,
            output,
            complete,
        )?)
    }
    pub fn time(&self) -> f64 {
        self.runtime.time()
    }
    /// The resolved repeat phase is needed by native typed keyframe templates.
    pub fn register_with_phase(
        &mut self,
        generator: impl Into<Generator>,
        transition: Transition,
        output: impl Fn(Sample, f64, gfx_motion::playback::Phase) -> Result<(), gfx_motion::Error>
        + 'static,
        complete: Option<Box<dyn Fn()>>,
    ) -> anyhow::Result<AnimationHandle> {
        Ok(self.runtime.register_with_phase(
            &self.scope,
            generator,
            transition.playback,
            output,
            complete,
        )?)
    }
}
impl BuildContext<'_> {
    /// Attach animation work to one real native node; actual unmount retires all its handles.
    pub fn motion(&mut self, owner: ElementId) -> anyhow::Result<MotionContext<'_>> {
        self.validate_owner(owner)?;
        let mut motion = self
            .motion_manager
            .motion_context(owner, self.redraw_signal.clone());
        motion.scene = Some(self.scene);
        motion.tree = Some(self.tree);
        Ok(motion)
    }
}
