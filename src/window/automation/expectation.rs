use std::{
    future::{Future, IntoFuture},
    pin::Pin,
};

use crate::semantics::{AutomationNode, AutomationValue};

use super::{
    AutomationElement, AutomationSelector, AutomationWaitCondition, UiAutomation,
    UiAutomationError,
    query::{try_resolve_automation_node, try_resolve_automation_nodes},
};

/// Failure from an immediate semantic assertion.
#[derive(Clone, Debug, thiserror::Error, PartialEq)]
#[non_exhaustive]
pub enum AutomationAssertionError {
    #[error(transparent)]
    Automation(#[from] UiAutomationError),
    #[error("semantic assertion failed for {selector}: expected {expected}; actual {actual}")]
    Mismatch {
        selector: AutomationSelector,
        expected: String,
        actual: String,
    },
}

/// Awaitable immediate assertion over one uniquely selected semantic element.
#[must_use = "an expectation has no effect unless it is awaited"]
pub struct AutomationExpectation {
    automation: UiAutomation,
    selector: AutomationSelector,
    expected: Vec<AutomationWaitCondition>,
}

impl AutomationExpectation {
    pub(super) fn new(automation: UiAutomation, selector: AutomationSelector) -> Self {
        Self {
            automation,
            selector,
            expected: Vec::new(),
        }
    }

    pub fn enabled(mut self) -> Self {
        self.expected.push(AutomationWaitCondition::Enabled(true));
        self
    }

    pub fn disabled(mut self) -> Self {
        self.expected.push(AutomationWaitCondition::Enabled(false));
        self
    }

    pub fn focused(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::Focused(expected));
        self
    }

    pub fn clickable(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::Clickable(expected));
        self
    }

    pub fn pressed(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::Pressed(expected));
        self
    }

    pub fn checked(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::Checked(expected));
        self
    }

    pub fn selected(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::Selected(expected));
        self
    }

    pub fn expanded(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::Expanded(expected));
        self
    }

    pub fn value(mut self, expected: impl Into<AutomationValue>) -> Self {
        self.expected
            .push(AutomationWaitCondition::Value(expected.into()));
        self
    }

    pub fn value_contains(mut self, expected: impl Into<String>) -> Self {
        self.expected
            .push(AutomationWaitCondition::ValueContains(expected.into()));
        self
    }

    pub fn value_near(mut self, expected: impl Into<f64>, tolerance: impl Into<f64>) -> Self {
        self.expected.push(AutomationWaitCondition::ValueNear {
            expected: expected.into(),
            tolerance: tolerance.into(),
        });
        self
    }

    pub fn value_in_range(mut self, min: impl Into<f64>, max: impl Into<f64>) -> Self {
        self.expected.push(AutomationWaitCondition::ValueInRange {
            min: min.into(),
            max: max.into(),
        });
        self
    }

    pub fn value_settable(mut self, expected: bool) -> Self {
        self.expected
            .push(AutomationWaitCondition::ValueSettable(expected));
        self
    }

    pub fn item_count(mut self, expected: usize) -> Self {
        self.expected
            .push(AutomationWaitCondition::ItemCount(expected));
        self
    }

    async fn run(self) -> Result<AutomationElement, AutomationAssertionError> {
        self.expected
            .iter()
            .try_for_each(AutomationWaitCondition::validate)?;
        let snapshot = self.automation.semantics_snapshot().await?;
        let node = match expectation_node(&snapshot, &self.selector)? {
            Some(node) => node,
            None => {
                return Err(AutomationAssertionError::Mismatch {
                    selector: self.selector,
                    expected: String::from("visible element"),
                    actual: String::from("absent"),
                });
            }
        };
        let mismatches: Vec<_> = self
            .expected
            .iter()
            .filter(|expected| !expected.matches(&node))
            .map(ToString::to_string)
            .collect();
        if !mismatches.is_empty() {
            return Err(AutomationAssertionError::Mismatch {
                selector: self.selector,
                expected: mismatches.join(", "),
                actual: node_summary(&node),
            });
        }
        Ok(AutomationElement::new(self.automation, self.selector))
    }
}

impl IntoFuture for AutomationExpectation {
    type Output = Result<AutomationElement, AutomationAssertionError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

impl UiAutomation {
    /// Assert that one visible element matches the selected semantic state.
    pub fn expect(&self, selector: AutomationSelector) -> AutomationExpectation {
        AutomationExpectation::new(self.clone(), selector)
    }

