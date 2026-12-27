use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::{BuildContext, SceneInfo, Widget};
use crate::{
    core::RenderCtx,
    elements::{DynChildren, DynMutationOutcome, Rect},
    errors::{AppError, TeardownErrors},
    hit_test::result::BoxHitTestResult,
    ids::ElementId,
    interaction::{mouse_handler::MouseButton, spatial_index::ClipRegion},
    layout::StyleExt,
    macros::component,
    scene::scene_ctx::SceneCtx,
};

const ANIMATIONS: u8 = 1;
const EVENTS: u8 = 2;
const WIDGET: u8 = 4;

thread_local! {
    static TEARDOWN_VISITS: RefCell<Vec<(&'static str, usize)>> = const { RefCell::new(Vec::new()) };
}

#[derive(macros::WidgetTrace)]
struct TeardownProbe<const INDEX: usize, const FAILURES: u8> {
    inner: Box<Rect>,
}

impl<const INDEX: usize, const FAILURES: u8> TeardownProbe<INDEX, FAILURES> {
    fn complete_phase(
        phase: &'static str,
        failure: u8,
        result: crate::errors::Result<()>,
    ) -> crate::errors::Result<()> {
        TEARDOWN_VISITS.with(|visits| visits.borrow_mut().push((phase, INDEX)));
        result?;
        if FAILURES & failure != 0 {
            Err(anyhow::anyhow!("{phase} teardown failed at probe {INDEX}").into())
        } else {
            Ok(())
        }
    }
}

impl<const INDEX: usize, const FAILURES: u8> StyleExt for TeardownProbe<INDEX, FAILURES> {
    fn style_mut(&mut self) -> &mut crate::layout::Style {
        self.inner.style_mut()
    }

    fn style(&self) -> &crate::layout::Style {
        self.inner.style()
    }
}

impl<const INDEX: usize, const FAILURES: u8> Widget for TeardownProbe<INDEX, FAILURES> {
    fn root(&self) -> &impl Widget {
        self.inner.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.inner.as_mut()
    }

    fn build(ctx: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        Ok(Box::new(Self {
            inner: Rect::build(ctx)?,
        }))
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.inner.before_compute_layout(ctx, parent_visible)
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.inner.after_compute_layout(ctx)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> crate::build::Recording {
        self.inner.render(ctx)
    }

    fn drop_widget(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        Self::complete_phase("widget", WIDGET, self.inner.drop_widget(ctx))
    }

    fn drop_events(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        Self::complete_phase("events", EVENTS, self.inner.drop_events(ctx))
    }

    fn drop_animations(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        Self::complete_phase("animations", ANIMATIONS, self.inner.drop_animations(ctx))
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.inner.contains_point(pos)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.inner.hit_test(result, pos, clip_region)
    }
}

#[derive(macros::WidgetTrace)]
struct ReconciledFailingTeardown {
    root: Box<Rect>,
    initial: Option<Box<Rect>>,
    added: Option<Box<Rect>>,
    observed_ids: Rc<RefCell<Vec<ElementId>>>,
    reconciled: bool,
}

impl Widget for ReconciledFailingTeardown {
    fn root(&self) -> &impl Widget {
        self.root.as_ref()
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        self.root.as_mut()
    }

    fn build(ctx: &mut BuildContext<'_>) -> crate::errors::Result<Box<Self>> {
        let root = Rect::build(ctx)?;
        let initial = Rect::build(ctx)?;
        ctx.add_child(root.id(), initial.id())?;
        Ok(Box::new(Self {
            root,
            initial: Some(initial),
            added: None,
            observed_ids: Rc::new(RefCell::new(Vec::new())),
            reconciled: false,
        }))
    }

    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        if !self.reconciled {
            let initial = self.initial.take().expect("initial child reconciles once");
            ctx.remove(initial.id())?;
            // Reproduce the renderer consuming the removal batch before dynamic retirement.
            ctx.tree.take_removed_nodes();
            let mut added = Rect::build(ctx)?;
            added.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
            ctx.add_child(self.root.id(), added.id())?;
            self.observed_ids
                .borrow_mut()
                .extend([self.root.id(), initial.id(), added.id()]);
            self.added = Some(added);
            self.reconciled = true;
        }
        let visible = self.root.before_compute_layout(ctx, parent_visible)?;
        if let Some(added) = &mut self.added {
            added.before_compute_layout(ctx, visible)?;
        }
        Ok(visible)
    }

    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.root.after_compute_layout(ctx)
    }

    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> crate::build::Recording {
        self.root.render(ctx)
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.root.contains_point(pos)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.root.hit_test(result, pos, clip_region)
    }

    fn drop_animations(&mut self, _ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        Ok(())
    }

    fn drop_events(&mut self, _ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        Ok(())
    }

    fn drop_widget(&mut self, _ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        Err(anyhow::anyhow!("reconciled concrete teardown failed").into())
    }
}

