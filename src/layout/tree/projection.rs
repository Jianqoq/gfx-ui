//! Physical traversal and inline-size containment over official Taffy algorithms.
use super::{ElementId, IntrinsicInlineSizes};
use crate::layout::measure::MeasureContext;
use fxhash::{FxHashMap, FxHashSet};
use taffy::{
    AvailableSpace, BlockContext, Cache, CacheTree, DetailedGridInfo, DetailedLayoutInfo, Display,
    Layout, LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer,
    LayoutGridContainer, LayoutInput, LayoutOutput, LayoutPartialTree, NodeId, RequestedAxis,
    RoundTree, RunMode, Size, SizingMode, Style, TaffyError, TaffyTree, TraversePartialTree,
    TraverseTree, util::MaybeResolve,
};

mod block_basis;
use block_basis::BlockBases;
pub(super) use block_basis::has_block_size_percentage;
mod inline_runs;
pub use inline_runs::BlockInlineLayout;
use inline_runs::InlineRuns;

#[derive(Default)]
pub(super) struct LayoutProjection {
    contained: FxHashSet<NodeId>,
    block_bases: BlockBases,
    results: Option<Results>,
    rounding_disabled: bool,
    inline_runs: InlineRuns,
}

#[derive(Default)]
struct Results {
    unrounded: FxHashMap<NodeId, Layout>,
    rounded: FxHashMap<NodeId, Layout>,
    grids: FxHashMap<NodeId, DetailedLayoutInfo>,
    hoisted: FxHashMap<NodeId, Vec<NodeId>>,
}

impl LayoutProjection {
    pub(super) fn set_contained(&mut self, id: NodeId, enabled: bool) {
        if enabled {
            self.contained.insert(id);
        } else {
            self.contained.remove(&id);
        }
    }

    pub(super) fn remove(&mut self, id: NodeId) {
        self.contained.remove(&id);
        self.block_bases.remove(id);
        if let Some(results) = &mut self.results {
            results.unrounded.remove(&id);
            results.rounded.remove(&id);
            results.grids.remove(&id);
            results.hoisted.remove(&id);
        }
    }

    pub(super) fn disable_rounding(&mut self) {
        self.rounding_disabled = true;
    }

    pub(super) fn set_indefinite_child_block_basis(
        &mut self,
        id: NodeId,
        indefinite: bool,
    ) -> bool {
        self.block_bases.set(id, indefinite)
    }

    pub(super) fn prepare(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        physical_children: &FxHashMap<NodeId, Vec<NodeId>>,
    ) -> Result<(), TaffyError> {
        self.block_bases.reconcile(tree, physical_children)?;
        self.inline_runs
            .prepare(tree, physical_children, &self.block_bases.styles)?;
        self.discard_retired_runs();
        Ok(())
    }

    pub(super) fn set_block_inline_layout(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        owner: NodeId,
        policy: Option<BlockInlineLayout>,
    ) -> Result<bool, TaffyError> {
        self.inline_runs.set(tree, owner, policy)
    }

    pub(super) fn remove_block_inline_layout(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        id: NodeId,
    ) -> Result<(), TaffyError> {
        self.inline_runs.remove(tree, id)?;
        self.discard_retired_runs();
        Ok(())
    }

    fn discard_retired_runs(&mut self) {
        if let Some(results) = &mut self.results {
            for id in &self.inline_runs.retired {
                results.unrounded.remove(id);
                results.rounded.remove(id);
                results.grids.remove(id);
                results.hoisted.remove(id);
            }
        }
        self.inline_runs.retired.clear();
    }

    pub(super) fn finish(&mut self) {
        if let Some(results) = &self.results {
            let layouts = if self.rounding_disabled {
                &results.unrounded
            } else {
                &results.rounded
            };
            self.inline_runs.flatten(layouts);
        }
    }

    pub(super) fn layout(&self, id: NodeId) -> Option<&Layout> {
        if let Some(layout) = self.inline_runs.flattened.get(&id) {
            return Some(layout);
        }
        let results = self.results.as_ref()?;
        if self.rounding_disabled {
            results.unrounded.get(&id)
        } else {
            results.rounded.get(&id)
        }
    }

