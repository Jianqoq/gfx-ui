use super::*;
use crate::{
    elements::Rect,
    motion::{Ease, MotionProps, Property, tween, visual},
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};

fn child() -> PresenceChild {
    PresenceChild::new::<Rect>(|widget, ctx| {
        widget
            .width(px(40.0))
            .height(px(20.0))
            .automation_id("presence-child");
        widget.on_clicked(ctx, crate::input::MouseButton::Left, |_| Ok(()));
        widget.configure_motion(
            ctx,
            MotionProps::new()
                .animate(visual().opacity(1.0))
                .exit(visual().opacity(0.0))
                .transition(tween(100.0).easing(Ease::Linear)),
        )?;
        Ok(())
    })
}
fn prepare(host: &mut AnimatePresence<u32>, ctx: &mut BuildContext<'_>) {
    ctx.begin_dynamic_mutation_phase().unwrap();
    host.before_compute_layout(ctx, true).unwrap();
    ctx.finish_dynamic_mutation_phase().unwrap();
}
fn settle(host: &mut AnimatePresence<u32>, ctx: &mut BuildContext<'_>) {
    for _ in 0..3 {
        prepare(host, ctx);
    }
    settled_semantic_snapshot(host, ctx, (200.0, 100.0)).unwrap();
}

#[test]
fn css_tween_reversal_retains_the_node_and_uses_the_interrupted_progress() {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    for (css, exit_ms) in [(true, 200), (true, 400), (true, 600), (false, 400)] {
        with_build_context(|ctx| {
            let control = Rc::new(RefCell::new(None));
            let capture = control.clone();
            let factory = PresenceChild::new::<Rect>(move |widget, ctx| {
                capture.replace(Some(widget.controller()));
                widget.configure_motion(
                    ctx,
                    MotionProps::new()
                        .animate(visual().opacity(1.0))
                        .exit(visual().opacity(0.0))
                        .transition(tween(800.0).easing(Ease::Linear))
                        .css_reversal(css)
                        .with_default_css_reversal(),
                )?;
                Ok(())
            });
            let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
            host.reconcile([(1, factory)]).unwrap();
            settle(&mut host, ctx);
            let id = host.element(&1).unwrap();
            let sample = |ctx: &mut BuildContext<'_>, time| {
                ctx.motion_manager.update_animations().unwrap();
                ctx.motion_manager
                    .seek_component_animations(&id, Duration::from_millis(time))
                    .unwrap();
                ctx.motion_manager.update_animations().unwrap();
                control
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .current(Property::Opacity)
                    .unwrap()
            };
            host.reconcile([]).unwrap();
            settle(&mut host, ctx);
            let before = 1.0 - exit_ms as f64 / 800.0;
            assert!((sample(ctx, exit_ms) - before).abs() < 1e-6);

            host.reconcile([(1, child())]).unwrap();
            settle(&mut host, ctx);
            assert_eq!(host.element(&1), Some(id));
            let reverse_ms = if css { exit_ms } else { 800 };
            assert!((sample(ctx, reverse_ms / 2) - (before + 1.0) / 2.0).abs() < 1e-6);
            assert!(sample(ctx, reverse_ms - 1) < 1.0);
            assert_eq!(sample(ctx, reverse_ms), 1.0);
        });
    }
}

