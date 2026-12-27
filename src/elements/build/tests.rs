use super::*;
use crate::command::Shortcut;
use crate::elements::Rect;
use crate::input::Key;
use crate::motion::binding::track::Binding;
use crate::testing::with_build_context;
use std::{cell::RefCell, time::Duration};

#[test]
fn public_unmount_cleanup_consumes_owned_resources_once_and_drains_after_errors() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let released = Rc::new(RefCell::new(Vec::new()));
        ctx.on_unmount(owner.id(), |_| anyhow::bail!("first cleanup failed"))
            .unwrap();
        let observed = released.clone();
        let resource = String::from("owned resource");
        ctx.on_unmount(owner.id(), move |_| {
            observed.borrow_mut().push(resource);
            Ok(())
        })
        .unwrap();
        assert!(owner.drop_widget(ctx).is_err());
        assert_eq!(&*released.borrow(), &[String::from("owned resource")]);
        assert!(owner.drop_widget(ctx).is_err());
        assert_eq!(released.borrow().len(), 1);
    });
}

#[test]
fn public_unmount_cleanup_rejects_a_retired_owner() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        owner.drop_widget(ctx).unwrap();
        assert!(ctx.on_unmount(id, |_| Ok(())).is_err());
    });
}

#[test]
fn candidate_cannot_register_cleanup_on_a_committed_owner() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        let called = Rc::new(Cell::new(false));
        let observed = called.clone();
        // Lexical construction tracks allocations; candidate isolation has its own transaction.
        let transaction = ctx.begin_candidate_transaction().unwrap();
        let candidate = ctx.construct(|ctx| {
            ctx.on_unmount(id, move |_| {
                observed.set(true);
                Ok(())
            })?;
            Ok(())
        });
        ctx.rollback_candidate_transaction(transaction).unwrap();
        assert!(candidate.is_err());
        owner.drop_widget(ctx).unwrap();
        assert!(!called.get());
    });
}

#[test]
fn trace_structure_fingerprint_detects_a_traced_vector_reorder() {
    with_build_context(|context| {
        let first = Rect::build(context).unwrap();
        let second = Rect::build(context).unwrap();
        let mut rows = vec![first, second];
        let signature = |rows: &Vec<Box<Rect>>| {
            let mut structure = WidgetTraceStructure::new("TraceRows", ElementId::new(10_000));
            WidgetTraceField::collect_widget_trace_structure(rows, &mut structure);
            structure.finish()
        };
        let original = signature(&rows);

        rows.swap(0, 1);

        assert_ne!(signature(&rows), original);
    });
}

#[test]
fn failed_candidate_build_rolls_back_allocated_descendants_and_resources() {
    with_build_context(|context| {
        let committed = Rect::build(context).unwrap();
        let committed_nodes = context.tree.node_count();
        let transaction = context.begin_candidate_transaction().unwrap();

        let build_result: crate::errors::Result<()> = (|| {
            let mut root = Rect::build(context)?;
            let mut child = Rect::build(context)?;
            root.on_clicked(context, MouseButton::Left, |_| Ok(()));
            child.on_hovered(context, |_| Ok(()));
            context.add_child(root.id(), child.id())?;
            Err(anyhow::anyhow!("candidate build failed after allocation").into())
        })();
        assert!(build_result.is_err());

        context.rollback_candidate_transaction(transaction).unwrap();

        assert_eq!(context.tree.node_count(), committed_nodes);
        assert!(context.tree.has_node(committed.id()));
        assert!(context.event_hooks.on_clicked.is_empty());
        assert!(context.event_hooks.on_hovered.is_empty());
    });
}

