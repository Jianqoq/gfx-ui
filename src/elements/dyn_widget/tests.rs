use crate::{
    interaction::{hit_test::rect::Rect as HitTestRect, spatial_index::Region as SpatialRegion},
    props::BorderRadius,
};

#[test]
fn superseding_a_pending_presence_batch_releases_reservations_resources_and_wake_count() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let handle = host.handle();
        let resource = Rc::new(());
        let observed = Rc::downgrade(&resource);
        let (id, ticket) = handle
            .push_with::<Rect, _>(move |_, _| {
                drop(resource);
                Ok(())
            })
            .unwrap();
        assert!(ctx.has_pending_widget_mutations());
        let next = handle.clone();
        ticket.on_complete(move |_| {
            next.push::<Rect>().unwrap();
        });
        assert!(handle.cancel_pending(&ticket));
        assert!(observed.upgrade().is_none());
        assert!(!handle.cancel_pending(&ticket));
        assert!(
            ctx.has_pending_widget_mutations(),
            "callback can queue independently after cancellation"
        );
        run_before_layout(host.as_mut(), ctx).unwrap();
        assert!(!ctx.has_pending_widget_mutations());
        assert!(!host.contains(id));
        assert_eq!(host.len(), 1);
        assert!(
            handle.remove(id).is_err(),
            "cancelled reservations are retired immediately"
        );
    });
}
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;
use crate::{
    build::Widget,
    elements::{Empty, Rect},
    frame::FrameAttempt,
    layout::StyleExt,
    prelude::{absolute, px},
    window::frame_coordinator::FrameCoordinator,
};

#[derive(crate::macros::WidgetTrace)]
struct PortalOrderProbe {
    inner: Box<Empty>,
    visits: Rc<RefCell<Vec<usize>>>,
    label: usize,
}

impl Widget for PortalOrderProbe {
    const HAS_PORTALS: bool = true;

    fn root(&self) -> &impl Widget {
        self.inner.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.inner.as_mut()
    }

    fn build(context: &mut BuildContext<'_>) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            inner: Empty::build(context)?,
            visits: Rc::new(RefCell::new(Vec::new())),
            label: 0,
        }))
    }

    fn before_compute_layout(
        &mut self,
        context: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> Result<bool> {
        Widget::before_compute_layout(self.inner.as_mut(), context, parent_visible)
    }

    fn after_compute_layout(&mut self, context: &mut SceneCtx<'_>) -> Result<SceneInfo> {
        Widget::after_compute_layout(self.inner.as_mut(), context)
    }

    fn render(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        Widget::render(self.inner.as_mut(), context)
    }

    fn render_portals(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        self.visits.borrow_mut().push(self.label);
        Widget::render_portals(self.inner.as_mut(), context)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> Result<bool> {
        Widget::hit_test(self.inner.as_ref(), result, pos, clip_region)
    }

    fn hit_test_portals(&self, _result: &mut BoxHitTestResult, _pos: (f32, f32)) -> Result<bool> {
        self.visits.borrow_mut().push(self.label);
        Ok(false)
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        Widget::contains_point(self.inner.as_ref(), pos)
    }

    fn drop_animations(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        Widget::drop_animations(self.inner.as_mut(), context)
    }

    fn drop_events(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        Widget::drop_events(self.inner.as_mut(), context)
    }

    fn drop_widget(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        Widget::drop_widget(self.inner.as_mut(), context)
    }
}

fn run_before_layout<W: Widget>(widget: &mut W, context: &mut BuildContext<'_>) -> Result<bool> {
    context.begin_dynamic_mutation_phase()?;
    let traversal = Widget::before_compute_layout(widget, context, true);
    let mutation = context.finish_dynamic_mutation_phase();
    let mut errors = TeardownErrors::default();
    let visible = match traversal {
        Ok(visible) => Some(visible),
        Err(error) => {
            errors.record_error(error);
            None
        }
    };
    errors.record(mutation);
    errors.finish()?;
    Ok(visible.expect("a successful traversal records visibility"))
}

fn rectangular_clip(x: f32, y: f32, width: f32, height: f32) -> ClipRegion {
    ClipRegion {
        region: SpatialRegion {
            x,
            y,
            width,
            height,
            transform: Affine::IDENTITY,
            shape: Rc::new(
                HitTestRect::try_new(x, y, width, height, BorderRadius::default()).unwrap(),
            ),
        },
    }
}

#[test]
fn dynamic_mutation_error_is_a_thread_safe_error_summary() {
    fn assert_error<T: std::error::Error + Send + Sync + 'static>() {}
    assert_error::<DynMutationError>();
    let _: anyhow::Error = DynMutationError::new("thread-safe summary").into();
}

#[test]
fn dynamic_hosts_default_to_overflow_visible_without_semantic_clipping() {
    crate::testing::with_build_context(|context| {
        let mut children = DynChildren::build(context).unwrap();
        let mut slot = DynSlot::build(context).unwrap();
        assert!(!children.host.root.get_base().clips_children());
        assert!(!slot.host.root.get_base().clips_children());
        slot.clip_children(true);
        assert!(slot.host.root.get_base().clips_children());
        slot.clip_children(false);
        assert!(!slot.host.root.get_base().clips_children());

        children
            .width(px(100.0))
            .height(px(100.0))
            .automation_id("overflow-visible-host");
        children
            .handle()
            .push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(120.0))
                    .width(px(20.0))
                    .height(px(20.0));
                Ok(())
            })
            .unwrap();
        let snapshot =
            crate::testing::semantic_snapshot(children.as_mut(), context, (100.0, 100.0)).unwrap();
        assert!(
            !snapshot
                .unique_node_by_automation_id("overflow-visible-host")
                .unwrap()
                .clips_children
        );

        let mut result = BoxHitTestResult::default();
        assert!(Widget::hit_test(children.as_ref(), &mut result, (125.0, 10.0), None,).unwrap());
        assert_eq!(
            result.entries().last().unwrap().target,
            Widget::id(children.as_ref())
        );
    });
}

