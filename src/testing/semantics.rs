//! Headless layout semantics and explicit scene-finalization stabilization.
use crate::{
    build::{BuildContext, Widget},
    ids::ElementId,
    scene::finalize::finalize_root_scene,
    semantics::AutomationSnapshot,
};
use rustc_hash::FxHashMap;
use std::ops::ControlFlow;

/// Build one layout frame and return the same semantic snapshot consumed by automation clients.
///
/// External component tests use this after model setup to verify resolved reactive semantics rather
/// than inspecting framework-private metadata handles. One owner-scoped frame-callback snapshot
/// is delivered first; requests queued by that delivery wait for the next semantic frame.
pub fn semantic_snapshot<W: Widget>(
    widget: &mut W,
    context: &mut BuildContext<'_>,
    size: (f32, f32),
) -> crate::errors::Result<AutomationSnapshot> {
    context.scene.frame_callbacks.run()?;
    match semantic_snapshot_attempt(widget, context, size)? {
        ControlFlow::Continue(snapshot) => Ok(snapshot),
        ControlFlow::Break(_) => Err(anyhow::anyhow!(
            "semantic test frame was invalidated during preparation or scene finalization"
        )
        .into()),
    }
}

/// Prepare measured content until its semantic scene is stable, using the real frame retry limit.
///
/// This delivers frame callbacks once, then drives headless layout/finalization. It does not
/// dispatch native input/layout hooks or prove GPU output.
/// Only an explicit layout retry is repeated. Reactive, traversal and geometry errors propagate
/// immediately, without parsing error messages or substituting an older snapshot.
pub fn settled_semantic_snapshot<W: Widget>(
    widget: &mut W,
    context: &mut BuildContext<'_>,
    size: (f32, f32),
) -> crate::errors::Result<AutomationSnapshot> {
    use crate::frame::MAX_FRAME_STABILIZATION_ATTEMPTS;
    context.scene.frame_callbacks.run()?;
    let mut last_retry = match semantic_snapshot_attempt(widget, context, size)? {
        ControlFlow::Continue(snapshot) => return Ok(snapshot),
        ControlFlow::Break(reason) => reason,
    };
    for _ in 1..MAX_FRAME_STABILIZATION_ATTEMPTS {
        match semantic_snapshot_attempt(widget, context, size)? {
            ControlFlow::Continue(snapshot) => return Ok(snapshot),
            ControlFlow::Break(reason) => last_retry = reason,
        }
    }
    Err(crate::errors::AppError::FrameDidNotStabilize {
        attempts: MAX_FRAME_STABILIZATION_ATTEMPTS,
        last_retry,
    })
}

fn semantic_snapshot_attempt<W: Widget>(
    widget: &mut W,
    context: &mut BuildContext<'_>,
    size: (f32, f32),
) -> crate::errors::Result<ControlFlow<crate::errors::FrameRetryReason, AutomationSnapshot>> {
    context.scene.set_viewport_size(size)?;
    context.begin_dynamic_mutation_phase()?;
    let traversal_result = widget.before_compute_layout(context, true);
    let mutation_result = context.finish_dynamic_mutation_phase();
    let mut errors = crate::errors::TeardownErrors::default();
    errors.record(traversal_result.map(|_| ()));
    errors.record(mutation_result);
    errors.finish()?;
    let layout_inputs_changed = context.reconcile_layout_inputs()?;
    context.scene.check_reactive_errors()?;
    if layout_inputs_changed {
        return Ok(ControlFlow::Break(
            crate::errors::FrameRetryReason::HookInvalidatedFrame,
        ));
    }
    context.compute_layout(widget.id(), size)?;

    let mut global_pos = FxHashMap::<ElementId, (f32, f32)>::default();
    let mut layout_global_pos = FxHashMap::<ElementId, (f32, f32)>::default();
    let mut need_redraw = false;
    finalize_root_scene(
        widget,
        context,
        &mut global_pos,
        &mut layout_global_pos,
        false,
        context.default_font,
        &mut need_redraw,
    )?;
    if need_redraw {
        return Ok(ControlFlow::Break(
            crate::errors::FrameRetryReason::HookInvalidatedFrame,
        ));
    }

    context.scene.check_reactive_errors()?;
    context
        .scene
        .automation_snapshot(context.tree, widget.id())
        .map(ControlFlow::Continue)
}
