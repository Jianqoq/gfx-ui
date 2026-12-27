use rustc_hash::{FxHashMap, FxHashSet};
use taffy::{TaffyTree, TraversePartialTree};

mod candidate;
mod child_style;
mod construction;
use construction::ConstructionLog;
pub(crate) use construction::ConstructionScope;
mod intrinsic;
pub use intrinsic::IntrinsicInlineSizes;
mod projection;
pub use projection::BlockInlineLayout;
use projection::LayoutProjection;
mod node;
mod order;
use order::Placement;
mod tab_position;
pub(crate) use tab_position::{TabPosition, TabPositionHandle};
mod topology;
mod window_roots;

pub use node::{LayoutAncestors, LayoutNode};

use crate::{
    ids::ElementId,
    layout::{
        layout_style::{ExplicitLayout, LayoutSlot, Style},
        measure::MeasureContext,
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
    tree: TaffyTree<MeasureContext>,
    projection: LayoutProjection,
    /// Authoritative O(1) membership index for Taffy nodes.
    ///
    /// Some Taffy accessors index a stale SlotMap key before they can return an error, so callers
    /// must never probe liveness through Taffy itself.
    live_nodes: FxHashSet<ElementId>,
    svg_nodes: FxHashSet<ElementId>,
    /// Sparse placement metadata; the default hierarchy retains Taffy's allocation-free path.
    item_placements: FxHashMap<ElementId, Placement>,
    /// Authored order is stored only where it differs from Taffy's placement projection.
    authored_children: FxHashMap<ElementId, Vec<ElementId>>,
    tab_position: std::cell::RefCell<std::rc::Weak<std::cell::Cell<Option<TabPosition>>>>,
    removed_nodes: Vec<ElementId>,
    structure_generation: u64,
    flow_generation: u64,
    hit_layout_generation: u64,
    candidate: Option<LayoutCandidateLog>,
    next_candidate_token: u64,
    construction: ConstructionLog,
    child_alignments: child_style::Rules<child_style::Alignment>,
    child_sizes: child_style::Rules<child_style::PreferredSize>,
    child_horizontal_margins: child_style::Rules<child_style::HorizontalMargins>,
    explicit_layout: FxHashMap<ElementId, ExplicitLayout>,
    intrinsic_inline_sizes: FxHashMap<ElementId, Option<IntrinsicInlineSizes>>,
    intrinsic_block_sizes: FxHashMap<ElementId, intrinsic::BlockMeasurement>,
    inflexible_children: child_style::Rules<child_style::Inflexible>,
    window_roots: window_roots::WindowRoots,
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
    flow_generation: u64,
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
            tree: TaffyTree::<MeasureContext>::new(),
            projection: LayoutProjection::default(),
            live_nodes: FxHashSet::default(),
            svg_nodes: FxHashSet::default(),
            item_placements: FxHashMap::default(),
            authored_children: FxHashMap::default(),
            tab_position: Default::default(),
            removed_nodes: Vec::new(),
            structure_generation: 0,
            flow_generation: 0,
            hit_layout_generation: 0,
            candidate: None,
            next_candidate_token: 0,
            construction: ConstructionLog::default(),
            child_alignments: child_style::Rules::default(),
            child_sizes: child_style::Rules::default(),
            child_horizontal_margins: child_style::Rules::default(),
            explicit_layout: FxHashMap::default(),
            intrinsic_inline_sizes: FxHashMap::default(),
            intrinsic_block_sizes: FxHashMap::default(),
            inflexible_children: child_style::Rules::default(),
            window_roots: window_roots::WindowRoots::default(),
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

    /// Changes when a retained node enters or leaves normal flow without being reparented.
    pub(crate) const fn flow_generation(&self) -> u64 {
        self.flow_generation
    }

    pub(crate) fn hit_layout_revision(&self) -> [u64; 3] {
        [
            self.hit_layout_generation,
            self.structure_generation,
            self.window_layout_generation(),
        ]
    }

    fn advance_structure_generation(&mut self) {
        self.child_alignments.topology_changed();
        self.child_sizes.topology_changed();
        self.child_horizontal_margins.topology_changed();
        self.inflexible_children.topology_changed();
        self.window_roots.topology_changed();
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
        if layout.contain_inline_size.get() {
            self.projection.set_contained(id, true);
        }
        let id = ElementId(id);
        self.live_nodes.insert(id);
        let explicit = layout.explicit_layout();
        if explicit != ExplicitLayout::default() {
            self.explicit_layout.insert(id, explicit);
        }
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

    pub(crate) fn new_svg_leaf(&mut self, layout: Style) -> anyhow::Result<ElementId> {
        let id = self.new_leaf(layout)?;
        self.svg_nodes.insert(id);
        Ok(id)
    }

    /// Whether this live native owner is an SVG. Aliases keep the same identity,
    /// independent of visibility or whether the SVG has a document yet.
    pub fn is_svg(&self, id: ElementId) -> bool {
        self.svg_nodes.contains(&id)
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

    pub(crate) fn accessible_text(&self, id: ElementId) -> Option<String> {
        match self.tree.get_node_context(id.0)? {
            MeasureContext::Text(text) => text.accessible_text(),
            MeasureContext::Replaced(_) => None,
        }
    }

    pub(crate) fn set_node_context(
        &mut self,
        id: ElementId,
        context: Option<MeasureContext>,
    ) -> anyhow::Result<()> {
        self.node(id)?;
        self.ensure_candidate_node(id)?;
        self.tree.set_node_context(id.0, context)?;
        Ok(())
    }
    pub(crate) fn disable_rounding(&mut self) {
        self.tree.disable_rounding();
        self.projection.disable_rounding();
    }
    pub(crate) fn set_indefinite_child_block_basis(
        &mut self,
        owner: ElementId,
        indefinite: bool,
    ) -> bool {
        self.projection
            .set_indefinite_child_block_basis(owner.0, indefinite)
    }

    pub(crate) fn set_block_inline_layout(
        &mut self,
        owner: ElementId,
        policy: Option<BlockInlineLayout>,
    ) -> anyhow::Result<bool> {
        self.node(owner)?;
        self.ensure_candidate_node(owner)?;
        Ok(self
            .projection
            .set_block_inline_layout(&mut self.tree, owner.0, policy)?)
    }

    pub(crate) fn compute_layout_with_measure<F>(
        &mut self,
        root: ElementId,
        available: taffy::Size<taffy::AvailableSpace>,
        mut measure: F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(
            taffy::LayoutInput,
            taffy::NodeId,
            Option<&mut MeasureContext>,
            &taffy::Style,
        ) -> taffy::LayoutOutput,
    {
        self.node(root)?;
        self.reconcile_child_styles()?;
        self.window_roots.reconcile(&self.tree, root);
        self.projection
            .prepare(&mut self.tree, &self.window_roots.children)?;
        self.refresh_intrinsic_inline_sizes(&mut measure)?;
        self.invalidate_intrinsic_block_sizes()?;
        self.projection.compute(
            &mut self.tree,
            &self.live_nodes,
            &self.window_roots.children,
            root.0,
            available,
            &mut measure,
        )?;
        for &surface in &self.window_roots.active {
            self.projection.compute(
                &mut self.tree,
                &self.live_nodes,
                &self.window_roots.children,
                surface,
                available,
                &mut measure,
            )?;
        }
        self.projection.finish();
        self.refresh_intrinsic_block_sizes(&mut measure)?;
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
        self.compute_layout_with_measure(id, available, |inputs, _, _, style| {
            taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |_, _| taffy::Size::ZERO)
        })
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
        self.remove_child_styles_for_node(id)?;
        self.explicit_layout.remove(&id);
        self.intrinsic_inline_sizes.remove(&id);
        self.intrinsic_block_sizes.remove(&id);
        // Taffy 0.14 remove leaves its secondary context map intact. Clear that owned state
        // first so both retirement and candidate rollback release text buffers immediately.
        let parent = self.tree.parent(id.0).map(ElementId);
        let tab_position = self.tab_position_after_detach(id);
        self.tree.set_node_context(id.0, None)?;
        self.tree.remove(id.0)?;
        if let Some(update) = tab_position {
            update.publish();
        }
        self.projection
            .remove_block_inline_layout(&mut self.tree, id.0)?;
        self.projection.remove(id.0);
        self.window_roots.remove(id);
        self.item_placements.remove(&id);
        self.authored_children.remove(&id);
        if let Some(parent) = parent {
            self.forget_projected_child(parent, id);
        }
        self.live_nodes.remove(&id);
        self.svg_nodes.remove(&id);
        Ok(())
    }

    pub(crate) fn take_removed_nodes(&mut self) -> Vec<ElementId> {
        std::mem::take(&mut self.removed_nodes)
    }
}

#[cfg(test)]
mod tests;