#[test]
fn enabled_host_clip_controls_hit_testing_semantics_and_redraw() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        host.width(px(100.0))
            .height(px(100.0))
            .automation_id("clipped-host");
        let mut batch = host.handle().batch();
        batch
            .push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(20.0))
                    .width(px(20.0))
                    .height(px(20.0));
                Ok(())
            })
            .unwrap();
        batch
            .push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(120.0))
                    .width(px(20.0))
                    .height(px(20.0));
                Ok(())
            })
            .unwrap();
        host.handle().submit(batch).unwrap();

        context.redraw_signal.set(false);
        host.clip_children(true);
        assert!(context.redraw_signal.get());
        let snapshot =
            crate::testing::semantic_snapshot(host.as_mut(), context, (100.0, 100.0)).unwrap();
        assert!(host.host.root.get_base().clips_children());
        assert!(
            snapshot
                .unique_node_by_automation_id("clipped-host")
                .unwrap()
                .clips_children
        );

        let mut inside = BoxHitTestResult::default();
        assert!(Widget::hit_test(host.as_ref(), &mut inside, (25.0, 10.0), None,).unwrap());
        let mut overflow = BoxHitTestResult::default();
        assert!(!Widget::hit_test(host.as_ref(), &mut overflow, (125.0, 10.0), None,).unwrap());

        let inherited = rectangular_clip(0.0, 0.0, 10.0, 100.0);
        let mut inherited_rejection = BoxHitTestResult::default();
        assert!(
            !Widget::hit_test(
                host.as_ref(),
                &mut inherited_rejection,
                (25.0, 10.0),
                Some(&inherited),
            )
            .unwrap()
        );

        context.redraw_signal.set(false);
        host.clip_children(false);
        assert!(context.redraw_signal.get());
        assert!(!host.host.root.get_base().clips_children());
    });
}

#[test]
fn clipped_host_reports_invalid_extent_instead_of_treating_it_as_an_empty_domain() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.clip_children(true);
        host.before_compute_layout(ctx, true).unwrap();
        host.get_base_mut().set_size(f32::NAN, 20.0);
        assert!(
            host.hit_test(&mut BoxHitTestResult::new(), (1.0, 1.0), None)
                .is_err()
        );
    });
}

#[test]
fn queued_mutations_apply_at_before_layout_and_completion_enqueue_waits_for_next_snapshot() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        let (first_id, first_ticket) = handle.push::<Rect>().unwrap();
        let second = Rc::new(RefCell::new(None));
        let callback_result = Rc::clone(&second);
        first_ticket.on_complete(move |_| {
            *callback_result.borrow_mut() = Some(handle.push::<Rect>().unwrap());
        });

        assert_eq!(host.len(), 0);
        assert!(matches!(
            first_ticket.outcome(),
            DynMutationOutcome::Pending
        ));
        assert!(context.scene.has_pending_dynamic_mutations());

        run_before_layout(host.as_mut(), context).unwrap();

        assert_eq!(host.len(), 1);
        assert!(host.contains(first_id));
        assert!(matches!(
            first_ticket.outcome(),
            DynMutationOutcome::Committed { ref live_ids, ref cleanup_errors }
                if live_ids == &[first_id] && cleanup_errors.is_empty()
        ));
        let (second_id, second_ticket) = second.borrow_mut().take().unwrap();
        assert!(matches!(
            second_ticket.outcome(),
            DynMutationOutcome::Pending
        ));
        assert!(context.scene.has_pending_dynamic_mutations());
        assert!(context.redraw_signal.get());

        run_before_layout(host.as_mut(), context).unwrap();

        assert_eq!(
            host.child_ids().collect::<Vec<_>>(),
            vec![first_id, second_id]
        );
        assert!(matches!(
            second_ticket.outcome(),
            DynMutationOutcome::Committed { ref live_ids, .. } if live_ids == &[second_id]
        ));
        assert!(!context.scene.has_pending_dynamic_mutations());
    });
}

#[test]
fn submission_after_snapshot_start_remains_pending_for_the_next_frame() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();

        context.redraw_signal.set(false);
        context.begin_dynamic_mutation_phase().unwrap();
        let (id, ticket) = handle.push::<Rect>().unwrap();
        Widget::before_compute_layout(host.as_mut(), context, true).unwrap();
        context.finish_dynamic_mutation_phase().unwrap();

        assert!(host.is_empty());
        assert!(matches!(ticket.outcome(), DynMutationOutcome::Pending));
        assert!(context.scene.has_pending_dynamic_mutations());
        assert!(context.redraw_signal.get());

        run_before_layout(host.as_mut(), context).unwrap();

        assert!(host.contains(id));
        assert!(matches!(
            ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(!context.scene.has_pending_dynamic_mutations());
    });
}

