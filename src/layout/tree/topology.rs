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
            self.tree.remove_child(previous.0, child.0)?;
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
        self.publish_ordered_children(parent, children)?;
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
        self.tree.remove_child(parent.0, child.0)?;
        self.forget_projected_child(parent, child);
        self.advance_structure_generation();
        Ok(())
    }

    pub fn set_taffy_style(
        &mut self,
        id: ElementId,
        mut style: taffy::Style,
    ) -> anyhow::Result<()> {
        self.ensure_candidate_node(id)?;
        let display_changed = self.node(id)?.style().display != style.display;
        self.child_alignments.project(id, &mut style);
        self.tree.set_style(id.0, style)?;
        if display_changed {
            self.refresh_layout_order(id)?;
        }
        Ok(())
    }
}
