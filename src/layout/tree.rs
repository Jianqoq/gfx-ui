use fxhash::{FxHashMap, FxHashSet};
use taffy::{TaffyTree, TraversePartialTree};

mod candidate;
mod child_alignment;
mod construction;
use construction::ConstructionLog;
pub(crate) use construction::ConstructionScope;
mod node;
mod order;
use order::Placement;
mod topology;

pub use node::{LayoutAncestors, LayoutNode};

use crate::{
    ids::ElementId,
    layout::{
        layout_style::{LayoutSlot, Style},
        measure::TextMeasureContext,
    },
};

/// Opaque identity for one native layout hierarchy. Element IDs are meaningful only in this scope.
#[derive(Clone, Debug)]
pub struct LayoutTreeScope(std::rc::Rc<()>);
impl PartialEq for LayoutTreeScope {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for LayoutTreeScope {}

pub struct LayoutTree {
    scope: LayoutTreeScope,
    tree: TaffyTree<TextMeasureContext>,
    /// Authoritative O(1) membership index for Taffy nodes.
    ///
    /// Some Taffy accessors index a stale SlotMap key before they can return an error, so callers
    /// must never probe liveness through Taffy itself.
    live_nodes: FxHashSet<ElementId>,
    /// Sparse placement metadata; the default hierarchy retains Taffy's allocation-free path.
    item_placements: FxHashMap<ElementId, Placement>,
    /// Authored order is stored only where it differs from Taffy's placement projection.
    authored_children: FxHashMap<ElementId, Vec<ElementId>>,
    removed_nodes: Vec<ElementId>,
    structure_generation: u64,
    candidate: Option<LayoutCandidateLog>,
    next_candidate_token: u64,
    construction: ConstructionLog,
    child_alignments: child_alignment::Rules,
}

struct LayoutCandidateLog {
    token: u64,
    created: Vec<ElementId>,
    owned: FxHashSet<ElementId>,
    live: FxHashSet<ElementId>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LayoutCandidateTransaction {
    token: u64,
    structure_generation: u64,
    removed_nodes_len: usize,
}

impl Default for LayoutTree {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutTree {
    pub fn new() -> Self {
        Self {
            scope: LayoutTreeScope(std::rc::Rc::new(())),
            tree: TaffyTree::<TextMeasureContext>::new(),
            live_nodes: FxHashSet::default(),
            item_placements: FxHashMap::default(),
            authored_children: FxHashMap::default(),
            removed_nodes: Vec::new(),
            structure_generation: 0,
            candidate: None,
            next_candidate_token: 0,
            construction: ConstructionLog::default(),
            child_alignments: child_alignment::Rules::default(),
        }
    }

    /// Stable across moves, distinct from every other live hierarchy, including other windows.
    pub fn scope(&self) -> &LayoutTreeScope {
        &self.scope
    }

    /// Topology revision for owner-scoped descendant-order caches. Failed construction restores
    /// its previous revision together with the tree; this is not a global object identity.
    pub const fn structure_generation(&self) -> u64 {
        self.structure_generation
    }

    fn advance_structure_generation(&mut self) {
        self.child_alignments.topology_changed();
        self.structure_generation = self.structure_generation.wrapping_add(1);
    }

    pub fn has_node(&self, id: ElementId) -> bool {
        self.live_nodes.contains(&id)
    }

    pub fn new_leaf(&mut self, layout: Style) -> anyhow::Result<ElementId> {
        let placement = Placement {
            order: layout.layout_order.get(),
            slot: layout.layout_slot.get(),
        };
        let id = self.tree.new_leaf(layout.to_taffy_style())?;
        let id = ElementId(id);
        self.live_nodes.insert(id);
        if placement != Placement::default() {
            self.item_placements.insert(id, placement);
        }
        self.construction.record(id);
        if let Some(candidate) = &mut self.candidate {
            candidate.created.push(id);
            candidate.owned.insert(id);
            candidate.live.insert(id);
        }
        self.advance_structure_generation();
        Ok(id)
    }