#[test]
fn terminal_error_wakes_each_unchanged_pending_stamp_only_once() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let (id, ticket) = host.handle().push::<Rect>().unwrap();
        let redraw_signal = Rc::clone(context.redraw_signal);
        let mut coordinator = FrameCoordinator::default();
        let invalid_id = ElementId::new(919);

        let mut frame = (host.as_mut(), &mut *context);
        let error = coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |_, _| {
                    assert!(!redraw_signal.get());
                    Err::<FrameAttempt<()>, _>(crate::errors::AppError::InvalidTransform {
                        id: invalid_id,
                    })
                },
                |_| {},
                |frame| frame.1.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap_err();

        assert!(matches!(
            error,
            crate::errors::AppError::InvalidTransform { id: actual } if actual == invalid_id
        ));
        assert!(redraw_signal.get());
        assert!(host.is_empty());
        assert!(matches!(ticket.outcome(), DynMutationOutcome::Pending));

        let mut frame = (host.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |_, _| {
                    Err::<FrameAttempt<()>, _>(crate::errors::AppError::InvalidTransform {
                        id: invalid_id,
                    })
                },
                |_| {},
                |frame| frame.1.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap_err();

        assert!(!redraw_signal.get());
        assert!(matches!(ticket.outcome(), DynMutationOutcome::Pending));

        // A later genuine invalidation may try the transaction again; success clears the
        // one-shot guard and commits the batch that both failed attempts left untouched.
        coordinator.invalidate();
        redraw_signal.set(true);
        let mut frame = (host.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |frame, _| {
                    frame.1.begin_dynamic_mutation_phase()?;
                    Widget::before_compute_layout(&mut *frame.0, frame.1, true)?;
                    frame.1.finish_dynamic_mutation_phase()?;
                    Ok(FrameAttempt::Complete(()))
                },
                |_| {},
                |frame| frame.1.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap();

        assert!(host.contains(id));
        assert!(matches!(
            ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(!context.scene.has_pending_dynamic_mutations());
    });
}

#[test]
fn pending_count_progress_grants_one_more_terminal_error_wake() {
    crate::testing::with_build_context(|context| {
        let mut first = DynChildren::build(context).unwrap();
        let mut second = DynChildren::build(context).unwrap();
        let (first_id, first_ticket) = first.handle().push::<Rect>().unwrap();
        let (second_id, second_ticket) = second.handle().push::<Rect>().unwrap();
        let redraw_signal = Rc::clone(context.redraw_signal);
        let mut coordinator = FrameCoordinator::default();
        let invalid_id = ElementId::new(920);
        assert!(matches!(
            context.scene.dynamic_mutation_pending_stamp(),
            Some((_, 2))
        ));

        let mut frame = (first.as_mut(), second.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |_, _| {
                    Err::<FrameAttempt<()>, _>(crate::errors::AppError::InvalidTransform {
                        id: invalid_id,
                    })
                },
                |_| {},
                |frame| frame.2.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap_err();
        assert!(redraw_signal.get());

        let mut frame = (first.as_mut(), second.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |frame, _| {
                    frame.2.begin_dynamic_mutation_phase()?;
                    Widget::before_compute_layout(&mut *frame.0, frame.2, true)?;
                    frame.2.finish_dynamic_mutation_phase()?;
                    Err::<FrameAttempt<()>, _>(crate::errors::AppError::InvalidTransform {
                        id: invalid_id,
                    })
                },
                |_| {},
                |frame| frame.2.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap_err();

        assert!(first.contains(first_id));
        assert!(matches!(
            first_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(matches!(
            second_ticket.outcome(),
            DynMutationOutcome::Pending
        ));
        assert!(matches!(
            context.scene.dynamic_mutation_pending_stamp(),
            Some((_, 1))
        ));
        assert!(redraw_signal.get());

        let mut frame = (first.as_mut(), second.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |frame, _| {
                    frame.2.begin_dynamic_mutation_phase()?;
                    Widget::before_compute_layout(&mut *frame.1, frame.2, true)?;
                    frame.2.finish_dynamic_mutation_phase()?;
                    Ok(FrameAttempt::Complete(()))
                },
                |_| {},
                |frame| frame.2.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap();

        assert!(second.contains(second_id));
        assert!(matches!(
            second_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(!context.scene.has_pending_dynamic_mutations());
    });
}

#[test]
fn new_submission_changes_the_stamp_when_pending_count_is_unchanged() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        let (_, first_ticket) = handle.push::<Rect>().unwrap();
        let second = Rc::new(RefCell::new(None));
        let callback_result = Rc::clone(&second);
        first_ticket.on_complete(move |_| {
            *callback_result.borrow_mut() = Some(handle.push::<Rect>().unwrap());
        });
        let initial_stamp = context.scene.dynamic_mutation_pending_stamp().unwrap();
        let redraw_signal = Rc::clone(context.redraw_signal);
        let mut coordinator = FrameCoordinator::default();
        let invalid_id = ElementId::new(921);

        let mut frame = (host.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |_, _| {
                    Err::<FrameAttempt<()>, _>(crate::errors::AppError::InvalidTransform {
                        id: invalid_id,
                    })
                },
                |_| {},
                |frame| frame.1.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap_err();

        let mut frame = (host.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |frame, _| {
                    frame.1.begin_dynamic_mutation_phase()?;
                    Widget::before_compute_layout(&mut *frame.0, frame.1, true)?;
                    frame.1.finish_dynamic_mutation_phase()?;
                    Err::<FrameAttempt<()>, _>(crate::errors::AppError::InvalidTransform {
                        id: invalid_id,
                    })
                },
                |_| {},
                |frame| frame.1.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap_err();

        let replacement_stamp = context.scene.dynamic_mutation_pending_stamp().unwrap();
        assert_eq!(replacement_stamp.1, initial_stamp.1);
        assert!(replacement_stamp.0 > initial_stamp.0);
        assert!(redraw_signal.get());
        assert!(matches!(
            first_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        let (second_id, second_ticket) = second.borrow_mut().take().unwrap();
        assert!(matches!(
            second_ticket.outcome(),
            DynMutationOutcome::Pending
        ));

        let mut frame = (host.as_mut(), &mut *context);
        coordinator
            .run(
                &mut frame,
                redraw_signal.as_ref(),
                |frame, _| {
                    frame.1.begin_dynamic_mutation_phase()?;
                    Widget::before_compute_layout(&mut *frame.0, frame.1, true)?;
                    frame.1.finish_dynamic_mutation_phase()?;
                    Ok(FrameAttempt::Complete(()))
                },
                |_| {},
                |frame| frame.1.scene.dynamic_mutation_pending_stamp(),
            )
            .unwrap();

        assert!(host.contains(second_id));
        assert!(matches!(
            second_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
    });
}

#[test]
fn submission_generation_overflow_rejects_without_queue_side_effects() {
    crate::testing::with_build_context(|context| {
        let host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        context
            .scene
            .dynamic_mutation_submission_generation()
            .set(u64::MAX);
        context.redraw_signal.set(false);
        let mut batch = handle.batch();
        let tentative = batch.push::<Rect>().unwrap();

        let error = handle.submit(batch).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("submission generation exhausted")
        );
        assert!(context.scene.dynamic_mutation_pending_stamp().is_none());
        assert_eq!(
            context.scene.dynamic_mutation_submission_generation().get(),
            u64::MAX
        );
        assert!(!context.redraw_signal.get());
        assert!(handle.remove(tentative).is_err());
    });
}

#[test]
fn ids_are_host_scoped_and_replace_invalidates_the_previous_generation() {
    crate::testing::with_build_context(|context| {
        let mut first = DynChildren::build(context).unwrap();
        let second = DynChildren::build(context).unwrap();
        let first_handle = first.handle();
        let second_handle = second.handle();
        let (old_id, _) = first_handle.push::<Rect>().unwrap();
        run_before_layout(first.as_mut(), context).unwrap();

        assert!(second_handle.remove(old_id).is_err());
        assert!(second_handle.move_child(old_id, 0).is_err());
        assert!(second_handle.replace::<Rect>(old_id).is_err());
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 0);

        let (new_id, ticket) = first_handle.replace::<Rect>(old_id).unwrap();
        run_before_layout(first.as_mut(), context).unwrap();

        assert_ne!(new_id, old_id);
        assert!(!first.contains(old_id));
        assert!(first.contains(new_id));
        assert!(first_handle.remove(old_id).is_err());
        assert!(matches!(
            ticket.outcome(),
            DynMutationOutcome::Committed { ref live_ids, .. } if live_ids == &[new_id]
        ));
    });
}

#[test]
fn children_operations_follow_sequential_index_and_stable_move_semantics() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        let mut insert = handle.batch();
        let first = insert.insert::<Rect>(0).unwrap();
        let last = insert.insert::<Rect>(1).unwrap();
        let middle = insert.insert::<Rect>(1).unwrap();
        let inserted = handle.submit(insert).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();

        assert_eq!(
            host.child_ids().collect::<Vec<_>>(),
            vec![first, middle, last]
        );
        assert!(matches!(
            inserted.outcome(),
            DynMutationOutcome::Committed { .. }
        ));

        let moved = handle.move_child(first, 2).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        assert_eq!(
            host.child_ids().collect::<Vec<_>>(),
            vec![middle, last, first]
        );
        assert!(host.contains(first));
        assert!(matches!(
            moved.outcome(),
            DynMutationOutcome::Committed { .. }
        ));

        let removed = handle.remove(last).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        assert_eq!(host.child_ids().collect::<Vec<_>>(), vec![middle, first]);
        assert!(handle.remove(last).is_err());
        assert!(matches!(
            removed.outcome(),
            DynMutationOutcome::Committed { .. }
        ));

        let cleared = handle.clear().unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        assert!(host.is_empty());
        assert!(matches!(
            cleared.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
    });
}

#[test]
fn rejected_index_operation_preserves_the_previous_committed_order() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        let (first, _) = handle.push::<Rect>().unwrap();
        let (second, _) = handle.push::<Rect>().unwrap();
        run_before_layout(host.as_mut(), context).unwrap();

        let rejected = handle.move_child(first, 2).unwrap();
        let error = run_before_layout(host.as_mut(), context).unwrap_err();

        assert!(error.to_string().contains("move index is out of bounds"));
        assert_eq!(host.child_ids().collect::<Vec<_>>(), vec![first, second]);
        assert!(matches!(
            rejected.outcome(),
            DynMutationOutcome::Rejected { ref error }
                if error.phase() == DynMutationPhase::Prepare
        ));
    });
}

#[test]
fn a_rejected_dynamic_batch_does_not_rebase_the_tab_position() {
    use crate::layout::tree::TabPosition;

    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        handle.push::<Rect>().unwrap();
        let (moving, _) = handle.push::<Rect>().unwrap();
        handle.push::<Rect>().unwrap();
        run_before_layout(host.as_mut(), context).unwrap();

        let parent = Widget::id(host.as_ref());
        let children = context.tree.children(parent).unwrap();
        let original = Some(TabPosition::At(children[1]));
        let position = Rc::new(Cell::new(original));
        context.tree.track_tab_position(&position);

        let mut rejected = handle.batch();
        rejected.move_child(moving, 2).unwrap();
        rejected.insert::<Rect>(0).unwrap();
        rejected.insert::<Rect>(5).unwrap();
        let ticket = handle.submit(rejected).unwrap();
        assert!(run_before_layout(host.as_mut(), context).is_err());
        assert!(matches!(
            ticket.outcome(),
            DynMutationOutcome::Rejected { .. }
        ));
        assert_eq!(context.tree.children(parent).unwrap(), children);
        assert_eq!(position.get(), original);

        let mut accepted = handle.batch();
        accepted.move_child(moving, 2).unwrap();
        accepted.insert::<Rect>(0).unwrap();
        handle.submit(accepted).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        assert_eq!(
            position.get(),
            Some(TabPosition::Between { parent, offset: 2 })
        );
    });
}

#[test]
fn queued_batches_can_depend_on_reserved_ids_and_reject_dependents_after_failure() {
    crate::testing::with_build_context(|context| {
        let mut success = DynChildren::build(context).unwrap();
        let success_handle = success.handle();
        let (reserved, inserted) = success_handle.push::<Rect>().unwrap();
        let (replacement, replaced) = success_handle.replace::<Rect>(reserved).unwrap();

        run_before_layout(success.as_mut(), context).unwrap();

        assert!(matches!(
            inserted.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(matches!(
            replaced.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert_eq!(success.child_ids().collect::<Vec<_>>(), vec![replacement]);
        assert!(success_handle.remove(reserved).is_err());

        let mut failure = DynChildren::build(context).unwrap();
        let failure_handle = failure.handle();
        let (failed_reservation, first_failure) = failure_handle.insert::<Rect>(1).unwrap();
        let (_, dependent_failure) = failure_handle.replace::<Rect>(failed_reservation).unwrap();

        context.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(failure.as_mut(), context, true).unwrap();
        let routed = context.finish_dynamic_mutation_phase().unwrap_err();

        assert!(
            routed
                .to_string()
                .contains("insertion index is out of bounds")
        );
        assert!(matches!(
            first_failure.outcome(),
            DynMutationOutcome::Rejected { .. }
        ));
        assert!(matches!(
            dependent_failure.outcome(),
            DynMutationOutcome::Rejected { .. }
        ));
        assert!(failure.is_empty());
        assert!(failure_handle.remove(failed_reservation).is_err());
    });
}

#[test]
fn slot_mounts_one_direct_layout_child_and_replacement_invalidates_the_old_id() {
    crate::testing::with_build_context(|context| {
        let mut slot = DynSlot::build(context).unwrap();
        let handle = slot.handle();
        let first_element = Rc::new(Cell::new(None));
        let capture = Rc::clone(&first_element);
        let (first, _) = handle
            .set_with::<Rect, _>(move |widget, _| {
                capture.set(Some(Widget::id(widget.as_ref())));
                Ok(())
            })
            .unwrap();
        run_before_layout(slot.as_mut(), context).unwrap();

        assert_eq!(slot.child_id(), Some(first));
        assert_eq!(
            context.tree.children(Widget::id(slot.as_ref())).unwrap(),
            vec![first_element.get().unwrap()]
        );

        let second_element = Rc::new(Cell::new(None));
        let capture = Rc::clone(&second_element);
        let (second, _) = handle
            .replace_with::<Rect, _>(first, move |widget, _| {
                capture.set(Some(Widget::id(widget.as_ref())));
                Ok(())
            })
            .unwrap();
        run_before_layout(slot.as_mut(), context).unwrap();

        assert_ne!(first, second);
        assert_eq!(slot.child_id(), Some(second));
        assert!(handle.remove(first).is_err());
        assert_eq!(
            context.tree.children(Widget::id(slot.as_ref())).unwrap(),
            vec![second_element.get().unwrap()]
        );

        handle.clear().unwrap();
        run_before_layout(slot.as_mut(), context).unwrap();
        assert!(slot.is_empty());
        assert!(
            context
                .tree
                .children(Widget::id(slot.as_ref()))
                .unwrap()
                .is_empty()
        );
    });
}

fn sibling_snapshot_case(first_host_runs_before_target: bool) {
    crate::testing::with_build_context(|context| {
        let mut source = DynChildren::build(context).unwrap();
        let mut target = DynChildren::build(context).unwrap();
        let target_handle = target.handle();
        let (_, source_ticket) = source.handle().push::<Rect>().unwrap();
        source_ticket.on_complete(move |_| {
            target_handle.push::<Rect>().unwrap();
        });

        context.begin_dynamic_mutation_phase().unwrap();
        if first_host_runs_before_target {
            Widget::before_compute_layout(source.as_mut(), context, true).unwrap();
            Widget::before_compute_layout(target.as_mut(), context, true).unwrap();
        } else {
            Widget::before_compute_layout(target.as_mut(), context, true).unwrap();
            Widget::before_compute_layout(source.as_mut(), context, true).unwrap();
        }
        context.finish_dynamic_mutation_phase().unwrap();

        assert_eq!(source.len(), 1);
        assert_eq!(target.len(), 0);

        context.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(source.as_mut(), context, true).unwrap();
        Widget::before_compute_layout(target.as_mut(), context, true).unwrap();
        context.finish_dynamic_mutation_phase().unwrap();
        assert_eq!(target.len(), 1);
    });
}

#[test]
fn mutation_snapshot_is_window_wide_for_both_sibling_orders() {
    sibling_snapshot_case(true);
    sibling_snapshot_case(false);
}

#[test]
fn rejected_host_does_not_prevent_later_sibling_from_finishing_the_snapshot() {
    crate::testing::with_build_context(|context| {
        let mut rejected = DynChildren::build(context).unwrap();
        let mut committed = DynChildren::build(context).unwrap();
        let (_, rejected_ticket) = rejected.handle().insert::<Rect>(1).unwrap();
        let (committed_id, committed_ticket) = committed.handle().push::<Rect>().unwrap();

        context.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(rejected.as_mut(), context, true).unwrap();
        Widget::before_compute_layout(committed.as_mut(), context, true).unwrap();
        let phase_error = context.finish_dynamic_mutation_phase().unwrap_err();

        assert!(phase_error.to_string().contains("out of bounds"));
        assert!(matches!(
            rejected_ticket.outcome(),
            DynMutationOutcome::Rejected { .. }
        ));
        assert!(committed.contains(committed_id));
        assert!(matches!(
            committed_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
    });
}

#[test]
fn dropping_a_host_routes_queued_mutation_failure_and_rejects_the_ticket() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let (_, ticket) = host.handle().push::<Rect>().unwrap();
        assert!(context.scene.has_pending_dynamic_mutations());

        let error = Widget::drop_widget(host.as_mut(), context).unwrap_err();

        assert!(error.to_string().contains("dropped before mutation commit"));
        assert!(matches!(
            ticket.outcome(),
            DynMutationOutcome::Rejected { ref error }
                if error.to_string().contains("dropped before mutation commit")
        ));
        assert!(!context.scene.has_pending_dynamic_mutations());
    });
}

#[test]
fn batch_operations_reject_the_wrong_dynamic_host_kind() {
    crate::testing::with_build_context(|context| {
        let slot = DynSlot::build(context).unwrap();
        let children = DynChildren::build(context).unwrap();

        assert!(slot.handle().batch().push::<Rect>().is_err());
        assert!(children.handle().batch().set::<Rect>().is_err());
    });
}

#[test]
fn order_plan_matches_sequential_index_semantics_for_large_reorder_batches() {
    let make_id = |slot: u32| DynChildId {
        host: 7,
        slot,
        generation: 0,
    };
    let mut expected = (0..512).map(make_id).collect::<Vec<_>>();
    let mut order = OrderPlan::from_ids(expected.iter().copied()).unwrap();

    for step in 0..4096_usize {
        let old_index = (step * 37) % expected.len();
        let id = expected.remove(old_index);
        let new_index = (step * 97) % (expected.len() + 1);
        expected.insert(new_index, id);
        order.move_child(id, new_index).unwrap();
    }
    for slot in 0..128_u32 {
        let index = (slot as usize * 53) % expected.len();
        let old = expected[index];
        let new = make_id(10_000 + slot);
        expected[index] = new;
        order.replace(old, new).unwrap();
    }
    for slot in 0..128_u32 {
        let index = (slot as usize * 29) % (expected.len() + 1);
        let id = make_id(20_000 + slot);
        expected.insert(index, id);
        order.insert(index, id).unwrap();
    }
    for step in 0..128_usize {
        let index = (step * 31) % expected.len();
        let id = expected.remove(index);
        order.remove(id).unwrap();
    }

    assert_eq!(order.into_ids(), expected);
}

#[test]
fn order_plan_large_single_move_scaling_probe() {
    for size in [10_000_u32, 20_000, 40_000] {
        let ids = (0..size)
            .map(|slot| DynChildId {
                host: 11,
                slot,
                generation: 0,
            })
            .collect::<Vec<_>>();
        let moved = *ids.last().unwrap();
        let mut order = OrderPlan::from_ids(ids.iter().copied()).unwrap();

        order.move_child(moved, 0).unwrap();
        let reordered = order.into_ids();

        assert_eq!(reordered[0], moved);
        assert_eq!(&reordered[1..], &ids[..ids.len() - 1]);
    }
}

#[test]
fn large_tentative_batch_validates_each_reserved_id_with_constant_time_membership() {
    crate::testing::with_build_context(|context| {
        const COUNT: usize = 20_000;
        let host = DynChildren::build(context).unwrap();
        let mut batch = host.handle().batch();
        let mut ids = Vec::with_capacity(COUNT);
        for _ in 0..COUNT {
            ids.push(batch.push::<Rect>().unwrap());
        }

        assert_eq!(batch.reservations.len(), COUNT);
        assert_eq!(batch.reservation_set.len(), COUNT);
        for (index, &id) in ids.iter().enumerate() {
            batch.move_child(id, index).unwrap();
        }
        assert_eq!(batch.ops.len(), COUNT * 2);
    });
}

#[test]
fn slot_batch_rejects_a_second_prepared_child_before_submission() {
    crate::testing::with_build_context(|context| {
        let slot = DynSlot::build(context).unwrap();
        let mut batch = slot.handle().batch();
        batch.set::<Rect>().unwrap();

        assert!(batch.set::<Rect>().is_err());
    });
}

#[test]
fn slot_batch_synchronously_limits_set_and_replace_to_one_new_child() {
    crate::testing::with_build_context(|context| {
        let mut slot = DynSlot::build(context).unwrap();
        let handle = slot.handle();
        let (old, _) = handle.set::<Rect>().unwrap();
        run_before_layout(slot.as_mut(), context).unwrap();

        let assert_invalidated = |id| {
            let state = handle.0.state.borrow();
            assert!(state.allocator.validate(id, state.host).is_err());
        };

        let mut replace_twice = handle.batch();
        let first_replacement = replace_twice.replace::<Rect>(old).unwrap();
        assert!(replace_twice.replace::<Empty>(old).is_err());
        drop(replace_twice);
        assert_invalidated(first_replacement);

        let mut set_then_replace = handle.batch();
        let set_id = set_then_replace.set::<Rect>().unwrap();
        assert!(set_then_replace.replace::<Empty>(old).is_err());
        drop(set_then_replace);
        assert_invalidated(set_id);

        let mut replace_then_set = handle.batch();
        let replace_id = replace_then_set.replace::<Rect>(old).unwrap();
        assert!(replace_then_set.set::<Empty>().is_err());
        drop(replace_then_set);
        assert_invalidated(replace_id);

        assert_eq!(slot.child_id(), Some(old));
    });
}

#[test]
fn tentative_ids_are_batch_local_until_submission() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        let mut first_batch = handle.batch();
        let tentative = first_batch.push::<Rect>().unwrap();
        first_batch.move_child(tentative, 0).unwrap();

        assert!(handle.batch().replace::<Rect>(tentative).is_err());

        let ticket = handle.submit(first_batch).unwrap();
        let (replacement, replacement_ticket) = handle.replace::<Rect>(tentative).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        assert!(matches!(
            ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(matches!(
            replacement_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert_eq!(host.child_ids().collect::<Vec<_>>(), vec![replacement]);
    });
}

#[test]
fn public_surface_supports_runtime_add_replace_and_remove() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();

        let (first, added) = handle.push::<Rect>().unwrap();
        crate::testing::semantic_snapshot(host.as_mut(), context, (100.0, 100.0)).unwrap();
        assert!(host.contains(first));
        assert!(matches!(
            added.outcome(),
            DynMutationOutcome::Committed { .. }
        ));

        let (replacement, replaced) = handle.replace::<Rect>(first).unwrap();
        crate::testing::semantic_snapshot(host.as_mut(), context, (100.0, 100.0)).unwrap();
        assert!(!host.contains(first));
        assert!(host.contains(replacement));
        assert!(matches!(
            replaced.outcome(),
            DynMutationOutcome::Committed { ref live_ids, .. }
                if live_ids == &[replacement]
        ));

        let removed = handle.remove(replacement).unwrap();
        crate::testing::semantic_snapshot(host.as_mut(), context, (100.0, 100.0)).unwrap();
        assert!(host.is_empty());
        assert!(matches!(
            removed.outcome(),
            DynMutationOutcome::Committed { ref live_ids, .. } if live_ids.is_empty()
        ));
    });
}

#[test]
fn dynamic_portal_hit_testing_uses_only_capable_children_in_reverse_painter_order() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        host.clip_children(true);
        let visits = Rc::new(RefCell::new(Vec::new()));
        let portal_elements = Rc::new(RefCell::new(Vec::new()));
        let mut batch = host.handle().batch();
        for label in 0..3 {
            if label == 1 {
                batch.push::<Rect>().unwrap();
            }
            let visits = Rc::clone(&visits);
            let portal_elements = Rc::clone(&portal_elements);
            batch
                .push_with::<PortalOrderProbe, _>(move |widget, _| {
                    widget.visits = visits;
                    widget.label = label;
                    portal_elements
                        .borrow_mut()
                        .push(Widget::id(widget.as_ref()));
                    Ok(())
                })
                .unwrap();
        }
        host.handle().submit(batch).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();

        assert_eq!(host.host.portal_indices, vec![0, 2, 3]);
        let mut forward = Vec::new();
        let visited = host.host.for_each_portal_child_mut(|child| {
            forward.push(child.id());
            Recording::Continue(())
        });
        assert!(matches!(visited, Recording::Continue(())));
        assert_eq!(forward, *portal_elements.borrow());
        let mut result = BoxHitTestResult::default();
        assert!(
            !Widget::hit_test_portals(host.as_ref(), &mut result, (10_000.0, 10_000.0)).unwrap()
        );
        assert_eq!(*visits.borrow(), vec![2, 1, 0]);
    });
}

#[test]
fn nested_empty_dynamic_host_keeps_capability_sparse_until_a_direct_portal_mounts() {
    crate::testing::with_build_context(|context| {
        let mut outer = DynChildren::build(context).unwrap();
        let nested_handle = Rc::new(RefCell::new(None));
        let capture = Rc::clone(&nested_handle);
        outer
            .handle()
            .push_with::<DynSlot, _>(move |slot, _| {
                *capture.borrow_mut() = Some(slot.handle());
                Ok(())
            })
            .unwrap();
        run_before_layout(outer.as_mut(), context).unwrap();

        assert_eq!(outer.host.portal_indices, vec![0]);
        assert!(!context.scene.has_portal_owners());

        let nested_handle = nested_handle.borrow().as_ref().unwrap().clone();
        let (portal, mounted) = nested_handle
            .set_with::<PortalOrderProbe, _>(|widget, context| {
                context.register_portal_owner(Widget::id(widget.as_ref()))?;
                Ok(())
            })
            .unwrap();
        run_before_layout(outer.as_mut(), context).unwrap();
        assert!(matches!(
            mounted.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        assert!(context.scene.has_portal_owners());

        nested_handle.remove(portal).unwrap();
        run_before_layout(outer.as_mut(), context).unwrap();
        assert!(!context.scene.has_portal_owners());
        assert_eq!(outer.host.portal_indices, vec![0]);
    });
}

#[test]
fn dynamic_trace_preserves_child_order_type_replacement_and_removal() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let handle = host.handle();
        let first_element = Rc::new(Cell::new(None));
        let second_element = Rc::new(Cell::new(None));
        let first_capture = Rc::clone(&first_element);
        let second_capture = Rc::clone(&second_element);
        let (first, _) = handle
            .push_with::<Rect, _>(move |widget, _| {
                first_capture.set(Some(Widget::id(widget.as_ref())));
                Ok(())
            })
            .unwrap();
        let (second, _) = handle
            .push_with::<Rect, _>(move |widget, _| {
                second_capture.set(Some(Widget::id(widget.as_ref())));
                Ok(())
            })
            .unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        let initial_structure = host.widget_trace_structure();

        handle.move_child(second, 0).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        let reordered_structure = host.widget_trace_structure();
        assert_ne!(initial_structure, reordered_structure);
        let traces = WidgetTraceCollect::collect_widget_trace(host.as_ref());
        let first_trace = traces
            .iter()
            .find(|trace| trace.id == first_element.get().unwrap())
            .unwrap();
        let second_trace = traces
            .iter()
            .find(|trace| trace.id == second_element.get().unwrap())
            .unwrap();
        assert!(second_trace.trace.contains("children[0]"));
        assert!(first_trace.trace.contains("children[1]"));

        let replacement_element = Rc::new(Cell::new(None));
        let capture = Rc::clone(&replacement_element);
        let (replacement, _) = handle
            .replace_with::<Empty, _>(first, move |widget, _| {
                capture.set(Some(Widget::id(widget.as_ref())));
                Ok(())
            })
            .unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        let traces = WidgetTraceCollect::collect_widget_trace(host.as_ref());
        let replacement_trace = traces
            .iter()
            .find(|trace| trace.id == replacement_element.get().unwrap())
            .unwrap();
        assert!(replacement_trace.widget.ends_with("::Empty"));
        assert!(
            !traces
                .iter()
                .any(|trace| trace.id == first_element.get().unwrap())
        );

        handle.remove(second).unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        let traces = WidgetTraceCollect::collect_widget_trace(host.as_ref());
        assert!(
            !traces
                .iter()
                .any(|trace| trace.id == second_element.get().unwrap())
        );
        assert_eq!(host.child_ids().collect::<Vec<_>>(), vec![replacement]);
    });
}