#[test]
fn candidate_cleanup_keeps_committed_tree_guarded_and_restores_frame_signals() {
    with_build_context(|context| {
        let committed = Rect::build(context).unwrap();
        context
            .compute_layout(committed.id(), (20.0, 20.0))
            .unwrap();
        let committed_layout = *context.tree.layout(committed.id()).unwrap();
        let redraw_requested = context.redraw_signal.get();
        let caret_blink_timer = *context.caret_blink_timer;
        let transaction = context.begin_candidate_transaction().unwrap();
        let candidate = Rect::build(context).unwrap();
        let committed_id = committed.id();
        context.event_hooks.on_unmount(
            candidate.id(),
            Box::new(move |context| {
                anyhow::ensure!(
                    context
                        .tree
                        .set_taffy_style(committed_id, taffy::Style::default())
                        .is_err(),
                    "candidate unmount mutated a committed layout node"
                );
                context.redraw_signal.set(true);
                *context.caret_blink_timer = Some(Instant::now());
                Ok(())
            }),
        );
        context.redraw_signal.set(true);
        *context.caret_blink_timer = Some(Instant::now());

        assert!(
            context
                .compute_layout(committed.id(), (200.0, 200.0))
                .is_err()
        );
        assert!(
            context
                .register_command(
                    committed.id(),
                    &Command::new("candidate.invalid", "Invalid", |_| Ok(()))
                )
                .is_err()
        );
        assert!(context.remove_events(committed.id()).is_err());
        assert!(context.remove_animations(committed.id()).is_err());

        context.rollback_candidate_transaction(transaction).unwrap();

        assert_eq!(
            *context.tree.layout(committed.id()).unwrap(),
            committed_layout
        );
        assert_eq!(context.redraw_signal.get(), redraw_requested);
        assert_eq!(*context.caret_blink_timer, caret_blink_timer);
    });
}

// Regression: layout removal used `?`, so a stale Taffy node skipped unmount callbacks and every
// framework store cleanup. Authorization remains a strict precondition; after it succeeds, all
// retirement work runs and its failures are aggregated.
#[test]
fn remove_cleans_every_store_after_an_authorized_layout_failure() {
    with_build_context(|context| {
        let mut widget = Rect::build(context).unwrap();
        let id = widget.id();
        widget.on_clicked(context, MouseButton::Left, |_| Ok(()));
        widget
            .register_command(
                context,
                &Command::new("teardown.failure_total", "Before", |_| Ok(())),
            )
            .unwrap();
        context
            .motion_manager
            .insert_animation(Binding::new(id, Duration::from_millis(50)));
        context.register_portal_owner(id).unwrap();
        let visits = Rc::new(Cell::new(0));
        let first_visits = visits.clone();
        context.event_hooks.on_unmount(
            id,
            Box::new(move |_| {
                first_visits.set(first_visits.get() + 1);
                Err(anyhow::anyhow!("first unmount failed"))
            }),
        );
        let later_visits = visits.clone();
        context.event_hooks.on_unmount(
            id,
            Box::new(move |_| {
                later_visits.set(later_visits.get() + 1);
                Ok(())
            }),
        );

        context.tree.remove(id).unwrap();
        let error = context.remove(id).unwrap_err();
        let aggregate = error
            .downcast_ref::<crate::errors::TeardownErrors>()
            .expect("layout and unmount failures must both remain inspectable");

        assert_eq!(aggregate.errors().len(), 2);
        assert!(aggregate.errors()[0].to_string().contains("not live"));
        assert!(
            aggregate.errors()[1]
                .to_string()
                .contains("first unmount failed")
        );
        assert_eq!(visits.get(), 2);
        assert!(!context.event_hooks.on_clicked.contains_key(&id));
        assert!(!context.motion_manager.has_component_animation(&id));
        assert!(!context.scene.has_portal_owners());
        context
            .register_command(
                id,
                &Command::new("teardown.failure_total", "After", |_| Ok(())),
            )
            .expect("command ownership must be retired despite the layout failure");
    });
}