    /// Assert that no visible element matches `selector`.
    pub async fn expect_absent(
        &self,
        selector: AutomationSelector,
    ) -> Result<(), AutomationAssertionError> {
        match absence_mismatch(&self.semantics_snapshot().await?, &selector)? {
            None => Ok(()),
            Some(actual) => Err(AutomationAssertionError::Mismatch {
                selector,
                expected: String::from("absent"),
                actual,
            }),
        }
    }
}

fn expectation_node(
    snapshot: &crate::semantics::AutomationSnapshot,
    selector: &AutomationSelector,
) -> Result<Option<AutomationNode>, UiAutomationError> {
    try_resolve_automation_node(snapshot, selector)
}

fn absence_mismatch(
    snapshot: &crate::semantics::AutomationSnapshot,
    selector: &AutomationSelector,
) -> Result<Option<String>, UiAutomationError> {
    let nodes = try_resolve_automation_nodes(snapshot, selector)?;
    Ok(nodes.first().map(|node| {
        if nodes.len() == 1 {
            node_summary(node)
        } else {
            format!(
                "{} matching elements; first: {}",
                nodes.len(),
                node_summary(node)
            )
        }
    }))
}

fn node_summary(node: &AutomationNode) -> String {
    format!(
        "role={:?}, enabled={}, focused={}, invokable={}, clickable={}, checked={:?}, pressed={:?}, selected={:?}, expanded={:?}, expandable={}, value={:?}, numeric_range={:?}, item_count={:?}",
        node.role,
        !node.disabled,
        node.focused,
        node.invokable,
        node.clickable,
        node.checked,
        node.pressed,
        node.selected,
        node.expanded,
        node.expandable,
        node.value,
        node.numeric_range,
        node.item_count
    )
}

#[cfg(test)]
mod tests {
    use crate::semantics::{AutomationBounds, AutomationNodeId, AutomationSnapshot, SemanticRole};

    use super::*;

    fn node() -> AutomationNode {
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
            automation_id: Some(String::from("row")),
            role: SemanticRole::ListItem,
            orientation: None,
            name: Some(String::from("AAPL")),
            value: Some(AutomationValue::Text(String::from("ready"))),
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 100.0, 20.0),
            focused: true,
            disabled: false,
            focusable: true,
            invokable: true,
            clickable: true,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: Some(true),
            expanded: None,
            expandable: false,
            item_count: None,
            index_scrollable: false,
        }
    }

    #[test]
    fn expectations_report_only_mismatched_state() {
        let node = node();
        assert!(AutomationWaitCondition::Enabled(true).matches(&node));
        assert!(AutomationWaitCondition::Focused(true).matches(&node));
        assert!(AutomationWaitCondition::Selected(true).matches(&node));
        assert!(!AutomationWaitCondition::Checked(false).matches(&node));
        assert!(!AutomationWaitCondition::ItemCount(3).matches(&node));
    }

    #[test]
    fn absence_accepts_missing_ancestor_and_rejects_duplicate_presence() {
        let selector = AutomationSelector::by_id("row").within("missing-dialog");
        let snapshot = AutomationSnapshot {
            roots: vec![AutomationNodeId(1)],
            nodes: vec![node()],
            ..Default::default()
        };
        assert_eq!(absence_mismatch(&snapshot, &selector).unwrap(), None);

        let selector = AutomationSelector::by_id("row");
        let mut duplicate = node();
        duplicate.id = AutomationNodeId(2);
        let snapshot = AutomationSnapshot {
            roots: vec![AutomationNodeId(1), AutomationNodeId(2)],
            nodes: vec![node(), duplicate],
            ..Default::default()
        };
        let actual = absence_mismatch(&snapshot, &selector).unwrap().unwrap();
        assert!(actual.contains("2 matching elements"));
    }

    #[test]
    fn positive_expectation_treats_a_missing_ancestor_as_absence() {
        let selector = AutomationSelector::by_id("row").within("missing-dialog");
        let snapshot = AutomationSnapshot {
            roots: vec![AutomationNodeId(1)],
            nodes: vec![node()],
            ..Default::default()
        };

        assert!(expectation_node(&snapshot, &selector).unwrap().is_none());
    }
}