#[component(hierarchy: root { first middle last })]
struct FailureTotalTeardownTree {
    #[child]
    root: TeardownProbe<3, 0>,
    #[child]
    first: TeardownProbe<0, { ANIMATIONS | EVENTS | WIDGET }>,
    #[child]
    middle: TeardownProbe<1, 0>,
    #[child]
    last: TeardownProbe<2, { ANIMATIONS | EVENTS | WIDGET }>,
}

fn assert_aggregate(error: AppError, phase: &str) {
    let AppError::Other(error) = error else {
        panic!("two teardown failures must be returned as an aggregate");
    };
    let aggregate = error
        .downcast_ref::<TeardownErrors>()
        .expect("generated teardown aggregate");
    assert_eq!(aggregate.errors().len(), 2);
    assert!(
        aggregate.errors()[0]
            .to_string()
            .contains(&format!("{phase} teardown failed at probe 0"))
    );
    assert!(
        aggregate.errors()[1]
            .to_string()
            .contains(&format!("{phase} teardown failed at probe 2"))
    );
}

fn take_visits() -> Vec<(&'static str, usize)> {
    TEARDOWN_VISITS.with(|visits| std::mem::take(&mut *visits.borrow_mut()))
}

// Regression: generated teardown used `?` for each child, so one failing child left every later
// sibling and ancestor live. Recording each postorder result fixes the root cause for all phases.
#[test]
fn generated_teardown_visits_every_later_sibling_and_root_after_failure() {
    crate::testing::with_build_context(|ctx| {
        let mut tree = FailureTotalTeardownTree::build(ctx).unwrap();

        assert_aggregate(tree.drop_animations(ctx).unwrap_err(), "animations");
        assert_eq!(
            take_visits(),
            vec![
                ("animations", 0),
                ("animations", 1),
                ("animations", 2),
                ("animations", 3),
            ]
        );

        assert_aggregate(tree.drop_events(ctx).unwrap_err(), "events");
        assert_eq!(
            take_visits(),
            vec![("events", 0), ("events", 1), ("events", 2), ("events", 3)]
        );

        assert_aggregate(tree.drop_widget(ctx).unwrap_err(), "widget");
        assert_eq!(
            take_visits(),
            vec![("widget", 0), ("widget", 1), ("widget", 2), ("widget", 3)]
        );
        assert_eq!(
            ctx.tree.node_count(),
            0,
            "later siblings and the root must not leak layout nodes after an earlier failure"
        );
    });
}