#[test]
fn idempotent_retirement_runs_unmount_after_widget_removed_layout_first() {
    with_build_context(|context| {
        let mut widget = Rect::build(context).unwrap();
        let id = widget.id();
        widget.on_clicked(context, MouseButton::Left, |_| Ok(()));
        let unmounted = Rc::new(Cell::new(false));
        let callback_unmounted = unmounted.clone();
        context.event_hooks.on_unmount(
            id,
            Box::new(move |_| {
                callback_unmounted.set(true);
                Ok(())
            }),
        );

        context.tree.remove(id).unwrap();
        assert_eq!(context.tree.take_removed_nodes(), vec![id]);
        context.retire_element(id).unwrap();

        assert!(unmounted.get());
        assert!(!context.event_hooks.on_clicked.contains_key(&id));
    });
}

#[test]
fn candidate_remove_rejection_keeps_committed_stores_intact() {
    with_build_context(|context| {
        let mut committed = Rect::build(context).unwrap();
        let id = committed.id();
        committed.on_clicked(context, MouseButton::Left, |_| Ok(()));
        context
            .motion_manager
            .insert_animation(Binding::new(id, Duration::from_millis(50)));
        context.register_portal_owner(id).unwrap();
        let unmounted = Rc::new(Cell::new(false));
        let callback_unmounted = unmounted.clone();
        context.event_hooks.on_unmount(
            id,
            Box::new(move |_| {
                callback_unmounted.set(true);
                Ok(())
            }),
        );
        let transaction = context.begin_candidate_transaction().unwrap();

        assert!(context.remove(id).is_err());
        assert!(context.tree.has_node(id));
        assert!(context.event_hooks.on_clicked.contains_key(&id));
        assert!(context.motion_manager.has_component_animation(&id));
        assert!(context.scene.has_portal_owners());
        assert!(!unmounted.get());

        context.rollback_candidate_transaction(transaction).unwrap();
        context.remove(id).unwrap();
        assert!(unmounted.get());
    });
}

#[test]
fn event_handlers_register_interaction_and_semantic_capabilities() {
    with_build_context(|context| {
        let mut widget = Rect::build(context).unwrap();
        let id = widget.id();

        widget.on_activated(context, |_| Ok(()));
        widget.on_scroll_by(context, |_| Ok(()));
        widget.on_scroll_to_index(context, |_| Ok(()));
        widget.on_set_value_requested(context, |_| Ok(()));
        widget.on_layout_paint_update(context, |_| Ok(()));
        widget.on_viewport_resize_before_layout(context, |_| Ok(()));
        widget.semantic_clips_children(true);

        let interaction = widget.get_base().get_interaction().get();
        assert!(interaction.contains(Interaction::ACTIVATABLE));
        assert!(interaction.contains(Interaction::PRESSABLE));
        assert!(interaction.contains(Interaction::FOCUSABLE));
        assert!(interaction.contains(Interaction::SEMANTIC_SCROLLABLE));
        assert!(!interaction.contains(Interaction::SCROLLABLE));
        assert!(context.event_hooks.on_activated.contains_key(&id));
        assert!(context.event_hooks.on_scroll_by.contains_key(&id));
        assert!(context.event_hooks.on_scroll_to_index.contains_key(&id));
        assert!(context.event_hooks.on_set_value_requested.contains_key(&id));
        assert!(context.event_hooks.on_layout_paint_update.contains_key(&id));
        assert!(
            context
                .event_hooks
                .on_viewport_resize_before_layout
                .contains_key(&id)
        );
        let semantics = widget.get_base().get_semantics().unwrap().read();
        assert!(semantics.index_scrollable);
        assert!(semantics.value_settable);
        assert!(semantics.clips_children);
    });
}

#[test]
fn focus_preserving_activation_clears_focusability_on_a_composite_option() {
    with_build_context(|context| {
        let mut composite_option = Rect::build(context).unwrap();
        let option_id = composite_option.id();
        composite_option.on_activated(context, |_| Ok(()));
        assert!(
            composite_option
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::FOCUSABLE)
        );
        composite_option.on_activated_preserving_focus(context, |_| Ok(()));
        let option_interaction = composite_option.get_base().get_interaction().get();
        assert!(option_interaction.contains(Interaction::ACTIVATABLE));
        assert!(option_interaction.contains(Interaction::PRESSABLE));
        assert!(option_interaction.contains(Interaction::FOCUS_PRESERVING));
        assert!(!option_interaction.contains(Interaction::FOCUSABLE));
        assert!(context.event_hooks.on_activated.contains_key(&option_id));
    });
}

