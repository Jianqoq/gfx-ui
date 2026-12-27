use std::{cell::Cell, rc::Rc, time::Instant};

use rustc_hash::FxHashMap;

use super::Renderer;
use crate::{
    build::{Recording, RecordingStop},
    command::CommandRegistry,
    elements::build::FrameWidget,
    errors::FrameRetryReason,
    frame::FrameAttempt,
    ids::ElementId,
    layout::LayoutTree,
    motion::binding::manager::MotionManager,
    rendering::screenshot::{Screenshot, ScreenshotRegion},
    scene::{event_hooks::EventHooks, scene::Scene},
    utils::async_executor::AsyncExecutor,
    window::platform_window::PlatformWindow,
};

mod layout;
mod present;
mod record;

pub(super) use record::{RecordingResources, record_capture_scene};

/// Mutable state consumed by one renderer attempt.
///
/// Grouping the frame inputs keeps the UI/renderer boundary stable as stages evolve and makes it
/// explicit that layout, command recording, and presentation operate on one transaction.
pub(crate) struct RendererFrame<'a> {
    pub(crate) tree: &'a mut LayoutTree,
    pub(crate) global_pos: &'a mut FxHashMap<ElementId, (f32, f32)>,
    pub(crate) layout_global_pos: &'a mut FxHashMap<ElementId, (f32, f32)>,
    pub(crate) font_system: &'a mut cosmic_text::FontSystem,
    pub(crate) event_hooks: &'a mut EventHooks,
    pub(crate) command_registry: &'a mut CommandRegistry,
    pub(crate) motion_manager: &'a mut MotionManager,
    pub(crate) scene: &'a mut Scene,
    pub(crate) window: &'a PlatformWindow,
    pub(crate) caret_blink_timer: &'a mut Option<Instant>,
    pub(crate) show_caret: bool,
    pub(crate) async_executor: &'a AsyncExecutor,
    pub(crate) redraw_signal: &'a Rc<Cell<bool>>,
    pub(crate) screenshot_region: Option<ScreenshotRegion>,
    pub(crate) advance_frame_inputs: bool,
    pub(crate) devtools: Option<&'a mut crate::devtools::DevtoolsTargetState>,
}

impl Renderer {
    pub(crate) fn render<W: FrameWidget>(
        &mut self,
        root_widget: &mut Option<Box<W>>,
        frame: RendererFrame<'_>,
    ) -> crate::errors::Result<FrameAttempt<Option<Screenshot>>> {
        // Retire work left by a caught layout panic and reject terminal configuration failure
        // before any renderer entry can poll, record, or submit GPU work.
        // A previous preflight may have become outdated without changing resources. Join it,
        // then begin a fresh configuration for this attempt's current viewport below.
        self.gpu.finish_configuration()?;
        self.render_frame(root_widget, frame)
    }

    fn render_frame<W: FrameWidget>(
        &mut self,
        root_widget: &mut Option<Box<W>>,
        mut frame: RendererFrame<'_>,
    ) -> crate::errors::Result<FrameAttempt<Option<Screenshot>>> {
        self.gpu.check_size(self.physical_size())?;
        let Some(root) = root_widget.as_deref_mut() else {
            return Ok(FrameAttempt::Complete(None));
        };

        // Stabilization retries replay layout and hooks against one animation snapshot. Advancing
        // wall-clock animations again would manufacture new work inside one frame transaction.
        if frame.advance_frame_inputs {
            frame.scene.frame_callbacks.run()?;
            frame.motion_manager.update_animations()?;
        }
        if let Some(devtools) = frame.devtools.as_deref_mut() {
            devtools.restore_authored_layout(frame.tree)?;
            devtools.apply_style_overrides(root)?;
        }
        // Configuration and CPU-only layout share the critical path. No GPU recording, texture
        // acquisition, or submission may cross the join, including layout errors and retries.
        self.gpu.begin_configuration()?;
        let layout = self.prepare_layout(root, &mut frame);
        let configuration = self.gpu.finish_configuration()?;
        let layout = layout?;
        match configuration {
            FrameAttempt::Complete(()) => {}
            FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
            FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
        }
        frame.scene.check_reactive_errors()?;
        if let FrameAttempt::Retry(reason) = layout {
            return Ok(FrameAttempt::Retry(reason));
        }
        let barrier = recording_barrier(frame.scene, frame.tree);
        let pending_frame_work =
            frame.scene.has_pending_dynamic_mutations() || frame.scene.frame_callbacks.has_ready();
        let recorded =
            match record_after_barrier(barrier, frame.redraw_signal, pending_frame_work, || {
                self.record_scene(root, &mut frame)
            })? {
                FrameAttempt::Complete(recorded) => recorded,
                FrameAttempt::Deferred(reason) => return Ok(FrameAttempt::Deferred(reason)),
                FrameAttempt::Retry(reason) => return Ok(FrameAttempt::Retry(reason)),
            };
        self.present_scene(recorded, &mut frame)
    }
}

