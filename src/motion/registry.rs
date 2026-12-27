//! Opt-in window-local logical motion tree. Ordinary native nodes register no animation tasks.
use super::{AnimationType, MotionController, controller::Node};
use crate::{build::BuildContext, ids::ElementId, layout::LayoutTree};
use rustc_hash::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

#[derive(Default)]
pub(super) struct Registry {
    nodes: RefCell<FxHashMap<ElementId, Vec<Weak<RefCell<Node>>>>>,
    next_slot: Cell<u32>,
    pub(super) measurements: RefCell<FxHashMap<u32, Weak<RefCell<Node>>>>,
    plans: RefCell<Vec<Rc<RefCell<super::orchestration::Plan>>>>,
    exits: RefCell<rustc_hash::FxHashSet<ElementId>>,
}
impl Registry {
    pub(super) fn get(ctx: &mut BuildContext<'_>) -> Rc<Self> {
        ctx.window_shared(Self::default)
            .upgrade()
            .expect("live native window")
    }
    pub(super) fn allocate_slot(&self) -> u32 {
        let ordinal = self.next_slot.get();
        self.next_slot.set(
            ordinal
                .checked_add(1)
                .filter(|v| *v < 0x8000_0000)
                .expect("motion presentation identity exhausted"),
        );
        // Motion modifiers share a physical element, but never a retained paint identity.
        0x8000_0000 | ordinal
    }
    pub(super) fn insert(&self, owner: ElementId, node: &Rc<RefCell<Node>>) {
        self.nodes
            .borrow_mut()
            .entry(owner)
            .or_default()
            .push(Rc::downgrade(node));
    }
    pub(super) fn remove(&self, owner: ElementId, node: &Weak<RefCell<Node>>) {
        self.measurements
            .borrow_mut()
            .retain(|_, entry| !entry.ptr_eq(node) && entry.strong_count() != 0);
        let mut nodes = self.nodes.borrow_mut();
        if let Some(stack) = nodes.get_mut(&owner) {
            stack.retain(|entry| !entry.ptr_eq(node) && entry.strong_count() != 0);
            if !stack.is_empty() {
                return;
            }
        }
        nodes.remove(&owner);
        self.exits.borrow_mut().remove(&owner);
    }
    pub(super) fn context_for(
        &self,
        ctx: &BuildContext<'_>,
        control: &MotionController,
    ) -> anyhow::Result<gfx_motion::variants::VariantContext> {
        let owner = control.0.borrow().owner;
        let inherit = control.0.borrow().props.inherit;
        let mut context = gfx_motion::variants::VariantContext::default();
        if inherit {
            let ancestors: Vec<_> = ctx
                .tree
                .node(owner)?
                .ancestors()
                .map(|node| node.id())
                .collect();
            let nodes = self.nodes.borrow();
            for owner in ancestors.into_iter().rev() {
                for node in nodes
                    .get(&owner)
                    .into_iter()
                    .flatten()
                    .rev()
                    .filter_map(Weak::upgrade)
                {
                    // Inner roots are built first. Later modifiers are their logical ancestors
                    // even though all of them deliberately forward one native layout identity.
                    if Rc::ptr_eq(&node, &control.0) {
                        break;
                    }
                    let node = node.borrow();
                    let active = if node.props.named() {
                        node.active.clone()
                    } else {
                        Default::default()
                    };
                    context.extend(
                        &node.props.labels,
                        node.props.initial_labels.as_deref(),
                        &active,
                        node.props.inherit,
                    );
                    if node.props.initial_target {
                        context.initial = None;
                        context.block_initial = true;
                    }
                }
            }
        }
        if control.0.borrow().props.controls_variants() {
            // A controlling variant node starts a complete scope, including initial state.
            context = Default::default();
        }
        Ok(context)
    }
    pub(super) fn orchestrated(
        &self,
        ctx: &BuildContext<'_>,
        control: &MotionController,
    ) -> anyhow::Result<bool> {
        let owner = control.0.borrow().owner;
        let ancestors = ctx
            .tree
            .node(owner)?
            .ancestors()
            .map(|node| node.id())
            .collect::<Vec<_>>();
        let mut enabled = false;
        let nodes = self.nodes.borrow();
        for owner in ancestors.into_iter().rev() {
            for node in nodes
                .get(&owner)
                .into_iter()
                .flatten()
                .rev()
                .filter_map(Weak::upgrade)
            {
                let state = node.borrow();
                if !state.props.inherit || state.props.controls_variants() {
                    enabled = false;
                }
                enabled |= state.props.orchestration.is_some();
                if Rc::ptr_eq(&node, &control.0) {
                    return Ok(enabled && state.props.named());
                }
            }
        }
        Ok(false)
    }
    pub(super) fn variant_children(
        &self,
        ctx: &BuildContext<'_>,
        control: &MotionController,
    ) -> anyhow::Result<Vec<MotionController>> {
        fn visit(
            registry: &Registry,
            ctx: &BuildContext<'_>,
            owner: ElementId,
            after: Option<&MotionController>,
            out: &mut Vec<MotionController>,
        ) -> anyhow::Result<()> {
            let stack = registry
                .nodes
                .borrow()
                .get(&owner)
                .cloned()
                .unwrap_or_default();
            let mut entered = after.is_none();
            for node in stack.into_iter().rev().filter_map(|node| node.upgrade()) {
                if !entered {
                    entered = Rc::ptr_eq(&node, &after.expect("same root").0);
                    continue;
                }
                let props = node.borrow().props.clone();
                if !props.inherit || props.controls_variants() || props.animate_explicit {
                    return Ok(());
                }
                if props.named() {
                    out.push(MotionController(node));
                    return Ok(());
                }
            }
            for child in ctx.tree.children(owner)? {
                visit(registry, ctx, child, None, out)?;
            }
            Ok(())
        }
        let mut children = Vec::new();
        visit(
            self,
            ctx,
            control.0.borrow().owner,
            Some(control),
            &mut children,
        )?;
        Ok(children)
    }
    pub(super) fn sync_variants(
        &self,
        ctx: &mut BuildContext<'_>,
        control: &MotionController,
    ) -> anyhow::Result<()> {
        let context = self.context_for(ctx, control)?;
        if self.orchestrated(ctx, control)? {
            control.defer_context(context);
            let mut kinds = std::mem::take(&mut control.0.borrow_mut().orchestration_dirty);
            while let Some(kind) = kinds.pop_first() {
                let plan = match super::orchestration::Plan::new(ctx, self, control, kind, 0.0) {
                    Ok(plan) => plan,
                    Err(error) => {
                        // Only accepted plans consume their layer. Keep both the failed layer
                        // and the unvisited snapshot alongside any newer activation requests.
                        kinds.insert(kind);
                        control
                            .0
                            .borrow_mut()
                            .orchestration_dirty
                            .append(&mut kinds);
                        ctx.redraw_signal.set(true);
                        return Err(error);
                    }
                };
                self.plans.borrow_mut().push(plan);
            }
        } else {
            control.sync_variants(ctx, context)?;
        }
        let plans = self.plans.borrow().clone();
        for plan in &plans {
            super::orchestration::Plan::advance(plan, ctx, self)?;
        }
        self.plans
            .borrow_mut()
            .retain(|plan| plan.borrow().status() == gfx_motion::CompletionStatus::Pending);
        Ok(())
    }
    pub(super) fn subtree(
        &self,
        tree: &LayoutTree,
        root: ElementId,
    ) -> anyhow::Result<Vec<MotionController>> {
        let nodes = self.nodes.borrow();
        let mut result = Vec::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            result.extend(
                nodes
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .rev()
                    .filter_map(Weak::upgrade)
                    .map(MotionController),
            );
            pending.extend(tree.children(id)?.into_iter().rev());
        }
        Ok(result)
    }
    pub(super) fn exit(
        &self,
        ctx: &mut BuildContext<'_>,
        root: ElementId,
        exiting: bool,
    ) -> anyhow::Result<()> {
        if exiting {
            self.exits.borrow_mut().insert(root);
        } else {
            self.exits.borrow_mut().remove(&root);
        }
        for control in self.subtree(ctx.tree, root)? {
            let owner = control.0.borrow().owner;
            let exiting = ctx
                .tree
                .node(owner)?
                .ancestors()
                .any(|node| self.exits.borrow().contains(&node.id()));
            if let Some(group) = &control.0.borrow().exit_group {
                group.set_present(!exiting);
            }
            control.set_active(ctx, AnimationType::Exit, exiting)?;
            if let Some(shared) = &control.0.borrow().shared {
                shared.set_present(!exiting);
            }
        }
        Ok(())
    }
    pub(super) fn settled(&self, tree: &LayoutTree, root: ElementId) -> anyhow::Result<bool> {
        Ok(self.subtree(tree, root)?.iter().all(|control| {
            !control.exit_animating()
                && control
                    .0
                    .borrow()
                    .shared
                    .as_ref()
                    .is_none_or(|shared| !shared.pending_exit())
                && control
                    .0
                    .borrow()
                    .exit_group
                    .as_ref()
                    .is_none_or(|group| group.is_complete())
        }))
    }
}
