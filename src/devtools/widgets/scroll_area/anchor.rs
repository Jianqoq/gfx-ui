use fxhash::FxHashMap;
use gfx_ui::{ids::ElementId, layout::LayoutTree};

use super::{ScrollAnchor, ScrollAxes};

#[derive(Clone, Copy, Debug)]
struct LayoutNode {
    id: ElementId,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    depth: usize,
    order: usize,
}

#[derive(Clone, Copy, Debug)]
struct AnchorSnapshot {
    id: ElementId,
    viewport_position: f32,
}

#[derive(Default)]
struct AxisAnchor {
    captured: bool,
    observed_offset: f32,
    snapshots: Vec<AnchorSnapshot>,
}

impl AxisAnchor {
    fn capture(
        &mut self,
        mode: ScrollAnchor,
        nodes: &[LayoutNode],
        horizontal: bool,
        offset: f32,
        viewport_start: f32,
        viewport_extent: f32,
    ) {
        self.captured = true;
        self.observed_offset = offset;
        self.snapshots.clear();
        match mode {
            ScrollAnchor::Disabled => {}
            ScrollAnchor::Element(id) => {
                if let Some(node) = nodes.iter().find(|node| node.id == id) {
                    self.snapshots.push(AnchorSnapshot {
                        id,
                        viewport_position: axis_start(node, horizontal) - viewport_start - offset,
                    });
                }
            }
            ScrollAnchor::Automatic => {
                let leading = viewport_start + offset;
                let trailing = leading + viewport_extent;
                let mut visible: Vec<_> = nodes
                    .iter()
                    .filter(|node| node.depth > 0)
                    .filter(|node| {
                        let start = axis_start(node, horizontal);
                        let end = start + axis_extent(node, horizontal);
                        end > leading && start < trailing
                    })
                    .collect();
                visible.sort_by(|a, b| {
                    let a_start = axis_start(a, horizontal);
                    let b_start = axis_start(b, horizontal);
                    let a_distance = if a_start <= leading {
                        0.0
                    } else {
                        a_start - leading
                    };
                    let b_distance = if b_start <= leading {
                        0.0
                    } else {
                        b_start - leading
                    };
                    a_distance
                        .total_cmp(&b_distance)
                        .then_with(|| b.depth.cmp(&a.depth))
                        .then_with(|| a.order.cmp(&b.order))
                });
                self.snapshots
                    .extend(visible.into_iter().map(|node| AnchorSnapshot {
                        id: node.id,
                        viewport_position: axis_start(node, horizontal) - viewport_start - offset,
                    }));
            }
        }
    }
}

pub(super) struct AnchorLayout {
    nodes: Vec<LayoutNode>,
    positions: FxHashMap<ElementId, usize>,
}

impl AnchorLayout {
    pub(super) fn collect(tree: &LayoutTree, root: ElementId) -> anyhow::Result<Self> {
        let mut nodes = Vec::new();
        collect_nodes(tree, root, (0.0, 0.0), 0, &mut nodes)?;
        let positions = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index))
            .collect();
        Ok(Self { nodes, positions })
    }
}

pub(super) struct AnchorState {
    mode: ScrollAnchor,
    mode_capture_pending: bool,
    horizontal: AxisAnchor,
    vertical: AxisAnchor,
}

impl Default for AnchorState {
    fn default() -> Self {
        Self {
            mode: ScrollAnchor::Automatic,
            mode_capture_pending: false,
            horizontal: AxisAnchor::default(),
            vertical: AxisAnchor::default(),
        }
    }
}

impl AnchorState {
    pub(super) fn mode(&self) -> ScrollAnchor {
        self.mode
    }

    pub(super) fn set_mode(&mut self, mode: ScrollAnchor) {
        if self.mode != mode {
            self.mode = mode;
            self.mode_capture_pending = mode != ScrollAnchor::Disabled;
            self.horizontal = AxisAnchor::default();
            self.vertical = AxisAnchor::default();
        }
    }

    pub(super) fn mode_capture_pending(&self) -> bool {
        self.mode_capture_pending
    }