/// Focus, unavailable-owner blur, scope cleanup, and forwarded activation form a frame
/// barrier because their callbacks can change visibility before recording.
fn recording_barrier(scene: &Scene, tree: &LayoutTree) -> FrameAttempt<()> {
    if scene.pending_interaction_requires_dispatch(tree) {
        FrameAttempt::Retry(FrameRetryReason::InteractionDispatchRequired)
    } else {
        FrameAttempt::Complete(())
    }
}

fn record_after_barrier<T>(
    barrier: FrameAttempt<()>,
    redraw_signal: &Cell<bool>,
    pending_frame_work: bool,
    record: impl FnOnce() -> Recording<T>,
) -> crate::errors::Result<FrameAttempt<T>> {
    match barrier {
        FrameAttempt::Complete(()) => {
            // Layout may safely reapply derived properties while producing this frame. Consume
            // those preparation invalidations only after layout and focus have stabilized, then
            // preserve any new signal raised by recording for the following frame.
            redraw_signal.set(pending_frame_work);
            match record() {
                Recording::Continue(value) => Ok(FrameAttempt::Complete(value)),
                Recording::Break(RecordingStop::Retry(reason)) => Ok(FrameAttempt::Retry(reason)),
                Recording::Break(RecordingStop::Error(error)) => Err(error),
            }
        }
        FrameAttempt::Deferred(reason) => Ok(FrameAttempt::Deferred(reason)),
        FrameAttempt::Retry(reason) => Ok(FrameAttempt::Retry(reason)),
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::{record_after_barrier, recording_barrier};
    use crate::build::{Recording, RecordingStop};
    use crate::{
        errors::FrameRetryReason,
        frame::FrameAttempt,
        interaction::flags::Interaction,
        layout::{LayoutTree, visibility::Visibility},
        scene::scene::Scene,
    };

    #[test]
    fn pending_focus_prevents_the_recording_stage_from_running() {
        let mut tree = LayoutTree::new();
        let target = tree.new_leaf(Default::default()).unwrap();
        let mut interaction = Interaction::FOCUSABLE;
        interaction.set_enabled(true);
        let mut scene = Scene::default();
        scene.update(
            target,
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(interaction)),
            Visibility {
                self_visible: Rc::new(Cell::new(true)).into(),
                parent_visible: Rc::new(Cell::new(true)),
            },
        );
        scene.set_focus_root(target);
        assert!(scene.request_focus_with_visibility(&tree, target, true));

        let mut recorded = false;
        let redraw_signal = Cell::new(true);
        let attempt = record_after_barrier(
            recording_barrier(&scene, &tree),
            &redraw_signal,
            false,
            || {
                recorded = true;
                Recording::Continue(())
            },
        )
        .unwrap();

        // Regression: focus callbacks may change visibility, so neither presentation nor a
        // screenshot may record the pre-focus scene and dispatch callbacks afterward.
        assert!(matches!(
            attempt,
            FrameAttempt::Retry(FrameRetryReason::InteractionDispatchRequired)
        ));
        assert!(!recorded);
        assert!(redraw_signal.get());
    }

    #[test]
    fn a_disabled_focus_owner_must_blur_before_recording() {
        let mut tree = LayoutTree::new();
        let target = tree.new_leaf(Default::default()).unwrap();
        let mut interaction = Interaction::FOCUSABLE;
        interaction.set_enabled(true);
        let interaction_flags = Rc::new(Cell::new(interaction));
        let mut scene = Scene::default();
        scene.update(
            target,
            Rc::new(Cell::new(0)),
            interaction_flags.clone(),
            Visibility {
                self_visible: Rc::new(Cell::new(true)).into(),
                parent_visible: Rc::new(Cell::new(true)),
            },
        );
        scene.set_focus_root(target);
        scene.set_focused_state(target, true);
        assert!(matches!(
            recording_barrier(&scene, &tree),
            FrameAttempt::Complete(())
        ));

        interaction.set(Interaction::SKIP_TAB, true);
        interaction_flags.set(interaction);
        assert!(matches!(
            recording_barrier(&scene, &tree),
            FrameAttempt::Complete(())
        ));

        // Disabling the focused control can arrive through a model update without another
        // key event. The next presentation must include the ordinary blur callback.
        interaction.set_enabled(false);
        interaction_flags.set(interaction);
        assert!(matches!(
            recording_barrier(&scene, &tree),
            FrameAttempt::Retry(FrameRetryReason::InteractionDispatchRequired)
        ));
        assert!(matches!(scene.take_unavailable_focus_event(&tree),
            Some(crate::scene::scene::SceneEvent::Blurred(event)) if event.id == target));
        assert!(matches!(
            recording_barrier(&scene, &tree),
            FrameAttempt::Complete(())
        ));
    }

    #[test]
    fn recording_boundary_consumes_only_preparation_invalidation() {
        let redraw_signal = Cell::new(true);

        let attempt =
            record_after_barrier(FrameAttempt::Complete(()), &redraw_signal, false, || {
                Recording::Continue(())
            })
            .unwrap();

        // Regression: layout code may reapply derived properties whose current values were
        // already incorporated by the completed layout. Carrying that bit past the boundary makes
        // a static window redraw at the monitor refresh rate.
        assert!(matches!(attempt, FrameAttempt::Complete(())));
        assert!(!redraw_signal.get());
    }

    #[test]
    fn recording_boundary_preserves_invalidation_raised_while_recording() {
        let redraw_signal = Cell::new(true);

        let attempt =
            record_after_barrier(FrameAttempt::Complete(()), &redraw_signal, false, || {
                assert!(!redraw_signal.get());
                redraw_signal.set(true);
                Recording::Continue(())
            })
            .unwrap();

        // State subscriptions do not queue a native paint message. If recording changes state
        // consumed by an already-recorded sibling, this bit is its only next-frame request.
        assert!(matches!(attempt, FrameAttempt::Complete(())));
        assert!(redraw_signal.get());
    }

    #[test]
    fn recording_boundary_preserves_a_deferred_dynamic_snapshot() {
        let redraw_signal = Cell::new(true);

        let attempt =
            record_after_barrier(FrameAttempt::Complete(()), &redraw_signal, true, || {
                Recording::Continue(())
            })
            .unwrap();

        // A completion or pre-layout callback may submit after this frame's snapshot begins.
        // Its batch cannot run yet, so clearing this bit would strand the ticket as Pending.
        assert!(matches!(attempt, FrameAttempt::Complete(())));
        assert!(redraw_signal.get());
    }

    #[test]
    fn typed_widget_retry_reaches_the_frame_coordinator_without_an_error_transport() {
        let id = crate::ids::ElementId::new(9);
        let reason = FrameRetryReason::WidgetSceneNotUpdated { widget: "Rect", id };
        let attempt =
            record_after_barrier(FrameAttempt::Complete(()), &Cell::new(true), false, || {
                Recording::<()>::Break(RecordingStop::Retry(reason.clone()))
            })
            .unwrap();

        assert!(matches!(attempt, FrameAttempt::Retry(actual) if actual == reason));
    }

    #[test]
    fn actual_recording_failure_remains_an_error_with_its_owner() {
        let id = crate::ids::ElementId::new(10);
        let result =
            record_after_barrier(FrameAttempt::Complete(()), &Cell::new(true), false, || {
                Recording::<()>::Break(RecordingStop::Error(
                    crate::errors::AppError::InvalidTransform { id },
                ))
            });
        assert!(
            matches!(result, Err(crate::errors::AppError::InvalidTransform { id: actual }) if actual == id)
        );
    }
}