#[test]
fn native_window_drag_registers_the_pointer_routed_chrome_capability() {
    with_build_context(|context| {
        let mut chrome = Rect::build(context).unwrap();
        let id = chrome.id();

        chrome.on_native_window_drag();

        let interaction = chrome.get_base().get_interaction().get();
        assert!(interaction.contains(Interaction::PRESSABLE));
        assert!(interaction.contains(Interaction::NATIVE_WINDOW_CHROME));
        assert!(!context.event_hooks.on_mouse_down.contains_key(&id));
    });
}

#[test]
fn dropping_events_removes_commands_owned_by_the_same_widget() {
    with_build_context(|context| {
        let mut widget = Rect::build(context).unwrap();
        widget
            .register_command(
                context,
                &Command::new("test.dynamic", "Before", |_| Ok(()))
                    .shortcut(Shortcut::new(Key::Character("a".into())).control()),
            )
            .unwrap();

        widget.drop_events(context).unwrap();

        widget
            .register_command(
                context,
                &Command::new("test.dynamic", "After", |_| Ok(()))
                    .shortcut(Shortcut::new(Key::Character("b".into())).control()),
            )
            .expect("dropping event behavior must also drop commands registered by that behavior");
    });
}

#[test]
fn viewport_input_is_available_to_late_dynamic_construction_without_another_resize() {
    with_build_context(|ctx| {
        assert_eq!(ctx.viewport_size(), None);
        let mut root = crate::elements::DynSlot::build(ctx).unwrap();
        crate::testing::semantic_snapshot(&mut *root, ctx, (639.5, 400.25)).unwrap();
        assert_eq!(ctx.viewport_size(), Some((639.5, 400.25)));
        let observed = Rc::new(Cell::new(None));
        let output = observed.clone();
        root.handle()
            .set_with::<Rect, _>(move |_, ctx| {
                output.set(ctx.viewport_size());
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(&mut *root, ctx, (639.5, 400.25)).unwrap();
        assert_eq!(observed.get(), Some((639.5, 400.25)));
        crate::testing::semantic_snapshot(&mut *root, ctx, (960.0, 640.0)).unwrap();
        assert_eq!(ctx.viewport_size(), Some((960.0, 640.0)));
    });
}

#[test]
fn invalid_viewport_input_cannot_replace_the_last_finite_window_extent() {
    with_build_context(|ctx| {
        ctx.scene.set_viewport_size((0.0, 0.0)).unwrap();
        assert_eq!(ctx.viewport_size(), Some((0.0, 0.0)));
        ctx.scene.set_viewport_size((640.0, 480.0)).unwrap();
        for invalid in [
            (f32::NAN, 480.0),
            (640.0, f32::INFINITY),
            (-1.0, 480.0),
            (640.0, -1.0),
        ] {
            assert!(ctx.scene.set_viewport_size(invalid).is_err());
            assert_eq!(ctx.viewport_size(), Some((640.0, 480.0)));
        }
    });
}

#[test]
fn public_focus_blur_and_press_scopes_follow_their_exact_native_handler_groups() {
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        assert!(!ctx.focused_scope(id).is_alive());
        assert!(!ctx.blurred_scope(id).is_alive());
        assert!(!ctx.mouse_down_scope(id).is_alive());
        owner.on_focused(ctx, |_| Ok(()));
        owner.on_blurred(ctx, |_| Ok(()));
        owner.on_mouse_down(ctx, MouseButton::Left, |_| Ok(()));
        let focus = ctx.focused_scope(id);
        let blur = ctx.blurred_scope(id);
        let press = ctx.mouse_down_scope(id);
        assert!(focus.is_alive() && blur.is_alive() && press.is_alive());
        let copied_dispatch = ctx.event_hooks.on_focused.snapshot();
        ctx.event_hooks.on_focused.remove(&id);
        assert!(!focus.is_alive());
        assert!(blur.is_alive() && press.is_alive());
        owner.on_focused(ctx, |_| Ok(()));
        let replacement = ctx.focused_scope(id);
        assert!(replacement.is_alive());
        assert!(!focus.is_alive());
        ctx.remove(id).unwrap();
        assert!(!replacement.is_alive() && !blur.is_alive() && !press.is_alive());
        drop(copied_dispatch);
    });
}
#[test]
fn native_input_scope_queries_are_window_local_when_numeric_node_ids_overlap() {
    with_build_context(|first| {
        let mut owner = Rect::build(first).unwrap();
        owner.on_focused(first, |_| Ok(()));
        owner.on_blurred(first, |_| Ok(()));
        owner.on_mouse_down(first, MouseButton::Left, |_| Ok(()));
        let focus = first.focused_scope(owner.id());
        with_build_context(|second| {
            let other = Rect::build(second).unwrap();
            assert!(!second.focused_scope(other.id()).is_alive());
            assert!(!second.blurred_scope(other.id()).is_alive());
            assert!(!second.mouse_down_scope(other.id()).is_alive());
        });
        assert!(focus.is_alive());
    });
}

