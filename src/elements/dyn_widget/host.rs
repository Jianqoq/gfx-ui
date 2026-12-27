use super::*;
use super::{adapter::ErasedWidget, mutation::*, order_plan::OrderPlan};
use crate::{
    text::TextGlyphFill,
    text_sys::glyph_fill::PlacedGlyphFill,
    utils::{flags::flag::Flag, state::handle_arg},
    var::{VarArg, Variable},
};

const DYN_HOST_CLIP_SLOT: u32 = 4;

pub(super) struct MountedChild {
    pub(super) id: DynChildId,
    pub(super) widget: Box<dyn ErasedWidget>,
    element_ids: Vec<ElementId>,
}

struct CandidateBuildFailure {
    error: crate::errors::AppError,
    child: Option<MountedChild>,
}

fn retain_failed_candidate(
    result: std::result::Result<MountedChild, CandidateBuildFailure>,
    prepared: &mut Vec<MountedChild>,
) -> Result<MountedChild> {
    match result {
        Ok(child) => Ok(child),
        Err(failure) => {
            if let Some(child) = failure.child {
                prepared.push(child);
            }
            Err(failure.error)
        }
    }
}

fn merge_app_errors(
    first: crate::errors::AppError,
    second: crate::errors::AppError,
) -> crate::errors::AppError {
    let mut errors = TeardownErrors::default();
    errors.record_error(first);
    errors.record_error(second);
    errors.finish().unwrap_err()
}

impl MountedChild {
    pub(super) fn root_id(&self) -> ElementId {
        self.widget.id()
    }
}

struct GlyphFillBinding {
    source: Variable<Option<TextGlyphFill>>,
    previous: Option<Option<PlacedGlyphFill>>,
}

pub(super) struct DynHostCore {
    pub(super) root: Box<Rect>,
    pub(super) state: Rc<RefCell<QueueState>>,
    pub(super) children: Vec<MountedChild>,
    pub(super) portal_indices: Vec<usize>,
    interaction_transform: Option<StateCell<Affine>>,
    pub(super) foreground: Option<super::presentation::ForegroundChild>,
    pub(super) foreground_scope: Option<Rc<[ElementId]>>,
    pub(super) order_revision: u64,
    pub(super) paint_layers: super::presentation::LayerOrder,
    pub(super) order_snapshot: Option<super::DynChildOrder>,
    pub(super) mounted_children_visible: bool,
    group_opacity: bool,
    opacity_depth: usize,
    presentation_depth: usize,
    glyph_fill: Option<Box<GlyphFillBinding>>,
}

impl DynHostCore {
    pub(super) fn build(context: &mut BuildContext<'_>, kind: HostKind) -> Result<Self> {
        let root = Rect::build(context)?;
        let state = Rc::new(RefCell::new(QueueState {
            host: next_host_token().map_err(anyhow::Error::new)?,
            kind,
            allocator: IdAllocator::default(),
            queued: VecDeque::new(),
            redraw_signal: Rc::downgrade(context.redraw_signal),
            mutation_epoch: context.dynamic_mutation_clock(),
            pending_mutations: context.dynamic_mutation_pending_counter(),
            submission_generation: context.dynamic_mutation_submission_generation(),
            alive: true,
        }));
        Ok(Self {
            root,
            state,
            children: Vec::new(),
            portal_indices: Vec::new(),
            interaction_transform: None,
            foreground: None,
            foreground_scope: None,
            order_revision: 0,
            paint_layers: Default::default(),
            order_snapshot: None,
            mounted_children_visible: true,
            group_opacity: false,
            opacity_depth: 0,
            presentation_depth: 0,
            glyph_fill: None,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.children.len()
    }

    pub(super) fn contains(&self, id: DynChildId) -> bool {
        self.children.iter().any(|child| child.id == id)
    }

    pub(super) fn child_ids(&self) -> impl Iterator<Item = DynChildId> + '_ {
        self.children.iter().map(|child| child.id)
    }

    pub(super) fn set_clip_children(&mut self, clip_children: bool) {
        self.root.clip_children(clip_children);
    }
    pub(super) fn set_group_opacity(&mut self, enabled: bool) {
        if self.group_opacity != enabled {
            self.group_opacity = enabled;
            self.request_redraw();
        }
    }

    pub(super) fn set_text_glyph_fill<'a>(
        &mut self,
        source: impl Into<VarArg<'a, Option<TextGlyphFill>>>,
    ) {
        let base = self.root.get_base();
        let binding = self.glyph_fill.get_or_insert_with(|| {
            Box::new(GlyphFillBinding {
                source: None.into(),
                previous: None,
            })
        });
        handle_arg(
            Widget::id(self.root.as_ref()),
            &mut binding.source,
            base.get_dirty(),
            base.get_redraw_signal(),
            Flag::EMPTY,
            source,
        );
    }