#[test]
fn devtools_style_override_crosses_only_the_dynamic_erased_boundary() {
    use crate::devtools::DevtoolsStyleProperty;

    struct OverrideVisitor {
        target: ElementId,
        complete: bool,
    }

    impl WidgetTraceMutVisitor for OverrideVisitor {
        fn visit<W: Widget>(&mut self, widget: &mut W) -> bool {
            if widget.id() != self.target {
                return false;
            }
            widget
                .set_devtools_style_override(DevtoolsStyleProperty::RectOpacity, 0.25)
                .unwrap();
            self.complete = true;
            true
        }

        fn visit_erased(&mut self, widget: &mut dyn WidgetTraceTarget) -> bool {
            if widget.trace_id() != self.target {
                return false;
            }
            widget
                .set_trace_style_override(DevtoolsStyleProperty::RectOpacity, 0.25)
                .unwrap();
            self.complete = true;
            true
        }

        fn is_complete(&self) -> bool {
            self.complete
        }
    }

    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let element = Rc::new(Cell::new(None));
        let capture = Rc::clone(&element);
        host.handle()
            .push_with::<Rect, _>(move |widget, _| {
                capture.set(Some(Widget::id(widget.as_ref())));
                Ok(())
            })
            .unwrap();
        run_before_layout(host.as_mut(), context).unwrap();
        let target = element.get().unwrap();
        let mut visitor = OverrideVisitor {
            target,
            complete: false,
        };

        WidgetTraceCollect::visit_widget_trace_mut(host.as_mut(), &mut visitor);

        assert!(visitor.complete);
        let trace = WidgetTraceCollect::collect_widget_trace(host.as_ref())
            .into_iter()
            .find(|trace| trace.id == target)
            .unwrap();
        assert_eq!(
            trace.style.value(DevtoolsStyleProperty::RectOpacity),
            Some(0.25)
        );
    });
}

