use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Revision {
    topology: u64,
    surfaces: u64,
    declarations: u64,
}

#[derive(Default)]
pub(crate) struct Registry {
    pub(super) document: Option<Rc<Core>>,
    pub(super) styles: FxHashMap<ElementId, TextSelectionStyle>,
    pub(super) hosts: FxHashMap<ElementId, Option<TextSelectionHost>>,
    revision: u64,
}
impl Registry {
    pub(super) fn advance(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub(super) fn revision_for(&self, tree: &LayoutTree) -> Revision {
        Revision {
            topology: tree.structure_generation(),
            surfaces: tree.window_layout_generation(),
            declarations: self.revision,
        }
    }
    pub(super) fn resolve(
        &self,
        tree: &LayoutTree,
        id: ElementId,
    ) -> anyhow::Result<Option<(Rc<Core>, policy::Resolved)>> {
        let Some(document) = &self.document else {
            return Ok(None);
        };
        Ok(self
            .inherited_policy(tree, id, Some(document.root))?
            .map(|policy| (document.clone(), policy)))
    }
    /// Resolve declarations once for document membership and independent local surfaces.
    /// A document boundary must be a logical ancestor. Declarations follow the physical surface.
    pub(super) fn inherited_policy(
        &self,
        tree: &LayoutTree,
        id: ElementId,
        boundary: Option<ElementId>,
    ) -> anyhow::Result<Option<policy::Resolved>> {
        let mut separator = None;
        let pointer = self.resolve_pointer(tree, id, boundary, |style| {
            if separator.is_none() {
                separator = style.separator_before.clone();
            }
        })?;
        Ok(pointer.map(|pointer| policy::Resolved {
            pointer,
            separator: separator.unwrap_or_else(|| "\n".into()),
        }))
    }

    pub(super) fn pointer_policy(
        &self,
        tree: &LayoutTree,
        id: ElementId,
        root: ElementId,
    ) -> anyhow::Result<Option<policy::PointerPolicy>> {
        self.resolve_pointer(tree, id, Some(root), |_| {})
    }

    fn resolve_pointer(
        &self,
        tree: &LayoutTree,
        id: ElementId,
        boundary: Option<ElementId>,
        mut on_style: impl FnMut(&TextSelectionStyle),
    ) -> anyhow::Result<Option<policy::PointerPolicy>> {
        let mut resolved = policy::PointerPolicy::default();
        let mut user_select = None;
        let mut atomic_chain = true;
        let mut found = boundary.is_none();
        let mut source_ancestor = true;
        for node in tree.node(id)?.ancestors() {
            if source_ancestor {
                if let Some(style) = self.styles.get(&node.id()) {
                    if let Some(declaration) = style.user_select {
                        user_select.get_or_insert(declaration);
                        // Auto descendants share the outermost consecutive All, even when
                        // an inner element also specifies All. Text/None break that chain.
                        atomic_chain &= declaration == TextUserSelect::All;
                        if atomic_chain {
                            resolved.atomic_owner = Some(node.id());
                        }
                    }
                    on_style(style);
                }
                resolved.include_host(self.hosts.get(&node.id()).copied().flatten());
            }
            if Some(node.id()) == boundary {
                found = true;
                break;
            }
            if source_ancestor && tree.is_window_layout_root(node.id()) {
                if boundary.is_none() {
                    break;
                }
                // Beyond the physical root, only verify that the enclosing document
                // owns the Portal. Its logical ancestors no longer supply CSS policy.
                source_ancestor = false;
            }
        }
        resolved.set_user_select(user_select);
        Ok(found.then_some(resolved))
    }
}
