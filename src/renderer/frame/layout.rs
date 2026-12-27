use rustc_hash::FxHashMap;

use super::RendererFrame;
use crate::{
    build::BuildContext,
    elements::build::Widget,
    errors::FrameRetryReason,
    frame::FrameAttempt,
    ids::ElementId,
    interaction::component_event::{
        LayoutUpdated, LayoutUpdatedAfterVisible, Mounted, PosUpdated, ViewportResized,
        VisibleChanged,
    },
    renderer::{
        HookDispatch, Renderer, call_all_hooks_once, call_hooks, call_hooks_once,
        capture_layout_watches, changed_layout_watches, ready_visible_layout_listeners,
    },
    scene::finalize::finalize_root_scene,
};

impl Renderer {
    /// Build and lay out the widget tree, then dispatch all post-layout hooks. No GPU commands may
    /// be recorded until this stage reports `Complete`.
    pub(crate) fn prepare_layout<W: Widget>(
        &mut self,
        root: &mut W,
        frame: &mut RendererFrame<'_>,
    ) -> crate::errors::Result<FrameAttempt<()>> {
        let default_font = self.default_font;
        let logical_size = self.logical_extent();
        // Publish frame input before dynamic factories run. Resize hooks alone do not initialize
        // listeners registered later, so a fresh responsive control otherwise starts with defaults.
        frame.scene.set_viewport_size(logical_size)?;
        let mut build_context = BuildContext {
            tree: frame.tree,
            font_system: frame.font_system,
            default_font,
            event_hooks: frame.event_hooks,
            command_registry: frame.command_registry,
            motion_manager: frame.motion_manager,
            scene: frame.scene,
            caret_blink_timer: frame.caret_blink_timer,
            redraw_signal: frame.redraw_signal,
            scale_factor: self.scale_factor(),
        };
        build_context.begin_dynamic_mutation_phase()?;
        let mut need_redraw = false;
        let pending_pre_layout_viewport_updates = viewport_resize_events(
            self.prepared_pre_layout_size,
            logical_size,
            build_context
                .event_hooks
                .on_viewport_resize_before_layout
                .keys()
                .copied(),
        );
        dispatch_pre_layout_resize(&mut self.prepared_pre_layout_size, logical_size, || {
            let mut hook_dispatch = HookDispatch {
                build_context: &mut build_context,
                global_pos: frame.global_pos,
                layout_global_pos: frame.layout_global_pos,
                window: frame.window,
                async_executor: frame.async_executor,
                need_redraw: &mut need_redraw,
                redraw_signal: frame.redraw_signal,
            };
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_viewport_resize_before_layout
                .snapshot();
            call_hooks(
                &mut hook_dispatch,
                hooks,
                pending_pre_layout_viewport_updates,
                |event| event.id,
                |event| *event,
                "on_viewport_resize_before_layout",
            )
        })?;
        // Responsive changes raised above are authoritative inputs to the layout about to run.
        // `before_compute_layout` consumes them in this attempt, so they are not a reason to repeat
        // the completed layout. The recording barrier still consumes their redraw signal.
        need_redraw = false;
        let previous_visible_states = capture_visible_states(
            build_context.tree,
            build_context.event_hooks.on_visible.keys().copied(),
        )?;
        let traversal_result = root.before_compute_layout(&mut build_context, true);
        let mutation_result = build_context.finish_dynamic_mutation_phase();
        let mut traversal_errors = crate::errors::TeardownErrors::default();
        traversal_errors.record(traversal_result.map(|_| ()));
        traversal_errors.record(mutation_result);
        traversal_errors.finish()?;
        let layout_inputs_changed = build_context.reconcile_layout_inputs()?;
        build_context.scene.check_reactive_errors()?;
        if layout_inputs_changed {
            return Ok(FrameAttempt::Retry(FrameRetryReason::HookInvalidatedFrame));
        }
        if let Some(devtools) = frame.devtools.as_deref_mut() {
            devtools.apply_layout_overrides(build_context.tree)?;
        }
        purge_removed_positions(
            build_context.tree,
            frame.global_pos,
            frame.layout_global_pos,
        );
        let pending_visible_updates = changed_visible_listeners(
            build_context.tree,
            build_context.event_hooks,
            previous_visible_states,
        )?;

        let layout_updates = capture_layout_watches(
            build_context.tree,
            build_context.event_hooks.on_layout_update.keys().copied(),
        )?;
        let layout_paint_updates = capture_layout_watches(
            build_context.tree,
            build_context
                .event_hooks
                .on_layout_paint_update
                .keys()
                .copied(),
        )?;
        build_context.compute_layout(root.id(), self.logical_extent())?;
        let pending_layout_updates = changed_layout_watches(build_context.tree, layout_updates)?;
        let pending_layout_paint_updates =
            changed_layout_watches(build_context.tree, layout_paint_updates)?;

        let mut paint_needs_scene_refresh = false;
        {
            let mut hook_dispatch = HookDispatch {
                build_context: &mut build_context,
                global_pos: frame.global_pos,
                layout_global_pos: frame.layout_global_pos,
                window: frame.window,
                async_executor: frame.async_executor,
                need_redraw: &mut paint_needs_scene_refresh,
                redraw_signal: frame.redraw_signal,
            };
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_layout_paint_update
                .snapshot();
            call_hooks(
                &mut hook_dispatch,
                hooks,
                pending_layout_paint_updates,
                |id| *id,
                |id| LayoutUpdated { id: *id },
                "on_layout_paint_update",
            )?;
        }
        // Paint-only layout observers run before scene finalization so updated draw lists and view
        // boxes are consumed by this single traversal. Running them after finalization required a
        // second whole-tree walk even though Taffy geometry was already authoritative.
        let Some(pending_pos_updates) =
            finish_paint_hook_phase(build_context.tree.is_dirty(root.id())?, || {
                finalize_root_scene(
                    root,
                    &mut build_context,
                    frame.global_pos,
                    frame.layout_global_pos,
                    frame.show_caret,
                    default_font,
                    &mut need_redraw,
                )
            })?
        else {
            return Ok(FrameAttempt::Retry(FrameRetryReason::HookInvalidatedFrame));
        };
        build_context
            .scene
            .track_pointer_layout(build_context.tree, logical_size);
        if let Some(devtools) = frame.devtools.as_deref_mut() {
            devtools.refresh_inspection_geometry(build_context.tree, frame.global_pos)?;
        }

        let pending_viewport_updates = viewport_resize_events(
            self.prepared_logical_size,
            logical_size,
            build_context.event_hooks.on_viewport_resize.keys().copied(),
        );
        {
            let mut hook_dispatch = HookDispatch {
                build_context: &mut build_context,
                global_pos: frame.global_pos,
                layout_global_pos: frame.layout_global_pos,
                window: frame.window,
                async_executor: frame.async_executor,
                need_redraw: &mut need_redraw,
                redraw_signal: frame.redraw_signal,
            };

            let hooks = hook_dispatch.build_context.event_hooks.on_mount.snapshot();
            call_all_hooks_once(
                &mut hook_dispatch,
                hooks,
                |id| Mounted { id },
                "on_mount",
                |ctx| ctx.event_hooks.on_mount.retire_invoked(),
            )?;
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_pos_update
                .snapshot();
            call_hooks(
                &mut hook_dispatch,
                hooks,
                pending_pos_updates,
                |id| *id,
                |id| PosUpdated { id: *id },
                "on_pos_update",
            )?;
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_layout_update
                .snapshot();
            call_hooks(
                &mut hook_dispatch,
                hooks,
                pending_layout_updates,
                |id| *id,
                |id| LayoutUpdated { id: *id },
                "on_layout_update",
            )?;
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_viewport_resize
                .snapshot();
            call_hooks(
                &mut hook_dispatch,
                hooks,
                pending_viewport_updates,
                |event| event.id,
                |event| *event,
                "on_viewport_resize",
            )?;
            // Commit only after the callbacks were actually dispatched. If an earlier post-layout
            // hook failed, the resize remains pending for the next successful frame transaction.
            self.prepared_logical_size = logical_size;
            let pending_layout_updates_after_visible = ready_visible_layout_listeners(
                hook_dispatch.build_context.tree,
                hook_dispatch.global_pos,
                hook_dispatch
                    .build_context
                    .event_hooks
                    .on_layout_update_after_visible
                    .keys()
                    .copied(),
            )?;
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_layout_update_after_visible
                .snapshot();
            call_hooks_once(
                &mut hook_dispatch,
                hooks,
                pending_layout_updates_after_visible,
                |id| *id,
                |id| LayoutUpdatedAfterVisible { id: *id },
                "on_layout_update_after_visible",
                |ctx| {
                    ctx.event_hooks
                        .on_layout_update_after_visible
                        .retire_invoked()
                },
            )?;
            let hooks = hook_dispatch
                .build_context
                .event_hooks
                .on_visible
                .snapshot();
            call_hooks(
                &mut hook_dispatch,
                hooks,
                pending_visible_updates,
                |(id, _)| *id,
                |(id, visible)| VisibleChanged {
                    id: *id,
                    visible: *visible,
                },
                "on_visible",
            )?;
        }
        need_redraw |= build_context.motion_manager.flush_motion_sources()?;
        if need_redraw {
            return Ok(FrameAttempt::Retry(FrameRetryReason::HookInvalidatedFrame));
        }
        Ok(FrameAttempt::Complete(()))
    }
}