#[test]
fn passive_focus_observers_keep_authored_capabilities_and_their_exact_group_lifetimes() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        let before = owner.get_base().get_interaction().get();
        let focus = ctx.observe_focused(id, |_| Ok(())).unwrap();
        let blur = ctx.observe_blurred(id, |_| Ok(())).unwrap();
        assert_eq!(
            owner.get_base().get_interaction().get(),
            before,
            "observing focus cannot create an input capability"
        );
        assert!(focus.is_alive() && blur.is_alive());
        let copied = ctx.event_hooks.on_focused.snapshot();
        ctx.event_hooks.on_focused.remove(&id);
        assert!(!focus.is_alive() && blur.is_alive());
        let replacement = ctx.observe_focused(id, |_| Ok(())).unwrap();
        assert!(replacement.is_alive());
        assert!(!focus.is_alive());
        ctx.remove(id).unwrap();
        assert!(!replacement.is_alive() && !blur.is_alive());
        assert!(ctx.observe_focused(id, |_| Ok(())).is_err());
        assert!(ctx.observe_blurred(id, |_| Ok(())).is_err());
        drop(copied);
    });
}

#[test]
fn public_pending_widget_mutations_tracks_nested_commits_and_retirement() {
    use crate::elements::DynChildren;
    with_build_context(|ctx| {
        let mut root = DynChildren::build(ctx).unwrap();
        assert!(!ctx.has_pending_widget_mutations());
        root.handle()
            .push_with::<DynChildren, _>(|child, _| {
                child.handle().push::<Rect>().map_err(anyhow::Error::from)?;
                Ok(())
            })
            .unwrap();
        assert!(ctx.has_pending_widget_mutations());
        ctx.begin_dynamic_mutation_phase().unwrap();
        root.before_compute_layout(ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        assert!(
            ctx.has_pending_widget_mutations(),
            "a nested child queued during commit belongs to the next safe phase"
        );
        ctx.begin_dynamic_mutation_phase().unwrap();
        root.before_compute_layout(ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        assert!(!ctx.has_pending_widget_mutations());
        root.handle().push::<Rect>().unwrap();
        assert!(ctx.has_pending_widget_mutations());
        assert!(
            root.drop_widget(ctx).is_err(),
            "queued work is rejected when its host retires"
        );
        assert!(
            !ctx.has_pending_widget_mutations(),
            "retiring a host releases its queued mutations"
        );
    });
}

#[test]
fn replacing_widget_event_bindings_preserves_authored_handlers_and_retires_old_snapshots() {
    crate::testing::with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        owner.on_activated(ctx, |_| Ok(()));
        owner.on_hovered(ctx, |_| Ok(()));
        let authored = ctx.event_hooks.on_activated.scope(id);
        let mut bindings = WidgetEventBindings::default();
        for _ in 0..3 {
            let mut writer = ctx
                .replace_widget_event_bindings(owner.as_ref(), &mut bindings)
                .unwrap();
            owner.on_activated(&mut writer, |_| Ok(()));
            owner.on_hovered(&mut writer, |_| Ok(()));
            owner.on_passive_keyboard_input(&mut writer, |_, _| Ok(()));
        }
        assert!(authored.is_alive());
        assert_eq!(ctx.event_hooks.on_activated.callback_count(&id), 2);
        assert_eq!(ctx.event_hooks.on_hovered.callback_count(&id), 2);
        assert_eq!(ctx.event_hooks.on_keyboard_input.callback_count(&id), 1);
        let in_flight = ctx.event_hooks.on_activated.get(&id).unwrap().clone();
        let scope = ctx.event_hooks.on_keyboard_input.scope(id);
        ctx.clear_widget_event_bindings(&mut bindings).unwrap();
        assert_eq!(in_flight.callbacks().count(), 1);
        assert!(authored.is_alive());
        assert!(!scope.is_alive());
        assert_eq!(ctx.event_hooks.on_hovered.callback_count(&id), 1);
        assert_eq!(ctx.event_hooks.on_keyboard_input.callback_count(&id), 0);
    });
}

