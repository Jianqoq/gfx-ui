//! Intrinsic dimensions are measured in batched layout passes before a scene is exposed.
//! Measurement never samples a clock: accepted numeric endpoints use ordinary core Playback.
use super::*;
use crate::layout::Style;
use std::rc::Weak;
pub(super) const DIMENSIONS: [Property; 2] = [Property::Width, Property::Height];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Source,
    Target,
}
pub(super) struct Request {
    pub(super) target: transaction::Target,
    source_auto: [bool; 2],
    target_auto: [bool; 2],
    explicit_auto: [bool; 2],
    stage: Stage,
    applied: bool,
    run: Option<(
        Weak<RefCell<super::super::orchestration::Plan>>,
        AnimationType,
    )>,
}
#[derive(Clone, Copy)]
pub(super) enum Command {
    Pause,
    Play,
    Complete,
    Seek(f64),
}
impl Command {
    fn apply(self, handle: &AnimationHandle) -> Result<(), gfx_motion::Error> {
        match self {
            Self::Pause => handle.pause(),
            Self::Play => handle.play(),
            Self::Complete => handle.complete(),
            Self::Seek(time) => handle.seek(time),
        }
    }
}
impl Node {
    pub(super) fn auto_idle(&self, index: usize) -> bool {
        self.auto_target[index]
            && self.channels.get(&DIMENSIONS[index]).is_none_or(|channel| {
                !channel.handle.has_pending()
                    && channel.handle.current().is_none_or(|sample| sample.done)
            })
    }
}
impl MotionController {
    pub(in crate::motion) fn sync_environment(&self, style: &Style) {
        let mut node = self.0.borrow_mut();
        node.authored_auto = [style.preferred_width(), style.height.get()]
            .map(|value| !value.into_raw().is_length_or_percentage());
    }
    pub(super) fn queue_pending(&self, command: Command) {
        let mut node = self.0.borrow_mut();
        if node.measurement.is_some() {
            node.pending_commands.push(command);
        }
    }
    pub(super) fn replay_pending_commands(&self) -> anyhow::Result<()> {
        let commands = std::mem::take(&mut self.0.borrow_mut().pending_commands);
        for command in commands {
            self.command(|handle| command.apply(handle))?;
        }
        Ok(())
    }
    pub(super) fn pending_matches(
        &self,
        props: Option<&MotionProps>,
        activation: Option<&orchestration::Activation>,
    ) -> bool {
        let node = self.0.borrow();
        node.measurement.as_ref().is_some_and(|request| {
            request.target.snapshot.revision == node.revision
                && props.is_none_or(|props| props == &request.target.snapshot.props)
                && activation == request.target.activation.as_ref()
        })
    }
    pub(super) fn defer_measurement(
        &self,
        ctx: &mut BuildContext<'_>,
        target: transaction::Target,
    ) -> anyhow::Result<bool> {
        let mut source_auto = [false; 2];
        let mut target_auto = [false; 2];
        let mut explicit_auto = [false; 2];
        let run;
        {
            let node = self.0.borrow();
            for (index, property) in DIMENSIONS.into_iter().enumerate() {
                let higher = target.layers.iter().any(|(kind, layer)| {
                    *kind > AnimationType::Animate && layer.0.contains_key(&property)
                });
                explicit_auto[index] = target.snapshot.props.auto_dimensions[index] && !higher;
                let fallback = !target.target.0.contains_key(&property)
                    && target.snapshot.previous_target_keys.contains(&property)
                    && node.authored_auto[index];
                target_auto[index] = explicit_auto[index] || fallback;
                let touched = target.target.0.contains_key(&property)
                    || target.snapshot.previous_target_keys.contains(&property);
                source_auto[index] =
                    touched && (node.authored_auto[index] || node.auto_idle(index));
            }
            run = target.activation.as_ref().and_then(|activation| {
                node.runs
                    .get(&activation.kind)
                    .map(|run| (run.clone(), activation.kind))
            });
        }
        let needed = source_auto.into_iter().chain(target_auto).any(|auto| auto);
        let retired = self.0.borrow_mut().measurement.take();
        drop(retired);
        if !needed {
            target.commit(self, ctx)?;
            self.replay_pending_commands()?;
            return Ok(false);
        }
        // Reject unsupported/nonfinite declarations before changing even a measurement layer.
        self.validate_target(&target.target)?;
        let slot = self.0.borrow().presentation_slot;
        self.0.borrow_mut().measurement = Some(Box::new(Request {
            target,
            source_auto,
            target_auto,
            explicit_auto,
            stage: Stage::Source,
            applied: false,
            run,
        }));
        super::super::registry::Registry::get(ctx)
            .measurements
            .borrow_mut()
            .insert(slot, Rc::downgrade(&self.0));
        ctx.redraw_signal.set(true);
        Ok(true)
    }
    pub(in crate::motion) fn is_measuring(&self) -> bool {
        self.0.borrow().measurement.is_some()
    }
    pub(in crate::motion) fn measurement_style(&self) -> Option<(Visual, [bool; 2])> {
        let node = self.0.borrow();
        let request = node.measurement.as_ref()?;
        let (mut visual, auto) = if request.stage == Stage::Source {
            (self.native_visual_inner(&node), request.source_auto)
        } else {
            let keys: BTreeSet<_> = request
                .target
                .target
                .0
                .keys()
                .chain(request.target.snapshot.previous_target_keys.iter())
                .copied()
                .collect();
            (
                Visual(
                    keys.into_iter()
                        .filter(|property| property.affects_layout())
                        .map(|property| {
                            (
                                property,
                                request
                                    .target
                                    .target
                                    .0
                                    .get(&property)
                                    .copied()
                                    .unwrap_or_else(|| request.target.base.get(property)),
                            )
                        })
                        .collect(),
                ),
                request.target_auto,
            )
        };
        for (index, property) in DIMENSIONS.into_iter().enumerate() {
            if auto[index] {
                visual.0.remove(&property);
            }
        }
        drop(node);
        self.0
            .borrow_mut()
            .measurement
            .as_mut()
            .expect("live measurement")
            .applied = true;
        Some((visual, auto))
    }
    pub(in crate::motion) fn idle_auto(&self) -> [bool; 2] {
        let node = self.0.borrow();
        [node.auto_idle(0), node.auto_idle(1)]
    }
    pub(in crate::motion) fn accept_layout_size(&self, ctx: &SceneCtx<'_>) -> anyhow::Result<()> {
        let mut node = self.0.borrow_mut();
        let idle = [node.auto_idle(0), node.auto_idle(1)];
        if idle.into_iter().any(|value| value) {
            let size = css_size(ctx.tree, node.owner)?;
            let mut values = node.values.get_val();
            for (index, property) in DIMENSIONS.into_iter().enumerate() {
                if idle[index] {
                    values.set(property, size[index]);
                    node.auto_values[index] = Some(size[index]);
                }
            }
            node.values.set_if_changed(values);
        }
        Ok(())
    }
    pub(in crate::motion) fn cancel_measurement(
        &self,
        plan: &Rc<RefCell<super::super::orchestration::Plan>>,
    ) {
        let retired = {
            let mut node = self.0.borrow_mut();
            if node
                .measurement
                .as_ref()
                .and_then(|request| request.run.as_ref())
                .is_some_and(|(run, _)| run.ptr_eq(&Rc::downgrade(plan)))
            {
                node.pending_commands.clear();
                node.measurement.take()
            } else {
                None
            }
        };
        drop(retired);
    }
}
use super::super::native_style::css_size;
use crate::scene::scene_ctx::SceneCtx;
mod frame;
pub(crate) use frame::finish_measurements;