    pub(super) fn compute<F>(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        live: &FxHashSet<ElementId>,
        physical_children: &FxHashMap<NodeId, Vec<NodeId>>,
        root: NodeId,
        available: Size<AvailableSpace>,
        measure: F,
    ) -> Result<(), TaffyError>
    where
        F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
    {
        if self.contained.is_empty()
            && physical_children.is_empty()
            && self.inline_runs.children.is_empty()
            && self.block_bases.styles.is_empty()
            && self.results.is_none()
        {
            return tree.compute_layout_with_measure(root, available, measure);
        }

        // Switch once per tree. Stock cache hits otherwise refer to geometry written by the
        // stock runner. Keep the new store across later toggles and independent root layouts.
        let results = self.results.get_or_insert_with(|| {
            for id in live {
                tree.cache_clear(id.0);
            }
            Results::default()
        });
        let mut pass = Pass {
            tree,
            contained: &self.contained,
            block_styles: &self.block_bases.styles,
            physical_children,
            inline_children: &self.inline_runs.children,
            inline_styles: &self.inline_runs.item_styles,
            results,
            measure,
            empty: None,
            round: !self.rounding_disabled,
            scratch: None,
        };
        taffy::compute_root_layout(&mut pass, root, available);
        if pass.round {
            taffy::round_layout(&mut pass, root);
        }
        Ok(())
    }

    pub(super) fn intrinsic_inline_sizes<F>(
        &self,
        tree: &mut TaffyTree<MeasureContext>,
        physical_children: &FxHashMap<NodeId, Vec<NodeId>>,
        node: NodeId,
        measure: F,
    ) -> IntrinsicInlineSizes
    where
        F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
    {
        let mut results = Results::default();
        let mut pass = self.scratch_pass(tree, physical_children, &mut results, measure);
        let mut width = |mode| {
            pass.layout_node(
                node,
                LayoutInput {
                    run_mode: RunMode::ComputeSize,
                    sizing_mode: SizingMode::ContentSize,
                    axis: RequestedAxis::Horizontal,
                    known_dimensions: Size::NONE,
                    known_dimensions_are_definite: Size {
                        width: true,
                        height: true,
                    },
                    parent_size: Size::NONE,
                    available_space: Size {
                        width: mode,
                        height: AvailableSpace::MaxContent,
                    },
                    vertical_margins_are_collapsible: taffy::Line::FALSE,
                },
                None,
            )
            .size
            .width
        };
        IntrinsicInlineSizes {
            min_content: width(AvailableSpace::MinContent),
            max_content: width(AvailableSpace::MaxContent),
        }
    }

    pub(super) fn intrinsic_block_size<F>(
        &self,
        tree: &mut TaffyTree<MeasureContext>,
        physical_children: &FxHashMap<NodeId, Vec<NodeId>>,
        node: NodeId,
        width: f32,
        measure: F,
    ) -> f32
    where
        F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
    {
        let mut results = Results::default();
        let mut pass = self.scratch_pass(tree, physical_children, &mut results, measure);
        pass.layout_node(
            node,
            LayoutInput {
                run_mode: RunMode::ComputeSize,
                sizing_mode: SizingMode::ContentSize,
                axis: RequestedAxis::Vertical,
                known_dimensions: Size {
                    width: Some(width),
                    height: None,
                },
                known_dimensions_are_definite: Size {
                    width: true,
                    height: true,
                },
                parent_size: Size::NONE,
                available_space: Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::MaxContent,
                },
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
            None,
        )
        .size
        .height
    }

    fn scratch_pass<'a, F>(
        &'a self,
        tree: &'a mut TaffyTree<MeasureContext>,
        physical_children: &'a FxHashMap<NodeId, Vec<NodeId>>,
        results: &'a mut Results,
        measure: F,
    ) -> Pass<'a, F> {
        Pass {
            tree,
            contained: &self.contained,
            block_styles: &self.block_bases.styles,
            physical_children,
            inline_children: &self.inline_runs.children,
            inline_styles: &self.inline_runs.item_styles,
            results,
            measure,
            empty: None,
            round: false,
            scratch: Some(IntrinsicScratch::default()),
        }
    }
}

#[derive(Default)]
struct IntrinsicScratch {
    caches: FxHashMap<NodeId, Cache>,
    contexts: FxHashMap<NodeId, MeasureContext>,
}

struct Pass<'a, F> {
    tree: &'a mut TaffyTree<MeasureContext>,
    contained: &'a FxHashSet<NodeId>,
    block_styles: &'a FxHashMap<NodeId, Style>,
    physical_children: &'a FxHashMap<NodeId, Vec<NodeId>>,
    inline_children: &'a FxHashMap<NodeId, Vec<NodeId>>,
    inline_styles: &'a FxHashMap<NodeId, Style>,
    results: &'a mut Results,
    measure: F,
    empty: Option<NodeId>,
    round: bool,
    scratch: Option<IntrinsicScratch>,
}

impl<F> Pass<'_, F> {
    fn projected_children(&self, id: NodeId) -> Option<&Vec<NodeId>> {
        self.inline_children
            .get(&id)
            .or_else(|| self.physical_children.get(&id))
    }

    fn child_iter(&self, id: NodeId) -> Children<'_> {
        match self.projected_children(id) {
            Some(children) => Children::Projected(children.iter()),
            None => Children::Native(self.tree.child_ids(id)),
        }
    }

    fn style(&self, id: NodeId) -> &Style {
        self.inline_styles
            .get(&id)
            .or_else(|| self.block_styles.get(&id))
            .unwrap_or_else(|| {
                self.tree
                    .style(id)
                    .expect("Taffy visits a live layout node")
            })
    }
}