mod foreground;

#[crate::macros::component(hierarchy:root {authored})]
struct OpacityChildren {
    #[child]
    #[opacity]
    root: DynChildren,
    #[child]
    authored: Rect,
}
#[crate::macros::component(hierarchy:root {authored})]
struct OpacitySlot {
    #[child]
    #[opacity]
    root: DynSlot,
    #[child]
    authored: Rect,
}
#[test]
fn dynamic_hosts_accept_group_opacity_without_an_extra_layout_root() {
    // Opacity is a presentation scope over the real host and both child ownership kinds.
    // Requiring an extra Rect wrapper changes layout and structural selectors.
    crate::testing::with_build_context(|ctx| {
        let mut children = OpacityChildren::build(ctx).unwrap();
        children.root.surface_mut().opacity(0.5);
        children.root.width(px(120.0)).height(px(80.0));
        children.authored.width(px(20.0)).height(px(20.0));
        let (dynamic, _) = children
            .root
            .handle()
            .push_with::<Rect, _>(|rect, _| {
                rect.width(px(30.0)).height(px(20.0));
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(children.as_mut(), ctx, (120.0, 80.0)).unwrap();
        assert_eq!(children.id(), children.root.surface().id());
        assert!(children.root.contains(dynamic));
        let ids = ctx.tree.children(children.id()).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], children.authored.id());
        let mut slot = OpacitySlot::build(ctx).unwrap();
        slot.root.surface_mut().opacity(0.5);
        slot.root.width(px(120.0)).height(px(80.0));
        slot.authored.width(px(20.0)).height(px(20.0));
        let (dynamic, _) = slot
            .root
            .handle()
            .set_with::<Rect, _>(|rect, _| {
                rect.width(px(30.0)).height(px(20.0));
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(slot.as_mut(), ctx, (120.0, 80.0)).unwrap();
        assert_eq!(slot.id(), slot.root.surface().id());
        assert_eq!(slot.root.child_id(), Some(dynamic));
        let ids = ctx.tree.children(slot.id()).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], slot.authored.id());
    });
}

