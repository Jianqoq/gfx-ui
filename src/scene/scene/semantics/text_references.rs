//! Resolve name and description references within the current published semantic domain.
use super::{AutomationNodeId, AutomationSnapshot, ElementId, LayoutTree, Scene};
use crate::semantics::{
    AssociatedLabelPolicy, AutomationValue, SemanticProperties, SemanticRole, protected_value,
};
use rustc_hash::{FxHashMap, FxHashSet};

type AssociatedLabels = Vec<(usize, Vec<ElementId>, AssociatedLabelPolicy)>;

pub(super) fn resolve(
    scene: &Scene,
    tree: &LayoutTree,
    frontier: &FxHashSet<ElementId>,
    snapshot: &mut AutomationSnapshot,
    associated: AssociatedLabels,
) {
    if associated.is_empty()
        && !snapshot.nodes.iter().any(|node| {
            !node.controls.is_empty()
                || !node.labelled_by.is_empty()
                || !node.described_by.is_empty()
                || node.error_message.is_some()
        })
    {
        return;
    }
    let present: FxHashSet<_> = snapshot.nodes.iter().map(|node| node.id).collect();
    let related = &mut snapshot.name_sources.related_text;
    let mut resolver = References {
        scene,
        tree,
        frontier,
        present: &present,
        hidden: &mut related.hidden,
    };
    for node in &mut snapshot.nodes {
        let mut seen = FxHashSet::default();
        node.controls
            .retain(|id| *id != node.id && present.contains(id) && seen.insert(*id));
        node.error_message = node
            .error_message
            .filter(|id| *id != node.id && present.contains(id));
        if let Some(full) = resolver.text_targets(node.id, &mut node.labelled_by, true) {
            related.labels.insert(node.id, full);
        }
        if let Some(full) = resolver.text_targets(node.id, &mut node.described_by, true) {
            related.descriptions.insert(node.id, full);
        }
    }
    for (index, targets, policy) in associated {
        let node = &mut snapshot.nodes[index];
        if !node.labelled_by.is_empty() || related.labels.contains_key(&node.id) {
            continue;
        }
        node.labelled_by = targets
            .into_iter()
            .map(|id| AutomationNodeId(id.as_u64()))
            .collect();
        let allow_hidden = policy != AssociatedLabelPolicy::NativeFallback;
        if let Some(full) = resolver.text_targets(node.id, &mut node.labelled_by, allow_hidden) {
            related.labels.insert(node.id, full);
        }
        // Generated references have the same content traversal as authored references.
        // Excluding an enclosed control here would discard its explicit name.
        if policy != AssociatedLabelPolicy::GeneratedReference && !node.labelled_by.is_empty() {
            snapshot
                .name_sources
                .label_content_exclusions
                .insert(node.id);
        }
    }
}

struct References<'a> {
    scene: &'a Scene,
    tree: &'a LayoutTree,
    frontier: &'a FxHashSet<ElementId>,
    present: &'a FxHashSet<AutomationNodeId>,
    hidden: &'a mut FxHashMap<AutomationNodeId, String>,
}

impl References<'_> {
    /// Keep the native relationship vector restricted to exposed identities. Only a mix of
    /// exposed and text-only targets needs the original, ordered reference list in the snapshot.
    fn text_targets(
        &mut self,
        owner: AutomationNodeId,
        targets: &mut Vec<AutomationNodeId>,
        allow_hidden: bool,
    ) -> Option<Vec<AutomationNodeId>> {
        let mut any_hidden = false;
        let mut seen = FxHashSet::default();
        targets.retain(|&id| {
            if id == owner || !seen.insert(id) {
                return false;
            }
            if self.present.contains(&id) {
                return true;
            }
            if !allow_hidden {
                return false;
            }
            if !self.hidden.contains_key(&id) {
                let Some(text) = self.hidden_text(ElementId::new(id.0)) else {
                    return false;
                };
                self.hidden.insert(id, text);
            }
            any_hidden = true;
            true
        });
        if !any_hidden {
            return None;
        }
        let full = targets.clone();
        targets.retain(|id| self.present.contains(id));
        Some(full)
    }

    fn metadata(&self, id: ElementId) -> Option<SemanticProperties> {
        self.scene
            .semantic_records
            .get(&id)?
            .metadata
            .as_ref()
            .map(|handle| handle.read())
    }

    fn hidden_text(&self, target: ElementId) -> Option<String> {
        if self.frontier.is_empty() || self.scene.is_presentation_only(self.tree, target) {
            return None;
        }
        let mut in_scope = false;
        for ancestor in self.tree.node(target).ok()?.ancestors() {
            let id = ancestor.id();
            let metadata = self.metadata(id);
            if metadata.as_ref().is_some_and(|metadata| metadata.excluded) {
                return None;
            }
            if self.frontier.contains(&id) {
                in_scope = true;
                break;
            }
            // A virtualized composite owns its own logical projection. A raw layout
            // reference cannot grant access to arbitrary descendants of that projection.
            if self.tree.is_window_layout_root(id)
                || (id != target
                    && metadata.is_some_and(|metadata| metadata.logical_children.is_some()))
            {
                return None;
            }
        }
        if !in_scope {
            return None;
        }

        let mut pending = vec![target];
        let mut text = String::new();
        while let Some(id) = pending.pop() {
            if self.scene.presentation_only.contains_key(&id)
                || (id != target && self.tree.is_window_layout_root(id))
            {
                continue;
            }
            if let Some(metadata) = self.metadata(id) {
                if metadata.excluded {
                    continue;
                }
                if let Some(own) = own_text(&metadata) {
                    if !own.is_empty() {
                        if !text.is_empty() {
                            text.push(' ');
                        }
                        text.push_str(&own);
                    }
                    if !metadata.name_from_content {
                        continue;
                    }
                }
                if metadata.logical_children.is_some() {
                    continue;
                }
            }
            let start = pending.len();
            pending.extend(self.tree.node(id).ok()?.child_ids());
            pending[start..].reverse();
        }
        Some(text)
    }
}

fn own_text(metadata: &SemanticProperties) -> Option<String> {
    let name = || metadata.name.as_ref().map(|name| name.read());
    let value = || {
        let protected = metadata
            .protected
            .as_ref()
            .is_some_and(|value| value.read());
        match protected_value(metadata.value.as_ref()?.read(), protected) {
            AutomationValue::Text(text) => Some(text),
            AutomationValue::Number(number) if !protected && number.is_finite() => {
                metadata.value_text.as_ref().map(|text| text.read())
            }
            AutomationValue::Number(_) => None,
        }
    };
    if metadata.role == SemanticRole::Label {
        value().or_else(name)
    } else {
        name().or_else(value)
    }
}