// Regression: a committed dynamic clear used to risk returning from the first failed cleanup
// phase, which could strand the same child's later stores and every following heterogeneous child.
#[test]
fn dynamic_clear_is_failure_total_across_phases_and_later_children() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let handle = host.handle();
        let mut mount = handle.batch();
        mount
            .push::<TeardownProbe<0, { ANIMATIONS | EVENTS | WIDGET }>>()
            .unwrap();
        mount.push::<TeardownProbe<1, 0>>().unwrap();
        let mounted = handle.submit(mount).unwrap();
        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        let mounted_outcome = mounted.outcome();
        assert!(
            matches!(
                mounted_outcome,
                DynMutationOutcome::Committed {
                    ref cleanup_errors,
                    ..
                } if cleanup_errors.is_empty()
            ),
            "unexpected mount outcome: {mounted_outcome:?}"
        );

        let cleared = handle.clear().unwrap();
        // Frame attempts clear the wake bit before entering layout. A structural commit must
        // restore it so cleanup failure cannot strand the already-published empty topology.
        ctx.redraw_signal.set(false);
        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        let routed_error = ctx.finish_dynamic_mutation_phase().unwrap_err();
        assert!(ctx.redraw_signal.get());
        assert!(
            routed_error
                .to_string()
                .contains("animations teardown failed at probe 0")
        );
        assert!(
            routed_error
                .to_string()
                .contains("widget teardown failed at probe 0")
        );
        let DynMutationOutcome::Committed { cleanup_errors, .. } = cleared.outcome() else {
            panic!("dynamic clear must commit even when post-commit retirement reports errors");
        };

        assert_eq!(
            cleanup_errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            vec![
                "animations teardown failed at probe 0",
                "events teardown failed at probe 0",
                "widget teardown failed at probe 0",
            ]
        );
        assert_eq!(
            take_visits(),
            vec![
                ("animations", 0),
                ("events", 0),
                ("widget", 0),
                ("animations", 1),
                ("events", 1),
                ("widget", 1),
            ]
        );
        assert!(host.is_empty());
        assert_eq!(ctx.tree.node_count(), 1);

        let (next_id, next_ticket) = handle.push::<TeardownProbe<2, 0>>().unwrap();
        ctx.redraw_signal.set(false);
        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        assert!(ctx.redraw_signal.get());
        assert!(host.contains(next_id));
        assert!(matches!(
            next_ticket.outcome(),
            DynMutationOutcome::Committed {
                ref cleanup_errors,
                ..
            } if cleanup_errors.is_empty()
        ));

        Widget::drop_animations(host.as_mut(), ctx).unwrap();
        Widget::drop_events(host.as_mut(), ctx).unwrap();
        Widget::drop_widget(host.as_mut(), ctx).unwrap();
        assert_eq!(ctx.tree.node_count(), 0);
    });
}

// Regression: the original candidate allocation list becomes stale when a mounted widget removes
// an initial descendant and later adds another. Dynamic retirement snapshots the current topology
// before fallible concrete teardown, unions original-only IDs, then safely cleans child-to-parent.
#[test]
fn dynamic_clear_retires_reconciled_subtree_after_original_node_was_fully_consumed() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let handle = host.handle();
        let observed_ids = Rc::new(RefCell::new(Vec::new()));
        let capture = Rc::clone(&observed_ids);
        handle
            .push_with::<ReconciledFailingTeardown, _>(move |widget, _| {
                widget.observed_ids = capture;
                Ok(())
            })
            .unwrap();

        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        let ids = observed_ids.borrow().clone();
        assert_eq!(ids.len(), 3);
        assert!(ctx.tree.has_node(ids[0]));
        assert!(!ctx.tree.has_node(ids[1]));
        assert!(ctx.tree.has_node(ids[2]));
        assert!(ctx.event_hooks.on_clicked.contains_key(&ids[2]));

        let cleared = handle.clear().unwrap();
        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        let error = ctx.finish_dynamic_mutation_phase().unwrap_err();

        assert!(
            error
                .to_string()
                .contains("reconciled concrete teardown failed")
        );
        assert!(matches!(
            cleared.outcome(),
            DynMutationOutcome::Committed { ref cleanup_errors, .. }
                if cleanup_errors.len() == 1
                    && cleanup_errors[0]
                        .to_string()
                        .contains("reconciled concrete teardown failed")
        ));
        assert!(ids.iter().all(|&id| !ctx.tree.has_node(id)));
        assert!(!ctx.event_hooks.on_clicked.contains_key(&ids[2]));
        assert_eq!(ctx.tree.node_count(), 1);
        assert!(host.is_empty());
    });
}

