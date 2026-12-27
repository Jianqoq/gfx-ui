use gfx_ui::{ids::ElementId, layout::LayoutTree};
use rustc_hash::FxHashMap;

#[derive(Clone, Copy, Debug)]
struct LayoutNode {
    id: ElementId,
    y: f32,
    height: f32,
    depth: usize,
}

#[derive(Clone, Copy, Debug)]
struct AnchorSnapshot {
    id: ElementId,
    viewport_position: f32,
}

#[derive(Default)]
pub(super) struct AnchorState {
    observed_offset: Option<f32>,
    snapshots: Vec<AnchorSnapshot>,
}

impl AnchorState {
    pub(super) fn needs_capture(&self, offset: f32) -> bool {
        self.observed_offset != Some(offset)
    }

    pub(super) fn capture(&mut self, layout: &AnchorLayout, offset: f32, top: f32, height: f32) {
        self.observed_offset = Some(offset);
        self.snapshots.clear();
        let leading = top + offset;
        let trailing = leading + height;
        let mut visible: Vec<_> = layout
            .nodes
            .iter()
            .filter(|node| node.depth > 0 && node.y + node.height > leading && node.y < trailing)
            .collect();
        // Prefer the deepest node crossing the leading edge, then the nearest surviving
        // sibling. Stable sorting preserves tree order for ties.
        visible.sort_by(|a, b| {
            let distance = |node: &LayoutNode| (node.y - leading).max(0.0);
            distance(a)
                .total_cmp(&distance(b))
                .then_with(|| b.depth.cmp(&a.depth))
        });
        self.snapshots
            .extend(visible.into_iter().map(|node| AnchorSnapshot {
                id: node.id,
                viewport_position: node.y - top - offset,
            }));
    }

    pub(super) fn desired_offset(
        &self,
        layout: &AnchorLayout,
        offset: f32,
        top: f32,
    ) -> Option<f32> {
        if offset <= 0.0 || self.needs_capture(offset) {
            return None;
        }
        self.snapshots.iter().find_map(|snapshot| {
            let node = &layout.nodes[*layout.positions.get(&snapshot.id)?];
            Some(node.y - top - snapshot.viewport_position)
        })
    }
}

pub(super) struct AnchorLayout {
    nodes: Vec<LayoutNode>,
    positions: FxHashMap<ElementId, usize>,
}

impl AnchorLayout {
    pub(super) fn collect(tree: &LayoutTree, root: ElementId) -> anyhow::Result<Self> {
        let mut nodes = Vec::new();
        collect_nodes(tree, root, 0.0, 0, &mut nodes)?;
        let positions = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index))
            .collect();
        Ok(Self { nodes, positions })
    }
}

fn collect_nodes(
    tree: &LayoutTree,
    id: ElementId,
    parent_y: f32,
    depth: usize,
    nodes: &mut Vec<LayoutNode>,
) -> anyhow::Result<()> {
    let node = tree.node(id)?;
    if !node.is_visible() {
        return Ok(());
    }
    let layout = node.layout();
    let y = parent_y + node.location_in_parent().y;
    nodes.push(LayoutNode {
        id,
        y,
        height: layout.size.height.max(0.0),
        depth,
    });
    for child in tree.children(id)? {
        collect_nodes(tree, child, y, depth + 1, nodes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
