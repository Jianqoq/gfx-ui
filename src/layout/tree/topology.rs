use super::*;

impl LayoutTree {
    pub fn add_child(&mut self, parent: ElementId, child: ElementId) -> anyhow::Result<()> {
        self.ensure_candidate_node(parent)?;
        self.ensure_candidate_node(child)?;
        let parent_node = self.node(parent)?;
        let child_node = self.node(child)?;
        anyhow::ensure!(parent != child, "layout node cannot be its own child");
        // A leaf cannot contain a distinct destination parent. This keeps normal leaf creation
        // linear in node count while still rejecting branch reparenting cycles.
        if child_node.child_ids().next().is_some() {
            anyhow::ensure!(
                !parent_node
                    .ancestors()
                    .any(|ancestor| ancestor.id() == child),
                "layout child attachment would introduce a cycle"
            );
        }
        let previous_parent = child_node.parent().map(LayoutNode::id);
        if previous_parent == Some(parent) {
            return Ok(());
        }
        if !self.item_placements.is_empty() || !self.authored_children.is_empty() {
            let mut children = self.children(parent)?;
            children.push(child);
            return self.set_children_unchecked(parent, &children);
        }
        // Root fix: Taffy add_child does not detach an existing parent. Retaining that old
        // reference visits one node from two parents and breaks immutable ancestry guarantees.
        if let Some(previous) = previous_parent {
            let tab_position = self.tab_position_after_detach(child);
            self.tree.remove_child(previous.0, child.0)?;
            if let Some(update) = tab_position {
                update.publish();
            }
        }
        self.tree.add_child(parent.0, child.0)?;
        self.advance_structure_generation();
        Ok(())
    }

    pub fn set_children(
        &mut self,
        parent: ElementId,
        children: &[ElementId],
    ) -> anyhow::Result<()> {
        self.ensure_candidate_node(parent)?;
        let node = self.node(parent)?;
        if node.child_ids().eq(children.iter().copied()) {
            return Ok(());
        }
        let mut unique = FxHashSet::with_capacity_and_hasher(children.len(), Default::default());
        let mut has_branch = false;
        for &child in children {
            self.ensure_candidate_node(child)?;
            has_branch |= self.node(child)?.child_ids().next().is_some();
            anyhow::ensure!(unique.insert(child), "layout children must be unique");
        }
        anyhow::ensure!(
            !unique.contains(&parent),
            "layout node cannot be its own child"
        );
        if has_branch {
            anyhow::ensure!(
                !node
                    .ancestors()
                    .skip(1)
                    .any(|ancestor| unique.contains(&ancestor.id())),
                "layout child replacement would introduce a cycle"
            );
        }
        self.set_children_unchecked(parent, children)
    }

    pub(super) fn set_children_unchecked(
        &mut self,
        parent: ElementId,
        children: &[ElementId],
    ) -> anyhow::Result<()> {
        let changed = self.node(parent)?.child_ids().ne(children.iter().copied());
        if !changed {
            return Ok(());
        }
        let tab_position = self.tab_position_after_children(parent, children);
        self.publish_ordered_children(parent, children)?;
        if let Some(update) = tab_position {
            update.publish();
        }
        self.advance_structure_generation();
        Ok(())
    }

    pub fn remove_child(&mut self, parent: ElementId, child: ElementId) -> anyhow::Result<()> {
        self.ensure_candidate_node(parent)?;
        self.ensure_candidate_node(child)?;
        self.node(parent)?;
        let actual_parent = self.node(child)?.parent().map(LayoutNode::id);
        anyhow::ensure!(
            actual_parent == Some(parent),
            "layout child does not belong to this parent"
        );
        let tab_position = self.tab_position_after_detach(child);
        self.tree.remove_child(parent.0, child.0)?;
        if let Some(update) = tab_position {
            update.publish();
        }
        self.forget_projected_child(parent, child);
        self.advance_structure_generation();
        Ok(())
    }

    pub fn set_taffy_style(&mut self, id: ElementId, style: taffy::Style) -> anyhow::Result<()> {
        let previous = self.node(id)?.style();
        let authored = self.child_sizes.authored(id).unwrap_or(previous.size);
        let [left, right] = self
            .child_horizontal_margins
            .authored(id)
            .unwrap_or([previous.margin.left, previous.margin.right]);
        let mut explicit = self.explicit_layout.get(&id).copied().unwrap_or_default();
        explicit.width |= authored.width != style.size.width;
        explicit.horizontal_margins[0] |= left != style.margin.left;
        explicit.horizontal_margins[1] |= right != style.margin.right;
        self.set_taffy_style_with_priorities(id, style, explicit)
    }

    pub(super) fn set_taffy_style_with_priorities(
        &mut self,
        id: ElementId,
        mut style: taffy::Style,
        explicit: ExplicitLayout,
    ) -> anyhow::Result<()> {
        self.ensure_candidate_node(id)?;
        let previous = self.node(id)?.style();
        let display_changed = previous.display != style.display;
        let flow_changed = previous.position != style.position;
        if explicit != ExplicitLayout::default() {
            self.explicit_layout.insert(id, explicit);
        } else {
            self.explicit_layout.remove(&id);
        }
        self.child_alignments.project(id, &mut style, explicit);
        self.child_sizes.project(id, &mut style, explicit);
        self.child_horizontal_margins
            .project(id, &mut style, explicit);
        self.inflexible_children.project(id, &mut style, explicit);
        // A visibility-only update can republish an identical Taffy style. A newly
        // committed candidate is covered by the topology revision.
        if self.candidate.is_none() && self.node(id)?.style() != &style {
            self.hit_layout_generation = self.hit_layout_generation.wrapping_add(1);
        }
        self.tree.set_style(id.0, style)?;
        if flow_changed {
            self.flow_generation = self.flow_generation.wrapping_add(1);
        }
        if display_changed {
            self.refresh_layout_order(id)?;
        }
        Ok(())
    }
}
