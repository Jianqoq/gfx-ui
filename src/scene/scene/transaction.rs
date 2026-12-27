//! Deferred focus/activation commits share ordering, failure cleanup and a bounded drain.
use super::{Scene, SceneEvent, handle_cancellation_inner, handle_event_inner};
use crate::{build::Widget, ui::UI, utils::async_executor::AsyncExecutor};

pub(super) const MAX_INTERACTION_TRANSITIONS_PER_TRANSACTION: usize = 256;

#[derive(Default)]
pub(super) struct InteractionDrainBudget {
    transitions: usize,
}

impl InteractionDrainBudget {
    pub(super) fn begin_transition(&mut self) -> bool {
        if self.transitions == MAX_INTERACTION_TRANSITIONS_PER_TRANSACTION {
            return false;
        }
        self.transitions += 1;
        true
    }
}

/// Dispatch one scene event and commit all focus requests created by its complete bubbling
/// transaction. Focus and forwarded activations are deferred until no handler is active.
pub(crate) fn handle_event<W: Widget>(
    ui: &mut UI<W>,
    event: &SceneEvent,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    let result = handle_event_inner(ui, event, async_executor);
    finish_dispatch(ui, result, async_executor)
}

/// Finish every input retirement event before committing successful focus requests.
pub(crate) fn handle_cancellation<W: Widget>(
    ui: &mut UI<W>,
    event: &SceneEvent,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    let result = handle_cancellation_inner(ui, event, async_executor);
    finish_dispatch(ui, result, async_executor)
}

// Physical cleanup is observable even when an independent raw/focus callback fails.
fn finish_dispatch<W: Widget>(
    ui: &mut UI<W>,
    result: anyhow::Result<()>,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    let mut errors = crate::errors::TeardownErrors::default();
    errors.record(result);
    // Releases without a routed click still need to reach window-wide listeners.
    errors.record(ui.scene.notify_pointer_releases(&ui.tree));
    if let Err(error) = cancel_interaction_requests_on_error(&mut ui.scene, errors.finish_anyhow())
    {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(Err::<(), _>(error));
        errors.record(ui.scene.notify_pointer_buttons(&ui.tree));
        return errors.finish().map_err(Into::into);
    }
    drain_interaction_requests(ui, async_executor)
}

/// A failed transaction cannot leak deferred focus or activation into an unrelated event.
pub(crate) fn cancel_interaction_requests_on_error<T, E>(
    scene: &mut Scene,
    result: Result<T, E>,
) -> Result<T, E> {
    if result.is_err() {
        scene.discard_pending_interaction_requests();
    }
    result
}

pub(crate) fn drain_interaction_requests<W: Widget>(
    ui: &mut UI<W>,
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    if !ui.scene.has_pending_interaction_work() {
        return Ok(());
    }
    // Focus callbacks may depend on arbitrary application state, so seeing the same owner/request
    // tuple does not prove a cycle. A bounded transaction catches non-settling callbacks without
    // rejecting finite stateful redirection chains.
    let result = (|| {
        let mut budget = InteractionDrainBudget::default();
        while ui.scene.has_pending_interaction_work() {
            if ui.scene.has_pending_targeted_interaction_work() {
                if !budget.begin_transition() {
                    anyhow::bail!(
                        "programmatic focus/activation callbacks did not settle after {} transitions",
                        MAX_INTERACTION_TRANSITIONS_PER_TRANSACTION
                    );
                }
                ui.scene.reset_pending_native_cursor(&ui.window);
                if let Some(event) = ui.scene.take_pending_interaction_event(&ui.tree) {
                    handle_event_inner(ui, &event, async_executor)?;
                }
            } else {
                // Physical observation consumes budget only when it requests a routed click.
                for click in ui.scene.dispatchable_pointer_releases(&ui.tree)? {
                    if !budget.begin_transition() {
                        anyhow::bail!(
                            "pointer release clicks did not settle after {} transitions",
                            MAX_INTERACTION_TRANSITIONS_PER_TRANSACTION
                        );
                    }
                    click.dispatch(ui, async_executor)?;
                }
            }
        }
        Ok(())
    })();
    let result = cancel_interaction_requests_on_error(&mut ui.scene, result);
    let mut errors = crate::errors::TeardownErrors::default();
    errors.record(result);
    errors.record(ui.scene.notify_pointer_buttons(&ui.tree));
    errors.finish().map_err(Into::into)
}
