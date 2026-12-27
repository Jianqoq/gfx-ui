use super::*;
use taffy::{CoreStyle, Point, Position};

/// An immutable view of a live node. The borrow prevents removal or hierarchy mutation.
#[derive(Clone, Copy)]
pub struct LayoutNode<'tree> {
    tree: &'tree LayoutTree,
    id: ElementId,
}

impl<'tree> LayoutNode<'tree> {
    pub(super) const fn new(tree: &'tree LayoutTree, id: ElementId) -> Self {
        Self { tree, id }
    }
    pub const fn id(self) -> ElementId {
        self.id
    }

    // Taffy's read accessors return Ok for a valid key and index/panic for an invalid key.
    // The single membership check in LayoutTree::node and immutable borrow establish that key
    // contract; do not add error defaults or recheck membership for each field read.
    pub fn layout(self) -> &'tree taffy::Layout {
        if let Some(layout) = self.tree.projection.layout(self.id.0) {
            return layout;
        }
        self.tree
            .tree
            .layout(self.id.0)
            .expect("a borrowed live Taffy node has a layout")
    }
    /// Layout origin relative to this node's native parent. A Taffy layout for an
    /// absolute or fixed box stores its origin relative to the containing block.
    pub fn location_in_parent(self) -> Point<f32> {
        let location = self.layout().location;
        let position = self.style().position;
        if !position.is_out_of_flow() || self.tree.is_window_layout_root(self.id) {
            return location;
        }
        let Some(mut ancestor) = self.parent() else {
            return location;
        };
        let block = ancestor.containing_block_for(position).id;
        if ancestor.id == block {
            return location;
        }

        // These ancestors already contributed their origins to the native scene
        // traversal. Remove only the part between the parent and the containing
        // block. An out-of-flow ancestor has a containing-block-relative origin
        // too, so advance in its coordinate space instead of following every edge.
        let mut x = f64::from(location.x);
        let mut y = f64::from(location.y);
        while ancestor.id != block {
            let origin = ancestor.layout().location;
            x -= f64::from(origin.x);
            y -= f64::from(origin.y);
            let Some(parent) = ancestor.positioning_parent() else {
                break;
            };
            ancestor = parent;
        }
        Point {
            x: x as f32,
            y: y as f32,
        }
    }

    /// Parent that supplies this node's layout coordinate space.
    ///
    /// In-flow nodes use their native parent. Absolute and fixed nodes use their
    /// containing block. An independent window layout root ends this chain.
    pub(crate) fn positioning_parent(self) -> Option<Self> {
        if self.tree.is_window_layout_root(self.id) {
            return None;
        }
        let parent = self.parent()?;
        let position = self.style().position;
        Some(if position.is_out_of_flow() {
            parent.containing_block_for(position)
        } else {
            parent
        })
    }

    fn containing_block_for(mut self, position: Position) -> Self {
        loop {
            // An independent window layout root also owns the initial containing
            // block for its subtree, even while its native owner has a parent.
            if self.tree.is_window_layout_root(self.id)
                || self.style().is_containing_block().for_position(position)
            {
                return self;
            }
            let Some(parent) = self.parent() else {
                return self;
            };
            self = parent;
        }
    }

    pub fn style(self) -> &'tree taffy::Style {
        self.tree
            .tree
            .style(self.id.0)
            .expect("a borrowed live Taffy node has a style")
    }
    pub fn is_dirty(self) -> bool {
        self.tree
            .tree
            .dirty(self.id.0)
            .expect("a borrowed live Taffy node has a cache")
    }
    pub fn is_visible(self) -> bool {
        self.style().display != taffy::Display::None
    }
    pub fn size(self) -> (f32, f32) {
        let size = self.layout().size;
        (size.width, size.height)
    }
    /// Read the intrinsic sizes collected during layout for an opted-in owner.
    pub fn intrinsic_inline_sizes(self) -> Option<IntrinsicInlineSizes> {
        self.tree
            .intrinsic_inline_sizes
            .get(&self.id)
            .copied()
            .flatten()
    }
    /// Read the opted-in border-box height at the selected width with an indefinite block size.
    pub fn intrinsic_block_size(self) -> Option<f32> {
        self.tree.intrinsic_block_sizes.get(&self.id)?.height()
    }
    /// Whether the node's preferred, minimum, or maximum block size uses a percentage.
    pub fn has_block_size_percentage(self) -> bool {
        super::projection::has_block_size_percentage(self.style())
    }
    pub fn content_size(self) -> (f32, f32) {
        let overflow = self.layout().scrollable_overflow_rect;
        (overflow.right(), overflow.bottom())
    }
    pub fn parent(self) -> Option<Self> {
        self.tree
            .tree
            .parent(self.id.0)
            .map(|id| Self::new(self.tree, ElementId(id)))
    }
    pub fn ancestors(self) -> LayoutAncestors<'tree> {
        LayoutAncestors { next: Some(self) }
    }
    pub fn child_ids(self) -> impl Iterator<Item = ElementId> + 'tree {
        match self.tree.authored_children.get(&self.id) {
            Some(authored) => ChildIds::Authored(authored.iter()),
            None => ChildIds::Native(self.tree.tree.child_ids(self.id.0)),
        }
    }
}

/// Node-to-root traversal over an immutable, acyclic layout hierarchy, including the start node.
pub struct LayoutAncestors<'tree> {
    next: Option<LayoutNode<'tree>>,
}
impl<'tree> Iterator for LayoutAncestors<'tree> {
    type Item = LayoutNode<'tree>;
    fn next(&mut self) -> Option<Self::Item> {
        let node = self.next.take()?;
        self.next = node.parent();
        Some(node)
    }
}

// Both paths borrow their actual owner; querying logical children never allocates or sorts.
enum ChildIds<'tree> {
    Authored(std::slice::Iter<'tree, ElementId>),
    Native(<TaffyTree<MeasureContext> as TraversePartialTree>::ChildIter<'tree>),
}
impl Iterator for ChildIds<'_> {
    type Item = ElementId;
    fn next(&mut self) -> Option<ElementId> {
        match self {
            Self::Authored(iter) => iter.next().copied(),
            Self::Native(iter) => iter.next().map(ElementId),
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Authored(iter) => iter.size_hint(),
            Self::Native(iter) => iter.size_hint(),
        }
    }
}
