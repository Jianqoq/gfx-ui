use std::{fmt, sync::Arc};

use crate::semantics::{AutomationNode, AutomationValue, SemanticRole};

/// Exact semantic criteria used to locate visible elements.
///
/// Add enough criteria to identify one element, or use [`Self::nth`] when repeated controls are
/// intentionally selected by semantic tree order. Matching is case-sensitive so recorded
/// automation cannot silently switch targets after copy changes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AutomationSelector {
    criteria: Arc<AutomationSelectorCriteria>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct AutomationSelectorCriteria {
    automation_id: Option<String>,
    role: Option<SemanticRole>,
    name: Option<String>,
    text: Option<String>,
    ancestor_id: Option<String>,
    match_index: Option<usize>,
}

impl AutomationSelector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn by_id(automation_id: impl Into<String>) -> Self {
        Self::new().with_id(automation_id)
    }

    pub fn by_role(role: SemanticRole) -> Self {
        Self::new().with_role(role)
    }

    pub fn by_name(name: impl Into<String>) -> Self {
        Self::new().named(name)
    }

    pub fn by_text(text: impl Into<String>) -> Self {
        Self::new().with_text(text)
    }

    pub fn with_id(mut self, automation_id: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.criteria).automation_id = Some(automation_id.into());
        self
    }

    pub fn with_role(mut self, role: SemanticRole) -> Self {
        Arc::make_mut(&mut self.criteria).role = Some(role);
        self
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.criteria).name = Some(name.into());
        self
    }

    /// Match accessible name or a text semantic value.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.criteria).text = Some(text.into());
        self
    }

    /// Require the target to be a descendant of the uniquely identified semantic parent.
    pub fn within(mut self, ancestor_id: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.criteria).ancestor_id = Some(ancestor_id.into());
        self
    }

    /// Select one zero-based match in semantic depth-first tree order.
    ///
    /// The occurrence is re-evaluated for every action. Prefer a stable automation id when the
    /// underlying collection can reorder between locating and interacting with the element.
    pub fn nth(mut self, index: usize) -> Self {
        Arc::make_mut(&mut self.criteria).match_index = Some(index);
        self
    }

    pub fn automation_id(&self) -> Option<&str> {
        self.criteria.automation_id.as_deref()
    }

    pub fn role(&self) -> Option<SemanticRole> {
        self.criteria.role
    }

    pub fn name(&self) -> Option<&str> {
        self.criteria.name.as_deref()
    }

    pub fn text(&self) -> Option<&str> {
        self.criteria.text.as_deref()
    }

    pub fn ancestor_id(&self) -> Option<&str> {
        self.criteria.ancestor_id.as_deref()
    }

    pub fn match_index(&self) -> Option<usize> {
        self.criteria.match_index
    }

    pub(crate) fn validate(&self) -> bool {
        self.criteria
            .automation_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
            || self.criteria.role.is_some()
            || self
                .criteria
                .name
                .as_deref()
                .is_some_and(|name| !name.is_empty())
            || self
                .criteria
                .text
                .as_deref()
                .is_some_and(|text| !text.is_empty())
            || self
                .criteria
                .ancestor_id
                .as_deref()
                .is_some_and(|id| !id.is_empty())
    }

    pub(crate) fn matches_properties(&self, node: &AutomationNode) -> bool {
        self.criteria
            .automation_id
            .as_deref()
            .is_none_or(|id| node.automation_id.as_deref() == Some(id))
            && self.criteria.role.is_none_or(|role| node.role == role)
            && self
                .criteria
                .name
                .as_deref()
                .is_none_or(|name| node.name.as_deref() == Some(name))
            && self.criteria.text.as_deref().is_none_or(|text| {
                node.name.as_deref() == Some(text)
                    || matches!(&node.value, Some(AutomationValue::Text(value)) if value == text)
            })
    }
}