    pub(super) fn finish_mode_capture(&mut self) {
        self.mode_capture_pending = false;
    }

    pub(super) fn tracks_layout(&self, axes: ScrollAxes, offset: (f32, f32)) -> bool {
        match self.mode {
            ScrollAnchor::Disabled => false,
            ScrollAnchor::Element(_) => axes.horizontal() || axes.vertical(),
            ScrollAnchor::Automatic => {
                (axes.horizontal() && offset.0 > 0.0) || (axes.vertical() && offset.1 > 0.0)
            }
        }
    }

    pub(super) fn needs_capture(&self, axes: ScrollAxes, offset: (f32, f32)) -> bool {
        (axes.horizontal()
            && (!self.horizontal.captured || self.horizontal.observed_offset != offset.0))
            || (axes.vertical()
                && (!self.vertical.captured || self.vertical.observed_offset != offset.1))
    }

    pub(super) fn desired_offset(
        &self,
        layout: &AnchorLayout,
        axes: ScrollAxes,
        current: (f32, f32),
        viewport_start: (f32, f32),
    ) -> (Option<f32>, Option<f32>) {
        (
            if axes.horizontal() {
                desired_axis_offset(
                    &self.horizontal,
                    self.mode,
                    layout,
                    true,
                    current.0,
                    viewport_start.0,
                )
            } else {
                None
            },
            if axes.vertical() {
                desired_axis_offset(
                    &self.vertical,
                    self.mode,
                    layout,
                    false,
                    current.1,
                    viewport_start.1,
                )
            } else {
                None
            },
        )
    }

    pub(super) fn capture(
        &mut self,
        layout: &AnchorLayout,
        axes: ScrollAxes,
        offset: (f32, f32),
        viewport_start: (f32, f32),
        viewport_extent: (f32, f32),
    ) {
        self.horizontal.capture(
            if axes.horizontal() {
                self.mode
            } else {
                ScrollAnchor::Disabled
            },
            &layout.nodes,
            true,
            offset.0,
            viewport_start.0,
            viewport_extent.0,
        );
        self.vertical.capture(
            if axes.vertical() {
                self.mode
            } else {
                ScrollAnchor::Disabled
            },
            &layout.nodes,
            false,
            offset.1,
            viewport_start.1,
            viewport_extent.1,
        );
    }
}

fn desired_axis_offset(
    anchor: &AxisAnchor,
    mode: ScrollAnchor,
    layout: &AnchorLayout,
    horizontal: bool,
    current_offset: f32,
    viewport_start: f32,
) -> Option<f32> {
    if anchor.snapshots.is_empty() || anchor.observed_offset != current_offset {
        return None;
    }
    if mode == ScrollAnchor::Automatic && current_offset <= 0.0 {
        return None;
    }
    anchor.snapshots.iter().find_map(|snapshot| {
        let node = &layout.nodes[*layout.positions.get(&snapshot.id)?];
        Some(axis_start(node, horizontal) - viewport_start - snapshot.viewport_position)
    })
}

fn collect_nodes(
    tree: &LayoutTree,
    id: ElementId,
    parent_origin: (f32, f32),
    depth: usize,
    nodes: &mut Vec<LayoutNode>,
) -> anyhow::Result<()> {
    if !tree.get_visible(id)? {
        return Ok(());
    }
    let layout = tree.layout(id)?;
    let origin = (
        parent_origin.0 + layout.location.x,
        parent_origin.1 + layout.location.y,
    );
    let order = nodes.len();
    nodes.push(LayoutNode {
        id,
        x: origin.0,
        y: origin.1,
        width: layout.size.width.max(0.0),
        height: layout.size.height.max(0.0),
        depth,
        order,
    });
    for child in tree.children(id)? {
        collect_nodes(tree, child, origin, depth + 1, nodes)?;
    }
    Ok(())
}

fn axis_start(node: &LayoutNode, horizontal: bool) -> f32 {
    if horizontal { node.x } else { node.y }
}

fn axis_extent(node: &LayoutNode, horizontal: bool) -> f32 {
    if horizontal { node.width } else { node.height }
}

#[cfg(test)]
mod tests;
