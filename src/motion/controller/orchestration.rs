//! Deferred activation shares the ordinary atomic track transaction.
use super::*;
use gfx_motion::{CompletionToken, variants::VariantContext};

#[derive(Clone, PartialEq)]
pub(super) struct Activation {
    pub kind: AnimationType,
    pub layer: Visual,
    pub delay: f64,
}
impl MotionController {
    pub(in crate::motion) fn defer_context(&self, inherited: VariantContext) {
        let mut node = self.0.borrow_mut();
        if node.inherited == inherited && node.configured {
            return;
        }
        let mut kinds = BTreeSet::from([AnimationType::Animate]);
        kinds.extend(node.inherited.active.iter().copied());
        kinds.extend(inherited.active.iter().copied());
        for kind in kinds {
            if !node.configured
                || node.inherited.labels.get(&kind) != inherited.labels.get(&kind)
                || node.inherited.active.contains(&kind) != inherited.active.contains(&kind)
            {
                node.orchestration_dirty.insert(kind);
            }
        }
        node.inherited = inherited;
        node.changed();
    }
    pub(in crate::motion) fn seed(&self, ctx: &mut BuildContext<'_>) -> anyhow::Result<()> {
        let snapshot = {
            let node = self.0.borrow();
            node.validate(ctx)?;
            if node.initialized {
                return Ok(());
            }
            node.snapshot(None)
        };
        let current = snapshot.values.visual();
        let velocity = Visual::default();
        let inputs = VariantInputs {
            custom: snapshot.props.custom.as_ref(),
            current: &current,
            velocity: &velocity,
        };
        let props = &snapshot.props;
        let initial = Self::initial(props, &snapshot.inherited, inputs)?;
        let mount_animate =
            Self::blocks_initial(props, &snapshot.inherited).then(|| initial.clone());
        self.validate_target(&initial)?;
        let initial_keys = if mount_animate.is_some() {
            Default::default()
        } else {
            initial.0.keys().copied().collect()
        };
        let mut values = snapshot.values;
        for (property, value) in initial.0 {
            values.set(property, value);
        }
        let declarations = PROPERTIES
            .into_iter()
            .map(|property| {
                let value = values.get(property);
                (
                    property,
                    Declaration {
                        value,
                        transition: props.transition_for(property, value, value),
                    },
                )
            })
            .collect();
        let mut node = self.0.borrow_mut();
        node.validate(ctx)?;
        anyhow::ensure!(
            node.revision == snapshot.revision,
            "motion configuration changed during initial resolution"
        );
        node.initialized = true;
        node.mount_blocked = mount_animate.is_some();
        node.mount_animate = mount_animate;
        node.initial_keys = initial_keys;
        node.configured = true;
        node.base = values;
        node.declarations = declarations;
        node.values.set_if_changed(values);
        node.changed();
        Ok(())
    }
    pub(in crate::motion) fn resolve_run(&self, kind: AnimationType) -> anyhow::Result<Visual> {
        if kind == AnimationType::Animate
            && let Some(layer) = &self.0.borrow().mount_animate
        {
            return Ok(layer.clone());
        }
        let snapshot = self.0.borrow().snapshot(None);
        if kind != AnimationType::Animate
            && !snapshot.active.contains(&kind)
            && !snapshot.inherited.active.contains(&kind)
        {
            return Ok(Visual::default());
        }
        let current = snapshot.values.visual();
        let velocity = Visual(
            snapshot
                .channels
                .iter()
                .filter_map(|(property, channel)| {
                    channel
                        .handle
                        .current()
                        .map(|sample| (*property, sample.velocity))
                })
                .collect(),
        );
        let layer = Self::layer(
            &snapshot.props,
            &snapshot.inherited,
            kind,
            VariantInputs {
                custom: snapshot.props.custom.as_ref(),
                current: &current,
                velocity: &velocity,
            },
        )?;
        self.validate_target(&layer)?;
        Ok(layer)
    }
    pub(in crate::motion) fn start_run(
        &self,
        ctx: &mut BuildContext<'_>,
        kind: AnimationType,
        layer: Visual,
        delay: f64,
    ) -> anyhow::Result<Option<Vec<(AnimationHandle, CompletionToken)>>> {
        let previous = self
            .0
            .borrow()
            .layer_values
            .get(&kind)
            .cloned()
            .unwrap_or_default();
        let mut properties: BTreeSet<_> =
            previous.0.keys().chain(layer.0.keys()).copied().collect();
        for (index, property) in measurement::DIMENSIONS.into_iter().enumerate() {
            if self.0.borrow().props.auto_dimensions[index] {
                properties.insert(property);
            }
        }
        let ready = {
            let mut node = self.0.borrow_mut();
            let ready = node.ready_run.as_ref().is_some_and(|(run, ready_kind)| {
                *ready_kind == kind
                    && node
                        .runs
                        .get(&kind)
                        .is_some_and(|current| run.ptr_eq(current))
            });
            if ready {
                node.ready_run = None;
            }
            ready
        };
        if !ready && !self.apply_with(ctx, None, Some(Activation { kind, layer, delay }))? {
            return Ok(None);
        }

        let mut node = self.0.borrow_mut();
        node.suspended.remove(&kind);
        if kind == AnimationType::Animate {
            node.mount_animate = None;
        }
        Ok(Some(
            properties
                .into_iter()
                .filter(|property| {
                    !node
                        .layer_values
                        .iter()
                        .any(|(other, layer)| *other > kind && layer.0.contains_key(property))
                })
                .filter_map(|property| node.channels.get(&property))
                .filter_map(|channel| {
                    channel
                        .handle
                        .completion()
                        .map(|token| (channel.handle.clone(), token))
                })
                .collect(),
        ))
    }
}