impl fmt::Display for AutomationSelector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut wrote = false;
        if let Some(id) = &self.criteria.automation_id {
            write!(formatter, "id={id:?}")?;
            wrote = true;
        }
        if let Some(role) = self.criteria.role {
            if wrote {
                formatter.write_str(", ")?;
            }
            write!(formatter, "role={role:?}")?;
            wrote = true;
        }
        if let Some(name) = &self.criteria.name {
            if wrote {
                formatter.write_str(", ")?;
            }
            write!(formatter, "name={name:?}")?;
            wrote = true;
        }
        if let Some(text) = &self.criteria.text {
            if wrote {
                formatter.write_str(", ")?;
            }
            write!(formatter, "text={text:?}")?;
            wrote = true;
        }
        if let Some(ancestor_id) = &self.criteria.ancestor_id {
            if wrote {
                formatter.write_str(", ")?;
            }
            write!(formatter, "within={ancestor_id:?}")?;
            wrote = true;
        }
        if let Some(index) = self.criteria.match_index {
            if wrote {
                formatter.write_str(", ")?;
            }
            write!(formatter, "nth={index}")?;
            wrote = true;
        }
        if !wrote {
            formatter.write_str("<empty selector>")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        semantics::{AutomationBounds, AutomationNodeId, AutomationSnapshot},
        window::automation::{
            UiAutomationError,
            query::{
                automation_selector_exists, resolve_automation_node, try_resolve_automation_node,
            },
        },
    };

    use super::*;

    fn button() -> AutomationNode {
        AutomationNode {
            visible: true,
            url: None,
            id: AutomationNodeId(1),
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
            name: Some(String::from("Save")),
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
    fn selector_combines_exact_id_role_and_name_criteria() {
        let button = button();
        let indexed = AutomationSelector::by_role(SemanticRole::Button).nth(2);
        assert_eq!(indexed.match_index(), Some(2));
        assert_eq!(indexed.to_string(), "role=Button, nth=2");
        assert!(indexed.matches_properties(&button));
        assert!(
            AutomationSelector::by_role(SemanticRole::Button)
                .named("Save")
                .matches_properties(&button)
        );
        assert!(!AutomationSelector::by_id("other").matches_properties(&button));
        assert!(!AutomationSelector::by_role(SemanticRole::Tab).matches_properties(&button));
        assert!(
            !AutomationSelector::by_role(SemanticRole::Button)
                .named("save")
                .matches_properties(&button)
        );
        assert!(AutomationSelector::by_text("Save").matches_properties(&button));
    }

    #[test]
    fn within_matches_only_descendants_of_the_named_semantic_parent() {
        let mut button = button();
        let dialog_id = AutomationNodeId(2);
        let group_id = AutomationNodeId(4);
        button.parent = Some(group_id);
        let group = AutomationNode {
            visible: true,
            url: None,
            id: group_id,
            parent: Some(dialog_id),
            children: vec![button.id],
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
            automation_id: None,
            role: SemanticRole::Generic,
            orientation: None,
            name: None,
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 100.0, 100.0),
            focused: false,
            disabled: false,
            focusable: false,
            invokable: false,
            clickable: false,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: None,
            expanded: None,
            expandable: false,
            item_count: None,
            index_scrollable: false,
        };
        let dialog = AutomationNode {
            visible: true,
            url: None,
            id: dialog_id,
            parent: None,
            children: vec![group.id],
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
            automation_id: Some(String::from("dialog")),
            role: SemanticRole::Dialog,
            orientation: None,
            name: None,
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 100.0, 100.0),
            focused: false,
            disabled: false,
            focusable: false,
            invokable: false,
            clickable: false,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: None,
            expanded: None,
            expandable: false,
            item_count: None,
            index_scrollable: false,
        };
        let snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![dialog.id],
            // Snapshot consumers must not depend on storage order to resolve ancestry.
            nodes: vec![button.clone(), group, dialog],
        };

        assert_eq!(
            resolve_automation_node(
                &snapshot,
                &AutomationSelector::by_role(SemanticRole::Button).within("dialog")
            )
            .unwrap()
            .id,
            button.id
        );
        assert!(matches!(
            resolve_automation_node(
                &snapshot,
                &AutomationSelector::by_role(SemanticRole::Button).within("other")
            ),
            Err(UiAutomationError::AncestorNotFound { .. })
        ));
        let missing_ancestor = AutomationSelector::by_role(SemanticRole::Button).within("other");
        assert_eq!(
            try_resolve_automation_node(&snapshot, &missing_ancestor).unwrap(),
            None
        );
        assert!(!automation_selector_exists(&snapshot, &missing_ancestor).unwrap());

        let mut duplicate_parent = snapshot.nodes[2].clone();
        duplicate_parent.id = AutomationNodeId(3);
        let mut duplicate_snapshot = snapshot.clone();
        duplicate_snapshot.roots.push(duplicate_parent.id);
        duplicate_snapshot.nodes.push(duplicate_parent);
        assert!(matches!(
            resolve_automation_node(
                &duplicate_snapshot,
                &AutomationSelector::by_role(SemanticRole::Button).within("dialog")
            ),
            Err(UiAutomationError::AmbiguousAncestor { count: 2, .. })
        ));
        assert!(matches!(
            automation_selector_exists(
                &duplicate_snapshot,
                &AutomationSelector::by_role(SemanticRole::Button).within("dialog")
            ),
            Err(UiAutomationError::AmbiguousAncestor { count: 2, .. })
        ));
    }

    #[test]
    fn selector_requires_at_least_one_nonempty_criterion() {
        assert!(!AutomationSelector::new().validate());
        assert!(!AutomationSelector::new().nth(0).validate());
        assert!(!AutomationSelector::by_id("").validate());
        assert!(!AutomationSelector::new().named("").validate());
        assert!(AutomationSelector::by_role(SemanticRole::Generic).validate());
    }
}
