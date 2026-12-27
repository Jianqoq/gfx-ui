//! Drag leases replace the axis driver; declarative retargets and exit can revoke them.
use super::*;
use gfx_motion::{Inertia, Playback, PlaybackOptions};

impl Node {
    fn drag_base(&mut self, property: Property, value: f64) {
        if self.animate_keys.contains(&property) {
            return;
        }
        self.base.set(property, value);
        if !self.target_keys.contains(&property) {
            if let Some(declaration) = self.declarations.get_mut(&property) {
                declaration.value = value;
            }
            if let Some(direct) = self.direct.get_mut(&property) {
                direct.declaration.value = value;
            }
        }
    }
}

impl MotionController {
    pub(in crate::motion) fn stop_axes(&self, axes: &[Property]) -> anyhow::Result<()> {
        let node = self.0.borrow();
        for property in axes {
            if let Some(channel) = node.channels.get(property) {
                channel.handle.stop()?;
            }
        }
        Ok(())
    }
    pub(in crate::motion) fn drag_settled(&self, key: u64, axes: &[Property]) -> Option<bool> {
        let node = self.0.borrow();
        if !node.alive
            || axes.iter().any(|property| {
                !node
                    .direct
                    .get(property)
                    .is_some_and(|direct| direct.key == key)
            })
        {
            return None;
        }
        let mut settled = true;
        for channel in axes
            .iter()
            .filter_map(|property| node.channels.get(property))
        {
            if matches!(
                channel.handle.state(),
                None | Some(
                    gfx_motion::PlaybackState::Stopped | gfx_motion::PlaybackState::Cancelled
                )
            ) {
                return None;
            }
            settled &= !channel.handle.has_pending()
                && channel.handle.current().is_some_and(|sample| sample.done);
        }
        Some(settled)
    }
    pub(in crate::motion) fn abandon_drag(&self, ctx: &mut BuildContext<'_>) -> anyhow::Result<()> {
        // A failed user callback must release input ownership too. Retiring the actual
        // drivers fixes the lifetime root; clearing feedback alone leaves manual writers.
        let result = self.set_active(ctx, AnimationType::Drag, false);
        let mut node = self.0.borrow_mut();
        node.validate(ctx)?;
        let axes = node.direct.keys().copied().collect::<Vec<_>>();
        for property in axes {
            if let Some(channel) = node.channels.remove(&property) {
                channel.handle.retire();
            }
            let declaration = node.declarations[&property];
            let direct = node.direct.get_mut(&property).unwrap();
            direct.manual = false;
            direct.declaration = declaration;
        }
        node.changed();
        result
    }
    pub(in crate::motion) fn claim_axes(
        &self,
        ctx: &BuildContext<'_>,
        axes: &[Property],
    ) -> anyhow::Result<u64> {
        let mut node = self.0.borrow_mut();
        node.validate(ctx)?;
        anyhow::ensure!(node.configured, "motion must be prepared before dragging");
        anyhow::ensure!(
            !node.active.contains(&AnimationType::Exit),
            "cannot drag an exiting node"
        );
        node.direct_key = node
            .direct_key
            .checked_add(1)
            .expect("motion input generation exhausted");
        let key = node.direct_key;
        for &property in axes {
            anyhow::ensure!(
                matches!(property, Property::X | Property::Y),
                "drag requires a translation axis"
            );
        }
        for &property in axes {
            if let Some(channel) = node.channels.remove(&property) {
                channel.handle.retire();
            }
            let declaration = node.declarations[&property];
            node.direct.insert(
                property,
                Direct {
                    key,
                    manual: true,
                    declaration,
                },
            );
        }
        node.changed();
        Ok(key)
    }
    pub(in crate::motion) fn write_axes(
        &self,
        ctx: &BuildContext<'_>,
        key: u64,
        updates: &[(Property, f64)],
    ) -> anyhow::Result<bool> {
        let mut node = self.0.borrow_mut();
        node.validate(ctx)?;
        if !updates.iter().all(|(p, _)| {
            node.direct
                .get(p)
                .is_some_and(|direct| direct.key == key && direct.manual)
        }) {
            return Ok(false);
        }
        for (_, value) in updates {
            anyhow::ensure!(value.is_finite(), "drag value must remain finite");
        }
        let mut values = node.values.get_val();
        for &(property, value) in updates {
            values.set(property, value);
            node.drag_base(property, value);
        }
        node.values.set_if_changed(values);
        node.changed();
        Ok(true)
    }
    pub(in crate::motion) fn release_axes(
        &self,
        ctx: &mut BuildContext<'_>,
        key: u64,
        updates: Vec<(Property, Option<Inertia>)>,
    ) -> anyhow::Result<()> {
        let prepared = updates
            .into_iter()
            .map(|(property, inertia)| {
                Ok((
                    property,
                    inertia
                        .map(|generator| Playback::new(generator, PlaybackOptions::default()))
                        .transpose()?,
                ))
            })
            .collect::<Result<Vec<_>, gfx_motion::Error>>()?;
        let mut node = self.0.borrow_mut();
        node.validate(ctx)?;
        let owner = node.owner;
        let mut motion = ctx.motion(owner)?;
        for (property, playback) in prepared {
            if !node
                .direct
                .get(&property)
                .is_some_and(|direct| direct.key == key && direct.manual)
            {
                continue;
            }
            let declaration = node.declarations[&property];
            node.direct.insert(
                property,
                Direct {
                    key,
                    manual: false,
                    declaration,
                },
            );
            if let Some(playback) = playback {
                let output = Rc::downgrade(&self.0);
                let handle = motion.register_playback(
                    playback,
                    move |sample, _| {
                        if let Some(output) = output.upgrade() {
                            let mut node = output.borrow_mut();
                            if node.alive
                                && node
                                    .direct
                                    .get(&property)
                                    .is_some_and(|direct| direct.key == key && !direct.manual)
                            {
                                let mut values = node.values.get_val();
                                values.set(property, sample.value);
                                node.drag_base(property, sample.value);
                                node.values.set_if_changed(values);
                            }
                        }
                        Ok(())
                    },
                    None,
                )?;
                node.channels.insert(
                    property,
                    Channel {
                        handle,
                        target: declaration.value,
                        transition: declaration.transition,
                        css_tween: None,
                    },
                );
            }
        }
        node.changed();
        Ok(())
    }
}
