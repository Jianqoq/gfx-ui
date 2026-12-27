//! Authored percentage sizes in an explicitly indefinite block containing box.
use rustc_hash::{FxHashMap, FxHashSet};
use taffy::{
    Dimension, ExpandedDimension, ExpandedLengthPercentageAuto, LengthPercentageAuto, NodeId,
    Style, TaffyError, TaffyTree,
};

use crate::layout::measure::MeasureContext;

use super::children;

fn percentage_heights(style: &Style) -> [bool; 3] {
    [
        matches!(style.size.height.expand(), ExpandedDimension::Percent(_)),
        matches!(
            style.min_size.height.expand(),
            ExpandedLengthPercentageAuto::Percent(_)
        ),
        matches!(
            style.max_size.height.expand(),
            ExpandedLengthPercentageAuto::Percent(_)
        ),
    ]
}

pub(in crate::layout::tree) fn has_block_size_percentage(style: &Style) -> bool {
    percentage_heights(style).into_iter().any(|value| value)
}

#[derive(Default)]
pub(super) struct BlockBases {
    indefinite: FxHashSet<NodeId>,
    pub(super) styles: FxHashMap<NodeId, Style>,
}

impl BlockBases {
    pub(super) fn set(&mut self, id: NodeId, indefinite: bool) -> bool {
        if indefinite {
            self.indefinite.insert(id)
        } else {
            self.indefinite.remove(&id)
        }
    }

    pub(super) fn remove(&mut self, id: NodeId) {
        self.indefinite.remove(&id);
        self.styles.remove(&id);
    }

    pub(super) fn reconcile(
        &mut self,
        tree: &mut TaffyTree<MeasureContext>,
        physical_children: &FxHashMap<NodeId, Vec<NodeId>>,
    ) -> Result<(), TaffyError> {
        if self.indefinite.is_empty() && self.styles.is_empty() {
            return Ok(());
        }
        let mut next = FxHashMap::default();
        for &owner in &self.indefinite {
            for id in children(tree, physical_children, owner) {
                let style = tree.style(id)?;
                if style.position.is_out_of_flow() {
                    continue;
                }
                let [height, minimum, maximum] = percentage_heights(style);
                if !(height || minimum || maximum) {
                    continue;
                }
                let mut style = style.clone();
                if height {
                    style.size.height = Dimension::auto();
                }
                if minimum {
                    style.min_size.height = LengthPercentageAuto::auto();
                }
                if maximum {
                    style.max_size.height = LengthPercentageAuto::auto();
                }
                next.insert(id, style);
            }
        }
        for (&id, style) in &next {
            if self.styles.get(&id) != Some(style) {
                tree.mark_dirty(id)?;
            }
        }
        for id in self.styles.keys() {
            if !next.contains_key(id) {
                tree.mark_dirty(*id)?;
            }
        }
        self.styles = next;
        Ok(())
    }
}
