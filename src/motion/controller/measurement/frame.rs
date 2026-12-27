//! Batched source/end layout acceptance before any scene publication.
use super::*;
pub(crate) fn finish_measurements(
    ctx: &mut BuildContext<'_>,
    root: ElementId,
) -> anyhow::Result<bool> {
    use crate::motion::registry::Registry;
    let Some(registry) = ctx
        .scene
        .window_shared
        .existing::<Registry>(ctx.tree.scope())
    else {
        return Ok(false);
    };
    if registry.measurements.borrow().is_empty() {
        return Ok(false);
    }
    let entries = registry
        .measurements
        .borrow()
        .values()
        .cloned()
        .collect::<Vec<_>>();
    let mut controls = Vec::new();
    for weak in entries {
        let Some(node) = weak.upgrade() else {
            continue;
        };
        let current = node.borrow();
        if current.measurement.is_none() || !current.is_live_in(ctx.tree.scope()) {
            continue;
        }
        if ctx
            .tree
            .node(current.owner)?
            .ancestors()
            .any(|node| node.id() == root)
        {
            controls.push(MotionController(node.clone()));
        }
    }
    registry.measurements.borrow_mut().retain(|_, weak| {
        weak.upgrade()
            .is_some_and(|node| node.borrow().measurement.is_some())
    });
    if controls.is_empty() {
        return Ok(false);
    }
    let stage = controls[0]
        .0
        .borrow()
        .measurement
        .as_ref()
        .expect("pending request")
        .stage;
    let mixed = controls.iter().any(|control| {
        control
            .0
            .borrow()
            .measurement
            .as_ref()
            .expect("pending request")
            .stage
            != stage
    });
    if mixed {
        for control in controls {
            let mut node = control.0.borrow_mut();
            let request = node.measurement.as_mut().expect("pending request");
            request.stage = Stage::Source;
            request.applied = false;
        }
        return Ok(true);
    }
    if controls.iter().any(|control| {
        !control
            .0
            .borrow()
            .measurement
            .as_ref()
            .expect("pending request")
            .applied
    }) {
        return Ok(true);
    }
    // Read every endpoint before modifying any candidate. Coupled intrinsic sizes therefore
    // describe the same laid-out tree, independent of parent/child finalization order.
    let sizes = controls
        .iter()
        .map(|control| css_size(ctx.tree, control.0.borrow().owner))
        .collect::<anyhow::Result<Vec<_>>>()?;
    if stage == Stage::Source {
        for (control, size) in controls.iter().zip(sizes) {
            let mut node = control.0.borrow_mut();
            let idle = [node.auto_idle(0), node.auto_idle(1)];
            let authored = node.authored_auto;
            let request = node.measurement.as_mut().expect("pending request");
            for (index, property) in DIMENSIONS.into_iter().enumerate() {
                if request.source_auto[index] {
                    if authored[index] {
                        request.target.base.set(property, size[index]);
                    }
                    let unowned = !request
                        .target
                        .snapshot
                        .previous_target_keys
                        .contains(&property)
                        && !request.target.initial_keys.contains(&property)
                        && !request.target.snapshot.direct.contains_key(&property);
                    if idle[index] || unowned {
                        request.target.values.set(property, size[index]);
                    }
                }
            }
            request.stage = Stage::Target;
            request.applied = false;
        }
        return Ok(true);
    }
    let mut prepared = Vec::new();
    for (control, size) in controls.iter().zip(sizes) {
        let mut node = control.0.borrow_mut();
        let revision = node.revision;
        let channels = node.channels.clone();
        let live_values = node.values.get_val();
        let request = node.measurement.as_mut().expect("pending request");
        anyhow::ensure!(
            request.target.snapshot.revision == revision,
            "motion configuration changed during measurement"
        );
        for (property, channel) in channels {
            if channel
                .handle
                .completion()
                .is_some_and(|token| token.status() == gfx_motion::CompletionStatus::Pending)
            {
                request
                    .target
                    .values
                    .set(property, live_values.get(property));
            }
        }
        for (index, property) in DIMENSIONS.into_iter().enumerate() {
            if request.target_auto[index] {
                if request.explicit_auto[index] {
                    request
                        .target
                        .layers
                        .entry(AnimationType::Animate)
                        .or_default()
                        .0
                        .insert(property, size[index]);
                    request.target.target.0.insert(property, size[index]);
                    request.target.animate_keys.insert(property);
                    if request
                        .target
                        .activation
                        .as_ref()
                        .is_some_and(|activation| activation.kind == AnimationType::Animate)
                    {
                        request.target.forced.insert(property);
                    }
                } else {
                    request.target.base.set(property, size[index]);
                }
                if request.target.blocked {
                    request.target.values.set(property, size[index]);
                }
            }
        }
        prepared.push(request.target.prepare()?);
    }
    for (control, prepared) in controls.iter().zip(prepared) {
        let request = control
            .0
            .borrow_mut()
            .measurement
            .take()
            .expect("prepared request");
        let Request {
            target,
            explicit_auto,
            run,
            ..
        } = *request;
        let auto_values = DIMENSIONS.map(|property| {
            target
                .layers
                .get(&AnimationType::Animate)
                .and_then(|layer| layer.0.get(&property))
                .copied()
        });
        target.commit_prepared(control, ctx, prepared)?;
        {
            let mut node = control.0.borrow_mut();
            node.auto_target = explicit_auto;
            node.auto_values = auto_values;
            node.ready_run = run;
            node.setup_dirty = true;
        }
        control.replay_pending_commands()?;
        registry
            .measurements
            .borrow_mut()
            .remove(&control.0.borrow().presentation_slot);
    }
    Ok(true)
}