// Regression: setup failure used to discard the just-built widget while rejecting its batch.
// Keeping every built candidate until failure-total retirement prevents layout and event leaks,
// while candidate authorization keeps the previously committed topology and stores untouched.
#[test]
fn rejected_late_candidate_setup_retires_every_built_widget_and_preserves_committed_state() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let handle = host.handle();
        let committed_element = Rc::new(Cell::new(None));
        let capture = Rc::clone(&committed_element);
        let (committed_child, committed_ticket) = handle
            .push_with::<Rect, _>(move |widget, ctx| {
                capture.set(Some(Widget::id(widget.as_ref())));
                widget.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        assert!(matches!(
            committed_ticket.outcome(),
            DynMutationOutcome::Committed { .. }
        ));
        let committed_element = committed_element.get().unwrap();
        let committed_nodes = ctx.tree.node_count();
        assert!(ctx.event_hooks.on_clicked.contains_key(&committed_element));

        let prepared_element = Rc::new(Cell::new(None));
        let failed_element = Rc::new(Cell::new(None));
        let mut batch = handle.batch();
        let prepared_capture = Rc::clone(&prepared_element);
        let prepared_id = batch
            .push_with::<TeardownProbe<0, 0>, _>(move |widget, ctx| {
                prepared_capture.set(Some(Widget::id(widget.as_ref())));
                widget.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        let failed_capture = Rc::clone(&failed_element);
        let failed_id = batch
            .push_with::<TeardownProbe<1, 0>, _>(move |widget, ctx| {
                failed_capture.set(Some(Widget::id(widget.as_ref())));
                widget.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
                Err(anyhow::anyhow!("late candidate setup failed").into())
            })
            .unwrap();
        let rejected = handle.submit(batch).unwrap();

        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        let error = ctx.finish_dynamic_mutation_phase().unwrap_err();

        assert!(error.to_string().contains("late candidate setup failed"));
        assert!(matches!(
            rejected.outcome(),
            DynMutationOutcome::Rejected { ref error }
                if error.to_string().contains("late candidate setup failed")
        ));
        assert_eq!(
            take_visits(),
            vec![
                ("animations", 0),
                ("events", 0),
                ("widget", 0),
                ("animations", 1),
                ("events", 1),
                ("widget", 1),
            ]
        );
        assert_eq!(host.child_ids().collect::<Vec<_>>(), vec![committed_child]);
        assert_eq!(ctx.tree.node_count(), committed_nodes);
        assert!(ctx.event_hooks.on_clicked.contains_key(&committed_element));
        assert!(
            !ctx.event_hooks
                .on_clicked
                .contains_key(&prepared_element.get().unwrap())
        );
        assert!(
            !ctx.event_hooks
                .on_clicked
                .contains_key(&failed_element.get().unwrap())
        );
        assert!(handle.remove(prepared_id).is_err());
        assert!(handle.remove(failed_id).is_err());

        Widget::drop_animations(host.as_mut(), ctx).unwrap();
        Widget::drop_events(host.as_mut(), ctx).unwrap();
        Widget::drop_widget(host.as_mut(), ctx).unwrap();
        assert_eq!(ctx.tree.node_count(), 0);
    });
}

// Regression: structural validation can fail after earlier insert factories have completed. The
// candidate transaction must retire those widgets before rollback, without changing the old host.
#[test]
fn rejected_late_structural_operation_retires_prepared_widget_without_layout_leak() {
    crate::testing::with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        let handle = host.handle();
        let (committed_id, _) = handle.push::<Rect>().unwrap();
        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        ctx.finish_dynamic_mutation_phase().unwrap();
        let committed_nodes = ctx.tree.node_count();

        let prepared_element = Rc::new(Cell::new(None));
        let prepared_capture = Rc::clone(&prepared_element);
        let mut batch = handle.batch();
        let prepared_id = batch
            .push_with::<TeardownProbe<0, 0>, _>(move |widget, ctx| {
                prepared_capture.set(Some(Widget::id(widget.as_ref())));
                widget.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        batch.move_child(committed_id, usize::MAX).unwrap();
        let rejected = handle.submit(batch).unwrap();

        ctx.begin_dynamic_mutation_phase().unwrap();
        Widget::before_compute_layout(host.as_mut(), ctx, true).unwrap();
        let error = ctx.finish_dynamic_mutation_phase().unwrap_err();

        assert!(error.to_string().contains("move index is out of bounds"));
        assert!(matches!(
            rejected.outcome(),
            DynMutationOutcome::Rejected { ref error }
                if error.to_string().contains("move index is out of bounds")
        ));
        assert_eq!(
            take_visits(),
            vec![("animations", 0), ("events", 0), ("widget", 0)]
        );
        assert_eq!(host.child_ids().collect::<Vec<_>>(), vec![committed_id]);
        assert_eq!(ctx.tree.node_count(), committed_nodes);
        assert!(
            !ctx.event_hooks
                .on_clicked
                .contains_key(&prepared_element.get().unwrap())
        );
        assert!(handle.remove(prepared_id).is_err());

        Widget::drop_animations(host.as_mut(), ctx).unwrap();
        Widget::drop_events(host.as_mut(), ctx).unwrap();
        Widget::drop_widget(host.as_mut(), ctx).unwrap();
        assert_eq!(ctx.tree.node_count(), 0);
    });
}