impl<F> Pass<'_, F>
where
    F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
{
    fn layout_node(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            // Hoisted descendants of a hidden subtree are outside the normal rounding walk.
            if self.round {
                self.results.rounded.insert(id, Layout::with_order(0));
            }
            return taffy::compute_hidden_layout(self, id);
        }
        taffy::compute_cached_layout(self, id, inputs, |pass, id, mut inputs| {
            let style = pass.style(id);
            let display = style.display;
            if display == Display::None {
                let mut output = taffy::compute_hidden_layout(pass, id);
                if inputs.run_mode == RunMode::PerformLayout {
                    taffy::compute_oof_layout(pass, id, &mut output);
                }
                return output;
            }

            let contained = pass.contained.contains(&id);
            let container = pass.child_count(id) != 0 || (contained && display == Display::Grid);
            if contained
                && inputs.known_dimensions.width.is_none()
                && (inputs.sizing_mode != SizingMode::InherentSize
                    || style
                        .size
                        .width
                        .maybe_resolve(inputs.parent_size.width, |_, _| 0.0)
                        .is_none())
            {
                let width = pass.empty_inline_size(id, display, container, inputs);
                inputs.known_dimensions.width = Some(width);
                inputs.known_dimensions_are_definite.width = false;
            }

            let block = if contained { None } else { block };
            let mut output = if container {
                pass.container_layout(id, display, inputs, block)
            } else {
                pass.measure_leaf(id, inputs)
            };
            if inputs.run_mode == RunMode::PerformLayout {
                taffy::compute_oof_layout(pass, id, &mut output);
            }
            output
        })
    }

    fn empty_inline_size(
        &mut self,
        id: NodeId,
        display: Display,
        container: bool,
        mut inputs: LayoutInput,
    ) -> f32 {
        // The authored box still has its own explicit tracks, gaps, padding, and constraints.
        // Measure only its inline contribution as an empty box. The real pass computes block
        // size and child placement with the resulting width.
        inputs.run_mode = RunMode::ComputeSize;
        inputs.axis = RequestedAxis::Horizontal;
        if !container {
            return taffy::compute_leaf_layout(
                inputs,
                self.style(id),
                |_, _| 0.0,
                |_, _| Size::ZERO,
            )
            .size
            .width;
        }
        let previous = self.empty.replace(id);
        let width = self.container_layout(id, display, inputs, None).size.width;
        self.empty = previous;
        width
    }

    fn container_layout(
        &mut self,
        id: NodeId,
        display: Display,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        match display {
            Display::Block => taffy::compute_block_layout(self, id, inputs, block),
            Display::FlowRoot => taffy::compute_block_layout(self, id, inputs, None),
            Display::Flex => taffy::compute_flexbox_layout(self, id, inputs),
            Display::Grid => taffy::compute_grid_layout(self, id, inputs),
            Display::None => unreachable!("hidden layout is dispatched separately"),
        }
    }

    fn measure_leaf(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        let style = self
            .inline_styles
            .get(&id)
            .or_else(|| self.block_styles.get(&id));
        if let Some(scratch) = &mut self.scratch {
            let context = self.tree.get_node_context(id).map(|context| {
                scratch
                    .contexts
                    .entry(id)
                    .or_insert_with(|| context.intrinsic_snapshot())
            });
            let style = style.unwrap_or_else(|| self.tree.style(id).expect("live leaf"));
            return (self.measure)(inputs, id, context, style);
        }
        if self.tree.get_node_context(id).is_some() {
            // The public tree borrows styles and mutable leaf contexts separately.
            let style = self.style(id).clone();
            (self.measure)(inputs, id, self.tree.get_node_context_mut(id), &style)
        } else {
            let style = style.unwrap_or_else(|| self.tree.style(id).expect("live leaf"));
            (self.measure)(inputs, id, None, style)
        }
    }
}

impl<F> TraversePartialTree for Pass<'_, F> {
    type ChildIter<'a>
        = std::iter::Take<Children<'a>>
    where
        Self: 'a;

    fn child_ids(&self, id: NodeId) -> Self::ChildIter<'_> {
        self.child_iter(id).take(if self.empty == Some(id) {
            0
        } else {
            usize::MAX
        })
    }

    fn child_count(&self, id: NodeId) -> usize {
        if self.empty == Some(id) {
            0
        } else {
            self.projected_children(id)
                .map_or_else(|| self.tree.child_count(id), Vec::len)
        }
    }

    fn get_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.projected_children(id).map_or_else(
            || self.tree.get_child_id(id, index),
            |children| children[index],
        )
    }
}

