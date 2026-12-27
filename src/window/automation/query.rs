use fxhash::{FxHashMap, FxHashSet};

use crate::semantics::{AutomationNode, AutomationNodeId, AutomationSnapshot};

use super::{AutomationSelector, UiAutomationError};

/// Immutable indices and semantic tree order shared by every selector evaluated against one
/// snapshot.
pub(super) struct AutomationSnapshotQuery<'a> {
    nodes: FxHashMap<AutomationNodeId, &'a AutomationNode>,
    automation_ids: FxHashMap<&'a str, (AutomationNodeId, usize)>,
    ordered: Vec<&'a AutomationNode>,
}

impl<'a> AutomationSnapshotQuery<'a> {
    pub(super) fn new(snapshot: &'a AutomationSnapshot) -> Self {
        let nodes: FxHashMap<_, _> = snapshot.nodes.iter().map(|node| (node.id, node)).collect();
        let mut automation_ids: FxHashMap<&str, (AutomationNodeId, usize)> = FxHashMap::default();
        for node in &snapshot.nodes {
            if let Some(automation_id) = node.automation_id.as_deref() {
                automation_ids
                    .entry(automation_id)
                    .and_modify(|(_, count)| *count += 1)
                    .or_insert((node.id, 1));
            }
        }

        let mut ordered = Vec::with_capacity(snapshot.nodes.len());
        let mut visited = FxHashSet::default();
        let mut pending: Vec<_> = snapshot.roots.iter().rev().copied().collect();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let Some(node) = nodes.get(&id).copied() else {
                continue;
            };
            ordered.push(node);
            pending.extend(node.children.iter().rev().copied());
        }

        Self {
            nodes,
            automation_ids,
            ordered,
        }
    }

    pub(super) fn resolve_node(
        &self,
        selector: &AutomationSelector,
    ) -> Result<AutomationNode, UiAutomationError> {
        self.resolve_node_ref(selector).cloned()
    }

    pub(super) fn resolve_node_ref(
        &self,
        selector: &AutomationSelector,
    ) -> Result<&'a AutomationNode, UiAutomationError> {
        require_unique_node(self.resolve_nodes(selector)?, selector)
    }

    /// Resolve every property match in semantic depth-first tree order.
    ///
    /// An indexed selector returns at most one node. This primitive intentionally leaves an
    /// ordinary zero-match result empty so collection queries can distinguish it from invalid
    /// hierarchy.
    pub(super) fn resolve_nodes(
        &self,
        selector: &AutomationSelector,
    ) -> Result<Vec<&'a AutomationNode>, UiAutomationError> {
        selector
            .validate()
            .then_some(())
            .ok_or(UiAutomationError::InvalidSelector)?;
        let descendants = selector
            .ancestor_id()
            .map(
                |automation_id| match self.automation_ids.get(automation_id) {
                    None => Err(UiAutomationError::AncestorNotFound {
                        automation_id: automation_id.into(),
                    }),
                    Some((ancestor, 1)) => Ok(self.descendant_ids(*ancestor)),
                    Some((_, count)) => Err(UiAutomationError::AmbiguousAncestor {
                        automation_id: automation_id.into(),
                        count: *count,
                    }),
                },
            )
            .transpose()?;
        let matches = self.ordered.iter().copied().filter(|node| {
            selector.matches_properties(node)
                && descendants
                    .as_ref()
                    .is_none_or(|descendants| descendants.contains(&node.id))
        });
        if let Some(index) = selector.match_index() {
            Ok(matches.skip(index).take(1).collect())
        } else {
            Ok(matches.collect())
        }
    }

    /// Resolve an optional unique target without turning normal conditional absence into a
    /// failure.
    pub(super) fn try_resolve_node(
        &self,
        selector: &AutomationSelector,
    ) -> Result<Option<AutomationNode>, UiAutomationError> {
        let matches = self.try_resolve_nodes(selector)?;
        if matches.is_empty() {
            Ok(None)
        } else {
            require_unique_node(matches, selector).cloned().map(Some)
        }
    }

    /// Resolve a possibly empty collection while treating a missing `within` ancestor as absence.
    pub(super) fn try_resolve_nodes(
        &self,
        selector: &AutomationSelector,
    ) -> Result<Vec<&'a AutomationNode>, UiAutomationError> {
        match self.resolve_nodes(selector) {
            Err(UiAutomationError::AncestorNotFound { .. }) => Ok(Vec::new()),
            result => result,
        }
    }

    pub(super) fn selector_exists(
        &self,
        selector: &AutomationSelector,
    ) -> Result<bool, UiAutomationError> {
        Ok(!self.try_resolve_nodes(selector)?.is_empty())
    }

    fn descendant_ids(&self, ancestor: AutomationNodeId) -> FxHashSet<AutomationNodeId> {
        let mut descendants = FxHashSet::default();
        let mut pending = Vec::new();
        if let Some(node) = self.nodes.get(&ancestor) {
            pending.extend(node.children.iter().copied());
        }
        while let Some(id) = pending.pop() {
            if descendants.insert(id)
                && let Some(node) = self.nodes.get(&id)
            {
                pending.extend(node.children.iter().copied());
            }
        }
        descendants
    }
}

pub(super) fn resolve_automation_node(
    snapshot: &AutomationSnapshot,
    selector: &AutomationSelector,
) -> Result<AutomationNode, UiAutomationError> {
    AutomationSnapshotQuery::new(snapshot).resolve_node(selector)
}

