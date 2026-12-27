//! Sparse physical layout projection. Taffy still owns the only logical ancestry.
use super::*;

#[derive(Default)]
pub(super) struct WindowRoots {
    ids: FxHashSet<taffy::NodeId>,
    generation: u64,
    pub children: FxHashMap<taffy::NodeId, Vec<taffy::NodeId>>,
    pub active: Vec<taffy::NodeId>,
    requested: Option<taffy::NodeId>,
    dirty: bool,
}
impl WindowRoots {
    pub fn topology_changed(&mut self) {
        self.dirty |= !self.ids.is_empty() || !self.children.is_empty();
    }
    pub fn remove(&mut self, id: ElementId) {
        if self.ids.remove(&id.0) {
            self.generation = self.generation.wrapping_add(1);
        }
        self.topology_changed();
    }
    pub fn reconcile(&mut self, tree: &TaffyTree<MeasureContext>, root: ElementId) {
        let topology_changed = self.dirty;
        if topology_changed {
            self.children.clear();
            for &id in &self.ids {
                if let Some(parent) = tree.parent(id) {
                    self.children.entry(parent).or_insert_with(|| {
                        tree.child_ids(parent)
                            .filter(|child| !self.ids.contains(child))
                            .collect()
                    });
                }
            }
            self.dirty = false;
        }
        if topology_changed || self.requested != Some(root.0) {
            self.active.clear();
            for &id in &self.ids {
                if id == root.0 {
                    continue;
                }
                let mut parent = tree.parent(id);
                while let Some(ancestor) = parent {
                    if ancestor == root.0 {
                        self.active.push(id);
                        break;
                    }
                    parent = tree.parent(ancestor);
                }
            }
            self.requested = Some(root.0);
        }
    }
}
impl LayoutTree {
    /// Opt into an independent viewport layout without changing ownership/event ancestry.
    pub(crate) fn set_window_layout_root(
        &mut self,
        id: ElementId,
        enabled: bool,
    ) -> anyhow::Result<bool> {
        self.node(id)?;
        self.ensure_candidate_node(id)?;
        if self.window_roots.ids.contains(&id.0) == enabled {
            return Ok(false);
        }
        // Changing physical membership invalidates the former containing block as well as the root.
        self.tree.mark_dirty(id.0)?;
        if enabled {
            self.window_roots.ids.insert(id.0);
        } else {
            self.window_roots.ids.remove(&id.0);
        }
        self.window_roots.dirty = true;
        self.window_roots.generation = self.window_roots.generation.wrapping_add(1);
        Ok(true)
    }
    pub fn is_window_layout_root(&self, id: ElementId) -> bool {
        self.window_roots.ids.contains(&id.0)
    }

    pub(crate) fn local_ancestor_ids(
        &self,
        target: Option<ElementId>,
    ) -> impl Iterator<Item = ElementId> + '_ {
        std::iter::successors(target.and_then(|id| self.node(id).ok()), |node| {
            if self.is_window_layout_root(node.id()) {
                None
            } else {
                node.parent()
            }
        })
        .map(|node| node.id())
    }

    pub(crate) fn window_layout_generation(&self) -> u64 {
        self.window_roots.generation
    }
}
