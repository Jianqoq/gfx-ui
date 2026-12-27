use gfx_ui::var::StateCell;
pub(crate) mod flatten;
#[derive(Clone)]
pub struct TreeNode<T> {
    /// Stable identity for activation and focus; IDs must be unique within one tree.
    pub id: String,
    pub item: T,
    pub children: Vec<TreeNode<T>>,
    pub(crate) expanded: StateCell<bool>,
    pub(crate) show_guide: StateCell<bool>,
}
impl<T> TreeNode<T> {
    pub fn leaf(id: impl Into<String>, item: T) -> Self {
        Self {
            id: id.into(),
            item,
            children: Vec::new(),
            expanded: StateCell::new(false),
            show_guide: StateCell::new(false),
        }
    }

    pub fn branch(
        id: impl Into<String>,
        item: T,
        expanded: bool,
        children: Vec<TreeNode<T>>,
    ) -> Self {
        Self {
            id: id.into(),
            item,
            children,
            expanded: StateCell::new(expanded),
            show_guide: StateCell::new(true),
        }
    }

    pub fn is_branch(&self) -> bool {
        !self.children.is_empty()
    }

    /// Return the retained expansion state for this node.
    pub fn is_expanded(&self) -> bool {
        self.expanded.get_val()
    }

    /// Set expansion synchronously for application-owned restoration or tree replacement.
    #[cfg(test)]
    pub fn set_expanded(&self, expanded: bool) {
        self.expanded.set_if_changed(expanded);
    }

    #[cfg(test)]
    pub fn guide(&self, show: bool) {
        self.show_guide.set_if_changed(show);
    }
}
#[derive(Clone, Debug)]
pub struct TreeRowMeta {
    pub depth: usize,
    pub top: f32,
    pub row_height: f32,
    pub has_children: bool,
    pub expanded: bool,
    pub guide_columns: Vec<bool>,
}
impl TreeRowMeta {}