    pub(super) fn begin_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> Result<bool> {
        if !self.root.begin_subtree_presentation(ctx)? {
            return Ok(false);
        }
        match self.begin_host_presentation(ctx) {
            Ok(true) => Ok(true),
            Ok(false) => {
                self.root.end_subtree_presentation(ctx)?;
                Ok(false)
            }
            Err(error) => {
                let mut errors = crate::errors::TeardownErrors::default();
                errors.record_error(error);
                errors.record(self.root.end_subtree_presentation(ctx));
                errors.finish().map(|()| false)
            }
        }
    }

    fn begin_host_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> Result<bool> {
        if !self.group_opacity && self.glyph_fill.is_none() {
            return Ok(true);
        }
        if self.presentation_depth == 0 {
            let fill = if let Some(binding) = &self.glyph_fill
                && let Some(fill) = binding.source.get().as_ref()
            {
                let base = self.root.get_base();
                Some(PlacedGlyphFill {
                    fill: fill.clone(),
                    to_window: base
                        .paint_transform_in_scope(Widget::id(self.root.as_ref()), ctx)?,
                })
            } else {
                None
            };
            if self.group_opacity && !self.begin_opacity(ctx)? {
                return Ok(false);
            }
            if let Some(fill) = fill {
                self.glyph_fill.as_mut().unwrap().previous =
                    Some(ctx.text_glyph_fill.replace(fill));
            }
        }
        self.presentation_depth += 1;
        Ok(true)
    }

    pub(super) fn end_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> Result<()> {
        let mut errors = crate::errors::TeardownErrors::default();
        errors.record(self.end_host_presentation(ctx));
        errors.record(self.root.end_subtree_presentation(ctx));
        errors.finish()
    }

    fn end_host_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> Result<()> {
        if self.presentation_depth == 0 {
            return Ok(());
        }
        self.presentation_depth -= 1;
        if self.presentation_depth == 0 {
            if let Some(binding) = &mut self.glyph_fill
                && let Some(previous) = binding.previous.take()
            {
                ctx.text_glyph_fill = previous;
            }
            if self.group_opacity {
                self.end_opacity(ctx)?;
            }
        }
        Ok(())
    }

    pub(super) fn begin_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> Result<bool> {
        if self.opacity_depth == 0 && !self.root.begin_opacity(ctx)? {
            return Ok(false);
        }
        // A generated alias can enter the same host through intrinsic and explicit scopes.
        // The same surface property must composite only once at the outermost entry.
        self.opacity_depth = self
            .opacity_depth
            .checked_add(1)
            .expect("opacity scope depth exhausted");
        Ok(true)
    }

    pub(super) fn end_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> Result<()> {
        self.opacity_depth -= 1;
        if self.opacity_depth == 0 {
            self.root.end_opacity(ctx)?;
        }
        Ok(())
    }

    fn request_redraw(&self) {
        if let Some(redraw) = self.state.borrow().redraw_signal.upgrade() {
            redraw.set(true);
        }
    }

