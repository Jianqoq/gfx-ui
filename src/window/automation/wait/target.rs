use std::fmt;

use crate::{
    semantics::{AutomationNode, AutomationValue},
    window::automation::{AutomationSelector, UiAutomationError},
};

/// State that a semantic element must reach before a wait completes.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AutomationWaitCondition {
    Visible,
    Enabled(bool),
    Focused(bool),
    Clickable(bool),
    Checked(bool),
    Pressed(bool),
    Selected(bool),
    Expanded(bool),
    Value(AutomationValue),
    ValueContains(String),
    ValueNear { expected: f64, tolerance: f64 },
    ValueInRange { min: f64, max: f64 },
    ValueSettable(bool),
    ItemCount(usize),
}

impl AutomationWaitCondition {
    pub(crate) fn matches(&self, node: &AutomationNode) -> bool {
        match self {
            Self::Visible => node.visible,
            Self::Enabled(expected) => !node.disabled == *expected,
            Self::Focused(expected) => node.focused == *expected,
            Self::Clickable(expected) => node.clickable == *expected,
            Self::Checked(expected) => node.checked == Some(*expected),
            Self::Pressed(expected) => node.pressed == Some(*expected),
            Self::Selected(expected) => node.selected == Some(*expected),
            Self::Expanded(expected) => node.expanded == Some(*expected),
            Self::Value(expected) => node.value.as_ref() == Some(expected),
            Self::ValueContains(expected) => matches!(
                &node.value,
                Some(AutomationValue::Text(actual)) if actual.contains(expected)
            ),
            Self::ValueNear {
                expected,
                tolerance,
            } => matches!(
                node.value,
                Some(AutomationValue::Number(actual))
                    if actual.is_finite() && (actual - expected).abs() <= *tolerance
            ),
            Self::ValueInRange { min, max } => matches!(
                node.value,
                Some(AutomationValue::Number(actual))
                    if actual.is_finite() && actual >= *min && actual <= *max
            ),
            Self::ValueSettable(expected) => node.value_settable == *expected,
            Self::ItemCount(expected) => node.item_count == Some(*expected),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), UiAutomationError> {
        match self {
            Self::Value(AutomationValue::Number(value)) if !value.is_finite() => {
                Err(UiAutomationError::InvalidSemanticNumber { value: *value })
            }
            Self::ValueContains(value) if value.is_empty() => {
                Err(UiAutomationError::EmptySemanticTextMatcher)
            }
            Self::ValueNear {
                expected,
                tolerance: _,
            } if !expected.is_finite() => {
                Err(UiAutomationError::InvalidSemanticNumber { value: *expected })
            }
            Self::ValueNear {
                expected: _,
                tolerance,
            } if !tolerance.is_finite() || *tolerance < 0.0 => {
                Err(UiAutomationError::InvalidSemanticTolerance {
                    tolerance: *tolerance,
                })
            }
            Self::ValueInRange { min, max }
                if !min.is_finite() || !max.is_finite() || min > max =>
            {
                Err(UiAutomationError::InvalidSemanticRange {
                    min: *min,
                    max: *max,
                })
            }
            _ => Ok(()),
        }
    }
}

impl fmt::Display for AutomationWaitCondition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Visible => formatter.write_str("visible"),
            Self::Enabled(value) => write!(formatter, "enabled={value}"),
            Self::Focused(value) => write!(formatter, "focused={value}"),
            Self::Clickable(value) => write!(formatter, "clickable={value}"),
            Self::Checked(value) => write!(formatter, "checked={value}"),
            Self::Pressed(value) => write!(formatter, "pressed={value}"),
            Self::Selected(value) => write!(formatter, "selected={value}"),
            Self::Expanded(value) => write!(formatter, "expanded={value}"),
            Self::Value(value) => write!(formatter, "value={value:?}"),
            Self::ValueContains(value) => write!(formatter, "value contains {value:?}"),
            Self::ValueNear {
                expected,
                tolerance,
            } => write!(formatter, "value={expected} +/- {tolerance}"),
            Self::ValueInRange { min, max } => write!(formatter, "value in {min}..={max}"),
            Self::ValueSettable(value) => write!(formatter, "value_settable={value}"),
            Self::ItemCount(value) => write!(formatter, "item_count={value}"),
        }
    }
}