#[test]
fn moving_a_widget_event_binding_to_another_owner_is_atomic() {
    crate::testing::with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let other = Rect::build(ctx).unwrap();
        let mut bindings = WidgetEventBindings::default();
        {
            let mut writer = ctx
                .replace_widget_event_bindings(owner.as_ref(), &mut bindings)
                .unwrap();
            owner.on_activated(&mut writer, |_| Ok(()));
        }
        let id = owner.id();
        assert!(
            ctx.replace_widget_event_bindings(other.as_ref(), &mut bindings)
                .is_err()
        );
        assert_eq!(ctx.event_hooks.on_activated.callback_count(&id), 1);
        assert!(ctx.tree.has_node(id));
        let copied = ctx.event_hooks.on_activated.get(&id).unwrap().clone();
        drop(bindings);
        assert_eq!(copied.callbacks().count(), 0);
    });
}

#[test]
fn widget_event_bindings_can_be_cleared_after_native_owner_removal() {
    crate::testing::with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let mut bindings = WidgetEventBindings::default();
        {
            let mut writer = ctx
                .replace_widget_event_bindings(owner.as_ref(), &mut bindings)
                .unwrap();
            owner.on_activated(&mut writer, |_| Ok(()));
        }
        let id = owner.id();
        let captured = ctx.event_hooks.on_activated.get(&id).unwrap().clone();
        crate::testing::with_build_context(|foreign| {
            assert!(foreign.clear_widget_event_bindings(&mut bindings).is_err());
        });
        assert_eq!(captured.callbacks().count(), 1);
        owner.drop_widget(ctx).unwrap();
        assert_eq!(captured.callbacks().count(), 0);
        ctx.clear_widget_event_bindings(&mut bindings).unwrap();
        let mut next = Rect::build(ctx).unwrap();
        let mut writer = ctx
            .replace_widget_event_bindings(next.as_ref(), &mut bindings)
            .unwrap();
        next.on_activated(&mut writer, |_| Ok(()));
    });
}

