//! Opt-in intrinsic measurements of retained native subtrees.
use super::*;
use taffy::{LayoutInput, LayoutOutput, NodeId, Style as TaffyStyle};

/// Border-box inline sizes of a subtree under an indefinite containing block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntrinsicInlineSizes {
    pub min_content: f32,
    pub max_content: f32,
}

struct BlockSample {
    width: f32,
    height: f32,
}

pub(super) struct BlockMeasurement {
    inline_size: Option<f32>,
    sample: Option<BlockSample>,
}

impl BlockMeasurement {
    pub(super) fn height(&self) -> Option<f32> {
        self.sample.as_ref().map(|sample| sample.height)
    }
}

impl LayoutTree {
    pub(crate) fn track_intrinsic_inline_sizes(&mut self, id: ElementId, enabled: bool) -> bool {
        if enabled {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                self.intrinsic_inline_sizes.entry(id)
            {
                entry.insert(None);
                true
            } else {
                false
            }
        } else {
            self.intrinsic_inline_sizes.remove(&id).is_some()
        }
    }

    pub(super) fn refresh_intrinsic_inline_sizes<F>(
        &mut self,
        measure: &mut F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &TaffyStyle) -> LayoutOutput,
    {
        for (&id, sizes) in &mut self.intrinsic_inline_sizes {
            if sizes.is_none() || self.tree.dirty(id.0)? {
                *sizes = Some(self.projection.intrinsic_inline_sizes(
                    &mut self.tree,
                    &self.window_roots.children,
                    id.0,
                    &mut *measure,
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn track_intrinsic_block_size(&mut self, id: ElementId, enabled: bool) -> bool {
        if enabled {
            self.set_intrinsic_block_query(id, None)
        } else {
            self.intrinsic_block_sizes.remove(&id).is_some()
        }
    }

    pub(crate) fn track_intrinsic_block_size_at_width(
        &mut self,
        id: ElementId,
        width: f32,
    ) -> bool {
        self.set_intrinsic_block_query(id, Some(width))
    }

    fn set_intrinsic_block_query(&mut self, id: ElementId, inline_size: Option<f32>) -> bool {
        if self
            .intrinsic_block_sizes
            .get(&id)
            .is_some_and(|query| query.inline_size == inline_size)
        {
            return false;
        }
        self.intrinsic_block_sizes.insert(
            id,
            BlockMeasurement {
                inline_size,
                sample: None,
            },
        );
        true
    }

    pub(super) fn invalidate_intrinsic_block_sizes(&mut self) -> anyhow::Result<()> {
        for (&id, query) in &mut self.intrinsic_block_sizes {
            if query.sample.is_some() && self.tree.dirty(id.0)? {
                query.sample = None;
            }
        }
        Ok(())
    }

    pub(super) fn refresh_intrinsic_block_sizes<F>(&mut self, measure: &mut F) -> anyhow::Result<()>
    where
        F: FnMut(LayoutInput, NodeId, Option<&mut MeasureContext>, &TaffyStyle) -> LayoutOutput,
    {
        for (&id, query) in &mut self.intrinsic_block_sizes {
            let width = if let Some(width) = query.inline_size {
                width
            } else {
                self.projection
                    .layout(id.0)
                    .unwrap_or(self.tree.layout(id.0)?)
                    .size
                    .width
            };
            if query
                .sample
                .as_ref()
                .is_none_or(|value| value.width != width)
            {
                let height = self.projection.intrinsic_block_size(
                    &mut self.tree,
                    &self.window_roots.children,
                    id.0,
                    width,
                    &mut *measure,
                );
                query.sample = Some(BlockSample { width, height });
            }
        }
        Ok(())
    }
}