/// One selector and the semantic state it must reach.
///
/// Reuse this type with [`crate::automation::UiAutomation::wait_for_any`] when a workflow can
/// finish through more than one mutually exclusive UI result.
#[derive(Clone, Debug, PartialEq)]
pub struct AutomationWaitTarget {
    selector: AutomationSelector,
    conditions: Vec<AutomationWaitCondition>,
}

impl AutomationWaitTarget {
    pub fn new(selector: AutomationSelector) -> Self {
        Self {
            selector,
            conditions: vec![AutomationWaitCondition::Visible],
        }
    }

    pub fn selector(&self) -> &AutomationSelector {
        &self.selector
    }

    pub fn visible(self) -> Self {
        self.with_condition(AutomationWaitCondition::Visible)
    }

    pub fn enabled(self) -> Self {
        self.with_condition(AutomationWaitCondition::Enabled(true))
    }

    pub fn disabled(self) -> Self {
        self.with_condition(AutomationWaitCondition::Enabled(false))
    }

    pub fn focused(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::Focused(expected))
    }

    pub fn clickable(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::Clickable(expected))
    }

    pub fn pressed(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::Pressed(expected))
    }

    pub fn checked(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::Checked(expected))
    }

    pub fn selected(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::Selected(expected))
    }

    pub fn expanded(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::Expanded(expected))
    }

    pub fn value(self, expected: impl Into<AutomationValue>) -> Self {
        self.with_condition(AutomationWaitCondition::Value(expected.into()))
    }

    /// Match a case-sensitive substring of a semantic text value.
    pub fn value_contains(self, expected: impl Into<String>) -> Self {
        self.with_condition(AutomationWaitCondition::ValueContains(expected.into()))
    }

    /// Match a finite semantic numeric value within an inclusive absolute tolerance.
    pub fn value_near(self, expected: impl Into<f64>, tolerance: impl Into<f64>) -> Self {
        self.with_condition(AutomationWaitCondition::ValueNear {
            expected: expected.into(),
            tolerance: tolerance.into(),
        })
    }

    /// Match a finite semantic numeric value in an inclusive range.
    pub fn value_in_range(self, min: impl Into<f64>, max: impl Into<f64>) -> Self {
        self.with_condition(AutomationWaitCondition::ValueInRange {
            min: min.into(),
            max: max.into(),
        })
    }

    pub fn value_settable(self, expected: bool) -> Self {
        self.with_condition(AutomationWaitCondition::ValueSettable(expected))
    }

    pub fn item_count(self, expected: usize) -> Self {
        self.with_condition(AutomationWaitCondition::ItemCount(expected))
    }

    fn with_condition(mut self, condition: AutomationWaitCondition) -> Self {
        if !self.conditions.contains(&condition) {
            self.conditions.push(condition);
        }
        self
    }

    pub(super) fn validate(&self) -> Result<(), UiAutomationError> {
        if !self.selector.validate() {
            return Err(UiAutomationError::InvalidSelector);
        }
        self.conditions
            .iter()
            .try_for_each(AutomationWaitCondition::validate)
    }

    pub(super) fn matches(&self, node: &AutomationNode) -> bool {
        self.conditions
            .iter()
            .all(|condition| condition.matches(node))
    }

    pub(super) fn conditions_description(&self) -> String {
        self.conditions
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" and ")
    }

    pub(super) fn description(&self) -> String {
        format!("{} [{}]", self.selector, self.conditions_description())
    }

    pub(super) fn into_selector(self) -> AutomationSelector {
        self.selector
    }
}

