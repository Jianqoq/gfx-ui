use super::*;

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

    // Taffy 0.14's read accessors return Ok for a valid key and index/panic for an invalid key.
    // The single membership check in LayoutTree::node and immutable borrow establish that key
    // contract; do not add error defaults or recheck membership for each field read.
    pub fn layout(self) -> &'tree taffy::Layout {
        self.tree
            .tree
            .layout(self.id.0)
            .expect("a borrowed live Taffy node has a layout")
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
    pub fn content_size(self) -> (f32, f32) {
        let overflow = self.layout().scrollable_overflow_rect;
        (overflow.right, overflow.bottom)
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
    Native(<TaffyTree<TextMeasureContext> as TraversePartialTree>::ChildIter<'tree>),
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