fn dispatch_pre_layout_resize<E>(
    prepared_size: &mut (f32, f32),
    current_size: (f32, f32),
    dispatch: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    // Commit only after successful dispatch. If a callback fails, the transition remains pending
    // and is retried instead of silently skipping responsive state on the next frame.
    dispatch()?;
    *prepared_size = current_size;
    Ok(())
}

fn finish_paint_hook_phase<T>(
    layout_invalidated: bool,
    finalize: impl FnOnce() -> crate::errors::Result<T>,
) -> crate::errors::Result<Option<T>> {
    if layout_invalidated {
        // A paint-only callback violated its contract. Preserve correctness by falling back to the
        // bounded stabilization loop instead of finalizing a scene from stale Taffy geometry.
        Ok(None)
    } else {
        finalize().map(Some)
    }
}

fn capture_visible_states(
    tree: &crate::layout::LayoutTree,
    ids: impl IntoIterator<Item = ElementId>,
) -> anyhow::Result<FxHashMap<ElementId, bool>> {
    ids.into_iter()
        .map(|id| Ok((id, tree.node(id)?.is_visible())))
        .collect()
}

fn changed_visible_listeners(
    tree: &crate::layout::LayoutTree,
    event_hooks: &crate::scene::event_hooks::EventHooks,
    previous: FxHashMap<ElementId, bool>,
) -> anyhow::Result<Vec<(ElementId, bool)>> {
    let mut changed = Vec::new();
    for (id, was_visible) in previous {
        // Reconciliation cancels removed listeners before diffing. A registration still present
        // must own a live node; do not disguise a broken lifetime as a visibility transition.
        if !event_hooks.on_visible.contains_key(&id) {
            continue;
        }
        let is_visible = tree.node(id)?.is_visible();
        if was_visible != is_visible {
            changed.push((id, is_visible));
        }
    }
    Ok(changed)
}