    pub(super) fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.interaction_transform = Some(transform.clone());
        Widget::bind_interaction_transform(self.root.as_mut(), transform);
        for child in &mut self.children {
            child.widget.bind_interaction_transform(transform);
        }
    }

    pub(super) fn before_compute_layout(
        &mut self,
        context: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> Result<bool> {
        self.drain_mutations(context);
        let visible = Widget::before_compute_layout(self.root.as_mut(), context, parent_visible)?;
        let mounted_children_visible = visible && self.mounted_children_visible;
        for child in &mut self.children {
            child
                .widget
                .before_compute_layout(context, mounted_children_visible)?;
        }
        Ok(visible)
    }

    fn drain_mutations(&mut self, context: &mut BuildContext<'_>) {
        let snapshot = context.dynamic_mutation_epoch();
        let batches = {
            let mut state = self.state.borrow_mut();
            let mut batches = Vec::new();
            while state
                .queued
                .front()
                .is_some_and(|batch| batch.submitted_epoch < snapshot)
            {
                batches.push(state.queued.pop_front().unwrap());
            }
            state.retire_pending_batches(batches.len());
            batches
        };
        let mut routed_errors = Vec::new();
        for batch in batches {
            routed_errors.extend(self.apply_batch(context, batch));
        }
        for error in routed_errors {
            context.report_dynamic_mutation_error(error);
        }
    }

    fn apply_batch(
        &mut self,
        context: &mut BuildContext<'_>,
        mut batch: QueuedBatch,
    ) -> Vec<crate::errors::AppError> {
        // Snapshot before factories run. A component may append static children after this
        // host's contiguous managed range; those retain their independent static ownership.
        let old_roots = match context.tree.children(Widget::id(self.root.as_ref())) {
            Ok(roots) => roots,
            Err(error) => {
                return self.reject_without_transaction(
                    batch,
                    DynMutationPhase::Prepare,
                    error.into(),
                );
            }
        };
        let dynamic_range =
            self.children
                .first()
                .map_or(Some(old_roots.len()..old_roots.len()), |first| {
                    let start = old_roots.iter().position(|id| *id == first.root_id())?;
                    let end = start.checked_add(self.children.len())?;
                    old_roots
                        .get(start..end)?
                        .iter()
                        .copied()
                        .eq(self.children.iter().map(MountedChild::root_id))
                        .then_some(start..end)
                });
        let Some(dynamic_range) = dynamic_range else {
            return self.reject_without_transaction(
                batch,
                DynMutationPhase::Prepare,
                anyhow::anyhow!("dynamic host layout range differs from its committed children")
                    .into(),
            );
        };
        let transaction = match context.begin_candidate_transaction() {
            Ok(transaction) => transaction,
            Err(error) => {
                return self.reject_without_transaction(
                    batch,
                    DynMutationPhase::Prepare,
                    error.into(),
                );
            }
        };
        let mut final_order = match OrderPlan::from_ids(self.child_ids()) {
            Ok(order) => order,
            Err(error) => {
                return self.reject_prepared(
                    context,
                    transaction,
                    batch,
                    Vec::new(),
                    DynMutationPhase::Prepare,
                    error,
                );
            }
        };
        let mut tab_order = context
            .tree
            .tab_order_edit(Widget::id(self.root.as_ref()), &old_roots);
        let offset = dynamic_range.start;
        let mut prepared = Vec::<MountedChild>::new();
        let operations = std::mem::take(&mut batch.ops);
        let prepare_result = (|| -> Result<()> {
            for operation in operations {
                match operation {
                    MutationOp::Insert { index, id, factory } => {
                        let index = index.unwrap_or(final_order.len());
                        if index > final_order.len() {
                            return Err(anyhow::anyhow!(
                                "dynamic insertion index is out of bounds"
                            )
                            .into());
                        }
                        let candidate = self.build_candidate(context, transaction, id, factory);
                        let child = retain_failed_candidate(candidate, &mut prepared)?;
                        final_order.insert(index, id)?;
                        if let Some(edit) = &mut tab_order {
                            edit.insert(offset + index);
                        }
                        prepared.push(child);
                    }
                    MutationOp::Move { id, index } => {
                        let previous = final_order.move_child(id, index)?;
                        if previous != index
                            && let Some(edit) = &mut tab_order
                        {
                            edit.remove(offset + previous, 1);
                            edit.insert(offset + index);
                        }
                    }
                    MutationOp::Replace { old, new, factory } => {
                        if !final_order.contains(old) {
                            return Err(
                                anyhow::anyhow!("dynamic replace target is not mounted").into()
                            );
                        }
                        let candidate = self.build_candidate(context, transaction, new, factory);
                        let child = retain_failed_candidate(candidate, &mut prepared)?;
                        if let Some(edit) = &mut tab_order {
                            let index = offset + final_order.index(old)?;
                            edit.remove(index, 1);
                            edit.insert(index);
                        }
                        final_order.replace(old, new)?;
                        prepared.push(child);
                    }
                    MutationOp::Remove(id) => {
                        let index = final_order.remove(id)?;
                        if let Some(edit) = &mut tab_order {
                            edit.remove(offset + index, 1);
                        }
                    }
                    MutationOp::Clear => {
                        if let Some(edit) = &mut tab_order {
                            edit.remove(offset, final_order.len());
                        }
                        final_order.clear();
                    }
                    MutationOp::Set { id, factory } => {
                        let candidate = self.build_candidate(context, transaction, id, factory);
                        let child = retain_failed_candidate(candidate, &mut prepared)?;
                        if let Some(edit) = &mut tab_order {
                            edit.remove(offset, final_order.len());
                            edit.insert(offset);
                        }
                        final_order.clear();
                        final_order.insert(0, id)?;
                        prepared.push(child);
                    }
                }
            }
            if self.state.borrow().kind == HostKind::Slot && final_order.len() > 1 {
                return Err(anyhow::anyhow!("DynSlot may own at most one child").into());
            }
            Ok(())
        })();

        if let Err(error) = prepare_result {
            return self.reject_prepared(
                context,
                transaction,
                batch,
                prepared,
                DynMutationPhase::Prepare,
                error,
            );
        }
        let final_ids = final_order.into_ids();

        let old_indices = self
            .children
            .iter()
            .enumerate()
            .map(|(index, child)| (child.id, index))
            .collect::<FxHashMap<_, _>>();
        let prepared_indices = prepared
            .iter()
            .enumerate()
            .map(|(index, child)| (child.id, index))
            .collect::<FxHashMap<_, _>>();
        let final_roots = old_roots[..dynamic_range.start]
            .iter()
            .copied()
            .chain(final_ids.iter().map(|id| {
                if let Some(index) = prepared_indices.get(id) {
                    prepared[*index].root_id()
                } else {
                    self.children[old_indices[id]].root_id()
                }
            }))
            .chain(old_roots[dynamic_range.end..].iter().copied())
            .collect::<Vec<_>>();
        if let Err(error) = context.commit_candidate_children(
            transaction,
            Widget::id(self.root.as_ref()),
            &old_roots,
            &final_roots,
        ) {
            return self.reject_prepared(
                context,
                transaction,
                batch,
                prepared,
                DynMutationPhase::Commit,
                error.into(),
            );
        }

        if let Some(edit) = tab_order {
            edit.publish();
        }
        let mut old = std::mem::take(&mut self.children)
            .into_iter()
            .map(Some)
            .collect::<Vec<_>>();
        let mut new = prepared.into_iter().map(Some).collect::<Vec<_>>();
        let mut committed = Vec::with_capacity(final_ids.len());
        for id in final_ids {
            if let Some(index) = prepared_indices.get(&id) {
                committed.push(
                    new[*index]
                        .take()
                        .expect("prepared dynamic child must exist"),
                );
            } else {
                committed.push(
                    old[old_indices[&id]]
                        .take()
                        .expect("mounted dynamic child must exist"),
                );
            }
        }
        let retired = old.into_iter().flatten().collect::<Vec<_>>();
        self.children = committed;
        self.order_revision = self.order_revision.wrapping_add(1);
        self.rebuild_portal_indices();

        {
            let mut state = self.state.borrow_mut();
            let host = state.host;
            for &id in &batch.reservations {
                state.allocator.mark_live(id, host);
            }
            for child in &retired {
                state.allocator.invalidate(child.id, host);
            }
        }
        if let Some(order) = &self.order_snapshot {
            order.publish(self.children.iter().map(|child| child.id));
        }
        // The attempt that entered the safe phase may already have cleared its wake bit. Keep the
        // newly committed topology renderable even if post-commit cleanup aborts this frame.
        self.request_redraw();

        let mut routed_errors = Vec::new();
        for child in retired {
            routed_errors.extend(retire_child(child, context));
        }
        let cleanup_errors = routed_errors
            .iter()
            .map(|error| DynMutationError::from_app_error(DynMutationPhase::Cleanup, error))
            .collect::<Vec<_>>();
        let outcome = DynMutationOutcome::Committed {
            live_ids: batch.reservations,
            cleanup_errors,
        };
        batch.ticket.complete(outcome);
        routed_errors
    }

    fn build_candidate(
        &self,
        context: &mut BuildContext<'_>,
        transaction: crate::elements::build::BuildCandidateTransaction,
        id: DynChildId,
        factory: DynFactory,
    ) -> std::result::Result<MountedChild, CandidateBuildFailure> {
        let before =
            context
                .candidate_node_count(transaction)
                .map_err(|error| CandidateBuildFailure {
                    error: error.into(),
                    child: None,
                })?;
        let factory_result = factory(context);
        let element_ids_result = context
            .candidate_nodes_since(transaction, before)
            .map_err(crate::errors::AppError::from);
        let (widget, setup_error) = match factory_result {
            Ok(widget) => (widget, None),
            Err(DynFactoryError::Build(error)) => {
                return Err(CandidateBuildFailure {
                    error: match element_ids_result {
                        Ok(_) => error,
                        Err(nodes_error) => merge_app_errors(error, nodes_error),
                    },
                    child: None,
                });
            }
            Err(DynFactoryError::Setup { error, widget }) => (widget, Some(error)),
        };
        let element_ids = match element_ids_result {
            Ok(element_ids) => element_ids,
            Err(error) => {
                return Err(CandidateBuildFailure {
                    error: match setup_error {
                        Some(setup_error) => merge_app_errors(setup_error, error),
                        None => error,
                    },
                    child: Some(MountedChild {
                        id,
                        widget,
                        element_ids: Vec::new(),
                    }),
                });
            }
        };
        let child = MountedChild {
            id,
            widget,
            element_ids,
        };
        if let Some(error) = setup_error {
            return Err(CandidateBuildFailure {
                error,
                child: Some(child),
            });
        }
        let mut child = child;
        if !child.element_ids.contains(&child.widget.id()) {
            return Err(CandidateBuildFailure {
                error: anyhow::anyhow!(
                    "dynamic widget root was not allocated by its candidate factory"
                )
                .into(),
                child: Some(child),
            });
        }
        if let Some(transform) = &self.interaction_transform {
            child.widget.bind_interaction_transform(transform);
        }
        Ok(child)
    }

    fn reject_without_transaction(
        &self,
        batch: QueuedBatch,
        phase: DynMutationPhase,
        error: crate::errors::AppError,
    ) -> Vec<crate::errors::AppError> {
        let ticket_error = DynMutationError::from_app_error(phase, &error);
        {
            let mut state = self.state.borrow_mut();
            let host = state.host;
            for &id in &batch.reservations {
                state.allocator.invalidate(id, host);
            }
        }
        batch.ticket.complete(DynMutationOutcome::Rejected {
            error: ticket_error,
        });
        vec![error]
    }

    fn reject_prepared(
        &self,
        context: &mut BuildContext<'_>,
        transaction: crate::elements::build::BuildCandidateTransaction,
        batch: QueuedBatch,
        prepared: Vec<MountedChild>,
        phase: DynMutationPhase,
        error: crate::errors::AppError,
    ) -> Vec<crate::errors::AppError> {
        let ticket_error = DynMutationError::from_app_error(phase, &error);
        let mut routed_errors = vec![error];
        for child in prepared {
            routed_errors.extend(retire_child(child, context));
        }
        if let Err(rollback_error) = context.rollback_candidate_transaction(transaction) {
            routed_errors.push(rollback_error.into());
        }
        {
            let mut state = self.state.borrow_mut();
            let host = state.host;
            for &id in &batch.reservations {
                state.allocator.invalidate(id, host);
            }
        }
        batch.ticket.complete(DynMutationOutcome::Rejected {
            error: ticket_error,
        });
        routed_errors
    }

    fn rebuild_portal_indices(&mut self) {
        self.portal_indices.clear();
        self.portal_indices.extend(
            self.children
                .iter()
                .enumerate()
                .filter_map(|(index, child)| child.widget.portal_capable().then_some(index)),
        );
    }

    pub(super) fn after_compute_layout(&mut self, context: &mut SceneCtx<'_>) -> Result<SceneInfo> {
        let info = Widget::after_compute_layout(self.root.as_mut(), context)?;
        let clip = if !self.children.is_empty() && self.root.get_base().clips_children() {
            Some(self.children_clip_region()?)
        } else {
            None
        };
        let mut children_context = context.child_ctx((info.x, info.y));
        children_context.inherit_overflow_mask(self.root.get_base());
        children_context.with_child_clip(clip.as_ref(), |context| -> Result<()> {
            for child in &mut self.children {
                child.widget.after_compute_layout(
                    &mut context.layout_child_ctx(child.widget.id(), (info.x, info.y)),
                )?;
            }
            Ok(())
        })?;
        Ok(info)
    }

    fn children_clip_region(&self) -> Result<ClipRegion> {
        self.root.get_clip_region()
    }
    fn foreground_index(&self) -> Option<usize> {
        let id = self.foreground.as_ref()?.single()?;
        self.children.iter().position(|child| child.id == id)
    }

    pub(super) fn for_each_paint_child_mut(
        &mut self,
        mut visit: impl FnMut(&mut dyn ErasedWidget) -> Recording,
    ) -> Recording {
        // No allocation/sorting or additional child lookup on the default path. Promotion never
        // mutates the structural vector, so focus cannot trigger layout, remounts or Tab reordering.
        if let Some(indices) = self
            .foreground
            .as_ref()
            .and_then(|f| f.indices(&self.children, self.order_revision))
        {
            for &index in indices.iter() {
                visit(self.children[index].widget.as_mut())?;
            }
        } else if let Some(front) = self.foreground_index() {
            for (index, child) in self.children.iter_mut().enumerate() {
                if index != front {
                    visit(child.widget.as_mut())?;
                }
            }
            visit(self.children[front].widget.as_mut())?;
        } else if let Some(indices) = self
            .paint_layers
            .indices(&self.children, self.order_revision)
        {
            for &index in indices.iter() {
                visit(self.children[index].widget.as_mut())?;
            }
        } else {
            for child in &mut self.children {
                visit(child.widget.as_mut())?;
            }
        }
        Recording::Continue(())
    }
    fn render_children(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        self.for_each_paint_child_mut(|child| child.render(context))
    }

    pub(super) fn render_paint_phase(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        phase: ChildPaintPhase,
    ) -> Recording {
        // Explicit opacity, a shared glyph fill and promotion own atomic presentation scopes.
        // Render the whole subtree in its own phase when it can't be split around an ancestor.
        if self.group_opacity
            || self.glyph_fill.is_some()
            || self.foreground.is_some()
            || self.foreground_scope.is_some()
            || self.root.get_base().needs_subtree_opacity_group()
        {
            let owner_phase = ChildPaintPhase::for_order(self.root.get_base().paint_order());
            return if phase == owner_phase {
                self.render(ctx)
            } else {
                Recording::Continue(())
            };
        }
        if phase == ChildPaintPhase::BeforeDecoration {
            ctx.render_widget(self.root.as_mut())?;
        }
        if self.children.is_empty() {
            return Recording::Continue(());
        }
        self.with_child_clip(ctx, phase.clip_slot(), |host, ctx| {
            host.for_each_paint_child_mut(|child| {
                if ChildPaintPhase::for_order(child.paint_order()) == phase {
                    child.render(ctx)
                } else {
                    Recording::Continue(())
                }
            })
        })
    }

    pub(super) fn with_child_clip(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        slot: u32,
        draw: impl FnOnce(&mut Self, &mut RenderCtx<'_>) -> Recording,
    ) -> Recording {
        if !self.root.get_base().clips_children() {
            return draw(self, ctx);
        }
        if !self.root.begin_clip_at_slot(ctx, slot).recording()? {
            return Recording::Continue(());
        }
        draw(self, ctx).finish_scope(|| self.root.end_clip_at_slot(ctx, slot))
    }

    pub(super) fn render(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        if self.presentation_depth != 0
            || !self.group_opacity
                && self.glyph_fill.is_none()
                && !self.root.get_base().has_bound_subtree_opacity()
        {
            return self.render_body(context);
        }
        // Direct rendering (window roots and dynamic children) has no generated outer scope.
        if !self.begin_presentation(context).recording()? {
            return Recording::Continue(());
        }
        context
            .with_isolated_foreground(Widget::id(self.root.as_ref()), false, |ctx| {
                self.render_body(ctx)
            })
            .finish_scope(|| self.end_presentation(context))
    }

    fn render_body(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        context.render_widget(self.root.as_mut())?;
        if self.children.is_empty() {
            if let Some(targets) = &mut self.foreground_scope
                && !targets.is_empty()
            {
                *targets = Rc::from([]);
            }
            return Recording::Continue(());
        }
        self.with_child_clip(context, DYN_HOST_CLIP_SLOT, |host, ctx| {
            if host.foreground_scope.is_none() {
                if host.root.get_base().clips_children() {
                    return ctx.with_foreground_boundary(
                        crate::core::foreground::ForegroundBoundary::OwnedClip(Widget::id(
                            host.root.as_ref(),
                        )),
                        |ctx| host.render_children(ctx),
                    );
                }
                return host.render_children(ctx);
            }
            let targets = ctx.with_foreground_scope(|ctx| host.render_children(ctx))?;
            let previous = host.foreground_scope.as_mut().expect("foreground scope");
            if previous.as_ref() != targets {
                *previous = Rc::from(targets);
            }
            Recording::Continue(())
        })
    }

    pub(super) fn render_portals(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        if !self.root.is_visible() {
            return Recording::Continue(());
        }
        self.for_each_portal_child_mut(|child| child.render_portals(context))
    }

    pub(super) fn for_each_portal_child_mut(
        &mut self,
        mut visit: impl FnMut(&mut dyn ErasedWidget) -> Recording,
    ) -> Recording {
        for &index in &self.portal_indices {
            visit(self.children[index].widget.as_mut())?;
        }
        Recording::Continue(())
    }

    pub(super) fn render_drag_preview(
        &mut self,
        context: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording<bool> {
        if Widget::id(self.root.as_ref()) == source {
            self.render(context)?;
            self.render_portals(context)?;
            return Recording::Continue(true);
        }
        for child in &mut self.children {
            if child.widget.render_drag_preview(context, source)? {
                return Recording::Continue(true);
            }
        }
        Recording::Continue(false)
    }

    pub(super) fn render_drag_preview_companions(
        &mut self,
        context: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording {
        for child in &mut self.children {
            child
                .widget
                .render_drag_preview_companions(context, source)?;
        }
        Recording::Continue(())
    }

    pub(super) fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> Result<bool> {
        if let Some(targets) = &self.foreground_scope
            && result.with_foreground_targets(targets, |result| {
                self.hit_test_children(result, pos, clip_region)
            })?
        {
            return Ok(true);
        }
        if self.root.get_base().clips_children() {
            result.with_foreground_boundary(
                crate::core::foreground::ForegroundBoundary::OwnedClip(Widget::id(
                    self.root.as_ref(),
                )),
                |result| self.hit_test_children(result, pos, clip_region),
            )
        } else {
            self.hit_test_children(result, pos, clip_region)
        }
    }

    fn hit_test_children(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> Result<bool> {
        result.with_pointer_events(self.root.pointer_events(), |result| {
            if !self.root.can_hit_test(result) {
                return Ok(false);
            }
            if self.root.get_base().clips_children() {
                let (width, height) = self.root.get_base().get_size();
                crate::elements::geometry::validate_size((width, height))?;
                if width == 0.0
                    || height == 0.0
                    || clip_region.is_some_and(|clip| !clip.region.contains_point(pos.0, pos.1))
                {
                    return Ok(false);
                }
            }
            let root_hit = self.root.box_hit_test(pos)?;
            if self.root.get_base().clips_children() && !root_hit {
                return Ok(false);
            }
            let host_clip = self
                .root
                .get_base()
                .clips_children()
                .then(|| self.children_clip_region())
                .transpose()?;
            let child_clip = host_clip.as_ref().or(clip_region);
            let mut child_hit = false;
            if let Some(indices) = self
                .foreground
                .as_ref()
                .and_then(|f| f.indices(&self.children, self.order_revision))
            {
                for &index in indices.iter().rev() {
                    if self.children[index]
                        .widget
                        .hit_test(result, pos, child_clip)?
                    {
                        child_hit = true;
                        break;
                    }
                }
            } else if self.foreground_index().is_none()
                && let Some(indices) = self
                    .paint_layers
                    .indices(&self.children, self.order_revision)
            {
                for &index in indices.iter().rev() {
                    if self.children[index]
                        .widget
                        .hit_test(result, pos, child_clip)?
                    {
                        child_hit = true;
                        break;
                    }
                }
            } else {
                let front = self.foreground_index();
                let foreground_hit = if let Some(index) = front {
                    self.children[index]
                        .widget
                        .hit_test(result, pos, child_clip)?
                } else {
                    false
                };
                child_hit = foreground_hit;
                if !child_hit {
                    for (index, child) in self.children.iter().enumerate().rev() {
                        if Some(index) != front && child.widget.hit_test(result, pos, child_clip)? {
                            child_hit = true;
                            break;
                        }
                    }
                }
            }
            if child_hit {
                result.add_for_input(
                    HitTestEntry {
                        target: Widget::id(self.root.as_ref()),
                        position: pos,
                        cursor: self.root.get_base().get_cursor(),
                    },
                    self.root.get_base().is_enabled(),
                );
                return Ok(true);
            }
            if root_hit {
                Widget::hit_test(self.root.as_ref(), result, pos, clip_region)
            } else {
                Ok(false)
            }
        })
    }

    pub(super) fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> Result<bool> {
        if result.ignores_subtree(Widget::id(self.root.as_ref())) || !self.root.is_visible() {
            return Ok(false);
        }
        for &index in self.portal_indices.iter().rev() {
            if self.children[index].widget.hit_test_portals(result, pos)? {
                result.add_for_input(
                    HitTestEntry {
                        target: Widget::id(self.root.as_ref()),
                        position: pos,
                        cursor: self.root.get_base().get_cursor(),
                    },
                    self.root.get_base().is_enabled(),
                );
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn drop_animations(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        let mut errors = TeardownErrors::default();
        for child in &mut self.children {
            errors.record(child.widget.drop_animations(context));
        }
        errors.record(Widget::drop_animations(self.root.as_mut(), context));
        errors.finish()
    }

    pub(super) fn drop_events(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        let mut errors = TeardownErrors::default();
        for child in &mut self.children {
            errors.record(child.widget.drop_events(context));
        }
        errors.record(Widget::drop_events(self.root.as_mut(), context));
        errors.finish()
    }

    pub(super) fn drop_widget(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        self.foreground = None;
        let mut errors = TeardownErrors::default();
        for error in self.mark_dead() {
            errors.record_error(error);
        }
        let mut children = std::mem::take(&mut self.children);
        if let Some(order) = self.order_snapshot.take() {
            order.publish(std::iter::empty());
        }
        let retirement_ids = children
            .iter()
            .map(|child| snapshot_retirement_ids(child, context, &mut errors))
            .collect::<Vec<_>>();
        for (mut child, retirement_ids) in children.drain(..).zip(retirement_ids) {
            errors.record(child.widget.drop_widget(context));
            fallback_remove(&retirement_ids, context, &mut errors);
        }
        self.portal_indices.clear();
        errors.record(Widget::drop_widget(self.root.as_mut(), context));
        errors.finish()
    }

    fn mark_dead(&mut self) -> Vec<crate::errors::AppError> {
        let batches = {
            let mut state = self.state.borrow_mut();
            if !state.alive {
                return Vec::new();
            }
            state.alive = false;
            let batches = state.queued.drain(..).collect::<Vec<_>>();
            state.retire_pending_batches(batches.len());
            batches
        };
        let mut errors = Vec::with_capacity(batches.len());
        for batch in batches {
            let error: crate::errors::AppError =
                anyhow::anyhow!("dynamic host was dropped before mutation commit").into();
            let ticket_error = DynMutationError::from_app_error(DynMutationPhase::Queue, &error);
            {
                let mut state = self.state.borrow_mut();
                let host = state.host;
                for &id in &batch.reservations {
                    state.allocator.invalidate(id, host);
                }
            }
            batch.ticket.complete(DynMutationOutcome::Rejected {
                error: ticket_error,
            });
            errors.push(error);
        }
        errors
    }
}

impl Drop for DynHostCore {
    fn drop(&mut self) {
        for error in self.mark_dead() {
            log::error!("dynamic mutation error during host drop: {error}");
        }
    }
}

fn fallback_remove(ids: &[ElementId], context: &mut BuildContext<'_>, errors: &mut TeardownErrors) {
    for &id in ids.iter().rev() {
        errors.record(context.retire_element(id));
    }
}

fn snapshot_retirement_ids(
    child: &MountedChild,
    context: &BuildContext<'_>,
    errors: &mut TeardownErrors,
) -> Vec<ElementId> {
    let root = child.widget.id();
    let mut ids = Vec::new();
    let mut seen = FxHashSet::default();
    if context.tree.has_node(root) {
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            ids.push(id);
            if !context.tree.has_node(id) {
                continue;
            }
            match context.tree.children(id) {
                Ok(children) => stack.extend(children.into_iter().rev()),
                Err(error) => errors.record_error(error.into()),
            }
        }
    }
    for &id in &child.element_ids {
        if seen.insert(id) {
            ids.push(id);
        }
    }
    ids
}

fn retire_child(
    mut child: MountedChild,
    context: &mut BuildContext<'_>,
) -> Vec<crate::errors::AppError> {
    let mut errors = TeardownErrors::default();
    // Concrete teardown can fail after mutating layout. Snapshot the current topology first, then
    // append original-only IDs so runtime additions and already-removed initial nodes are both
    // retired. Reversing this preorder below preserves child-before-parent cleanup.
    let retirement_ids = snapshot_retirement_ids(&child, context, &mut errors);
    errors.record(child.widget.drop_animations(context));
    errors.record(child.widget.drop_events(context));
    errors.record(child.widget.drop_widget(context));
    fallback_remove(&retirement_ids, context, &mut errors);
    errors.into_errors()
}