#[test]
fn scoped_activation_defaults_retire_independently_of_authored_defaults() {
    crate::testing::with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        ctx.set_activation_default(id, |_| Ok(())).unwrap();
        let authored = ctx.event_hooks.activation_default(id).unwrap().clone();

        let mut first = WidgetEventBindings::default();
        ctx.replace_widget_event_bindings(owner.as_ref(), &mut first)
            .unwrap()
            .set_activation_default(|_| Ok(()));
        let captured = ctx.event_hooks.activation_default(id).unwrap().clone();
        assert!(!Rc::ptr_eq(&authored, &captured));

        let mut second = WidgetEventBindings::default();
        ctx.replace_widget_event_bindings(owner.as_ref(), &mut second)
            .unwrap()
            .set_activation_default(|_| Ok(()));
        assert!(!Rc::ptr_eq(
            &captured,
            ctx.event_hooks.activation_default(id).unwrap()
        ));
        ctx.clear_widget_event_bindings(&mut second).unwrap();
        assert!(Rc::ptr_eq(
            &captured,
            ctx.event_hooks.activation_default(id).unwrap()
        ));
        drop(first);
        assert!(Rc::ptr_eq(
            &authored,
            ctx.event_hooks.activation_default(id).unwrap()
        ));
        owner.drop_widget(ctx).unwrap();
        assert!(ctx.event_hooks.activation_default(id).is_none());
    });
}

#[test]
fn scoped_component_activation_does_not_replace_the_native_default() {
    crate::testing::with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let id = owner.id();
        assert!(!ctx.event_hooks.has_activation_handler(id));
        ctx.set_activation_default(id, |_| Ok(())).unwrap();
        let default = ctx.event_hooks.activation_default(id).unwrap().clone();
        let mut first = WidgetEventBindings::default();
        ctx.replace_widget_event_bindings(owner.as_ref(), &mut first)
            .unwrap()
            .set_component_action(|_| Ok(()));
        let original = ctx
            .event_hooks
            .activation_component_action(id)
            .unwrap()
            .clone();

        let mut replacement = WidgetEventBindings::default();
        ctx.replace_widget_event_bindings(owner.as_ref(), &mut replacement)
            .unwrap()
            .set_component_action(|_| Ok(()));
        assert!(!Rc::ptr_eq(
            &original,
            ctx.event_hooks.activation_component_action(id).unwrap()
        ));
        assert!(Rc::ptr_eq(
            &default,
            ctx.event_hooks.activation_default(id).unwrap()
        ));
        assert!(ctx.event_hooks.has_activation_handler(id));

        ctx.clear_widget_event_bindings(&mut replacement).unwrap();
        assert!(Rc::ptr_eq(
            &original,
            ctx.event_hooks.activation_component_action(id).unwrap()
        ));
        drop(first);
        assert!(ctx.event_hooks.activation_component_action(id).is_none());
        assert!(Rc::ptr_eq(
            &default,
            ctx.event_hooks.activation_default(id).unwrap()
        ));
        owner.drop_widget(ctx).unwrap();
        assert!(!ctx.event_hooks.has_activation_handler(id));
    });
}

#[test]
fn scoped_keyboard_default_tracks_the_live_binding_without_claiming_pointer_activation() {
    use std::rc::Rc;

    crate::testing::with_build_context(|ctx| {
        let root = crate::elements::Rect::build(ctx).unwrap();
        let id = root.id();
        let mut first = WidgetEventBindings::default();
        let mut second = WidgetEventBindings::default();
        ctx.replace_widget_event_bindings(root.as_ref(), &mut first)
            .unwrap()
            .set_keyboard_default(|_, _| Ok(()));
        let original = ctx.event_hooks.keyboard_default(id).unwrap().clone();
        assert!(!ctx.event_hooks.has_activation_handler(id));

        ctx.replace_widget_event_bindings(root.as_ref(), &mut second)
            .unwrap()
            .set_keyboard_default(|_, _| Ok(()));
        assert!(!Rc::ptr_eq(
            &original,
            ctx.event_hooks.keyboard_default(id).unwrap()
        ));
        ctx.clear_widget_event_bindings(&mut second).unwrap();
        assert!(Rc::ptr_eq(
            &original,
            ctx.event_hooks.keyboard_default(id).unwrap()
        ));
        drop(first);
        assert!(ctx.event_hooks.keyboard_default(id).is_none());
    });
}