    /// Borrow one live node for multiple reads without repeating membership lookups.
    pub fn node(&self, id: ElementId) -> anyhow::Result<LayoutNode<'_>> {
        anyhow::ensure!(self.has_node(id), "layout node {id:?} is not live");
        Ok(LayoutNode::new(self, id))
    }

    pub fn layout(&self, id: ElementId) -> anyhow::Result<&taffy::Layout> {
        Ok(self.node(id)?.layout())
    }
    pub fn taffy_style(&self, id: ElementId) -> anyhow::Result<&taffy::Style> {
        Ok(self.node(id)?.style())
    }
    pub fn content_size(&self, id: ElementId) -> anyhow::Result<(f32, f32)> {
        Ok(self.node(id)?.content_size())
    }
    pub fn size(&self, id: ElementId) -> anyhow::Result<(f32, f32)> {
        Ok(self.node(id)?.size())
    }
    pub fn get_visible(&self, id: ElementId) -> anyhow::Result<bool> {
        Ok(self.node(id)?.is_visible())
    }
    pub fn is_dirty(&self, id: ElementId) -> anyhow::Result<bool> {
        Ok(self.node(id)?.is_dirty())
    }
    pub fn parent(&self, id: ElementId) -> anyhow::Result<Option<ElementId>> {
        Ok(self.node(id)?.parent().map(LayoutNode::id))
    }
    pub fn children(&self, id: ElementId) -> anyhow::Result<Vec<ElementId>> {
        Ok(self.node(id)?.child_ids().collect())
    }

    pub(crate) fn set_node_context(
        &mut self,
        id: ElementId,
        context: TextMeasureContext,
    ) -> anyhow::Result<()> {
        self.node(id)?;
        self.ensure_candidate_node(id)?;
        self.tree.set_node_context(id.0, Some(context))?;
        Ok(())
    }
    pub(crate) fn disable_rounding(&mut self) {
        self.tree.disable_rounding();
    }

    pub(crate) fn compute_layout_with_measure<F>(
        &mut self,
        root: ElementId,
        available: taffy::Size<taffy::AvailableSpace>,
        measure: F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(
            taffy::LayoutInput,
            taffy::NodeId,
            Option<&mut TextMeasureContext>,
            &taffy::Style,
        ) -> taffy::LayoutOutput,
    {
        self.node(root)?;
        self.reconcile_child_alignments()?;
        self.tree
            .compute_layout_with_measure(root.0, available, measure)?;
        Ok(())
    }

    pub(crate) fn node_count(&self) -> usize {
        self.live_nodes.len()
    }

    #[cfg(test)]
    pub(crate) fn compute_layout(
        &mut self,
        id: ElementId,
        available: taffy::Size<taffy::AvailableSpace>,
    ) -> anyhow::Result<()> {
        self.node(id)?;
        self.reconcile_child_alignments()?;
        self.tree.compute_layout(id.0, available)?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn mark_dirty(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.node(id)?;
        self.tree.mark_dirty(id.0)?;
        Ok(())
    }

    pub fn remove(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.ensure_candidate_node(id)?;
        // Never ask Taffy about a stale SlotMap key: some accessors index it before returning an
        // error. Higher-level retirement may still clear non-layout stores idempotently.
        self.node(id)?;
        self.remove_node_data(id)?;
        if let Some(candidate) = &mut self.candidate {
            candidate.live.remove(&id);
        }
        self.removed_nodes.push(id);
        self.advance_structure_generation();
        Ok(())
    }

    fn remove_node_data(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.remove_alignment_node(id)?;
        // Taffy 0.14 remove leaves its secondary context map intact. Clear that owned state
        // first so both retirement and candidate rollback release text buffers immediately.
        let parent = self.tree.parent(id.0).map(ElementId);
        self.tree.set_node_context(id.0, None)?;
        self.tree.remove(id.0)?;
        self.item_placements.remove(&id);
        self.authored_children.remove(&id);
        if let Some(parent) = parent {
            self.forget_projected_child(parent, id);
        }
        self.live_nodes.remove(&id);
        Ok(())
    }

    pub(crate) fn take_removed_nodes(&mut self) -> Vec<ElementId> {
        std::mem::take(&mut self.removed_nodes)
    }
}

#[cfg(test)]
mod tests;