#[test]
fn exit_retains_identity_but_retires_hit_and_semantics_until_actual_unmount() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.width(px(200.0)).height(px(100.0));
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        assert!(ctx.tree.has_node(root));
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        assert_eq!(host.element(&1), Some(root));
        assert!(ctx.scene.is_presentation_only(ctx.tree, root));
        assert!(
            settled_semantic_snapshot(host.as_mut(), ctx, (200.0, 100.0))
                .unwrap()
                .nodes
                .iter()
                .all(|node| node.automation_id.as_deref() != Some("presence-child"))
        );
        let mut hit = crate::hit_test::result::BoxHitTestResult::default();
        host.hit_test(&mut hit, (5.0, 5.0), None).unwrap();
        assert!(hit.entries().iter().all(|entry| entry.target != root));
        ctx.motion_manager
            .seek_component_animations(&root, std::time::Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert!(host.is_empty());
        assert!(!ctx.tree.has_node(root));
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
#[test]
fn opted_in_image_keeps_its_semantics_without_input_and_retires_on_completion() {
    use crate::semantics::SemanticRole;
    use std::time::Duration;

    let image = || {
        PresenceChild::new::<Rect>(|widget, ctx| {
            widget.width(px(40.0)).height(px(20.0));
            let semantics = widget.semantics_handle();
            semantics.set_role(SemanticRole::Image);
            semantics.set_automation_id("presence-image");
            semantics.set_name("Portrait");
            widget.on_clicked(ctx, crate::input::MouseButton::Left, |_| Ok(()));
            widget.configure_motion(
                ctx,
                MotionProps::new()
                    .animate(visual().opacity(1.0))
                    .exit(visual().opacity(0.0))
                    .transition(tween(100.0).easing(Ease::Linear)),
            )?;
            Ok(())
        })
        .retain_exit_semantics()
    };
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.width(px(200.0)).height(px(100.0));
        host.reconcile([(1, image())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        let active = ctx.scene.automation_snapshot(ctx.tree, host.id()).unwrap();
        let original = active
            .unique_node_by_automation_id("presence-image")
            .unwrap();
        assert!(original.invokable);

        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        let exiting = ctx.scene.automation_snapshot(ctx.tree, root).unwrap();
        let retained = exiting
            .unique_node_by_automation_id("presence-image")
            .unwrap();
        assert_eq!(retained.id, original.id);
        assert_eq!(retained.name.as_deref(), Some("Portrait"));
        assert_eq!(retained.role, SemanticRole::Image);
        assert!(retained.visible && !retained.disabled);
        assert!(!retained.invokable && !retained.clickable && !retained.focusable);
        let mut hit = crate::hit_test::result::BoxHitTestResult::default();
        host.hit_test(&mut hit, (5.0, 5.0), None).unwrap();
        assert!(hit.entries().iter().all(|entry| entry.target != root));

        // A retained key keeps its own policy rather than taking the replacement factory.
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let reopened = ctx.scene.automation_snapshot(ctx.tree, host.id()).unwrap();
        let reopened = reopened
            .unique_node_by_automation_id("presence-image")
            .unwrap();
        assert_eq!(reopened.id, original.id);
        assert!(reopened.invokable);
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        assert!(
            ctx.scene
                .automation_snapshot(ctx.tree, host.id())
                .unwrap()
                .unique_node_by_automation_id("presence-image")
                .is_some()
        );
        ctx.motion_manager.update_animations().unwrap();
        ctx.motion_manager
            .seek_component_animations(&root, Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert!(!ctx.tree.has_node(root));
        assert!(
            ctx.scene
                .automation_snapshot(ctx.tree, host.id())
                .unwrap()
                .unique_node_by_automation_id("presence-image")
                .is_none()
        );
    });
}

#[test]
fn reopening_before_the_queued_unmount_commits_preserves_the_exact_native_subtree() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        ctx.motion_manager
            .seek_component_animations(&root, std::time::Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        prepare(&mut host, ctx); // removal is queued, but has not reached its safe-phase snapshot
        assert!(host.pending.is_some());
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        assert_eq!(host.element(&1), Some(root));
        assert!(!ctx.scene.is_presentation_only(ctx.tree, root));
        let control = Registry::get(ctx)
            .subtree(ctx.tree, root)
            .unwrap()
            .remove(0);
        control.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(control.current(Property::Opacity).unwrap(), 1.0);
    });
}
#[test]
fn wait_mounts_the_latest_requested_key_after_exit_and_rejects_duplicates_atomically() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.mode(PresenceMode::Wait).unwrap();
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        assert!(host.reconcile([(2, child()), (3, child())]).is_err());
        host.reconcile([(2, child())]).unwrap();
        settle(&mut host, ctx);
        assert!(host.element(&2).is_none());
        host.reconcile([(3, child())]).unwrap();
        ctx.motion_manager
            .seek_component_animations(&root, std::time::Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert!(host.element(&1).is_none());
        assert!(host.element(&2).is_none());
        assert!(host.element(&3).is_some());
    });
}
#[test]
fn pop_layout_reopen_restores_reactive_style_ownership() {
    with_build_context(|ctx| {
        let width = crate::var::StateCell::new(taffy::Dimension::length(40.0));
        let source = width.clone();
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.mode(PresenceMode::PopLayout).unwrap();
        host.reconcile([(
            1,
            PresenceChild::new::<Rect>(move |widget, ctx| {
                widget.width(&source).height(px(20.0));
                widget.configure_motion(
                    ctx,
                    MotionProps::new()
                        .animate(visual().opacity(1.0))
                        .exit(visual().opacity(0.0))
                        .transition(tween(100.0)),
                )?;
                Ok(())
            }),
        )])
        .unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        assert_eq!(
            ctx.tree.taffy_style(root).unwrap().position,
            taffy::Position::Absolute
        );
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let signal = host.mounted[&1].member.clone();
        let control = Registry::get(ctx)
            .subtree(ctx.tree, root)
            .unwrap()
            .remove(0);
        assert_eq!(signal.0.borrow().root, Some(root));
        control.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        ctx.redraw_signal.set(false);
        width.set(taffy::Dimension::length(75.0));
        assert!(
            ctx.redraw_signal.get(),
            "restored authored binding must still own its subscription"
        );
        settle(&mut host, ctx);
        assert_eq!(ctx.tree.layout(root).unwrap().size.width, 75.0);
    });
}
#[test]
fn manual_exit_joins_wake_the_host_and_stale_completion_cannot_remove_a_reopened_child() {
    with_build_context(|ctx| {
        let registration = std::rc::Rc::new(std::cell::RefCell::new(None));
        let stored = registration.clone();
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.reconcile([(
            1,
            PresenceChild::new::<Rect>(move |widget, _| {
                *stored.borrow_mut() = widget.presence().unwrap().register();
                Ok(())
            }),
        )])
        .unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        let stale = registration
            .borrow()
            .as_ref()
            .unwrap()
            .exit_token()
            .unwrap();
        assert_eq!(host.element(&1), Some(root));
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        assert!(!stale.complete());
        ctx.redraw_signal.set(false);
        assert!(
            registration
                .borrow()
                .as_ref()
                .unwrap()
                .exit_token()
                .unwrap()
                .complete()
        );
        assert!(ctx.redraw_signal.get());
        settle(&mut host, ctx);
        assert!(host.is_empty());
    });
}
#[test]
fn logical_retention_temporarily_blocks_declared_focus_and_scroll_scopes_without_destroying_them() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        ctx.scene.set_focus_root(host.id());
        assert!(ctx.scene.activate_focus_scope(ctx.tree, root, None, true));
        ctx.scene.set_document_scroll_lock(root, true);
        assert!(ctx.scene.document_scroll_locked(ctx.tree));
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        assert_eq!(ctx.scene.active_focus_scope_root(ctx.tree), None);
        assert!(!ctx.scene.document_scroll_locked(ctx.tree));
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        assert_eq!(ctx.scene.active_focus_scope_root(ctx.tree), Some(root));
        assert!(ctx.scene.document_scroll_locked(ctx.tree));
    });
}
#[crate::macros::component(hierarchy:root {child})]
struct Nested {
    #[child]
    root: Rect,
    #[child]
    child: Motion<Rect>,
}
#[test]
fn parent_removal_joins_descendant_motion_without_waiting_for_unrelated_infinite_tracks() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.reconcile([(
            1,
            PresenceChild::new::<Nested>(|widget, ctx| {
                let mut looping = tween(1000.0);
                looping.playback.repeat = None;
                widget.configure_motion(
                    ctx,
                    MotionProps::new()
                        .initial(visual().x(0.0))
                        .animate(visual().x(10.0))
                        .property_transition(Property::X, looping)
                        .exit(visual().opacity(0.0))
                        .transition(tween(100.0)),
                )?;
                widget.view.child.configure_motion(
                    ctx,
                    MotionProps::new()
                        .exit(visual().opacity(0.0))
                        .transition(tween(200.0)),
                )?;
                Ok(())
            }),
        )])
        .unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        let controls = Registry::get(ctx).subtree(ctx.tree, root).unwrap();
        assert_eq!(controls.len(), 2);
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        ctx.motion_manager
            .seek_component_animations(&root, std::time::Duration::from_millis(100))
            .unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert_eq!(host.element(&1), Some(root));
        controls[1].complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert!(host.is_empty());
        assert!(controls.iter().all(|control| !control.is_alive()));
    });
}
#[test]
fn failed_candidate_does_not_change_committed_keys_or_start_the_old_childs_exit() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        host.reconcile([(
            2,
            PresenceChild::new::<Rect>(|_, _| Err(anyhow::anyhow!("candidate rejected").into())),
        )])
        .unwrap();
        prepare(&mut host, ctx);
        ctx.begin_dynamic_mutation_phase().unwrap();
        assert!(host.before_compute_layout(ctx, true).is_err());
        assert!(ctx.finish_dynamic_mutation_phase().is_err());
        assert_eq!(host.element(&1), Some(root));
        assert!(host.element(&2).is_none());
        assert!(!ctx.scene.is_presentation_only(ctx.tree, root));
        assert!(!ctx.motion_manager.has_running_animations());
        settle(&mut host, ctx);
    });
}
#[test]
fn foreign_window_is_rejected_before_any_structural_or_animation_work() {
    with_build_context(|first| {
        let mut host = AnimatePresence::<u32>::build(first).unwrap();
        host.reconcile([(1, child())]).unwrap();
        with_build_context(|second| {
            let other = Rect::build(second).unwrap();
            assert_eq!(other.id(), host.id());
            assert!(host.before_compute_layout(second, true).is_err());
            assert!(!second.has_pending_widget_mutations());
            assert!(host.pending.is_none());
        });
        settle(&mut host, first);
        assert_eq!(host.len(), 1);
    });
}
#[test]
fn paused_exit_is_retained_until_its_terminal_output_is_sampled() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let root = host.element(&1).unwrap();
        host.reconcile([]).unwrap();
        settle(&mut host, ctx);
        let control = Registry::get(ctx)
            .subtree(ctx.tree, root)
            .unwrap()
            .remove(0);
        control.pause().unwrap();
        control.seek(25.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert_eq!(host.element(&1), Some(root));
        control.seek(100.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        settle(&mut host, ctx);
        assert!(host.is_empty());
    });
}
#[test]
fn actual_host_removal_releases_waiting_factories_and_rejects_future_reconciliation() {
    with_build_context(|ctx| {
        let mut host = AnimatePresence::<u32>::build(ctx).unwrap();
        host.mode(PresenceMode::Wait).unwrap();
        host.reconcile([(1, child())]).unwrap();
        settle(&mut host, ctx);
        let resource = std::rc::Rc::new(());
        let observed = std::rc::Rc::downgrade(&resource);
        host.reconcile([(
            2,
            PresenceChild::new::<Rect>(move |_, _| {
                drop(resource);
                Ok(())
            }),
        )])
        .unwrap();
        settle(&mut host, ctx);
        assert!(observed.upgrade().is_some());
        host.drop_widget(ctx).unwrap();
        assert!(
            observed.upgrade().is_none(),
            "actual removal must release unmounted waiting factories too"
        );
        assert!(host.reconcile([(3, child())]).is_err());
        assert!(!ctx.has_pending_widget_mutations());
    });
}