fn require_unique_node<'a>(
    matches: Vec<&'a AutomationNode>,
    selector: &AutomationSelector,
) -> Result<&'a AutomationNode, UiAutomationError> {
    match matches.as_slice() {
        [] => Err(UiAutomationError::ElementNotFound {
            selector: selector.clone(),
        }),
        [node] => Ok(*node),
        _ => Err(UiAutomationError::AmbiguousElement {
            selector: selector.clone(),
            count: matches.len(),
        }),
    }
}

/// Resolve an optional unique target without turning normal conditional absence into a failure.
///
/// A missing `within` ancestor also means that the constrained target is absent. Ambiguity remains
/// an error because returning an arbitrary element would make a later action nondeterministic.
pub(super) fn try_resolve_automation_node(
    snapshot: &AutomationSnapshot,
    selector: &AutomationSelector,
) -> Result<Option<AutomationNode>, UiAutomationError> {
    AutomationSnapshotQuery::new(snapshot).try_resolve_node(selector)
}

/// Resolve a possibly empty collection while treating a missing `within` ancestor as absence.
pub(super) fn try_resolve_automation_nodes<'a>(
    snapshot: &'a AutomationSnapshot,
    selector: &AutomationSelector,
) -> Result<Vec<&'a AutomationNode>, UiAutomationError> {
    AutomationSnapshotQuery::new(snapshot).try_resolve_nodes(selector)
}

/// Test whether at least one target exists while retaining selector validity guarantees.
pub(super) fn automation_selector_exists(
    snapshot: &AutomationSnapshot,
    selector: &AutomationSelector,
) -> Result<bool, UiAutomationError> {
    AutomationSnapshotQuery::new(snapshot).selector_exists(selector)
}

#[cfg(test)]
mod tests {
    use crate::semantics::{AutomationBounds, SemanticRole};

    use super::*;

    fn button_node(id: u64) -> AutomationNode {
        AutomationNode {
            visible: true,
            url: None,
            id: AutomationNodeId(id),
            parent: None,
            children: Vec::new(),
            active_descendant: None,
            controls: Vec::new(),
            labelled_by: Vec::new(),
            described_by: Vec::new(),
            error_message: None,
            read_only: None,
            required: None,
            multiline: None,
            current_page: None,
            has_popup: None,
            multiselectable: None,
            heading_level: None,
            clips_children: false,
            modal: false,
            automation_id: Some(String::from("save")),
            role: SemanticRole::Button,
            orientation: None,
            name: None,
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 10.0, 10.0),
            focused: false,
            disabled: false,
            focusable: true,
            invokable: true,
            clickable: true,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: None,
            expanded: None,
            expandable: false,
            item_count: None,
            index_scrollable: false,
        }
    }

    #[test]
    fn unique_lookup_rejects_missing_and_ambiguous_selectors() {
        let save = AutomationSelector::by_id("save");
        let one = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(1)],
            nodes: vec![button_node(1)],
        };
        assert_eq!(
            resolve_automation_node(&one, &save).unwrap().id,
            AutomationNodeId(1)
        );
        assert!(matches!(
            resolve_automation_node(&one, &AutomationSelector::by_id("missing")),
            Err(UiAutomationError::ElementNotFound { .. })
        ));

        let duplicate = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(1), AutomationNodeId(2)],
            nodes: vec![button_node(1), button_node(2)],
        };
        assert!(matches!(
            resolve_automation_node(&duplicate, &save),
            Err(UiAutomationError::AmbiguousElement { count: 2, .. })
        ));
    }

    #[test]
    fn indexed_lookup_uses_semantic_tree_order_not_snapshot_storage_order() {
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(2), AutomationNodeId(1)],
            nodes: vec![button_node(1), button_node(2)],
        };
        let buttons = AutomationSelector::by_role(SemanticRole::Button);
        let query = AutomationSnapshotQuery::new(&snapshot);
        assert_eq!(
            query
                .resolve_nodes(&buttons)
                .unwrap()
                .iter()
                .map(|node| node.id)
                .collect::<Vec<_>>(),
            [AutomationNodeId(2), AutomationNodeId(1)]
        );
        assert_eq!(
            query.resolve_node(&buttons.clone().nth(0)).unwrap().id,
            AutomationNodeId(2)
        );
        assert_eq!(
            query.resolve_node(&buttons.clone().nth(1)).unwrap().id,
            AutomationNodeId(1)
        );
        assert!(matches!(
            query.resolve_node(&buttons.nth(2)),
            Err(UiAutomationError::ElementNotFound { .. })
        ));
    }

    #[test]
    fn optional_and_presence_queries_distinguish_absence_from_ambiguity() {
        let one = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(1)],
            nodes: vec![button_node(1)],
        };
        let duplicate = AutomationSnapshot {
            idle: true,
            roots: vec![AutomationNodeId(1), AutomationNodeId(2)],
            nodes: vec![button_node(1), button_node(2)],
        };
        let save = AutomationSelector::by_id("save");
        assert_eq!(
            try_resolve_automation_node(&one, &AutomationSelector::by_id("missing")).unwrap(),
            None
        );
        assert!(matches!(
            try_resolve_automation_node(&duplicate, &save),
            Err(UiAutomationError::AmbiguousElement { count: 2, .. })
        ));
        assert!(automation_selector_exists(&duplicate, &save).unwrap());
        assert!(!automation_selector_exists(&one, &AutomationSelector::by_id("missing")).unwrap());
        assert!(matches!(
            try_resolve_automation_node(&one, &AutomationSelector::new()),
            Err(UiAutomationError::InvalidSelector)
        ));
        assert!(matches!(
            automation_selector_exists(&one, &AutomationSelector::new()),
            Err(UiAutomationError::InvalidSelector)
        ));
    }
}