fn purge_removed_positions(
    tree: &mut crate::layout::LayoutTree,
    global: &mut FxHashMap<ElementId, (f32, f32)>,
    layout_global: &mut FxHashMap<ElementId, (f32, f32)>,
) {
    for id in tree.take_removed_nodes() {
        global.remove(&id);
        layout_global.remove(&id);
    }
}

fn viewport_resize_events(
    previous: (f32, f32),
    current: (f32, f32),
    listeners: impl IntoIterator<Item = ElementId>,
) -> Vec<ViewportResized> {
    if previous == current {
        return Vec::new();
    }
    listeners
        .into_iter()
        .map(|id| ViewportResized {
            id,
            width: current.0,
            height: current.1,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{interaction::component_event::VisibleChanged, scene::event_ctx::EventCtx};

    // Regression: position caches used to retain every dynamically removed element forever. The
    // dedicated layout-space cache doubled that leak until removal became an explicit transaction.
    #[test]
    fn removed_nodes_are_purged_from_both_position_spaces() {
        let mut tree = crate::layout::LayoutTree::new();
        let id = tree.new_leaf(crate::layout::Style::default()).unwrap();
        let survivor = tree.new_leaf(crate::layout::Style::default()).unwrap();
        let mut global = FxHashMap::from_iter([(id, (1.0, 2.0)), (survivor, (3.0, 4.0))]);
        let mut layout_global = global.clone();

        tree.remove(id).unwrap();
        purge_removed_positions(&mut tree, &mut global, &mut layout_global);

        assert_eq!(global, FxHashMap::from_iter([(survivor, (3.0, 4.0))]));
        assert_eq!(layout_global, global);
    }

    #[test]
    fn visibility_diff_skips_a_listener_removed_during_dynamic_layout_reconciliation() {
        let mut tree = crate::layout::LayoutTree::new();
        let id = tree.new_leaf(crate::layout::Style::default()).unwrap();
        let mut hooks = crate::scene::event_hooks::EventHooks::default();
        hooks.on_visible(id, |_: &mut EventCtx<VisibleChanged>| Ok(()));
        let previous = FxHashMap::from_iter([(id, true)]);

        tree.remove(id).unwrap();
        hooks.remove_component_events(id);

        assert!(
            changed_visible_listeners(&tree, &hooks, previous)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn viewport_resize_is_dispatched_once_even_when_listener_geometry_is_unchanged() {
        let id = ElementId::new(7);
        let mut previous = (800.0, 600.0);

        let events = viewport_resize_events(previous, (640.0, 600.0), [id]);
        assert_eq!(
            events,
            vec![ViewportResized {
                id,
                width: 640.0,
                height: 600.0,
            }]
        );
        previous = (640.0, 600.0);
        assert!(viewport_resize_events(previous, (640.0, 600.0), [id]).is_empty());
    }

    #[test]
    fn fractional_viewport_changes_reach_responsive_hooks_without_quantization() {
        let id = ElementId::new(7);
        let events = viewport_resize_events((6.5, 3.5), (6.0, 3.5), [id]);
        assert_eq!(
            events,
            [ViewportResized {
                id,
                width: 6.0,
                height: 3.5
            }]
        );
        let mut prepared = (6.5, 3.5);
        dispatch_pre_layout_resize(&mut prepared, (0.25, 0.25), || Ok::<(), anyhow::Error>(()))
            .unwrap();
        assert_eq!(prepared, (0.25, 0.25));
    }

    #[test]
    fn pre_layout_resize_commits_only_after_successful_dispatch() {
        let mut prepared = (800.0, 600.0);
        let mut order = Vec::new();
        dispatch_pre_layout_resize(&mut prepared, (640.0, 480.0), || {
            order.push("hook");
            Ok::<(), anyhow::Error>(())
        })
        .unwrap();
        order.push("layout");

        assert_eq!(order, ["hook", "layout"]);
        assert_eq!(prepared, (640.0, 480.0));

        let error = dispatch_pre_layout_resize(&mut prepared, (320.0, 240.0), || {
            Err::<(), _>(anyhow::anyhow!("failed hook"))
        });
        assert!(error.is_err());
        assert_eq!(prepared, (640.0, 480.0));
    }

    #[test]
    fn paint_hook_updates_are_finalized_in_the_same_attempt() {
        let mut finalized = false;
        let result = finish_paint_hook_phase(false, || {
            finalized = true;
            Ok(17)
        })
        .unwrap();

        assert_eq!(result, Some(17));
        assert!(finalized);
    }

    #[test]
    fn paint_hook_layout_mutation_retries_without_finalizing_stale_geometry() {
        let mut finalized = false;
        let result = finish_paint_hook_phase(false, || {
            finalized = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(result, Some(()));
        assert!(finalized);

        finalized = false;
        let result = finish_paint_hook_phase(true, || {
            finalized = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(result, None);
        assert!(!finalized);
    }
    #[test]
    fn registered_visibility_watch_requires_a_live_node() {
        let mut tree = crate::layout::LayoutTree::new();
        let id = tree.new_leaf(crate::layout::Style::default()).unwrap();
        let mut hooks = crate::scene::event_hooks::EventHooks::default();
        hooks.on_visible(id, |_: &mut EventCtx<VisibleChanged>| Ok(()));
        let previous = capture_visible_states(&tree, [id]).unwrap();
        tree.remove(id).unwrap();
        assert!(capture_visible_states(&tree, [id]).is_err());
        assert!(changed_visible_listeners(&tree, &hooks, previous).is_err());
    }
}
