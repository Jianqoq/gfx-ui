//! Placement order is independent from authored ownership, semantics and keyboard order.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Placement {
    pub order: i32,
    pub slot: LayoutSlot,
}
impl LayoutTree {
    /// Stable ascending order in flex/grid. Generated slots break ties before authored order.
    pub fn set_layout_order(&mut self, id: ElementId, order: i32) -> anyhow::Result<()> {
        let placement = Placement {
            order,
            ..self.placement(id)?
        };
        self.set_placement(id, placement)
    }
    pub fn layout_order(&self, id: ElementId) -> anyhow::Result<i32> {
        Ok(self.placement(id)?.order)
    }
    /// Generated slots flank equal-order content, including in ordinary block flow.
    pub fn set_layout_slot(&mut self, id: ElementId, slot: LayoutSlot) -> anyhow::Result<()> {
        let placement = Placement {
            slot,
            ..self.placement(id)?
        };
        self.set_placement(id, placement)
    }
    pub fn layout_slot(&self, id: ElementId) -> anyhow::Result<LayoutSlot> {
        Ok(self.placement(id)?.slot)
    }
    fn placement(&self, id: ElementId) -> anyhow::Result<Placement> {
        self.node(id)?;
        Ok(self.item_placements.get(&id).copied().unwrap_or_default())
    }
    fn set_placement(&mut self, id: ElementId, placement: Placement) -> anyhow::Result<()> {
        self.ensure_candidate_node(id)?;
        if self.placement(id)? == placement {
            return Ok(());
        }
        let parent = self.node(id)?.parent().map(LayoutNode::id);
        if let Some(parent) = parent {
            self.ensure_candidate_node(parent)?;
        }
        if placement == Placement::default() {
            self.item_placements.remove(&id);
        } else {
            self.item_placements.insert(id, placement);
        }
        if let Some(parent) = parent {
            self.refresh_layout_order(parent)?;
        }
        Ok(())
    }
    /// Publish the authored Taffy style and native layout declarations together.
    pub fn set_widget_style(&mut self, id: ElementId, style: &Style) -> anyhow::Result<()> {
        self.set_projected_widget_style(id, style, |_| {})
    }

    pub(crate) fn set_projected_widget_style(
        &mut self,
        id: ElementId,
        style: &Style,
        project: impl FnOnce(&mut taffy::Style),
    ) -> anyhow::Result<()> {
        let mut layout = style.to_taffy_style();
        project(&mut layout);
        self.set_taffy_style_with_priorities(id, layout, style.explicit_layout())?;
        self.projection
            .set_contained(id.0, style.contain_inline_size.get());
        self.set_placement(
            id,
            Placement {
                order: style.layout_order.get(),
                slot: style.layout_slot.get(),
            },
        )
    }

    pub(super) fn refresh_layout_order(&mut self, parent: ElementId) -> anyhow::Result<()> {
        if self.item_placements.is_empty() && self.authored_children.is_empty() {
            return Ok(());
        }
        let children = self.children(parent)?;
        self.publish_ordered_children(parent, &children)
    }

    pub(super) fn publish_ordered_children(
        &mut self,
        parent: ElementId,
        authored: &[ElementId],
    ) -> anyhow::Result<()> {
        let display = self.node(parent)?.style().display;
        let projected = if !self.item_placements.is_empty()
            && authored
                .iter()
                .any(|id| self.item_placements.contains_key(id))
        {
            let mut ordered = authored.to_vec();
            let numeric = matches!(display, taffy::Display::Flex | taffy::Display::Grid);
            ordered.sort_by_key(|id| {
                let placement = self.item_placements.get(id).copied().unwrap_or_default();
                (if numeric { placement.order } else { 0 }, placement.slot)
            });
            (ordered != authored).then_some(ordered)
        } else {
            None
        };
        let visual = projected.as_deref().unwrap_or(authored);
        // Reparenting must also retire a moved child's old authored-order entry. Ordinary trees
        // allocate nothing here; only parents with a real projection need this side bookkeeping.
        let moved: Vec<_> = if self.authored_children.is_empty() {
            Vec::new()
        } else {
            authored
                .iter()
                .filter_map(|&id| {
                    self.tree
                        .parent(id.0)
                        .map(ElementId)
                        .filter(|&old| old != parent && self.authored_children.contains_key(&old))
                        .map(|old| (old, id))
                })
                .collect()
        };
        if self
            .tree
            .child_ids(parent.0)
            .map(ElementId)
            .ne(visual.iter().copied())
        {
            // ElementId is repr(transparent) over NodeId. Taffy still owns the only ancestry tree.
            let visual = unsafe { std::mem::transmute::<&[ElementId], &[taffy::NodeId]>(visual) };
            self.tree.set_children(parent.0, visual)?;
            self.window_roots.topology_changed();
        }
        if projected.is_some() {
            let retained = self.authored_children.entry(parent).or_default();
            if retained.as_slice() != authored {
                retained.clear();
                retained.extend_from_slice(authored);
            }
        } else {
            self.authored_children.remove(&parent);
        }
        for (old, child) in moved {
            self.forget_projected_child(old, child);
        }
        Ok(())
    }

    pub(super) fn forget_projected_child(&mut self, parent: ElementId, child: ElementId) {
        let Some(authored) = self.authored_children.get_mut(&parent) else {
            return;
        };
        authored.retain(|&id| id != child);
        if self
            .tree
            .child_ids(parent.0)
            .map(ElementId)
            .eq(authored.iter().copied())
        {
            self.authored_children.remove(&parent);
        }
    }
}