// The basis policies act on authored direct children, before anonymous inline grouping.
fn children<'a>(
    tree: &'a TaffyTree<MeasureContext>,
    physical_children: &'a FxHashMap<NodeId, Vec<NodeId>>,
    owner: NodeId,
) -> Children<'a> {
    match physical_children.get(&owner) {
        Some(children) => Children::Projected(children.iter()),
        None => Children::Native(tree.child_ids(owner)),
    }
}

enum Children<'a> {
    Native(<TaffyTree<MeasureContext> as TraversePartialTree>::ChildIter<'a>),
    Projected(std::slice::Iter<'a, NodeId>),
}
impl Iterator for Children<'_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        match self {
            Self::Native(children) => children.next(),
            Self::Projected(children) => children.next().copied(),
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Native(children) => children.size_hint(),
            Self::Projected(children) => children.size_hint(),
        }
    }
}
impl<F> TraverseTree for Pass<'_, F> {}

impl<F> CacheTree for Pass<'_, F> {
    fn cache_get(&mut self, id: NodeId, inputs: &LayoutInput) -> Option<LayoutOutput> {
        if let Some(scratch) = &mut self.scratch {
            return scratch.caches.get_mut(&id)?.get(inputs);
        }
        self.tree.cache_get(id, inputs)
    }

    fn cache_store(&mut self, id: NodeId, inputs: &LayoutInput, output: LayoutOutput) {
        if let Some(scratch) = &mut self.scratch {
            scratch.caches.entry(id).or_default().store(inputs, output);
        } else {
            self.tree.cache_store(id, inputs, output);
        }
    }

    fn cache_clear(&mut self, id: NodeId) {
        if let Some(scratch) = &mut self.scratch {
            scratch.caches.remove(&id);
        } else {
            self.tree.cache_clear(id);
        }
    }
}

impl<F> LayoutPartialTree for Pass<'_, F>
where
    F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
{
    type CoreContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type CustomIdent = String;

    fn get_core_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    fn set_unrounded_layout(&mut self, id: NodeId, layout: &Layout) {
        self.results.unrounded.insert(id, *layout);
    }

    fn compute_child_layout(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        self.layout_node(id, inputs, None)
    }
}

impl<F> LayoutBlockContainer for Pass<'_, F>
where
    F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
{
    type BlockContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type BlockItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_block_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }
    fn get_block_child_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    fn compute_block_child_layout(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        self.layout_node(id, inputs, block)
    }
}

impl<F> LayoutFlexboxContainer for Pass<'_, F>
where
    F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
{
    type FlexboxContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_flexbox_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }
    fn get_flexbox_child_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }
}

impl<F> LayoutGridContainer for Pass<'_, F>
where
    F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
{
    type GridContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_grid_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }
    fn get_grid_child_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    fn set_detailed_grid_info(&mut self, id: NodeId, info: DetailedGridInfo) {
        self.results
            .grids
            .insert(id, DetailedLayoutInfo::Grid(Box::new(info)));
    }
}

impl<F> LayoutContainingBlock for Pass<'_, F>
where
    F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &Style) -> LayoutOutput,
{
    type OofItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_oof_item_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    fn clear_hoisted_children(&mut self, id: NodeId) {
        if let Some(children) = self.results.hoisted.get_mut(&id) {
            children.clear();
        }
    }

    fn add_hoisted_children(&mut self, id: NodeId, children: &[NodeId]) {
        if !children.is_empty() {
            self.results
                .hoisted
                .entry(id)
                .or_default()
                .extend_from_slice(children);
        }
    }

    fn get_detailed_layout_info(&self, id: NodeId) -> &DetailedLayoutInfo {
        self.results
            .grids
            .get(&id)
            .unwrap_or(&DetailedLayoutInfo::None)
    }
}

impl<F> RoundTree for Pass<'_, F> {
    fn get_unrounded_layout(&self, id: NodeId) -> Layout {
        self.results
            .unrounded
            .get(&id)
            .copied()
            .unwrap_or_else(|| *self.tree.unrounded_layout(id))
    }

    fn set_final_layout(&mut self, id: NodeId, layout: &Layout) {
        self.results.rounded.insert(id, *layout);
    }

    fn is_out_of_flow(&self, id: NodeId) -> bool {
        let style = self.style(id);
        style.position.is_out_of_flow() && style.display != Display::None
    }

    fn hoisted_child_count(&self, id: NodeId) -> usize {
        self.results.hoisted.get(&id).map_or(0, Vec::len)
    }

    fn get_hoisted_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.results.hoisted[&id][index]
    }
}
