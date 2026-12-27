//! Anonymous formatting boxes belong to the physical layout pass, never native ownership.
use super::{Layout, MeasureContext, NodeId, Style, TaffyTree};
use rustc_hash::FxHashMap;
use taffy::{
    AlignItems, CacheTree, Dimension, Display, FlexDirection, FlexWrap, LengthPercentageAuto,
    Position, TaffyError, TraversePartialTree,
};

/// Formatting policy for in-flow inline runs within a native block container.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockInlineLayout {
    /// Allow the inline items in a run to flow onto multiple rows.
    pub wrap: bool,
    /// Minimum height of one anonymous run box, in logical pixels.
    pub minimum_run_height: f32,
}

#[derive(Default)]
pub(super) struct InlineRuns {
    owners: FxHashMap<NodeId, Owner>,
    pub children: FxHashMap<NodeId, Vec<NodeId>>,
    pub item_styles: FxHashMap<NodeId, Style>,
    pub flattened: FxHashMap<NodeId, Layout>,
    pub retired: Vec<NodeId>,
}

struct Owner {
    policy: BlockInlineLayout,
    runs: Vec<NodeId>,
}

impl InlineRuns {
    pub fn set(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        id: NodeId,
        policy: Option<BlockInlineLayout>,
    ) -> Result<bool, TaffyError> {
        if self.owners.get(&id).map(|owner| owner.policy) == policy {
            return Ok(false);
        }
        if let Some(policy) = policy {
            self.owners
                .entry(id)
                .and_modify(|owner| owner.policy = policy)
                .or_insert_with(|| Owner {
                    policy,
                    runs: Vec::new(),
                });
        } else {
            self.remove(tree, id)?;
        }
        tree.mark_dirty(id)?;
        Ok(true)
    }

    pub fn remove(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        id: NodeId,
    ) -> Result<(), TaffyError> {
        self.flattened.remove(&id);
        self.item_styles.remove(&id);
        if let Some(owner) = self.owners.remove(&id) {
            self.children.remove(&id);
            for run in owner.runs {
                if let Some(previous) = self.children.remove(&run) {
                    for child in previous {
                        self.flattened.remove(&child);
                        self.item_styles.remove(&child);
                    }
                }
                tree.remove(run)?;
                self.retired.push(run);
            }
        }
        Ok(())
    }

    pub fn prepare(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        window_children: &FxHashMap<NodeId, Vec<NodeId>>,
        block_styles: &FxHashMap<NodeId, Style>,
    ) -> Result<(), TaffyError> {
        for (&id, owner) in &mut self.owners {
            if !tree.dirty(id)? {
                continue;
            }
            // Virtual flows have no native children attached to them. Their caches do
            // not receive the dirty signal sent up the real tree by a child edit.
            for &run in &owner.runs {
                if let Some(previous) = self.children.remove(&run) {
                    for child in previous {
                        self.item_styles.remove(&child);
                    }
                }
                tree.cache_clear(run);
            }
            self.children.remove(&id);
            let parent = tree.style(id)?;
            let run_style = Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                flex_wrap: if owner.policy.wrap {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                },
                position: Position::Static,
                direction: parent.direction,
                justify_content: parent.justify_content,
                align_items: AlignItems::BASELINE,
                min_size: taffy::Size {
                    width: LengthPercentageAuto::auto(),
                    height: LengthPercentageAuto::length(owner.policy.minimum_run_height),
                },
                ..Default::default()
            };
            let mut used = 0;
            if matches!(parent.display, Display::Block | Display::FlowRoot) {
                let native: Vec<_> = match window_children.get(&id) {
                    Some(children) => children.clone(),
                    None => tree.child_ids(id).collect(),
                };
                let items: Vec<_> = native
                    .into_iter()
                    .map(|child| {
                        let style = tree.style(child)?;
                        let kind =
                            if style.position.is_out_of_flow() || style.display == Display::None {
                                Item::OutOfFlow
                            } else if matches!(style.display, Display::Block | Display::FlowRoot) {
                                Item::Block
                            } else {
                                Item::Inline
                            };
                        Ok((child, kind))
                    })
                    .collect::<Result<_, TaffyError>>()?;
                if items.iter().any(|(_, kind)| *kind == Item::Inline) {
                    let mut projected = Vec::with_capacity(items.len());
                    let mut current = None;
                    for (child, kind) in items {
                        match kind {
                            Item::Block => {
                                current = None;
                                projected.push(child);
                            }
                            // Explicit positioning still uses the native containing block.
                            // Hidden and out-of-flow siblings do not split an inline run.
                            Item::OutOfFlow => projected.push(child),
                            Item::Inline => {
                                let run = if let Some(run) = current {
                                    run
                                } else {
                                    let run = if let Some(&run) = owner.runs.get(used) {
                                        if tree.style(run)? != &run_style {
                                            tree.set_style(run, run_style.clone())?;
                                        }
                                        run
                                    } else {
                                        let run = tree.new_leaf(run_style.clone())?;
                                        owner.runs.push(run);
                                        run
                                    };
                                    used += 1;
                                    current = Some(run);
                                    projected.push(run);
                                    run
                                };
                                let style = block_styles.get(&child).unwrap_or(tree.style(child)?);
                                let text_can_wrap = owner.policy.wrap
                                    && matches!(
                                        tree.get_node_context(child),
                                        Some(MeasureContext::Text(_))
                                    );
                                let shrink = if text_can_wrap {
                                    style.flex_shrink
                                } else {
                                    0.0
                                };
                                // The anonymous row implements inline flow. Flex item sizing
                                // authored on the inline box is not part of that calculation.
                                if style.flex_grow != 0.0
                                    || style.flex_shrink != shrink
                                    || !style.flex_basis.is_auto()
                                {
                                    let mut style = style.clone();
                                    style.flex_grow = 0.0;
                                    style.flex_shrink = shrink;
                                    style.flex_basis = Dimension::auto();
                                    self.item_styles.insert(child, style);
                                }
                                self.children.entry(run).or_default().push(child);
                            }
                        }
                    }
                    self.children.insert(id, projected);
                }
            }
            for run in owner.runs.drain(used..) {
                tree.remove(run)?;
                self.retired.push(run);
            }
        }
        Ok(())
    }

    pub fn flatten(&mut self, layouts: &FxHashMap<NodeId, Layout>) {
        self.flattened.clear();
        for owner in self.owners.values() {
            for run in &owner.runs {
                let (Some(row), Some(children)) = (layouts.get(run), self.children.get(run)) else {
                    continue;
                };
                for child in children {
                    if let Some(mut layout) = layouts.get(child).copied() {
                        layout.location.x += row.location.x;
                        layout.location.y += row.location.y;
                        self.flattened.insert(*child, layout);
                    }
                }
            }
        }
    }
}

#[derive(PartialEq, Eq)]
enum Item {
    Inline,
    Block,
    OutOfFlow,
}