impl From<AutomationSelector> for AutomationWaitTarget {
    fn from(selector: AutomationSelector) -> Self {
        Self::new(selector)
    }
}

#[cfg(test)]
mod tests {
    use crate::semantics::{AutomationBounds, AutomationNodeId, SemanticRole};

    use super::*;

    #[test]
    fn pressed_waits_distinguish_missing_from_false_and_ignore_checked_state() {
        let mut control = node(AutomationValue::Text(String::new()));
        control.checked = Some(true);
        assert!(!AutomationWaitCondition::Pressed(false).matches(&control));
        assert!(!AutomationWaitCondition::Pressed(true).matches(&control));
        control.pressed = Some(false);
        assert!(AutomationWaitCondition::Pressed(false).matches(&control));
        assert!(!AutomationWaitCondition::Pressed(true).matches(&control));
        control.pressed = Some(true);
        assert!(AutomationWaitCondition::Pressed(true).matches(&control));
        assert_eq!(
            AutomationWaitCondition::Pressed(true).to_string(),
            "pressed=true"
        );
    }

    fn node(value: AutomationValue) -> AutomationNode {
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
            automation_id: Some(String::from("value")),
            role: SemanticRole::TextField,
            orientation: None,
            name: None,
            value: Some(value),
            numeric_range: None,
            value_settable: true,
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
    fn text_contains_is_case_sensitive_and_type_safe() {
        let text = node("Build Ready".into());
        assert!(AutomationWaitCondition::ValueContains(String::from("Ready")).matches(&text));
        assert!(!AutomationWaitCondition::ValueContains(String::from("ready")).matches(&text));
        assert!(
            !AutomationWaitCondition::ValueContains(String::from("Ready"))
                .matches(&node(1.0.into()))
        );
    }

    #[test]
    fn numeric_matchers_include_their_boundaries_and_reject_other_types() {
        let number = node(0.75.into());
        assert!(
            AutomationWaitCondition::ValueNear {
                expected: 0.5,
                tolerance: 0.25,
            }
            .matches(&number)
        );
        assert!(
            !AutomationWaitCondition::ValueNear {
                expected: 0.5,
                tolerance: 0.249,
            }
            .matches(&number)
        );
        assert!(
            AutomationWaitCondition::ValueInRange {
                min: 0.75,
                max: 1.0,
            }
            .matches(&number)
        );
        assert!(
            !AutomationWaitCondition::ValueInRange {
                min: 0.76,
                max: 1.0,
            }
            .matches(&number)
        );
        assert!(
            !AutomationWaitCondition::ValueNear {
                expected: 0.75,
                tolerance: 0.01,
            }
            .matches(&node("0.75".into()))
        );
    }

    #[test]
    fn invalid_value_matchers_fail_before_waiting() {
        assert_eq!(
            AutomationWaitCondition::ValueContains(String::new()).validate(),
            Err(UiAutomationError::EmptySemanticTextMatcher)
        );
        assert!(matches!(
            AutomationWaitCondition::ValueNear {
                expected: f64::NAN,
                tolerance: 0.1,
            }
            .validate(),
            Err(UiAutomationError::InvalidSemanticNumber { .. })
        ));
        for tolerance in [-0.1, f64::INFINITY, f64::NAN] {
            assert!(matches!(
                AutomationWaitCondition::ValueNear {
                    expected: 1.0,
                    tolerance,
                }
                .validate(),
                Err(UiAutomationError::InvalidSemanticTolerance { .. })
            ));
        }
        for (min, max) in [(2.0, 1.0), (f64::NEG_INFINITY, 1.0), (0.0, f64::NAN)] {
            assert!(matches!(
                AutomationWaitCondition::ValueInRange { min, max }.validate(),
                Err(UiAutomationError::InvalidSemanticRange { .. })
            ));
        }
    }
}