mod alias_overflow;

mod static_range;

#[test]
fn positioned_children_share_the_zero_layer_with_an_ordered_decoration_boundary() {
    crate::testing::with_build_context(|context| {
        let mut host = DynChildren::build(context).unwrap();
        let mut by_authored_position = Vec::new();
        for (layer, positioned) in [(0, true), (0, false), (1, false), (-1, true), (0, true)] {
            let (id, _) = host
                .handle()
                .push_with::<Rect, _>(move |child, _| {
                    child.paint_layer(layer).positioned_paint(positioned);
                    Ok(())
                })
                .unwrap();
            by_authored_position.push(id);
        }
        run_before_layout(host.as_mut(), context).unwrap();
        let authored = host.child_ids().collect::<Vec<_>>();
        assert_eq!(authored, by_authored_position);
        let element = |index: usize| host.host.children[index].root_id();
        let expected = [
            (element(3), ChildPaintPhase::BeforeDecoration),
            (element(1), ChildPaintPhase::BeforeDecoration),
            (element(0), ChildPaintPhase::AfterDecoration),
            (element(4), ChildPaintPhase::AfterDecoration),
            (element(2), ChildPaintPhase::AfterDecoration),
        ];
        let mut visit = Vec::new();
        assert!(
            host.host
                .for_each_paint_child_mut(|child| {
                    visit.push((child.id(), ChildPaintPhase::for_order(child.paint_order())));
                    Recording::Continue(())
                })
                .is_continue()
        );
        assert_eq!(visit, expected);
        assert_eq!(host.child_ids().collect::<Vec<_>>(), authored);
    });
}
